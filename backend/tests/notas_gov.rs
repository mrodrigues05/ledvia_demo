//! Notas direto do governo pela API: certificado entra e não sai, busca com respostas gravadas
//! (XML FICTÍCIO), uso registrado na auditoria. Nenhuma chamada real ao governo.

use std::io::Write;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use backend::{Estado, rotas};
use base64::Engine;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const A: &str = "90000001000138";

fn pfx_ficticio(nome_comum: &str, senha: &str) -> Vec<u8> {
    use p12_keystore::{Certificate, KeyStore, KeyStoreEntry, PrivateKey, PrivateKeyChain};
    let chave = rcgen::KeyPair::generate().unwrap();
    let mut p = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    p.distinguished_name.push(rcgen::DnType::CommonName, nome_comum);
    p.not_before = rcgen::date_time_ymd(2025, 1, 1);
    p.not_after = rcgen::date_time_ymd(2099, 12, 31);
    let cert = p.self_signed(&chave).unwrap();
    let cadeia = PrivateKeyChain::new(vec![1u8], PrivateKey::from_der(&chave.serialize_der()).unwrap(), [Certificate::from_der(cert.der()).unwrap()]);
    let mut ks = KeyStore::new();
    ks.add_entry("ficticio", KeyStoreEntry::PrivateKeyChain(cadeia));
    ks.writer(senha).write().unwrap()
}

fn zip(xml: &str) -> String {
    let mut g = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    g.write_all(xml.as_bytes()).unwrap();
    base64::engine::general_purpose::STANDARD.encode(g.finish().unwrap())
}

async fn chamar(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let s = resp.status();
    let b = resp.into_body().collect().await.unwrap().to_bytes();
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn json_req(metodo: &str, uri: &str, corpo: Option<Value>) -> Request<Body> {
    let r = Request::builder().method(metodo).uri(uri);
    match corpo {
        Some(v) => r.header("content-type", "application/json").body(Body::from(v.to_string())).unwrap(),
        None => r.body(Body::empty()).unwrap(),
    }
}

#[tokio::test]
async fn certificado_busca_e_auditoria() {
    let gravado = Arc::new(dados::notas_gov::TransporteGravado::default());
    backend::notas_gov::usar_transporte(gravado.clone());
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("api.db").display());
    let pool = dados::conectar(&url).await.unwrap();
    let pool_leitura = dados::conectar_leitura(&url).await.unwrap();
    let cofre = dados::cofre::Cofre::com_chave(&[9; 32]);
    let est = Arc::new(Estado { pool: pool.clone(), pool_leitura, cofre, ia: None, armazem: dados::armazem::Armazem::memoria() });
    let base = rotas(est);
    let (s, sessao) = chamar(
        &base,
        json_req("POST", "/api/configuracao-inicial", Some(json!({"escritorio": "Escritório Fictício", "nome": "Sócia", "email": "socia@ficticio.test", "senha": "senha-bem-longa"}))),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let token = format!("Bearer {}", sessao["token"].as_str().unwrap());
    let com = |mut r: Request<Body>| {
        r.headers_mut().insert("authorization", token.parse().unwrap());
        r
    };
    let (_, cli) = chamar(&base, com(json_req("POST", "/api/clientes", Some(json!({"nome": "Padaria Fictícia", "cnpj": "90.000.001/0001-38"}))))).await;
    let id = cli["id"].as_i64().unwrap();

    // sem certificado: estado vazio e "Buscar agora" explica o que falta
    let (s, e) = chamar(&base, com(json_req("GET", &format!("/api/clientes/{id}/notas-governo"), None))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(e["certificado"].is_null());
    let (s, e) = chamar(&base, com(json_req("POST", &format!("/api/clientes/{id}/notas-governo/buscar"), None))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(e["erro"].as_str().unwrap().contains("certificado"));

    // envia o .pfx
    let pfx = pfx_ficticio(&format!("PADARIA FICTICIA LTDA:{A}"), "s3nha");
    let f = "fronteiraFicticia";
    let mut corpo = format!("--{f}\r\nContent-Disposition: form-data; name=\"arquivo\"; filename=\"cert.pfx\"\r\nContent-Type: application/x-pkcs12\r\n\r\n").into_bytes();
    corpo.extend_from_slice(&pfx);
    corpo.extend_from_slice(format!("\r\n--{f}\r\nContent-Disposition: form-data; name=\"senha\"\r\n\r\ns3nha\r\n--{f}\r\nContent-Disposition: form-data; name=\"uf\"\r\n\r\nSP\r\n--{f}--\r\n").as_bytes());
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/clientes/{id}/notas-governo/certificado"))
        .header("content-type", format!("multipart/form-data; boundary={f}"))
        .body(Body::from(corpo))
        .unwrap();
    let (s, info) = chamar(&base, com(req)).await;
    assert_eq!(s, StatusCode::OK, "{info}");
    assert_eq!(info["titular"], "PADARIA FICTICIA LTDA");
    assert_eq!(info["documento"], A);
    assert!(!info.to_string().contains("PRIVATE") && !info.to_string().contains("s3nha"));

    // buscar agora: NF-e com uma nota, NFS-e sem nada
    let ch = format!("352611{A}550010000000011000000010");
    let nota = format!(
        "<nfeProc xmlns=\"http://www.portalfiscal.inf.br/nfe\"><NFe><infNFe Id=\"NFe{ch}\"><ide><mod>55</mod><nNF>1</nNF><dhEmi>2026-11-03T10:00:00-03:00</dhEmi><tpNF>1</tpNF></ide>\
         <emit><CNPJ>{A}</CNPJ></emit><dest><CNPJ>90000002000182</CNPJ><xNome>Comprador Fictício</xNome></dest>\
         <det><prod><CFOP>5102</CFOP><vProd>300.00</vProd></prod></det><total><ICMSTot><vNF>300.00</vNF></ICMSTot></total></infNFe></NFe>\
         <protNFe><infProt><chNFe>{ch}</chNFe><cStat>100</cStat></infProt></protNFe></nfeProc>"
    );
    gravado.gravar_nfe(
        200,
        format!(
            "<retDistDFeInt><cStat>138</cStat><xMotivo>ok</xMotivo><ultNSU>000000000000001</ultNSU><maxNSU>000000000000001</maxNSU>\
             <loteDistDFeInt><docZip NSU=\"000000000000001\" schema=\"procNFe_v4.00.xsd\">{}</docZip></loteDistDFeInt></retDistDFeInt>",
            zip(&nota)
        ),
    );
    gravado.gravar_nfse(200, r#"{"StatusProcessamento":"NENHUM_DOCUMENTO_LOCALIZADO"}"#);
    let (s, r) = chamar(&base, com(json_req("POST", &format!("/api/clientes/{id}/notas-governo/buscar"), None))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r[0]["notas_novas"], 1, "{r}");
    assert!(r[1]["erro"].is_null(), "{r}");
    // de novo agora: o governo pede 1 hora
    let (_, r) = chamar(&base, com(json_req("POST", &format!("/api/clientes/{id}/notas-governo/buscar"), None))).await;
    assert!(r[0]["erro"].as_str().unwrap().contains("1 hora"), "{r}");

    let (_, e) = chamar(&base, com(json_req("GET", &format!("/api/clientes/{id}/notas-governo"), None))).await;
    assert_eq!(e["servicos"][0]["ultimo_nsu"], "000000000000001");
    assert_eq!(e["servicos"][0]["notas_total"], 1);

    // auditoria: envio do certificado e cada uso, com quem
    let usos: Vec<(String, String)> = sqlx::query_as("SELECT usuario_email, caminho FROM auditoria WHERE metodo = 'USO' ORDER BY id").fetch_all(&pool).await.unwrap();
    assert_eq!(usos, vec![("socia@ficticio.test".into(), "certificado:nfe".into()), ("socia@ficticio.test".into(), "certificado:nfse".into())]);
    let envio: String = sqlx::query_scalar("SELECT detalhe FROM auditoria WHERE caminho LIKE '%/notas-governo/certificado' AND metodo = 'POST'").fetch_one(&pool).await.unwrap();
    assert!(envio.contains("PADARIA FICTICIA LTDA"));

    // remover
    let (s, _) = chamar(&base, com(json_req("DELETE", &format!("/api/clientes/{id}/notas-governo/certificado"), None))).await;
    assert_eq!(s, StatusCode::OK);
    let (_, e) = chamar(&base, com(json_req("GET", &format!("/api/clientes/{id}/notas-governo"), None))).await;
    assert!(e["certificado"].is_null());
}
