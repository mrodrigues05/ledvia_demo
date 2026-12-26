//! Contas: convite, recuperar senha, segundo fator e cadastro de escritório.

use std::sync::Arc;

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
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("contas.db").display());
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


async fn ultimo_link(est: &Estado, tipo: &str) -> String {
    let corpo: String = sqlx::query_scalar("SELECT corpo FROM emails_sistema WHERE tipo = ? ORDER BY id DESC LIMIT 1")
        .bind(tipo)
        .fetch_one(&est.pool)
        .await
        .unwrap();
    let i = corpo.find("token=").expect("link no e-mail") + 6;
    corpo[i..i + 64].to_string()
}

fn codigo(segredo: &str, deslocamento: i64) -> String {
    let passo = chrono::Utc::now().timestamp() / 30 + deslocamento;
    format!("{:06}", backend::totp::codigo(&backend::totp::de_base32(segredo).unwrap(), passo as u64, 6))
}

/// Um teste só neste binário: ele mexe em variáveis de ambiente.
#[tokio::test]
async fn convite_senha_segundo_fator_e_cadastro() {
    let (est, _d) = estado(None).await;
    let app = rotas(est.clone());
    let ana = configurar(&app).await;

    // ---- convite: sem senha, vira e-mail com link de uso único
    let (s, v) = req(&app, "POST", "/api/usuarios", Some(&ana), Some(json!({"nome": "Caio", "email": "caio@a.com.br", "papel": "analista"}))).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["convite_pendente"], true);
    let caio_id = v["id"].as_i64().unwrap();
    let (s, _) = req(&app, "POST", "/api/login", None, Some(json!({"email": "caio@a.com.br", "senha": "!convite"}))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "convidado não entra antes de definir a senha");
    let primeiro = ultimo_link(&est, "convite").await;
    assert_eq!(req(&app, "POST", &format!("/api/usuarios/{caio_id}/convite"), Some(&ana), None).await.0, StatusCode::ACCEPTED);
    let convite = ultimo_link(&est, "convite").await;
    assert_eq!(req(&app, "GET", &format!("/api/senha/token?token={primeiro}"), None, None).await.0, StatusCode::GONE, "reenvio invalida o link antigo");
    let (s, v) = req(&app, "GET", &format!("/api/senha/token?token={convite}"), None, None).await;
    assert_eq!((s, v["finalidade"].as_str(), v["nome"].as_str()), (StatusCode::OK, Some("convite"), Some("Caio")));
    assert_eq!(req(&app, "POST", "/api/senha/redefinir", None, Some(json!({"token": convite, "senha": "curta"}))).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(req(&app, "POST", "/api/senha/redefinir", None, Some(json!({"token": convite, "senha": "senha-do-caio-123"}))).await.0, StatusCode::OK);
    assert_eq!(req(&app, "POST", "/api/senha/redefinir", None, Some(json!({"token": convite, "senha": "outra-senha-123"}))).await.0, StatusCode::GONE, "uso único");
    let (s, v) = req(&app, "POST", "/api/login", None, Some(json!({"email": "caio@a.com.br", "senha": "senha-do-caio-123"}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let caio = v["token"].as_str().unwrap().to_string();
    assert_eq!(req(&app, "POST", &format!("/api/usuarios/{caio_id}/convite"), Some(&ana), None).await.0, StatusCode::CONFLICT);

    // ---- esqueci a senha: resposta igual para e-mail que existe e que não existe
    let (s1, v1) = req(&app, "POST", "/api/senha/esqueci", None, Some(json!({"email": "caio@a.com.br"}))).await;
    let (s2, v2) = req(&app, "POST", "/api/senha/esqueci", None, Some(json!({"email": "ninguem@x.com"}))).await;
    assert_eq!((s1, &v1), (s2, &v2));
    assert_eq!(s1, StatusCode::ACCEPTED);
    let link = ultimo_link(&est, "redefinir_senha").await;
    assert_eq!(req(&app, "POST", "/api/senha/redefinir", None, Some(json!({"token": link, "senha": "nova-senha-do-caio"}))).await.0, StatusCode::OK);
    assert_eq!(req(&app, "GET", "/api/eu", Some(&caio), None).await.0, StatusCode::UNAUTHORIZED, "redefinir encerra as sessões");
    assert_eq!(req(&app, "POST", "/api/login", None, Some(json!({"email": "caio@a.com.br", "senha": "nova-senha-do-caio"}))).await.0, StatusCode::OK);
    for _ in 0..5 {
        req(&app, "POST", "/api/senha/esqueci", None, Some(json!({"email": "caio@a.com.br"}))).await;
    }
    let pedidos: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tokens_conta t JOIN usuarios u ON u.id = t.usuario_id WHERE u.email = 'caio@a.com.br' AND t.finalidade = 'redefinir' AND t.criado_em > datetime('now', '-1 hour')")
        .fetch_one(&est.pool).await.unwrap();
    assert_eq!(pedidos, 3, "no máximo 3 pedidos por hora");

    // ---- segundo fator
    let (s, v) = req(&app, "POST", "/api/2fa/iniciar", Some(&ana), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let segredo = v["segredo"].as_str().unwrap().to_string();
    assert!(v["uri"].as_str().unwrap().starts_with("otpauth://totp/Ledvia:"));
    let guardado: String = sqlx::query_scalar("SELECT totp_segredo FROM usuarios WHERE email = 'ana@a.com.br'").fetch_one(&est.pool).await.unwrap();
    assert!(!guardado.contains(&segredo), "segredo guardado cifrado");
    assert_eq!(req(&app, "POST", "/api/2fa/ativar", Some(&ana), Some(json!({"codigo": "000000"}))).await.0, StatusCode::BAD_REQUEST);
    // guardado: recalcular depois daria outro código se os 30 segundos virassem no meio do teste
    let usado = codigo(&segredo, 0);
    let (s, v) = req(&app, "POST", "/api/2fa/ativar", Some(&ana), Some(json!({"codigo": usado}))).await;
    assert_eq!(s, StatusCode::OK);
    let recuperacao: Vec<String> = v["codigos"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect();
    assert_eq!(recuperacao.len(), 10);
    let guardados: Vec<String> = sqlx::query_scalar("SELECT c.hash FROM codigos_recuperacao c JOIN usuarios u ON u.id = c.usuario_id WHERE u.email = 'ana@a.com.br'").fetch_all(&est.pool).await.unwrap();
    assert_eq!(guardados.len(), 10);
    assert!(guardados.iter().all(|h| !recuperacao.iter().any(|c| h.contains(&c.replace('-', "")))), "só o hash fica no banco");
    let (s, v) = req(&app, "POST", "/api/login", None, Some(json!({"email": "ana@a.com.br", "senha": "senha-da-ana-123"}))).await;
    assert_eq!((s, v["segundo_fator"].as_bool()), (StatusCode::UNAUTHORIZED, Some(true)), "pede o código");
    let (s, _) = req(&app, "POST", "/api/login", None, Some(json!({"email": "ana@a.com.br", "senha": "senha-da-ana-123", "codigo": usado}))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "o código usado para ativar não vale de novo");
    let (s, v) = req(&app, "POST", "/api/login", None, Some(json!({"email": "ana@a.com.br", "senha": "senha-da-ana-123", "codigo": codigo(&segredo, 1)}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["usuario"]["segundo_fator"], true);
    assert_eq!(req(&app, "POST", "/api/2fa/desativar", Some(&ana), Some(json!({"codigo": codigo(&segredo, 1), "senha": "errada-errada"}))).await.0, StatusCode::UNAUTHORIZED);

    // ---- sem o celular: códigos de recuperação
    let login_com = |c: String| json!({"email": "ana@a.com.br", "senha": "senha-da-ana-123", "codigo": c});
    let digitado = format!(" {} ", recuperacao[0].to_uppercase().replace('-', " "));
    let (s, v) = req(&app, "POST", "/api/login", None, Some(login_com(digitado))).await;
    assert_eq!(s, StatusCode::OK, "código de recuperação entra no lugar do aplicativo: {v}");
    let ana = v["token"].as_str().unwrap().to_string();
    let (s, v) = req(&app, "POST", "/api/login", None, Some(login_com(recuperacao[0].clone()))).await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNAUTHORIZED, Some("código de recuperação inválido ou já usado")), "uso único");
    let aviso: String = sqlx::query_scalar("SELECT corpo FROM emails_sistema WHERE destino = 'ana@a.com.br' AND assunto = 'Código de recuperação usado' ORDER BY id DESC").fetch_one(&est.pool).await.unwrap();
    assert!(aviso.contains("Restam 9"), "{aviso}");
    assert_eq!(req(&app, "GET", "/api/2fa/codigos", Some(&ana), None).await.1["restantes"], 9);
    // códigos novos: senha + um código; os antigos deixam de valer
    assert_eq!(req(&app, "POST", "/api/2fa/codigos", Some(&ana), Some(json!({"senha": "errada-errada", "codigo": recuperacao[1]}))).await.0, StatusCode::UNAUTHORIZED);
    let (s, v) = req(&app, "POST", "/api/2fa/codigos", Some(&ana), Some(json!({"senha": "senha-da-ana-123", "codigo": recuperacao[1]}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let novos: Vec<String> = v["codigos"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect();
    assert_eq!(req(&app, "POST", "/api/login", None, Some(login_com(recuperacao[2].clone()))).await.0, StatusCode::UNAUTHORIZED, "antigo não vale");
    // trocar de aparelho sem o celular antigo: desativa com um código de recuperação
    assert_eq!(req(&app, "POST", "/api/2fa/desativar", Some(&ana), Some(json!({"senha": "senha-da-ana-123", "codigo": novos[0]}))).await.0, StatusCode::NO_CONTENT);
    assert_eq!(req(&app, "GET", "/api/eu", Some(&ana), None).await.1["segundo_fator"], false);
    assert_eq!(req(&app, "GET", "/api/2fa/codigos", Some(&ana), None).await.1["restantes"], 0, "códigos saem junto");

    // ---- exigência de segundo fator para o sócio
    let hash = backend::acesso::hash_senha("senha-do-davi-123").unwrap();
    let esc: i64 = sqlx::query_scalar("SELECT escritorio_id FROM usuarios WHERE email = 'ana@a.com.br'").fetch_one(&est.pool).await.unwrap();
    sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, 'Davi', 'davi@a.com.br', ?, 'socio')")
        .bind(esc).bind(hash).execute(&est.pool).await.unwrap();
    let (_, v) = req(&app, "POST", "/api/login", None, Some(json!({"email": "davi@a.com.br", "senha": "senha-do-davi-123"}))).await;
    let davi = v["token"].as_str().unwrap().to_string();
    assert_eq!(req(&app, "GET", "/api/clientes", Some(&davi), None).await.0, StatusCode::OK);
    unsafe { std::env::set_var("EXIGIR_2FA_SOCIO", "1") };
    let (s, v) = req(&app, "GET", "/api/clientes", Some(&davi), None).await;
    assert_eq!((s, v["exige_segundo_fator"].as_bool()), (StatusCode::FORBIDDEN, Some(true)));
    assert_eq!(req(&app, "GET", "/api/eu", Some(&davi), None).await.0, StatusCode::OK);
    let (_, v) = req(&app, "POST", "/api/2fa/iniciar", Some(&davi), None).await;
    let segredo_davi = v["segredo"].as_str().unwrap().to_string();
    unsafe { std::env::remove_var("EXIGIR_2FA_SOCIO") };
    assert_eq!(req(&app, "POST", "/api/2fa/ativar", Some(&davi), Some(json!({"codigo": codigo(&segredo_davi, 0)}))).await.0, StatusCode::OK);

    // ---- o sócio zera o segundo fator de quem perdeu celular e códigos
    let davi_id: i64 = sqlx::query_scalar("SELECT id FROM usuarios WHERE email = 'davi@a.com.br'").fetch_one(&est.pool).await.unwrap();
    let ana_id: i64 = sqlx::query_scalar("SELECT id FROM usuarios WHERE email = 'ana@a.com.br'").fetch_one(&est.pool).await.unwrap();
    assert_eq!(req(&app, "DELETE", &format!("/api/usuarios/{ana_id}/2fa"), Some(&ana), None).await.0, StatusCode::BAD_REQUEST, "o próprio, não");
    assert_eq!(req(&app, "DELETE", &format!("/api/usuarios/{davi_id}/2fa"), Some(&ana), None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(req(&app, "GET", "/api/eu", Some(&davi), None).await.0, StatusCode::UNAUTHORIZED, "sai de todas as sessões");
    let (s, v) = req(&app, "POST", "/api/login", None, Some(json!({"email": "davi@a.com.br", "senha": "senha-do-davi-123"}))).await;
    assert_eq!((s, v["usuario"]["segundo_fator"].as_bool()), (StatusCode::OK, Some(false)), "entra só com a senha e configura de novo");
    let aviso: String = sqlx::query_scalar("SELECT corpo FROM emails_sistema WHERE destino = 'davi@a.com.br' AND assunto = 'Segundo fator zerado'").fetch_one(&est.pool).await.unwrap();
    assert!(aviso.contains("Ana zerou o segundo fator"), "{aviso}");

    // ---- cadastro de escritório: fechado por padrão
    let novo = json!({"escritorio": "Escritório Novo", "nome": "Eva", "email": "eva@novo.com.br", "senha": "senha-da-eva-123"});
    assert_eq!(req(&app, "POST", "/api/cadastro", None, Some(novo.clone())).await.0, StatusCode::FORBIDDEN);
    unsafe { std::env::set_var("CADASTRO_ABERTO", "1") };
    let (s, v) = req(&app, "POST", "/api/cadastro", None, Some(novo.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let eva = v["token"].as_str().unwrap().to_string();
    assert_eq!(v["usuario"]["papel"], "socio");
    assert_ne!(v["usuario"]["escritorio_id"].as_i64(), Some(esc));
    assert_eq!(req(&app, "POST", "/api/cadastro", None, Some(novo)).await.0, StatusCode::CONFLICT);
    let (_, v) = req(&app, "GET", "/api/usuarios", Some(&eva), None).await;
    assert_eq!(v.as_array().unwrap().len(), 1, "escritório novo só vê a própria equipe");
    unsafe { std::env::remove_var("CADASTRO_ABERTO") };
}
