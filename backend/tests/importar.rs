//! `POST /api/importar`: planilha de qualquer formato → clientes, base e fechamento.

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

const ARQUIVO: &str = "padaria-pao.csv";

fn csv() -> Vec<u8> {
    std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../dados/exemplos/extrato_baguncado.csv")).unwrap()
}

async fn app(ia: Option<Ia>) -> (Router, tempfile::TempDir) {
    let (a, _, d) = app_com_estado(ia).await;
    (a, d)
}

async fn app_com_estado(ia: Option<Ia>) -> (Router, backend::AppEstado, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("imp.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let cofre = dados::cofre::Cofre::com_chave(&[7; 32]);
    let estado = Arc::new(Estado { pool, pool_leitura, cofre, ia, armazem: dados::armazem::Armazem::memoria() });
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

async fn enviar(app: &Router, bytes: &[u8]) -> (StatusCode, Value) {
    enviar_para(app, "/api/importar", ARQUIVO, bytes).await
}

async fn enviar_para(app: &Router, uri: &str, nome: &str, bytes: &[u8]) -> (StatusCode, Value) {
    let f = "frnt";
    let mut corpo = format!("--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"{nome}\"\r\nContent-Type: text/csv\r\n\r\n").into_bytes();
    corpo.extend_from_slice(bytes);
    corpo.extend_from_slice(format!("\r\n--{f}--\r\n").as_bytes());
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", format!("multipart/form-data; boundary={f}"))
        .body(Body::from(corpo))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let s = resp.status();
    (s, serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap_or(Value::Null))
}

async fn get(app: &Router, uri: &str) -> Value {
    let resp = app.clone().oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "{uri}");
    serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

fn grupo_de(plano: &Value, trecho: &str) -> String {
    plano["contas"].as_array().unwrap().iter().find(|c| c["nome"].as_str().unwrap().to_lowercase().contains(trecho)).unwrap_or_else(|| panic!("{trecho}: {plano}"))["grupo"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn sem_ia_regras_leem_e_gravam_pelo_pipeline() {
    let (app, _d) = app(None).await;
    let (s, r) = enviar(&app, &csv()).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["leitura_por"], "regras");
    let e = &r["empresas"][0];
    assert_eq!(r["empresas"].as_array().unwrap().len(), 1);
    assert_eq!(e["nome"], "Padaria Pão LTDA");
    assert_eq!(e["cliente_novo"], true);
    assert_eq!(e["conferencia"]["confere"], true);
    assert_eq!(e["ingestao"]["fonte_tipo"], "planilha_lida");
    assert_eq!(e["ingestao"]["status"], "sucesso", "{e}");
    assert_eq!(e["ingestao"]["padronizados"]["lancamentos"], 12);
    assert_eq!(e["fechamento"]["competencia"], "2026-11");
    assert_eq!(e["fechamento"]["gerado_por"], "regras");
    assert!(r["descartes"].as_array().unwrap().iter().any(|d| d["conteudo"].as_str().unwrap_or("").to_lowercase().contains("saldo")), "{r}");

    // os números do painel saem do SQL: 5.600,10 + 3.880,00 de receita em novembro
    let id = e["cliente_id"].as_i64().unwrap();
    let resumo = get(&app, &format!("/api/clientes/{id}/resumo?competencia=2026-11")).await;
    assert_eq!(resumo["receita"], 9480.1, "{resumo}");
    assert_eq!(resumo["despesa"], 12169.9);

    let fech = get(&app, &format!("/api/clientes/{id}/fechamentos")).await;
    assert!(fech.as_array().unwrap().iter().any(|f| f["competencia"] == "2026-11"));

    // reenviar o mesmo arquivo não duplica nem cria outro cliente
    let (s, r2) = enviar(&app, &csv()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r2["empresas"][0]["cliente_id"], id);
    assert_eq!(r2["empresas"][0]["cliente_novo"], false);
    assert_eq!(r2["empresas"][0]["ingestao"]["brutos_novos"], 0);
    assert_eq!(r2["empresas"][0]["ingestao"]["brutos_iguais"], 12);
    assert_eq!(get(&app, "/api/clientes").await.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn com_ia_mapeamento_e_classificacao_entram_com_travas() {
    // o que o motor enxerga, para montar as respostas da IA simulada
    let arq = motor::planilha::ler(ARQUIVO, &csv()).unwrap();
    let regras = motor::planilha::sugerir(&arq);
    let leitura = motor::planilha::aplicar(&arq, &regras).unwrap();
    let itens: Vec<Value> = leitura
        .chaves
        .iter()
        .enumerate()
        .map(|(n, c)| {
            let k = c.chave.to_lowercase();
            let (cat, grupo, tipo) = if k.contains("farinha") {
                ("Farinha", "custos", "receita") // tipo errado de propósito: o grupo manda
            } else if k.contains("vendas") {
                ("Vendas", "receita_bruta", "receita")
            } else if k.contains("aluguel") {
                ("Aluguel", "despesas_operacionais", "despesa")
            } else {
                ("Outros", "grupo_inventado", "despesa")
            };
            json!({"n": n, "categoria": cat, "grupo": grupo, "tipo": tipo})
        })
        .collect();

    let api = MockHttpClient::new();
    let proposta = json!({
        "mapeamento": regras,
        "empresas": [{"nome": "Padaria Pão LTDA", "atividade": "padaria", "anexo_simples": "I", "regime": "simples_nacional"}],
        "observacoes": ["Extrato com linha de saldo final, que não é lançamento."]
    });
    api.push_message(BetaMessage::mock(format!("Aqui está:\n```json\n{proposta}\n```")));
    api.push_message(BetaMessage::mock(json!({"itens": itens}).to_string()));
    let explicacao = json!({
        "resumo_executivo": "Mês com vendas no cartão e no PIX; o aluguel e a folha seguem como os maiores gastos.",
        "destaques": [{"titulo": "Vendas", "explicacao": "Vieram do cartão e do PIX."}],
        "alertas": [], "perguntas_para_o_cliente": ["Há vendas em dinheiro fora do extrato?"], "pendencias": []
    });
    api.push_message(BetaMessage::mock(explicacao.to_string()));
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (app, _d) = app(Some(ia)).await;

    let (s, r) = enviar(&app, &csv()).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["leitura_por"], "ia", "{r}");
    assert_eq!(r["classificacao_por"], "ia");
    assert_eq!(r["observacoes"][0], "Extrato com linha de saldo final, que não é lançamento.");
    let e = &r["empresas"][0];
    assert_eq!(e["conferencia"]["confere"], true);
    assert_eq!(e["fechamento"]["gerado_por"], "claude-opus-5-5", "{e}");
    let id = e["cliente_id"].as_i64().unwrap();

    let plano = get(&app, &format!("/api/clientes/{id}/plano-contas")).await;
    assert_eq!(grupo_de(&plano, "farinha"), "custos");
    assert_eq!(grupo_de(&plano, "vendas"), "receita_bruta");
    assert_eq!(grupo_de(&plano, "aluguel"), "despesas_operacionais");
    // o grupo manda no tipo: farinha (custo) é despesa mesmo com a IA dizendo receita
    let farinha = plano["contas"].as_array().unwrap().iter().find(|c| c["nome"].as_str().unwrap().contains("Farinha")).unwrap();
    assert_eq!(farinha["tipo"], "despesa");

    let clientes = get(&app, "/api/clientes").await;
    assert_eq!(clientes[0]["regime_tributario"], "simples_nacional");
    // o anexo sugerido pela IA já vem configurado: a estimativa do Simples responde (sem anexo seria 400)
    get(&app, &format!("/api/clientes/{id}/simples?competencia=2026-11")).await;

    // pedidos à IA: amostra com as linhas; esforço baixo; fallback do servidor
    let reqs = api.requests();
    let pedido = reqs[0].json();
    assert!(pedido["messages"][0]["content"].to_string().contains("SALDO FINAL"));
    assert_eq!(pedido["output_config"]["effort"], "low");
    assert_eq!(pedido["fallbacks"], "default");

    // o uso da IA na leitura e na classificação entra na conta do escritório (mapear + classificar + fechamento)
    let op = get(&app, "/api/operacao").await;
    assert_eq!(op["valor"]["ia_30d"]["chamadas"], 3, "{op}");

    // registro de cada chamada: a que se refere, quanto demorou, por que parou
    let reg = get(&app, "/api/ia/registro").await;
    let ch = reg["chamadas"].as_array().unwrap();
    assert_eq!(ch.len(), 3, "{reg}");
    let origens: Vec<&str> = ch.iter().map(|c| c["origem"].as_str().unwrap()).collect();
    assert_eq!(origens, ["fechamento", "classificacao_planilha", "leitura_planilha"]);
    assert!(ch[2]["referencia"].as_str().unwrap().starts_with("importacao:"), "{reg}");
    assert_eq!(ch[0]["referencia"], "fechamento:2026-11");
    assert!(ch.iter().all(|c| c["duracao_ms"].is_i64() && c["erro"].is_null()));
    assert_eq!(ch[2]["parada"], "end_turn");
    assert_eq!(reg["resumo_30d"].as_array().unwrap().len(), 3);
    let so_leitura = get(&app, "/api/ia/registro?origem=leitura_planilha").await;
    assert_eq!(so_leitura["chamadas"].as_array().unwrap().len(), 1);
}

async fn json(app: &Router, metodo: &str, uri: &str, corpo: Value) -> StatusCode {
    let req = Request::builder().method(metodo).uri(uri).header("content-type", "application/json").body(Body::from(corpo.to_string())).unwrap();
    app.clone().oneshot(req).await.unwrap().status()
}

#[tokio::test]
async fn reenvio_renomeado_e_editado_substitui_os_meses_sem_duplicar() {
    let (app, _d) = app(None).await;
    let (_, r) = enviar(&app, &csv()).await;
    let id = r["empresas"][0]["cliente_id"].as_i64().unwrap();

    // o cliente renomeia o arquivo, apaga o aluguel de novembro, corrige a farinha e insere uma venda no meio
    let editado = String::from_utf8(csv()).unwrap()
        .replace("05/11/2026;PAG ALUGUEL NOVEMBRO;-3.500,00\n", "")
        .replace("12/11/2026;FORNECEDOR FARINHA SA;-2.410,00", "12/11/2026;FORNECEDOR FARINHA SA;-2.400,00")
        .replace("15/10/2026;VENDAS PIX;4.020,00\n", "15/10/2026;VENDAS PIX;4.020,00\n16/10/2026;VENDAS DINHEIRO;300,00\n");
    let (s, r2) = enviar_para(&app, "/api/importar", "extrato atualizado (2).csv", editado.as_bytes()).await;
    assert_eq!(s, StatusCode::OK, "{r2}");
    let e = &r2["empresas"][0];
    assert_eq!(e["cliente_id"], id);
    assert_eq!(e["ingestao"]["padronizados"]["removidos"], 2, "{e}"); // aluguel apagado + farinha antiga
    let fontes = get(&app, &format!("/api/clientes/{id}/fontes")).await;
    assert_eq!(fontes.as_array().unwrap().len(), 1, "a mesma estrutura cai na mesma fonte: {fontes}");

    let nov = get(&app, &format!("/api/clientes/{id}/resumo?competencia=2026-11")).await;
    assert_eq!(nov["despesa"], 12169.9 - 3500.0 - 10.0);
    let out = get(&app, &format!("/api/clientes/{id}/resumo?competencia=2026-10")).await;
    assert_eq!(out["receita"], 5254.5 + 300.0);
}

#[tokio::test]
async fn duplicidade_entre_fontes_o_contador_decide() {
    let (app, _d) = app(None).await;
    let (_, r) = enviar(&app, &csv()).await;
    let id = r["empresas"][0]["cliente_id"].as_i64().unwrap();
    assert_eq!(r["empresas"][0]["duplicidades"], 0);

    // a mesma conta de aluguel chega pelo contas a pagar (outra fonte), com data a 2 dias
    let cp = "Data;Descrição;Valor;Tipo;Situação\n07/11/2026;Aluguel loja;3.500,00;Despesa;Pago\n08/11/2026;Material limpeza;120,00;Despesa;Pago\n";
    let (s, ing) = enviar_para(&app, &format!("/api/clientes/{id}/arquivos"), "contas_pagar.csv", cp.as_bytes()).await;
    assert_eq!(s, StatusCode::OK, "{ing}");
    let antes = get(&app, &format!("/api/clientes/{id}/resumo?competencia=2026-11")).await["despesa"].as_f64().unwrap();

    let d = get(&app, &format!("/api/clientes/{id}/duplicidades")).await;
    let pares = d["pares"].as_array().unwrap();
    assert_eq!(pares.len(), 1, "{d}");
    let par = &pares[0];
    assert_eq!(par["a"]["valor"], 3500.0);
    let (ignorar, manter) = (par["sugerido_ignorar"].as_i64().unwrap(), if par["a"]["id"] == par["sugerido_ignorar"] { par["b"]["id"].as_i64().unwrap() } else { par["a"]["id"].as_i64().unwrap() });
    assert_eq!(json(&app, "POST", &format!("/api/clientes/{id}/duplicidades"), json!({"ignorar": ignorar, "manter": manter})).await, StatusCode::NO_CONTENT);
    let depois = get(&app, &format!("/api/clientes/{id}/resumo?competencia=2026-11")).await["despesa"].as_f64().unwrap();
    assert_eq!(((antes - depois) * 100.0).round() / 100.0, 3500.0);
    assert_eq!(get(&app, &format!("/api/clientes/{id}/duplicidades")).await["pares"].as_array().unwrap().len(), 0);

    // a decisão sobrevive a uma nova ingestão das duas fontes
    enviar(&app, &csv()).await;
    enviar_para(&app, &format!("/api/clientes/{id}/arquivos"), "contas_pagar.csv", cp.as_bytes()).await;
    assert_eq!(get(&app, &format!("/api/clientes/{id}/resumo?competencia=2026-11")).await["despesa"].as_f64().unwrap(), depois);

    // desfazer devolve o lançamento aos cálculos
    let decisao = get(&app, &format!("/api/clientes/{id}/duplicidades")).await["decisoes"][0]["id"].as_i64().unwrap();
    assert_eq!(json(&app, "DELETE", &format!("/api/clientes/{id}/duplicidades/{decisao}"), json!({})).await, StatusCode::NO_CONTENT);
    assert_eq!(get(&app, &format!("/api/clientes/{id}/resumo?competencia=2026-11")).await["despesa"].as_f64().unwrap(), antes);

    // "não é duplicado": os dois ficam e o par sai da lista
    let par = &get(&app, &format!("/api/clientes/{id}/duplicidades")).await["pares"][0];
    let (a, b) = (par["a"]["id"].as_i64().unwrap(), par["b"]["id"].as_i64().unwrap());
    assert_eq!(json(&app, "POST", &format!("/api/clientes/{id}/duplicidades"), json!({"manter_ambos": [a, b]})).await, StatusCode::NO_CONTENT);
    assert_eq!(get(&app, &format!("/api/clientes/{id}/duplicidades")).await["pares"].as_array().unwrap().len(), 0);
    assert_eq!(get(&app, &format!("/api/clientes/{id}/resumo?competencia=2026-11")).await["despesa"].as_f64().unwrap(), antes);
}

fn explicacao_ia() -> String {
    json!({"resumo_executivo": "Mês com vendas no cartão e no PIX.", "destaques": [], "alertas": [],
           "perguntas_para_o_cliente": [], "pendencias": []}).to_string()
}

#[tokio::test]
async fn mesma_estrutura_no_mes_seguinte_nao_chama_a_ia_e_arquivo_fica_guardado() {
    let arq = motor::planilha::ler(ARQUIVO, &csv()).unwrap();
    let regras = motor::planilha::sugerir(&arq);
    let leitura = motor::planilha::aplicar(&arq, &regras).unwrap();
    let itens: Vec<Value> = (0..leitura.chaves.len()).map(|n| json!({"n": n, "categoria": format!("Conta {n}"), "grupo": "despesas_operacionais", "tipo": "despesa"})).collect();
    let api = MockHttpClient::new();
    api.push_message(BetaMessage::mock(json!({"mapeamento": regras, "empresas": [{"nome": "Padaria Pão LTDA", "atividade": "padaria"}], "observacoes": []}).to_string()));
    api.push_message(BetaMessage::mock(json!({"itens": itens}).to_string()));
    api.push_message(BetaMessage::mock(explicacao_ia()));
    api.push_message(BetaMessage::mock(explicacao_ia()));
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (app, _d) = app(Some(ia)).await;

    let (s, r) = enviar(&app, &csv()).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["leitura_por"], "ia");
    assert_eq!(api.requests().len(), 3);

    // dezembro: outro arquivo, outros valores, mesma estrutura
    let dez = "Extrato conta corrente - Padaria Pão LTDA\n\nData;Histórico;Valor (R$)\n03/12/2026;VENDAS CARTAO DEBITO;2.000,00\n05/12/2026;PAG ALUGUEL DEZEMBRO;-3.500,00\n";
    let (s, r2) = enviar_para(&app, "/api/importar", "extrato dezembro.csv", dez.as_bytes()).await;
    assert_eq!(s, StatusCode::OK, "{r2}");
    assert_eq!(r2["leitura_por"], "memoria", "{r2}");
    assert_eq!(r2["classificacao_por"], "memoria");
    assert_eq!(r2["leitura_id"], r["leitura_id"]);
    // só a explicação do fechamento foi à IA: nada de mapear nem classificar de novo
    assert_eq!(api.requests().len(), 4);
    assert_eq!(api.requests()[3].json()["output_config"]["format"]["type"], "json_schema");
    assert!(r2["etapas"].as_array().unwrap().iter().any(|e| e["por"] == "memoria"));

    let id = r["empresas"][0]["cliente_id"].as_i64().unwrap();
    let arquivos = get(&app, &format!("/api/clientes/{id}/arquivos")).await;
    assert_eq!(arquivos.as_array().unwrap().len(), 2, "{arquivos}");
    let leituras = get(&app, "/api/leituras").await;
    assert_eq!(leituras.as_array().unwrap().len(), 1);
    assert_eq!(leituras[0]["usos"], 1);
}

#[tokio::test]
async fn correcao_do_contador_vale_para_o_proximo_envio_e_arquivo_pode_ser_relido() {
    let (app, _d) = app(None).await;
    let (_, r) = enviar(&app, &csv()).await;
    let id = r["empresas"][0]["cliente_id"].as_i64().unwrap();
    let plano = get(&app, &format!("/api/clientes/{id}/plano-contas")).await;
    let aluguel = plano["contas"].as_array().unwrap().iter().find(|c| c["nome"].as_str().unwrap().to_lowercase().contains("aluguel")).unwrap().clone();
    assert_ne!(aluguel["grupo"], "custos");
    assert_eq!(json(&app, "PUT", &format!("/api/clientes/{id}/plano-contas/{}", aluguel["id"]), json!({"grupo": "custos"})).await, StatusCode::OK);

    // outra empresa do escritório manda o mesmo tipo de extrato
    let outra = "Extrato conta corrente - Confeitaria Doce LTDA\n\nData;Histórico;Valor (R$)\n03/11/2026;VENDAS PIX;900,00\n05/11/2026;PAG ALUGUEL NOVEMBRO;-1.200,00\n";
    let (s, r2) = enviar_para(&app, "/api/importar", "doce.csv", outra.as_bytes()).await;
    assert_eq!(s, StatusCode::OK, "{r2}");
    let id2 = r2["empresas"][0]["cliente_id"].as_i64().unwrap();
    assert_ne!(id2, id);
    let plano2 = get(&app, &format!("/api/clientes/{id2}/plano-contas")).await;
    assert_eq!(grupo_de(&plano2, "aluguel"), "custos", "{r2}");

    // reler o arquivo guardado dá o mesmo resultado, sem duplicar
    let arquivo = get(&app, &format!("/api/clientes/{id}/arquivos")).await[0]["id"].as_i64().unwrap();
    let req = Request::builder().method("POST").uri(format!("/api/arquivos-enviados/{arquivo}/reler")).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let rr: Value = serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(rr["empresas"][0]["cliente_id"], id);
    // as 2 linhas de aluguel ganham nova versão bruta (o grupo mudou pela correção); nada duplica
    assert_eq!(rr["empresas"][0]["ingestao"]["brutos_novos"], 2, "{rr}");
    assert!(rr["empresas"][0]["ingestao"]["padronizados"]["removidos"].is_null());
    let nov = get(&app, &format!("/api/clientes/{id}/resumo?competencia=2026-11")).await;
    assert_eq!((nov["receita"].as_f64(), nov["despesa"].as_f64()), (Some(9480.1), Some(12169.9)));

    // esquecer a leitura
    let leitura = get(&app, "/api/leituras").await[0]["id"].as_i64().unwrap();
    assert_eq!(json(&app, "DELETE", &format!("/api/leituras/{leitura}"), json!({})).await, StatusCode::NO_CONTENT);
    assert_eq!(get(&app, "/api/leituras").await.as_array().unwrap().len(), 0);
}

/// Espera a fase em segundo plano terminar (lendo/gravando → outro estado).
async fn esperar(app: &Router, id: i64) -> Value {
    for _ in 0..400 {
        let r = get(app, &format!("/api/importacoes/{id}")).await;
        if r["estado"] != "lendo" && r["estado"] != "gravando" {
            return r;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("importação {id} não terminou");
}

/// Envia para a prévia e espera a leitura.
async fn previa(app: &Router, nome: &str, bytes: &[u8]) -> Value {
    let (s, p) = enviar_para(app, "/api/importar/previa", nome, bytes).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{p}");
    esperar(app, p["id"].as_i64().unwrap()).await
}

/// Confirma e espera a gravação. Devolve o status da confirmação e o registro final.
async fn confirmar(app: &Router, id: i64, d: Value) -> (StatusCode, Value) {
    let (s, r) = json_corpo(app, "POST", &format!("/api/importacoes/{id}/confirmar"), d).await;
    if s != StatusCode::ACCEPTED {
        return (s, r);
    }
    (s, esperar(app, id).await)
}

async fn json_corpo(app: &Router, metodo: &str, uri: &str, corpo: Value) -> (StatusCode, Value) {
    let req = Request::builder().method(metodo).uri(uri).header("content-type", "application/json").body(Body::from(corpo.to_string())).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let s = resp.status();
    (s, serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap_or(Value::Null))
}

#[tokio::test]
async fn previa_nao_grava_nada_e_o_contador_decide_destino_e_contas() {
    let (app, _d) = app(None).await;
    // já existe um cliente com outro nome: o contador quer a planilha nele
    let (s, c) = json_corpo(&app, "POST", "/api/clientes", json!({"nome": "Padaria do Bairro"})).await;
    assert!(s.is_success(), "{c}");
    let destino = c["id"].as_i64().unwrap();

    let p = previa(&app, ARQUIVO, &csv()).await;
    assert_eq!(p["estado"], "revisao", "{p}");
    let id = p["id"].as_i64().unwrap();
    let pv = &p["previa"];
    assert_eq!(pv["empresas"][0]["nome"], "Padaria Pão LTDA");
    assert_eq!(pv["empresas"][0]["lancamentos"], 12);
    assert_eq!(pv["empresas"][0]["confere"], true);
    assert!(pv["empresas"][0]["destino"].is_null(), "nenhum cliente com esse nome: sugere cliente novo");
    assert!(p["etapas"].as_array().unwrap().iter().any(|e| e["etapa"] == "prévia pronta"));
    // nada entrou na base: só o cliente que já existia
    assert_eq!(get(&app, "/api/clientes").await.as_array().unwrap().len(), 1);

    // o contador muda o aluguel para "custos" (ocupação da loja, por exemplo)
    let aluguel = pv["contas"].as_array().unwrap().iter().find(|c| c["rotulo"].as_str().unwrap().to_lowercase().contains("aluguel")).unwrap().clone();
    assert_ne!(aluguel["grupo"], "custos");
    // grupo inválido é recusado e a importação volta para a revisão
    let (s, _) = confirmar(&app, id, json!({"contas": [{"chave": aluguel["chave"], "grupo": "inventado"}]})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(get(&app, &format!("/api/importacoes/{id}")).await["estado"], "revisao");

    let decisao = json!({
        "empresas": [{"nome": "Padaria Pão LTDA", "cliente_id": destino}],
        "contas": [{"chave": aluguel["chave"], "grupo": "custos", "categoria": "Aluguel da loja"}],
        "fechamento": false
    });
    let (s, r) = confirmar(&app, id, decisao).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    assert_eq!(r["estado"], "concluida");
    let e = &r["resultado"]["empresas"][0];
    assert_eq!(e["cliente_id"], destino);
    assert_eq!(e["cliente_novo"], false);
    assert!(e["fechamento"].is_null());
    assert_eq!(get(&app, "/api/clientes").await.as_array().unwrap().len(), 1, "não criou cliente");
    let plano = get(&app, &format!("/api/clientes/{destino}/plano-contas")).await;
    assert_eq!(grupo_de(&plano, "aluguel da loja"), "custos");

    // confirmar de novo não grava duas vezes
    let (s, _) = confirmar(&app, id, json!({})).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // o ajuste vira memória do contador: a próxima prévia já vem com "custos"
    let p2 = previa(&app, "outro nome.csv", &csv()).await;
    let a2 = p2["previa"]["contas"].as_array().unwrap().iter().find(|c| c["chave"] == aluguel["chave"]).unwrap().clone();
    assert_eq!(a2["grupo"], "custos", "{a2}");
    assert_eq!(a2["origem"], "contador");
    assert_eq!(a2["categoria"], "Aluguel da loja");

    // descartar: nada é gravado e não dá para confirmar depois
    let id2 = p2["id"].as_i64().unwrap();
    assert_eq!(json(&app, "POST", &format!("/api/importacoes/{id2}/descartar"), json!({})).await, StatusCode::NO_CONTENT);
    assert_eq!(get(&app, &format!("/api/importacoes/{id2}")).await["estado"], "descartada");
    let (s, _) = confirmar(&app, id2, json!({})).await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn previa_com_empresa_ignorada_ou_renomeada() {
    let (app, _d) = app(None).await;
    let p = previa(&app, ARQUIVO, &csv()).await;
    let id = p["id"].as_i64().unwrap();
    let (s, r) = confirmar(&app, id, json!({"empresas": [{"nome": "Padaria Pão LTDA", "ignorar": true}]})).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    assert_eq!(r["resultado"]["empresas"].as_array().unwrap().len(), 0);
    assert_eq!(r["resultado"]["ignoradas"][0], "Padaria Pão LTDA");
    assert_eq!(get(&app, "/api/clientes").await.as_array().unwrap().len(), 0);

    let p = previa(&app, ARQUIVO, &csv()).await;
    let id = p["id"].as_i64().unwrap();
    let (s, r) = confirmar(&app, id, json!({"empresas": [{"nome": "Padaria Pão LTDA", "novo_nome": "Pão Quente Comércio"}], "fechamento": false})).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    assert_eq!(r["resultado"]["empresas"][0]["cliente_novo"], true);
    assert_eq!(get(&app, "/api/clientes").await[0]["nome"], "Pão Quente Comércio");
}

#[tokio::test]
async fn importacao_interrompida_e_retomada_pela_fila() {
    let (app, estado, _d) = app_com_estado(None).await;
    use backend::importar::segundo_plano::varrer;

    // servidor caiu no meio da gravação: a decisão estava guardada e o arrendamento venceu
    let p = previa(&app, ARQUIVO, &csv()).await;
    let id = p["id"].as_i64().unwrap();
    sqlx::query("UPDATE importacoes SET estado = 'gravando', decisao = ?, trabalhador = 'servidor-que-caiu', arrendada_ate = datetime('now', '-5 seconds') WHERE id = ?")
        .bind(json!({"empresas": [{"nome": "Padaria Pão LTDA", "novo_nome": "Padaria Retomada"}], "fechamento": false}).to_string())
        .bind(id)
        .execute(&estado.pool)
        .await
        .unwrap();
    // outra leitura está com um servidor VIVO (arrendamento válido): ninguém mexe
    let p2 = previa(&app, "outra.csv", &csv()).await;
    let id2 = p2["id"].as_i64().unwrap();
    sqlx::query("UPDATE importacoes SET estado = 'lendo', previa = NULL, etapas = '[]', trabalhador = 'servidor-vivo', arrendada_ate = datetime('now', '+60 seconds') WHERE id = ?")
        .bind(id2)
        .execute(&estado.pool)
        .await
        .unwrap();

    assert_eq!(varrer(estado.clone(), 0).await.unwrap(), 1);
    let r = esperar(&app, id).await;
    assert_eq!(r["estado"], "concluida", "{r}");
    assert_eq!(get(&app, "/api/clientes").await[0]["nome"], "Padaria Retomada");
    assert_eq!(get(&app, &format!("/api/importacoes/{id2}")).await["estado"], "lendo", "arrendada por outro servidor");
    // terminou e soltou o arrendamento
    let (dono,): (Option<String>,) = sqlx::query_as("SELECT trabalhador FROM importacoes WHERE id = ?").bind(id).fetch_one(&estado.pool).await.unwrap();
    assert!(dono.is_none());

    // o servidor vivo caiu: o arrendamento vence e a varredura retoma a leitura do arquivo guardado
    sqlx::query("UPDATE importacoes SET arrendada_ate = datetime('now', '-1 seconds') WHERE id = ?").bind(id2).execute(&estado.pool).await.unwrap();
    assert_eq!(varrer(estado.clone(), 0).await.unwrap(), 1);
    let r2 = esperar(&app, id2).await;
    assert_eq!(r2["estado"], "revisao", "{r2}");
    assert_eq!(r2["previa"]["empresas"][0]["lancamentos"], 12);

    // duas varreduras ao mesmo tempo (dois servidores) retomam uma vez só
    sqlx::query("UPDATE importacoes SET estado = 'lendo', arrendada_ate = NULL, atualizada_em = datetime('now', '-1 minutes') WHERE id = ?").bind(id2).execute(&estado.pool).await.unwrap();
    let (a, b) = tokio::join!(varrer(estado.clone(), 30), varrer(estado.clone(), 30));
    assert_eq!(a.unwrap() + b.unwrap(), 1);
    esperar(&app, id2).await;

    // a lista mostra as duas, a mais recente primeiro
    let lista = get(&app, "/api/importacoes").await;
    assert_eq!(lista[0]["id"], id2);
    assert_eq!(lista[1]["estado"], "concluida");

    // quem cai sempre no mesmo ponto não fica tentando para sempre
    sqlx::query("UPDATE importacoes SET estado = 'lendo', tentativas = 3, arrendada_ate = NULL, atualizada_em = datetime('now', '-1 minutes') WHERE id = ?").bind(id2).execute(&estado.pool).await.unwrap();
    varrer(estado.clone(), 0).await.unwrap();
    let r3 = get(&app, &format!("/api/importacoes/{id2}")).await;
    assert_eq!(r3["estado"], "erro");
    assert!(r3["erro"].as_str().unwrap().contains("interrompida"));
}

#[tokio::test]
async fn leitor_se_corrige_pergunta_na_duvida_e_a_resposta_vira_memoria() {
    let arq = motor::planilha::ler(ARQUIVO, &csv()).unwrap();
    let regras = motor::planilha::sugerir(&arq);
    let leitura = motor::planilha::aplicar(&arq, &regras).unwrap();
    let aba = regras.tabelas[0].aba.clone();
    // 1º mapeamento da IA: data na coluna do histórico (nenhuma linha vira lançamento)
    let mut errado = serde_json::to_value(&regras).unwrap();
    errado["tabelas"][0]["coluna_data"] = json!("B");
    let itens: Vec<Value> = (0..leitura.chaves.len()).map(|n| json!({"n": n, "categoria": format!("Conta {n}"), "grupo": "despesas_operacionais", "tipo": "despesa"})).collect();

    let api = MockHttpClient::new();
    api.push_message(BetaMessage::mock(json!({"mapeamento": errado, "empresas": [{"nome": "Padaria Pão LTDA"}], "observacoes": []}).to_string()));
    // correção: volta a data para a coluna A e pergunta sobre o sinal; a dúvida com campo proibido é descartada
    let correcao = json!({
        "mapeamento": regras,
        "observacoes": ["A data estava na coluna A; corrigi."],
        "duvidas": [
            {"pergunta": "Os valores positivos são entradas?", "aba": aba, "campo": "sinal",
             "opcoes": [{"rotulo": "Sim: negativo é saída", "valor": "sinal"}, {"rotulo": "Não: tudo é despesa", "valor": "despesa"}]},
            {"pergunta": "Trocar o formato?", "aba": aba, "campo": "formato",
             "opcoes": [{"rotulo": "a", "valor": "matriz_mensal"}, {"rotulo": "b", "valor": "lancamentos"}]}
        ]
    });
    api.push_message(BetaMessage::mock(correcao.to_string()));
    api.push_message(BetaMessage::mock(json!({"itens": itens}).to_string()));
    let ia = Ia { cliente: api.client(), modelo: "claude-opus-5-5".into() };
    let (app, _d) = app(Some(ia)).await;

    let p = previa(&app, ARQUIVO, &csv()).await;
    assert_eq!(p["estado"], "revisao", "{p}");
    let pv = &p["previa"];
    assert_eq!(pv["leitura_por"], "ia", "{pv}");
    assert_eq!(pv["empresas"][0]["lancamentos"], 12);
    assert_eq!(pv["mapeamento"]["tabelas"][0]["coluna_data"], "A");
    assert_eq!(pv["suspeitas"], json!([]));
    assert_eq!(pv["duvidas"].as_array().unwrap().len(), 1, "{pv}");
    assert_eq!(pv["duvidas"][0]["campo"], "sinal");
    assert!(pv["observacoes"].to_string().contains("corrigi"));
    let etapas = p["etapas"].to_string();
    assert!(etapas.contains("corrigir a leitura") && etapas.contains("rodada 1"), "{etapas}");
    // o pedido de correção leva o diagnóstico do motor
    let reqs = api.requests();
    assert_eq!(reqs.len(), 3);
    let pedido = reqs[1].json()["messages"][0]["content"].to_string();
    assert!(pedido.contains("sem data") && pedido.contains("não gerou nenhum lançamento"), "{pedido}");
    let reg = get(&app, "/api/ia/registro").await;
    let origens: Vec<&str> = reg["chamadas"].as_array().unwrap().iter().map(|c| c["origem"].as_str().unwrap()).collect();
    assert_eq!(origens, ["classificacao_planilha", "correcao_planilha", "leitura_planilha"]);

    // resposta inválida não muda nada
    let id = p["id"].as_i64().unwrap();
    let (s, _) = json_corpo(&app, "POST", &format!("/api/importacoes/{id}/responder"), json!({"respostas": [{"duvida": 0, "opcao": 9}]})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // o contador responde: tudo é despesa. Relê em segundo plano, sem chamar a IA
    let (s, r) = json_corpo(&app, "POST", &format!("/api/importacoes/{id}/responder"), json!({"respostas": [{"duvida": 0, "opcao": 1}]})).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{r}");
    let p2 = esperar(&app, id).await;
    assert_eq!(p2["estado"], "revisao", "{p2}");
    let pv2 = &p2["previa"];
    assert_eq!(pv2["leitura_por"], "memoria");
    assert_eq!(pv2["mapeamento"]["tabelas"][0]["sinal"], "despesa");
    assert_eq!(pv2["empresas"][0]["entradas"], 0.0, "{pv2}");
    assert!(p2["etapas"].to_string().contains("confirmada pelo contador"));
    assert_eq!(api.requests().len(), 3, "a releitura não chama a IA");
    let leituras = get(&app, "/api/leituras").await;
    assert_eq!(leituras[0]["origem"], "contador", "{leituras}");

    // responder fora da revisão: conflito
    let (s, _) = confirmar(&app, id, json!({"empresas": [{"nome": "Padaria Pão LTDA", "novo_nome": "Padaria Pão LTDA"}], "fechamento": false})).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let (s, _) = json_corpo(&app, "POST", &format!("/api/importacoes/{id}/responder"), json!({"respostas": [{"duvida": 0, "opcao": 0}]})).await;
    assert_eq!(s, StatusCode::CONFLICT);
}

/// LGPD pelo caminho real: uma planilha com duas empresas, lote e preparo do mês; excluir uma não
/// deixa o nome dela em coluna nenhuma nem no armazenamento, e a outra continua com os números.
#[tokio::test]
async fn excluir_empresa_que_veio_numa_planilha_com_outra() {
    let (app, estado, _d) = app_com_estado(None).await;
    let mut planilha = String::from("Empresa;Data;Descrição;Categoria;Valor\n");
    for mes in ["10", "11"] {
        for (e, v) in [("Floricultura Bem Me Quer Ltda", "1.000,00"), ("Oficina Roda Viva Ltda", "2.500,00")] {
            planilha += &format!("{e};05/{mes}/2026;Venda do dia;Vendas;{v}\n{e};10/{mes}/2026;Aluguel da loja;Aluguel;-300,00\n");
        }
    }
    // o contador já ensinou que a primeira coluna é a empresa
    let arq = motor::planilha::ler("x.csv", planilha.as_bytes()).unwrap();
    let mut mapa = motor::planilha::sugerir(&arq);
    mapa.empresa = None;
    mapa.tabelas[0].coluna_empresa = Some("A".into());
    let sugestoes = json!([{"nome": "Floricultura Bem Me Quer Ltda", "atividade": "flores"}, {"nome": "Oficina Roda Viva Ltda"}]);
    dados::memoria_leitura::lembrar_leitura(&estado.pool, 1, &motor::planilha::impressao(&arq), &serde_json::to_value(&mapa).unwrap(), &sugestoes, "contador", "modelo.csv").await.unwrap();
    let (s, r) = enviar_para(&app, "/api/importar", "bem me quer e roda viva.csv", planilha.as_bytes()).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let id = |nome: &str| r["empresas"].as_array().unwrap().iter().find(|e| e["nome"].as_str().unwrap().contains(nome)).unwrap_or_else(|| panic!("{r}"))["cliente_id"].as_i64().unwrap();
    let (flor, oficina) = (id("Bem Me Quer"), id("Roda Viva"));
    // uma segunda planilha, só dela, que ninguém confirmou
    let mut so_dela = planilha.lines().filter(|l| !l.contains("Oficina")).collect::<Vec<_>>().join("\n");
    so_dela.push('\n');
    assert_eq!(previa(&app, "novembro.csv", so_dela.as_bytes()).await["estado"], "revisao");
    assert!(json(&app, "POST", "/api/preparos", json!({"competencia": "2026-11"})).await.is_success());
    let lote = backend::ia::fila::criar_lote(&estado.pool, 1, "2026-11", "manual", Some("ana")).await.unwrap().unwrap();
    backend::ia::fila::executar_lote(estado.clone(), 1, lote, "2026-11".into()).await.unwrap();
    let fpa = |id: i64| get_dono(&app, format!("/api/clientes/{id}/fpa?competencia=2026-11"));
    let antes = fpa(oficina).await;

    let aviso = get(&app, &format!("/api/clientes/{flor}/exclusao")).await;
    assert_eq!(aviso["arquivos_com_outras_empresas"][0]["outras"], json!(["Oficina Roda Viva Ltda"]), "{aviso}");
    let onde = || async {
        let mut achados = Vec::new();
        let colunas: Vec<(String, String)> = sqlx::query_as("SELECT m.name, c.name FROM sqlite_master m, pragma_table_info(m.name) c WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite%'").fetch_all(&estado.pool).await.unwrap();
        for (t, c) in colunas {
            let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM \"{t}\" WHERE CAST(\"{c}\" AS TEXT) LIKE '%bem me quer%'"))).fetch_one(&estado.pool).await.unwrap();
            if n > 0 {
                achados.push(format!("{t}.{c}: {n}"));
            }
        }
        achados
    };
    let tinha = onde().await;
    for t in ["lotes_fechamento.detalhes", "preparos.resultado", "importacoes.previa", "arquivos_enviados.nome", "leituras_memorizadas.empresas"] {
        assert!(tinha.iter().any(|a| a.starts_with(t)), "o caminho real grava o nome em {t}: {tinha:?}");
    }
    assert_eq!(json(&app, "DELETE", &format!("/api/clientes/{flor}"), Value::Null).await, StatusCode::NO_CONTENT);
    // a origem do dado bruto da oficina é o nome do arquivo, e ele cita as duas: é da oficina
    let sobrou: Vec<String> = onde().await.into_iter().filter(|a| !["fontes.nome", "registros_brutos.payload", "ingestoes.descricao"].iter().any(|t| a.starts_with(t))).collect();
    assert_eq!(sobrou, Vec::<String>::new());
    assert_eq!(estado.armazem.listar().await.unwrap(), Vec::<String>::new());
    let depois = fpa(oficina).await;
    for (campo, v) in antes.as_object().unwrap().iter().filter(|(c, _)| *c != "calculado_em_ms") {
        assert_eq!(&depois[campo], v, "a outra empresa tem os mesmos números: {campo}");
    }
}

async fn get_dono(app: &Router, uri: String) -> Value {
    get(app, &uri).await
}

async fn post_json(app: &Router, uri: &str, corpo: Value) -> (StatusCode, Value) {
    let req = Request::builder().method("POST").uri(uri).header("content-type", "application/json").body(Body::from(corpo.to_string())).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let s = resp.status();
    (s, serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap_or(Value::Null))
}

/// Resumo da folha (L7) pela API: prévia (nada grava), troca de coluna, lançamento com as contas
/// mostradas, fator R alimentado e mês aprovado protegido. Dados fictícios.
#[tokio::test]
async fn resumo_da_folha_pela_api() {
    const FOLHA: &str = "Resumo da folha 11/2026\nFuncionário;Total de proventos;INSS;IRRF;Total de descontos;Líquido;FGTS;INSS empresa\nAna Fictícia;3.500,00;315,00;45,20;660,20;2.839,80;280,00;700,00\nBruno Fictício;2.000,00;160,00;0,00;160,00;1.840,00;160,00;400,00\nTotal;5.500,00;475,00;45,20;820,20;4.679,80;440,00;1.100,00\n";
    let (app, estado, _d) = app_com_estado(None).await;
    let (s, c) = post_json(&app, "/api/clientes", json!({"nome": "Clínica Fictícia", "regime_tributario": "simples_nacional"})).await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    let id = c["id"].as_i64().unwrap();
    let base = format!("/api/clientes/{id}/folha");

    // prévia: só a competência e o arquivo; nada entra na base
    let f = "frnt";
    let mut corpo = format!("--{f}\r\nContent-Disposition: form-data; name=\"competencia\"\r\n\r\n2026-11\r\n--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"folha-novembro.csv\"\r\nContent-Type: text/csv\r\n\r\n").into_bytes();
    corpo.extend_from_slice(FOLHA.as_bytes());
    corpo.extend_from_slice(format!("\r\n--{f}--\r\n").as_bytes());
    let req = Request::builder().method("POST").uri(format!("{base}/previa")).header("content-type", format!("multipart/form-data; boundary={f}")).body(Body::from(corpo)).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let p: Value = serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(p["pode_lancar"], true, "{p}");
    assert_eq!(p["competencia_no_arquivo"], "2026-11");
    assert_eq!(p["funcionarios"].as_array().unwrap().len(), 2);
    assert_eq!(p["total_titulos"], 550_000 + 110_000 + 44_000);
    // cada título com a conta mostrada: débito na despesa, crédito na obrigação
    let salarios = p["titulos"].as_array().unwrap().iter().find(|t| t["categoria"] == "Salários e ordenados").unwrap_or_else(|| panic!("{p}"));
    assert_eq!(salarios["debito"], "4.2 Despesas operacionais › Salários e ordenados");
    assert_eq!(salarios["credito"], "2.1.1.01 Fornecedores e contas a pagar");
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ?").bind(id).fetch_one(&estado.pool).await.unwrap();
    assert_eq!(n, 0, "a prévia não grava");
    let arquivo_id = p["arquivo_id"].as_i64().unwrap();

    // o escritório tira o FGTS: a prévia refaz as contas do arquivo guardado
    let mut m = p["mapeamento"].clone();
    m["colunas"].as_object_mut().unwrap().remove("fgts");
    let (s, r) = post_json(&app, &format!("{base}/reler"), json!({"arquivo_id": arquivo_id, "competencia": "2026-11", "mapeamento": m})).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["estrutura"], "escolhida");
    assert_eq!(r["total_titulos"], 550_000 + 110_000);

    // lança com a estrutura das regras; a tela não manda número nenhum
    let (s, l) = post_json(&app, &format!("{base}/lancar"), json!({"arquivo_id": arquivo_id, "competencia": "2026-11"})).await;
    assert_eq!(s, StatusCode::OK, "{l}");
    assert_eq!(l["ingestao"]["status"], "sucesso", "{l}");
    assert_eq!(l["folha"]["titulos"].as_array().unwrap().len(), 6);
    let soma: f64 = sqlx::query_scalar("SELECT SUM(valor) FROM lancamentos WHERE cliente_id = ?").bind(id).fetch_one(&estado.pool).await.unwrap();
    assert_eq!((soma * 100.0).round() as i64, 704_000);
    let lista = get(&app, &base).await;
    assert_eq!(lista.as_array().unwrap().len(), 1);
    assert_eq!(lista[0]["competencia"], "2026-11");
    // o diário mostra a folha na conta de despesa
    let diario = get(&app, &format!("/api/clientes/{id}/contabil/diario?de=2026-11&ate=2026-11")).await;
    assert!(diario.to_string().contains("Salários e ordenados"), "{diario}");
    // fica na auditoria, com o resumo em R$
    let detalhe: String = sqlx::query_scalar("SELECT detalhe FROM auditoria WHERE caminho = ? ORDER BY id DESC LIMIT 1").bind(format!("{base}/lancar")).fetch_one(&estado.pool).await.unwrap();
    assert!(detalhe.contains("folha de") && detalhe.contains("6 títulos") && detalhe.contains("R$ 5.500,00"), "{detalhe}");

    // competência inválida e arquivo de outro escritório não passam
    let (s, _) = post_json(&app, &format!("{base}/reler"), json!({"arquivo_id": arquivo_id, "competencia": "11/2026"})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = post_json(&app, &format!("{base}/reler"), json!({"arquivo_id": 999_999, "competencia": "2026-11"})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}
