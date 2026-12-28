//! Planilha de outro cliente: a prévia avisa, a leitura lembrada não pula linha, a gravação diz o que
//! é novo, o que já estava e o que mudou, e a importação gravada por engano pode ser desfeita.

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

async fn pedir(app: &Router, metodo: &str, uri: &str, corpo: Option<Value>) -> (StatusCode, Value) {
    let b = Request::builder().method(metodo).uri(uri).header("content-type", "application/json");
    let req = b.body(corpo.map(|c| Body::from(c.to_string())).unwrap_or_else(Body::empty)).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let s = resp.status();
    (s, serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap_or(Value::Null))
}

async fn get(app: &Router, uri: &str) -> Value {
    let (s, v) = pedir(app, "GET", uri, None).await;
    assert_eq!(s, StatusCode::OK, "{uri}: {v}");
    v
}

/// Prévia com o cliente aberto, esperando a leitura.
async fn previa(app: &Router, nome: &str, bytes: &[u8], cliente: Option<i64>) -> Value {
    let f = "frnt";
    let mut corpo = Vec::new();
    if let Some(c) = cliente {
        corpo.extend(format!("--{f}\r\nContent-Disposition: form-data; name=\"cliente_id\"\r\n\r\n{c}\r\n").into_bytes());
    }
    corpo.extend(format!("--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"{nome}\"\r\nContent-Type: text/csv\r\n\r\n").into_bytes());
    corpo.extend_from_slice(bytes);
    corpo.extend(format!("\r\n--{f}--\r\n").into_bytes());
    let req = Request::builder().method("POST").uri("/api/importar/previa").header("content-type", format!("multipart/form-data; boundary={f}")).body(Body::from(corpo)).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    let p: Value = serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    esperar(app, p["id"].as_i64().unwrap()).await
}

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

/// Grava a prévia num cliente (ou no destino sugerido) e devolve o resultado.
async fn gravar(app: &Router, r: &Value, cliente: Option<i64>) -> Value {
    let id = r["id"].as_i64().unwrap();
    let empresas: Vec<Value> = match cliente {
        Some(c) => r["previa"]["empresas"].as_array().unwrap().iter().map(|e| json!({"nome": e["nome"], "cliente_id": c})).collect(),
        None => vec![],
    };
    let (s, v) = pedir(app, "POST", &format!("/api/importacoes/{id}/confirmar"), Some(json!({"empresas": empresas, "fechamento": true}))).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    let fim = esperar(app, id).await;
    assert_eq!(fim["estado"], "concluida", "{fim}");
    fim["resultado"].clone()
}

const PADARIA: &str = "Extrato conta corrente - Padaria Pão LTDA\n\nData;Histórico;Valor (R$)
04/11/2026;VENDAS CARTAO CREDITO;5.600,10
05/11/2026;PAG ALUGUEL NOVEMBRO;-3.500,00
12/11/2026;FORNECEDOR FARINHA SA;-2.410,00
18/11/2026;VENDAS PIX;3.880,00
27/11/2026;SALARIOS;-6.200,00
";

/// A planilha da mercearia (fictícia), com ou sem o título que diz de quem é.
fn mercearia(titulo: Option<&str>, venda: &str) -> Vec<u8> {
    let mut s = String::new();
    if let Some(t) = titulo {
        s.push_str(&format!("{t}\r\n\r\n"));
    }
    s.push_str("Data;Histórico;Conta;Entrada;Saída\r\n");
    s.push_str(&format!("30/11/2026;Vendas balcao mercearia;Vendas do mes;{venda};\r\n"));
    s.push_str("08/11/2026;Ceasa compras;Fornecedor hortifruti;;12.801,90\r\n");
    s.push_str("10/11/2026;Aluguel ponto Rua das Flores;aluguel;;3.950,50\r\n");
    s.push_str("15/11/2026;Conta de luz mercearia;energia;;2.263,90\r\n");
    s.into_bytes()
}

async fn resumo(app: &Router, id: i64) -> (f64, f64) {
    let r = get(app, &format!("/api/clientes/{id}/resumo?competencia=2026-11")).await;
    let c = |v: &Value| (v.as_f64().unwrap() * 100.0).round() / 100.0;
    (c(&r["receita"]), c(&r["despesa"]))
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[tokio::test]
async fn planilha_de_outro_cliente_avisada_lida_inteira_comparada_e_desfeita() {
    let (app, estado, _d) = app().await;
    // a padaria, com novembro gravado e aprovado
    let r = previa(&app, "padaria.csv", PADARIA.as_bytes(), None).await;
    let padaria = gravar(&app, &r, None).await["empresas"][0]["cliente_id"].as_i64().unwrap();
    let (s, v) = pedir(&app, "POST", &format!("/api/clientes/{padaria}/fechamentos/2026-11/revisao"), Some(json!({"confirmar_pendencias": true}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let antes = resumo(&app, padaria).await;
    assert_eq!(antes, (9480.1, 12110.0));
    let (s, m) = pedir(&app, "POST", "/api/clientes", Some(json!({"nome": "Mercearia Boa Vista Ltda", "cnpj": "11.222.333/0001-81"}))).await;
    assert!(s.is_success(), "{m}");
    let merc = m["id"].as_i64().unwrap();

    // defeito 12: o título traz a mercearia, enviada com a padaria aberta: a prévia sugere a mercearia
    let r = previa(&app, "caixa-2026-11.csv", &mercearia(Some("MERCEARIA BOA VISTA LTDA - caixa"), "48.915,70"), Some(padaria)).await;
    let e = &r["previa"]["empresas"][0];
    assert_eq!(e["destino"]["cliente_id"], merc, "{e}");
    assert_eq!(e["outro_cliente"]["nome"], "Mercearia Boa Vista Ltda");
    assert_eq!(e["outro_cliente"]["onde"], "título da planilha");
    assert_eq!(e["outro_cliente"]["aberto"], "Padaria Pão LTDA");
    // pelo CNPJ também
    let rc = previa(&app, "caixa-11222333000181.csv", &mercearia(None, "48.915,70"), Some(padaria)).await;
    assert_eq!(rc["previa"]["empresas"][0]["outro_cliente"]["pelo"], "CNPJ", "{rc}");
    assert_eq!(rc["previa"]["empresas"][0]["outro_cliente"]["onde"], "nome do arquivo");
    pedir(&app, "POST", &format!("/api/importacoes/{}/descartar", rc["id"]), None).await;
    // a planilha da própria padaria não avisa nada
    let r3 = previa(&app, "padaria-dezembro.csv", PADARIA.as_bytes(), Some(padaria)).await;
    assert!(r3["previa"]["empresas"][0]["outro_cliente"].is_null());
    // defeito 8: mês aprovado avisado na prévia
    assert_eq!(r3["previa"]["empresas"][0]["meses_aprovados"], json!(["2026-11"]));
    // defeitos 1 e 2: a mesma planilha de novo: nada é novo
    let c = &r3["previa"]["empresas"][0]["comparacao"];
    assert_eq!((c["novas"].as_i64(), c["iguais"].as_i64(), c["mudaram"].as_i64()), (Some(0), Some(5), Some(0)), "{c}");
    pedir(&app, "POST", &format!("/api/importacoes/{}/descartar", r3["id"]), None).await;

    // grava a da mercearia na mercearia (o destino sugerido)
    let g = gravar(&app, &r, None).await;
    assert_eq!(g["empresas"][0]["cliente_id"], merc);
    assert_eq!(g["empresas"][0]["comparacao"]["novas"], 4);

    // a mesma planilha com um valor corrigido: 3 já estavam, 1 mudou de valor (antes → depois)
    let r4 = previa(&app, "caixa-2026-11 (2).csv", &mercearia(Some("MERCEARIA BOA VISTA LTDA - caixa"), "48.000,00"), Some(merc)).await;
    let c = &r4["previa"]["empresas"][0]["comparacao"];
    assert_eq!((c["novas"].as_i64(), c["iguais"].as_i64(), c["mudaram"].as_i64(), c["saem"].as_i64()), (Some(0), Some(3), Some(1), Some(0)), "{c}");
    assert_eq!(c["lista"][0]["antes"], 48915.7);
    assert_eq!(c["lista"][0]["depois"], 48000.0);
    let g4 = gravar(&app, &r4, None).await;
    assert_eq!(g4["empresas"][0]["comparacao"]["mudaram"], 1, "{g4}");

    // defeito 13: sem título, com as colunas da planilha já lida: a leitura lembrada não pula a venda
    let sem = mercearia(None, "48.915,70");
    let r5 = previa(&app, "caixa-2026-11-m.csv", &sem, Some(padaria)).await;
    let p5 = &r5["previa"];
    assert_eq!(p5["leitura_por"], "memoria", "{p5}");
    assert_eq!(p5["empresas"][0]["entradas"], 48915.7, "{p5}");
    assert_eq!(p5["empresas"][0]["lancamentos"], 4);
    assert!(p5["suspeitas"].as_array().unwrap().is_empty(), "{p5}");
    assert!(p5["empresas"][0]["outro_cliente"].is_null(), "nada no arquivo diz de quem é");

    // defeito 14: gravada por engano na padaria, com novembro aprovado
    let g5 = gravar(&app, &r5, Some(padaria)).await;
    let arquivo = g5["arquivo_id"].as_i64().unwrap();
    assert_eq!(resumo(&app, padaria).await, (r2(9480.1 + 48915.7), r2(12110.0 + 12801.9 + 3950.5 + 2263.9)));
    // um lançamento dessa planilha editado à mão
    let editado: i64 = sqlx::query_scalar("SELECT id FROM lancamentos WHERE cliente_id = ? AND descricao = 'Ceasa compras'").bind(padaria).fetch_one(&estado.pool).await.unwrap();
    sqlx::query("UPDATE lancamentos SET categoria_manual = 1 WHERE id = ?").bind(editado).execute(&estado.pool).await.unwrap();

    let url = format!("/api/clientes/{padaria}/arquivos/{arquivo}/desfazer");
    let p = get(&app, &url).await;
    assert_eq!(p["lancamentos"], 3, "{p}");
    assert_eq!(p["entradas"], 48915.7);
    assert_eq!(p["saidas"], 6214.4);
    assert_eq!(p["aprovados"], json!(["2026-11"]));
    assert_eq!(p["editados"].as_array().unwrap().len(), 1);
    assert_eq!(p["editados"][0]["motivo"], "categoria trocada à mão");
    // a prévia não mexe em nada
    assert_eq!(resumo(&app, padaria).await.0, r2(9480.1 + 48915.7));

    // mês aprovado: sem dizer que viu, recusa; contagem velha, recusa
    let (s, v) = pedir(&app, "POST", &url, Some(json!({"lancamentos": 4}))).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert!(v["erro"].as_str().unwrap().contains("reabrindo"), "{v}");
    let (s, _) = pedir(&app, "POST", &url, Some(json!({"lancamentos": 9, "ciente_aprovados": true}))).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // sem confirmar os editados: eles ficam, o resto sai
    let (s, v) = pedir(&app, "POST", &url, Some(json!({"lancamentos": 4, "ciente_aprovados": true}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((v["apagados"].as_i64(), v["editados_mantidos"].as_i64()), (Some(3), Some(1)));
    assert_eq!(resumo(&app, padaria).await, (9480.1, r2(12110.0 + 12801.9)));
    let p = get(&app, &url).await;
    assert_eq!((p["lancamentos"].as_i64(), p["editados"].as_array().unwrap().len()), (Some(0), 1));

    // com a confirmação explícita, sai também; o arquivo deixa a lista da padaria
    let (s, v) = pedir(&app, "POST", &url, Some(json!({"lancamentos": 1, "ciente_aprovados": true, "apagar_editados": true}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["fontes_apagadas"], 1, "a fonte que só essa planilha alimentava sai: {v}");
    assert_eq!(get(&app, &format!("/api/clientes/{padaria}/fontes")).await.as_array().unwrap().len(), 1);
    assert_eq!(resumo(&app, padaria).await, antes);
    let arquivos = get(&app, &format!("/api/clientes/{padaria}/arquivos")).await;
    assert!(!arquivos.as_array().unwrap().iter().any(|a| a["id"] == arquivo), "{arquivos}");
    let (s, _) = pedir(&app, "GET", &url, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // nada da mercearia sobra na padaria: nem bruto, nem categoria
    let brutos: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM registros_brutos WHERE cliente_id = ? AND json_extract(payload, '$.arquivo_id') = ?")
        .bind(padaria)
        .bind(arquivo)
        .fetch_one(&estado.pool)
        .await
        .unwrap();
    assert_eq!(brutos, 0);
    let cats: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM categorias WHERE cliente_id = ? AND nome IN ('Vendas do mes', 'aluguel', 'energia', 'Fornecedor hortifruti')")
        .bind(padaria)
        .fetch_one(&estado.pool)
        .await
        .unwrap();
    assert_eq!(cats, 0);
    // a mercearia continua com o que é dela
    assert_eq!(resumo(&app, merc).await.0, 48000.0);
    // o aprovado não mudou em silêncio: segue aprovado
    let f = get(&app, &format!("/api/clientes/{padaria}/fechamentos")).await;
    assert!(f.as_array().unwrap().iter().any(|x| x["competencia"] == "2026-11" && x["status"] == "revisado"), "{f}");
    // fica na auditoria, com quanto saiu
    let texto = get(&app, "/api/auditoria").await.to_string();
    assert!(texto.contains("Desfez a importação de caixa-2026-11-m.csv: 3 lançamentos saíram (entradas R$ 48.915,70, saídas R$ 6.214,40)"), "{texto}");
}
