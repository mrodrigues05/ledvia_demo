//! NF-e: Distribuição de DF-e de interesse (NFeDistribuicaoDFe, NT 2014.002 da NF-e).
//!
//! O pedido é SOAP 1.2, sem assinatura: quem prova a identidade é o certificado na conexão
//! (TLS mútuo). Consulta por último NSU (`distNSU/ultNSU`); a resposta traz até 50 documentos
//! (`docZip`, em gzip + base64), o `ultNSU` desta resposta e o `maxNSU` que existe.
//!
//! Códigos tratados: 137 (nenhum documento: esperar 1 hora), 138 (documentos localizados),
//! 656 (consumo indevido: bloqueio de 1 hora). Os demais viram erro com o texto da SEFAZ.
//! Pontos a confirmar com uma chamada real estão em `docs/piloto/regras-para-validar.md` (L1).

use super::xml::{atributo, elementos, texto};

pub const URL_PRODUCAO: &str = "https://www1.nfe.fazenda.gov.br/NFeDistribuicaoDFe/NFeDistribuicaoDFe.asmx";
pub const URL_HOMOLOGACAO: &str = "https://hom1.nfe.fazenda.gov.br/NFeDistribuicaoDFe/NFeDistribuicaoDFe.asmx";
pub const SOAP_ACTION: &str = "http://www.portalfiscal.inf.br/nfe/wsdl/NFeDistribuicaoDFe/nfeDistDFeInteresse";

/// Envelope do pedido. `tp_amb`: 1 produção, 2 homologação. `uf`: código IBGE do autor.
pub fn envelope(tp_amb: u8, uf: &str, documento: &str, ult_nsu: &str) -> String {
    let doc = if documento.len() == 11 { format!("<CPF>{documento}</CPF>") } else { format!("<CNPJ>{documento}</CNPJ>") };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <soap12:Envelope xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:soap12=\"http://www.w3.org/2003/05/soap-envelope\">\
         <soap12:Body><nfeDistDFeInteresse xmlns=\"http://www.portalfiscal.inf.br/nfe/wsdl/NFeDistribuicaoDFe\"><nfeDadosMsg>\
         <distDFeInt xmlns=\"http://www.portalfiscal.inf.br/nfe\" versao=\"1.01\"><tpAmb>{tp_amb}</tpAmb><cUFAutor>{uf}</cUFAutor>{doc}\
         <distNSU><ultNSU>{:0>15}</ultNSU></distNSU></distDFeInt></nfeDadosMsg></nfeDistDFeInteresse></soap12:Body></soap12:Envelope>",
        ult_nsu
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct Documento {
    pub nsu: String,
    /// Ex.: `procNFe_v4.00.xsd`, `resNFe_v1.01.xsd`, `procEventoNFe_v1.00.xsd`, `resEvento_v1.01.xsd`.
    pub schema: String,
    /// Conteúdo do docZip (base64 de gzip), ainda fechado.
    pub zip: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resposta {
    pub c_stat: String,
    pub x_motivo: String,
    pub ult_nsu: String,
    pub max_nsu: String,
    pub documentos: Vec<Documento>,
}

/// Lê a resposta (o SOAP inteiro ou só o `retDistDFeInt`).
pub fn ler_resposta(corpo: &str) -> Result<Resposta, String> {
    let Some((_, ret)) = elementos(corpo, "retDistDFeInt").into_iter().next() else {
        return Err("a SEFAZ respondeu algo que não é a distribuição de notas".into());
    };
    let documentos = elementos(ret, "docZip")
        .into_iter()
        .map(|(attrs, zip)| Documento { nsu: atributo(attrs, "NSU"), schema: atributo(attrs, "schema"), zip: zip.trim().to_string() })
        .collect();
    Ok(Resposta {
        c_stat: texto(ret, "cStat"),
        x_motivo: texto(ret, "xMotivo"),
        ult_nsu: texto(ret, "ultNSU"),
        max_nsu: texto(ret, "maxNSU"),
        documentos,
    })
}

/// Resumo de NF-e recebida (`resNFe`): o que dá para saber antes da manifestação.
#[derive(Debug, Clone, PartialEq)]
pub struct Resumo {
    pub chave: String,
    pub emitente_doc: String,
    pub emitente_nome: String,
    pub emissao: String,
    pub valor: Option<f64>,
}

pub fn ler_resumo(xml: &str) -> Option<Resumo> {
    let chave = texto(xml, "chNFe");
    if chave.len() != 44 {
        return None;
    }
    let doc = Some(texto(xml, "CNPJ")).filter(|s| !s.is_empty()).unwrap_or_else(|| texto(xml, "CPF"));
    Some(Resumo {
        chave,
        emitente_doc: doc,
        emitente_nome: texto(xml, "xNome"),
        emissao: texto(xml, "dhEmi").chars().take(10).collect(),
        valor: texto(xml, "vNF").parse().ok(),
    })
}

/// NSU como número (vem com zeros à esquerda).
pub fn nsu(s: &str) -> u64 {
    s.trim().parse().unwrap_or(0)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn envelope_tem_o_que_a_nt_pede() {
        let e = envelope(1, "35", "90000001000138", "12");
        assert!(e.contains("<tpAmb>1</tpAmb><cUFAutor>35</cUFAutor><CNPJ>90000001000138</CNPJ>"));
        assert!(e.contains("<ultNSU>000000000000012</ultNSU>"));
        assert!(e.contains("versao=\"1.01\""));
        assert!(envelope(2, "35", "12345678909", "0").contains("<CPF>12345678909</CPF>"));
    }

    #[test]
    fn le_resposta_e_resumo() {
        let r = ler_resposta(
            "<soap:Envelope xmlns:soap=\"x\"><soap:Body><nfeDistDFeInteresseResponse><nfeDistDFeInteresseResult>\
             <retDistDFeInt versao=\"1.01\" xmlns=\"http://www.portalfiscal.inf.br/nfe\"><tpAmb>1</tpAmb><cStat>138</cStat>\
             <xMotivo>Documento(s) localizado(s)</xMotivo><ultNSU>000000000000002</ultNSU><maxNSU>000000000000005</maxNSU>\
             <loteDistDFeInt><docZip NSU=\"000000000000001\" schema=\"resNFe_v1.01.xsd\">AAA</docZip>\
             <docZip NSU=\"000000000000002\" schema=\"procNFe_v4.00.xsd\">BBB</docZip></loteDistDFeInt></retDistDFeInt>\
             </nfeDistDFeInteresseResult></nfeDistDFeInteresseResponse></soap:Body></soap:Envelope>",
        )
        .unwrap();
        assert_eq!((r.c_stat.as_str(), nsu(&r.ult_nsu), nsu(&r.max_nsu)), ("138", 2, 5));
        assert_eq!(r.documentos.len(), 2);
        assert_eq!(r.documentos[1], Documento { nsu: "000000000000002".into(), schema: "procNFe_v4.00.xsd".into(), zip: "BBB".into() });
        assert!(ler_resposta("<html>fora do ar</html>").is_err());
        let res = ler_resumo(
            "<resNFe xmlns=\"http://www.portalfiscal.inf.br/nfe\" versao=\"1.01\"><chNFe>35261190000002000182550010000000071000000010</chNFe>\
             <CNPJ>90000002000182</CNPJ><xNome>Moinho Fict&#237;cio &amp; Cia</xNome><IE>1</IE><dhEmi>2026-11-10T09:00:00-03:00</dhEmi><tpNF>1</tpNF>\
             <vNF>1500.00</vNF><digVal>x</digVal><dhRecbto>2026-11-10T09:00:01-03:00</dhRecbto><nProt>1</nProt><cSitNFe>1</cSitNFe></resNFe>",
        )
        .unwrap();
        assert_eq!(res.emitente_nome, "Moinho Fictício & Cia");
        assert_eq!((res.emissao.as_str(), res.valor), ("2026-11-10", Some(1500.0)));
    }
}
