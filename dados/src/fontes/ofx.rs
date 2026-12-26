//! Plugin `ofx`: extrato bancário no padrão OFX (SGML 1.x, com tags sem
//! fechamento, ou XML 2.x). BANKID/BRANCHID/ACCTID → conta bancária;
//! cada STMTTRN → movimento (crédito/débito).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{Entrada, ErroFonte, Extracao, Extrator};
use crate::modelo::{ContaBancaria, Contexto, Movimento, Padronizado, RegistroBruto};
use crate::util::{arred2, decodificar_texto, iso, parse_data, parse_valor, sha256_hex};

pub struct ExtratorOfx;

#[async_trait::async_trait]
impl Extrator for ExtratorOfx {
    async fn extrair(&mut self, entrada: &Entrada) -> Result<Extracao, ErroFonte> {
        let Entrada::Arquivo { bytes, .. } = entrada else {
            return Err(ErroFonte::Entrada("o OFX precisa de um arquivo".into()));
        };
        extrair_ofx(&decodificar_texto(bytes))
    }
}

/// Parser tolerante: percorre as tags na ordem, sem exigir fechamento.
pub fn extrair_ofx(texto: &str) -> Result<Extracao, ErroFonte> {
    let inicio = texto
        .find("<OFX>")
        .or_else(|| texto.find("<ofx>"))
        .ok_or_else(|| ErroFonte::Arquivo("não é um arquivo OFX (tag <OFX> ausente)".into()))?;
    let corpo = &texto[inicio..];

    let mut conta: BTreeMap<String, String> = BTreeMap::new();
    let mut transacoes: Vec<BTreeMap<String, String>> = Vec::new();
    let mut atual: Option<BTreeMap<String, String>> = None;
    let mut em_conta = false;

    for pedaco in corpo.split('<').skip(1) {
        let Some((tag, resto)) = pedaco.split_once('>') else { continue };
        let tag = tag.trim().to_uppercase();
        let valor = resto.trim();
        match tag.as_str() {
            "STMTTRN" => atual = Some(BTreeMap::new()),
            "/STMTTRN" => {
                if let Some(t) = atual.take() {
                    transacoes.push(t);
                }
            }
            "BANKACCTFROM" | "CCACCTFROM" => em_conta = true,
            "/BANKACCTFROM" | "/CCACCTFROM" => em_conta = false,
            t if t.starts_with('/') => {}
            t => {
                if valor.is_empty() {
                    continue;
                }
                if let Some(tr) = atual.as_mut() {
                    tr.insert(t.to_lowercase(), valor.to_string());
                } else if em_conta {
                    conta.insert(t.to_lowercase(), valor.to_string());
                } else if t == "BALAMT" || t == "DTASOF" {
                    conta.entry(format!("saldo_{}", t.to_lowercase())).or_insert_with(|| valor.to_string());
                }
            }
        }
    }
    // OFX SGML às vezes omite </STMTTRN> antes do próximo bloco.
    if let Some(t) = atual.take() {
        transacoes.push(t);
    }
    if transacoes.is_empty() {
        return Err(ErroFonte::Arquivo("nenhuma transação (STMTTRN) encontrada no OFX".into()));
    }

    let id_conta = format!(
        "{}-{}-{}",
        conta.get("bankid").map(String::as_str).unwrap_or("banco"),
        conta.get("branchid").map(String::as_str).unwrap_or(""),
        conta.get("acctid").map(String::as_str).unwrap_or("conta")
    );
    let mut ext = Extracao::default();
    ext.registros.push(RegistroBruto {
        entidade: "conta_ofx".into(),
        id_externo: id_conta.clone(),
        payload: Value::Object(conta.into_iter().map(|(k, v)| (k, Value::String(v))).collect()),
    });
    for t in transacoes {
        let mut payload: serde_json::Map<String, Value> = t.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
        payload.insert("conta".into(), json!(id_conta));
        let payload = Value::Object(payload);
        let fitid = payload.get("fitid").and_then(|v| v.as_str()).map(str::to_string);
        let id = match fitid {
            Some(f) => format!("{id_conta}:{f}"),
            None => {
                ext.avisos.push("transação sem FITID: usando hash do conteúdo como identificador".into());
                format!("{id_conta}:h{}", &sha256_hex(payload.to_string().as_bytes())[..16])
            }
        };
        ext.registros.push(RegistroBruto { entidade: "transacao_ofx".into(), id_externo: id, payload });
    }
    Ok(ext)
}

pub fn normalizar(r: &RegistroBruto, _ctx: &Contexto) -> Result<Vec<Padronizado>, String> {
    let p = &r.payload;
    let s = |k: &str| p.get(k).and_then(|v| v.as_str()).map(str::to_string);
    match r.entidade.as_str() {
        "conta_ofx" => {
            let banco = s("bankid");
            let numero = s("acctid");
            let nome = format!(
                "Banco {} c/c {}",
                banco.as_deref().unwrap_or("?"),
                numero.as_deref().unwrap_or("?")
            );
            Ok(vec![Padronizado::ContaBancaria(ContaBancaria {
                id_externo: r.id_externo.clone(),
                nome,
                banco,
                agencia: s("branchid"),
                numero,
                saldo_inicial: 0.0,
                data_saldo_inicial: None,
            })])
        }
        "transacao_ofx" => {
            let valor_txt = s("trnamt").ok_or("transação sem TRNAMT")?;
            let valor = parse_valor(&valor_txt).ok_or_else(|| format!("TRNAMT inválido '{valor_txt}'"))?;
            let dt = s("dtposted").ok_or("transação sem DTPOSTED")?;
            let data = parse_data(dt.get(..8).unwrap_or(&dt)).ok_or_else(|| format!("DTPOSTED inválido '{dt}'"))?;
            let trntype = s("trntype").unwrap_or_default().to_uppercase();
            let tipo = if valor < 0.0 || (valor == 0.0 && trntype == "DEBIT") { "debito" } else { "credito" };
            let descricao = match (s("memo"), s("name")) {
                (Some(m), Some(n)) if m != n => Some(format!("{n} - {m}")),
                (Some(m), _) => Some(m),
                (None, n) => n,
            };
            Ok(vec![Padronizado::Movimento(Movimento {
                id_externo: r.id_externo.clone(),
                conta_bancaria: s("conta"),
                data: iso(data),
                tipo: tipo.into(),
                valor: arred2(valor.abs()),
                descricao,
                origem: "banco".into(),
            })])
        }
        outra => Err(format!("entidade OFX desconhecida: {outra}")),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_ofx_sgml_de_exemplo() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/exemplos/extrato_exemplo.ofx")).unwrap();
        let ext = extrair_ofx(&decodificar_texto(&bytes)).unwrap();
        assert_eq!(ext.registros[0].entidade, "conta_ofx");
        assert_eq!(ext.registros[0].id_externo, "001-1234-56789-0");
        let movs: Vec<Movimento> = ext.registros[1..]
            .iter()
            .flat_map(|r| normalizar(r, &Contexto::default()).unwrap())
            .filter_map(|p| match p {
                Padronizado::Movimento(m) => Some(m),
                _ => None,
            })
            .collect();
        assert_eq!(movs.len(), 4);
        assert_eq!(movs[0].tipo, "credito");
        assert_eq!(movs[0].valor, 4850.0);
        assert_eq!(movs[0].data, "2026-11-10");
        assert_eq!(movs[1].tipo, "debito");
        assert_eq!(movs[1].valor, 3200.0);
        assert_eq!(movs[0].conta_bancaria.as_deref(), Some("001-1234-56789-0"));
    }

    #[test]
    fn le_ofx_xml() {
        let xml = r#"<?xml version="1.0"?><OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS>
            <BANKACCTFROM><BANKID>341</BANKID><ACCTID>9999</ACCTID></BANKACCTFROM>
            <BANKTRANLIST><STMTTRN><TRNTYPE>DEBIT</TRNTYPE><DTPOSTED>20261103120000[-3:BRT]</DTPOSTED>
            <TRNAMT>-15.90</TRNAMT><FITID>A1</FITID><MEMO>TARIFA</MEMO></STMTTRN></BANKTRANLIST>
            </STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>"#;
        let ext = extrair_ofx(xml).unwrap();
        assert_eq!(ext.registros.len(), 2);
        let p = normalizar(&ext.registros[1], &Contexto::default()).unwrap();
        let Padronizado::Movimento(m) = &p[0] else { panic!() };
        assert_eq!((m.tipo.as_str(), m.valor, m.data.as_str()), ("debito", 15.9, "2026-11-03"));
        assert_eq!(ext.registros[1].id_externo, "341--9999:A1");
    }

    #[test]
    fn rejeita_arquivo_que_nao_e_ofx() {
        assert!(extrair_ofx("data;valor\n").is_err());
    }
}
