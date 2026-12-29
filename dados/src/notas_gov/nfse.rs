//! NFS-e: distribuição do Ambiente de Dados Nacional (ADN) para contribuintes.
//!
//! `GET {base}/DFe/{NSU}` com o certificado na conexão (TLS mútuo) devolve, em JSON, um lote de
//! até 50 documentos a partir do NSU (`LoteDFe`: NSU, ChaveAcesso, TipoDocumento, ArquivoXml em
//! gzip + base64) e o `StatusProcessamento` (DOCUMENTOS_LOCALIZADOS, NENHUM_DOCUMENTO_LOCALIZADO
//! ou REJEICAO, com `Erros`). Só aparecem notas de municípios que mandam a NFS-e ao Ambiente
//! Nacional. Nome dos campos, se o NSU é inclusivo e o intervalo entre consultas: a confirmar
//! com uma chamada real (`docs/piloto/regras-para-validar.md`, L1). Por isso a leitura aceita
//! maiúsculas e minúsculas e o laço para quando o NSU não avança.

use serde_json::Value;

pub const URL_PRODUCAO: &str = "https://adn.nfse.gov.br/contribuintes";
pub const URL_HOMOLOGACAO: &str = "https://adn.producaorestrita.nfse.gov.br/contribuintes";

pub fn url(base: &str, nsu: u64) -> String {
    format!("{}/DFe/{nsu}?lote=true", base.trim_end_matches('/'))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Documento {
    pub nsu: u64,
    pub chave: String,
    /// NFSE | EVENTO
    pub tipo: String,
    pub zip: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resposta {
    /// localizados | nenhum | rejeicao
    pub situacao: &'static str,
    pub documentos: Vec<Documento>,
    pub erros: Vec<String>,
}

/// Campo sem olhar maiúsculas e minúsculas.
fn campo<'a>(v: &'a Value, nome: &str) -> Option<&'a Value> {
    v.as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(nome)).map(|(_, x)| x)
}

fn txt(v: &Value, nome: &str) -> String {
    match campo(v, nome) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// Lê a resposta. `status` é o HTTP: 404 com corpo vazio também é "nenhum documento".
pub fn ler_resposta(status: u16, corpo: &str) -> Result<Resposta, String> {
    let v: Value = match serde_json::from_str(corpo) {
        Ok(v) => v,
        Err(_) if status == 404 || status == 204 => return Ok(Resposta { situacao: "nenhum", documentos: vec![], erros: vec![] }),
        Err(_) => return Err(format!("o Ambiente Nacional da NFS-e respondeu algo que não entendi (HTTP {status})")),
    };
    let erros: Vec<String> = campo(&v, "Erros")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .map(|e| {
                    let (c, d) = (txt(e, "Codigo"), txt(e, "Descricao"));
                    if c.is_empty() { d } else { format!("{d} (código {c})") }
                })
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let documentos: Vec<Documento> = campo(&v, "LoteDFe")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|d| {
                    let zip = txt(d, "ArquivoXml");
                    (!zip.is_empty()).then(|| Documento { nsu: txt(d, "NSU").parse().unwrap_or(0), chave: txt(d, "ChaveAcesso"), tipo: txt(d, "TipoDocumento").to_uppercase(), zip })
                })
                .collect()
        })
        .unwrap_or_default();
    let status_txt = txt(&v, "StatusProcessamento").to_uppercase();
    let situacao = if status_txt.contains("REJEICAO") || (!erros.is_empty() && documentos.is_empty()) {
        "rejeicao"
    } else if documentos.is_empty() {
        "nenhum"
    } else {
        "localizados"
    };
    Ok(Resposta { situacao, documentos, erros })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_lote_nenhum_e_rejeicao() {
        let r = ler_resposta(
            200,
            r#"{"StatusProcessamento":"DOCUMENTOS_LOCALIZADOS","LoteDFe":[{"NSU":7,"ChaveAcesso":"X","TipoDocumento":"NFSE","ArquivoXml":"QQ=="},{"nsu":"8","tipoDocumento":"evento","arquivoXml":"Qg=="}]}"#,
        )
        .unwrap();
        assert_eq!(r.situacao, "localizados");
        assert_eq!((r.documentos[0].nsu, r.documentos[1].nsu, r.documentos[1].tipo.as_str()), (7, 8, "EVENTO"));
        assert_eq!(ler_resposta(200, r#"{"StatusProcessamento":"NENHUM_DOCUMENTO_LOCALIZADO","LoteDFe":[]}"#).unwrap().situacao, "nenhum");
        assert_eq!(ler_resposta(404, "").unwrap().situacao, "nenhum");
        let rej = ler_resposta(400, r#"{"StatusProcessamento":"REJEICAO","Erros":[{"Codigo":"E1","Descricao":"Certificado sem vínculo"}]}"#).unwrap();
        assert_eq!((rej.situacao, rej.erros[0].as_str()), ("rejeicao", "Certificado sem vínculo (código E1)"));
        assert!(ler_resposta(500, "<html>").is_err());
        assert_eq!(url("https://x/contribuintes/", 12), "https://x/contribuintes/DFe/12?lote=true");
    }
}
