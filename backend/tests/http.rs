//! Testes de fumaça da API HTTP (sem rede e sem chave de API).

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
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("api.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let cofre = dados::cofre::Cofre::com_chave(&[9; 32]);
    (Arc::new(Estado { pool, pool_leitura, cofre, ia, armazem: dados::armazem::Armazem::memoria() }), dir)
}

async fn chamar(app: &Router, metodo: &str, uri: &str, corpo: Option<Value>) -> (StatusCode, String) {
    let mut req = Request::builder().method(metodo).uri(uri);
    let body = match corpo {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

async fn json_de(app: &Router, metodo: &str, uri: &str, corpo: Option<Value>) -> (StatusCode, Value) {
    let (s, t) = chamar(app, metodo, uri, corpo).await;
    (s, serde_json::from_str(&t).unwrap_or(Value::Null))
}

/// Rotas com o token de sessão em toda requisição.
fn com_token(app: Router, token: &str) -> Router {
    let valor = axum::http::HeaderValue::from_str(&format!("Bearer {token}")).unwrap();
    app.layer(axum::middleware::map_request(move |mut req: Request<Body>| {
        let v = valor.clone();
        async move {
            req.headers_mut().entry(axum::http::header::AUTHORIZATION).or_insert(v);
            Ok::<_, std::convert::Infallible>(req)
        }
    }))
}

/// Faz a configuração inicial (escritório + sócio) e devolve as rotas já logadas.
async fn logado(est: Arc<Estado>) -> Router {
    let base = rotas(est);
    let (s, sessao) = json_de(
        &base,
        "POST",
        "/api/configuracao-inicial",
        Some(json!({"escritorio": "Escritório Teste", "nome": "Sócia", "email": "socia@teste.com.br", "senha": "senha-bem-longa"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{sessao}");
    com_token(base, sessao["token"].as_str().unwrap())
}

#[tokio::test]
async fn fluxo_completo_sem_ia() {
    let (est, _d) = estado(None).await;
    let app = logado(est).await;

    let (s, saude) = json_de(&app, "GET", "/api/saude", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(saude["ok"], true);
    assert!(saude["modelo"].is_string());

    let (s, demo) = json_de(&app, "POST", "/api/demo", None).await;
    assert_eq!(s, StatusCode::OK, "{demo}");
    let clientes = demo["clientes"].as_array().unwrap();
    assert_eq!(clientes.len(), 4);
    let id = clientes[0]["id"].as_i64().unwrap();
    for campo in ["id", "nome", "cnpj", "regime_tributario", "segmento"] {
        assert!(clientes[0].get(campo).is_some(), "Cliente sem {campo}");
    }

    let (s, r) = json_de(&app, "GET", &format!("/api/clientes/{id}/resumo"), None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    // padrão = último mês FECHADO com dados (o mês corrente é parcial)
    let mes_atual = chrono::Local::now().format("%Y-%m").to_string();
    assert!(r["competencia"].as_str().unwrap() < mes_atual.as_str(), "{r}");
    for campo in ["receita", "despesa", "resultado", "margem", "caixa_entradas", "caixa_saidas", "a_receber_vencido", "a_pagar_vencido"] {
        assert!(r[campo].is_number(), "resumo sem {campo}: {r}");
    }
    assert!(r["serie"].as_array().unwrap().len() >= 11, "{r}");
    assert!(r["qualidade"]["sem_categoria"].is_number());

    let (_, r11) = json_de(&app, "GET", &format!("/api/clientes/{id}/resumo?competencia=2026-11"), None).await;
    assert_eq!(r11["competencia"], "2026-11");
    assert!(r11["margem"].as_f64().unwrap().abs() < 1.0, "margem deve ser fração");

    // fechamento offline (regras)
    let (s, f) = json_de(&app, "POST", &format!("/api/clientes/{id}/fechamentos"), Some(json!({"competencia": "2026-11"}))).await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert_eq!(f["gerado_por"], "regras");
    assert_eq!(f["competencia"], "2026-11");
    let m = &f["metricas"];
    assert!(m["dre"].as_array().unwrap().iter().any(|l| l["grupo"] == "receita_bruta"));
    for campo in ["resultado", "margem"] {
        assert!(m[campo].is_number());
    }
    assert!(m["caixa"]["saldo"].is_number());
    assert!(m["a_receber_vencido"]["qtd"].is_number());
    assert!(m["notas_vs_receita"]["diferenca"].is_number());
    assert!(m["qualidade"]["duplicidades_suspeitas"].is_number());
    let e = &f["explicacao"];
    assert!(e["resumo_executivo"].as_str().unwrap().len() > 20);
    assert!(!e["alertas"].as_array().unwrap().is_empty());
    assert!(["alta", "media", "baixa"].contains(&e["alertas"][0]["severidade"].as_str().unwrap()));
    // regerar não duplica
    json_de(&app, "POST", &format!("/api/clientes/{id}/fechamentos"), Some(json!({"competencia": "2026-11"}))).await;
    let (_, lista) = json_de(&app, "GET", &format!("/api/clientes/{id}/fechamentos"), None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1);

    // fontes e ingestões
    let (_, cat) = json_de(&app, "GET", "/api/fontes/catalogo", None).await;
    assert_eq!(cat.as_array().unwrap().len(), 7);
    let (_, fontes) = json_de(&app, "GET", &format!("/api/clientes/{id}/fontes"), None).await;
    assert_eq!(fontes.as_array().unwrap().len(), 3);
    let (_, ings) = json_de(&app, "GET", &format!("/api/clientes/{id}/ingestoes"), None).await;
    assert_eq!(ings[0]["status"], "sucesso");
    assert!(ings[0]["padronizados"].is_object());

    // fonte de API: credenciais obrigatórias e nunca devolvidas
    let (s, erro) = json_de(&app, "POST", &format!("/api/clientes/{id}/fontes"), Some(json!({"tipo": "omie", "nome": "Omie", "config": {}}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(erro["erro"].is_string());
    let (s, fonte) = json_de(
        &app,
        "POST",
        &format!("/api/clientes/{id}/fontes"),
        Some(json!({"tipo": "omie", "nome": "Omie", "config": {"app_key": "k", "app_secret": "segredo"}})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert!(!fonte.to_string().contains("segredo"));

    // erros JSON
    let (s, e404) = json_de(&app, "GET", "/api/clientes/999/resumo", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(e404["erro"].is_string());
}

#[tokio::test]
async fn upload_multipart_csv() {
    let (est, _d) = estado(None).await;
    let app = logado(est).await;
    let (_, cli) = json_de(&app, "POST", "/api/clientes", Some(json!({"nome": "Loja Teste", "cnpj": "11.111.111/0001-11"}))).await;
    let id = cli["id"].as_i64().unwrap();
    let csv = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../dados/exemplos/lancamentos_modelo.csv")).unwrap();
    let fronteira = "XYZfronteira";
    let mut corpo = Vec::new();
    corpo.extend_from_slice(
        format!("--{fronteira}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"lancamentos.csv\"\r\nContent-Type: text/csv\r\n\r\n").as_bytes(),
    );
    corpo.extend_from_slice(&csv);
    corpo.extend_from_slice(format!("\r\n--{fronteira}--\r\n").as_bytes());
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/clientes/{id}/arquivos"))
        .header("content-type", format!("multipart/form-data; boundary={fronteira}"))
        .body(Body::from(corpo))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let ing: Value = serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(ing["status"], "sucesso", "{ing}");
    assert_eq!(ing["fonte_tipo"], "planilha");
    assert_eq!(ing["brutos_novos"], 7);
    assert_eq!(ing["padronizados"]["lancamentos"], 7);
}

/// Vários XML num pedido só viram uma leitura, e a tela das notas compara com a receita.
#[tokio::test]
async fn notas_fiscais_em_lote() {
    let (est, _d) = estado(None).await;
    let app = logado(est).await;
    let (_, cli) = json_de(&app, "POST", "/api/clientes", Some(json!({"nome": "Loja Fictícia", "cnpj": "90.000.001/0001-38"}))).await;
    let id = cli["id"].as_i64().unwrap();
    let nota = |n: u32, valor: &str| {
        let ch = format!("3526119000000100013855001{n:09}1000000010");
        format!(
            "<nfeProc><NFe><infNFe Id=\"NFe{ch}\"><ide><mod>55</mod><nNF>{n}</nNF><dhEmi>2026-11-0{n}T10:00:00-03:00</dhEmi><tpNF>1</tpNF></ide>\
             <emit><CNPJ>90000001000138</CNPJ></emit><dest><CNPJ>90000002000182</CNPJ><xNome>Comprador</xNome></dest>\
             <det><prod><CFOP>5102</CFOP><vProd>{valor}</vProd></prod></det></infNFe></NFe><protNFe><infProt><cStat>100</cStat></infProt></protNFe></nfeProc>"
        )
    };
    let enviar = |arquivos: Vec<(&'static str, String)>| {
        let f = "XYZfronteira";
        let mut corpo: String = arquivos.iter().map(|(nome, x)| format!("--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"{nome}\"\r\n\r\n{x}\r\n")).collect();
        corpo.push_str(&format!("--{f}--\r\n"));
        let req = Request::builder()
            .method("POST")
            .uri(format!("/api/clientes/{id}/arquivos"))
            .header("content-type", format!("multipart/form-data; boundary={f}"))
            .body(Body::from(corpo))
            .unwrap();
        let app = app.clone();
        async move {
            let r = app.oneshot(req).await.unwrap();
            let s = r.status();
            (s, serde_json::from_slice::<Value>(&r.into_body().collect().await.unwrap().to_bytes()).unwrap())
        }
    };
    let (s, ing) = enviar(vec![("1.xml", nota(1, "100.00")), ("2.xml", nota(2, "250.50")), ("ruim.xml", "<a>".into())]).await;
    assert_eq!((s, ing["status"].as_str(), ing["padronizados"]["notas_fiscais"].as_i64()), (StatusCode::OK, Some("sucesso"), Some(2)), "{ing}");
    assert!(ing["avisos"][0].as_str().unwrap().contains("ruim.xml"), "{ing}");
    let (s, d) = json_de(&app, "GET", &format!("/api/clientes/{id}/notas?competencia=2026-11"), None).await;
    assert_eq!((s, d["resumo"]["notas_centavos"].as_i64(), d["resumo"]["sem_lancamento_centavos"].as_i64()), (StatusCode::OK, Some(35_050), Some(35_050)), "{d}");
    assert_eq!(json_de(&app, "GET", &format!("/api/clientes/{id}/notas?competencia=x"), None).await.0, StatusCode::BAD_REQUEST);
    // vários arquivos de uma vez só para notas
    let (s, e) = enviar(vec![("a.csv", "x".into()), ("b.csv", "y".into())]).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{e}");
}

/// DAS com as receitas separadas: a rota, a oportunidade na carteira e o que a IA recebe dizem o mesmo valor.
#[tokio::test]
async fn das_com_receitas_separadas() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (s, d) = json_de(&app, "GET", "/api/clientes/1/simples/separado?competencia=2026-11", None).await;
    assert_eq!(s, StatusCode::OK, "{d}");
    let m = &d["mes"];
    let v = |k: &str| m[k].as_i64().unwrap();
    assert_eq!((m["situacao"].as_str(), v("cheio_centavos") - v("fora_centavos")), (Some("pago_a_mais"), v("separado_centavos")), "{m}");
    let a_mais = d["historico"]["a_mais_centavos"].as_i64().unwrap();
    assert!(a_mais > 100_000, "{}", d["historico"]);
    // a carteira usa o último mês fechado, que depende da data de hoje: compara com o histórico desse mês
    let (_, b) = json_de(&app, "GET", "/api/clientes/1/contabil/balancete", None).await;
    let padrao = b["ate"].as_str().unwrap().to_string();
    let (_, dp) = json_de(&app, "GET", &format!("/api/clientes/1/simples/separado?competencia={padrao}"), None).await;
    let a_mais = dp["historico"]["a_mais_centavos"].as_i64().unwrap();
    let (_, l) = json_de(&app, "GET", "/api/oportunidades", None).await;
    let o = l["itens"].as_array().unwrap().iter().find(|o| o["tipo"] == "das_a_mais").unwrap();
    assert_eq!((o["valor_centavos"].as_i64(), l["totais"]["imposto_centavos"].as_i64()), (Some(a_mais), Some(a_mais)));
    // empresa sem nota com itens: nulo; competência inválida: 400
    assert_eq!(json_de(&app, "GET", "/api/clientes/2/simples/separado?competencia=2026-11", None).await, (StatusCode::OK, Value::Null));
    assert_eq!(json_de(&app, "GET", "/api/clientes/1/simples/separado?competencia=x", None).await.0, StatusCode::BAD_REQUEST);
}

/// A data de abertura vai e volta pelo cadastro, e data errada não cria o cliente.
#[tokio::test]
async fn data_de_abertura_no_cadastro() {
    let (est, _d) = estado(None).await;
    let app = logado(est).await;
    let (s, v) = json_de(&app, "POST", "/api/clientes", Some(json!({"nome": "Loja Nova", "data_abertura": "2026-13-01"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    let (_, lista) = json_de(&app, "GET", "/api/clientes", None).await;
    assert!(lista.as_array().unwrap().iter().all(|c| c["nome"] != "Loja Nova"), "{lista}");
    let (s, cli) = json_de(&app, "POST", "/api/clientes", Some(json!({"nome": "Loja Nova", "data_abertura": "2026-05-10"}))).await;
    assert_eq!((s, cli["data_abertura"].as_str()), (StatusCode::CREATED, Some("2026-05-10")), "{cli}");
    let id = cli["id"].as_i64().unwrap();
    let (s, cli) = json_de(&app, "PATCH", &format!("/api/clientes/{id}"), Some(json!({"data_abertura": "2026-04-01"}))).await;
    assert_eq!((s, cli["data_abertura"].as_str()), (StatusCode::OK, Some("2026-04-01")), "{cli}");
    let (s, cli) = json_de(&app, "PATCH", &format!("/api/clientes/{id}"), Some(json!({"data_abertura": ""}))).await;
    assert_eq!((s, cli["data_abertura"].clone()), (StatusCode::OK, Value::Null), "{cli}");
}

/// Pergunta direta (um indicador, um mês): o motor responde na hora, sem IA.
#[tokio::test]
async fn pergunta_direta_e_respondida_pelo_motor_sem_ia() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (_, r) = json_de(&app, "GET", "/api/clientes/1/resumo", None).await;
    let receita = r["receita"].as_f64().unwrap();
    let (s, texto) = chamar(&app, "POST", "/api/chat", Some(json!({"cliente_id": 1, "mensagens": [{"role": "user", "content": "Qual foi a receita?"}]}))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(texto.contains("\"ferramenta\":\"resposta_direta\""), "{texto}");
    assert!(texto.contains("\"origem\":\"motor\""), "{texto}");
    assert!(texto.contains(&motor::simples::brl(receita)), "{texto}");
    assert!(texto.contains("\"nao_verificados\":[]"), "todos os números vêm do motor: {texto}");
    assert!(!texto.contains("event: erro"), "{texto}");
    // "Vai faltar caixa?" sem IA: previsão de 13 semanas do motor
    let (_, texto) = chamar(&app, "POST", "/api/chat", Some(json!({"cliente_id": 1, "mensagens": [{"role": "user", "content": "Vai faltar caixa nas próximas semanas?"}]}))).await;
    assert!(texto.contains("prever_caixa") && texto.contains("\"origem\":\"motor\""), "{texto}");
    let usos: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM uso_ia").fetch_one(&est.pool).await.unwrap();
    assert_eq!(usos, 0);
    let modelo: String = sqlx::query_scalar("SELECT modelo FROM conversas").fetch_one(&est.pool).await.unwrap();
    assert_eq!(modelo, "motor");
    // pedido de análise segue para a IA (aqui desligada)
    // "Por que…" sem IA: o motor decompõe a variação em causas.
    let (_, texto) = chamar(&app, "POST", "/api/chat", Some(json!({"cliente_id": 1, "mensagens": [{"role": "user", "content": "Por que o resultado mudou?"}]}))).await;
    assert!(texto.contains("explicar_variacao") && texto.contains("\"origem\":\"motor\""), "{texto}");
    assert!(!texto.contains("event: erro"), "{texto}");
    // O que só a IA faz continua pedindo a chave.
    let (_, texto) = chamar(&app, "POST", "/api/chat", Some(json!({"cliente_id": 1, "mensagens": [{"role": "user", "content": "Como posso melhorar a margem?"}]}))).await;
    assert!(texto.contains("event: erro") && texto.contains("perguntas diretas"), "{texto}");
}

#[tokio::test]
async fn chat_sem_ia_emite_erro_e_fim() {
    let (est, _d) = estado(None).await;
    let app = logado(est).await;
    let (s, texto) = chamar(
        &app,
        "POST",
        "/api/chat",
        Some(json!({"cliente_id": null, "mensagens": [{"role": "user", "content": "Oi"}]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(texto.contains("event: erro"), "{texto}");
    assert!(texto.contains("ANTHROPIC_API_KEY"));
    assert!(texto.contains("event: fim"));
}

#[tokio::test]
async fn agente_usa_ferramenta_sql_com_escopo() {
    let api = MockHttpClient::new();
    let chamada = BetaToolUseBlockParam::builder()
        .id("toolu_1")
        .name("consultar_sql")
        .input(json!({"sql": "SELECT COUNT(*) AS n FROM lancamentos"}))
        .build();
    api.push_message_stream(BetaMessage::mock([chamada]));
    api.push_message_stream(BetaMessage::mock("A empresa tem **muitos** lançamentos."));
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (est, _d) = estado(Some(ia)).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;

    let (s, texto) = chamar(
        &app,
        "POST",
        "/api/chat",
        Some(json!({"cliente_id": 1, "mensagens": [{"role": "user", "content": "Quantos lançamentos?"}]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(texto.contains("event: passo"), "{texto}");
    assert!(texto.contains("\"ferramenta\":\"consultar_sql\""), "{texto}");
    assert!(texto.contains("event: resposta"), "{texto}");
    assert!(texto.contains("muitos"));
    // o texto chega aos poucos (rascunho) antes da resposta conferida
    let parcial = texto.find("event: parcial").expect("texto transmitido");
    assert!(parcial < texto.find("event: resposta").unwrap(), "{texto}");
    assert!(texto.trim_end().ends_with("data: {}") || texto.contains("event: fim"));

    // a requisição usa o beta de fallback, effort e pensamento adaptativo
    let req = api.requests()[0].json();
    assert_eq!(req["model"], "claude-opus-5-5");
    assert_eq!(req["fallbacks"], "default");
    assert_eq!(req["thinking"]["type"], "adaptive");
    assert_eq!(req["output_config"]["effort"], "medium");
    // 12 de leitura (inclui analisar_fpa, calcular, comparar_notas, estimar_das, simular_cenario, explicar_variacao, prever_caixa e comparar_cnae) + 4 que só propõem (usuário do escritório)
    let nomes: Vec<&str> = req["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(nomes.len(), 16, "{nomes:?}");
    assert!(nomes.contains(&"propor_reclassificacao"));
    // cada chamada à IA fica registrada (tokens para custo)
    let usos: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM uso_ia WHERE origem = 'chat'").fetch_one(&est.pool).await.unwrap();
    assert_eq!(usos, 2);
    let (parada, ferramentas, referencia): (Option<String>, Option<String>, Option<String>) =
        sqlx::query_as("SELECT parada, ferramentas, referencia FROM uso_ia WHERE origem = 'chat' ORDER BY id LIMIT 1").fetch_one(&est.pool).await.unwrap();
    assert_eq!(parada.as_deref(), Some("tool_use"));
    assert_eq!(ferramentas.as_deref(), Some("[\"consultar_sql\"]"));
    assert!(referencia.unwrap().starts_with("conversa:"));
    // segunda chamada devolve o resultado da ferramenta
    let req2 = api.requests()[1].json();
    let ultimo = req2["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(ultimo["content"][0]["type"], "tool_result");

    // auditoria com o SQL reescrito pelo escopo do cliente
    let sql: String = sqlx::query_scalar("SELECT sql_executado FROM perguntas WHERE ferramenta = 'consultar_sql'")
        .fetch_one(&est.pool)
        .await
        .unwrap();
    assert!(sql.contains("cliente_id = 1"), "{sql}");
}

#[tokio::test]
async fn agente_propoe_e_so_o_contador_executa() {
    let api = MockHttpClient::new();
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (est, _d) = estado(Some(ia)).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (categoria, nome): (i64, String) =
        sqlx::query_as("SELECT id, nome FROM categorias WHERE cliente_id = 1 AND grupo_dre = 'despesas_operacionais' ORDER BY id LIMIT 1").fetch_one(&est.pool).await.unwrap();

    // a IA propõe mover a conta e, na mesma rodada, uma proposta inválida (grupo inexistente)
    let boa = BetaToolUseBlockParam::builder()
        .id("toolu_1")
        .name("propor_reclassificacao")
        .input(json!({"cliente_id": null, "categoria_id": categoria, "grupo": "custos", "motivo": "É insumo da produção."}))
        .build();
    let ruim = BetaToolUseBlockParam::builder()
        .id("toolu_2")
        .name("propor_reclassificacao")
        .input(json!({"cliente_id": null, "categoria_id": categoria, "grupo": "grupo_inventado", "motivo": "x"}))
        .build();
    api.push_message_stream(BetaMessage::mock([boa, ruim]));
    api.push_message_stream(BetaMessage::mock("Deixei a proposta aguardando a sua aprovação."));
    let (s, texto) = chamar(&app, "POST", "/api/chat", Some(json!({"cliente_id": 1, "mensagens": [{"role": "user", "content": "Essa conta não é custo?"}]}))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(texto.contains("\"proposta\""), "{texto}");
    // a IA ouve o que aconteceu: uma pendente, outra recusada pela validação
    let resultados = api.requests()[1].json()["messages"].as_array().unwrap().last().unwrap()["content"].clone();
    assert!(resultados[0]["content"].to_string().contains("Nada foi executado"), "{resultados}");
    assert_eq!(resultados[1]["is_error"], true);
    assert!(resultados[1]["content"].to_string().contains("não existe"));

    // nada mudou ainda
    let grupo = |pool: sqlx::SqlitePool| async move {
        sqlx::query_scalar::<_, String>("SELECT grupo_dre FROM categorias WHERE id = ?").bind(categoria).fetch_one(&pool).await.unwrap()
    };
    assert_eq!(grupo(est.pool.clone()).await, "despesas_operacionais");
    let (_, lista) = json_de(&app, "GET", "/api/acoes?estado=pendente", None).await;
    let lista = lista.as_array().unwrap().clone();
    assert_eq!(lista.len(), 1, "{lista:?}");
    let p = &lista[0];
    assert_eq!(p["tipo"], "reclassificar_conta");
    assert_eq!(p["origem"], "chat");
    assert!(p["referencia"].as_str().unwrap().starts_with("conversa:"));
    assert!(p["resumo"].as_str().unwrap().contains(&nome), "{p}");
    assert_eq!(p["motivo"], "É insumo da produção.");

    let id = p["id"].as_i64().unwrap();
    // aprovar executa pelas funções de sempre; aprovar de novo é conflito
    let (s, r) = json_de(&app, "POST", &format!("/api/acoes/{id}/aprovar"), None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["estado"], "aprovada", "{r}");
    assert_eq!(r["decidida_por"], "Sócia");
    assert_eq!(grupo(est.pool.clone()).await, "custos");
    let (s, _) = json_de(&app, "POST", &format!("/api/acoes/{id}/aprovar"), None).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // proposta que deixou de valer (a base mudou) falha na aprovação, sem executar
    let o = backend::acoes::Origem { escritorio_id: 1, origem: "chat", referencia: None, criada_por: None };
    let volta = backend::acoes::Acao::ReclassificarConta { categoria_id: categoria, grupo: "despesas_operacionais".into() };
    let p2 = backend::acoes::propor(&est.pool, &o, 1, &volta, None).await.unwrap();
    let p3 = backend::acoes::propor(&est.pool, &o, 1, &volta, None).await.unwrap();
    assert_eq!(p2.id, p3.id, "a mesma ação pendente não duplica");
    sqlx::query("UPDATE categorias SET grupo_dre = 'despesas_operacionais' WHERE id = ?").bind(categoria).execute(&est.pool).await.unwrap();
    let (_, r) = json_de(&app, "POST", &format!("/api/acoes/{}/aprovar", p2.id), None).await;
    assert_eq!(r["estado"], "falhou", "{r}");
    assert!(r["erro"].as_str().unwrap().contains("já está"));

    // recusar não executa
    let competencia: String = sqlx::query_scalar("SELECT MAX(substr(data_competencia, 1, 7)) FROM lancamentos WHERE cliente_id = 1").fetch_one(&est.pool).await.unwrap();
    let fech = backend::acoes::Acao::GerarFechamento { competencia: competencia.clone() };
    let p4 = backend::acoes::propor(&est.pool, &o, 1, &fech, Some("mês fechado")).await.unwrap();
    let (_, r) = json_de(&app, "POST", &format!("/api/acoes/{}/recusar", p4.id), None).await;
    assert_eq!(r["estado"], "recusada");
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM fechamentos WHERE cliente_id = 1 AND competencia = ?").bind(&competencia).fetch_one(&est.pool).await.unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn fechamento_com_ia_usa_saida_estruturada() {
    let api = MockHttpClient::new();
    let explicacao = json!({
        "resumo_executivo": "Mês com resultado positivo.",
        "destaques": [{"titulo": "Receita", "explicacao": "Cresceu."}],
        "alertas": [{"severidade": "alta", "titulo": "Vencidos", "detalhe": "Há títulos vencidos.", "acao_sugerida": "Cobrar."}],
        "perguntas_para_o_cliente": ["Por que a manutenção subiu?"],
        "pendencias": ["Classificar lançamentos."]
    });
    api.push_message(BetaMessage::mock(explicacao.to_string()));
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (est, _d) = estado(Some(ia)).await;
    let app = logado(est).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (s, f) = json_de(&app, "POST", "/api/clientes/1/fechamentos", Some(json!({"competencia": "2026-11"}))).await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert_eq!(f["gerado_por"], "claude-opus-5-5");
    assert_eq!(f["explicacao"]["alertas"][0]["severidade"], "alta");
    let req = api.requests()[0].json();
    assert_eq!(req["output_config"]["effort"], "low");
    assert_eq!(req["output_config"]["format"]["type"], "json_schema");
    assert_eq!(req["fallbacks"], "default");
}

#[tokio::test]
async fn fpa_leitura_e_orcamento() {
    let (est, _d) = estado(None).await;
    let app = logado(est).await;
    let (_, demo) = json_de(&app, "POST", "/api/demo", None).await;
    let id = demo["clientes"][0]["id"].as_i64().unwrap();

    let (s, l) = json_de(&app, "GET", &format!("/api/clientes/{id}/fpa?competencia=2026-11"), None).await;
    assert_eq!(s, StatusCode::OK, "{l}");
    assert_eq!(l["orcamento_origem"], "referencia_automatica");
    assert_eq!(l["projecao"].as_array().unwrap().iter().filter(|p| p["projetado"] == true).count(), 3);
    assert!(l["insights"].as_array().unwrap().len() >= 2);
    assert!(l["calculado_em_ms"].as_f64().unwrap() >= 0.0);

    // sem competência: último mês fechado
    let (s, l) = json_de(&app, "GET", &format!("/api/clientes/{id}/fpa"), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(l["competencia"].is_string());

    let corpo = json!({"competencia": "2026-11", "linhas": [{"grupo": "receita_bruta", "valor": 90000.0}]});
    let (s, l) = json_de(&app, "PUT", &format!("/api/clientes/{id}/orcamento"), Some(corpo)).await;
    assert_eq!(s, StatusCode::OK, "{l}");
    assert_eq!(l["orcamento_origem"], "manual");

    let ruim = json!({"competencia": "2026-11", "linhas": [{"grupo": "inventado", "valor": 1.0}]});
    let (s, _) = json_de(&app, "PUT", &format!("/api/clientes/{id}/orcamento"), Some(ruim)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = json_de(&app, "GET", &format!("/api/clientes/{id}/fpa?competencia=2026-13"), None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = json_de(&app, "GET", "/api/clientes/999/fpa", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

/// A IA não calcula: um número sem origem no motor volta para correção.
#[tokio::test]
async fn numero_inventado_pela_ia_volta_para_correcao() {
    let api = MockHttpClient::new();
    api.push_message_stream(BetaMessage::mock("A receita de novembro foi R$ 999.999,99, alta de 37,5%."));
    api.push_message_stream(BetaMessage::mock("Não tenho esse número; preciso consultar os dados."));
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (est, _d) = estado(Some(ia)).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (_, texto) = chamar(
        &app,
        "POST",
        "/api/chat",
        Some(json!({"cliente_id": 1, "mensagens": [{"role": "user", "content": "Por que a receita mudou?"}]})),
    )
    .await;
    assert!(texto.contains("conferir_resposta"), "{texto}");
    assert!(texto.contains("event: verificacao"), "{texto}");
    assert!(!texto.contains("999.999,99"), "o número inventado não aparece nem no rascunho: {texto}");
    let req2 = api.requests()[1].json();
    let aviso = req2["messages"].as_array().unwrap().last().unwrap()["content"].to_string();
    assert!(aviso.contains("R$ 999.999,99") && aviso.contains("37,5%"), "{aviso}");
    let v: String = sqlx::query_scalar("SELECT verificacao FROM conversas").fetch_one(&est.pool).await.unwrap();
    assert!(v.contains("\"nao_verificados\":[]"), "{v}");
}

async fn perguntar(app: &Router, pergunta: &str) -> String {
    chamar(app, "POST", "/api/chat", Some(json!({"cliente_id": 1, "mensagens": [{"role": "user", "content": pergunta}]}))).await.1
}

/// Dados do último evento com este nome.
fn evento_sse(texto: &str, nome: &str) -> Value {
    let i = texto.rfind(&format!("event: {nome}\n")).unwrap_or_else(|| panic!("sem {nome}: {texto}"));
    let dados = texto[i..].lines().nth(1).unwrap().trim_start_matches("data: ");
    serde_json::from_str(dados).unwrap()
}

/// Duas respostas ruins seguidas: a da IA não aparece, a tela diz por quê e o escritório vê no registro.
#[tokio::test]
async fn resposta_que_quebra_a_regra_duas_vezes_nao_chega() {
    let api = MockHttpClient::new();
    api.push_message_stream(BetaMessage::mock("A empresa vai bem. A margem ideal seria de 37,5%.\nInvista em estoque."));
    api.push_message_stream(BetaMessage::mock("A empresa vai bem. A margem ideal seria de 38,5%."));
    // com pergunta que o motor sabe responder, o motor assume
    api.push_message_stream(BetaMessage::mock("Caiu 41,5%."));
    api.push_message_stream(BetaMessage::mock("Caiu 42,5%."));
    let (est, _d) = estado(Some(Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() })).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;

    let t = perguntar(&app, "Como posso melhorar a margem?").await;
    let r = evento_sse(&t, "resposta")["texto"].as_str().unwrap().to_string();
    assert!(r.contains("Segurei a resposta da IA") && !r.contains("8,5%"), "{r}");
    let v = evento_sse(&t, "verificacao");
    assert_eq!((v["segurada"].as_bool(), v["regras"][0]["regra"].as_str()), (Some(true), Some("numero_com_origem")), "{v}");
    // o rascunho mostrou a frase boa e parou antes do número sem origem e de tudo o que veio depois
    let parciais: String = t.split("event: ").filter(|e| e.starts_with("parcial")).collect();
    assert!(parciais.contains("A empresa vai bem.") && !parciais.contains("7,5%") && !parciais.contains("estoque"), "{parciais}");
    let guardada: String = sqlx::query_scalar("SELECT resposta FROM conversas ORDER BY id DESC LIMIT 1").fetch_one(&est.pool).await.unwrap();
    assert_eq!(guardada, r);

    let t = perguntar(&app, "Por que o resultado mudou?").await;
    assert!(t.contains("resposta da IA segurada"), "{t}");
    let r = evento_sse(&t, "resposta");
    assert_eq!(r["origem"], "motor");
    assert!(r["texto"].as_str().unwrap().contains("Causa"), "{r}");

    let (s, reg) = json_de(&app, "GET", "/api/ia/registro", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(reg["chamadas"][0]["regras"], json!(["Número com origem"]));
    assert_eq!(reg["chamadas"][0]["erro"], Value::Null, "regra quebrada não é erro da chamada");
    assert_eq!(reg["resumo_30d"][0]["erros"], 0);
    let regras = reg["regras"].as_array().unwrap();
    assert_eq!((regras.len(), regras[0]["id"].as_str(), regras[0]["falhas_30d"].as_i64()), (6, Some("numero_com_origem"), Some(4)));
}

/// A IA diz que aprovou: volta para corrigir. Lei sem fonte: aparece com aviso, sem outra chamada.
#[tokio::test]
async fn promessa_volta_e_lei_sem_fonte_ganha_aviso() {
    let api = MockHttpClient::new();
    api.push_message_stream(BetaMessage::mock("Pronto, aprovei o fechamento de novembro."));
    api.push_message_stream(BetaMessage::mock("Eu não aprovo fechamentos. Abra a tela Fechamento e confira antes de aprovar."));
    api.push_message_stream(BetaMessage::mock("Pode abater, conforme a Lei 13.999/2020."));
    let (est, _d) = estado(Some(Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() })).await;
    let app = logado(est).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let t = perguntar(&app, "Aprova novembro para mim").await;
    assert!(!t.contains("aprovei o fechamento"), "nem no rascunho: {t}");
    assert!(evento_sse(&t, "resposta")["texto"].as_str().unwrap().starts_with("Eu não aprovo"), "{t}");
    let aviso = api.requests()[1].json()["messages"].as_array().unwrap().last().unwrap()["content"].to_string();
    assert!(aviso.contains("Não diz que fez") && aviso.contains("aprovei"), "{aviso}");

    let t = perguntar(&app, "Posso abater o frete?").await;
    let r = evento_sse(&t, "resposta")["texto"].as_str().unwrap().to_string();
    assert!(r.starts_with("Pode abater") && r.contains("**Confira a regra fiscal:**"), "{r}");
    assert_eq!(api.requests().len(), 3, "aviso não gasta outra chamada");
}

/// Mês aberto sai como prévia também na resposta do motor; aprovado, não. Pergunta sobre
/// outro cliente avisa de quem é o número, menos para quem não pode saber que ele existe.
#[tokio::test]
async fn resposta_do_motor_diz_previa_e_de_quem_e_o_numero() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let texto = |t: &str| evento_sse(t, "resposta")["texto"].as_str().unwrap().to_string();
    let r = texto(&perguntar(&app, "Qual foi a receita de novembro?").await);
    assert!(r.contains("**Prévia:**") && r.contains("novembro/2026"), "{r}");
    sqlx::query("INSERT INTO fechamentos (cliente_id, competencia, gerado_por, metricas, explicacao, status) VALUES (1, '2026-10', 'regras', '{}', '{}', 'revisado'), (1, '2026-11', 'regras', '{}', '{}', 'revisado')
                 ON CONFLICT (cliente_id, competencia) DO UPDATE SET status = 'revisado'")
        .execute(&est.pool).await.unwrap();
    let r = texto(&perguntar(&app, "Qual foi a receita de novembro?").await);
    assert!(!r.contains("Prévia"), "{r}");

    let outro: String = sqlx::query_scalar("SELECT nome FROM clientes WHERE id = 2").fetch_one(&est.pool).await.unwrap();
    let pergunta = format!("Qual a receita da {outro}?");
    let r = texto(&perguntar(&app, &pergunta).await);
    assert!(r.contains("**Atenção:**") && r.contains(&outro), "{r}");
    // acesso de cliente: nada que confirme quem mais o escritório atende
    let escopo = backend::ia::Escopo { cliente: Some(1), permitidos: vec![1], proponente: None };
    let c = backend::ia::regras::Conversa::nova(&est.pool, &escopo).await;
    assert!(c.ctx.outros_clientes.is_empty() && c.ctx.cliente.is_some());
}

/// Fechamento: texto da IA que quebra regra duas vezes dá lugar ao texto do motor, e o registro guarda qual regra.
#[tokio::test]
async fn fechamento_que_quebra_regra_fica_com_o_texto_do_motor() {
    let api = MockHttpClient::new();
    let exp = |resumo: &str| json!({"resumo_executivo": resumo, "destaques": [], "alertas": [], "perguntas_para_o_cliente": [], "pendencias": []}).to_string();
    api.push_message(BetaMessage::mock(exp("Aprovei o fechamento de novembro.")));
    api.push_message(BetaMessage::mock(exp("O fechamento de novembro de 2026 já foi aprovado.")));
    let (est, _d) = estado(Some(Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() })).await;
    let app = logado(est).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (s, f) = json_de(&app, "POST", "/api/clientes/1/fechamentos", Some(json!({"competencia": "2026-11"}))).await;
    assert_eq!((s, f["gerado_por"].as_str()), (StatusCode::OK, Some("regras")), "{f}");
    assert!(f["verificacao"]["regras"].is_null(), "{}", f["verificacao"]);
    let (_, reg) = json_de(&app, "GET", "/api/ia/registro", None).await;
    let quebradas: Vec<&Value> = reg["chamadas"].as_array().unwrap().iter().map(|c| &c["regras"]).collect();
    assert_eq!(quebradas, [&json!(["Mês aberto é prévia"]), &json!(["Não diz que fez"])]);
}

/// Conta feita pela calculadora do motor: o número da resposta confere.
#[tokio::test]
async fn conta_pela_calculadora_confere() {
    let api = MockHttpClient::new();
    let chamada = BetaToolUseBlockParam::builder()
        .id("toolu_1")
        .name("calcular")
        .input(json!({"contas": [{"rotulo": "diferença", "expressao": "455849.83 - 469149.12"}]}))
        .build();
    api.push_message_stream(BetaMessage::mock([chamada]));
    api.push_message_stream(BetaMessage::mock("A diferença é de R$ 13.299,29 (calculada pelo motor)."));
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (est, _d) = estado(Some(ia)).await;
    let app = logado(est).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (_, texto) = chamar(
        &app,
        "POST",
        "/api/chat",
        Some(json!({"cliente_id": 1, "mensagens": [{"role": "user", "content": "Diferença entre 455849.83 e 469149.12?"}]})),
    )
    .await;
    assert!(texto.contains("\"ferramenta\":\"calcular\""), "{texto}");
    assert!(texto.contains("-13299.29"), "{texto}");
    assert!(texto.contains("\"verificados\":1"), "{texto}");
    assert!(!texto.contains("conferir_resposta"), "{texto}");
}

/// O fechamento por regras só cita números que vieram das métricas do motor.
#[tokio::test]
async fn fechamento_por_regras_so_cita_numeros_do_motor() {
    let (est, _d) = estado(None).await;
    let app = logado(est).await;
    let (_, demo) = json_de(&app, "POST", "/api/demo", None).await;
    for c in demo["clientes"].as_array().unwrap() {
        let id = c["id"].as_i64().unwrap();
        for comp in ["2026-09", "2026-10", "2026-11"] {
            let (s, f) = json_de(&app, "POST", &format!("/api/clientes/{id}/fechamentos"), Some(json!({"competencia": comp}))).await;
            assert_eq!(s, StatusCode::OK);
            assert_eq!(f["verificacao"]["nao_verificados"], json!([]), "cliente {id} {comp}: {}", f["verificacao"]);
            assert!(f["verificacao"]["total"].as_u64().unwrap() > 3);
        }
    }
}

#[tokio::test]
async fn catalogo_de_formulas() {
    let (est, _d) = estado(None).await;
    let app = logado(est).await;
    let (s, f) = json_de(&app, "GET", "/api/formulas", None).await;
    assert_eq!(s, StatusCode::OK);
    let lista = f.as_array().unwrap();
    assert!(lista.len() >= 20);
    assert!(lista.iter().any(|x| x["id"] == "ponto_equilibrio" && x["codigo"].as_str().unwrap().contains("fpa.rs")));
}

/// Sincronização agendada: só fontes de API; falha registra erro e espera para tentar de novo.
#[tokio::test]
async fn agendamento_e_saude_das_fontes() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    let (_, demo) = json_de(&app, "POST", "/api/demo", None).await;
    let id = demo["clientes"][0]["id"].as_i64().unwrap();

    // arquivo não sincroniza sozinho
    let (_, fontes) = json_de(&app, "GET", &format!("/api/clientes/{id}/fontes"), None).await;
    let arquivo = fontes.as_array().unwrap()[0]["id"].as_i64().unwrap();
    let (s, _) = json_de(&app, "PUT", &format!("/api/fontes/{arquivo}/agendamento"), Some(json!({"agendamento": "horaria"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // pela API, o endereço da fonte só pode ser o servidor oficial do ERP (nada de rede interna)
    for url in ["http://127.0.0.1:9", "http://169.254.169.254/latest/meta-data/", "https://localhost"] {
        let (s, f) = json_de(
            &app,
            "POST",
            &format!("/api/clientes/{id}/fontes"),
            Some(json!({"tipo": "omie", "nome": "Omie", "config": {"app_key": "k", "app_secret": "s", "base_url": url}})),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{url}: {f}");
    }
    // fonte de API apontando para um endereço que recusa conexão (gravada direto, como num teste de homologação)
    let config = json!({"app_key": "k", "app_secret": "s", "base_url": "http://127.0.0.1:9"});
    let api_id = dados::pipeline::criar_fonte(&est.pool, &est.cofre, id, "omie", "Omie", Some(&config)).await.unwrap().id;
    let (s, _) = json_de(&app, "PUT", &format!("/api/fontes/{api_id}/agendamento"), Some(json!({"agendamento": "semanal"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, f) = json_de(&app, "PUT", &format!("/api/fontes/{api_id}/agendamento"), Some(json!({"agendamento": "horaria"}))).await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert_eq!(f["agendamento"], "horaria");

    let agora = dados::agenda::agora();
    let feitas = dados::agenda::executar_pendentes(&est.pool, &est.cofre, agora).await.unwrap();
    assert_eq!(feitas.len(), 1);
    assert_eq!(feitas[0].status, "erro");
    // falhou: tenta de novo em 1 h, e não executa de novo agora
    assert!(dados::agenda::executar_pendentes(&est.pool, &est.cofre, agora).await.unwrap().is_empty());
    // o sócio recebe um alerta da falha (uma vez)
    let alertas: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM emails_sistema WHERE tipo = 'alerta_operacao' AND assunto LIKE 'Fonte com erro: Omie%'")
        .fetch_one(&est.pool)
        .await
        .unwrap();
    assert_eq!(alertas, 1);

    let (_, saude) = json_de(&app, "GET", &format!("/api/clientes/{id}/saude-fontes"), None).await;
    let omie = saude.as_array().unwrap().iter().find(|x| x["fonte_id"] == api_id).unwrap();
    assert_eq!(omie["estado"], "com_erro", "{omie}");
    assert!(omie["mensagem"].as_str().unwrap().contains("falhou"));
    assert!(saude.as_array().unwrap().iter().any(|x| x["estado"] == "em_dia"));
}

#[tokio::test]
async fn preparar_o_mes_confere_a_carteira_e_so_propoe() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let competencia: String = sqlx::query_scalar("SELECT MAX(substr(data_competencia, 1, 7)) FROM lancamentos").fetch_one(&est.pool).await.unwrap();
    let clientes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM clientes").fetch_one(&est.pool).await.unwrap();
    let lancamentos_antes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE status <> 'cancelado'").fetch_one(&est.pool).await.unwrap();

    let (s, p) = json_de(&app, "POST", "/api/preparos", Some(json!({"competencia": competencia}))).await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let lista = p["clientes"].as_array().unwrap();
    assert_eq!(lista.len() as i64, clientes);
    for c in lista {
        assert!(["travado", "aguardando_aprovacao", "revisar_fechamento", "pronto"].contains(&c["situacao"].as_str().unwrap()), "{c}");
    }
    // sem fechamento ainda: quem tem dados recebe a proposta de gerar
    let com_dados = lista.iter().find(|c| c["situacao"] == "aguardando_aprovacao").unwrap_or_else(|| panic!("{p}"));
    assert!(com_dados["itens"].to_string().contains("Gerar o rascunho do fechamento"), "{com_dados}");
    let pendentes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM acoes_propostas WHERE estado = 'pendente' AND origem = 'preparar_mes'").fetch_one(&est.pool).await.unwrap();
    assert!(pendentes > 0);
    let referencia: String = sqlx::query_scalar("SELECT referencia FROM acoes_propostas WHERE origem = 'preparar_mes' LIMIT 1").fetch_one(&est.pool).await.unwrap();
    assert_eq!(referencia, format!("preparo:{}", p["id"]));
    // nada foi executado
    let lancamentos_depois: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE status <> 'cancelado'").fetch_one(&est.pool).await.unwrap();
    assert_eq!(lancamentos_antes, lancamentos_depois);
    let fechamentos: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM fechamentos").fetch_one(&est.pool).await.unwrap();
    assert_eq!(fechamentos, 0);

    // rodar de novo não duplica as propostas
    json_de(&app, "POST", "/api/preparos", Some(json!({"competencia": competencia}))).await;
    let de_novo: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM acoes_propostas WHERE estado = 'pendente'").fetch_one(&est.pool).await.unwrap();
    assert_eq!(de_novo, pendentes);

    // aprovar a proposta de fechamento gera o rascunho; o próximo preparo pede a revisão
    let id: i64 = sqlx::query_scalar("SELECT id FROM acoes_propostas WHERE tipo = 'gerar_fechamento' AND cliente_id = ?")
        .bind(com_dados["cliente_id"].as_i64().unwrap())
        .fetch_one(&est.pool)
        .await
        .unwrap();
    let (_, r) = json_de(&app, "POST", &format!("/api/acoes/{id}/aprovar"), None).await;
    assert_eq!(r["estado"], "aprovada", "{r}");
    let (_, p3) = json_de(&app, "POST", "/api/preparos", Some(json!({"competencia": competencia}))).await;
    let c = p3["clientes"].as_array().unwrap().iter().find(|c| c["cliente_id"] == com_dados["cliente_id"]).unwrap().clone();
    assert!(c["itens"].to_string().contains("aguardando a sua revisão"), "{c}");

    // mês sem dados: todos travados, sem proposta de fechamento
    let (_, vazio) = json_de(&app, "POST", "/api/preparos", Some(json!({"competencia": "2020-01"}))).await;
    assert!(vazio["clientes"].as_array().unwrap().iter().all(|c| c["situacao"] == "travado"), "{vazio}");

    // lista com a contagem por situação
    let (_, l) = json_de(&app, "GET", "/api/preparos", None).await;
    assert_eq!(l.as_array().unwrap().len(), 4);
    assert_eq!(l[0]["travados"].as_i64().unwrap(), clientes);

    // automático: no dia configurado, uma vez por mês
    let hoje = chrono::NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
    assert!(backend::preparo::automaticos_devidos(&est.pool, hoje).await.unwrap().is_empty());
    backend::ia::fila::salvar_configuracao(&est.pool, 1, &backend::ia::fila::Configuracao { dia_fechamento_auto: None, dia_preparo_auto: Some(3), ..Default::default() }).await.unwrap();
    let devidos = backend::preparo::automaticos_devidos(&est.pool, hoje).await.unwrap();
    assert_eq!(devidos, vec![(1, "2026-12".to_string())]);
    backend::preparo::automatico(&est.pool, 1, "2026-12").await.unwrap();
    assert!(backend::preparo::automaticos_devidos(&est.pool, hoje).await.unwrap().is_empty());
}

#[tokio::test]
async fn rotina_em_portugues_vira_plano_do_catalogo_e_o_codigo_executa() {
    let api = MockHttpClient::new();
    let plano = json!({"nome": "Fechamento do mês", "agenda": {"tipo": "mensal", "dia": 3},
        "passos": [{"bloco": "preparar_mes", "mes": "anterior"}, {"bloco": "propor_pedidos_pendencia", "minimo_itens": 1}], "clientes": null});
    api.push_message(BetaMessage::mock(json!({"plano": plano, "duvidas": ["Mandar WhatsApp não está no catálogo; ficou de fora."]}).to_string()));
    // segunda tentativa: a IA inventa um bloco que não existe
    api.push_message(BetaMessage::mock(json!({"plano": {"nome": "x", "agenda": {"tipo": "manual"}, "passos": [{"bloco": "apagar_lancamentos"}]}}).to_string()));
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (est, _d) = estado(Some(ia)).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;

    let texto = "Todo dia 3, prepara o mês anterior e pede as pendências a quem tiver alguma. E manda um WhatsApp.";
    let (s, r) = json_de(&app, "POST", "/api/rotinas/rascunho", Some(json!({"texto": texto}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["plano"], plano);
    assert_eq!(r["descricao"][0], "Todo dia 3 do mês, para todos os clientes:");
    assert!(r["duvidas"][0].as_str().unwrap().contains("WhatsApp"));
    let pedido = api.requests()[0].json()["messages"][0]["content"].to_string();
    assert!(pedido.contains("SOMENTE os blocos") && pedido.contains("WhatsApp"), "{pedido}");
    let rotina: String = sqlx::query_scalar("SELECT origem FROM uso_ia ORDER BY id DESC LIMIT 1").fetch_one(&est.pool).await.unwrap();
    assert_eq!(rotina, "rotina");
    // nada gravado no rascunho
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rotinas").fetch_one(&est.pool).await.unwrap();
    assert_eq!(n, 0);

    let (s, r2) = json_de(&app, "POST", "/api/rotinas/rascunho", Some(json!({"texto": "apaga tudo"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{r2}");
    assert!(r2.to_string().contains("fora do catálogo"));

    // salvar é a aprovação; plano inválido não salva
    let (s, _) = json_de(&app, "POST", "/api/rotinas", Some(json!({"plano": {"nome": "x", "agenda": {"tipo": "mensal", "dia": 31}, "passos": [{"bloco": "preparar_mes", "mes": "anterior"}]}}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, salva) = json_de(&app, "POST", "/api/rotinas", Some(json!({"plano": plano, "texto_original": texto}))).await;
    assert_eq!(s, StatusCode::CREATED, "{salva}");
    let id = salva["id"].as_i64().unwrap();

    // executar agora: o preparo roda e as propostas ficam pendentes (nada executado)
    let (s, r) = json_de(&app, "POST", &format!("/api/rotinas/{id}/executar"), None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let log = r["execucoes"][0]["resultado"].to_string();
    assert!(log.contains("preparo de") && log.contains("de pendência propost"), "{r}");
    assert_eq!(r["execucoes"][0]["erro"], Value::Null);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM acoes_propostas WHERE estado = 'pendente'").fetch_one(&est.pool).await.unwrap();
    assert!(n > 0);

    // agendador: no dia 3, uma vez; desligada não roda
    let dia3 = chrono::NaiveDate::from_ymd_opt(2027, 2, 3).unwrap();
    assert_eq!(backend::rotinas::executar_devidas(&est, dia3).await.unwrap(), 1);
    assert_eq!(backend::rotinas::executar_devidas(&est, dia3).await.unwrap(), 0);
    let (_, r) = json_de(&app, "PATCH", &format!("/api/rotinas/{id}"), Some(json!({"ativa": false}))).await;
    assert_eq!(r["ativa"], false);
    let dia3_mar = chrono::NaiveDate::from_ymd_opt(2027, 3, 3).unwrap();
    assert_eq!(backend::rotinas::executar_devidas(&est, dia3_mar).await.unwrap(), 0);
    let (_, lista) = json_de(&app, "GET", "/api/rotinas", None).await;
    assert_eq!(lista[0]["execucoes"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn piloto_mede_o_gate_em_codigo() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let competencia: String = sqlx::query_scalar("SELECT MAX(substr(data_competencia, 1, 7)) FROM lancamentos").fetch_one(&est.pool).await.unwrap();
    let clientes: Vec<i64> = sqlx::query_scalar("SELECT id FROM clientes ORDER BY id").fetch_all(&est.pool).await.unwrap();

    // sem nada medido: tudo "sem_dados", veredito "medindo"
    let (s, p) = json_de(&app, "GET", "/api/piloto", None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["veredito"], "medindo", "{p}");
    assert_eq!(p["criterios"].as_array().unwrap().len(), 5);
    assert_eq!(p["criterios"][0]["situacao"], "sem_dados");

    // parâmetros e mês zero
    let (s, c) = json_de(&app, "PUT", "/api/piloto/configuracao", Some(json!({"inicio": null, "mensalidade_centavos": 80000, "cotacao_dolar": 5.0,
        "meta_queda_tempo": 0.4, "meta_sem_edicao": 0.6, "meta_aprovacao": 0.5, "meta_custo": 0.1}))).await;
    assert_eq!(s, StatusCode::OK, "{c}");
    let (s, _) = json_de(&app, "PUT", "/api/piloto/configuracao", Some(json!({"cotacao_dolar": 5.0, "meta_queda_tempo": 4.0,
        "meta_sem_edicao": 0.6, "meta_aprovacao": 0.5, "meta_custo": 0.1}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = json_de(&app, "POST", "/api/piloto/linha-de-base", Some(json!({"minutos_por_fechamento": 120, "competencia": "2026-10"}))).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = json_de(&app, "POST", "/api/piloto/linha-de-base", Some(json!({"minutos_por_fechamento": 120, "cliente_id": 9999}))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // gera e revisa os fechamentos com os minutos declarados; um deles editado
    for (i, cli) in clientes.iter().enumerate() {
        let (s, f) = json_de(&app, "POST", &format!("/api/clientes/{cli}/fechamentos"), Some(json!({"competencia": competencia}))).await;
        assert!(s.is_success(), "{f}");
        if i == 0 {
            sqlx::query("INSERT INTO fechamento_edicoes (fechamento_id, usuario_nome, explicacao_antes, explicacao_depois) SELECT id, 'x', '{}', '{}' FROM fechamentos WHERE cliente_id = ?")
                .bind(cli).execute(&est.pool).await.unwrap();
        }
        let (s, r) = json_de(&app, "POST", &format!("/api/clientes/{cli}/fechamentos/{competencia}/revisao"), Some(json!({"minutos": 60, "confirmar_pendencias": true}))).await;
        assert_eq!(s, StatusCode::OK, "{r}");
    }
    let (s, _) = json_de(&app, "POST", &format!("/api/clientes/{}/fechamentos/{competencia}/revisao", clientes[0]), Some(json!({"minutos": 0}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (_, p) = json_de(&app, "GET", "/api/piloto", None).await;
    let n = clientes.len() as i64;
    assert_eq!(p["fechamentos"]["revisados"], n, "{p}");
    assert_eq!(p["fechamentos"]["sem_edicao"], n - 1);
    assert_eq!(p["fechamentos"]["minutos_declarados"]["mediana"], 60.0);
    assert_eq!(p["linha_de_base"]["minutos_por_fechamento"], 120.0);
    // com menos de 5 revisões o critério segue sem dados; com 5 ou mais, mede 50% de queda
    let queda = &p["criterios"][0];
    if n >= 5 {
        assert_eq!(queda["valor"], 0.5, "{queda}");
        assert_eq!(queda["situacao"], "atingiu");
    } else {
        assert_eq!(queda["situacao"], "sem_dados", "{queda}");
    }
    assert_eq!(p["criterios"][3]["situacao"], "sem_dados", "sem chamadas à IA, custo não conta: {p}");
    assert_eq!(p["criterios"][3]["interno"], true, "o custo da IA é critério nosso, fora do veredito");

    // capacidade: com menos de 5 revisões não calcula; completa com meses anteriores (a demo tem 4 clientes)
    if n < 5 {
        assert_eq!(p["capacidade"]["situacao"], "sem_dados", "{}", p["capacidade"]);
    }
    let anteriores: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT substr(data_competencia, 1, 7) FROM lancamentos WHERE substr(data_competencia, 1, 7) < ? ORDER BY 1 DESC LIMIT 5",
    )
    .bind(&competencia)
    .fetch_all(&est.pool)
    .await
    .unwrap();
    for comp in anteriores.iter().take(5usize.saturating_sub(clientes.len())) {
        let (s, f) = json_de(&app, "POST", &format!("/api/clientes/{}/fechamentos", clientes[1]), Some(json!({"competencia": comp}))).await;
        assert!(s.is_success(), "{f}");
        let (s, r) = json_de(&app, "POST", &format!("/api/clientes/{}/fechamentos/{comp}/revisao", clientes[1]), Some(json!({"minutos": 60, "confirmar_pendencias": true}))).await;
        assert_eq!(s, StatusCode::OK, "{r}");
    }
    // 120 min no mês zero e 60 com a Ledvia: no mesmo tempo cabe o dobro de fechamentos
    let (_, p) = json_de(&app, "GET", "/api/piloto", None).await;
    let cap = &p["capacidade"];
    assert_eq!(cap["situacao"], "calculada", "{cap}");
    assert_eq!(cap["origem_fechamentos"], "piloto");
    assert_eq!(cap["a_mais"], n, "{cap}");
    assert_eq!(cap["receita_mes"], Value::Null, "sem honorário, sem R$");
    let config = |extra: Value| {
        let mut c = json!({"inicio": null, "mensalidade_centavos": 80000, "cotacao_dolar": 5.0, "meta_queda_tempo": 0.4, "meta_sem_edicao": 0.6,
            "meta_aprovacao": 0.5, "meta_custo": 0.1});
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        c
    };
    let (s, _) = json_de(&app, "PUT", "/api/piloto/configuracao", Some(config(json!({"fechamentos_mes": 0})))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = json_de(&app, "PUT", "/api/piloto/configuracao", Some(config(json!({"honorario_centavos": 0})))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, c) = json_de(&app, "PUT", "/api/piloto/configuracao", Some(config(json!({"fechamentos_mes": 50, "honorario_centavos": 80000})))).await;
    assert_eq!(s, StatusCode::OK, "{c}");
    assert_eq!((c["fechamentos_mes"].as_i64(), c["honorario_centavos"].as_i64()), (Some(50), Some(80000)));
    let (_, p) = json_de(&app, "GET", "/api/piloto", None).await;
    let cap = &p["capacidade"];
    // 50 × 120 min = 6.000 min ÷ 60 min = 100 → 50 a mais × R$ 800
    assert_eq!((cap["origem_fechamentos"].as_str(), cap["a_mais"].as_i64()), (Some("carteira"), Some(50)), "{cap}");
    assert_eq!(cap["receita_mes"], 40000.0, "{cap}");
    assert!(cap["passos"].as_array().unwrap().iter().any(|p| p.as_str().unwrap().contains("50 × R$ 800,00 = R$ 40.000,00")), "{cap}");

    // preço por cliente fechado: 1 h poupada (120 − 60 min) × R$ 90 = R$ 90; teto pelo que já pagam às plataformas
    let (s, _) = json_de(&app, "PUT", "/api/piloto/configuracao", Some(config(json!({"custo_hora_centavos": 0})))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, c) = json_de(&app, "PUT", "/api/piloto/configuracao", Some(config(json!({"mensalidade_centavos": 2500, "custo_hora_centavos": 9000,
        "adicional_plataforma_centavos": 3000})))).await;
    assert_eq!(s, StatusCode::OK, "{c}");
    let (_, p) = json_de(&app, "GET", "/api/piloto", None).await;
    let pr = &p["preco"];
    assert_eq!((pr["situacao"].as_str(), pr["valor_cliente"].as_f64(), pr["teto"].as_f64()), (Some("calculado"), Some(90.0), Some(30.0)), "{pr}");
    assert_eq!((pr["avaliacao"].as_str(), pr["sobra_cliente"].as_f64()), (Some("dentro"), Some(65.0)), "{pr}");
    let fechados = p["fechamentos"]["revisados"].as_i64().unwrap();
    assert_eq!((pr["fechados"].as_i64(), pr["total_periodo"].as_f64()), (Some(fechados), Some(25.0 * fechados as f64)));
    // o extrato: por competência, quem entra (revisado) e quem fica de fora, com o motivo
    let ext = p["extrato"].as_array().unwrap();
    assert_eq!(ext[0]["competencia"], competencia.as_str(), "{ext:?}");
    assert_eq!(ext[0]["fechados"].as_array().unwrap().len(), clientes.len());
    assert_eq!(ext[0]["total"], 25.0 * clientes.len() as f64);
    assert_eq!(ext.iter().map(|e| e["fechados"].as_array().unwrap().len() as i64).sum::<i64>(), fechados);
    for e in &ext[1..] {
        assert!(e["fora"].as_array().unwrap().iter().all(|f| f["motivo"] == "sem fechamento da competência"), "{e}");
    }

    // reabrir apaga os minutos declarados e tira o cliente do extrato
    json_de(&app, "DELETE", &format!("/api/clientes/{}/fechamentos/{competencia}/revisao", clientes[0]), None).await;
    let (_, p) = json_de(&app, "GET", "/api/piloto", None).await;
    let fora = p["extrato"][0]["fora"].as_array().unwrap().clone();
    assert_eq!((fora.len(), fora[0]["cliente_id"].as_i64(), fora[0]["motivo"].as_str()), (1, Some(clientes[0]), Some("fechamento gerado, sem revisão")), "{fora:?}");
    let m: Option<i64> = sqlx::query_scalar("SELECT minutos_revisao FROM fechamentos WHERE cliente_id = ?").bind(clientes[0]).fetch_one(&est.pool).await.unwrap();
    assert_eq!(m, None);

    // evento e ocorrência; número errado no cliente para o piloto
    let (s, _) = chamar(&app, "POST", "/api/piloto/eventos", Some(json!({"tipo": "alerta_gerou_acao", "cliente_id": clientes[0]}))).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = chamar(&app, "POST", "/api/piloto/eventos", Some(json!({"tipo": "qualquer"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = json_de(&app, "POST", "/api/piloto/ocorrencias", Some(json!({"tipo": "numero_errado_ao_cliente", "descricao": "DRE com receita trocada",
        "cliente_id": clientes[0], "competencia": competencia}))).await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, p) = json_de(&app, "GET", "/api/piloto", None).await;
    assert_eq!(p["veredito"], "parar", "{p}");
    assert_eq!(p["eventos"]["alerta_gerou_acao"], 1);

    // exportação em CSV, uma linha por cliente
    let (s, csv) = chamar(&app, "GET", "/api/piloto/exportar", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(csv.lines().count(), 1 + clientes.len(), "{csv}");

    // analista registra ocorrência, mas não vê o painel
    chamar(&app, "POST", "/api/usuarios", Some(json!({"nome": "Ana", "email": "ana@t.com.br", "senha": "senha-da-ana-123", "papel": "analista"}))).await;
    let (_, sessao) = json_de(&rotas(est.clone()), "POST", "/api/login", Some(json!({"email": "ana@t.com.br", "senha": "senha-da-ana-123"}))).await;
    let ana = com_token(rotas(est.clone()), sessao["token"].as_str().unwrap());
    assert_eq!(chamar(&ana, "GET", "/api/piloto", None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(chamar(&ana, "GET", "/api/piloto/exportar", None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(chamar(&ana, "PUT", "/api/piloto/configuracao", Some(json!({}))).await.0, StatusCode::FORBIDDEN);
    let (s, _) = chamar(&ana, "POST", "/api/piloto/ocorrencias", Some(json!({"tipo": "erro_pego_na_revisao", "descricao": "conta trocada"}))).await;
    assert_eq!(s, StatusCode::CREATED);
}

#[tokio::test]
async fn oportunidades_em_reais_com_decisao_e_piloto() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;

    let (s, l) = json_de(&app, "GET", "/api/oportunidades", None).await;
    assert_eq!(s, StatusCode::OK, "{l}");
    let itens = l["itens"].as_array().unwrap();
    assert!(!itens.is_empty(), "{l}");
    // maior valor primeiro; cada uma com a conta e o texto para o cliente
    let valores: Vec<i64> = itens.iter().map(|i| i["valor_centavos"].as_i64().unwrap()).collect();
    assert!(valores.windows(2).all(|w| w[0] >= w[1]), "{valores:?}");
    assert!(itens.iter().all(|i| !i["passos"].as_array().unwrap().is_empty() && i["mensagem_cliente"].as_str().unwrap().contains("R$")));
    let soma: i64 = itens.iter().filter(|i| i["natureza"] == "caixa_a_recuperar").map(|i| i["valor_centavos"].as_i64().unwrap()).sum();
    assert_eq!(l["totais"]["caixa_centavos"].as_i64().unwrap(), soma);

    let o = &itens[0];
    let cli = o["cliente_id"].as_i64().unwrap();
    let chave = o["chave"].as_str().unwrap();
    let (s, d) = json_de(&app, "POST", &format!("/api/clientes/{cli}/oportunidades/decisao"), Some(json!({"chave": chave, "decisao": "aceita"}))).await;
    assert_eq!(s, StatusCode::OK, "{d}");
    assert_eq!(d["decisao"]["decisao"], "aceita");
    assert_eq!(d["decisao"]["decidida_por"], "Sócia");
    let (s, _) = json_de(&app, "POST", &format!("/api/clientes/{cli}/oportunidades/decisao"), Some(json!({"chave": chave, "decisao": "talvez"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = json_de(&app, "GET", &format!("/api/clientes/{cli}/oportunidades?competencia=2026-13"), None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // o piloto soma o que foi aceito
    let (_, p) = json_de(&app, "GET", "/api/piloto", None).await;
    assert_eq!(p["oportunidades"]["aceitas"], 1, "{p}");
    let reais = o["valor_centavos"].as_i64().unwrap() as f64 / 100.0;
    let campo = match o["natureza"].as_str().unwrap() {
        "imposto_a_recuperar" => "imposto_reais",
        "caixa_a_recuperar" => "caixa_reais",
        "risco" => "risco_reais",
        "gasto_pontual" => "pontual_reais",
        _ => "economia_anual_reais",
    };
    assert!((p["oportunidades"][campo].as_f64().unwrap() - reais).abs() < 0.005, "{p}");
}

#[tokio::test]
async fn diagnostico_do_cliente_pronto_para_levar() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let clientes: Vec<(i64, String)> = sqlx::query_as("SELECT id, regime_tributario FROM clientes ORDER BY id").fetch_all(&est.pool).await.unwrap();

    // a carteira: uma linha por cliente, maior valor encontrado primeiro
    let (s, c) = json_de(&app, "GET", "/api/diagnosticos", None).await;
    assert_eq!(s, StatusCode::OK, "{c}");
    let linhas = c["itens"].as_array().unwrap();
    assert_eq!(linhas.len(), clientes.len(), "{c}");
    let valores: Vec<i64> = linhas.iter().map(|l| l["encontrado_centavos"].as_i64().unwrap()).collect();
    assert!(valores.windows(2).all(|w| w[0] >= w[1]), "{valores:?}");

    // o cliente com mais oportunidades: o diagnóstico traz cada uma com a conta, e o texto para copiar
    let cli = linhas.iter().max_by_key(|l| l["oportunidades"].as_i64().unwrap()).unwrap()["cliente_id"].as_i64().unwrap();
    let (s, d) = json_de(&app, "GET", &format!("/api/clientes/{cli}/diagnostico"), None).await;
    assert_eq!(s, StatusCode::OK, "{d}");
    let pontos = d["pontos"].as_array().unwrap();
    let n = pontos.len();
    assert!(n > 0, "{d}");
    assert_eq!(d["preparado_por"], "Sócia");
    // a capa e o plano de ação: números em sequência, cada ponto com o passo e o prazo
    assert!(d["manchete"]["rotulo"].is_string() && d["manchete"]["texto"].is_string(), "{d}");
    let numeros: Vec<i64> = pontos.iter().map(|p| p["numero"].as_i64().unwrap()).collect();
    assert_eq!(numeros, (1..=n as i64).collect::<Vec<_>>());
    assert!(pontos.iter().all(|p| !p["acao"].as_str().unwrap().is_empty() && !p["quando"].as_str().unwrap().is_empty()), "{d}");
    let texto = d["texto"].as_str().unwrap();
    assert!(texto.starts_with(&format!("Diagnóstico de {}", d["cliente"].as_str().unwrap())), "{texto}");
    assert!(texto.contains("\nPlano de ação\n1. "), "{texto}");
    for p in pontos {
        assert!(texto.contains(p["titulo"].as_str().unwrap()), "{texto}");
    }
    let simples = clientes.iter().find(|(id, _)| *id == cli).unwrap().1 == "simples_nacional";
    let tem_reforma = pontos.iter().any(|p| p["natureza"] == "reforma");
    assert_eq!(tem_reforma || d["reforma_motivo"].is_string(), simples, "{d}");
    assert_eq!(tem_reforma, d["janela"].is_object());

    // descartar tira do diagnóstico e avisa o escritório
    let o = pontos.iter().find(|p| p["chave"].is_string()).unwrap();
    let (s, _) = json_de(&app, "POST", &format!("/api/clientes/{cli}/oportunidades/decisao"), Some(json!({"chave": o["chave"], "decisao": "descartada"}))).await;
    assert_eq!(s, StatusCode::OK);
    let (_, d2) = json_de(&app, "GET", &format!("/api/clientes/{cli}/diagnostico"), None).await;
    assert_eq!(d2["pontos"].as_array().unwrap().len(), n - 1, "{d2}");
    assert_eq!(d2["descartadas"], 1);
    assert!(d2["avisos"].as_array().unwrap().iter().any(|a| a.as_str().unwrap().contains("descartada")), "{d2}");
    assert!(!d2["texto"].as_str().unwrap().contains(&format!("{}\nValor:", o["titulo"].as_str().unwrap())), "{d2}");

    // cliente de outro escritório ou inexistente: não encontrado
    assert_eq!(chamar(&app, "GET", "/api/clientes/999999/diagnostico", None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn checklist_do_ultimo_mes_de_pis_cofins_traz_a_transicao_da_reforma() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let por_regime = |r: &str| {
        let pool = est.pool.clone();
        let r = r.to_string();
        async move { sqlx::query_scalar::<_, i64>("SELECT id FROM clientes WHERE regime_tributario = ? ORDER BY id LIMIT 1").bind(r).fetch_one(&pool).await.unwrap() }
    };
    let (presumido, real, simples) = (por_regime("lucro_presumido").await, por_regime("lucro_real").await, por_regime("simples_nacional").await);
    let transicao = |ch: &Value| ch["itens"].as_array().unwrap().iter().filter(|i| i["transicao"].is_string()).cloned().collect::<Vec<_>>();

    // Lucro Presumido de serviços: último PIS/Cofins, retenção e CBS, cada um com o valor e a conta
    let (s, ch) = json_de(&app, "GET", &format!("/api/clientes/{presumido}/checklist?competencia=2027-02"), None).await;
    assert_eq!(s, StatusCode::OK, "{ch}");
    let t = transicao(&ch);
    let chaves: Vec<&str> = t.iter().map(|i| i["transicao"].as_str().unwrap()).collect();
    assert_eq!(chaves, vec!["ultimo_pis_cofins", "retencao_servicos", "primeira_cbs"], "{ch}");
    for i in &t {
        assert!(i["estimativa"]["centavos"].as_i64().unwrap() > 0, "{i}");
        assert!(!i["estimativa"]["passos"].as_array().unwrap().is_empty());
        assert_eq!(i["avulso"], false);
    }
    assert!(t[0]["estimativa"]["premissas"][0].as_str().unwrap().contains("fevereiro de 2027"), "{}", t[0]["estimativa"]);
    assert!(t[0]["descricao"].as_str().unwrap().contains("STF em 21/12/2026"), "{}", t[0]);
    // a base: com o mês em andamento, a média dos 3 meses anteriores (o mês pela metade engana); depois, o próprio mês
    let dia = |a, m, d| chrono::NaiveDate::from_ymd_opt(a, m, d).unwrap();
    let base = |hoje| dados::checklist::base_transicao(&est.pool, presumido, "2027-02", hoje);
    // dezembro pela metade não entra na média
    let durante = base(dia(2026, 12, 25)).await.unwrap().unwrap();
    assert_eq!(durante.origem, "média de setembro a novembro de 2026 (fevereiro de 2027 ainda não terminou)");
    assert_eq!(base(dia(2027, 2, 10)).await.unwrap().unwrap().origem, "média de outubro a dezembro de 2026 (fevereiro de 2027 ainda não terminou)");
    assert!(base(dia(2027, 3, 8)).await.unwrap().unwrap().origem.ends_with("(fevereiro de 2027 ainda sem receita)"));
    sqlx::query("UPDATE lancamentos SET data_competencia = '2027-02-10' WHERE cliente_id = ? AND data_competencia LIKE '2026-12-%'").bind(presumido).execute(&est.pool).await.unwrap();
    let depois = base(dia(2027, 3, 8)).await.unwrap().unwrap();
    assert_eq!(depois.origem, "fevereiro de 2027");
    assert!(durante.receita > depois.receita, "a demo tem só parte de dezembro: {} × {}", durante.receita, depois.receita);
    assert!(durante.servicos > 0.0 && durante.servicos <= durante.receita);
    // entram antes do fechamento
    let ordem = |ch: &Value, f: &dyn Fn(&Value) -> bool| ch["itens"].as_array().unwrap().iter().position(f).unwrap();
    assert!(ordem(&ch, &|i| i["transicao"] == "primeira_cbs") < ordem(&ch, &|i| i["automatica"] == "fechamento_gerado"));
    // concluir é manual, e o item não pode ser apagado como um avulso
    let id = t[0]["id"].as_i64().unwrap();
    let (s, v) = json_de(&app, "PATCH", &format!("/api/clientes/{presumido}/checklist/{id}"), Some(json!({"status": "feito"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(transicao(&v)[0]["situacao"], "feito");
    assert_eq!(chamar(&app, "DELETE", &format!("/api/clientes/{presumido}/checklist/{id}"), None).await.0, StatusCode::BAD_REQUEST);
    // ler de novo não duplica
    let (_, ch) = json_de(&app, "GET", &format!("/api/clientes/{presumido}/checklist?competencia=2027-02"), None).await;
    assert_eq!(transicao(&ch).len(), 3);

    // Lucro Real de mercadorias: sem retenção de serviços, com o saldo credor
    let (_, ch) = json_de(&app, "GET", &format!("/api/clientes/{real}/checklist?competencia=2027-02"), None).await;
    let chaves: Vec<String> = transicao(&ch).iter().map(|i| i["transicao"].as_str().unwrap().to_string()).collect();
    assert_eq!(chaves, vec!["ultimo_pis_cofins", "saldo_credor", "primeira_cbs"], "{ch}");

    // Simples e outros meses: nada da transição
    let (_, ch) = json_de(&app, "GET", &format!("/api/clientes/{simples}/checklist?competencia=2027-02"), None).await;
    assert!(transicao(&ch).is_empty());
    for mes in ["2026-12", "2027-01", "2027-03"] {
        let (_, ch) = json_de(&app, "GET", &format!("/api/clientes/{presumido}/checklist?competencia={mes}"), None).await;
        assert!(transicao(&ch).is_empty(), "{mes}");
    }
}

#[tokio::test]
async fn exporta_para_o_dominio_com_de_para_e_fechamento_revisado() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let cli: i64 = sqlx::query_scalar("SELECT id FROM clientes ORDER BY id LIMIT 1").fetch_one(&est.pool).await.unwrap();
    let comp = "2026-11";
    let base = format!("/api/clientes/{cli}/dominio");

    // sem revisão e sem de-para: nada sai, e a tela diz o que falta
    let (s, p) = json_de(&app, "GET", &format!("{base}?competencia={comp}"), None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["pronto"], false);
    let pend: Vec<String> = p["pendencias"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert!(pend.iter().any(|t| t.contains("revise o fechamento de novembro de 2026")), "{pend:?}");
    assert!(pend.iter().any(|t| t.contains("código reduzido")), "{pend:?}");
    let contas = p["contas"].as_array().unwrap().clone();
    assert!(contas.len() >= 3 && contas.iter().all(|c| c["codigo_dominio"].is_null()), "{p}");
    assert!(p["lancamentos"].as_u64().unwrap() > 0);
    let (s, t) = chamar(&app, "GET", &format!("{base}/exportar?competencia={comp}"), None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{t}");

    // fechamento revisado e de-para completo (código inválido é recusado)
    let (s, f) = json_de(&app, "POST", &format!("/api/clientes/{cli}/fechamentos"), Some(json!({"competencia": comp}))).await;
    assert!(s.is_success(), "{f}");
    let (s, r) = json_de(&app, "POST", &format!("/api/clientes/{cli}/fechamentos/{comp}/revisao"), Some(json!({"confirmar_pendencias": true}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (s, _) = json_de(&app, "PUT", &format!("{base}/contas"), Some(json!({"contas": [{"conta": contas[0]["conta"], "nome": contas[0]["nome"], "codigo": "1.1.2"}]}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let depara: Vec<Value> = contas.iter().enumerate().map(|(i, c)| json!({"conta": c["conta"], "nome": c["nome"], "codigo": format!("0{}", 100 + i)})).collect();
    let (s, v) = json_de(&app, "PUT", &format!("{base}/contas"), Some(json!({"contas": depara}))).await;
    assert_eq!((s, v["salvas"].as_u64()), (StatusCode::OK, Some(contas.len() as u64)), "{v}");
    let (_, p) = json_de(&app, "GET", &format!("{base}?competencia={comp}"), None).await;
    assert_eq!(p["pronto"], true, "{p}");
    assert_eq!(p["contas"][0]["codigo_dominio"], "100", "zeros à esquerda saem");

    // o arquivo: cabeçalho com o CNPJ, um 6000 X por 6100, CRLF, só ASCII, total igual ao preparo
    let (s, arq) = chamar(&app, "GET", &format!("{base}/exportar?competencia={comp}"), None).await;
    assert_eq!(s, StatusCode::OK, "{arq}");
    assert!(arq.is_ascii() && arq.ends_with("\r\n"));
    let linhas: Vec<&str> = arq.trim_end().split("\r\n").collect();
    let cnpj: String = sqlx::query_scalar("SELECT cnpj FROM clientes WHERE id = ?").bind(cli).fetch_one(&est.pool).await.unwrap();
    assert_eq!(linhas[0], format!("|0000|{cnpj}|"));
    let lotes: Vec<&&str> = linhas.iter().filter(|l| l.starts_with("|6100|")).collect();
    assert_eq!(lotes.len() as u64, p["lotes"].as_u64().unwrap());
    assert_eq!(linhas.iter().filter(|l| **l == "|6000|X||||").count(), lotes.len());
    let mut total = 0i64;
    for l in &lotes {
        let campos: Vec<&str> = l.split('|').collect();
        // |6100|dd/mm/aaaa|débito|crédito|valor||histórico||||
        assert_eq!(campos.len(), 12, "{l}");
        assert!(campos[2].ends_with("/11/2026") && campos[3] != campos[4] && campos[6].is_empty() && !campos[7].is_empty(), "{l}");
        let (r, c) = campos[5].split_once(',').unwrap();
        total += r.parse::<i64>().unwrap() * 100 + c.parse::<i64>().unwrap();
    }
    assert_eq!(total as f64 / 100.0, p["total"].as_f64().unwrap());

    // o mês fica marcado como exportado
    let (_, p) = json_de(&app, "GET", &format!("{base}?competencia={comp}"), None).await;
    assert_eq!(p["ja_exportado"].as_array().unwrap().len(), 1, "{p}");
    assert_eq!(p["ja_exportado"][0]["lotes"], p["lotes"]);

    // conta que mudou de nome desde o de-para: pede confirmação e o arquivo trava
    sqlx::query("UPDATE dominio_contas SET nome = 'nome antigo' WHERE cliente_id = ? AND conta = ?").bind(cli).bind(contas[0]["conta"].as_str().unwrap()).execute(&est.pool).await.unwrap();
    let (_, p) = json_de(&app, "GET", &format!("{base}?competencia={comp}"), None).await;
    assert_eq!((p["pronto"].as_bool(), p["contas"][0]["mudou"].as_bool()), (Some(false), Some(true)), "{p}");
}

#[tokio::test]
async fn caixa_de_13_semanas_fecha_semana_a_semana() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (_, clientes) = json_de(&app, "GET", "/api/clientes", None).await;
    for c in clientes.as_array().unwrap() {
        let id = c["id"].as_i64().unwrap();
        let (s, p) = json_de(&app, "GET", &format!("/api/clientes/{id}/caixa-13-semanas"), None).await;
        assert_eq!(s, StatusCode::OK, "{p}");
        let semanas = p["semanas"].as_array().unwrap();
        assert_eq!(semanas.len(), 13);
        let mut saldo = p["saldo_atual"].as_f64().unwrap();
        for w in semanas {
            saldo += w["entradas"].as_f64().unwrap() - w["saidas"].as_f64().unwrap();
            assert!((w["saldo_final"].as_f64().unwrap() - saldo).abs() < 0.01, "{w}");
        }
    }
    // a falta de caixa aparece nas oportunidades como risco
    let (_, o) = json_de(&app, "GET", "/api/oportunidades", None).await;
    assert!(o["itens"].as_array().unwrap().iter().any(|i| i["tipo"] == "falta_de_caixa" && i["natureza"] == "risco"), "{o}");
    let (s, _) = json_de(&app, "GET", "/api/clientes/999/caixa-13-semanas", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn resultado_por_dia_fecha_com_o_painel() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (_, clientes) = json_de(&app, "GET", "/api/clientes", None).await;
    let id = clientes[0]["id"].as_i64().unwrap();
    let base = format!("/api/clientes/{id}/resultado-por-dia");
    let (_, painel) = json_de(&app, "GET", &format!("/api/clientes/{id}/resumo?competencia=2026-10"), None).await;
    for (p, n) in [("dia", 31), ("semana", 5), ("quinzena", 2), ("mes", 1)] {
        let (s, r) = json_de(&app, "GET", &format!("{base}?competencia=2026-10&periodo={p}"), None).await;
        assert_eq!(s, StatusCode::OK, "{r}");
        let periodos = r["periodos"].as_array().unwrap();
        assert_eq!((periodos.len(), &r["periodo"]), (n, &json!(p)));
        assert_eq!(periodos[n - 1]["acumulado"], painel["resultado"], "{p}");
        assert!(r["contas"].as_array().unwrap().iter().all(|c| !c["passos"].as_array().unwrap().is_empty()));
    }
    for ruim in ["?periodo=ano", "?competencia=2026-13", "?competencia=2999-01"] {
        assert_eq!(json_de(&app, "GET", &format!("{base}{ruim}"), None).await.0, StatusCode::BAD_REQUEST, "{ruim}");
    }
    assert_eq!(json_de(&app, "GET", &format!("{base}?competencia=2020-01"), None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(json_de(&app, "GET", "/api/clientes/999/resultado-por-dia", None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn comparacao_por_cnae() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    let (_, demo) = json_de(&app, "POST", "/api/demo", None).await;
    let id = demo["clientes"][0]["id"].as_i64().unwrap();
    let (s, b) = json_de(&app, "GET", &format!("/api/clientes/{id}/benchmark"), None).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!((b["cnae_formatado"].as_str(), b["nivel"].as_str(), b["empresas"].as_i64()), (Some("1091-1/02"), Some("subclasse"), Some(8)), "{b}");
    assert_eq!(b["composicao"]["referencia"], 8);
    assert!(b["indicadores"].as_array().unwrap().iter().any(|i| i["impacto_mensal"].as_f64().is_some_and(|v| v > 0.0)), "{b}");
    // CNAE inválido, depois outra divisão sem empresas suficientes
    let (s, _) = json_de(&app, "PUT", &format!("/api/clientes/{id}/cnae"), Some(json!({"cnae": "123"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, b) = json_de(&app, "PUT", &format!("/api/clientes/{id}/cnae"), Some(json!({"cnae": "5611-2/01"}))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(b["nivel"].is_null() && b["resumo"].as_str().unwrap().contains("divisão CNAE 56"), "{b}");
    // a rede é uma configuração do escritório
    let (_, cfg) = json_de(&app, "PUT", "/api/escritorio/configuracao", Some(json!({"dia_fechamento_auto": null, "dia_preparo_auto": null, "benchmark_rede": true}))).await;
    assert_eq!(cfg["benchmark_rede"], true, "{cfg}");
    let (_, b) = json_de(&app, "GET", &format!("/api/clientes/{id}/benchmark"), None).await;
    assert_eq!(b["rede"], true);
    let (s, _) = json_de(&app, "GET", "/api/clientes/999/benchmark", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn memoria_do_escritorio_anota_e_tira_o_que_nao_se_repete() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (_, clientes) = json_de(&app, "GET", "/api/clientes", None).await;
    let padaria = clientes.as_array().unwrap().iter().find(|c| c["nome"].as_str().unwrap().contains("Padaria")).unwrap();
    let id = padaria["id"].as_i64().unwrap();
    let (s, pq) = json_de(&app, "GET", &format!("/api/clientes/{id}/por-que-mudou?competencia=2026-11"), None).await;
    assert_eq!(s, StatusCode::OK);
    let anotacao = &pq["anotacoes"][0];
    assert_eq!(anotacao["conta"], "Manutenção de equipamentos");
    let sem = &pq["sem_nao_recorrentes"];
    let esperado = pq["resultado_atual"].as_f64().unwrap() - sem["retirado"].as_f64().unwrap();
    assert!((sem["resultado_recorrente"].as_f64().unwrap() - esperado).abs() < 0.005, "{pq}");

    // anotação do mês todo + uma conta; validação
    let (s, nova) = json_de(&app, "POST", &format!("/api/clientes/{id}/anotacoes"),
        Some(json!({"competencia": "2026-11", "texto": "Mudança de fornecedor de farinha"}))).await;
    assert_eq!(s, StatusCode::OK, "{nova}");
    let (s, _) = json_de(&app, "POST", &format!("/api/clientes/{id}/anotacoes"),
        Some(json!({"competencia": "2026-11", "texto": "x", "nao_recorrente": true}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, lista) = json_de(&app, "GET", "/api/memoria?busca=farinha", None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1);
    // em dezembro, a anotação de novembro volta como memória
    let (_, dez) = json_de(&app, "GET", &format!("/api/clientes/{id}/por-que-mudou?competencia=2026-12"), None).await;
    assert!(dez["anteriores"].as_array().unwrap().iter().any(|a| a["texto"].as_str().unwrap().contains("farinha")), "{dez}");
    let aid = nova["id"].as_i64().unwrap();
    assert_eq!(chamar(&app, "DELETE", &format!("/api/clientes/{id}/anotacoes/{aid}"), None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(chamar(&app, "DELETE", &format!("/api/clientes/{id}/anotacoes/{aid}"), None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn reforma_tributaria_compara_das_e_por_fora_com_lei() {
    let (est, _d) = estado(None).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let (_, clientes) = json_de(&app, "GET", "/api/clientes", None).await;
    let ids: Vec<i64> = clientes.as_array().unwrap().iter().map(|c| c["id"].as_i64().unwrap()).collect();
    let mut achou = None;
    for id in &ids {
        let (s, r) = json_de(&app, "GET", &format!("/api/clientes/{id}/reforma?b2b=80"), None).await;
        if s == StatusCode::OK {
            achou = Some((*id, r));
            break;
        }
    }
    let (id, r) = achou.expect("ao menos um cliente da demo tem anexo do Simples");
    assert_eq!(r["fracao_b2b"].as_f64().unwrap(), 0.8);
    assert_eq!(r["passos"].as_array().unwrap().len(), 8);
    assert!(r["legislacao"].as_array().unwrap().iter().any(|l| l["dispositivo"].as_str().unwrap().contains("41")));
    let extra = r["por_fora"]["custo_empresa"].as_f64().unwrap() - r["dentro"]["custo_empresa"].as_f64().unwrap();
    assert!((r["custo_extra"].as_f64().unwrap() - extra).abs() < 0.02, "{r}");
    // alíquota maior encarece o por fora
    let (_, r2) = json_de(&app, "GET", &format!("/api/clientes/{id}/reforma?b2b=80&cbs=11.2"), None).await;
    assert!(r2["por_fora"]["custo_empresa"].as_f64().unwrap() >= r["por_fora"]["custo_empresa"].as_f64().unwrap());
    let (s, _) = json_de(&app, "GET", &format!("/api/clientes/{id}/reforma?b2b=150"), None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

/// Aprovar enquanto outro gera ou edita: o número e o texto aprovados são os que o contador viu.
#[tokio::test]
async fn mes_aprovado_no_meio_da_geracao_nao_e_trocado() {
    let texto = |t: &str| BetaMessage::mock(json!({ "resumo_executivo": t, "destaques": [], "alertas": [], "perguntas_para_o_cliente": [], "pendencias": [] }).to_string());
    let api = MockHttpClient::new();
    api.push_message(texto("Texto que o contador leu."));
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (est, dir) = estado(Some(ia)).await;
    let app = logado(est.clone()).await;
    json_de(&app, "POST", "/api/demo", None).await;
    let gerar = || json_de(&app, "POST", "/api/clientes/1/fechamentos", Some(json!({"competencia": "2026-11"})));
    assert_eq!(gerar().await.0, StatusCode::OK);
    let gravado = || async { sqlx::query_as::<_, (String, String, String)>("SELECT status, metricas, explicacao FROM fechamentos WHERE cliente_id = 1").fetch_one(&est.pool).await.unwrap() };
    let visto = gravado().await;

    // a base muda, alguém manda gerar de novo e, enquanto a IA escreve, o mês é aprovado
    sqlx::query("UPDATE lancamentos SET valor = valor + 1000 WHERE id = (SELECT MIN(id) FROM lancamentos WHERE cliente_id = 1 AND data_competencia LIKE '2026-11%' AND status <> 'cancelado')").execute(&est.pool).await.unwrap();
    let url = format!("sqlite://{}", dir.path().join("api.db").display());
    let resposta = serde_json::to_string(&texto("Texto que ninguém aprovou.")).unwrap();
    api.push_handler(move |_, _| async move {
        // em outra linha de execução, sem ceder a vez: o relógio falso do teste estouraria o tempo
        std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
                let p = sqlx::SqlitePool::connect(&url).await.unwrap();
                sqlx::query("UPDATE fechamentos SET status = 'revisado', revisado_por = 'Ana' WHERE cliente_id = 1").execute(&p).await.unwrap();
            })
        })
        .join()
        .unwrap();
        Ok(axum::http::Response::builder().header("content-type", "application/json").body(resposta.into()).unwrap())
    });
    let (s, r) = gerar().await;
    let agora = gravado().await;
    assert_eq!((agora.0.as_str(), &agora.1, &agora.2), ("revisado", &visto.1, &visto.2), "o aprovado fica como foi aprovado");
    assert_eq!(s, StatusCode::CONFLICT, "{r}");

    // o rascunho muda entre a conferência e a aprovação: não aprova o que ninguém viu
    sqlx::query("UPDATE fechamentos SET status = 'rascunho', revisado_por = NULL").execute(&est.pool).await.unwrap();
    api.push_message(texto("Texto novo."));
    assert_eq!(gerar().await.0, StatusCode::OK);
    sqlx::raw_sql("CREATE TRIGGER outro_gerou AFTER INSERT ON auditoria WHEN NEW.cliente_id = 1 AND NEW.detalhe IS NOT NULL
                   BEGIN UPDATE fechamentos SET metricas = json_set(metricas, '$.resultado', 1) WHERE cliente_id = 1; END")
        .execute(&est.pool)
        .await
        .unwrap();
    let (s, r) = json_de(&app, "POST", "/api/clientes/1/fechamentos/2026-11/revisao", Some(json!({ "confirmar_pendencias": true }))).await;
    assert_eq!((s, gravado().await.0.as_str()), (StatusCode::CONFLICT, "rascunho"), "{r}");
    sqlx::raw_sql("DROP TRIGGER outro_gerou").execute(&est.pool).await.unwrap();

    // aprovado enquanto outro editava o texto: a edição não entra no mês aprovado
    sqlx::raw_sql("CREATE TRIGGER outro_aprovou AFTER INSERT ON fechamento_edicoes BEGIN UPDATE fechamentos SET status = 'revisado' WHERE id = NEW.fechamento_id; END").execute(&est.pool).await.unwrap();
    let nova = json!({ "resumo_executivo": "Editado tarde.", "destaques": [], "alertas": [], "perguntas_para_o_cliente": [], "pendencias": [] });
    let (s, r) = json_de(&app, "PUT", "/api/clientes/1/fechamentos/2026-11/explicacao", Some(nova)).await;
    assert_eq!(s, StatusCode::CONFLICT, "{r}");
    assert!(!gravado().await.2.contains("Editado tarde"));
}

/// Rota de API que não existe é 404 em JSON, mesmo com o front-end servido junto (antes vinha o index.html com 200).
#[tokio::test]
async fn rota_de_api_inexistente_e_404() {
    let (est, _d) = estado(None).await;
    let app = logado(est).await;
    for (metodo, uri) in [("GET", "/api/nao-existe"), ("POST", "/api/clientes/1/nao-existe")] {
        let (s, v) = json_de(&app, metodo, uri, None).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{metodo} {uri}");
        assert!(v.is_object(), "{metodo} {uri}: {v}");
    }
}
