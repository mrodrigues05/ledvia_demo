//! Bloco contábil ↔ FP&A: plano de contas editável, fechamento revisado como
//! número oficial (alimenta o FP&A e é o único que o cliente final vê) e
//! orçamento importado de planilha.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use backend::{Estado, rotas};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn estado() -> (Arc<Estado>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("cf.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let cofre = dados::cofre::Cofre::com_chave(&[5; 32]);
    (Arc::new(Estado { pool, pool_leitura, cofre, ia: None }), dir)
}

async fn req(app: &Router, metodo: &str, uri: &str, token: &str, corpo: Option<Value>) -> (StatusCode, Value) {
    let mut r = Request::builder().method(metodo).uri(uri).header("authorization", format!("Bearer {token}"));
    let body = match corpo {
        Some(v) => {
            r = r.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(r.body(body).unwrap()).await.unwrap();
    let s = resp.status();
    let b = resp.into_body().collect().await.unwrap().to_bytes();
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

async fn enviar(app: &Router, uri: &str, token: &str, nome: &str, conteudo: &str) -> (StatusCode, Value) {
    let f = "fronteiraLedvia";
    let corpo = format!(
        "--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"{nome}\"\r\nContent-Type: text/csv\r\n\r\n{conteudo}\r\n--{f}--\r\n"
    );
    let r = Request::builder()
        .method("POST")
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", format!("multipart/form-data; boundary={f}"))
        .body(Body::from(corpo))
        .unwrap();
    let resp = app.clone().oneshot(r).await.unwrap();
    let s = resp.status();
    let b = resp.into_body().collect().await.unwrap().to_bytes();
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

async fn preparar() -> (Router, tempfile::TempDir, String, i64, String) {
    let (est, d) = estado().await;
    let app = rotas(est);
    let r = Request::builder()
        .method("POST")
        .uri("/api/configuracao-inicial")
        .header("content-type", "application/json")
        .body(Body::from(json!({"escritorio": "E", "nome": "Sofia", "email": "sofia@e.com.br", "senha": "senha-da-sofia-1"}).to_string()))
        .unwrap();
    let v: Value = serde_json::from_slice(&app.clone().oneshot(r).await.unwrap().into_body().collect().await.unwrap().to_bytes()).unwrap();
    let socio = v["token"].as_str().unwrap().to_string();
    let (_, demo) = req(&app, "POST", "/api/demo", &socio, None).await;
    let cli = demo["clientes"][0]["id"].as_i64().unwrap();
    let (s, _) = req(
        &app,
        "POST",
        "/api/usuarios",
        &socio,
        Some(json!({"nome": "Caio", "email": "caio@cliente.com.br", "senha": "senha-do-caio-1", "papel": "cliente", "cliente_id": cli})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let r = Request::builder()
        .method("POST")
        .uri("/api/login")
        .header("content-type", "application/json")
        .body(Body::from(json!({"email": "caio@cliente.com.br", "senha": "senha-do-caio-1"}).to_string()))
        .unwrap();
    let v: Value = serde_json::from_slice(&app.clone().oneshot(r).await.unwrap().into_body().collect().await.unwrap().to_bytes()).unwrap();
    (app, d, socio, cli, v["token"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn plano_de_contas_editavel() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let (s, plano) = req(&app, "GET", &format!("/api/clientes/{cli}/plano-contas"), &socio, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(plano["grupos"].as_array().unwrap().iter().any(|g| g["grupo"] == "nao_operacional"));
    let conta = plano["contas"].as_array().unwrap().iter().find(|c| c["tipo"] == "despesa").unwrap().clone();
    let id = conta["id"].as_i64().unwrap();

    let (s, v) = req(&app, "PUT", &format!("/api/clientes/{cli}/plano-contas/{id}"), &socio, Some(json!({"grupo": "outras_despesas"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["manual"], true);
    let (s, _) = req(&app, "PUT", &format!("/api/clientes/{cli}/plano-contas/{id}"), &socio, Some(json!({"grupo": "xpto"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, v) = req(&app, "PUT", &format!("/api/clientes/{cli}/plano-contas/{id}"), &socio, Some(json!({"grupo": null}))).await;
    assert_eq!(v["manual"], false);
    // o cliente final não mexe no plano de contas
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{cli}/plano-contas"), &cliente, None).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn fechamento_revisado_e_o_numero_oficial() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let base = format!("/api/clientes/{cli}");
    let (s, f) = req(&app, "POST", &format!("{base}/fechamentos"), &socio, Some(json!({"competencia": "2026-11"}))).await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert_eq!(f["status"], "rascunho");

    // rascunho: o cliente não vê; o FP&A usa a base
    let (_, lista) = req(&app, "GET", &format!("{base}/fechamentos"), &cliente, None).await;
    assert_eq!(lista, json!([]));
    let (_, fpa) = req(&app, "GET", &format!("{base}/fpa?competencia=2026-11"), &socio, None).await;
    assert_eq!(fpa["realizado_origem"], "base");
    let receita_base = fpa["totais"]["receita_realizada"].as_f64().unwrap();

    // o cliente não revisa
    assert_eq!(req(&app, "POST", &format!("{base}/fechamentos/2026-11/revisao"), &cliente, None).await.0, StatusCode::FORBIDDEN);
    let (s, r) = req(&app, "POST", &format!("{base}/fechamentos/2026-11/revisao"), &socio, Some(json!({"nota": "Conferido com o extrato."}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["status"], "revisado");
    assert_eq!(r["revisado_por"], "Sofia");
    assert_eq!(r["nota_revisao"], "Conferido com o extrato.");

    // revisado: congela. Uma mudança posterior na base não altera o realizado do FP&A
    sqlx_alterar_receita(&app, &socio, cli).await;
    let (_, fpa2) = req(&app, "GET", &format!("{base}/fpa?competencia=2026-11"), &socio, None).await;
    assert_eq!(fpa2["realizado_origem"], "fechamento_revisado");
    assert!((fpa2["totais"]["receita_realizada"].as_f64().unwrap() - receita_base).abs() < 0.01);
    let (_, lista) = req(&app, "GET", &format!("{base}/fechamentos"), &cliente, None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1, "o cliente vê o revisado");

    // regerar um revisado é recusado; reabrir libera
    assert_eq!(req(&app, "POST", &format!("{base}/fechamentos"), &socio, Some(json!({"competencia": "2026-11"}))).await.0, StatusCode::CONFLICT);
    let (_, r) = req(&app, "DELETE", &format!("{base}/fechamentos/2026-11/revisao"), &socio, None).await;
    assert_eq!(r["status"], "rascunho");
    assert_eq!(req(&app, "POST", &format!("{base}/fechamentos"), &socio, Some(json!({"competencia": "2026-11"}))).await.0, StatusCode::OK);
    assert_eq!(req(&app, "POST", &format!("{base}/fechamentos/2030-01/revisao"), &socio, None).await.0, StatusCode::NOT_FOUND);
}

/// Reclassifica a maior conta de receita como "fora da DRE": muda a base, não o fechamento revisado.
async fn sqlx_alterar_receita(app: &Router, token: &str, cli: i64) {
    let (_, plano) = req(app, "GET", &format!("/api/clientes/{cli}/plano-contas"), token, None).await;
    let conta = plano["contas"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["grupo"] == "receita_bruta")
        .max_by(|a, b| a["total"].as_f64().unwrap().total_cmp(&b["total"].as_f64().unwrap()))
        .unwrap()
        .clone();
    let (s, _) = req(app, "PUT", &format!("/api/clientes/{cli}/plano-contas/{}", conta["id"]), token, Some(json!({"grupo": "nao_operacional"}))).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn orcamento_por_planilha() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let uri = format!("/api/clientes/{cli}/orcamento/importar");
    let csv = "Grupo;dez/2026;jan/2027\nReceita bruta;95.000,00;90.000,00\nCMV;30.000;28.000\nDespesas operacionais;40.000;41.000\n";
    let (s, v) = enviar(&app, &uri, &socio, "orcamento.csv", csv).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["meses"], json!(["2026-12", "2027-01"]));
    assert_eq!(v["linhas"], 6);
    let (_, fpa) = req(&app, "GET", &format!("/api/clientes/{cli}/fpa?competencia=2026-12"), &socio, None).await;
    assert_eq!(fpa["orcamento_origem"], "manual");
    assert_eq!(fpa["totais"]["receita_orcada"], 95000.0);

    // erro diz a linha; o cliente final também pode enviar o orçamento dele
    let (s, v) = enviar(&app, &uri, &cliente, "orcamento.csv", "Competência;Grupo;Valor\n2027-01;Marketing digital;10\n").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v["erro"].as_str().unwrap().contains("linha 2"), "{v}");
}
