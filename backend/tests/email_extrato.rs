//! Extrato por e-mail encaminhado (L5) de ponta a ponta: o provedor de entrada é simulado pelo
//! próprio teste (POST da mensagem crua). Arquivo próprio com um único teste: as variáveis de
//! ambiente da entrada de e-mail valem para o processo todo. Dados fictícios.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use backend::{Estado, rotas};
use base64::Engine;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const SEGREDO: &str = "segredo-de-teste-com-mais-de-24-letras";
const ENTRADA: &str = "/api/publico/email/extrato";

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

/// O que o provedor de entrada faria: POST da mensagem crua com o segredo.
async fn entregar(app: &Router, segredo: Option<&str>, envelope: Option<&str>, mensagem: Vec<u8>) -> (StatusCode, Value) {
    let mut r = Request::builder().method("POST").uri(ENTRADA).header("content-type", "message/rfc822");
    if let Some(s) = segredo {
        r = r.header("x-ledvia-segredo", s);
    }
    if let Some(e) = envelope {
        r = r.header("x-ledvia-destinatario", e);
    }
    let resp = app.clone().oneshot(r.body(Body::from(mensagem)).unwrap()).await.unwrap();
    let s = resp.status();
    let b = resp.into_body().collect().await.unwrap().to_bytes();
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn b64(b: &[u8]) -> String {
    let s = base64::engine::general_purpose::STANDARD.encode(b);
    s.as_bytes().chunks(76).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("\r\n")
}

fn mensagem(de: &str, para: &str, id: &str, autenticacao: &str, anexos: &[(&str, &[u8])]) -> Vec<u8> {
    let mut s = format!(
        "From: {de}\r\nTo: {para}\r\nSubject: Extrato do mês\r\nMessage-ID: <{id}>\r\nAuthentication-Results: mx.exemplo; {autenticacao}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"XYZ\"\r\n\r\n--XYZ\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nSegue o extrato.\r\n"
    );
    for (nome, bytes) in anexos {
        s.push_str(&format!("--XYZ\r\nContent-Type: application/octet-stream; name=\"{nome}\"\r\nContent-Disposition: attachment; filename=\"{nome}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n", b64(bytes)));
    }
    s.push_str("--XYZ--\r\n");
    s.into_bytes()
}

fn exemplo(nome: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../dados/exemplos/{nome}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn situacoes(r: &Value) -> Vec<(String, String)> {
    r["anexos"].as_array().unwrap().iter().map(|a| (a["nome"].as_str().unwrap().to_string(), a["situacao"].as_str().unwrap().to_string())).collect()
}

async fn esperar_importacao(app: &Router, token: &str, id: i64) -> Value {
    for _ in 0..400 {
        let (_, r) = req(app, "GET", &format!("/api/importacoes/{id}"), token, None).await;
        if r["estado"] != "lendo" && r["estado"] != "gravando" {
            return r;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("importação {id} não terminou");
}

#[tokio::test]
async fn extrato_por_email_de_ponta_a_ponta() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("email.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let estado = Arc::new(Estado { pool: pool.clone(), pool_leitura, cofre: dados::cofre::Cofre::com_chave(&[7; 32]), ia: None, armazem: dados::armazem::Armazem::memoria() });
    let app = rotas(estado);
    let (s, r) = req(&app, "POST", "/api/configuracao-inicial", "", Some(json!({"escritorio": "Escritório Fictício", "nome": "Sócia", "email": "socia@teste.com.br", "senha": "senha-bem-longa"}))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let token = r["token"].as_str().unwrap().to_string();
    let (s, c) = req(&app, "POST", "/api/clientes", &token, Some(json!({"nome": "Padaria Pão LTDA"}))).await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    let cliente = c["id"].as_i64().unwrap();
    let base = format!("/api/clientes/{cliente}/email-entrada");

    // sem o segredo no ambiente a entrada fica desligada e a tela diz isso
    let (s, _) = entregar(&app, Some(SEGREDO), None, b"From: a@b\r\n\r\noi".to_vec()).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    let (s, v) = req(&app, "GET", &base, &token, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["ligado"], false);
    assert_eq!(v["endereco"], Value::Null);
    let parte_local = v["parte_local"].as_str().unwrap().to_string();
    assert!(parte_local.starts_with("extrato+") && parte_local.len() == "extrato+".len() + 40, "{parte_local}");

    // SAFETY: arquivo de teste com um único teste; nenhuma outra thread lê o ambiente agora
    unsafe {
        std::env::set_var("EMAIL_ENTRADA_SEGREDO", SEGREDO);
        std::env::set_var("EMAIL_ENTRADA_DOMINIO", "entrada.exemplo");
    }
    let (_, v) = req(&app, "GET", &base, &token, None).await;
    assert_eq!(v["ligado"], true);
    let endereco = v["endereco"].as_str().unwrap().to_string();
    assert_eq!(endereco, format!("{parte_local}@entrada.exemplo"));

    let ofx = exemplo("extrato_exemplo.ofx");
    let csv = exemplo("extrato_baguncado.csv");
    let pdf = b"%PDF-1.4\n1 0 obj<<>>endobj\ntrailer<<>>\n%%EOF".to_vec();
    let zip_disfarcado = b"PK\x03\x04\x14\x00\x00\x00\x08\x00conteudo-qualquer".to_vec();

    // segredo errado ou ausente: nada é lido
    let m = mensagem("socia@teste.com.br", &endereco, "m1@exemplo", "spf=pass", &[("extrato.ofx", &ofx)]);
    assert_eq!(entregar(&app, Some("segredo-errado-mas-bem-comprido-sim"), None, m.clone()).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(entregar(&app, None, None, m.clone()).await.0, StatusCode::UNAUTHORIZED);
    // endereço que não é de cliente nenhum
    let outro = mensagem("socia@teste.com.br", "extrato+0000000000000000000000000000000000000000@entrada.exemplo", "m0@exemplo", "spf=pass", &[("extrato.ofx", &ofx)]);
    assert_eq!(entregar(&app, Some(SEGREDO), None, outro).await.0, StatusCode::NOT_FOUND);

    // remetente conhecido (gente do escritório): cada anexo pelo caminho de sempre; os maliciosos ficam de fora
    let gigante = vec![b'a'; 11 * 1024 * 1024];
    let m = mensagem(
        "Sócia <socia@teste.com.br>",
        "Cliente <outro@exemplo>",
        "m1@exemplo",
        "spf=pass; dkim=pass; dmarc=pass",
        &[("extrato.ofx", &ofx), ("vendas.csv", &csv), ("extrato.pdf", &pdf), ("planilha.csv", &zip_disfarcado), ("../../etc/extrato.ofx", &ofx), ("grande.csv", &gigante), ("nota.exe", b"MZ")],
    );
    // o envelope do provedor diz o destinatário quando o To não é o endereço do cliente
    let (s, r) = entregar(&app, Some(SEGREDO), Some(&endereco), m.clone()).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["situacao"], "importada", "{r}");
    let sit = situacoes(&r);
    assert_eq!(
        sit.iter().map(|(_, s)| s.as_str()).collect::<Vec<_>>(),
        ["importado", "em_revisao", "pendencia", "recusado", "recusado", "recusado", "recusado"],
        "{r}"
    );
    let motivos: Vec<String> = r["anexos"].as_array().unwrap().iter().map(|a| a["motivo"].as_str().unwrap_or("").to_string()).collect();
    assert!(motivos[3].contains(".zip"), "{}", motivos[3]);
    assert!(motivos[5].contains("10 MB"), "{}", motivos[5]);

    // OFX: entrou pelo pipeline
    let (_, v) = req(&app, "GET", &base, &token, None).await;
    let registrada = &v["mensagens"][0];
    let ingestao = registrada["anexos"][0]["ingestao_id"].as_i64().expect("ingestão do OFX");
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ingestoes WHERE id = ? AND cliente_id = ?").bind(ingestao).bind(cliente).fetch_one(&pool).await.unwrap();
    assert_eq!(n, 1);
    // CSV: a mesma leitura de planilha da tela, esperando a revisão do contador
    let importacao = registrada["anexos"][1]["importacao_id"].as_i64().expect("importação do CSV");
    let imp = esperar_importacao(&app, &token, importacao).await;
    assert_eq!(imp["estado"], "revisao", "{imp}");
    // PDF: sem leitor, vira pendência no checklist; nada inventado
    let item = registrada["anexos"][2]["checklist_item_id"].as_i64().expect("pendência do PDF");
    let titulo: String = sqlx::query_scalar("SELECT titulo FROM checklist_itens WHERE id = ?").bind(item).fetch_one(&pool).await.unwrap();
    assert_eq!(titulo, "Extrato em PDF recebido por e-mail, conferir: extrato.pdf");

    // o provedor reenviou a mesma mensagem: não entra de novo
    let (_, r) = entregar(&app, Some(SEGREDO), Some(&endereco), m).await;
    assert_eq!(r["situacao"], "repetida", "{r}");
    // o mesmo OFX noutra mensagem: nada a importar de novo
    let (_, r) = entregar(&app, Some(SEGREDO), None, mensagem("socia@teste.com.br", &endereco, "m2@exemplo", "spf=pass", &[("extrato-de-novo.ofx", &ofx)])).await;
    assert_eq!(situacoes(&r)[0].1, "repetido", "{r}");

    // remetente desconhecido: quarentena, nada importado até o escritório decidir
    let antes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM importacoes").fetch_one(&pool).await.unwrap();
    let (_, r) = entregar(&app, Some(SEGREDO), None, mensagem("Dona da Padaria <dona@padaria.exemplo>", &endereco, "m3@exemplo", "spf=pass", &[("novembro.csv", b"data;descricao;valor\n03/11/2026;Venda balcao;150,00\n")])).await;
    assert_eq!(r["situacao"], "quarentena", "{r}");
    assert_eq!(situacoes(&r)[0].1, "aguardando");
    let quarentena = r["mensagem_id"].as_i64().unwrap();
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM importacoes").fetch_one(&pool).await.unwrap(), antes);
    // aprovada e lembrada: importa pelo mesmo caminho, e o remetente passa a ser conhecido
    let (s, a) = req(&app, "POST", &format!("{base}/mensagens/{quarentena}/aprovar"), &token, Some(json!({"lembrar_remetente": true}))).await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert_eq!(a["situacao"], "aprovada");
    assert_eq!(a["decidida_por"], "socia@teste.com.br");
    assert_eq!(a["anexos"][0]["situacao"], "em_revisao", "{a}");
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM importacoes").fetch_one(&pool).await.unwrap(), antes + 1);
    let (s, _) = req(&app, "POST", &format!("{base}/mensagens/{quarentena}/aprovar"), &token, None).await;
    assert_eq!(s, StatusCode::CONFLICT, "dois cliques não importam duas vezes");
    let (_, v) = req(&app, "GET", &base, &token, None).await;
    assert_eq!(v["remetentes"][0]["email"], "dona@padaria.exemplo", "{v}");
    let (_, r) = entregar(&app, Some(SEGREDO), None, mensagem("dona@padaria.exemplo", &endereco, "m4@exemplo", "spf=pass", &[("dezembro.pdf", &pdf)])).await;
    assert_eq!(r["situacao"], "importada", "{r}");

    // remetente conhecido, mas o provedor marcou falha de DMARC: quarentena; recusada, nada entra
    let (_, r) = entregar(&app, Some(SEGREDO), None, mensagem("dona@padaria.exemplo", &endereco, "m5@exemplo", "spf=pass; dmarc=fail", &[("outro.pdf", b"%PDF-1.7\nfalso")])).await;
    assert_eq!(r["situacao"], "quarentena", "{r}");
    let falsa = r["mensagem_id"].as_i64().unwrap();
    let itens_antes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checklist_itens").fetch_one(&pool).await.unwrap();
    let (s, x) = req(&app, "POST", &format!("{base}/mensagens/{falsa}/recusar"), &token, None).await;
    assert_eq!(s, StatusCode::OK, "{x}");
    assert_eq!(x["situacao"], "recusada");
    assert_eq!(x["anexos"][0]["situacao"], "descartado");
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM checklist_itens").fetch_one(&pool).await.unwrap(), itens_antes);

    // tudo na auditoria: as entregas e as decisões do escritório
    let entregas: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auditoria WHERE metodo = 'EMAIL' AND cliente_id = ?").bind(cliente).fetch_one(&pool).await.unwrap();
    assert_eq!(entregas, 5);
    let detalhes: Vec<String> = sqlx::query_scalar("SELECT COALESCE(detalhe, '') FROM auditoria WHERE caminho LIKE '%/email-entrada/%'").fetch_all(&pool).await.unwrap();
    assert!(detalhes.iter().any(|d| d.contains("aprovado") && d.contains("remetente lembrado")), "{detalhes:?}");
    assert!(detalhes.iter().any(|d| d.contains("recusado")), "{detalhes:?}");
    let recusas: String = sqlx::query_scalar("SELECT detalhe FROM auditoria WHERE metodo = 'EMAIL' ORDER BY id LIMIT 1").fetch_one(&pool).await.unwrap();
    assert!(recusas.contains("../../etc/extrato.ofx: recusado"), "{recusas}");

    // trocar o endereço: o antigo para de receber na hora
    let (s, v) = req(&app, "POST", &format!("{base}/trocar"), &token, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let novo = v["endereco"].as_str().unwrap().to_string();
    assert_ne!(novo, endereco);
    let (s, _) = entregar(&app, Some(SEGREDO), None, mensagem("socia@teste.com.br", &endereco, "m6@exemplo", "spf=pass", &[("x.pdf", &pdf)])).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, r) = entregar(&app, Some(SEGREDO), None, mensagem("socia@teste.com.br", &novo, "m6@exemplo", "spf=pass", &[("x.pdf", &pdf)])).await;
    assert_eq!(r["situacao"], "importada", "{r}");
}
