//! Pedidos pelo WhatsApp de ponta a ponta, com a Cloud API da Meta simulada
//! num servidor local (sem rede). Arquivo próprio: as variáveis de ambiente
//! do WhatsApp valem para o processo todo.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use backend::{Estado, rotas};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

type Recebidos = Arc<Mutex<Vec<Value>>>;

/// Graph API falsa: guarda as mensagens enviadas e serve uma foto.
async fn meta_falsa() -> (String, Recebidos) {
    let recebidos: Recebidos = Arc::default();
    let ouvinte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", ouvinte.local_addr().unwrap());
    let b = base.clone();
    let app = Router::new()
        .route("/{fone}/messages", post(|State(r): State<Recebidos>, axum::Json(v): axum::Json<Value>| async move {
            r.lock().unwrap().push(v);
            axum::Json(json!({"messages": [{"id": "wamid.saida"}]}))
        }))
        .route("/{media}", get(move |Path(m): Path<String>| {
            let b = b.clone();
            async move { axum::Json(json!({"url": format!("{b}/arquivo/{m}"), "mime_type": "image/jpeg", "file_size": 3})) }
        }))
        .route("/arquivo/{m}", get(|| async { vec![0xFFu8, 0xD8, 7] }))
        .with_state(recebidos.clone());
    tokio::spawn(async move { axum::serve(ouvinte, app).await.unwrap() });
    (base, recebidos)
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

async fn bruto(app: &Router, r: Request<Body>) -> (StatusCode, Vec<u8>) {
    let resp = app.clone().oneshot(r).await.unwrap();
    let s = resp.status();
    (s, resp.into_body().collect().await.unwrap().to_bytes().to_vec())
}

fn assinar(corpo: &[u8]) -> String {
    format!("sha256={}", dados::whatsapp::hmac_sha256(b"segredo-do-app", corpo).iter().map(|b| format!("{b:02x}")).collect::<String>())
}

#[tokio::test]
async fn pedido_pelo_whatsapp_de_ponta_a_ponta() {
    let (meta, enviados) = meta_falsa().await;
    // SAFETY: arquivo de teste com um único teste; nenhuma outra thread lê o ambiente agora
    unsafe {
        std::env::set_var("WHATSAPP_TOKEN", "token-falso");
        std::env::set_var("WHATSAPP_PHONE_NUMBER_ID", "123");
        std::env::set_var("WHATSAPP_API_URL", &meta);
        std::env::set_var("WHATSAPP_APP_SECRET", "segredo-do-app");
        std::env::set_var("WHATSAPP_VERIFY_TOKEN", "verifica");
        std::env::set_var("APP_URL", "https://app.exemplo");
    }
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("w.db").display());
    let est = Arc::new(Estado {
        pool: dados::conectar(&url).await.unwrap(),
        pool_leitura: dados::conectar_leitura(&url).await.unwrap(),
        cofre: dados::cofre::Cofre::com_chave(&[9; 32]),
        ia: None,
        armazem: dados::armazem::Armazem::memoria(),
    });
    let app = rotas(est.clone());
    let (_, s) = req(&app, "POST", "/api/configuracao-inicial", None, Some(json!({"escritorio": "Contábil Exemplo", "nome": "Ana", "email": "ana@a.com.br", "senha": "senha-da-ana-123"}))).await;
    let a = s["token"].as_str().unwrap().to_string();
    let (_, demo) = req(&app, "POST", "/api/demo", Some(&a), None).await;
    let c = demo["clientes"][0]["id"].as_i64().unwrap();

    // número da empresa: validado e normalizado
    assert_eq!(req(&app, "PUT", &format!("/api/clientes/{c}/whatsapp"), Some(&a), Some(json!({"whatsapp": "123"}))).await.0, StatusCode::CONFLICT);
    let (_, w) = req(&app, "PUT", &format!("/api/clientes/{c}/whatsapp"), Some(&a), Some(json!({"whatsapp": "(11) 98765-4321"}))).await;
    assert_eq!(w, json!({"whatsapp": "5511987654321", "api_configurada": true}));

    // rascunho → envio: sem acesso de cliente, sai pelo WhatsApp com o valor em aberto e o link
    let (_, r) = req(&app, "GET", &format!("/api/clientes/{c}/pedidos/rascunho"), Some(&a), None).await;
    let (_, p) = req(&app, "POST", &format!("/api/clientes/{c}/pedidos"), Some(&a), Some(json!({"assunto": r["assunto"], "corpo": r["corpo"], "itens": r["itens"]}))).await;
    let pid = p["id"].as_i64().unwrap();
    let (s, p) = req(&app, "POST", &format!("/api/clientes/{c}/pedidos/{pid}/enviar"), Some(&a), None).await;
    assert_eq!((s, p["avisos"].as_i64()), (StatusCode::OK, Some(1)), "{p}");
    let env = dados::whatsapp::EnviadorWhatsapp::do_ambiente().unwrap();
    assert_eq!(dados::avisos::despachar(&est.pool, &env, 10).await.unwrap(), (1, 0));
    let modelo = enviados.lock().unwrap()[0].clone();
    assert_eq!((modelo["to"].as_str(), modelo["template"]["name"].as_str()), (Some("5511987654321"), Some("ledvia_pedido")));
    let texto = modelo["template"]["components"][0]["parameters"][0]["text"].as_str().unwrap().to_string();
    assert!(texto.contains("Contábil Exemplo") && texto.contains("sem explicação") && texto.contains("https://app.exemplo/r/"), "{texto}");
    let token = texto.rsplit("/r/").next().unwrap().to_string();

    // o escritório vê o link, o atalho do WhatsApp e quanto falta
    let (_, lista) = req(&app, "GET", &format!("/api/clientes/{c}/pedidos"), Some(&a), None).await;
    assert_eq!(lista[0]["link"], format!("https://app.exemplo/r/{token}"));
    assert!(lista[0]["whatsapp_url"].as_str().unwrap().starts_with("https://wa.me/5511987654321?text="));
    let faltando = lista[0]["valor"]["faltando"].as_f64().unwrap();
    assert!(faltando > 0.0);

    // página pública: sem login, só com o token; token errado não abre
    let (s, pub0) = req(&app, "GET", &format!("/api/publico/pedidos/{token}"), None, None).await;
    assert_eq!(s, StatusCode::OK, "{pub0}");
    assert_eq!(pub0["escritorio"], "Contábil Exemplo");
    assert!(pub0.get("id").is_none() && pub0.get("cliente_id").is_none(), "não expõe ids");
    assert_eq!(req(&app, "GET", &format!("/api/publico/pedidos/{}", "a".repeat(64)), None, None).await.0, StatusCode::NOT_FOUND);
    // o token do link não abre a API do site
    assert_eq!(req(&app, "GET", "/api/clientes", Some(&token), None).await.0, StatusCode::UNAUTHORIZED);

    // resposta de um item com foto do comprovante (multipart)
    let item = &pub0["itens"][0];
    let f = "xFRONTEIRAx";
    let corpo = format!(
        "--{f}\r\nContent-Disposition: form-data; name=\"tipo\"\r\n\r\n{}\r\n--{f}\r\nContent-Disposition: form-data; name=\"ref_id\"\r\n\r\n{}\r\n--{f}\r\nContent-Disposition: form-data; name=\"texto\"\r\n\r\nAporte do sócio\r\n--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"comprovante.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n\u{1}\u{2}\r\n--{f}--\r\n",
        item["tipo"].as_str().unwrap(),
        item["ref_id"]
    );
    let r = Request::builder()
        .method("POST")
        .uri(format!("/api/publico/pedidos/{token}/respostas"))
        .header("content-type", format!("multipart/form-data; boundary={f}"))
        .body(Body::from(corpo))
        .unwrap();
    let (s, b) = bruto(&app, r).await;
    let pub1: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(s, StatusCode::OK, "{pub1}");
    assert_eq!((pub1["status"].as_str(), pub1["valor"]["itens_respondidos"].as_i64()), (Some("respondido"), Some(1)));
    assert!(pub1["valor"]["faltando"].as_f64().unwrap() < faltando);

    // itens iguais respondidos juntos: só o comprovante, vale para todos (o texto dos demais aponta para o primeiro)
    let tarifas: Vec<i64> = pub1["itens"].as_array().unwrap().iter().filter(|i| i["descricao"].as_str().is_some_and(|d| d.starts_with("TARIFA"))).map(|i| i["ref_id"].as_i64().unwrap()).collect();
    assert!(tarifas.len() > 1);
    let mut corpo = String::new();
    corpo.push_str(&format!("--{f}\r\nContent-Disposition: form-data; name=\"tipo\"\r\n\r\nmovimento\r\n"));
    for t in &tarifas {
        corpo.push_str(&format!("--{f}\r\nContent-Disposition: form-data; name=\"ref_id\"\r\n\r\n{t}\r\n"));
    }
    corpo.push_str(&format!("--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"tarifa.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF\r\n--{f}--\r\n"));
    let r = Request::builder().method("POST").uri(format!("/api/publico/pedidos/{token}/respostas")).header("content-type", format!("multipart/form-data; boundary={f}")).body(Body::from(corpo)).unwrap();
    let (s, b) = bruto(&app, r).await;
    let pub2: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(s, StatusCode::OK, "{pub2}");
    assert_eq!(pub2["valor"]["itens_respondidos"].as_u64().unwrap() as usize, 1 + tarifas.len());
    assert_eq!(pub2["respostas"].as_array().unwrap().iter().filter(|r| r["anexo_nome"] == "tarifa.pdf").count(), 1, "o arquivo fica guardado uma vez");

    // webhook: assinatura obrigatória; a foto e o texto vão para o pedido, e o cliente recebe a confirmação
    let entrega = json!({"object": "whatsapp_business_account", "entry": [{"changes": [{"value": {"messages": [
        {"id": "wamid.F1", "from": "551187654321", "type": "image", "image": {"id": "m9", "caption": "nota da farinha"}}
    ]}}]}]})
    .to_string();
    let webhook = |assinatura: String| {
        Request::builder().method("POST").uri("/api/publico/whatsapp").header("x-hub-signature-256", assinatura).header("content-type", "application/json").body(Body::from(entrega.clone())).unwrap()
    };
    assert_eq!(bruto(&app, webhook("sha256=00".into())).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(bruto(&app, webhook(assinar(entrega.as_bytes()))).await.0, StatusCode::OK);
    let mut lista = Value::Null;
    for _ in 0..50 {
        lista = req(&app, "GET", &format!("/api/clientes/{c}/pedidos"), Some(&a), None).await.1;
        if lista[0]["respostas"].as_array().is_some_and(|r| r.iter().any(|x| x["canal"] == "whatsapp")) && enviados.lock().unwrap().len() >= 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let pelo_zap = lista[0]["respostas"].as_array().unwrap().iter().find(|x| x["canal"] == "whatsapp").cloned().expect("resposta do WhatsApp gravada");
    assert_eq!((pelo_zap["texto"].as_str(), pelo_zap["anexo_tipo"].as_str()), (Some("nota da farinha"), Some("image/jpeg")));
    let confirmacao = enviados.lock().unwrap()[1].clone();
    assert_eq!(confirmacao["type"], "text");
    assert!(confirmacao["text"]["body"].as_str().unwrap().starts_with("Recebido"), "{confirmacao}");
    // a mesma entrega de novo (a Meta reenvia) não duplica
    bruto(&app, webhook(assinar(entrega.as_bytes()))).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let (_, lista) = req(&app, "GET", &format!("/api/clientes/{c}/pedidos"), Some(&a), None).await;
    assert_eq!(lista[0]["respostas"].as_array().unwrap().iter().filter(|x| x["canal"] == "whatsapp").count(), 1);

    // o escritório baixa o anexo
    let rid = pelo_zap["id"].as_i64().unwrap();
    let r = Request::builder().uri(format!("/api/clientes/{c}/pedidos/{pid}/respostas/{rid}/anexo")).header("authorization", format!("Bearer {a}")).body(Body::empty()).unwrap();
    assert_eq!(bruto(&app, r).await, (StatusCode::OK, vec![0xFF, 0xD8, 7]));

    // verificação do endereço do webhook
    let (s, d) = req(&app, "GET", "/api/publico/whatsapp?hub.mode=subscribe&hub.verify_token=verifica&hub.challenge=42", None, None).await;
    assert_eq!((s, d), (StatusCode::OK, json!(42)));
    assert_eq!(req(&app, "GET", "/api/publico/whatsapp?hub.mode=subscribe&hub.verify_token=errado&hub.challenge=42", None, None).await.0, StatusCode::FORBIDDEN);

    // lembrete manual entra na fila; resolvido, o link para de valer
    let (_, l) = req(&app, "POST", &format!("/api/clientes/{c}/pedidos/{pid}/lembrar"), Some(&a), None).await;
    assert_eq!(l["enfileirado"], true, "{l}");
    req(&app, "POST", &format!("/api/clientes/{c}/pedidos/{pid}/resolver"), Some(&a), None).await;
    assert_eq!(req(&app, "GET", &format!("/api/publico/pedidos/{token}"), None, None).await.0, StatusCode::NOT_FOUND);
}
