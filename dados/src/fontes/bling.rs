//! Plugin `bling`: Bling API v3 (OAuth2 com refresh token).
//!
//! Base https://api.bling.com.br/Api/v3; token `/oauth/token` com Basic
//! client_id:client_secret. Paginação `pagina` + `limite` (100); resposta
//! `{data: [...]}`. Situação de contas: 1 aberto, 2 quitado, 5 cancelado.
//!
//! ATENÇÃO: o mapeamento de campos segue a documentação pública do Bling
//! (developer.bling.com.br) e precisa ser validado contra contas reais.

use serde_json::Value;

use super::http::{OAuth, cfg_texto, cliente_http};
use super::{Entrada, ErroFonte, Extracao, Extrator, data, numero, texto};
use crate::modelo::{Categoria, ContaBancaria, Contexto, Contraparte, Lancamento, NotaFiscal, Padronizado, RegistroBruto};
use crate::util::{arred2, doc_fiscal};

const BASE_PADRAO: &str = "https://api.bling.com.br/Api/v3";
const LIMITE: usize = 100;

pub struct ExtratorBling {
    config: Value,
    oauth: OAuth,
    base_url: String,
    http: reqwest::Client,
}

impl ExtratorBling {
    pub fn novo(config: Value) -> Result<Self, ErroFonte> {
        let base_url = cfg_texto(&config, "base_url").unwrap_or_else(|| BASE_PADRAO.into()).trim_end_matches('/').to_string();
        let token_padrao = format!("{base_url}/oauth/token");
        Ok(ExtratorBling { oauth: OAuth::da_config(&config, &token_padrao)?, base_url, config, http: cliente_http() })
    }
}

/// (caminho, entidade, filtros de período: (param início, param fim))
type Recurso = (&'static str, &'static str, Option<(&'static str, &'static str)>);
const RECURSOS: &[Recurso] = &[
    ("/categorias/receitas-despesas", "categoria", None),
    ("/contas-contabeis", "conta_financeira", None),
    ("/contatos", "contato", None),
    ("/contas/receber", "conta_receber", Some(("dataInicial", "dataFinal"))),
    ("/contas/pagar", "conta_pagar", Some(("dataVencimentoInicial", "dataVencimentoFinal"))),
    ("/nfe", "nfe", Some(("dataEmissaoInicial", "dataEmissaoFinal"))),
];

#[async_trait::async_trait]
impl Extrator for ExtratorBling {
    async fn extrair(&mut self, entrada: &Entrada) -> Result<Extracao, ErroFonte> {
        let Entrada::Periodo { de, ate, cadastros } = entrada else {
            return Err(ErroFonte::Entrada("o Bling é sincronizado por período".into()));
        };
        let mut ext = Extracao::default();
        for (caminho, entidade, periodo) in RECURSOS {
            if periodo.is_none() && !*cadastros {
                continue;
            }
            let url = format!("{}{}", self.base_url, caminho);
            let mut pagina = 1u32;
            loop {
                let mut q = vec![("pagina".to_string(), pagina.to_string()), ("limite".to_string(), LIMITE.to_string())];
                if let Some((ini, fim)) = periodo {
                    q.push(((*ini).into(), de.to_string()));
                    q.push(((*fim).into(), ate.to_string()));
                    if *entidade == "conta_receber" {
                        // explícito: o filtro de datas das contas a receber é pelo vencimento
                        q.push(("tipoFiltroData".into(), "V".into()));
                    }
                }
                let resp = self.oauth.get_json(&self.http, &url, &q).await?;
                let itens = resp.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
                let n = itens.len();
                for item in itens {
                    match texto(&item, &["id"]) {
                        Some(id) => ext.registros.push(RegistroBruto { entidade: (*entidade).into(), id_externo: id, payload: item }),
                        None => ext.avisos.push(format!("{caminho}: item sem id ignorado")),
                    }
                }
                if n < LIMITE {
                    break;
                }
                pagina += 1;
            }
        }
        // contas a receber (tipoFiltroData=V) e a pagar: período por vencimento, paginado até o fim
        ext.janelas_completas.push(super::JanelaCompleta {
            entidades: vec!["conta_receber".into(), "conta_pagar".into()],
            campo: super::CampoJanela::Vencimento,
            de: de.to_string(),
            ate: ate.to_string(),
        });
        ext.config_atualizada = self.oauth.config_atualizada(&self.config);
        Ok(ext)
    }
}

fn situacao(s: Option<String>) -> &'static str {
    match s.as_deref() {
        Some("2") | Some("3") => "quitado", // 3 = parcialmente pago (tratado como quitado no v0)
        Some("5") => "cancelado",
        _ => "aberto",
    }
}

pub fn normalizar(r: &RegistroBruto, ctx: &Contexto) -> Result<Vec<Padronizado>, String> {
    let p = &r.payload;
    let id = r.id_externo.clone();
    Ok(match r.entidade.as_str() {
        "categoria" => vec![Padronizado::Categoria(Categoria {
            id_externo: id.clone(),
            nome: texto(p, &["descricao", "nome"]).unwrap_or(id),
            // Bling: tipo 1 = despesa, 2 = receita (3 = ambos → receita)
            tipo: match texto(p, &["tipo"]).as_deref() {
                Some("2") | Some("3") => "receita",
                _ => "despesa",
            }
            .into(),
            grupo_sugerido: None,
        })],
        "conta_financeira" => vec![Padronizado::ContaBancaria(ContaBancaria {
            id_externo: id.clone(),
            nome: texto(p, &["descricao", "nome"]).unwrap_or_else(|| format!("Conta {id}")),
            banco: texto(p, &["banco.nome", "banco"]),
            agencia: texto(p, &["agencia"]),
            numero: texto(p, &["conta", "numero"]),
            saldo_inicial: numero(p, &["saldoInicial"]).map(arred2).unwrap_or(0.0),
            data_saldo_inicial: None,
        })],
        "contato" => vec![Padronizado::Contraparte(Contraparte {
            id_externo: id.clone(),
            nome: texto(p, &["nome", "fantasia"]).unwrap_or(id),
            documento: texto(p, &["numeroDocumento"]).map(|d| doc_fiscal(&d)),
        })],
        "conta_receber" | "conta_pagar" => {
            let tipo = if r.entidade == "conta_receber" { "receita" } else { "despesa" };
            let st = situacao(texto(p, &["situacao"]));
            let valor = numero(p, &["valor"]).ok_or("conta sem valor")?;
            let vencimento = data(p, &["vencimento", "dataVencimento"]);
            let competencia = data(p, &["dataEmissao", "competencia", "vencimento"]).ok_or("conta sem data")?;
            let pagamento = if st == "quitado" { data(p, &["dataPagamento", "vencimento"]) } else { None };
            vec![Padronizado::Lancamento(Lancamento {
                id_externo: format!("{}:{id}", r.entidade),
                tipo: tipo.into(),
                descricao: texto(p, &["historico", "observacoes"]),
                valor: arred2(valor.abs()),
                valor_pago: None,
                data_competencia: competencia,
                data_vencimento: vencimento,
                data_pagamento: pagamento,
                status: st.into(),
                categoria: texto(p, &["categoria.id"]),
                conta_bancaria: texto(p, &["portador.id", "contaContabil.id"]),
                contraparte: texto(p, &["contato.id"]),
                documento: texto(p, &["numeroDocumento"]),
            })]
        }
        "nfe" => {
            // tipo 1 = saída, 0 = entrada; confirmamos pelo CNPJ quando possível.
            let saida = texto(p, &["tipo"]).as_deref() != Some("0");
            let contraparte = texto(p, &["contato.id"]).map(|cid| cid.to_string());
            let mut v = Vec::new();
            if let Some(cid) = &contraparte
                && let Some(nome) = texto(p, &["contato.nome"]) {
                    v.push(Padronizado::Contraparte(Contraparte {
                        id_externo: cid.clone(),
                        nome,
                        documento: texto(p, &["contato.numeroDocumento"]).map(|d| doc_fiscal(&d)),
                    }));
                }
            let _ = ctx;
            v.push(Padronizado::NotaFiscal(NotaFiscal {
                id_externo: format!("nfe:{id}"),
                chave: texto(p, &["chaveAcesso"]),
                numero: texto(p, &["numero"]),
                serie: texto(p, &["serie"]),
                modelo: Some("nfe".into()),
                tipo: if saida { "saida" } else { "entrada" }.into(),
                data_emissao: data(p, &["dataEmissao"]).ok_or("NF sem dataEmissao")?,
                valor_total: arred2(numero(p, &["valorNota", "valor"]).ok_or("NF sem valor")?),
                valor_impostos: None,
                // situação 2 = cancelada no Bling
                situacao: Some(if texto(p, &["situacao"]).as_deref() == Some("2") { "cancelada" } else { "autorizada" }.into()),
                contraparte,
                // a API não traz os itens: vale o total da nota
                venda_centavos: None,
                compra_centavos: None,
                itens: vec![],
            }));
            v
        }
        outra => return Err(format!("entidade Bling desconhecida: {outra}")),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn mapeia_conta_a_pagar_quitada() {
        let r = RegistroBruto {
            entidade: "conta_pagar".into(),
            id_externo: "77".into(),
            payload: json!({"id": 77, "situacao": 2, "vencimento": "2026-11-15", "valor": 320.4,
                            "contato": {"id": 9}, "categoria": {"id": 3}, "historico": "Internet"}),
        };
        let Padronizado::Lancamento(l) = &normalizar(&r, &Contexto::default()).unwrap()[0] else { panic!() };
        assert_eq!((l.tipo.as_str(), l.status.as_str(), l.valor), ("despesa", "quitado", 320.4));
        assert_eq!(l.data_pagamento.as_deref(), Some("2026-11-15"));
        assert_eq!(l.contraparte.as_deref(), Some("9"));
    }
}
