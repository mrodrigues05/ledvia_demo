//! Relatório do fechamento em Excel: números iguais aos da API e quem pode baixar.

use std::io::Cursor;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use backend::{Estado, rotas};
use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PREVIA: &str = "Prévia, ainda não revisada pelo contador";

async fn estado() -> (Arc<Estado>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("relatorio.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let cofre = dados::cofre::Cofre::com_chave(&[9; 32]);
    (Arc::new(Estado { pool, pool_leitura, cofre, ia: None, armazem: dados::armazem::Armazem::memoria() }), dir)
}

/// (status, content-disposition, corpo)
async fn bruto(app: &Router, metodo: &str, uri: &str, token: Option<&str>, corpo: Option<Value>) -> (StatusCode, String, Vec<u8>) {
    let mut r = Request::builder().method(metodo).uri(uri).header("content-type", "application/json");
    if let Some(t) = token {
        r = r.header("authorization", format!("Bearer {t}"));
    }
    let resp = app.clone().oneshot(r.body(corpo.map(|c| Body::from(c.to_string())).unwrap_or_default()).unwrap()).await.unwrap();
    let nome = resp.headers().get("content-disposition").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
    (resp.status(), nome, resp.into_body().collect().await.unwrap().to_bytes().to_vec())
}

async fn req(app: &Router, metodo: &str, uri: &str, token: Option<&str>, corpo: Option<Value>) -> Value {
    let (_, _, b) = bruto(app, metodo, uri, token, corpo).await;
    serde_json::from_slice(&b).unwrap_or_default()
}

/// `completo`: o Excel do escritório, com as abas do pacote de revisão.
fn conferir(xlsx: Vec<u8>, f: &Value, porque: &Value, previa: bool, completo: bool) {
    let mut livro: Xlsx<_> = open_workbook_from_rs(Cursor::new(xlsx)).unwrap();
    if completo {
        assert_eq!(livro.sheet_names(), ["Como ler", "Resumo", "DRE", "Impostos", "Conciliação", "Ajustes", "Pendências", "Checklist", "Obrigações", "O que mudou", "Lançamentos"]);
    } else {
        assert_eq!(livro.sheet_names(), ["Resumo", "DRE", "O que mudou", "Lançamentos"]);
    }
    for (nome, aba) in livro.worksheets() {
        assert_eq!(aba.used_cells().any(|(_, _, d)| matches!(d, Data::String(s) if s == PREVIA)), previa, "{nome}");
    }
    let numero = |aba: &calamine::Range<Data>, rotulo: &str, col: u32| {
        let linha = (0..=aba.end().unwrap().0).find(|l| aba.get_value((*l, 0)) == Some(&Data::String(rotulo.into()))).unwrap_or_else(|| panic!("sem {rotulo}"));
        match aba.get_value((linha, col)) {
            Some(Data::Float(v)) => *v,
            outro => panic!("{rotulo}: {outro:?}"),
        }
    };
    let dre = livro.worksheet_range("DRE").unwrap();
    for l in f["metricas"]["dre"].as_array().unwrap() {
        let rotulo = l["rotulo"].as_str().unwrap();
        assert_eq!(numero(&dre, rotulo, 2), l["valor"].as_f64().unwrap(), "{rotulo}");
        assert_eq!(numero(&dre, rotulo, 3), l["anterior"].as_f64().unwrap(), "{rotulo}");
    }
    assert_eq!(numero(&dre, "Resultado", 2), f["metricas"]["resultado"].as_f64().unwrap());
    assert_eq!(numero(&dre, "Resultado", 3), porque["resultado_anterior"].as_f64().unwrap());
    let mudou = livro.worksheet_range("O que mudou").unwrap();
    for c in porque["causas"].as_array().unwrap() {
        assert_eq!(numero(&mudou, c["titulo"].as_str().unwrap(), 1), c["efeito"].as_f64().unwrap());
    }
    // a memória interna do escritório ("compressor") não pode ir para o cliente
    assert!(!mudou.used_cells().any(|(_, _, d)| d.to_string().contains("compressor")));
    let lanc = livro.worksheet_range("Lançamentos").unwrap();
    assert!(lanc.height() > 15, "tem os lançamentos do mês");
    let resumo = livro.worksheet_range("Resumo").unwrap();
    assert_eq!(numero(&resumo, "A receber vencido", 1), f["metricas"]["a_receber_vencido"]["valor"].as_f64().unwrap());
}

#[tokio::test]
async fn excel_igual_a_api_e_so_para_quem_pode() {
    let (est, _d) = estado().await;
    let app = rotas(est.clone());
    let v = req(&app, "POST", "/api/configuracao-inicial", None, Some(json!({"escritorio": "Escritório A", "nome": "Ana", "email": "ana@a.com.br", "senha": "senha-da-ana-123"}))).await;
    let ana = v["token"].as_str().unwrap().to_string();
    let demo = req(&app, "POST", "/api/demo", Some(&ana), None).await;
    let (c1, c2) = (demo["clientes"][0]["id"].as_i64().unwrap(), demo["clientes"][1]["id"].as_i64().unwrap());
    let base = format!("/api/clientes/{c1}/fechamentos");
    let uri = format!("{base}/2026-11/exportar");

    // sem fechamento gerado não há o que baixar; sem login, nem isso
    assert_eq!(bruto(&app, "GET", &uri, Some(&ana), None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(bruto(&app, "GET", &uri, None, None).await.0, StatusCode::UNAUTHORIZED);
    for c in [c1, c2] {
        req(&app, "POST", &format!("/api/clientes/{c}/fechamentos"), Some(&ana), Some(json!({"competencia": "2026-11"}))).await;
    }
    let porque = req(&app, "GET", &format!("/api/clientes/{c1}/por-que-mudou?competencia=2026-11"), Some(&ana), None).await;

    // outro escritório e o cliente final
    let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Escritório B') RETURNING id").fetch_one(&est.pool).await.unwrap();
    sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, 'Bruno', 'bruno@b.com.br', ?, 'socio')")
        .bind(esc)
        .bind(backend::acesso::hash_senha("senha-do-bruno-123").unwrap())
        .execute(&est.pool)
        .await
        .unwrap();
    for (nome, email, cli) in [("Carla", "carla@um.com.br", c1), ("Davi", "davi@dois.com.br", c2)] {
        req(&app, "POST", "/api/usuarios", Some(&ana), Some(json!({"nome": nome, "email": email, "senha": "senha-de-cliente-1", "papel": "cliente", "cliente_id": cli}))).await;
    }
    let mut tokens = vec![];
    for (email, senha) in [("bruno@b.com.br", "senha-do-bruno-123"), ("carla@um.com.br", "senha-de-cliente-1"), ("davi@dois.com.br", "senha-de-cliente-1")] {
        tokens.push(req(&app, "POST", "/api/login", None, Some(json!({"email": email, "senha": senha}))).await["token"].as_str().unwrap().to_string());
    }
    let [bruno, carla, davi] = <[String; 3]>::try_from(tokens).unwrap();

    // rascunho: o escritório baixa a prévia marcada; o cliente da empresa não baixa
    let (s, nome, xlsx) = bruto(&app, "GET", &uri, Some(&ana), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(nome.contains("-2026-11-previa.xlsx"), "{nome}");
    let f = req(&app, "GET", &base, Some(&ana), None).await[0].clone();
    conferir(xlsx, &f, &porque, true, true);
    // o pacote de revisão: .zip com os dois, ou cada um separado; só o escritório baixa
    let pacote = format!("{base}/2026-11/pacote/exportar");
    let (s, nome, zip) = bruto(&app, "GET", &pacote, Some(&ana), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(nome.contains("pacote-de-revisao-") && nome.ends_with("-2026-11-previa.zip\""), "{nome}");
    assert!(zip.starts_with(b"PK"));
    let (s, nome, pdf) = bruto(&app, "GET", &format!("{pacote}?formato=pdf"), Some(&ana), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(nome.contains("guia-de-leitura-") && pdf.starts_with(b"%PDF"), "{nome}");
    let (s, _, xlsx) = bruto(&app, "GET", &format!("{pacote}?formato=xlsx"), Some(&ana), None).await;
    assert_eq!(s, StatusCode::OK);
    conferir(xlsx, &f, &porque, true, true);
    assert_eq!(bruto(&app, "GET", &format!("{pacote}?formato=doc"), Some(&ana), None).await.0, StatusCode::BAD_REQUEST);
    for (quem, t) in [("cliente da empresa", &carla), ("outro escritório", &bruno)] {
        let (s, _, corpo) = bruto(&app, "GET", &pacote, Some(t), None).await;
        assert!(matches!(s, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND), "{quem}: {s}");
        assert!(!corpo.starts_with(b"PK"), "{quem}");
    }
    for (quem, t) in [("cliente do rascunho", &carla), ("outro cliente", &davi), ("outro escritório", &bruno)] {
        let (s, _, corpo) = bruto(&app, "GET", &uri, Some(t), None).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{quem}");
        assert!(!corpo.starts_with(b"PK"), "{quem}");
    }

    // lançamento mudou: rascunho velho não sai
    sqlx::query("UPDATE lancamentos SET valor = valor + 10 WHERE id = (SELECT MIN(id) FROM lancamentos WHERE cliente_id = ? AND data_competencia LIKE '2026-11%' AND status <> 'cancelado')").bind(c1).execute(&est.pool).await.unwrap();
    assert_eq!(bruto(&app, "GET", &uri, Some(&ana), None).await.0, StatusCode::CONFLICT);
    req(&app, "POST", &base, Some(&ana), Some(json!({"competencia": "2026-11"}))).await;

    // aprovado: agora o cliente da empresa baixa, sem a marca de prévia; os outros continuam de fora
    req(&app, "POST", &format!("{base}/2026-11/revisao"), Some(&ana), Some(json!({"confirmar_pendencias": true}))).await;
    let porque = req(&app, "GET", &format!("/api/clientes/{c1}/por-que-mudou?competencia=2026-11"), Some(&carla), None).await;
    let f = req(&app, "GET", &base, Some(&carla), None).await[0].clone();
    for t in [&ana, &carla] {
        let (s, nome, xlsx) = bruto(&app, "GET", &uri, Some(t), None).await;
        assert_eq!(s, StatusCode::OK);
        assert!(nome.contains("-2026-11.xlsx"), "{nome}");
        conferir(xlsx, &f, &porque, false, t == &ana);
    }
    for t in [&davi, &bruno] {
        assert_eq!(bruto(&app, "GET", &uri, Some(t), None).await.0, StatusCode::NOT_FOUND);
    }
    // cada download fica na auditoria
    let aud = req(&app, "GET", "/api/auditoria", Some(&ana), None).await;
    assert!(aud.as_array().unwrap().iter().any(|r| r["caminho"] == uri.as_str() && r["usuario_email"] == "carla@um.com.br" && r["status"] == 200), "{aud}");
}
