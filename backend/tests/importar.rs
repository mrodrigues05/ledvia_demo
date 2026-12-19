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
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("imp.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let cofre = dados::cofre::Cofre::com_chave(&[7; 32]);
    let base = rotas(Arc::new(Estado { pool, pool_leitura, cofre, ia }));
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
    (app, dir)
}

async fn enviar(app: &Router, bytes: &[u8]) -> (StatusCode, Value) {
    let f = "frnt";
    let mut corpo = format!("--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"{ARQUIVO}\"\r\nContent-Type: text/csv\r\n\r\n").into_bytes();
    corpo.extend_from_slice(bytes);
    corpo.extend_from_slice(format!("\r\n--{f}--\r\n").as_bytes());
    let req = Request::builder()
        .method("POST")
        .uri("/api/importar")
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
}
