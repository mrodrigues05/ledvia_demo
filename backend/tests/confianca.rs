//! O sistema só afirma o que é verdade: "enviado" só depois de sair, conferência que não
//! esconde o repetido nem o extrato que chegou depois, e o cliente vê só o dele.
//! Sem rede e sem enviador de e-mail ou WhatsApp ligado.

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
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("c.db").display());
    let est = Arc::new(Estado {
        pool: dados::conectar(&url).await.unwrap(),
        pool_leitura: dados::conectar_leitura(&url).await.unwrap(),
        cofre: dados::cofre::Cofre::com_chave(&[9; 32]),
        ia: None,
        armazem: dados::armazem::Armazem::memoria(),
    });
    (est, dir)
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

async fn enviar_arquivo(app: &Router, token: &str, cliente: i64, nome: &str, bytes: &[u8]) -> Value {
    let f = "XYZfronteira";
    let mut corpo = format!("--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"{nome}\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
    corpo.extend_from_slice(bytes);
    corpo.extend_from_slice(format!("\r\n--{f}--\r\n").as_bytes());
    let r = Request::builder()
        .method("POST")
        .uri(format!("/api/clientes/{cliente}/arquivos"))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", format!("multipart/form-data; boundary={f}"))
        .body(Body::from(corpo))
        .unwrap();
    let resp = app.clone().oneshot(r).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

/// Nenhum enviador de e-mail no ambiente deste processo (todos os testes daqui removem o mesmo).
fn sem_enviador() {
    // SAFETY: os testes deste arquivo só removem estas variáveis; nenhum as define
    unsafe {
        for v in ["RESEND_API_KEY", "EMAIL_WEBHOOK_URL", "EMAIL_DIR", "WHATSAPP_TOKEN", "WHATSAPP_PHONE_NUMBER_ID"] {
            std::env::remove_var(v);
        }
    }
}

async fn socia(app: &Router) -> String {
    let (_, s) = req(app, "POST", "/api/configuracao-inicial", None, Some(json!({"escritorio": "Contábil Teste", "nome": "Ana", "email": "ana@teste.example", "senha": "senha-da-ana-123"}))).await;
    s["token"].as_str().unwrap().to_string()
}

/// Enviador de teste: tudo sai.
struct Sai;
impl dados::avisos::Enviador for Sai {
    fn canal(&self) -> &'static str {
        "email"
    }
    async fn enviar(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
}

#[tokio::test]
async fn sem_enviador_nada_aparece_como_enviado() {
    sem_enviador();
    let (est, _d) = estado().await;
    let app = rotas(est.clone());
    let a = socia(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let c = demo["clientes"][0]["id"].as_i64().unwrap();

    // convite sem enviador: fica na fila, e a equipe vê "pendente", não "enviado"
    let (s, _) = req(&app, "POST", "/api/usuarios", Some(&a), Some(json!({"nome": "Rui", "email": "rui@teste.example", "papel": "cliente", "cliente_id": c}))).await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, equipe) = req(&app, "GET", "/api/usuarios", Some(&a), None).await;
    let rui = equipe.as_array().unwrap().iter().find(|m| m["nome"] == "Rui").unwrap();
    assert_eq!((rui["convite_pendente"].as_bool(), rui["convite_envio"].as_str()), (Some(true), Some("pendente")));
    let (_, envios) = req(&app, "GET", "/api/envios", Some(&a), None).await;
    assert_eq!(envios["email_ligado"], false);
    let fila = envios["fila"].as_array().unwrap();
    assert!(fila.iter().any(|m| m["tipo"] == "convite" && m["destino"] == "rui@teste.example"), "{envios}");
    assert!(fila.iter().all(|m| m.get("corpo").is_none()), "a fila não mostra o link do convite");

    // pedido aprovado com uma pergunta a mais: na fila, não "enviado"; a pergunta vai no WhatsApp e no link
    let (_, r) = req(&app, "GET", &format!("/api/clientes/{c}/pedidos/rascunho"), Some(&a), None).await;
    let corpo = format!("{}\n\nA conta de luz veio R$ 7.640,90. Está certo?", r["corpo"].as_str().unwrap());
    let (_, p) = req(&app, "POST", &format!("/api/clientes/{c}/pedidos"), Some(&a), Some(json!({"assunto": r["assunto"], "corpo": corpo, "itens": r["itens"]}))).await;
    let pid = p["id"].as_i64().unwrap();
    let (s, _) = req(&app, "POST", &format!("/api/clientes/{c}/pedidos/{pid}/enviar"), Some(&a), None).await;
    assert_eq!(s, StatusCode::OK);
    let (_, lista) = req(&app, "GET", &format!("/api/clientes/{c}/pedidos"), Some(&a), None).await;
    let p = &lista[0];
    assert_eq!((p["entrega"]["enviadas"].as_i64(), p["entrega"]["pendentes"].as_i64()), (Some(0), Some(1)), "{p}");
    assert_eq!(p["recado"], "A conta de luz veio R$ 7.640,90. Está certo?");
    assert!(p["whatsapp_url"].as_str().unwrap().contains("7.640%2C90"), "{}", p["whatsapp_url"]);
    let token = p["link"].as_str().unwrap().rsplit("/r/").next().unwrap().to_string();
    let (_, publico) = req(&app, "GET", &format!("/api/publico/pedidos/{token}"), None, None).await;
    assert_eq!(publico["recado"], "A conta de luz veio R$ 7.640,90. Está certo?");

    // quando sai de fato, aí sim é enviado
    assert_eq!(dados::avisos::despachar(&est.pool, &Sai, 10).await.unwrap().0, 1);
    let (_, lista) = req(&app, "GET", &format!("/api/clientes/{c}/pedidos"), Some(&a), None).await;
    assert_eq!(lista[0]["entrega"]["enviadas"].as_i64(), Some(1));
    assert!(lista[0]["entrega"]["primeira_em"].is_string());

    // resposta pelo portal (um texto para o pedido todo) conta como respondida, como pelo link
    let itens = lista[0]["valor"]["itens"].as_i64().unwrap();
    assert!(itens > 0);
    dados::pedidos::responder(&est.pool, c, pid, "Foi o conserto da vitrine.").await.unwrap();
    let (_, lista) = req(&app, "GET", &format!("/api/clientes/{c}/pedidos"), Some(&a), None).await;
    assert_eq!((lista[0]["valor"]["itens_respondidos"].as_i64(), lista[0]["valor"]["itens_faltando"].as_i64()), (Some(itens), Some(0)));
}

#[tokio::test]
async fn aprovacao_diz_que_nao_ha_enviador() {
    sem_enviador();
    let (est, _d) = estado().await;
    let app = rotas(est);
    let a = socia(&app).await;
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let c = demo["clientes"][0]["id"].as_i64().unwrap();
    req(&app, "POST", "/api/usuarios", Some(&a), Some(json!({"nome": "Rui", "email": "rui@teste.example", "senha": "senha-do-rui-123", "papel": "cliente", "cliente_id": c}))).await;
    let (s, _) = req(&app, "POST", &format!("/api/clientes/{c}/fechamentos"), Some(&a), Some(json!({"competencia": "2026-10"}))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, f) = req(&app, "POST", &format!("/api/clientes/{c}/fechamentos/2026-10/revisao"), Some(&a), Some(json!({"confirmar_pendencias": true}))).await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert_eq!((f["avisos_enfileirados"].as_i64(), f["email_ligado"].as_bool()), (Some(1), Some(false)));
}

const CSV: &str = "Data;Descrição;Valor;Tipo;Categoria
03/11/2026;Venda balcão;4.850,00;Receita;Vendas
05/11/2026;Conserto do forno NF 482;1.180,00;Despesa;Manutenção
05/11/2026;Conserto do forno NF 482;1.180,00;Despesa;Manutenção
10/11/2026;Aluguel;3.200,00;Despesa;Aluguel
";

#[tokio::test]
async fn repetido_na_mesma_planilha_aparece_para_decidir() {
    sem_enviador();
    let (est, _d) = estado().await;
    let app = rotas(est);
    let a = socia(&app).await;
    let (_, cli) = req(&app, "POST", "/api/clientes", Some(&a), Some(json!({"nome": "Padaria Teste", "cnpj": "11.222.333/0001-81"}))).await;
    let c = cli["id"].as_i64().unwrap();
    let ing = enviar_arquivo(&app, &a, c, "caixa.csv", CSV.as_bytes()).await;
    assert_eq!(ing["status"], "sucesso", "{ing}");

    let (_, d) = req(&app, "GET", &format!("/api/clientes/{c}/duplicidades"), Some(&a), None).await;
    let pares = d["pares"].as_array().unwrap();
    assert_eq!(pares.len(), 1, "{d}");
    assert_eq!((pares[0]["mesma_fonte"].as_bool(), pares[0]["a"]["valor"].as_f64()), (Some(true), Some(1180.0)));

    // a conferência não diz "tudo confere" e o checklist do mês não dá o item por feito
    let (_, conf) = req(&app, "GET", &format!("/api/clientes/{c}/conferencia"), Some(&a), None).await;
    assert!(conf["achados"].as_array().unwrap().iter().any(|x| x["regra"] == "lancamentos_repetidos"), "{conf}");
    let (_, p) = req(&app, "GET", &format!("/api/clientes/{c}/fechamentos/2026-11/pendencias"), Some(&a), None).await;
    assert!(p.to_string().contains("dobro") || p.to_string().contains("par suspeito"), "{p}");

    // decidido, some da lista e da conferência
    let (ia, ib) = (pares[0]["a"]["id"].as_i64().unwrap(), pares[0]["b"]["id"].as_i64().unwrap());
    let (s, _) = req(&app, "POST", &format!("/api/clientes/{c}/duplicidades"), Some(&a), Some(json!({"acao": "ignorar", "ignorar": ib, "manter": ia}))).await;
    assert!(s.is_success(), "{s}");
    let (_, d) = req(&app, "GET", &format!("/api/clientes/{c}/duplicidades"), Some(&a), None).await;
    assert_eq!(d["pares"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn extrato_depois_do_rascunho_pede_para_gerar_de_novo() {
    sem_enviador();
    let (est, _d) = estado().await;
    let app = rotas(est);
    let a = socia(&app).await;
    let (_, cli) = req(&app, "POST", "/api/clientes", Some(&a), Some(json!({"nome": "Padaria Teste", "cnpj": "11.222.333/0001-81"}))).await;
    let c = cli["id"].as_i64().unwrap();
    enviar_arquivo(&app, &a, c, "caixa.csv", CSV.replace("05/11/2026;Conserto do forno NF 482;1.180,00;Despesa;Manutenção\n", "").as_bytes()).await;
    let (s, _) = req(&app, "POST", &format!("/api/clientes/{c}/fechamentos"), Some(&a), Some(json!({"competencia": "2026-11"}))).await;
    assert_eq!(s, StatusCode::OK);
    let (_, l) = req(&app, "GET", &format!("/api/clientes/{c}/fechamentos"), Some(&a), None).await;
    assert_eq!(l[0]["desatualizado"], false);

    let ofx = "<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS><BANKACCTFROM><BANKID>341</BANKID><ACCTID>777</ACCTID></BANKACCTFROM>
        <BANKTRANLIST><STMTTRN><TRNTYPE>OTHER</TRNTYPE><DTPOSTED>20261127120000</DTPOSTED><TRNAMT>-890.00</TRNAMT><FITID>1</FITID><MEMO>PIX ENVIADO M SOUZA</MEMO></STMTTRN></BANKTRANLIST>
        <LEDGERBAL><BALAMT>-890.00</BALAMT><DTASOF>20261130</DTASOF></LEDGERBAL></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>";
    let ing = enviar_arquivo(&app, &a, c, "extrato.ofx", ofx.as_bytes()).await;
    assert_eq!(ing["status"], "sucesso", "{ing}");
    let (_, l) = req(&app, "GET", &format!("/api/clientes/{c}/fechamentos"), Some(&a), None).await;
    assert_eq!(l[0]["desatualizado"], true, "o extrato novo deixou as conferências do rascunho velhas");
}

#[tokio::test]
async fn acesso_de_cliente_so_ve_a_propria_empresa() {
    sem_enviador();
    let (est, _d) = estado().await;
    let app = rotas(est);
    let a = socia(&app).await;
    let (_, padaria) = req(&app, "POST", "/api/clientes", Some(&a), Some(json!({"nome": "Padaria Teste", "cnpj": "11.222.333/0001-81"}))).await;
    let (_, mercearia) = req(&app, "POST", "/api/clientes", Some(&a), Some(json!({"nome": "Mercearia Teste", "cnpj": "11.444.777/0001-61"}))).await;
    let (p, m) = (padaria["id"].as_i64().unwrap(), mercearia["id"].as_i64().unwrap());

    // sem empresa, o servidor recusa: nunca escolhe uma por conta própria
    let (s, _) = req(&app, "POST", "/api/usuarios", Some(&a), Some(json!({"nome": "Célia", "email": "celia@teste.example", "senha": "senha-da-celia-1", "papel": "cliente"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = req(&app, "POST", "/api/usuarios", Some(&a), Some(json!({"nome": "Célia", "email": "celia@teste.example", "senha": "senha-da-celia-1", "papel": "cliente", "cliente_id": p}))).await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, sessao) = req(&app, "POST", "/api/login", None, Some(json!({"email": "celia@teste.example", "senha": "senha-da-celia-1"}))).await;
    let c = sessao["token"].as_str().unwrap().to_string();

    let (_, lista) = req(&app, "GET", "/api/clientes", Some(&c), None).await;
    let ids: Vec<i64> = lista.as_array().unwrap().iter().map(|x| x["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, vec![p]);
    for uri in [format!("/api/clientes/{m}/fechamentos"), format!("/api/clientes/{m}/resumo"), format!("/api/clientes/{m}/pedidos")] {
        let (s, _) = req(&app, "GET", &uri, Some(&c), None).await;
        assert!(s == StatusCode::FORBIDDEN || s == StatusCode::NOT_FOUND, "{uri}: {s}");
    }
    let (s, _) = req(&app, "GET", &format!("/api/clientes/{p}/fechamentos"), Some(&c), None).await;
    assert_eq!(s, StatusCode::OK);
}
