//! Marca do escritório no relatório: quem altera, o que é aceito e o isolamento entre escritórios.

use std::io::Cursor;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use backend::{Estado, rotas};
use calamine::{Reader, Xlsx, open_workbook_from_rs};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

/// PNG de verdade, 16 x 16; `n` muda a paleta (e o arquivo).
fn png(n: u8) -> Vec<u8> {
    let bloco = |t: &[u8], d: &[u8]| [&(d.len() as u32).to_be_bytes()[..], t, d, &[0; 4]].concat();
    [b"\x89PNG\r\n\x1a\n".to_vec(), bloco(b"IHDR", &[0, 0, 0, 16, 0, 0, 0, 16, 1, 3, 0, 0, 0]), bloco(b"PLTE", &[n; 6]), bloco(b"IDAT", &[0x78, 1, 1, 0]), bloco(b"IEND", &[])].concat()
}

async fn bruto(app: &Router, metodo: &str, uri: &str, token: Option<&str>, extra: Option<(&str, &str)>, corpo: Vec<u8>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut r = Request::builder().method(metodo).uri(uri).header("content-type", if corpo.starts_with(b"{") { "application/json" } else { "image/png" });
    if let Some(t) = token {
        r = r.header("authorization", format!("Bearer {t}"));
    }
    if let Some((k, v)) = extra {
        r = r.header(k, v);
    }
    let resp = app.clone().oneshot(r.body(Body::from(corpo)).unwrap()).await.unwrap();
    (resp.status(), resp.headers().clone(), resp.into_body().collect().await.unwrap().to_bytes().to_vec())
}

async fn req(app: &Router, metodo: &str, uri: &str, token: &str, corpo: Value) -> (StatusCode, Value) {
    let corpo = if corpo.is_null() { vec![] } else { corpo.to_string().into_bytes() };
    let (s, _, b) = bruto(app, metodo, uri, Some(token), None, corpo).await;
    (s, serde_json::from_slice(&b).unwrap_or_default())
}

async fn entrar(app: &Router, email: &str) -> String {
    let (_, _, b) = bruto(app, "POST", "/api/login", None, None, json!({"email": email, "senha": "senha-de-teste-123"}).to_string().into_bytes()).await;
    serde_json::from_slice::<Value>(&b).unwrap()["token"].as_str().unwrap().to_string()
}

const MARCA: &str = "/api/escritorio/marca";
const LOGO: &str = "/api/escritorio/marca/logo";

#[tokio::test]
async fn marca_so_do_socio_e_nunca_de_outro_escritorio() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("marca.db").display());
    let est = Arc::new(Estado {
        pool: dados::conectar(&url).await.unwrap(),
        pool_leitura: dados::conectar_leitura(&url).await.unwrap(),
        cofre: dados::cofre::Cofre::com_chave(&[9; 32]),
        ia: None,
        armazem: dados::armazem::Armazem::memoria(),
    });
    let app = rotas(est.clone());
    let (_, _, b) = bruto(&app, "POST", "/api/configuracao-inicial", None, None, json!({"escritorio": "Escritório A", "nome": "Ana", "email": "ana@a.com.br", "senha": "senha-de-teste-123"}).to_string().into_bytes()).await;
    let ana = serde_json::from_slice::<Value>(&b).unwrap()["token"].as_str().unwrap().to_string();
    let (_, demo) = req(&app, "POST", "/api/demo", &ana, Value::Null).await;
    let c1 = demo["clientes"][0]["id"].as_i64().unwrap();
    for (email, papel, cli) in [("caio@a.com.br", "analista", None), ("carla@um.com.br", "cliente", Some(c1))] {
        let (s, v) = req(&app, "POST", "/api/usuarios", &ana, json!({"nome": "X", "email": email, "senha": "senha-de-teste-123", "papel": papel, "cliente_id": cli})).await;
        assert!(s.is_success(), "{v}");
    }
    let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Escritório B') RETURNING id").fetch_one(&est.pool).await.unwrap();
    sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, 'Bruno', 'bruno@b.com.br', ?, 'socio')")
        .bind(esc)
        .bind(backend::acesso::hash_senha("senha-de-teste-123").unwrap())
        .execute(&est.pool)
        .await
        .unwrap();
    let (caio, carla, bruno) = (entrar(&app, "caio@a.com.br").await, entrar(&app, "carla@um.com.br").await, entrar(&app, "bruno@b.com.br").await);

    // começa com o nome do cadastro e sem logo
    let (_, m) = req(&app, "GET", MARCA, &ana, Value::Null).await;
    assert_eq!(m, json!({"nome": "Escritório A", "nome_padrao": "Escritório A", "logo": null}));
    assert_eq!(bruto(&app, "GET", LOGO, Some(&ana), None, vec![]).await.0, StatusCode::NOT_FOUND);

    // só o sócio altera; sem login, nem ver
    for t in [&caio, &carla] {
        assert_eq!(req(&app, "PUT", MARCA, t, json!({"nome": "Outro"})).await.0, StatusCode::FORBIDDEN);
        assert_eq!(bruto(&app, "PUT", LOGO, Some(t), None, png(1)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(bruto(&app, "DELETE", LOGO, Some(t), None, vec![]).await.0, StatusCode::FORBIDDEN);
    }
    assert_eq!(bruto(&app, "GET", LOGO, None, None, vec![]).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(req(&app, "PUT", MARCA, &ana, json!({"nome": "x".repeat(81)})).await.0, StatusCode::BAD_REQUEST);

    // vale o conteúdo, mesmo declarado como image/png
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec();
    for (ruim, status, trecho) in [(svg, StatusCode::BAD_REQUEST, "PNG ou JPEG"), (png(1)[..40].to_vec(), StatusCode::BAD_REQUEST, "defeito"), (vec![0; 600 * 1024], StatusCode::PAYLOAD_TOO_LARGE, "500 KB")] {
        let (s, _, b) = bruto(&app, "PUT", LOGO, Some(&ana), None, ruim).await;
        assert_eq!(s, status);
        assert!(serde_json::from_slice::<Value>(&b).unwrap()["erro"].as_str().unwrap().contains(trecho));
    }

    // os dois escritórios têm logo; cada um vê só o seu, e o cliente vê o do escritório dele
    assert_eq!(req(&app, "PUT", MARCA, &ana, json!({"nome": "  Ana   Contábil "})).await.1["nome"], "Ana Contábil");
    assert_eq!(bruto(&app, "PUT", LOGO, Some(&ana), None, png(1)).await.0, StatusCode::OK);
    assert_eq!(bruto(&app, "GET", LOGO, Some(&bruno), None, vec![]).await.0, StatusCode::NOT_FOUND, "B ainda não tem logo e não vê o de A");
    assert_eq!(bruto(&app, "PUT", LOGO, Some(&bruno), None, png(2)).await.0, StatusCode::OK);
    for (t, dono) in [(&ana, 1), (&caio, 1), (&carla, 1), (&bruno, 2)] {
        assert_eq!(bruto(&app, "GET", LOGO, Some(t), None, vec![]).await.2, png(dono));
    }
    assert_eq!(req(&app, "GET", MARCA, &carla, Value::Null).await.1["nome"], "Ana Contábil");
    assert_eq!(req(&app, "GET", MARCA, &bruno, Value::Null).await.1["nome"], "Escritório B");

    // cabeçalhos seguros; a versão de A guardada no navegador não vale para B
    let (_, h, _) = bruto(&app, "GET", LOGO, Some(&ana), None, vec![]).await;
    for (k, v) in [("content-type", "image/png"), ("x-content-type-options", "nosniff"), ("content-security-policy", "default-src 'none'; sandbox"), ("cache-control", "private, no-cache")] {
        assert_eq!(h[k], v);
    }
    let etag = h["etag"].to_str().unwrap();
    assert_eq!(bruto(&app, "GET", LOGO, Some(&ana), Some(("if-none-match", etag)), vec![]).await.0, StatusCode::NOT_MODIFIED);
    let (s, _, b) = bruto(&app, "GET", LOGO, Some(&bruno), Some(("if-none-match", etag)), vec![]).await;
    assert_eq!((s, b), (StatusCode::OK, png(2)));

    // o Excel sai com o nome e o logo do escritório do cliente, ainda como prévia
    req(&app, "POST", &format!("/api/clientes/{c1}/fechamentos"), &ana, json!({"competencia": "2026-11"})).await;
    let (s, _, xlsx) = bruto(&app, "GET", &format!("/api/clientes/{c1}/fechamentos/2026-11/exportar"), Some(&ana), None, vec![]).await;
    assert_eq!(s, StatusCode::OK);
    let mut livro: Xlsx<_> = open_workbook_from_rs(Cursor::new(xlsx)).unwrap();
    for aba in livro.sheet_names() {
        let f = livro.worksheet_range(&aba).unwrap();
        assert!(f.get_value((1, 0)).unwrap().to_string().starts_with("Preparado por Ana Contábil · "), "{aba}");
        assert_eq!(f.get_value((2, 0)).unwrap().to_string(), "Prévia, ainda não revisada pelo contador");
    }

    // LGPD: a marca é do escritório, não do cliente: não sai na exportação e fica quando a empresa é excluída
    let (_, _, zip) = bruto(&app, "GET", &format!("/api/clientes/{c1}/exportar"), Some(&ana), None, vec![]).await;
    let tem = |nome: &str| zip.windows(nome.len()).any(|w| w == nome.as_bytes());
    assert!(tem("dados/clientes.json") && !tem("dados/marca_escritorio.json"));
    assert_eq!(req(&app, "DELETE", &format!("/api/clientes/{c1}"), &ana, Value::Null).await.0, StatusCode::NO_CONTENT);
    assert_eq!(bruto(&app, "GET", LOGO, Some(&ana), None, vec![]).await.0, StatusCode::OK);

    // remover volta ao nome; tudo fica na auditoria
    assert_eq!(req(&app, "DELETE", LOGO, &ana, Value::Null).await.1, json!({"nome": "Ana Contábil", "nome_padrao": "Escritório A", "logo": null}));
    assert_eq!(bruto(&app, "GET", LOGO, Some(&bruno), None, vec![]).await.0, StatusCode::OK, "remover o de A não mexe no de B");
    let (_, aud) = req(&app, "GET", "/api/auditoria", &ana, Value::Null).await;
    let detalhes: Vec<&str> = aud.as_array().unwrap().iter().filter_map(|r| r["detalhe"].as_str()).collect();
    for d in ["Nome no relatório: Escritório A → Ana Contábil", "Logo do relatório: novo arquivo, 16 x 16 pixels", "Logo do relatório: removido"] {
        assert!(detalhes.contains(&d), "{d}: {detalhes:?}");
    }
}
