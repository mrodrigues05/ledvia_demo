//! Migração da carteira pela API: prévia, importação, pendências de cadastro, auditoria e desfazer.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use backend::{Estado, rotas};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn app() -> (Router, backend::AppEstado, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("d.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let cofre = dados::cofre::Cofre::com_chave(&[7; 32]);
    let estado = Arc::new(Estado { pool, pool_leitura, cofre, ia: None, armazem: dados::armazem::Armazem::memoria() });
    let base = rotas(estado.clone());
    let req = Request::builder()
        .method("POST")
        .uri("/api/configuracao-inicial")
        .header("content-type", "application/json")
        .body(Body::from(json!({"escritorio": "Escritório", "nome": "Sócia", "email": "socia@teste.com.br", "senha": "senha-bem-longa"}).to_string()))
        .unwrap();
    let r: Value = serde_json::from_slice(&base.clone().oneshot(req).await.unwrap().into_body().collect().await.unwrap().to_bytes()).unwrap();
    let valor = axum::http::HeaderValue::from_str(&format!("Bearer {}", r["token"].as_str().unwrap())).unwrap();
    let app = base.layer(axum::middleware::map_request(move |mut req: Request<Body>| {
        let v = valor.clone();
        async move {
            req.headers_mut().insert(axum::http::header::AUTHORIZATION, v);
            Ok::<_, std::convert::Infallible>(req)
        }
    }));
    (app, estado, dir)
}

async fn pedir(app: &Router, metodo: &str, uri: &str) -> (StatusCode, Value) {
    let req = Request::builder().method(metodo).uri(uri).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let s = resp.status();
    (s, serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap_or(Value::Null))
}

/// Envio multipart: o arquivo e os campos de texto (JSON).
async fn enviar(app: &Router, uri: &str, nome: &str, bytes: &[u8], campos: &[(&str, Value)]) -> (StatusCode, Value) {
    let f = "frnt";
    let mut corpo = Vec::new();
    for (n, v) in campos {
        corpo.extend(format!("--{f}\r\nContent-Disposition: form-data; name=\"{n}\"\r\n\r\n{v}\r\n").into_bytes());
    }
    corpo.extend(format!("--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"{nome}\"\r\nContent-Type: text/csv\r\n\r\n").into_bytes());
    corpo.extend_from_slice(bytes);
    corpo.extend(format!("\r\n--{f}--\r\n").into_bytes());
    let req = Request::builder().method("POST").uri(uri).header("content-type", format!("multipart/form-data; boundary={f}")).body(Body::from(corpo)).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let s = resp.status();
    (s, serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap_or(Value::Null))
}

#[tokio::test]
async fn previa_importacao_pendencias_e_desfazer() {
    let (app, e, _d) = app().await;
    let nome = "carteira-generica.csv";
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../frontend/public/exemplos/carteira-generica.csv")).unwrap();

    let (s, p) = enviar(&app, "/api/carteira/importar/previa", nome, &bytes, &[]).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!((p["totais"]["novos"].as_i64(), p["totais"]["erros"].as_i64()), (Some(6), Some(2)));
    assert_eq!(p["mapeamento"]["colunas"]["documento"], 1);
    assert_eq!(p["campos"].as_array().unwrap().len(), 20);
    let erro = p["linhas"].as_array().unwrap().iter().find(|l| l["acao"] == "erro").unwrap();
    assert!(erro["erros"][0].as_str().unwrap().contains("mesmo CNPJ"), "{erro}");
    let (_, clientes) = pedir(&app, "GET", "/api/clientes").await;
    assert_eq!(clientes.as_array().unwrap().len(), 0, "a prévia não grava");

    // "Lucro Arbitrado" o escritório não sabe dizer: entra sem regime
    let mut mapeamento = p["mapeamento"].clone();
    mapeamento["regimes"]["lucro arbitrado"] = json!("");
    let pedido = json!({"mapeamento": mapeamento, "existentes": "pular"});
    let (_, p) = enviar(&app, "/api/carteira/importar/previa", nome, &bytes, &[("pedido", pedido.clone())]).await;
    assert_eq!((p["totais"]["novos"].as_i64(), p["totais"]["erros"].as_i64()), (Some(7), Some(1)));

    // o que a prévia mostrou não bate mais: 409, nada gravado
    let (s, v) = enviar(&app, "/api/carteira/importar", nome, &bytes, &[("pedido", pedido.clone()), ("esperado", json!({"novos": 6, "atualizar": 0}))]).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    let (s, r) = enviar(&app, "/api/carteira/importar", nome, &bytes, &[("pedido", pedido), ("esperado", json!({"novos": 7, "atualizar": 0}))]).await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    assert_eq!(r["criados"], 7);
    let (_, clientes) = pedir(&app, "GET", "/api/clientes").await;
    assert_eq!(clientes.as_array().unwrap().len(), 7, "os clientes aparecem para o escritório");
    let (_, pend) = pedir(&app, "GET", "/api/carteira/cadastro-pendente").await;
    let grafica = pend.as_array().unwrap().iter().find(|x| x["nome"].as_str().unwrap().starts_with("Gráfica")).unwrap();
    assert_eq!(grafica["falta"], json!(["regime"]));

    let detalhe: String = sqlx::query_scalar("SELECT detalhe FROM auditoria WHERE caminho = '/api/carteira/importar' AND status = 201").fetch_one(&e.pool).await.unwrap();
    assert!(detalhe.contains("7 novos"), "{detalhe}");

    let (_, lista) = pedir(&app, "GET", "/api/carteira/importacoes").await;
    assert_eq!((lista[0]["criados"].as_i64(), lista[0]["por"].as_str()), (Some(7), Some("Sócia")));
    let id = r["importacao_id"].as_i64().unwrap();
    let (s, d) = pedir(&app, "POST", &format!("/api/carteira/importacoes/{id}/desfazer")).await;
    assert_eq!((s, d["apagados"].as_i64()), (StatusCode::OK, Some(7)), "{d}");
    let (_, clientes) = pedir(&app, "GET", "/api/clientes").await;
    assert_eq!(clientes.as_array().unwrap().len(), 0);
    let (s, _) = pedir(&app, "POST", &format!("/api/carteira/importacoes/{id}/desfazer")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "já desfeita");
    let (s, _) = pedir(&app, "POST", "/api/carteira/importacoes/999/desfazer").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, v) = enviar(&app, "/api/carteira/importar/previa", "x.csv", b"1;2\n3;4\n", &[]).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
}
