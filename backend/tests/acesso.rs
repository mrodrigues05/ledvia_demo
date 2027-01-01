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
    (Arc::new(Estado { pool, pool_leitura, cofre, ia, armazem: dados::armazem::Armazem::memoria() }), dir)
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
    for (m, u) in [("GET", "/api/clientes"), ("GET", "/api/clientes/1/resultado-por-dia"), ("POST", "/api/demo"), ("GET", "/api/clientes/1/fpa"), ("POST", "/api/chat"), ("GET", "/api/usuarios"), ("GET", "/api/regras")] {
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
    assert_eq!(req(&app, "GET", "/api/avisos-do-mes", Some(&b), None).await, (StatusCode::OK, json!([])));
    let (_, avisos) = req(&app, "GET", "/api/avisos-do-mes", Some(&a), None).await;
    assert_eq!(avisos.as_array().map(Vec::len), demo["clientes"].as_array().map(Vec::len));
    for (m, u) in [
        ("GET", format!("/api/clientes/{cli_a}/fpa")),
        ("GET", format!("/api/clientes/{cli_a}/resumo")),
        ("GET", format!("/api/clientes/{cli_a}/resultado-por-dia?competencia=2026-11")),
        ("GET", format!("/api/clientes/{cli_a}/avisos-do-mes")),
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
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{c2}/presumido"), Some(&c), None).await.0, StatusCode::NOT_FOUND);
    // a validade das regras: o portal precisa saber se a estimativa do imposto está em revisão
    let (s, regras) = req(&app, "GET", "/api/regras", Some(&c), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(regras["hoje"].as_str().map(str::len), Some(10));
    assert!(regras["regras"].as_array().is_some_and(|r| !r.is_empty()));
    assert!(regras["formulas"]["simples_das"].as_array().is_some_and(|r| !r.is_empty()));
    for (m, u) in [
        ("POST", format!("/api/clientes/{c1}/fechamentos")),
        ("POST", "/api/clientes".to_string()),
        ("POST", "/api/demo".to_string()),
        ("GET", "/api/usuarios".to_string()),
        ("GET", format!("/api/clientes/{c1}/exportar")),
        ("GET", format!("/api/clientes/{c1}/exclusao")),
        ("DELETE", format!("/api/clientes/{c1}")),
        ("GET", "/api/oportunidades".to_string()),
        ("GET", format!("/api/clientes/{c1}/oportunidades")),
        ("POST", format!("/api/clientes/{c1}/oportunidades/decisao")),
        ("GET", format!("/api/clientes/{c1}/reforma")),
        ("GET", format!("/api/clientes/{c1}/simples/separado")),
        ("GET", format!("/api/clientes/{c1}/comparar-regimes")),
        ("GET", format!("/api/clientes/{c1}/notas")),
        ("GET", format!("/api/clientes/{c1}/diagnostico")),
        ("GET", "/api/diagnosticos".to_string()),
        ("POST", format!("/api/clientes/{c1}/anotacoes")),
        ("DELETE", format!("/api/clientes/{c1}/anotacoes/1")),
        ("GET", "/api/memoria".to_string()),
        ("PUT", format!("/api/clientes/{c1}/cnae")),
    ] {
        assert_eq!(req(&app, m, &u, Some(&c), Some(json!({"competencia": "2026-11", "nome": "x"}))).await.0, StatusCode::FORBIDDEN, "{m} {u}");
    }
    // resultado por dia: só o da própria empresa
    // os avisos do mês em curso são do escritório
    for u in ["/api/avisos-do-mes".to_string(), format!("/api/clientes/{c1}/avisos-do-mes")] {
        assert_eq!(req(&app, "GET", &u, Some(&c), None).await.0, StatusCode::FORBIDDEN, "{u}");
    }
    let (s, r) = req(&app, "GET", &format!("/api/clientes/{c1}/resultado-por-dia?competencia=2026-11&periodo=quinzena"), Some(&c), None).await;
    assert_eq!((s, r["periodos"].as_array().map(Vec::len)), (StatusCode::OK, Some(2)), "{r}");
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{c2}/resultado-por-dia?competencia=2026-11"), Some(&c), None).await.0, StatusCode::NOT_FOUND);
    // comparação por CNAE: o cliente vê só os agregados do grupo
    let (s, bm) = req(&app, "GET", &format!("/api/clientes/{c1}/benchmark"), Some(&c), None).await;
    assert_eq!(s, StatusCode::OK, "{bm}");
    assert!(bm["indicadores"].is_array(), "{bm}");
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
    let r = Request::builder().uri(format!("/api/clientes/{c1}/exportar")).header("authorization", format!("Bearer {a}")).header("accept-encoding", "gzip").body(Body::empty()).unwrap();
    let r = app.clone().oneshot(r).await.unwrap();
    assert_eq!((r.status(), &r.headers()["content-type"], &r.headers()["content-encoding"]), (StatusCode::OK, &"application/zip".parse().unwrap(), &"identity".parse().unwrap()));
    assert!(r.headers()["content-disposition"].to_str().unwrap().contains("ledvia-"), "{:?}", r.headers());
    let tamanho: usize = r.headers()["content-length"].to_str().unwrap().parse().unwrap();
    let zip = r.into_body().collect().await.unwrap().to_bytes();
    assert_eq!((zip.len(), &zip[..2]), (tamanho, &b"PK"[..]));
    let (s, v) = req(&app, "GET", &format!("/api/clientes/{c1}/exclusao"), Some(&a), None).await;
    assert_eq!((s, v), (StatusCode::OK, json!({"arquivos_com_outras_empresas": []})));
    assert_eq!(req(&app, "DELETE", &format!("/api/clientes/{c1}"), Some(&a), None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{c1}/fpa"), Some(&a), None).await.0, StatusCode::NOT_FOUND);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ?").bind(c1).fetch_one(&est.pool).await.unwrap();
    assert_eq!(n, 0);
    let (_, aud) = req(&app, "GET", "/api/auditoria", Some(&a), None).await;
    let caminhos: Vec<String> = aud.as_array().unwrap().iter().map(|r| format!("{} {}", r["metodo"].as_str().unwrap(), r["caminho"].as_str().unwrap())).collect();
    assert!(caminhos.contains(&format!("DELETE /api/clientes/{c1}")), "{caminhos:?}");
    assert!(caminhos.contains(&format!("GET /api/clientes/{c1}/exportar")), "{caminhos:?}");
}

#[tokio::test]
async fn editar_o_cadastro_do_cliente() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let padaria = demo["clientes"].as_array().unwrap().iter().find(|c| c["regime_tributario"] == "simples_nacional").unwrap().clone();
    let id = padaria["id"].as_i64().unwrap();
    let rota = format!("/api/clientes/{id}");
    for (nome, email, papel, cli) in [("Nina", "nina@a.com.br", "analista", None), ("Carla", "carla@padaria.com.br", "cliente", Some(id))] {
        let (s, v) = req(&app, "POST", "/api/usuarios", Some(&a), Some(json!({"nome": nome, "email": email, "senha": "senha-comprida-1", "papel": papel, "cliente_id": cli}))).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
    }
    let mut tokens = vec![];
    for email in ["nina@a.com.br", "carla@padaria.com.br"] {
        let (_, v) = req(&app, "POST", "/api/login", None, Some(json!({"email": email, "senha": "senha-comprida-1"}))).await;
        tokens.push(v["token"].as_str().unwrap().to_string());
    }
    let (nina, carla) = (&tokens[0], &tokens[1]);
    let b = escritorio_b(&est, &app).await;
    assert_eq!(req(&app, "PATCH", &rota, Some(carla), Some(json!({"nome": "X"}))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(req(&app, "PATCH", &rota, Some(&b), Some(json!({"nome": "X"}))).await.0, StatusCode::NOT_FOUND);

    // outubro aprovado, novembro em rascunho
    for comp in ["2026-10", "2026-11"] {
        let (s, v) = req(&app, "POST", &format!("{rota}/fechamentos"), Some(&a), Some(json!({"competencia": comp}))).await;
        assert!(s.is_success(), "{v}");
    }
    let (s, v) = req(&app, "POST", &format!("{rota}/fechamentos/2026-10/revisao"), Some(&a), Some(json!({"confirmar_pendencias": true}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let mes = |lista: &Value, comp: &str| lista.as_array().unwrap().iter().find(|f| f["competencia"] == comp).unwrap().clone();
    let (_, antes) = req(&app, "GET", &format!("{rota}/fechamentos"), Some(&a), None).await;
    assert_eq!(mes(&antes, "2026-11")["desatualizado"], false);

    // regime: a decisão de março some e volta na hora, e o mês aprovado pede confirmação
    let decisao = |v: &Value| v["itens"].as_array().unwrap().iter().any(|i| i["cliente_id"] == id);
    let vazio = json!({"regime_tributario": ""});
    let (s, v) = req(&app, "PATCH", &rota, Some(nina), Some(vazio.clone())).await;
    assert_eq!((s, &v["efeito"]["meses_aprovados"], &v["efeito"]["muda_regime"]), (StatusCode::CONFLICT, &json!(["2026-10"]), &json!(true)), "{v}");
    let (_, v) = req(&app, "GET", "/api/reforma/decisao", Some(&a), None).await;
    assert!(decisao(&v), "nada gravado sem confirmar: {v}");
    let (s, v) = req(&app, "PATCH", &rota, Some(nina), Some(json!({"regime_tributario": "", "confirmar": true}))).await;
    assert_eq!((s, &v["regime_tributario"], &v["cnpj"]), (StatusCode::OK, &Value::Null, &padaria["cnpj"]), "{v}");
    let (_, v) = req(&app, "GET", "/api/reforma/decisao", Some(&a), None).await;
    assert!(!decisao(&v), "{v}");
    let (s, _) = req(&app, "PATCH", &rota, Some(nina), Some(json!({"regime_tributario": "simples_nacional", "confirmar": true}))).await;
    assert_eq!(s, StatusCode::OK);
    let (_, v) = req(&app, "GET", "/api/reforma/decisao", Some(&a), None).await;
    assert!(decisao(&v), "{v}");

    // CNPJ que não está nas notas: elas saem da conta, o rascunho fica velho, o aprovado não muda
    let (_, notas) = req(&app, "GET", &format!("{rota}/notas?competencia=2026-10"), Some(&a), None).await;
    assert!(notas["resumo"]["notas"].as_i64().unwrap() > 0, "{notas}");
    let (s, v) = req(&app, "PATCH", &rota, Some(nina), Some(json!({"cnpj": "12.ABC.345/01DE-35"}))).await;
    assert_eq!((s, &v["efeito"]["notas"]["vendas_depois_centavos"], &v["efeito"]["meses_aprovados"]), (StatusCode::CONFLICT, &json!(0), &json!(["2026-10"])), "{v}");
    let (s, v) = req(&app, "PATCH", &rota, Some(nina), Some(json!({"cnpj": "12.ABC.345/01DE-35", "nome": "Padaria Nova", "confirmar": true}))).await;
    assert_eq!((s, &v["cnpj"], &v["nome"]), (StatusCode::OK, &json!("12ABC34501DE35"), &json!("Padaria Nova")), "{v}");
    let (_, notas) = req(&app, "GET", &format!("{rota}/notas?competencia=2026-10"), Some(&a), None).await;
    assert_eq!(notas["resumo"]["notas"], 0, "{notas}");
    let (_, depois) = req(&app, "GET", &format!("{rota}/fechamentos"), Some(&a), None).await;
    assert_eq!(mes(&antes, "2026-10"), mes(&depois, "2026-10"), "o mês aprovado é o mesmo, byte a byte");
    assert_eq!(mes(&depois, "2026-11")["desatualizado"], true, "o rascunho pede para gerar de novo");

    // auditoria: quem, de → para; excluir o cliente apaga o detalhe (LGPD) e mantém o registro
    let (_, aud) = req(&app, "GET", "/api/auditoria", Some(&a), None).await;
    let detalhes: Vec<&str> = aud.as_array().unwrap().iter().filter(|r| r["usuario_email"] == "nina@a.com.br").filter_map(|r| r["detalhe"].as_str()).collect();
    let cnpj = dados::util::formatar_documento(padaria["cnpj"].as_str().unwrap());
    assert_eq!(detalhes[0], format!("nome: {} → Padaria Nova; CNPJ: {cnpj} → 12.ABC.345/01DE-35", padaria["nome"].as_str().unwrap()));
    assert_eq!(detalhes[2], "regime: Simples Nacional → não informado");
    assert_eq!(req(&app, "DELETE", &rota, Some(&a), None).await.0, StatusCode::NO_CONTENT);
    let (_, aud) = req(&app, "GET", "/api/auditoria", Some(&a), None).await;
    let dela: Vec<&Value> = aud.as_array().unwrap().iter().filter(|r| r["metodo"] == "PATCH").collect();
    assert!(!dela.is_empty() && dela.iter().all(|r| r["detalhe"].is_null()), "{aud}");
}

/// Chamada ao servidor MCP com uma chave pessoal.
async fn mcp(app: &Router, chave: &str, metodo: &str, params: Value) -> (StatusCode, Value) {
    req(app, "POST", "/mcp", Some(chave), Some(json!({"jsonrpc": "2.0", "id": 7, "method": metodo, "params": params}))).await
}

#[tokio::test]
async fn servidor_mcp_com_chave_pessoal() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let c1 = demo["clientes"][0]["id"].as_i64().unwrap();

    // sem chave, com token de sessão ou com chave inventada: 401
    let falsa = format!("ldv_{}", "0".repeat(64));
    for t in [None, Some(a.as_str()), Some(falsa.as_str())] {
        let (s, _) = req(&app, "POST", "/mcp", t, Some(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}))).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(req(&app, "POST", "/api/tokens-api", Some(&a), Some(json!({"nome": " "}))).await.0, StatusCode::BAD_REQUEST);
    let (s, criada) = req(&app, "POST", "/api/tokens-api", Some(&a), Some(json!({"nome": "Claude Code do notebook"}))).await;
    assert_eq!(s, StatusCode::OK, "{criada}");
    let chave = criada["chave"].as_str().unwrap().to_string();
    assert!(chave.starts_with("ldv_") && chave.starts_with(criada["prefixo"].as_str().unwrap()));
    // a chave não abre a API do site (só o /mcp)
    assert_eq!(req(&app, "GET", "/api/clientes", Some(&chave), None).await.0, StatusCode::UNAUTHORIZED);
    let guardado: String = sqlx::query_scalar("SELECT token_hash FROM tokens_api").fetch_one(&est.pool).await.unwrap();
    assert!(!guardado.contains(&chave[4..]), "só o hash fica no banco");

    let (s, ini) = mcp(&app, &chave, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "teste", "version": "1"}})).await;
    assert_eq!(s, StatusCode::OK, "{ini}");
    assert_eq!(ini["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(ini["result"]["serverInfo"]["name"], "ledvia");
    let (_, ini) = mcp(&app, &chave, "initialize", json!({"protocolVersion": "1999-01-01"})).await;
    assert!(ini["result"]["protocolVersion"].as_str().unwrap().starts_with("20"), "versão desconhecida: oferece a nossa");
    let (s, _) = req(&app, "POST", "/mcp", Some(&chave), Some(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert_eq!(req(&app, "GET", "/mcp", Some(&chave), None).await.0, StatusCode::METHOD_NOT_ALLOWED);

    let (_, lista) = mcp(&app, &chave, "tools/list", json!({})).await;
    let nomes: Vec<&str> = lista["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(nomes.contains(&"listar_clientes") && nomes.contains(&"prever_caixa") && nomes.contains(&"consultar_sql"), "{nomes:?}");
    assert!(!nomes.iter().any(|n| n.starts_with("propor_")), "só leitura");
    for t in lista["result"]["tools"].as_array().unwrap() {
        assert_eq!(t["inputSchema"]["type"], "object", "{t}");
        assert_eq!(t["annotations"]["readOnlyHint"], true);
    }

    let (_, r) = mcp(&app, &chave, "tools/call", json!({"name": "listar_clientes", "arguments": {}})).await;
    let clientes: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(clientes["total"], demo["clientes"].as_array().unwrap().len(), "{clientes}");
    let (_, r) = mcp(&app, &chave, "tools/call", json!({"name": "explicar_variacao", "arguments": {"cliente_id": c1, "competencia": "2026-11"}})).await;
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("compressor"), "o escritório recebe a própria memória: {r}");
    let (_, r) = mcp(&app, &chave, "tools/call", json!({"name": "comparar_cnae", "arguments": {"cliente_id": c1}})).await;
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("mediana"), "{r}");
    let (_, r) = mcp(&app, &chave, "tools/call", json!({"name": "propor_gerar_fechamento", "arguments": {}})).await;
    assert_eq!(r["error"]["code"], -32602, "{r}");
    let (_, r) = mcp(&app, &chave, "resources/list", json!({})).await;
    assert_eq!(r["error"]["code"], -32601);

    // outro escritório: não enxerga os clientes de A, nem com o id
    let b = escritorio_b(&est, &app).await;
    let (_, cb) = req(&app, "POST", "/api/tokens-api", Some(&b), Some(json!({"nome": "B"}))).await;
    let chave_b = cb["chave"].as_str().unwrap();
    // a consulta livre não alcança outro escritório nem a tabela de usuários, nem com uma CTE de mesmo nome
    for tabela in ["usuarios", "registros_brutos", "tokens_api", "clientes"] {
        let sql = format!("SELECT u.* FROM {tabela} u, (WITH {tabela} AS (SELECT 1 AS x) SELECT x FROM {tabela}) t");
        let (_, r) = mcp(&app, chave_b, "tools/call", json!({"name": "consultar_sql", "arguments": {"sql": sql}})).await;
        assert_eq!(r["result"]["isError"], true, "{r}");
        assert!(!r.to_string().contains('@') && !r.to_string().contains("argon2"), "{r}");
    }
    let (_, r) = mcp(&app, chave_b, "tools/call", json!({"name": "prever_caixa", "arguments": {"cliente_id": c1}})).await;
    assert_eq!(r["result"]["isError"], true, "{r}");
    let (_, r) = mcp(&app, chave_b, "tools/call", json!({"name": "listar_clientes", "arguments": {}})).await;
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("\"total\":0"), "{r}");
    // B não revoga a chave de A
    let id_a = criada["id"].as_i64().unwrap();
    assert_eq!(req(&app, "DELETE", &format!("/api/tokens-api/{id_a}"), Some(&b), None).await.0, StatusCode::NOT_FOUND);

    // acesso de cliente: só a própria empresa, sem a memória interna do escritório
    let (_, _) = req(
        &app,
        "POST",
        "/api/usuarios",
        Some(&a),
        Some(json!({"nome": "Carla", "email": "carla@padaria.com.br", "senha": "senha-da-carla-1", "papel": "cliente", "cliente_id": c1})),
    )
    .await;
    let (_, sessao) = req(&app, "POST", "/api/login", None, Some(json!({"email": "carla@padaria.com.br", "senha": "senha-da-carla-1"}))).await;
    let (s, cc) = req(&app, "POST", "/api/tokens-api", sessao["token"].as_str(), Some(json!({"nome": "Meu Claude"}))).await;
    assert_eq!(s, StatusCode::OK, "{cc}");
    let chave_c = cc["chave"].as_str().unwrap();
    let (_, r) = mcp(&app, chave_c, "tools/call", json!({"name": "listar_clientes", "arguments": {}})).await;
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("\"total\":1"), "{r}");
    let (_, r) = mcp(&app, chave_c, "tools/call", json!({"name": "explicar_variacao", "arguments": {"cliente_id": c1, "competencia": "2026-11"}})).await;
    assert!(!r["result"]["content"][0]["text"].as_str().unwrap().contains("compressor"), "{r}");

    // cada chamada fica na auditoria; revogada, a chave para na hora
    let (_, aud) = req(&app, "GET", "/api/auditoria", Some(&a), None).await;
    assert!(aud.as_array().unwrap().iter().any(|r| r["caminho"] == "/mcp/explicar_variacao"), "{aud}");
    assert_eq!(req(&app, "DELETE", &format!("/api/tokens-api/{id_a}"), Some(&a), None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(mcp(&app, &chave, "tools/list", json!({})).await.0, StatusCode::UNAUTHORIZED);
    let (_, minhas) = req(&app, "GET", "/api/tokens-api", Some(&a), None).await;
    assert_eq!(minhas, json!([]));
}

/// Mês sem a aprovação do contador é prévia também para o assistente ligado por chave.
#[tokio::test]
async fn mcp_diz_previa_em_mes_aberto() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let c1 = demo["clientes"][0]["id"].as_i64().unwrap();
    let (_, criada) = req(&app, "POST", "/api/tokens-api", Some(&a), Some(json!({"nome": "Claude"}))).await;
    let chave = criada["chave"].as_str().unwrap().to_string();
    let pedir = |nome: &'static str, args: Value| {
        let (app, chave) = (app.clone(), chave.clone());
        async move {
            let (_, r) = mcp(&app, &chave, "tools/call", json!({"name": nome, "arguments": args})).await;
            assert_eq!(r["result"]["isError"], false, "{nome}: {r}");
            serde_json::from_str::<Value>(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap_or_else(|e| panic!("{nome}: {e}: {r}"))
        }
    };
    let aviso = |v: &Value| v["aviso_previa"].as_str().unwrap_or("").to_string();
    let mes = |c: &str| json!({"cliente_id": c1, "competencia": c});
    sqlx::query("DELETE FROM fechamentos WHERE cliente_id = ?").bind(c1).execute(&est.pool).await.unwrap();

    let aberto = pedir("calcular_fechamento", mes("2026-10")).await;
    assert_eq!(aviso(&aberto), "Prévia: outubro/2026 ainda não foi aprovado pelo contador. Os números podem mudar; diga isso ao citar.");
    for (nome, args) in [
        ("analisar_fpa", mes("2026-10")),
        ("explicar_variacao", mes("2026-10")),
        ("comparar_notas", mes("2026-10")),
        ("prever_caixa", json!({"cliente_id": c1})),
        ("comparar_cnae", json!({"cliente_id": c1})),
        ("simular_cenario", json!({"cliente_id": c1, "competencia": "2026-10", "receita_pct": 0.1, "custos_acompanham_receita": true, "ajustes": []})),
        ("consultar_sql", json!({"sql": "SELECT SUM(valor) FROM lancamentos"})),
        ("consultar_sql", json!({"sql": format!("SELECT SUM(valor) FROM lancamentos WHERE cliente_id = {c1} AND substr(data_competencia, 1, 7) = '2026-10'")})),
    ] {
        let v = pedir(nome, args).await;
        assert!(aviso(&v).starts_with("Prévia: "), "{nome}: {v}");
    }
    assert_eq!(aviso(&pedir("calcular", json!({"contas": [{"rotulo": "x", "expressao": "1+1"}]})).await), "");
    assert_eq!(aviso(&pedir("listar_clientes", json!({})).await), "");

    // aprovado: o aviso some do mês, e só dele; os números são os mesmos
    let (s, v) = req(&app, "POST", &format!("/api/clientes/{c1}/fechamentos"), Some(&a), Some(json!({"competencia": "2026-10"}))).await;
    assert!(s.is_success(), "{v}");
    let (s, v) = req(&app, "POST", &format!("/api/clientes/{c1}/fechamentos/2026-10/revisao"), Some(&a), Some(json!({"confirmar_pendencias": true}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let mut sem = aberto.clone();
    sem.as_object_mut().unwrap().remove("aviso_previa");
    assert_eq!(pedir("calcular_fechamento", mes("2026-10")).await, sem);
    assert!(aviso(&pedir("explicar_variacao", mes("2026-10")).await).contains("setembro/2026"), "o mês de comparação está aberto");
    assert!(aviso(&pedir("calcular_fechamento", mes("2026-11")).await).contains("novembro/2026"));
    let desde = json!({"sql": format!("SELECT SUM(valor) FROM lancamentos WHERE cliente_id = {c1} AND data_competencia >= '2026-10-01'")});
    assert!(aviso(&pedir("consultar_sql", desde).await).starts_with("Prévia: "), "consulta aberta: novembro entra na soma");
}

// ---------- varredura de todas as rotas registradas ----------

/// Rotas e métodos de `api::rotas`, lidos do próprio código: rota nova entra na varredura sozinha.
fn rotas_registradas() -> Vec<(String, Vec<&'static str>)> {
    let fonte = include_str!("../src/api.rs");
    let ini = fonte.find("pub fn rotas(").expect("pub fn rotas");
    let fim = ini + fonte[ini..].find("let mut app").expect("fim do router");
    let mut v = vec![];
    for parte in fonte[ini..fim].split(".route(").skip(1) {
        let Some(resto) = parte.trim_start().strip_prefix('"') else { continue };
        let caminho = &resto[..resto.find('"').unwrap()];
        let depois = &resto.as_bytes()[caminho.len() + 1..];
        let mut metodos = vec![];
        for (m, nome) in [("GET", "get("), ("POST", "post("), ("PUT", "put("), ("PATCH", "patch("), ("DELETE", "delete("), ("GET", "any(")] {
            let achou = (0..depois.len().saturating_sub(nome.len() - 1))
                .any(|i| depois[i..].starts_with(nome.as_bytes()) && (i == 0 || !(depois[i - 1].is_ascii_alphanumeric() || depois[i - 1] == b'_')));
            if achou && !metodos.contains(&m) {
                metodos.push(m);
            }
        }
        assert!(!metodos.is_empty(), "rota sem método reconhecido: {caminho}");
        v.push((caminho.to_string(), metodos));
    }
    v
}

/// Rotas que respondem sem sessão. Rota pública nova precisa entrar aqui de propósito.
fn publica(caminho: &str) -> bool {
    caminho.starts_with("/api/publico/")
        || ["/api/saude", "/api/formulas", "/api/login", "/api/configuracao-inicial", "/api/cadastro", "/api/senha/esqueci", "/api/senha/redefinir", "/api/senha/token"].contains(&caminho)
}

/// Um id de linha de `tabela` que pertence à vítima (`filtro` em SQL), ou um id que não existe.
async fn id_alheio(est: &Estado, tabela: &str, filtro: &str) -> (i64, bool) {
    let sql = format!("SELECT MAX(id) FROM {tabela} WHERE {filtro}");
    match sqlx::query_scalar::<_, Option<i64>>(sqlx::AssertSqlSafe(sql)).fetch_one(&est.pool).await.unwrap() {
        Some(id) => (id, true),
        None => (987_654, false),
    }
}

/// Estado do escritório A que nenhum ataque pode mudar.
async fn retrato(est: &Estado, esc: i64) -> Vec<String> {
    let consultas = [
        "SELECT group_concat(id || ativo || totp_ativo || senha_hash || papel, ',') FROM usuarios WHERE escritorio_id = ?1",
        "SELECT group_concat(id || nome || COALESCE(cnpj, '') || COALESCE(whatsapp, ''), ',') FROM clientes WHERE escritorio_id = ?1",
        "SELECT group_concat(id || COALESCE(revogado_em, ''), ',') FROM tokens_api WHERE usuario_id IN (SELECT id FROM usuarios WHERE escritorio_id = ?1 AND papel = 'socio')",
        "SELECT group_concat(id || texto, ',') FROM anotacoes WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || status || COALESCE(resposta, ''), ',') FROM pedidos_pendencia WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || titulo || status || COALESCE(nota, ''), ',') FROM checklist_itens WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || ativa || nome, ',') FROM rotinas WHERE escritorio_id = ?1",
        "SELECT group_concat(id || estado, ',') FROM acoes_propostas WHERE escritorio_id = ?1",
        "SELECT COUNT(*) || ':' || total(valor) || ':' || group_concat(DISTINCT status) FROM lancamentos WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || COALESCE(grupo_dre, ''), ',') FROM categorias WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || COALESCE(lancamento_id, ''), ',') FROM movimentos_bancarios WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || competencia || status, ',') FROM fechamentos WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || nome, ',') FROM fontes WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || COALESCE(paga_em, '') || COALESCE(aberta_em, ''), ',') FROM guias WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || decisao, ',') FROM duplicidades WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || aplicada || COALESCE(desfeita_em, ''), ',') FROM exclusoes_origem WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || COALESCE(desfeito_em, ''), ',') FROM ajustes_contabeis WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1)",
        "SELECT group_concat(id || estado, ',') FROM importacoes WHERE escritorio_id = ?1",
        "SELECT group_concat(id, ',') FROM leituras_memorizadas WHERE escritorio_id = ?1",
        "SELECT group_concat(id, ',') FROM papeis_itens WHERE papel_id IN (SELECT id FROM papeis_trabalho WHERE cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = ?1))",
        "SELECT group_concat(id, ',') FROM arquivos_enviados WHERE escritorio_id = ?1",
    ];
    let mut v = vec![];
    for c in consultas {
        let r: Option<String> = sqlx::query_scalar(c).bind(esc).fetch_one(&est.pool).await.unwrap_or_else(|e| panic!("{c}: {e}"));
        v.push(r.unwrap_or_default());
    }
    v
}

/// Cada rota registrada, com cada método, chamada por: ninguém (sem login), um sócio de outro
/// escritório e o acesso de cliente de outra empresa do mesmo escritório. Nenhum deles pode ler,
/// mudar ou apagar o que não é seu. Rota nova sem trava quebra este teste.
#[tokio::test]
async fn todas_as_rotas_recusam_quem_nao_e_dono() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let clientes: Vec<i64> = demo["clientes"].as_array().unwrap().iter().map(|c| c["id"].as_i64().unwrap()).collect();
    let (c1, c2) = (clientes[0], clientes[1]);
    let esc_a: i64 = sqlx::query_scalar("SELECT escritorio_id FROM clientes WHERE id = ?").bind(c1).fetch_one(&est.pool).await.unwrap();
    // objetos do escritório A em nome da segunda empresa, para existirem ids de outro dono
    let comp = "2026-11";
    for (m, u, corpo) in [
        ("POST", format!("/api/clientes/{c2}/anotacoes"), json!({"competencia": comp, "texto": "nota interna"})),
        ("POST", format!("/api/clientes/{c2}/checklist"), json!({"competencia": comp, "titulo": "conferir"})),
        ("POST", format!("/api/clientes/{c2}/pedidos"), json!({"assunto": "Extrato", "corpo": "mande o extrato"})),
        ("POST", "/api/preparos".to_string(), json!({"competencia": comp})),
        ("POST", "/api/tokens-api".to_string(), json!({"nome": "minha chave"})),
        ("POST", "/api/piloto/linha-de-base".to_string(), json!({"cliente_id": c2, "competencia": comp, "minutos_por_fechamento": 60})),
        ("POST", format!("/api/clientes/{c2}/fechamentos"), json!({"competencia": comp})),
    ] {
        let (s, v) = req(&app, m, &u, Some(&a), Some(corpo)).await;
        assert!(s.is_success(), "preparo do teste {m} {u}: {s} {v}");
    }
    sqlx::query("INSERT INTO rotinas (escritorio_id, nome, texto_original, plano, criada_por) VALUES (?, 'rotina de A', 'x', '{}', 'Ana')").bind(esc_a).execute(&est.pool).await.unwrap();
    // o que a API não cria sem IA, arquivo ou cliente respondendo: direto no banco
    let (l1, l2): (i64, i64) = sqlx::query_as("SELECT MIN(id), MAX(id) FROM lancamentos WHERE cliente_id = ?").bind(c2).fetch_one(&est.pool).await.unwrap();
    let fonte: i64 = sqlx::query_scalar("SELECT MIN(id) FROM fontes WHERE cliente_id = ?").bind(c2).fetch_one(&est.pool).await.unwrap();
    let pedido: i64 = sqlx::query_scalar("SELECT MAX(id) FROM pedidos_pendencia WHERE cliente_id = ?").bind(c2).fetch_one(&est.pool).await.unwrap();
    for sql in [
        format!("INSERT INTO guias (cliente_id, obrigacao, competencia, vencimento, enviada_em, arquivo_nome, arquivo_tipo, arquivo) VALUES ({c2}, 'das', '{comp}', '2026-12-20', datetime('now'), 'das.pdf', 'application/pdf', x'255044462d')"),
        format!("INSERT INTO pedido_respostas (pedido_id, cliente_id, canal, anexo_nome, anexo_tipo, anexo_bytes) VALUES ({pedido}, {c2}, 'portal', 'extrato.pdf', 'application/pdf', x'255044462d')"),
        format!("INSERT INTO duplicidades (cliente_id, lancamento_id, outro_id, decisao) VALUES ({c2}, {l1}, {l2}, 'manter')"),
        format!("INSERT INTO exclusoes_origem (cliente_id, fonte_id, lancamento_id, entidade, id_externo, status_anterior, centavos, aplicada) VALUES ({c2}, {fonte}, {l1}, 'x', 'x', 'quitado', 100, 0)"),
        format!("INSERT INTO ajustes_contabeis (cliente_id, competencia, especie, descricao, aprovado_por) VALUES ({c2}, '{comp}', 'definir_conta', 'ajuste de A', 'Ana')"),
        format!("INSERT INTO arquivos_enviados (escritorio_id, nome, sha256, tamanho, bytes, impressao) VALUES ({esc_a}, 'a.csv', 'abc', 1, x'61', 'imp')"),
        format!("INSERT INTO arquivo_clientes (arquivo_id, cliente_id) VALUES ((SELECT MAX(id) FROM arquivos_enviados), {c2})"),
        format!("INSERT INTO importacoes (escritorio_id, cliente_id, arquivo_id, nome, estado) VALUES ({esc_a}, {c2}, (SELECT MAX(id) FROM arquivos_enviados), 'a.csv', 'revisao')"),
        format!("INSERT INTO leituras_memorizadas (escritorio_id, impressao, mapeamento, origem) VALUES ({esc_a}, 'imp', '{{}}', 'contador')"),
        format!("INSERT INTO lotes_fechamento (escritorio_id, competencia, origem) VALUES ({esc_a}, '{comp}', 'manual')"),
        format!("INSERT INTO papeis_trabalho (cliente_id, competencia, conta) VALUES ({c2}, '{comp}', '1.1.1.01')"),
        "INSERT INTO papeis_itens (papel_id, descricao, centavos, criado_por, criado_em) VALUES ((SELECT MAX(id) FROM papeis_trabalho), 'item de A', 100, 'Ana', datetime('now'))".to_string(),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql.clone())).execute(&est.pool).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let (s, v) = req(&app, "POST", "/api/usuarios", Some(&a), Some(json!({"nome": "Carla", "email": "carla@padaria.com.br", "senha": "senha-da-carla-1", "papel": "cliente", "cliente_id": c1}))).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (_, sessao) = req(&app, "POST", "/api/login", None, Some(json!({"email": "carla@padaria.com.br", "senha": "senha-da-carla-1"}))).await;
    let carla = sessao["token"].as_str().unwrap().to_string();
    let b = escritorio_b(&est, &app).await;
    let (s, cli_b) = req(&app, "POST", "/api/clientes", Some(&b), Some(json!({"nome": "Mercado do Bruno"}))).await;
    assert_eq!(s, StatusCode::CREATED, "{cli_b}");
    let cb = cli_b["id"].as_i64().unwrap();

    let nomes = |filtro: String| {
        let pool = est.pool.clone();
        async move {
            let v: Vec<(String, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT nome, cnpj FROM clientes WHERE {filtro}"))).fetch_all(&pool).await.unwrap();
            v.into_iter().flat_map(|(n, c)| [Some(n), c.filter(|c| c.len() > 5)]).flatten().collect::<Vec<String>>()
        }
    };
    let rotas_api = rotas_registradas();
    assert!(rotas_api.len() > 150, "o leitor do router parou cedo: {}", rotas_api.len());
    let antes = retrato(&est, esc_a).await;

    struct Atacante<'a> {
        nome: &'a str,
        token: Option<&'a str>,
        /// O `{id}` de `/api/clientes/{id}`: um cliente que o atacante alcança.
        meu_cliente: i64,
        /// Filtro SQL das linhas da vítima, por coluna de dono.
        vitima_cliente: String,
        vitima_escritorio: String,
        cliente_vitima: i64,
        marcas: Vec<String>,
    }
    let todos_de_a = format!("cliente_id IN (SELECT id FROM clientes WHERE escritorio_id = {esc_a})");
    let atacantes = [
        Atacante {
            nome: "sem login",
            token: None,
            meu_cliente: c1,
            vitima_cliente: todos_de_a.clone(),
            vitima_escritorio: format!("escritorio_id = {esc_a}"),
            cliente_vitima: c1,
            marcas: vec![],
        },
        Atacante {
            nome: "sócio do escritório B",
            token: Some(&b),
            meu_cliente: cb,
            vitima_cliente: todos_de_a.clone(),
            vitima_escritorio: format!("escritorio_id = {esc_a}"),
            cliente_vitima: c1,
            marcas: [nomes(format!("escritorio_id = {esc_a}")).await, vec!["ana@a.com.br".into(), "carla@padaria.com.br".into(), "nota interna".into(), "ajuste de A".into(), "item de A".into()]].concat(),
        },
        Atacante {
            nome: "acesso de cliente da empresa 1",
            token: Some(&carla),
            meu_cliente: c1,
            vitima_cliente: format!("cliente_id = {c2}"),
            vitima_escritorio: format!("escritorio_id = {esc_a}"),
            cliente_vitima: c2,
            marcas: [nomes(format!("escritorio_id = {esc_a} AND id <> {c1}")).await, vec!["ana@a.com.br".into(), "nota interna".into(), "ajuste de A".into(), "item de A".into()]].concat(),
        },
    ];
    let mut falhas: Vec<String> = vec![];
    let mut sem_objeto: Vec<String> = vec![];
    // primeiro todas as URLs, com os ids da vítima de antes do ataque; depois as chamadas
    let mut chamadas: Vec<(&str, usize, String, String, bool)> = vec![];
    // DELETE por último: apagar o próprio cliente antes deixaria o resto passar por 404
    for fase in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
        for (n, at) in atacantes.iter().enumerate() {
            for (caminho, metodos) in &rotas_api {
                if !metodos.contains(&fase) {
                    continue;
                }
                // sair encerraria a sessão do atacante; a demo cria dados do próprio B
                if caminho == "/api/logout" || caminho == "/api/demo" {
                    continue;
                }
                let partes: Vec<&str> = caminho.trim_start_matches('/').split('/').collect();
                let mut url = String::new();
                let mut alheio = false;
                for (i, p) in partes.iter().enumerate() {
                    let anterior = if i > 0 { partes[i - 1] } else { "" };
                    let valor = if let Some(nome) = p.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
                        let alvo = |t: &'static str, por_cliente: bool| (t, por_cliente);
                        let tabela = match (anterior, nome) {
                            ("clientes", "id") => None,
                            (_, "competencia") => Some(Err(comp.to_string())),
                            (_, "token") => Some(Err("ab".repeat(32))),
                            (_, "*resto") => Some(Err("qualquer".into())),
                            ("papeis", "conta") => Some(Err("1.1.1.01".into())),
                            ("fontes", "id") => Some(Ok(alvo("fontes", true))),
                            ("importacoes", "id") if caminho.starts_with("/api/carteira/") => Some(Ok(alvo("carteira_importacoes", false))),
                            ("importacoes", "id") => Some(Ok(alvo("importacoes", false))),
                            ("preparos", "id") => Some(Ok(alvo("preparos", false))),
                            ("rotinas", "id") => Some(Ok(alvo("rotinas", false))),
                            ("acoes", "id") | (_, "proposta") => Some(Ok(alvo("acoes_propostas", true))),
                            ("leituras", "id") => Some(Ok(alvo("leituras_memorizadas", false))),
                            ("arquivos-enviados", "id") | (_, "arquivo") => Some(Ok(alvo("arquivos_enviados", false))),
                            ("linha-de-base", "id") => Some(Ok(alvo("piloto_linha_de_base", false))),
                            ("tokens-api", "id") => Some(Ok(alvo("tokens_api", false))),
                            ("usuarios", "id") => Some(Ok(alvo("usuarios", false))),
                            (_, "lote") => Some(Ok(alvo("lotes_fechamento", false))),
                            (_, "decisao") => Some(Ok(alvo("duplicidades", true))),
                            ("contas-bancarias", "conta") => Some(Ok(alvo("contas_bancarias", true))),
                            (_, "exclusao") => Some(Ok(alvo("exclusoes_origem", true))),
                            (_, "categoria") => Some(Ok(alvo("categorias", true))),
                            (_, "movimento") => Some(Ok(alvo("movimentos_bancarios", true))),
                            (_, "lanc") => Some(Ok(alvo("lancamentos", true))),
                            ("checklist", "item") => Some(Ok(alvo("checklist_itens", true))),
                            ("itens", "item") => Some(Ok(alvo("papeis_itens", false))),
                            (_, "ajuste") => Some(Ok(alvo("ajustes_contabeis", true))),
                            (_, "anotacao") => Some(Ok(alvo("anotacoes", true))),
                            (_, "guia") => Some(Ok(alvo("guias", true))),
                            (_, "pedido") => Some(Ok(alvo("pedidos_pendencia", true))),
                            (_, "resposta") => Some(Ok(alvo("pedido_respostas", true))),
                            ("cobrancas", "cobranca") => Some(Ok(alvo("cobrancas", true))),
                            (_, "extra") => Some(Ok(alvo("honorarios_extras", true))),
                            (_, "mensagem") => Some(Ok(alvo("email_entrada_mensagens", true))),
                            (_, "remetente") => Some(Ok(alvo("email_entrada_remetentes", true))),
                            outro => panic!("parâmetro sem alvo no teste: {outro:?} em {caminho}; diga a que tabela ele aponta"),
                        };
                        match tabela {
                            None => at.meu_cliente.to_string(),
                            Some(Err(texto)) => texto,
                            Some(Ok((t, por_cliente))) => {
                                let filtro = match (t, por_cliente) {
                                    (_, true) => at.vitima_cliente.clone(),
                                    ("usuarios" | "rotinas" | "preparos" | "piloto_linha_de_base" | "lotes_fechamento" | "leituras_memorizadas" | "arquivos_enviados" | "carteira_importacoes", false) => at.vitima_escritorio.clone(),
                                    ("importacoes", false) => format!("{} OR {}", at.vitima_escritorio, at.vitima_cliente),
                                    ("tokens_api", false) => format!("usuario_id IN (SELECT id FROM usuarios WHERE {})", at.vitima_escritorio),
                                    ("papeis_itens", false) => format!("papel_id IN (SELECT id FROM papeis_trabalho WHERE {})", at.vitima_cliente),
                                    _ => unreachable!("{t}"),
                                };
                                let (id, existe) = id_alheio(&est, t, &filtro).await;
                                if !existe && at.token.is_some() {
                                    sem_objeto.push(format!("{t} ({})", at.nome));
                                }
                                alheio = true;
                                id.to_string()
                            }
                        }
                    } else {
                        p.to_string()
                    };
                    url.push('/');
                    url.push_str(&valor);
                }
                chamadas.push((fase, n, caminho.clone(), format!("{url}?competencia={comp}&cliente_id={}", at.cliente_vitima), alheio));
            }
        }
    }
    for (fase, n, caminho, url, alheio) in chamadas {
        let at = &atacantes[n];
        let caminho = caminho.as_str();
        let corpo = json!({
            "competencia": comp, "cliente_id": at.cliente_vitima, "nome": "x", "titulo": "x", "texto": "x", "ativo": true,
            "paga": true, "valor": 1.0, "resposta": "x", "respostas": [], "acao": "preparar", "grupo": null, "assunto": "x",
            "corpo": "x", "itens": [], "agendamento": "diaria", "whatsapp": "11999998888", "confirmar": true,
            "mensagens": [{"role": "user", "content": "oi"}], "codigo": "123456", "senha": "senha-errada-1",
        });
        let (s, v) = req(&app, fase, &url, at.token, Some(corpo)).await;
        let quem = at.nome;
        if at.token.is_none() {
            // /mcp tem a própria chave: sem ela, 401 (POST) ou 405 (GET e DELETE, sem fluxo)
            let ok = s == StatusCode::UNAUTHORIZED || (caminho == "/mcp" && s == StatusCode::METHOD_NOT_ALLOWED);
            if !publica(caminho) && !ok {
                falhas.push(format!("[{quem}] {fase} {caminho}: {s}, esperado 401"));
            }
            continue;
        }
        if alheio && s.is_success() {
            falhas.push(format!("[{quem}] {fase} {url}: {s} com id de outro dono; {}", v.to_string().chars().take(200).collect::<String>()));
            continue;
        }
        let texto = v.to_string();
        if s.is_success()
            && let Some(m) = at.marcas.iter().find(|m| texto.contains(m.as_str()))
        {
            falhas.push(format!("[{quem}] {fase} {url}: {s} e a resposta traz \"{m}\""));
        }
    }
    sem_objeto.sort();
    sem_objeto.dedup();
    eprintln!("tabelas sem linha da vítima (o ataque usou um id que não existe): {sem_objeto:?}");
    assert!(falhas.is_empty(), "{} falha(s):\n{}", falhas.len(), falhas.join("\n"));
    let depois = retrato(&est, esc_a).await;
    for (i, (x, y)) in antes.iter().zip(&depois).enumerate() {
        assert_eq!(x, y, "um ataque mudou dado do escritório A (consulta {i} do retrato)");
    }
}

/// Errar a senha ao desativar o segundo fator conta no mesmo limite de tentativas do login.
#[tokio::test]
async fn senha_errada_com_sessao_tambem_bloqueia() {
    let (est, _d) = estado(None).await;
    let app = rotas(est);
    let a = configurar(&app).await;
    for _ in 0..5 {
        let (s, v) = req(&app, "POST", "/api/2fa/desativar", Some(&a), Some(json!({"senha": "chute-errado-1", "codigo": "123456"}))).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{v}");
    }
    let (s, v) = req(&app, "POST", "/api/2fa/desativar", Some(&a), Some(json!({"senha": "senha-da-ana-123", "codigo": "123456"}))).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "a senha certa não passa durante o bloqueio: {v}");
    let (s, _) = req(&app, "POST", "/api/login", None, Some(json!({"email": "ana@a.com.br", "senha": "senha-da-ana-123"}))).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "o login fica bloqueado junto");
}

/// Cabeçalhos de segurança em toda resposta, e nenhuma outra origem lê a API.
#[tokio::test]
async fn cabecalhos_de_seguranca_e_cors() {
    let (est, _d) = estado(None).await;
    let app = rotas(est);
    for caminho in ["/api/saude", "/api/clientes", "/qualquer-tela"] {
        let r = app.clone().oneshot(Request::builder().uri(caminho).body(Body::empty()).unwrap()).await.unwrap();
        let h = r.headers();
        assert_eq!(h["x-content-type-options"], "nosniff", "{caminho}");
        assert_eq!(h["x-frame-options"], "DENY", "{caminho}");
        assert_eq!(h["referrer-policy"], "no-referrer", "{caminho}");
        let csp = h["content-security-policy"].to_str().unwrap();
        assert!(csp.contains("frame-ancestors 'none'"), "{caminho}: {csp}");
        if !caminho.starts_with("/api/") {
            assert!(csp.contains("script-src 'self'") && csp.contains("object-src 'none'"), "{csp}");
        }
    }
    // pré-voo de outro site: sem Access-Control-Allow-Origin
    let r = app
        .clone()
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/clientes")
                .header("origin", "https://site-qualquer.example")
                .header("access-control-request-method", "GET")
                .header("access-control-request-headers", "authorization")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(r.headers().get("access-control-allow-origin").is_none(), "{:?}", r.headers());
    // erro de banco não vai com o SQL para quem pediu
    let e = backend::api::ErroApi::from(sqlx::Error::Protocol("SELECT segredo FROM tabela_interna".into()));
    assert!(!e.mensagem.contains("tabela_interna"), "{}", e.mensagem);
}

/// Trocar a senha pelo "esqueci" encerra tudo que dava acesso: sessões e chaves do MCP.
#[tokio::test]
async fn nova_senha_revoga_chaves_de_acesso() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let (_, criada) = req(&app, "POST", "/api/tokens-api", Some(&a), Some(json!({"nome": "notebook"}))).await;
    let chave = criada["chave"].as_str().unwrap().to_string();
    assert_eq!(mcp(&app, &chave, "tools/list", json!({})).await.0, StatusCode::OK);
    assert_eq!(req(&app, "POST", "/api/senha/esqueci", None, Some(json!({"email": "ana@a.com.br"}))).await.0, StatusCode::ACCEPTED);
    let corpo: String = sqlx::query_scalar("SELECT corpo FROM emails_sistema WHERE tipo = 'redefinir_senha' ORDER BY id DESC LIMIT 1").fetch_one(&est.pool).await.unwrap();
    let i = corpo.find("token=").unwrap() + 6;
    let token = &corpo[i..i + 64];
    let (s, v) = req(&app, "POST", "/api/senha/redefinir", None, Some(json!({"token": token, "senha": "senha-nova-da-ana-1"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(req(&app, "GET", "/api/eu", Some(&a), None).await.0, StatusCode::UNAUTHORIZED, "sessão antiga encerrada");
    assert_eq!(mcp(&app, &chave, "tools/list", json!({})).await.0, StatusCode::UNAUTHORIZED, "chave antiga revogada");
}

/// A chave do MCP tem validade; e deixa de valer quando o sócio zera o segundo fator da pessoa
/// ou desativa o acesso dela (e não volta ao reativar).
#[tokio::test]
async fn chave_de_acesso_vence_e_cai_com_o_acesso() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let esc: i64 = sqlx::query_scalar("SELECT escritorio_id FROM usuarios WHERE email = 'ana@a.com.br'").fetch_one(&est.pool).await.unwrap();
    let hash = backend::acesso::hash_senha("senha-da-bia-1234").unwrap();
    let bia: i64 = sqlx::query_scalar("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, 'Bia', 'bia@a.com.br', ?, 'analista') RETURNING id")
        .bind(esc)
        .bind(hash)
        .fetch_one(&est.pool)
        .await
        .unwrap();
    let (s, v) = req(&app, "POST", "/api/login", None, Some(json!({"email": "bia@a.com.br", "senha": "senha-da-bia-1234"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let b = v["token"].as_str().unwrap().to_string();
    let nova = |t: String| {
        let app = app.clone();
        async move {
            let (s, v) = req(&app, "POST", "/api/tokens-api", Some(&t), Some(json!({"nome": "notebook"}))).await;
            assert_eq!(s, StatusCode::OK, "{v}");
            v
        }
    };

    // validade: 90 dias a partir da criação, informada na lista
    let v = nova(a.clone()).await;
    let chave = v["chave"].as_str().unwrap().to_string();
    let (criado, expira): (String, String) = sqlx::query_as("SELECT criado_em, datetime(criado_em, '+90 days') FROM tokens_api WHERE id = ?").bind(v["id"].as_i64()).fetch_one(&est.pool).await.unwrap();
    assert_eq!(v["expira_em"], json!(expira), "criada em {criado}");
    assert_eq!(mcp(&app, &chave, "tools/list", json!({})).await.0, StatusCode::OK);
    sqlx::query("UPDATE tokens_api SET criado_em = datetime('now', '-91 days') WHERE id = ?").bind(v["id"].as_i64()).execute(&est.pool).await.unwrap();
    let (s, r) = mcp(&app, &chave, "tools/list", json!({})).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "chave vencida: {r}");
    let (_, lista) = req(&app, "GET", "/api/tokens-api", Some(&a), None).await;
    assert_eq!(lista.as_array().unwrap().len(), 0, "vencida sai da lista: {lista}");
    // a vencida não ocupa vaga no limite de chaves ativas
    for _ in 0..10 {
        nova(a.clone()).await;
    }

    // sócio zera o segundo fator da Bia: a chave dela cai
    let chave_b = nova(b.clone()).await["chave"].as_str().unwrap().to_string();
    assert_eq!(mcp(&app, &chave_b, "tools/list", json!({})).await.0, StatusCode::OK);
    assert_eq!(req(&app, "DELETE", &format!("/api/usuarios/{bia}/2fa"), Some(&a), None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(mcp(&app, &chave_b, "tools/list", json!({})).await.0, StatusCode::UNAUTHORIZED, "2FA zerado revoga");

    // sócio desativa e reativa a Bia: a chave criada antes não volta a valer
    let (_, v) = req(&app, "POST", "/api/login", None, Some(json!({"email": "bia@a.com.br", "senha": "senha-da-bia-1234"}))).await;
    let b = v["token"].as_str().unwrap().to_string();
    let chave_b = nova(b).await["chave"].as_str().unwrap().to_string();
    assert_eq!(req(&app, "PATCH", &format!("/api/usuarios/{bia}"), Some(&a), Some(json!({"ativo": false}))).await.0, StatusCode::NO_CONTENT);
    assert_eq!(req(&app, "PATCH", &format!("/api/usuarios/{bia}"), Some(&a), Some(json!({"ativo": true}))).await.0, StatusCode::NO_CONTENT);
    assert_eq!(mcp(&app, &chave_b, "tools/list", json!({})).await.0, StatusCode::UNAUTHORIZED, "desativar revoga");
}

/// Honorários (L8): o sócio cadastra, o analista só vê com a permissão, o cliente vê e paga pelo Pix
/// no portal, sem marcar como pago. Memória do PGDAS-D e DEFIS: só o escritório.
#[tokio::test]
async fn honorarios_por_papel_e_portal_do_cliente() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let a = configurar(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let c1 = demo["clientes"][0]["id"].as_i64().unwrap();
    let login = |email: &'static str, senha: &'static str| {
        let app = app.clone();
        async move { req(&app, "POST", "/api/login", None, Some(json!({"email": email, "senha": senha}))).await.1["token"].as_str().unwrap().to_string() }
    };
    let (_, analista) = req(&app, "POST", "/api/usuarios", Some(&a), Some(json!({"nome": "Davi", "email": "davi@a.com.br", "senha": "senha-do-davi-12", "papel": "analista"}))).await;
    req(&app, "POST", "/api/usuarios", Some(&a), Some(json!({"nome": "Carla", "email": "carla@padaria.com.br", "senha": "senha-da-carla-1", "papel": "cliente", "cliente_id": c1}))).await;
    let (d, c) = (login("davi@a.com.br", "senha-do-davi-12").await, login("carla@padaria.com.br", "senha-da-carla-1").await);

    let pix = json!({"chave": "00000000-0000-4000-8000-000000000001", "recebedor": "Escritório A", "cidade": "Curitiba"});
    assert_eq!(req(&app, "PUT", "/api/honorarios/pix", Some(&d), Some(pix.clone())).await.0, StatusCode::FORBIDDEN);
    assert_eq!(req(&app, "PUT", "/api/honorarios/pix", Some(&a), Some(pix)).await.0, StatusCode::OK);
    let cadastro = json!({"valor": "1.250,00", "dia_vencimento": 10, "inicio": "2026-01", "reajuste": "fixo", "percentual": "5", "mes_reajuste": 1});
    assert_eq!(req(&app, "PUT", &format!("/api/clientes/{c1}/honorario"), Some(&d), Some(cadastro.clone())).await.0, StatusCode::FORBIDDEN);
    let (s, v) = req(&app, "PUT", &format!("/api/clientes/{c1}/honorario"), Some(&a), Some(cadastro)).await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // sem a permissão o analista não vê; com ela, vê e marca o pagamento, mas não cadastra
    assert_eq!(req(&app, "GET", "/api/honorarios", Some(&d), None).await.0, StatusCode::FORBIDDEN);
    let id = analista["id"].as_i64().unwrap();
    assert_eq!(req(&app, "PUT", &format!("/api/usuarios/{id}/honorarios"), Some(&a), Some(json!({"ve_honorarios": true}))).await.0, StatusCode::OK);
    let (s, carteira) = req(&app, "GET", "/api/honorarios", Some(&d), None).await;
    assert_eq!(s, StatusCode::OK, "{carteira}");
    let b = carteira["cobrancas"].as_array().unwrap().iter().find(|b| b["cliente_id"] == c1).unwrap().clone();
    assert!(b["pix"].as_str().unwrap().starts_with("000201"));
    assert!(b["whatsapp_url"].as_str().unwrap().starts_with("https://wa.me/"));

    // o cliente vê a cobrança com o QR code e não marca como pago
    let (s, minhas) = req(&app, "GET", &format!("/api/clientes/{c1}/cobrancas"), Some(&c), None).await;
    assert_eq!(s, StatusCode::OK, "{minhas}");
    assert!(minhas[0]["qr_svg"].as_str().is_some_and(|q| q.contains("<svg")));
    assert!(minhas[0]["whatsapp_url"].is_null());
    let paga = format!("/api/clientes/{c1}/cobrancas/{}/paga", b["id"]);
    assert_eq!(req(&app, "POST", &paga, Some(&c), Some(json!({"paga": true}))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(req(&app, "GET", "/api/honorarios", Some(&c), None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(req(&app, "POST", &paga, Some(&d), Some(json!({"paga": true}))).await.0, StatusCode::OK);

    // memória do PGDAS-D e DEFIS: o escritório baixa, o cliente final não
    let (s, m) = req(&app, "GET", &format!("/api/clientes/{c1}/pgdas?competencia=2026-11"), Some(&d), None).await;
    assert_eq!(s, StatusCode::OK, "{m}");
    assert_eq!(m["previa"], true);
    assert!(m["campos"].as_array().is_some_and(|c| c.iter().any(|x| x["campo"] == "Total do DAS")));
    for u in [format!("/api/clientes/{c1}/pgdas?competencia=2026-11"), format!("/api/clientes/{c1}/defis/exportar?ano=2026")] {
        assert_eq!(req(&app, "GET", &u, Some(&c), None).await.0, StatusCode::FORBIDDEN, "{u}");
    }
    let (s, _) = req(&app, "GET", &format!("/api/clientes/{c1}/defis/exportar?ano=2026&formato=pdf"), Some(&a), None).await;
    assert_eq!(s, StatusCode::OK);
}
