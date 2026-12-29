//! Avaliações do fechamento: rodam a cada `cargo test` e medem as duas
//! promessas da Ledvia.
//! 1. Números: 100% dos números da explicação vêm do motor.
//! 2. Repetição: um mês não repete o texto do mês anterior; o que persiste
//!    aparece como recorrente e a IA recebe a memória do mês passado.
//!
//! Também cobre a carteira do escritório e os avisos ao cliente.

use std::collections::HashSet;
use std::sync::Arc;

use anthropic::transport::mock::MockHttpClient;
use anthropic::types::beta::messages::BetaMessage;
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
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("av.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let cofre = dados::cofre::Cofre::com_chave(&[6; 32]);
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
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

async fn socio(app: &Router) -> String {
    let (_, v) = req(
        app,
        "POST",
        "/api/configuracao-inicial",
        None,
        Some(json!({"escritorio": "Escritório Teste", "nome": "Sócia", "email": "socia@t.com.br", "senha": "senha-bem-longa"})),
    )
    .await;
    v["token"].as_str().unwrap().to_string()
}

fn textos(f: &Value, campo: &str, chaves: &[&str]) -> HashSet<String> {
    f["explicacao"][campo]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| if chaves.is_empty() { x.as_str().unwrap().to_string() } else { chaves.iter().map(|k| x[*k].as_str().unwrap_or("")).collect::<Vec<_>>().join("|") })
        .collect()
}

#[tokio::test]
async fn avaliacao_numeros_e_repeticao_no_ano_todo() {
    let (est, _d) = estado(None).await;
    let app = rotas(est);
    let t = socio(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&t), None).await;
    let (mut numeros, mut conferidos, mut alertas, mut repetidos, mut recorrentes) = (0u64, 0u64, 0usize, 0usize, 0usize);
    for c in demo["clientes"].as_array().unwrap() {
        let id = c["id"].as_i64().unwrap();
        let mut anterior: Option<Value> = None;
        for m in 2..=11 {
            let comp = format!("2026-{m:02}");
            let (s, f) = req(&app, "POST", &format!("/api/clientes/{id}/fechamentos"), Some(&t), Some(json!({"competencia": comp}))).await;
            assert_eq!(s, StatusCode::OK, "{f}");
            numeros += f["verificacao"]["total"].as_u64().unwrap();
            conferidos += f["verificacao"]["verificados"].as_u64().unwrap();
            assert_eq!(f["verificacao"]["nao_verificados"], json!([]), "cliente {id} {comp}");
            assert!(f["verificacao"]["regras"].is_null(), "o texto do motor não quebra regra da IA: {id} {comp} {}", f["verificacao"]);
            if let Some(a) = &anterior {
                let (atual, antes) = (textos(&f, "alertas", &["titulo", "detalhe"]), textos(a, "alertas", &["titulo", "detalhe"]));
                alertas += atual.len();
                repetidos += atual.intersection(&antes).count();
                recorrentes += atual.iter().filter(|x| x.contains("Ponto recorrente")).count();
                let (p, pa) = (textos(&f, "perguntas_para_o_cliente", &[]), textos(a, "perguntas_para_o_cliente", &[]));
                assert_eq!(p.intersection(&pa).count(), 0, "pergunta repetida igual em {comp}: {p:?}");
            }
            anterior = Some(f);
        }
    }
    println!("avaliação: {conferidos}/{numeros} números conferidos; {repetidos}/{alertas} alertas repetidos; {recorrentes} marcados como recorrentes");
    assert_eq!(numeros, conferidos, "todo número vem do motor");
    assert_eq!(repetidos, 0, "nenhum alerta repete o texto do mês anterior");
    assert!(recorrentes > 0, "a demo tem pontos que persistem entre meses");
}

#[tokio::test]
async fn ia_recebe_a_memoria_do_mes_anterior() {
    let api = MockHttpClient::new();
    let exp = |titulo: &str| {
        json!({
            "resumo_executivo": "Mês analisado.",
            "destaques": [],
            "alertas": [{"severidade": "media", "titulo": titulo, "detalhe": "Ver detalhes.", "acao_sugerida": "Cobrar."}],
            "perguntas_para_o_cliente": ["Os títulos vencidos já foram cobrados?"],
            "pendencias": []
        })
        .to_string()
    };
    api.push_message(BetaMessage::mock(exp("Recebíveis vencidos")));
    api.push_message(BetaMessage::mock(exp("Recebíveis vencidos persistem")));
    let (est, _d) = estado(Some(Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() })).await;
    let app = rotas(est);
    let t = socio(&app).await;
    req(&app, "POST", "/api/demo", Some(&t), None).await;
    for comp in ["2026-10", "2026-11"] {
        let (s, f) = req(&app, "POST", "/api/clientes/1/fechamentos", Some(&t), Some(json!({"competencia": comp}))).await;
        assert_eq!(s, StatusCode::OK, "{f}");
    }
    let pedido = |i: usize| api.requests()[i].json()["messages"][0]["content"].to_string();
    assert!(!pedido(0).contains("Memória do mês anterior"), "outubro não tem fechamento anterior");
    let nov = pedido(1);
    assert!(nov.contains("Memória do mês anterior (outubro de 2026)"), "{nov}");
    assert!(nov.contains("- Recebíveis vencidos") && nov.contains("- Os títulos vencidos já foram cobrados?"));
}

#[tokio::test]
async fn carteira_e_avisos_do_fechamento_revisado() {
    let (est, _d) = estado(None).await;
    let pool = est.pool.clone();
    let app = rotas(est);
    let t = socio(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&t), None).await;
    let id = demo["clientes"][0]["id"].as_i64().unwrap();

    let (s, c) = req(&app, "GET", "/api/carteira", Some(&t), None).await;
    assert_eq!(s, StatusCode::OK);
    let linhas = c.as_array().unwrap();
    assert_eq!(linhas.len(), 4);
    assert!(linhas.windows(2).all(|w| w[0]["prioridade"].as_i64() >= w[1]["prioridade"].as_i64()));
    let comp = linhas.iter().find(|l| l["cliente_id"] == id).unwrap()["competencia"].as_str().unwrap().to_string();

    let (s, _) = req(
        &app,
        "POST",
        "/api/usuarios",
        Some(&t),
        Some(json!({"nome": "Dona Rosa", "email": "rosa@padaria.com.br", "senha": "senha-da-rosa-1", "papel": "cliente", "cliente_id": id})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    req(&app, "POST", &format!("/api/clientes/{id}/fechamentos"), Some(&t), Some(json!({"competencia": comp}))).await;
    let (s, r) = req(&app, "POST", &format!("/api/clientes/{id}/fechamentos/{comp}/revisao"), Some(&t), Some(json!({"confirmar_pendencias": true}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["status"], "revisado");
    assert_eq!(r["avisos_enfileirados"], 1);
    // reabrir antes de o e-mail sair: o cliente não é chamado para um mês que não está mais disponível
    let revisao = format!("/api/clientes/{id}/fechamentos/{comp}/revisao");
    let pendentes = || sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM avisos WHERE status = 'pendente'").fetch_one(&pool);
    assert_eq!(pendentes().await.unwrap(), 1);
    assert_eq!(req(&app, "DELETE", &revisao, Some(&t), None).await.0, StatusCode::OK);
    assert_eq!(pendentes().await.unwrap(), 0, "o aviso pendente continuou na fila depois de reabrir");
    let (s, r) = req(&app, "POST", &revisao, Some(&t), Some(json!({"confirmar_pendencias": true}))).await;
    assert_eq!((s, r["avisos_enfileirados"].as_i64()), (StatusCode::OK, Some(1)), "aprovar de novo avisa de novo");
    let (_, avisos) = req(&app, "GET", &format!("/api/clientes/{id}/avisos"), Some(&t), None).await;
    assert_eq!(avisos[0]["destino"], "rosa@padaria.com.br");
    assert_eq!(avisos[0]["status"], "pendente");

    // com o fechamento revisado, o sinal de fechamento some da carteira
    let (_, c) = req(&app, "GET", "/api/carteira", Some(&t), None).await;
    let l = c.as_array().unwrap().iter().find(|l| l["cliente_id"] == id).unwrap().clone();
    assert_eq!(l["fechamento"], "revisado");
    assert!(!l["sinais"].as_array().unwrap().iter().any(|s| s["texto"].as_str().unwrap().contains("Fechamento")));

    // o cliente final não vê a carteira nem os avisos do escritório
    let (_, sessao) = req(&app, "POST", "/api/login", None, Some(json!({"email": "rosa@padaria.com.br", "senha": "senha-da-rosa-1"}))).await;
    let rosa = sessao["token"].as_str().unwrap();
    assert_eq!(req(&app, "GET", "/api/carteira", Some(rosa), None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{id}/avisos"), Some(rosa), None).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn operacao_so_para_o_socio() {
    let (est, _d) = estado(None).await;
    let app = rotas(est);
    let t = socio(&app).await;
    req(&app, "POST", "/api/demo", Some(&t), None).await;
    let (s, op) = req(&app, "GET", "/api/operacao?conferir=1", Some(&t), None).await;
    assert_eq!(s, StatusCode::OK, "{op}");
    assert_eq!(op["clientes"], 4);
    assert!(op["lancamentos"].as_i64().unwrap() > 300);
    assert!(op["ingestoes_24h"]["sucesso"].as_i64().unwrap() >= 3);
    assert_eq!(op["agregado"]["divergencias"], 0, "o agregado mensal bate com os lançamentos");
    assert_eq!(op["sessoes_ativas"], 1);
    assert_eq!(op["valor"]["fechamentos_revisados"], 0);
    assert_eq!(op["valor"]["ia_30d"]["chamadas"], 0);
    assert_eq!(op["valor"]["ia_30d"]["custo_estimado_usd"], 0.0);

    req(
        &app,
        "POST",
        "/api/usuarios",
        Some(&t),
        Some(json!({"nome": "Ana Analista", "email": "ana@t.com.br", "senha": "senha-da-ana-123", "papel": "analista"})),
    )
    .await;
    let (_, s2) = req(&app, "POST", "/api/login", None, Some(json!({"email": "ana@t.com.br", "senha": "senha-da-ana-123"}))).await;
    assert_eq!(req(&app, "GET", "/api/operacao", s2["token"].as_str(), None).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn quem_e_afetado_pelas_regras_de_2027() {
    let (est, _d) = estado(None).await;
    let app = rotas(est);
    let t = socio(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&t), None).await;
    let id = demo["clientes"][0]["id"].as_i64().unwrap();
    let (s, p) = req(&app, "GET", "/api/escritorio/afetados", Some(&t), None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["competencia"], "2027-01");
    let regras = p["regras"].as_array().unwrap();
    assert!(regras.iter().any(|r| r["regra"] == 19) && regras.iter().any(|r| r["regra"] == 44));
    let janela = regras.iter().find(|r| r["caso"] == "janela_12m").unwrap();
    let afetados = janela["afetados"].as_array().unwrap();
    assert!(!afetados.is_empty());
    for a in afetados {
        let e = &a["efeito"];
        if e["calculada"] == true {
            assert_eq!(e["diferenca_centavos"].as_i64().unwrap(), e["com_centavos"].as_i64().unwrap() - e["sem_centavos"].as_i64().unwrap());
            assert!(e["conta"].as_array().unwrap().last().unwrap().as_str().unwrap().starts_with("Diferença = "));
        } else {
            assert!(e["motivo"].as_str().is_some_and(|m| !m.is_empty()));
        }
    }
    let (s, _) = req(&app, "GET", "/api/escritorio/afetados?competencia=2026-11", Some(&t), None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // o cliente final não vê a carteira afetada
    req(
        &app,
        "POST",
        "/api/usuarios",
        Some(&t),
        Some(json!({"nome": "Dona Rosa", "email": "rosa2@padaria.com.br", "senha": "senha-da-rosa-1", "papel": "cliente", "cliente_id": id})),
    )
    .await;
    let (_, sessao) = req(&app, "POST", "/api/login", None, Some(json!({"email": "rosa2@padaria.com.br", "senha": "senha-da-rosa-1"}))).await;
    let rosa = sessao["token"].as_str().unwrap();
    assert_eq!(req(&app, "GET", "/api/escritorio/afetados", Some(rosa), None).await.0, StatusCode::FORBIDDEN);
}
