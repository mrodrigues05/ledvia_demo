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
    (Arc::new(Estado { pool, pool_leitura, cofre, ia: None, armazem: dados::armazem::Armazem::memoria() }), dir)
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
    let (s, r) = req(&app, "POST", &format!("{base}/fechamentos/2026-11/revisao"), &socio, Some(json!({"nota": "Conferido com o extrato.", "confirmar_pendencias": true}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["status"], "revisado");
    assert_eq!(r["revisado_por"], "Sofia");
    assert_eq!(r["nota_revisao"], "Conferido com o extrato.");

    assert_eq!(r["mudou_depois"], json!({"dre": false, "caixa": false}), "acabou de aprovar");
    // revisado: congela. Uma mudança posterior na base não altera o realizado do FP&A
    sqlx_alterar_receita(&app, &socio, cli).await;
    let (_, fpa2) = req(&app, "GET", &format!("{base}/fpa?competencia=2026-11"), &socio, None).await;
    assert_eq!(fpa2["realizado_origem"], "fechamento_revisado");
    assert!((fpa2["totais"]["receita_realizada"].as_f64().unwrap() - receita_base).abs() < 0.01);
    let (_, lista) = req(&app, "GET", &format!("{base}/fechamentos"), &cliente, None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1, "o cliente vê o revisado");

    assert_eq!(lista[0]["mudou_depois"], json!({"dre": true, "caixa": false}), "a base mudou depois da aprovação");

    // regerar um revisado é recusado; reabrir libera
    assert_eq!(req(&app, "POST", &format!("{base}/fechamentos"), &socio, Some(json!({"competencia": "2026-11"}))).await.0, StatusCode::CONFLICT);
    let (_, r) = req(&app, "DELETE", &format!("{base}/fechamentos/2026-11/revisao"), &socio, None).await;
    assert_eq!(r["status"], "rascunho");
    assert!(r.get("correcao").is_none(), "reaberto ainda não é correção: {r}");
    assert_eq!(req(&app, "POST", &format!("{base}/fechamentos"), &socio, Some(json!({"competencia": "2026-11"}))).await.0, StatusCode::OK);
    assert_eq!(req(&app, "POST", &format!("{base}/fechamentos/2030-01/revisao"), &socio, None).await.0, StatusCode::NOT_FOUND);

    // aprovado de novo: escritório e cliente veem de quanto para quanto mudou, e o motivo
    let aprovado_antes = lista[0]["metricas"]["resultado"].as_f64().unwrap();
    let (s, r) = req(&app, "POST", &format!("{base}/fechamentos/2026-11/revisao"), &socio, Some(json!({"nota": "Receita reclassificada.", "confirmar_pendencias": true}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let novo = r["metricas"]["resultado"].as_f64().unwrap();
    assert!((novo - aprovado_antes).abs() > 0.01, "a reclassificação mudou o resultado");
    let c = &r["correcao"];
    assert_eq!(c["resultado_antes"].as_f64(), Some(aprovado_antes), "{r}");
    assert!(c["reaberto_em"].is_string() && c["aprovado_antes_em"].is_string(), "{c}");
    let (_, lista) = req(&app, "GET", &format!("{base}/fechamentos"), &cliente, None).await;
    assert_eq!((lista[0]["correcao"]["resultado_antes"].as_f64(), lista[0]["nota_revisao"].as_str()), (Some(aprovado_antes), Some("Receita reclassificada.")));
    // reaberto de novo e ainda não aprovado: o rascunho não carrega correção
    let (_, r) = req(&app, "DELETE", &format!("{base}/fechamentos/2026-11/revisao"), &socio, None).await;
    assert!(r.get("correcao").is_none(), "{r}");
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

/// Fila de fechamentos: gerar todos em lote, editar o texto com histórico
/// (números do texto editado conferidos contra o motor) e revisar.
#[tokio::test]
async fn fila_lote_e_edicao_do_texto() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let (_, resumo) = req(&app, "GET", &format!("/api/clientes/{cli}/resumo"), &socio, None).await;
    let comp = resumo["competencia"].as_str().unwrap().to_string();

    let (s, lote) = req(&app, "POST", "/api/fechamentos/lote", &socio, Some(json!({"competencia": comp}))).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{lote}");
    let id = lote["id"].as_i64().unwrap();
    let mut fim = Value::Null;
    for _ in 0..200 {
        let (_, l) = req(&app, "GET", &format!("/api/fechamentos/lotes/{id}"), &socio, None).await;
        if !l["concluido_em"].is_null() {
            fim = l;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(fim["total"].as_i64().unwrap() >= 2, "{fim}");
    assert_eq!(fim["gerados"], fim["total"]);
    assert_eq!(fim["falhas"], 0);

    let (_, fila) = req(&app, "GET", &format!("/api/fechamentos/fila?competencia={comp}"), &socio, None).await;
    let itens = fila["itens"].as_array().unwrap();
    assert!(itens.iter().all(|i| i["status"] == "rascunho" && i["numeros_sem_origem"] == 0), "{fila}");

    // editar: o texto muda, os números do motor não; número inventado fica marcado
    let (_, lista) = req(&app, "GET", &format!("/api/clientes/{cli}/fechamentos"), &socio, None).await;
    let mut exp = lista[0]["explicacao"].clone();
    exp["resumo_executivo"] = json!("Mês estável. A margem ficou em linha com o trimestre e houve um gasto de R$ 987.654,32 que não existe.");
    exp["perguntas_para_o_cliente"] = json!(["  ", "Houve alguma venda fora do ERP?"]);
    let (s, f) = req(&app, "PUT", &format!("/api/clientes/{cli}/fechamentos/{comp}/explicacao"), &socio, Some(exp.clone())).await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert_eq!(f["explicacao"]["perguntas_para_o_cliente"], json!(["Houve alguma venda fora do ERP?"]), "itens vazios saem");
    let nao = f["verificacao"]["nao_verificados"].as_array().unwrap();
    assert!(nao.iter().any(|n| n.as_str().unwrap().contains("987")), "número sem origem marcado: {f}");
    let (_, ed) = req(&app, "GET", &format!("/api/clientes/{cli}/fechamentos/{comp}/edicoes"), &socio, None).await;
    assert_eq!(ed.as_array().unwrap().len(), 1);
    assert_eq!(ed[0]["usuario_nome"], "Sofia");
    assert_ne!(ed[0]["explicacao_antes"]["resumo_executivo"], ed[0]["explicacao_depois"]["resumo_executivo"]);
    let (_, fila) = req(&app, "GET", &format!("/api/fechamentos/fila?competencia={comp}"), &socio, None).await;
    let item = fila["itens"].as_array().unwrap().iter().find(|i| i["cliente_id"] == cli).unwrap().clone();
    assert_eq!((item["edicoes"].as_i64(), item["numeros_sem_origem"].as_i64()), (Some(1), Some(1)));
    let itens = fila["itens"].as_array().unwrap();
    let pos = itens.iter().position(|i| i["cliente_id"] == cli).unwrap();
    let problema = |i: &Value| i["numeros_sem_origem"].as_i64() > Some(0) || i["alertas_altos"].as_i64() > Some(0);
    assert!(itens[..pos].iter().all(problema) && itens[pos + 1..].iter().skip_while(|i| problema(i)).all(|i| !problema(i)), "rascunho com problema sobe na fila");
    let (s, _) = req(&app, "PUT", &format!("/api/clientes/{cli}/fechamentos/{comp}/explicacao"), &socio, Some(exp.clone())).await;
    assert_eq!(s, StatusCode::OK);
    let (_, ed) = req(&app, "GET", &format!("/api/clientes/{cli}/fechamentos/{comp}/edicoes"), &socio, None).await;
    assert_eq!(ed.as_array().unwrap().len(), 1, "salvar igual não cria edição");

    // revisado: não edita, e o próximo lote pula
    assert_eq!(req(&app, "POST", &format!("/api/clientes/{cli}/fechamentos/{comp}/revisao"), &socio, Some(json!({"confirmar_pendencias": true}))).await.0, StatusCode::OK);
    assert_eq!(req(&app, "PUT", &format!("/api/clientes/{cli}/fechamentos/{comp}/explicacao"), &socio, Some(exp)).await.0, StatusCode::CONFLICT);
    let (_, lote) = req(&app, "POST", "/api/fechamentos/lote", &socio, Some(json!({"competencia": comp}))).await;
    let id = lote["id"].as_i64().unwrap();
    let mut fim = Value::Null;
    for _ in 0..200 {
        let (_, l) = req(&app, "GET", &format!("/api/fechamentos/lotes/{id}"), &socio, None).await;
        if !l["concluido_em"].is_null() {
            fim = l;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(fim["pulados"], 1, "{fim}");

    // cliente final não mexe na fila nem no texto; configuração é do sócio
    assert_eq!(req(&app, "GET", "/api/fechamentos/fila", &cliente, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(req(&app, "POST", "/api/fechamentos/lote", &cliente, Some(json!({"competencia": comp}))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{cli}/fechamentos/{comp}/edicoes"), &cliente, None).await.0, StatusCode::FORBIDDEN);
    let (s, c) = req(&app, "PUT", "/api/escritorio/configuracao", &socio, Some(json!({"dia_fechamento_auto": 5}))).await;
    assert_eq!((s, c["dia_fechamento_auto"].as_i64()), (StatusCode::OK, Some(5)));
    assert_eq!(req(&app, "PUT", "/api/escritorio/configuracao", &socio, Some(json!({"dia_fechamento_auto": 31}))).await.0, StatusCode::BAD_REQUEST);
}

/// Disparo automático: no dia configurado, um lote do mês anterior por escritório.
#[tokio::test]
async fn fechamento_automatico_no_dia_configurado() {
    let (est, _d) = estado().await;
    let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('E') RETURNING id").fetch_one(&est.pool).await.unwrap();
    let d = |s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
    assert!(backend::ia::fila::lotes_automaticos_devidos(&est.pool, d("2026-12-10")).await.unwrap().is_empty(), "sem configuração");
    backend::ia::fila::salvar_configuracao(&est.pool, esc, &backend::ia::fila::Configuracao { dia_fechamento_auto: Some(5), dia_preparo_auto: None, ..Default::default() }).await.unwrap();
    assert!(backend::ia::fila::lotes_automaticos_devidos(&est.pool, d("2026-12-04")).await.unwrap().is_empty(), "antes do dia");
    let devidos = backend::ia::fila::lotes_automaticos_devidos(&est.pool, d("2026-12-05")).await.unwrap();
    assert_eq!(devidos, vec![(esc, "2026-11".to_string())]);
    let lote = backend::ia::fila::criar_lote(&est.pool, esc, "2026-11", "automatico", None).await.unwrap().unwrap();
    backend::ia::fila::executar_lote(est.clone(), esc, lote, "2026-11".into()).await.unwrap();
    assert!(backend::ia::fila::lotes_automaticos_devidos(&est.pool, d("2026-12-20")).await.unwrap().is_empty(), "uma vez por mês");
    assert!(backend::ia::fila::criar_lote(&est.pool, esc, "2026-11", "automatico", None).await.unwrap().is_none());
    assert_eq!(backend::ia::fila::lotes_automaticos_devidos(&est.pool, d("2027-01-05")).await.unwrap(), vec![(esc, "2026-12".to_string())]);
}

#[tokio::test]
async fn recibo_ponte_simples_e_simulacao() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    // recibo: lançamentos que compõem a receita bruta, conferidos contra a DRE
    let (s, r) = req(&app, "GET", &format!("/api/clientes/{cli}/recibo?grupo=receita_bruta"), &cliente, None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["confere"], true);
    assert!(r["qtd"].as_i64().unwrap() > 0);
    let lanc = r["lancamentos"][0]["id"].as_i64().unwrap();
    let (s, _) = req(&app, "GET", &format!("/api/clientes/{cli}/recibo?grupo=inexistente"), &socio, None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // origem: do lançamento ao registro bruto
    let (s, o) = req(&app, "GET", &format!("/api/clientes/{cli}/lancamentos/{lanc}/origem"), &cliente, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(o["payload"].is_object(), "{o}");
    let (s, _) = req(&app, "GET", &format!("/api/clientes/{cli}/lancamentos/999999/origem"), &socio, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // ponte fecha ao centavo
    let (s, p) = req(&app, "GET", &format!("/api/clientes/{cli}/ponte"), &cliente, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["confere"], true);
    // Simples: a demo vem com Anexo I; o cliente final não altera a tributação
    let (s, d) = req(&app, "GET", &format!("/api/clientes/{cli}/simples"), &cliente, None).await;
    assert_eq!(s, StatusCode::OK, "{d}");
    assert_eq!(d["anexo_aplicado"], "I");
    let (s, _) = req(&app, "PUT", &format!("/api/clientes/{cli}/tributacao"), &cliente, Some(json!({"anexo_simples": "III"}))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = req(&app, "PUT", &format!("/api/clientes/{cli}/tributacao"), &socio, Some(json!({"anexo_simples": "IX"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = req(&app, "PUT", &format!("/api/clientes/{cli}/tributacao"), &socio, Some(json!({"anexo_simples": "V", "fator_r": true}))).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, d) = req(&app, "GET", &format!("/api/clientes/{cli}/simples?folha=1000000000"), &socio, None).await;
    assert_eq!(d["anexo_aplicado"], "III", "folha alta → fator R ≥ 28%");
    // simulação: receita +10% melhora o resultado; cenário vazio = base
    let (s, base) = req(&app, "POST", &format!("/api/clientes/{cli}/simulacao"), &cliente, Some(json!({}))).await;
    assert_eq!(s, StatusCode::OK, "{base}");
    assert_eq!(base["resultado_base"], base["resultado_simulado"]);
    let (_, sim) = req(&app, "POST", &format!("/api/clientes/{cli}/simulacao"), &cliente, Some(json!({"cenario": {"receita_pct": 0.10}}))).await;
    assert!(sim["resultado_simulado"].as_f64().unwrap() > sim["resultado_base"].as_f64().unwrap());
    let (s, _) = req(&app, "POST", &format!("/api/clientes/{cli}/simulacao"), &socio, Some(json!({"competencia": "2026-13"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn lucro_presumido_do_trimestre() {
    let (app, _d, socio, _padaria, _) = preparar().await;
    let (_, demo) = req(&app, "POST", "/api/demo", &socio, None).await;
    let cli = demo["clientes"].as_array().unwrap().iter().find(|c| c["regime_tributario"] == "lucro_presumido").unwrap()["id"].as_i64().unwrap();
    let novo = json!({"nome": "Bia", "email": "bia@cliente.com.br", "senha": "senha-da-bia-1", "papel": "cliente", "cliente_id": cli});
    assert_eq!(req(&app, "POST", "/api/usuarios", &socio, Some(novo)).await.0, StatusCode::CREATED);
    let (_, v) = req(&app, "POST", "/api/login", "", Some(json!({"email": "bia@cliente.com.br", "senha": "senha-da-bia-1"}))).await;
    let cliente = v["token"].as_str().unwrap().to_string();
    let rota = format!("/api/clientes/{cli}/presumido?competencia=2026-11");
    let tributacao = format!("/api/clientes/{cli}/tributacao");

    let (s, v) = req(&app, "GET", &rota, &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let e = &v["estimativa"];
    assert_eq!((&e["trimestre"], &e["periodo"]), (&json!("4º trimestre de 2026"), &json!("outubro a novembro de 2026")));
    let soma = e["irpj"]["total_centavos"].as_i64().unwrap() + e["csll"]["total_centavos"].as_i64().unwrap() + e["meses"].as_array().unwrap().iter().map(|m| m["centavos"].as_i64().unwrap()).sum::<i64>();
    assert_eq!(e["total_centavos"], soma);
    assert!(v["lancado"]["irpj_csll_centavos"].as_i64().unwrap() > 0);
    // o cliente final vê a conta, não o que foi lançado, e não muda a atividade
    let (s, c) = req(&app, "GET", &rota, &cliente, None).await;
    assert_eq!((s, &c["estimativa"], &c["lancado"]), (StatusCode::OK, e, &Value::Null));
    let hospital = json!({"atividades_presumido": [{"atividade": "hospitalar", "parte_pontos": 10_000}]});
    assert_eq!(req(&app, "PUT", &tributacao, &cliente, Some(hospital.clone())).await.0, StatusCode::FORBIDDEN);
    // o anexo e o fator R não mudam quando só a atividade vem
    assert_eq!(req(&app, "PUT", &tributacao, &socio, Some(json!({"anexo_simples": "III"}))).await.0, StatusCode::NO_CONTENT);
    assert_eq!(req(&app, "PUT", &tributacao, &socio, Some(hospital)).await.0, StatusCode::NO_CONTENT);
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{cli}/simples?competencia=2026-11"), &socio, None).await.1["anexo_configurado"], "III");
    let (_, h) = req(&app, "GET", &rota, &socio, None).await;
    assert!(h["estimativa"]["irpj"]["total_centavos"].as_i64() < e["irpj"]["total_centavos"].as_i64());
    // escolha inválida; e sem atividade a tela pede, sem estimar
    for ruim in [json!([{"atividade": "xpto", "parte_pontos": 10_000}]), json!([{"atividade": "servicos", "parte_pontos": 5_000}])] {
        assert_eq!(req(&app, "PUT", &tributacao, &socio, Some(json!({"atividades_presumido": ruim}))).await.0, StatusCode::BAD_REQUEST);
    }
    assert_eq!(req(&app, "PUT", &tributacao, &socio, Some(json!({"atividades_presumido": []}))).await.0, StatusCode::NO_CONTENT);
    let (_, v) = req(&app, "GET", &rota, &socio, None).await;
    assert_eq!((&v["estimativa"], v["opcoes"].as_array().unwrap().len()), (&Value::Null, 7));
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{cli}/presumido?competencia=2026-13"), &socio, None).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn simples_ou_presumido() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let rota = format!("/api/clientes/{cli}/comparar-regimes?competencia=2026-11");
    let tributacao = format!("/api/clientes/{cli}/tributacao");
    let (s, v) = req(&app, "GET", &rota, &socio, None).await;
    assert_eq!((s, &v["comparacao"]["situacao"]), (StatusCode::OK, &json!("falta_informar")), "{v}");
    assert_eq!(v["comparacao"]["diferenca_centavos"], Value::Null);
    // só o escritório vê e informa
    assert_eq!(req(&app, "GET", &rota, &cliente, None).await.0, StatusCode::FORBIDDEN);
    let corpo = json!({"atividades_presumido": [{"atividade": "comercio_industria", "parte_pontos": 10_000}],
        "comparacao_regimes": {"icms_pontos": 350, "rat_pontos": 200, "terceiros_pontos": 580}});
    assert_eq!(req(&app, "PUT", &tributacao, &cliente, Some(corpo.clone())).await.0, StatusCode::FORBIDDEN);
    assert_eq!(req(&app, "PUT", &tributacao, &socio, Some(corpo)).await.0, StatusCode::NO_CONTENT);
    let (_, v) = req(&app, "GET", &rota, &socio, None).await;
    let c = &v["comparacao"];
    assert!(c["faltam"].as_array().unwrap().is_empty(), "{c}");
    let soma = |k: &str| c["linhas"].as_array().unwrap().iter().map(|l| l[k].as_i64().unwrap()).sum::<i64>();
    assert_eq!((c["simples_centavos"].as_i64(), c["presumido_centavos"].as_i64()), (Some(soma("simples_centavos")), Some(soma("presumido_centavos"))));
    assert_eq!(c["diferenca_centavos"], soma("presumido_centavos") - soma("simples_centavos"));
    // o anexo do cadastro não mudou; valor fora do limite não grava
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{cli}/simples?competencia=2026-11"), &socio, None).await.1["anexo_configurado"], "I");
    assert_eq!(req(&app, "PUT", &tributacao, &socio, Some(json!({"comparacao_regimes": {"iss_pontos": 900}}))).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(req(&app, "GET", &rota, &socio, None).await.1["informado"]["icms_pontos"], 350);
    assert_eq!(req(&app, "GET", &format!("/api/clientes/{cli}/comparar-regimes?competencia=2026-13"), &socio, None).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pedido_de_pendencia_ao_cliente() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let (s, r) = req(&app, "GET", &format!("/api/clientes/{cli}/pedidos/rascunho"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert!(!r["itens"].as_array().unwrap().is_empty());
    let (s, _) = req(&app, "GET", &format!("/api/clientes/{cli}/pedidos/rascunho"), &cliente, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let corpo = json!({"assunto": r["assunto"], "corpo": format!("{}\n(editado pelo escritório)", r["corpo"].as_str().unwrap()), "itens": r["itens"]});
    let (s, p) = req(&app, "POST", &format!("/api/clientes/{cli}/pedidos"), &socio, Some(corpo)).await;
    assert_eq!(s, StatusCode::CREATED);
    let pid = p["id"].as_i64().unwrap();
    // o cliente não vê rascunho nem envia
    let (_, lista) = req(&app, "GET", &format!("/api/clientes/{cli}/pedidos"), &cliente, None).await;
    assert_eq!(lista.as_array().unwrap().len(), 0);
    let (s, _) = req(&app, "POST", &format!("/api/clientes/{cli}/pedidos/{pid}/enviar"), &cliente, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, p) = req(&app, "POST", &format!("/api/clientes/{cli}/pedidos/{pid}/enviar"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    assert_eq!(p["status"], "enviado");
    assert_eq!(p["avisos"], 1);
    let (_, avisos) = req(&app, "GET", &format!("/api/clientes/{cli}/avisos"), &socio, None).await;
    assert!(avisos.as_array().unwrap().iter().any(|a| a["corpo"].as_str().unwrap().contains("editado pelo escritório")));
    let (s, p) = req(&app, "POST", &format!("/api/clientes/{cli}/pedidos/{pid}/resposta"), &cliente, Some(json!({"resposta": "Foi aporte do sócio."}))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["status"], "respondido");
    let (s, _) = req(&app, "POST", &format!("/api/clientes/{cli}/pedidos/{pid}/resolver"), &cliente, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, p) = req(&app, "POST", &format!("/api/clientes/{cli}/pedidos/{pid}/resolver"), &socio, None).await;
    assert_eq!((s, p["status"].as_str()), (StatusCode::OK, Some("resolvido")));
    let (s, _) = req(&app, "POST", &format!("/api/clientes/{cli}/pedidos/{pid}/descartar"), &socio, None).await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn balancete_razao_e_diario_das_partidas_dobradas() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let base = format!("/api/clientes/{cli}/contabil");
    let (s, b) = req(&app, "GET", &format!("{base}/balancete"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["de"], b["ate"], "padrão: o último mês fechado");
    assert_eq!(b["total_debitos"], b["total_creditos"]);
    for nome in ["Partidas dobradas", "Resultado bate com a DRE", "Clientes = títulos a receber em aberto", "Fornecedores = títulos a pagar em aberto"] {
        let cf = b["conferencias"].as_array().unwrap().iter().find(|c| c["nome"] == nome).unwrap_or_else(|| panic!("sem {nome}"));
        assert_eq!(cf["ok"], true, "{cf}");
    }
    let banco = b["linhas"].as_array().unwrap().iter().find(|l| l["codigo"].as_str().unwrap().starts_with("1.1.1.01.0")).unwrap().clone();
    let codigo = banco["codigo"].as_str().unwrap();

    // razão da conta bancária: o saldo corrente termina no saldo final do balancete
    let comp = b["ate"].as_str().unwrap();
    let (s, r) = req(&app, "GET", &format!("{base}/razao?conta={codigo}&de={comp}&ate={comp}"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["saldo_final"], banco["saldo_final"]);
    assert_eq!(r["saldo_anterior"], banco["saldo_anterior"]);
    assert_eq!(r["linhas"].as_array().unwrap().last().unwrap()["saldo"], r["saldo_final"]);
    assert_eq!(req(&app, "GET", &format!("{base}/razao?conta=9.9&de={comp}&ate={comp}"), &socio, None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(req(&app, "GET", &format!("{base}/razao"), &socio, None).await.0, StatusCode::BAD_REQUEST);

    // diário paginado, cada lançamento fechando em zero
    let (s, dia) = req(&app, "GET", &format!("{base}/diario?limite=5"), &socio, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(dia["lancamentos"].as_array().unwrap().len(), 5);
    assert!(dia["total"].as_u64().unwrap() > 5);
    for l in dia["lancamentos"].as_array().unwrap() {
        let soma: f64 = l["partidas"].as_array().unwrap().iter().map(|p| p["debito"].as_f64().unwrap() - p["credito"].as_f64().unwrap()).sum();
        assert!(soma.abs() < 0.001, "{l}");
    }
    assert_eq!(req(&app, "GET", &format!("{base}/balancete?de=2026-05&ate=2026-01"), &socio, None).await.0, StatusCode::BAD_REQUEST);

    // a contabilidade segue o plano gerencial: reclassificar move a conta de grupo
    let (_, plano) = req(&app, "GET", &format!("/api/clientes/{cli}/plano-contas"), &socio, None).await;
    let conta = plano["contas"].as_array().unwrap().iter().find(|c| c["tipo"] == "despesa" && c["grupo"] == "despesas_operacionais").unwrap().clone();
    let nome = conta["nome"].as_str().unwrap().to_string();
    req(&app, "PUT", &format!("/api/clientes/{cli}/plano-contas/{}", conta["id"]), &socio, Some(json!({"grupo": "outras_despesas"}))).await;
    let (_, b2) = req(&app, "GET", &format!("{base}/balancete?de=2026-01&ate={comp}"), &socio, None).await;
    let linha = b2["linhas"].as_array().unwrap().iter().find(|l| l["nome"] == nome.as_str()).unwrap_or_else(|| panic!("sem {nome}: {b2}"));
    assert!(linha["codigo"].as_str().unwrap().starts_with("4.5."), "{linha}");
    assert!(b2["conferencias"].as_array().unwrap().iter().filter(|c| c["nome"] == "Resultado bate com a DRE").all(|c| c["ok"] == true));

    // o cliente final não vê a contabilidade
    assert_eq!(req(&app, "GET", &format!("{base}/balancete"), &cliente, None).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn checklist_de_fechamento_com_conferencias_automaticas() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let base = format!("/api/clientes/{cli}/checklist");
    let (_, b) = req(&app, "GET", &format!("/api/clientes/{cli}/contabil/balancete"), &socio, None).await;
    let comp = b["ate"].as_str().unwrap().to_string();

    let (s, ch) = req(&app, "GET", &format!("{base}?competencia={comp}"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{ch}");
    let itens = ch["itens"].as_array().unwrap();
    assert!(itens.len() >= 10);
    let item = |ch: &Value, chave: &str| ch["itens"].as_array().unwrap().iter().find(|i| i["automatica"] == chave).unwrap().clone();
    // sem fechamento gerado: pendente, com o link para resolver
    let gerado = item(&ch, "fechamento_gerado");
    assert_eq!(gerado["situacao"], "pendente");
    assert_eq!(gerado["verificacao"]["link"], "/fechamento");
    // a demo tem as contas fechando: o balancete passa sozinho
    let contabil = item(&ch, "contabil");
    assert!(contabil["verificacao"]["detalhe"].is_string(), "{contabil}");

    // gerar o fechamento conclui o item automático, sem clique
    let (s, _) = req(&app, "POST", &format!("/api/clientes/{cli}/fechamentos"), &socio, Some(json!({"competencia": comp}))).await;
    assert!(s.is_success());
    let (_, ch2) = req(&app, "GET", &format!("{base}?competencia={comp}"), &socio, None).await;
    let gerado = item(&ch2, "fechamento_gerado");
    assert_eq!(gerado["situacao"], "feito", "{gerado}");
    assert_eq!(gerado["concluido_por"], "Ledvia (conferência automática)");
    assert!(ch2["progresso"]["concluidos"].as_u64() > ch["progresso"]["concluidos"].as_u64());

    // revisado ainda falha: aceitar com ressalva exige nota
    let rev = item(&ch2, "fechamento_revisado")["id"].as_i64().unwrap();
    let (s, v) = req(&app, "PATCH", &format!("{base}/{rev}"), &socio, Some(json!({"status": "feito"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    let (s, v) = req(&app, "PATCH", &format!("{base}/{rev}"), &socio, Some(json!({"status": "feito", "nota": "revisão marcada para segunda"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(item(&v, "fechamento_revisado")["situacao"], "ressalva");

    // avulso e modelo
    let (s, v) = req(&app, "POST", &base, &socio, Some(json!({"competencia": comp, "titulo": "Pedir extrato da conta nova"}))).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let av = v["itens"].as_array().unwrap().iter().find(|i| i["titulo"] == "Pedir extrato da conta nova").unwrap()["id"].as_i64().unwrap();
    assert_eq!(req(&app, "DELETE", &format!("{base}/{av}"), &socio, None).await.0, StatusCode::NO_CONTENT);
    let (s, m) = req(&app, "GET", "/api/checklist/modelo", &socio, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(m["automaticas"].as_array().unwrap().len(), 11);
    let (s, v) = req(&app, "PUT", "/api/checklist/modelo", &socio, Some(json!({"itens": m["itens"]}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // carteira
    let (s, c) = req(&app, "GET", &format!("/api/checklist?competencia={comp}"), &socio, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(c["clientes"].as_array().unwrap().iter().any(|r| r["cliente_id"] == cli));
    assert_eq!(req(&app, "GET", "/api/checklist?competencia=2026-13", &socio, None).await.0, StatusCode::BAD_REQUEST);

    // o cliente final não vê o checklist
    assert_eq!(req(&app, "GET", &base, &cliente, None).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn papeis_de_trabalho_conciliam_e_exigem_duas_pessoas() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let (_, b) = req(&app, "GET", &format!("/api/clientes/{cli}/contabil/balancete"), &socio, None).await;
    let comp = b["ate"].as_str().unwrap().to_string();
    let base = format!("/api/clientes/{cli}/papeis");
    let (s, v) = req(&app, "GET", &format!("{base}?competencia={comp}"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let papeis = v["papeis"].as_array().unwrap();
    assert_eq!(v["totais"]["contas"].as_u64().unwrap() as usize, papeis.len());
    // Clientes: documento = títulos em aberto, com aging
    let (s, d) = req(&app, "GET", &format!("{base}/1.1.2.01?competencia={comp}"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{d}");
    assert_eq!(d["papel"]["nao_explicada"], 0);
    let soma: i64 = d["aging"].as_array().unwrap().iter().map(|f| f["centavos"].as_i64().unwrap()).sum();
    assert_eq!(soma, d["papel"]["suporte"].as_i64().unwrap());
    // banco com extrato: documento automático, a conta do ERP e a do extrato são a mesma
    let banco = papeis.iter().find(|p| p["tipo_suporte"] == "extrato").expect("banco com extrato").clone();
    let conta = banco["conta"].as_str().unwrap();
    let (_, d) = req(&app, "GET", &format!("{base}/{conta}?competencia={comp}"), &socio, None).await;
    assert!(d["contas_do_extrato"].as_array().unwrap().len() >= 2, "{d}");
    // preparar (com nota se sobrar diferença) e revisar: o sócio prepara, outra pessoa revisa
    req(&app, "PUT", &format!("{base}/{conta}"), &socio, Some(json!({"competencia": comp, "nota": "diferenças de data conferidas"}))).await;
    let (s, d) = req(&app, "POST", &format!("{base}/{conta}/assinar"), &socio, Some(json!({"competencia": comp, "acao": "preparar"}))).await;
    assert_eq!(s, StatusCode::OK, "{d}");
    assert_eq!(d["papel"]["situacao"], "preparado");
    // a demo traz só o sócio na equipe: quem prepara pode revisar (escritório de uma pessoa)
    assert_eq!(d["equipe_unica"], true);
    let (s, d) = req(&app, "POST", &format!("{base}/{conta}/assinar"), &socio, Some(json!({"competencia": comp, "acao": "revisar"}))).await;
    assert_eq!(s, StatusCode::OK, "{d}");
    assert_eq!(d["papel"]["situacao"], "revisado");
    // documento automático não se edita
    assert_eq!(req(&app, "PUT", &format!("{base}/{conta}"), &socio, Some(json!({"competencia": comp, "suporte_centavos": 1}))).await.0, StatusCode::BAD_REQUEST);
    // conta de PL: informa o documento e lança item
    if let Some(pl) = papeis.iter().find(|p| p["tipo_suporte"] == "informado") {
        let c = pl["conta"].as_str().unwrap();
        let saldo = pl["saldo_contabil"].as_i64().unwrap();
        let (s, d) = req(&app, "PUT", &format!("{base}/{c}"), &socio, Some(json!({"competencia": comp, "suporte_centavos": saldo - 500, "fonte_suporte": "contrato social"}))).await;
        assert_eq!(s, StatusCode::OK, "{d}");
        assert_eq!(d["papel"]["nao_explicada"], 500);
        let (s, d) = req(&app, "POST", &format!("{base}/{c}/itens"), &socio, Some(json!({"competencia": comp, "descricao": "ajuste de arredondamento", "centavos": 500}))).await;
        assert_eq!(s, StatusCode::CREATED, "{d}");
        assert_eq!(d["papel"]["situacao"], "conciliado");
        let item = d["itens"][0]["id"].as_i64().unwrap();
        let (s, d) = req(&app, "DELETE", &format!("{base}/{c}/itens/{item}?competencia={comp}"), &socio, None).await;
        assert_eq!(s, StatusCode::OK, "{d}");
        assert_eq!(d["papel"]["nao_explicada"], 500);
    }
    // o checklist enxerga os papéis
    let (_, ch) = req(&app, "GET", &format!("/api/clientes/{cli}/checklist?competencia={comp}"), &socio, None).await;
    let item = ch["itens"].as_array().unwrap().iter().find(|i| i["automatica"] == "papeis").unwrap().clone();
    assert_eq!(item["verificacao"]["link"], "/papeis");
    assert_eq!(req(&app, "GET", &format!("{base}/9.9.9?competencia={comp}"), &socio, None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(req(&app, "GET", &base, &cliente, None).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn agente_de_fechamento_propoe_e_o_escritorio_aprova() {
    let (app, _d, socio, cli, _cliente) = preparar().await;
    // mês fixo da demo (a tarifa está no extrato até novembro); sem ?ate o padrão muda com a data de hoje
    let (_, b) = req(&app, "GET", &format!("/api/clientes/{cli}/contabil/balancete?ate=2026-11"), &socio, None).await;
    let comp = b["ate"].as_str().unwrap().to_string();
    let base = format!("/api/clientes/{cli}/ajustes");
    let (s, p) = req(&app, "GET", &format!("{base}?competencia={comp}"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let achar = |p: &Value, f: &dyn Fn(&Value) -> bool| p["itens"].as_array().unwrap().iter().find(|i| f(i)).cloned();
    let tarifa = achar(&p, &|i| i["especie"] == "lancar_movimento" && i["descricao"].as_str().unwrap().contains("TARIFA")).expect("tarifa");
    assert_eq!(tarifa["pronto"], true);
    assert_eq!(tarifa["efeito"], -4990);
    assert!(tarifa["proposta"].is_null());
    let pix = achar(&p, &|i| i["pronto"] == false && i["descricao"].as_str().unwrap().contains("PIX")).expect("pix sem categoria");

    // o agente propõe só o que está pronto; rodar de novo não duplica
    let (s, r) = req(&app, "POST", &format!("{base}/agente"), &socio, Some(json!({"competencia": comp}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert!(r["propostas_novas"].as_u64().unwrap() >= 2, "{r}");
    let chave = tarifa["chave"].as_str().unwrap().to_string();
    let t = achar(&r["painel"], &|i| i["chave"] == chave.as_str()).unwrap();
    assert_eq!(t["proposta"]["estado"], "pendente");
    assert!(achar(&r["painel"], &|i| i["chave"] == pix["chave"]).unwrap()["proposta"].is_null());
    let (_, r2) = req(&app, "POST", &format!("{base}/agente"), &socio, Some(json!({"competencia": comp}))).await;
    assert_eq!(r2["propostas_novas"], 0);

    // o escritório escolhe a categoria do PIX e propõe
    let receita = r["painel"]["categorias"].as_array().unwrap().iter().find(|c| c["tipo"] == "receita").unwrap()["id"].as_i64().unwrap();
    let mut aj = pix["ajuste"].clone();
    aj["categoria_id"] = json!(receita);
    let (s, prop_pix) = req(&app, "POST", &format!("{base}/propor"), &socio, Some(json!({"ajuste": aj}))).await;
    assert_eq!(s, StatusCode::OK, "{prop_pix}");
    // categoria errada (despesa num crédito) é recusada na troca
    let despesa = r["painel"]["categorias"].as_array().unwrap().iter().find(|c| c["tipo"] == "despesa").unwrap()["id"].as_i64().unwrap();
    let pid_pix = prop_pix["id"].as_i64().unwrap();
    let (s, _) = req(&app, "PUT", &format!("{base}/propostas/{pid_pix}"), &socio, Some(json!({"categoria_id": despesa}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = req(&app, "POST", &format!("/api/acoes/{pid_pix}/recusar"), &socio, None).await;
    assert_eq!(s, StatusCode::OK);

    // aprovar a tarifa: lança, concilia e registra quem aprovou
    let pid = t["proposta"]["id"].as_i64().unwrap();
    let (s, a) = req(&app, "POST", &format!("/api/acoes/{pid}/aprovar"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert_eq!(a["estado"], "aprovada", "{a}");
    let (_, p) = req(&app, "GET", &format!("{base}?competencia={comp}"), &socio, None).await;
    assert!(achar(&p, &|i| i["chave"] == chave.as_str()).is_none());
    assert_eq!(achar(&p, &|i| i["chave"] == pix["chave"]).unwrap()["proposta"]["estado"], "recusada");
    let aplicado = p["aplicados"].as_array().unwrap().iter().find(|a| a["especie"] == "lancar_movimento").unwrap().clone();
    assert_eq!(aplicado["centavos"], -4990);
    assert!(p["totais"]["efeito_aplicado"].as_i64().unwrap() <= -4990);
    // o banco do papel de trabalho continua fechando
    let (_, papeis) = req(&app, "GET", &format!("/api/clientes/{cli}/papeis?competencia={comp}"), &socio, None).await;
    for b in papeis["papeis"].as_array().unwrap().iter().filter(|p| p["tipo_suporte"] == "extrato") {
        assert_eq!(b["nao_explicada"], 0, "{b}");
    }
    // desfazer devolve o item ao agente
    let aid = aplicado["id"].as_i64().unwrap();
    let (s, _) = req(&app, "POST", &format!("{base}/{aid}/desfazer"), &socio, None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, p) = req(&app, "GET", &format!("{base}?competencia={comp}"), &socio, None).await;
    assert!(achar(&p, &|i| i["chave"] == chave.as_str()).is_some());
    assert_eq!(req(&app, "POST", &format!("{base}/{aid}/desfazer"), &socio, None).await.0, StatusCode::BAD_REQUEST);
}

/// Um ajuste aprovado depois do rascunho muda os números: o rascunho velho não pode
/// virar o número oficial, e gerar de novo resolve.
#[tokio::test]
async fn rascunho_com_numeros_velhos_nao_e_revisado() {
    let (app, _d, socio, cli, _) = preparar().await;
    let base = format!("/api/clientes/{cli}");
    let comp = json!({"competencia": "2026-11"});
    let rascunho = async || {
        let (_, l) = req(&app, "GET", &format!("{base}/fechamentos"), &socio, None).await;
        l.as_array().unwrap().iter().find(|f| f["competencia"] == "2026-11").unwrap().clone()
    };
    req(&app, "POST", &format!("{base}/fechamentos"), &socio, Some(comp.clone())).await;
    assert_eq!(rascunho().await["desatualizado"], false);

    req(&app, "POST", &format!("{base}/ajustes/agente"), &socio, Some(comp.clone())).await;
    let (_, aj) = req(&app, "GET", &format!("{base}/ajustes?competencia=2026-11"), &socio, None).await;
    let acao = aj["itens"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["descricao"].as_str().is_some_and(|d| d.contains("TARIFA")) && i["proposta"]["estado"] == "pendente")
        .expect("a tarifa do banco é proposta")["proposta"]["id"]
        .as_i64()
        .unwrap();
    let (s, _) = req(&app, "POST", &format!("/api/acoes/{acao}/aprovar"), &socio, None).await;
    assert_eq!(s, StatusCode::OK);

    assert_eq!(rascunho().await["desatualizado"], true);
    let revisar = format!("{base}/fechamentos/2026-11/revisao");
    let (s, e) = req(&app, "POST", &revisar, &socio, Some(json!({}))).await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");

    req(&app, "POST", &format!("{base}/fechamentos"), &socio, Some(comp)).await;
    let novo = rascunho().await;
    assert_eq!(novo["desatualizado"], false);
    let (_, causas) = req(&app, "GET", &format!("{base}/por-que-mudou?competencia=2026-11"), &socio, None).await;
    assert_eq!(novo["metricas"]["resultado"], causas["resultado_atual"]);
    let (s, _) = req(&app, "POST", &revisar, &socio, Some(json!({"confirmar_pendencias": true}))).await;
    assert_eq!(s, StatusCode::OK);
}

async fn esperar_lote(app: &Router, token: &str, comp: &str) -> Value {
    let (s, lote) = req(app, "POST", "/api/fechamentos/lote", token, Some(json!({"competencia": comp}))).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{lote}");
    for _ in 0..200 {
        let (_, l) = req(app, "GET", &format!("/api/fechamentos/lotes/{}", lote["id"]), token, None).await;
        if !l["concluido_em"].is_null() {
            return l;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("o lote não terminou");
}

/// Receita em conta sem grupo: pendência no texto, na fila e na aprovação, sempre com o mesmo
/// valor da DRE. O servidor só aprova com a confirmação, e a auditoria diz o que faltava.
#[tokio::test]
async fn aprovar_com_pendencia_exige_confirmacao() {
    let (app, _d, socio, cli, cliente) = preparar().await;
    let base = format!("/api/clientes/{cli}");
    let (_, plano) = req(&app, "GET", &format!("{base}/plano-contas"), &socio, None).await;
    for c in plano["contas"].as_array().unwrap().iter().filter(|c| c["grupo"] == "receita_bruta") {
        let (s, v) = req(&app, "PUT", &format!("{base}/plano-contas/{}", c["id"]), &socio, Some(json!({"grupo": "nao_classificado"}))).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let (s, f) = req(&app, "POST", &format!("{base}/fechamentos"), &socio, Some(json!({"competencia": "2026-11"}))).await;
    assert_eq!(s, StatusCode::OK, "{f}");
    let linha = |g: &str| f["metricas"]["dre"].as_array().unwrap().iter().find(|l| l["grupo"] == g).map_or(0.0, |l| l["valor"].as_f64().unwrap());
    let valor = linha("nao_classificado_receita");
    assert!(valor > 0.0 && linha("receita_bruta") == 0.0, "{f}");
    let texto = dados::util::formatar_reais(valor);
    let pend = f["explicacao"]["pendencias"].to_string();
    assert!(pend.contains(&texto) && !pend.contains("Nenhuma pendência"), "{pend}");
    assert_eq!(f["verificacao"]["nao_verificados"], json!([]), "o valor da pendência tem origem");

    let (_, fila) = req(&app, "GET", "/api/fechamentos/fila?competencia=2026-11", &socio, None).await;
    let item = fila["itens"].as_array().unwrap().iter().find(|i| i["cliente_id"] == cli).unwrap().clone();
    assert_eq!(item["sem_grupo"].as_f64(), Some(valor + linha("nao_classificado_despesa")), "{item}");
    assert_eq!(item["sem_lancamento"], false);

    // o que falta, com o valor; o checklist entra sem contar o mesmo dinheiro de novo
    let (s, p) = req(&app, "GET", &format!("{base}/fechamentos/2026-11/pendencias"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let itens = p["itens"].as_array().unwrap();
    assert_eq!(itens[0]["centavos"].as_i64(), Some((valor * 100.0).round() as i64), "{p}");
    assert!(itens.iter().any(|i| i["origem"] == "checklist") && itens.iter().all(|i| i["titulo"] != "Categorias classificadas na DRE"), "{p}");
    assert_eq!(req(&app, "GET", &format!("{base}/fechamentos/2026-11/pendencias"), &cliente, None).await.0, StatusCode::FORBIDDEN);

    // o texto diz a parte sem grupo, e o topo do rascunho aponta para ela; o cliente não vê o resumo
    let resumo = f["explicacao"]["resumo_executivo"].as_str().unwrap();
    assert!(resumo.contains(&format!("Da receita, {texto} estão sem grupo da DRE")), "{resumo}");
    let (s, r) = req(&app, "GET", &format!("{base}/fechamentos/2026-11/resumo-revisao"), &socio, None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["olhe"]["partes"], json!([{"texto": "Receita sem grupo da DRE", "centavos": itens[0]["centavos"], "link": "/plano-contas"}]), "{r}");
    assert_eq!(req(&app, "GET", &format!("{base}/fechamentos/2026-11/resumo-revisao"), &cliente, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(req(&app, "GET", &format!("{base}/fechamentos/2026-13/resumo-revisao"), &socio, None).await.0, StatusCode::BAD_REQUEST);

    // sem a confirmação não aprova, com ou sem corpo, e a resposta traz a lista
    let revisar = format!("{base}/fechamentos/2026-11/revisao");
    for corpo in [None, Some(json!({})), Some(json!({"nota": "ok", "confirmar_pendencias": false}))] {
        let (s, e) = req(&app, "POST", &revisar, &socio, corpo).await;
        assert_eq!(s, StatusCode::CONFLICT, "{e}");
        assert_eq!(e["pendencias"], p);
    }
    let com_pendencias = async || {
        let (_, aud) = req(&app, "GET", "/api/auditoria", &socio, None).await;
        aud.as_array().unwrap().iter().filter(|a| a["metodo"] == "APROVADO COM PENDÊNCIAS").cloned().collect::<Vec<_>>()
    };
    let (_, l) = req(&app, "GET", &format!("{base}/fechamentos"), &socio, None).await;
    assert_eq!(l[0]["status"], "rascunho");
    assert!(com_pendencias().await.is_empty());

    let (s, r) = req(&app, "POST", &revisar, &socio, Some(json!({"confirmar_pendencias": true}))).await;
    assert_eq!((s, r["status"].as_str()), (StatusCode::OK, Some("revisado")), "{r}");
    let aud = com_pendencias().await;
    assert_eq!(aud.len(), 1);
    assert_eq!(aud[0]["caminho"], "2026-11");
    let detalhe = aud[0]["detalhe"].as_str().unwrap();
    assert!(detalhe.contains(&texto) && detalhe.contains("Conferir folha"), "{detalhe}");
    assert_eq!((aud[0]["cliente_id"].as_i64(), aud[0]["usuario_email"].as_str()), (Some(cli), Some("sofia@e.com.br")));

    // excluída a empresa, a auditoria fica sem os títulos e valores dela
    assert!(req(&app, "DELETE", &base, &socio, None).await.0.is_success());
    let depois = com_pendencias().await;
    assert_eq!((&depois[0]["caminho"], &depois[0]["detalhe"]), (&json!("2026-11"), &Value::Null));
}

/// Sem nada por resolver, aprovar não pede confirmação nem deixa registro de pendência.
#[tokio::test]
async fn aprovar_sem_pendencia_nao_pede_confirmacao() {
    let (app, _d, socio, cli, _) = preparar().await;
    let base = format!("/api/clientes/{cli}");
    // a demo traz lançamentos sem categoria: classifica todos
    let (_, plano) = req(&app, "GET", &format!("{base}/plano-contas"), &socio, None).await;
    let conta = &plano["contas"].as_array().unwrap().iter().find(|c| c["grupo"] == "despesas_operacionais").unwrap()["id"];
    let (_, rec) = req(&app, "GET", &format!("{base}/recibo?competencia=2026-11&grupo=nao_classificado_despesa"), &socio, None).await;
    let itens: Vec<Value> = rec["lancamentos"].as_array().unwrap().iter().map(|l| json!({"lancamento_id": l["id"], "categoria_id": conta})).collect();
    let (s, v) = req(&app, "POST", &format!("{base}/sugestoes/categorias/aceitar"), &socio, Some(json!({"itens": itens}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    req(&app, "POST", &format!("{base}/fechamentos"), &socio, Some(json!({"competencia": "2026-11"}))).await;
    let (_, ch) = req(&app, "GET", &format!("{base}/checklist?competencia=2026-11"), &socio, None).await;
    for i in ch["itens"].as_array().unwrap().iter().filter(|i| i["situacao"] == "pendente" && i["automatica"] != "fechamento_revisado") {
        let (s, v) = req(&app, "PATCH", &format!("{base}/checklist/{}", i["id"]), &socio, Some(json!({"status": "feito", "nota": "conferido à mão"}))).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let (_, p) = req(&app, "GET", &format!("{base}/fechamentos/2026-11/pendencias"), &socio, None).await;
    assert_eq!(p, json!({"itens": []}));
    let (s, r) = req(&app, "POST", &format!("{base}/fechamentos/2026-11/revisao"), &socio, Some(json!({}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (_, aud) = req(&app, "GET", "/api/auditoria", &socio, None).await;
    assert!(aud.as_array().unwrap().iter().all(|a| a["metodo"] != "APROVADO COM PENDÊNCIAS"));
}

/// Mês sem lançamento: recusado com o caminho; empresa sem movimento passa com confirmação.
/// No lote, quem não tem dados fica de fora e os outros clientes são gerados.
#[tokio::test]
async fn mes_sem_lancamento_so_com_confirmacao() {
    let (app, _d, socio, cli, _) = preparar().await;
    let (_, novo) = req(&app, "POST", "/api/clientes", &socio, Some(json!({"nome": "Empresa Parada"}))).await;
    let parada = novo["id"].as_i64().unwrap();
    let base = format!("/api/clientes/{parada}/fechamentos");
    let (s, e) = req(&app, "POST", &base, &socio, Some(json!({"competencia": "2026-11"}))).await;
    assert_eq!((s, e["sem_lancamento"].as_bool()), (StatusCode::CONFLICT, Some(true)), "{e}");
    let erro = e["erro"].as_str().unwrap();
    assert!(erro.contains("novembro de 2026") && erro.contains("Fontes de dados") && erro.contains("sem movimento"), "{erro}");
    assert_eq!(req(&app, "GET", &base, &socio, None).await.1, json!([]), "nada foi gravado");

    let lote = esperar_lote(&app, &socio, "2026-11").await;
    assert_eq!((lote["falhas"].as_i64(), lote["pulados"].as_i64()), (Some(0), Some(1)), "{lote}");
    assert_eq!(lote["gerados"].as_i64().unwrap(), lote["total"].as_i64().unwrap() - 1);
    let d = lote["detalhes"].as_array().unwrap().iter().find(|d| d["cliente_id"] == parada).unwrap();
    assert_eq!(d["resultado"], "sem_lancamento");
    assert!(lote["detalhes"].as_array().unwrap().iter().any(|d| d["cliente_id"] == cli && d["resultado"] == "gerado"));
    let (_, fila) = req(&app, "GET", "/api/fechamentos/fila?competencia=2026-11", &socio, None).await;
    let item = fila["itens"].as_array().unwrap().iter().find(|i| i["cliente_id"] == parada).unwrap();
    assert_eq!((item["status"].as_str(), item["sem_lancamento"].as_bool()), (Some("sem_fechamento"), Some(true)));

    // a empresa ficou mesmo sem movimento
    let (s, f) = req(&app, "POST", &base, &socio, Some(json!({"competencia": "2026-11", "sem_movimento": true}))).await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert!(f["explicacao"]["pendencias"][0].as_str().unwrap().contains("mês sem movimento"), "{f}");
    let (s, e) = req(&app, "POST", &format!("{base}/2026-11/revisao"), &socio, Some(json!({}))).await;
    assert_eq!((s, e["pendencias"]["itens"][0]["origem"].as_str()), (StatusCode::CONFLICT, Some("sem_lancamento")), "{e}");
    // só se aprova o que estava na tela
    let velha = f["versao"].as_str().unwrap().to_string();
    let (s, nova) = req(&app, "PUT", &format!("{base}/2026-11/explicacao"), &socio, Some(json!({"resumo_executivo": "Mês parado, confirmado com o cliente.", "destaques": [], "alertas": [], "perguntas_para_o_cliente": [], "pendencias": []}))).await;
    assert_eq!(s, StatusCode::OK, "{nova}");
    assert_ne!(nova["versao"], f["versao"]);
    let (s, e) = req(&app, "POST", &format!("{base}/2026-11/revisao"), &socio, Some(json!({"confirmar_pendencias": true, "versao": velha}))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert!(e["erro"].as_str().unwrap().contains("mudou depois que você abriu"), "{e}");
    let (s, _) = req(&app, "POST", &format!("{base}/2026-11/revisao"), &socio, Some(json!({"confirmar_pendencias": true, "versao": nova["versao"]}))).await;
    assert_eq!(s, StatusCode::OK);
}
