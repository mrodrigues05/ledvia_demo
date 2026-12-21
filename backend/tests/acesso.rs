//! Acesso: login, isolamento entre escritórios, papéis, auditoria e LGPD.

use std::sync::Arc;

use anthropic::transport::mock::MockHttpClient;
use anthropic::types::beta::messages::{BetaMessage, BetaToolUseBlockParam};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use backend::ia::Ia;
use backend::{Estado, rotas};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn estado(ia: Option<Ia>) -> (Arc<Estado>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("acesso.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let cofre = dados::cofre::Cofre::com_chave(&[9; 32]);
    (Arc::new(Estado { pool, pool_leitura, cofre, ia }), dir)
}

async fn req(app: &Router, metodo: &str, uri: &str, token: Option<&str>, corpo: Option<Value>) -> (StatusCode, Value) {
    let mut r = Request::builder().method(metodo).uri(uri);
    if let Some(t) = token {
        r = r.header("authorization", format!("Bearer {t}"));
    }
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
    (s, serde_json::from_slice(&b).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&b).into())))
}

async fn configurar(app: &Router) -> String {
    let (s, v) = req(
        app,
        "POST",
        "/api/configuracao-inicial",
        None,
        Some(json!({"escritorio": "Escritório A", "nome": "Ana", "email": "ana@a.com.br", "senha": "senha-da-ana-123"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["token"].as_str().unwrap().to_string()
}

/// Segundo escritório (na v1, criado pelo operador da plataforma direto no banco).
async fn escritorio_b(est: &Estado, app: &Router) -> String {
    let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Escritório B') RETURNING id").fetch_one(&est.pool).await.unwrap();
    let hash = backend::acesso::hash_senha("senha-do-bruno-123").unwrap();
    sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, 'Bruno', 'bruno@b.com.br', ?, 'socio')")
        .bind(esc)
        .bind(hash)
        .execute(&est.pool)
        .await
        .unwrap();
    let (s, v) = req(app, "POST", "/api/login", None, Some(json!({"email": "BRUNO@b.com.br", "senha": "senha-do-bruno-123"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["token"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn sem_login_so_o_publico() {
    let (est, _d) = estado(None).await;
    let app = rotas(est);
    let (s, v) = req(&app, "GET", "/api/saude", None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["acesso_configurado"], false);
    assert_eq!(req(&app, "GET", "/api/formulas", None, None).await.0, StatusCode::OK);
    for (m, u) in [("GET", "/api/clientes"), ("POST", "/api/demo"), ("GET", "/api/clientes/1/fpa"), ("POST", "/api/chat"), ("GET", "/api/usuarios")] {
        assert_eq!(req(&app, m, u, None, None).await.0, StatusCode::UNAUTHORIZED, "{m} {u}");
    }
    assert_eq!(req(&app, "GET", "/api/clientes", Some(&"0".repeat(64)), None).await.0, StatusCode::UNAUTHORIZED);

    let t = configurar(&app).await;
    let (_, v) = req(&app, "GET", "/api/saude", None, None).await;
    assert_eq!(v["acesso_configurado"], true);
    // a configuração inicial só acontece uma vez
    let (s, _) = req(&app, "POST", "/api/configuracao-inicial", None, Some(json!({"escritorio": "X", "nome": "X", "email": "x@x.com", "senha": "outra-senha-longa"}))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, eu) = req(&app, "GET", "/api/eu", Some(&t), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(eu["papel"], "socio");
    // logout invalida a sessão
    assert_eq!(req(&app, "POST", "/api/logout", Some(&t), None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(req(&app, "GET", "/api/eu", Some(&t), None).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn escritorios_nao_se_enxergam() {
    let api = MockHttpClient::new();
    let sql = BetaToolUseBlockParam::builder()
        .id("toolu_1")
        .name("consultar_sql")
        .input(json!({"sql": "SELECT COUNT(*) AS n FROM lancamentos"}))
        .build();
    api.push_message_stream(BetaMessage::mock([sql]));
    api.push_message_stream(BetaMessage::mock("Nenhum lançamento."));
    let (est, _d) = estado(Some(Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() })).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let cli_a = demo["clientes"][0]["id"].as_i64().unwrap();
    let b = escritorio_b(&est, &app).await;

    let (_, lista) = req(&app, "GET", "/api/clientes", Some(&b), None).await;
    assert_eq!(lista, json!([]), "B não vê clientes de A");
    for (m, u) in [
        ("GET", format!("/api/clientes/{cli_a}/fpa")),
        ("GET", format!("/api/clientes/{cli_a}/resumo")),
        ("POST", format!("/api/clientes/{cli_a}/fechamentos")),
        ("GET", "/api/fontes/1/agendamento".to_string()),
        ("POST", "/api/fontes/1/sincronizar".to_string()),
        ("GET", "/api/clientes/999999/fpa".to_string()),
        ("POST", format!("/api/clientes/{cli_a}/anotacoes")),
    ] {
        let (s, _) = req(&app, m, &u, Some(&b), Some(json!({"competencia": "2026-11"}))).await;
        assert!(s == StatusCode::NOT_FOUND || s == StatusCode::METHOD_NOT_ALLOWED, "{m} {u}: {s}");
    }
    // chat do escritório B sobre o cliente de A: recusado
    let (_, t) = req(&app, "POST", "/api/chat", Some(&b), Some(json!({"cliente_id": cli_a, "mensagens": [{"role": "user", "content": "oi"}]}))).await;
    assert!(t.to_string().contains("não encontrado"), "{t}");
    // chat do escritório todo de B: o SQL é restrito aos clientes de B (nenhum)
    let (_, t) = req(&app, "POST", "/api/chat", Some(&b), Some(json!({"cliente_id": null, "mensagens": [{"role": "user", "content": "Quantos lançamentos?"}]}))).await;
    assert!(t.to_string().contains("event: resposta"), "{t}");
    let executado: String = sqlx::query_scalar("SELECT sql_executado FROM perguntas").fetch_one(&est.pool).await.unwrap();
    assert!(executado.contains("WHERE 0"), "{executado}");
}

#[tokio::test]
async fn papel_cliente_ve_so_a_propria_empresa() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let (c1, c2) = (demo["clientes"][0]["id"].as_i64().unwrap(), demo["clientes"][1]["id"].as_i64().unwrap());
    let (s, u) = req(
        &app,
        "POST",
        "/api/usuarios",
        Some(&a),
        Some(json!({"nome": "Carla", "email": "carla@padaria.com.br", "senha": "senha-da-carla-1", "papel": "cliente", "cliente_id": c1})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{u}");
    let (_, sessao) = req(&app, "POST", "/api/login", None, Some(json!({"email": "carla@padaria.com.br", "senha": "senha-da-carla-1"}))).await;
    let c = sessao["token"].as_str().unwrap().to_string();

    let (_, lista) = req(&app, "GET", "/api/clientes", Some(&c), None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1);
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{c1}/fpa"), Some(&c), None).await.0, StatusCode::OK);
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{c1}/fechamentos"), Some(&c), None).await.0, StatusCode::OK);
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{c2}/fpa"), Some(&c), None).await.0, StatusCode::NOT_FOUND);
    for (m, u) in [
        ("POST", format!("/api/clientes/{c1}/fechamentos")),
        ("POST", "/api/clientes".to_string()),
        ("POST", "/api/demo".to_string()),
        ("GET", "/api/usuarios".to_string()),
        ("GET", format!("/api/clientes/{c1}/exportar")),
        ("DELETE", format!("/api/clientes/{c1}")),
        ("GET", "/api/oportunidades".to_string()),
        ("GET", format!("/api/clientes/{c1}/oportunidades")),
        ("POST", format!("/api/clientes/{c1}/oportunidades/decisao")),
        ("GET", format!("/api/clientes/{c1}/reforma")),
        ("POST", format!("/api/clientes/{c1}/anotacoes")),
        ("DELETE", format!("/api/clientes/{c1}/anotacoes/1")),
        ("GET", "/api/memoria".to_string()),
    ] {
        assert_eq!(req(&app, m, &u, Some(&c), Some(json!({"competencia": "2026-11", "nome": "x"}))).await.0, StatusCode::FORBIDDEN, "{m} {u}");
    }
    // por que mudou: o cliente vê as causas, nunca as anotações internas do escritório
    let caminho = format!("/api/clientes/{c1}/por-que-mudou?competencia=2026-11");
    let (s, pq) = req(&app, "GET", &caminho, Some(&c), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(pq.get("anotacoes").is_none() && !pq.to_string().contains("compressor"), "{pq}");
    let (_, pq) = req(&app, "GET", &caminho, Some(&a), None).await;
    assert!(pq.to_string().contains("compressor") && pq["sem_nao_recorrentes"].is_object(), "{pq}");
    // a tentativa recusada fica na auditoria
    let (_, aud) = req(&app, "GET", "/api/auditoria", Some(&a), None).await;
    assert!(aud.as_array().unwrap().iter().any(|r| r["usuario_email"] == "carla@padaria.com.br" && r["status"] == 403), "{aud}");
}

#[tokio::test]
async fn login_bloqueia_apos_tentativas() {
    let (est, _d) = estado(None).await;
    let app = rotas(est);
    configurar(&app).await;
    for _ in 0..5 {
        let (s, _) = req(&app, "POST", "/api/login", None, Some(json!({"email": "ana@a.com.br", "senha": "errada-errada"}))).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    let (s, v) = req(&app, "POST", "/api/login", None, Some(json!({"email": "ana@a.com.br", "senha": "senha-da-ana-123"}))).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{v}");
    let (s, _) = req(&app, "POST", "/api/login", None, Some(json!({"email": "ninguem@a.com.br", "senha": "qualquer-coisa"}))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn lgpd_exportar_e_excluir() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let c1 = demo["clientes"][0]["id"].as_i64().unwrap();
    let (s, exp) = req(&app, "GET", &format!("/api/clientes/{c1}/exportar"), Some(&a), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(exp["tabelas"]["lancamentos"].as_array().unwrap().len() > 10);
    assert!(!exp.to_string().contains("config_cifrada"));
    assert_eq!(req(&app, "DELETE", &format!("/api/clientes/{c1}"), Some(&a), None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{c1}/fpa"), Some(&a), None).await.0, StatusCode::NOT_FOUND);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ?").bind(c1).fetch_one(&est.pool).await.unwrap();
    assert_eq!(n, 0);
    let (_, aud) = req(&app, "GET", "/api/auditoria", Some(&a), None).await;
    let caminhos: Vec<String> = aud.as_array().unwrap().iter().map(|r| format!("{} {}", r["metodo"].as_str().unwrap(), r["caminho"].as_str().unwrap())).collect();
    assert!(caminhos.contains(&format!("DELETE /api/clientes/{c1}")), "{caminhos:?}");
    assert!(caminhos.contains(&format!("GET /api/clientes/{c1}/exportar")), "{caminhos:?}");
}
