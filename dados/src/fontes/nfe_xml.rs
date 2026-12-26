//! Plugin `nfe_xml`: XML de NF-e (modelo 55/65), avulso (`nfeProc`/`NFe`) ou
//! um lote com várias notas no mesmo arquivo.
//!
//! Tipo da nota: "saida" se o CNPJ do emitente é o do cliente, senão
//! "entrada". A outra parte vira contraparte.

use std::collections::BTreeMap;

use quick_xml::Reader;
use quick_xml::events::Event;
use serde_json::{Value, json};

use super::{Entrada, ErroFonte, Extracao, Extrator};
use crate::modelo::{Contexto, Contraparte, NotaFiscal, Padronizado, RegistroBruto};
use crate::util::{arred2, chave_fiscal, decodificar_texto, doc_fiscal, iso, parse_data, parse_valor};

pub struct ExtratorNfe;

#[async_trait::async_trait]
impl Extrator for ExtratorNfe {
    async fn extrair(&mut self, entrada: &Entrada) -> Result<Extracao, ErroFonte> {
        let Entrada::Arquivo { nome, bytes } = entrada else {
            return Err(ErroFonte::Entrada("a NF-e precisa de um arquivo XML".into()));
        };
        extrair_nfe(nome, &decodificar_texto(bytes))
    }
}

/// Campos extraídos de cada `infNFe` (nomes do leiaute oficial da NF-e).
pub fn extrair_nfe(nome_arquivo: &str, xml: &str) -> Result<Extracao, ErroFonte> {
    let mut leitor = Reader::from_str(xml);
    let mut pilha: Vec<String> = Vec::new();
    let mut texto = String::new();
    let mut notas: Vec<BTreeMap<String, String>> = Vec::new();

    loop {
        let ev = leitor
            .read_event()
            .map_err(|e| ErroFonte::Arquivo(format!("XML inválido: {e}")))?;
        match ev {
            Event::Start(e) => {
                let nome = e.local_name().as_ref().to_string();
                if nome == "infNFe" {
                    let mut nota = BTreeMap::new();
                    if let Ok(Some(id)) = e.try_get_attribute("Id") {
                        nota.insert("id".to_string(), id.value.to_string());
                    }
                    notas.push(nota);
                }
                pilha.push(nome);
                texto.clear();
            }
            Event::Text(t) => texto.push_str(&t),
            Event::CData(t) => texto.push_str(&t),
            Event::GeneralRef(r) => texto.push_str(match &*r {
                "amp" => "&",
                "lt" => "<",
                "gt" => ">",
                "quot" => "\"",
                "apos" => "'",
                _ => "",
            }),
            Event::End(_) => {
                let nome = pilha.pop().unwrap_or_default();
                let pai = pilha.last().map(String::as_str).unwrap_or("");
                let valor = texto.trim().to_string();
                texto.clear();
                if valor.is_empty() {
                    continue;
                }
                let chave = match (pai, nome.as_str()) {
                    ("ide", "nNF") => "numero",
                    ("ide", "serie") => "serie",
                    ("ide", "mod") => "modelo",
                    ("ide", "dhEmi") | ("ide", "dEmi") => "data_emissao",
                    ("ide", "tpNF") => "tp_nf",
                    ("emit", "CNPJ") | ("emit", "CPF") => "emit_documento",
                    ("emit", "xNome") => "emit_nome",
                    ("dest", "CNPJ") | ("dest", "CPF") => "dest_documento",
                    ("dest", "xNome") => "dest_nome",
                    ("ICMSTot", "vNF") => "valor_total",
                    ("ICMSTot", "vTotTrib") => "valor_tributos",
                    ("infProt", "chNFe") => "chave",
                    ("infProt", "cStat") => "c_stat",
                    _ => continue,
                };
                if let Some(nota) = notas.last_mut() {
                    nota.entry(chave.to_string()).or_insert(valor);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if notas.is_empty() {
        return Err(ErroFonte::Arquivo("nenhuma NF-e (infNFe) encontrada no XML".into()));
    }
    let mut ext = Extracao::default();
    for nota in notas {
        let chave = nota
            .get("chave")
            .cloned()
            .or_else(|| nota.get("id").map(|i| chave_fiscal(i)))
            .filter(|c| !c.is_empty());
        let id_externo = match chave {
            Some(c) => c,
            None => {
                ext.avisos.push(format!("NF sem chave de acesso em {nome_arquivo}; usando emitente+número"));
                format!(
                    "{}-{}-{}",
                    nota.get("emit_documento").map(String::as_str).unwrap_or(""),
                    nota.get("serie").map(String::as_str).unwrap_or(""),
                    nota.get("numero").map(String::as_str).unwrap_or("")
                )
            }
        };
        let mut campos: serde_json::Map<String, Value> = nota.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
        campos.insert("chave".into(), json!(id_externo));
        ext.registros.push(RegistroBruto {
            entidade: "nfe".into(),
            id_externo,
            payload: json!({"arquivo": nome_arquivo, "campos": campos}),
        });
    }
    Ok(ext)
}

pub fn normalizar(r: &RegistroBruto, ctx: &Contexto) -> Result<Vec<Padronizado>, String> {
    let c = r.payload.get("campos").ok_or("NF-e sem campos")?;
    let s = |k: &str| c.get(k).and_then(|v| v.as_str()).map(str::to_string);
    let emit = s("emit_documento").map(|d| doc_fiscal(&d));
    let cliente = ctx.cliente_cnpj.as_deref().map(doc_fiscal);
    let saida = match (&emit, &cliente) {
        (Some(e), Some(c)) if !c.is_empty() => e == c,
        // Sem CNPJ do cliente cadastrado, cai no tpNF (1 = saída) do próprio XML.
        _ => s("tp_nf").as_deref() == Some("1"),
    };
    let (doc_outro, nome_outro) = if saida {
        (s("dest_documento"), s("dest_nome"))
    } else {
        (s("emit_documento"), s("emit_nome"))
    };
    let mut saida_vec = Vec::new();
    let contraparte = match (doc_outro.map(|d| doc_fiscal(&d)), nome_outro) {
        (None, None) => None,
        (doc, nome) => {
            let id = format!("doc:{}", doc.clone().unwrap_or_else(|| nome.clone().unwrap_or_default()));
            saida_vec.push(Padronizado::Contraparte(Contraparte {
                id_externo: id.clone(),
                nome: nome.unwrap_or_else(|| doc.clone().unwrap_or_default()),
                documento: doc,
            }));
            Some(id)
        }
    };
    let data_txt = s("data_emissao").ok_or("NF sem data de emissão")?;
    let data = parse_data(&data_txt).ok_or_else(|| format!("data de emissão inválida '{data_txt}'"))?;
    let valor_txt = s("valor_total").ok_or("NF sem vNF")?;
    // No XML da NF-e o separador decimal é sempre ponto ("1234.50").
    let valor = valor_txt.parse::<f64>().ok().or_else(|| parse_valor(&valor_txt)).ok_or("vNF inválido")?;
    let situacao = match s("c_stat").as_deref() {
        Some("101") | Some("135") | Some("151") | Some("155") => "cancelada",
        _ => "autorizada",
    };
    saida_vec.push(Padronizado::NotaFiscal(NotaFiscal {
        id_externo: r.id_externo.clone(),
        chave: s("chave"),
        numero: s("numero"),
        serie: s("serie"),
        modelo: Some(match s("modelo").as_deref() {
            Some("65") => "nfce".to_string(),
            _ => "nfe".to_string(),
        }),
        tipo: if saida { "saida" } else { "entrada" }.into(),
        data_emissao: iso(data),
        valor_total: arred2(valor),
        valor_impostos: s("valor_tributos").and_then(|v| v.parse::<f64>().ok()).map(arred2),
        situacao: Some(situacao.into()),
        contraparte,
    }));
    Ok(saida_vec)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn exemplo() -> String {
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/exemplos/nfe_exemplo.xml")).unwrap()
    }

    #[test]
    fn nfe_de_saida_quando_emitente_e_o_cliente() {
        let ext = extrair_nfe("nfe_exemplo.xml", &exemplo()).unwrap();
        assert_eq!(ext.registros.len(), 1);
        assert_eq!(ext.registros[0].id_externo, "35261112345678000190550010000010211000010210");
        let ctx = Contexto { cliente_cnpj: Some("12.345.678/0001-90".into()) };
        let p = normalizar(&ext.registros[0], &ctx).unwrap();
        let Padronizado::Contraparte(cp) = &p[0] else { panic!("esperava contraparte") };
        assert_eq!(cp.nome, "Mercado Bom Preço & Cia Ltda");
        assert_eq!(cp.documento.as_deref(), Some("98765432000110"));
        let Padronizado::NotaFiscal(nf) = &p[1] else { panic!("esperava NF") };
        assert_eq!(nf.tipo, "saida");
        assert_eq!(nf.valor_total, 4850.0);
        assert_eq!(nf.valor_impostos, Some(678.12));
        assert_eq!(nf.data_emissao, "2026-11-03");
        assert_eq!(nf.numero.as_deref(), Some("1021"));
        assert_eq!(nf.modelo.as_deref(), Some("nfe"));
        assert_eq!(nf.situacao.as_deref(), Some("autorizada"));
    }

    #[test]
    fn nfe_de_entrada_para_outro_cnpj() {
        let ext = extrair_nfe("nfe_exemplo.xml", &exemplo()).unwrap();
        let ctx = Contexto { cliente_cnpj: Some("98765432000110".into()) };
        let p = normalizar(&ext.registros[0], &ctx).unwrap();
        let Padronizado::NotaFiscal(nf) = &p[1] else { panic!() };
        assert_eq!(nf.tipo, "entrada");
        let Padronizado::Contraparte(cp) = &p[0] else { panic!() };
        assert_eq!(cp.documento.as_deref(), Some("12345678000190"));
    }

    #[test]
    fn cnpj_com_letras_na_nota_e_na_chave() {
        let xml = exemplo().replace("12345678000190", "12ABC34501DE35");
        let ext = extrair_nfe("nova.xml", &xml).unwrap();
        assert_eq!(ext.registros[0].id_externo, "35261112ABC34501DE35550010000010211000010210");
        // o cliente digitado com pontuação e em minúsculas é o emitente: saída
        let ctx = Contexto { cliente_cnpj: Some("12.abc.345/01de-35".into()) };
        let Padronizado::NotaFiscal(nf) = &normalizar(&ext.registros[0], &ctx).unwrap()[1] else { panic!() };
        assert_eq!(nf.tipo, "saida");
        let ctx = Contexto { cliente_cnpj: Some("98765432000110".into()) };
        let p = normalizar(&ext.registros[0], &ctx).unwrap();
        let Padronizado::Contraparte(cp) = &p[0] else { panic!() };
        assert_eq!(cp.documento.as_deref(), Some("12ABC34501DE35"));
    }

    #[test]
    fn lote_com_varias_notas() {
        let um = exemplo();
        let corpo = um.trim_start_matches(|c| c != '<').replace("<?xml version=\"1.0\" encoding=\"UTF-8\"?>", "");
        let dois = corpo.replace("1021", "1099");
        let lote = format!("<?xml version=\"1.0\"?><lote>{corpo}{dois}</lote>");
        let ext = extrair_nfe("lote.xml", &lote).unwrap();
        assert_eq!(ext.registros.len(), 2);
        assert_ne!(ext.registros[0].id_externo, ext.registros[1].id_externo);
    }
}
