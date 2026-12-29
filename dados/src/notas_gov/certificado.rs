//! Certificado digital A1 (.pfx) do cliente: abre com a senha, lê titular, CNPJ e validade e
//! guarda só a identidade em PEM (chave privada + cadeia) para a conexão com o governo.
//!
//! No e-CNPJ da ICP-Brasil o titular vem no nome comum como `RAZÃO SOCIAL:CNPJ`; o CNPJ também
//! fica no campo `otherName` 2.16.76.1.3.3 do nome alternativo. Lemos os dois.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chrono::{DateTime, NaiveDate};
use p12_keystore::{KeyStore, Pkcs12ImportPolicy};
use x509_parser::extensions::GeneralName;
use x509_parser::prelude::{FromDer, X509Certificate};

/// OID ICP-Brasil do CNPJ da pessoa jurídica titular do certificado.
const OID_CNPJ: &str = "2.16.76.1.3.3";

#[derive(Debug, Clone, PartialEq)]
pub struct Aberto {
    pub titular: String,
    /// CNPJ (14) ou CPF (11), só dígitos; vazio se o certificado não disser.
    pub documento: String,
    pub valido_ate: NaiveDate,
    /// Chave privada (PKCS#8) e cadeia, em PEM. É o que vai cifrado para o banco.
    pub identidade_pem: String,
}

fn pem(rotulo: &str, der: &[u8]) -> String {
    let b = B64.encode(der);
    let linhas: Vec<&str> = b.as_bytes().chunks(64).map(|c| std::str::from_utf8(c).expect("base64 é ASCII")).collect();
    format!("-----BEGIN {rotulo}-----\n{}\n-----END {rotulo}-----\n", linhas.join("\n"))
}

fn digitos(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

/// Titular e documento a partir do nome comum (`NOME:00000000000000`).
fn do_nome_comum(cn: &str) -> (String, String) {
    match cn.rsplit_once(':') {
        Some((nome, doc)) if matches!(digitos(doc).len(), 11 | 14) && digitos(doc).len() == doc.trim().len() => (nome.trim().to_string(), digitos(doc)),
        _ => (cn.trim().to_string(), String::new()),
    }
}

/// CNPJ do `otherName` ICP-Brasil: o valor é texto dentro de um envelope DER; ficam os dígitos.
fn cnpj_do_nome_alternativo(c: &X509Certificate<'_>) -> Option<String> {
    let san = c.subject_alternative_name().ok().flatten()?;
    san.value.general_names.iter().find_map(|g| match g {
        GeneralName::OtherName(oid, valor) if oid.to_id_string() == OID_CNPJ => {
            let d: String = valor.iter().filter(|b| b.is_ascii_digit()).map(|&b| b as char).collect();
            (d.len() >= 14).then(|| d[d.len() - 14..].to_string())
        }
        _ => None,
    })
}

/// Abre o .pfx. Os erros já vêm na língua do escritório.
pub fn abrir(pfx: &[u8], senha: &str) -> Result<Aberto, String> {
    if pfx.is_empty() {
        return Err("o arquivo do certificado está vazio".into());
    }
    let ks = KeyStore::from_pkcs12(pfx, senha, Pkcs12ImportPolicy::Relaxed).map_err(|e| {
        let t = e.to_string().to_lowercase();
        if t.contains("mac") || t.contains("password") || t.contains("decrypt") {
            "a senha não abre o certificado: confira e envie de novo".to_string()
        } else {
            "o arquivo não é um certificado A1 (.pfx ou .p12) que eu consiga abrir".to_string()
        }
    })?;
    let (_, cadeia) = ks.private_key_chain().ok_or("o arquivo não traz a chave privada: envie o .pfx do certificado A1, com a chave")?;
    let mut lidos = Vec::new();
    for c in cadeia.certs() {
        let (_, x) = X509Certificate::from_der(c.as_der()).map_err(|_| "o certificado dentro do arquivo está corrompido".to_string())?;
        lidos.push((c.as_der(), x));
    }
    // o do titular: o que tem documento no nome comum; senão, o primeiro (folha)
    let cn = |x: &X509Certificate<'_>| x.subject().iter_common_name().next().and_then(|n| n.as_str().ok()).unwrap_or_default().to_string();
    let i = lidos.iter().position(|(_, x)| !do_nome_comum(&cn(x)).1.is_empty()).unwrap_or(0);
    let Some((_, folha)) = lidos.get(i) else { return Err("o arquivo não traz o certificado do titular".into()) };
    let (titular, mut documento) = do_nome_comum(&cn(folha));
    if let Some(c) = cnpj_do_nome_alternativo(folha) {
        documento = c;
    }
    let valido_ate = DateTime::from_timestamp(folha.validity().not_after.timestamp(), 0)
        .map(|d| d.date_naive())
        .ok_or("a validade do certificado não pôde ser lida")?;
    let mut identidade_pem = pem("PRIVATE KEY", cadeia.key().as_der());
    // a folha primeiro, depois o resto da cadeia
    identidade_pem.push_str(&pem("CERTIFICATE", lidos[i].0));
    for (k, (der, _)) in lidos.iter().enumerate() {
        if k != i {
            identidade_pem.push_str(&pem("CERTIFICATE", der));
        }
    }
    Ok(Aberto { titular: if titular.is_empty() { "(sem nome no certificado)".into() } else { titular }, documento, valido_ate, identidade_pem })
}

/// Mesma empresa: matriz e filiais têm a mesma raiz (8 primeiros dígitos); CPF compara inteiro.
pub fn mesma_empresa(a: &str, b: &str) -> bool {
    let (a, b) = (digitos(a), digitos(b));
    if a.len() == 14 && b.len() == 14 { a[..8] == b[..8] } else { !a.is_empty() && a == b }
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;
    use p12_keystore::{Certificate, KeyStoreEntry, PrivateKey, PrivateKeyChain};

    /// Monta um .pfx FICTÍCIO na hora (nunca um arquivo real no repositório).
    pub(crate) fn pfx_ficticio(nome_comum: &str, ate: (i32, u8, u8), senha: &str) -> Vec<u8> {
        let chave = rcgen::KeyPair::generate().unwrap();
        let mut p = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        p.distinguished_name.push(rcgen::DnType::CommonName, nome_comum);
        p.not_before = rcgen::date_time_ymd(2025, 1, 1);
        p.not_after = rcgen::date_time_ymd(ate.0, ate.1, ate.2);
        let cert = p.self_signed(&chave).unwrap();
        let cadeia = PrivateKeyChain::new(
            vec![1u8, 2, 3],
            PrivateKey::from_der(&chave.serialize_der()).unwrap(),
            [Certificate::from_der(cert.der()).unwrap()],
        );
        let mut ks = KeyStore::new();
        ks.add_entry("ficticio", KeyStoreEntry::PrivateKeyChain(cadeia));
        ks.writer(senha).write().unwrap()
    }

    #[test]
    fn abre_e_le_titular_cnpj_e_validade() {
        let pfx = pfx_ficticio("PADARIA FICTICIA LTDA:90000001000138", (2027, 6, 30), "1234");
        let a = abrir(&pfx, "1234").unwrap();
        assert_eq!(a.titular, "PADARIA FICTICIA LTDA");
        assert_eq!(a.documento, "90000001000138");
        assert_eq!(a.valido_ate, NaiveDate::from_ymd_opt(2027, 6, 30).unwrap());
        assert!(a.identidade_pem.starts_with("-----BEGIN PRIVATE KEY-----"));
        assert!(a.identidade_pem.contains("-----BEGIN CERTIFICATE-----"));
    }

    #[test]
    fn senha_errada_e_arquivo_qualquer_dizem_o_que_houve() {
        let pfx = pfx_ficticio("X:90000001000138", (2027, 1, 1), "certa");
        assert!(abrir(&pfx, "errada").unwrap_err().contains("senha"));
        assert!(abrir(b"isto nao e um pfx", "x").unwrap_err().contains("não é um certificado"));
        assert!(abrir(b"", "x").unwrap_err().contains("vazio"));
    }

    #[test]
    fn raiz_do_cnpj() {
        assert!(mesma_empresa("90.000.001/0001-38", "90000001000219"));
        assert!(!mesma_empresa("90000001000138", "90000002000182"));
        assert!(!mesma_empresa("", ""));
    }
}
