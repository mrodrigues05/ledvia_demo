//! Plugin `conta_azul`: Conta Azul API v2 (OAuth2 com refresh token).
//!
//! Base https://api-v2.contaazul.com; token https://auth.contaazul.com/oauth2/token.
//! Listagens paginadas com `pagina`/`tamanho_pagina`, resposta `{itens, itens_totais}`.
//!
//! ATENÇÃO: o mapeamento de campos segue a documentação pública da Conta Azul
//! (developers.contaazul.com) e precisa ser validado contra contas reais.

use serde_json::Value;

use super::http::{OAuth, cfg_texto, cliente_http};
use super::{Entrada, ErroFonte, Extracao, Extrator, data, numero, texto};
use crate::modelo::{Categoria, ContaBancaria, Contexto, Contraparte, Lancamento, Padronizado, RegistroBruto};
use crate::util::{arred2, doc_fiscal};

const BASE_PADRAO: &str = "https://api-v2.contaazul.com";
const TOKEN_PADRAO: &str = "https://auth.contaazul.com/oauth2/token";
const TAMANHO: u32 = 100;

pub struct ExtratorContaAzul {
    config: Value,
    oauth: OAuth,
    base_url: String,
    http: reqwest::Client,
}

impl ExtratorContaAzul {
    pub fn novo(config: Value) -> Result<Self, ErroFonte> {
        Ok(ExtratorContaAzul {
            oauth: OAuth::da_config(&config, TOKEN_PADRAO)?,
            base_url: cfg_texto(&config, "base_url").unwrap_or_else(|| BASE_PADRAO.into()).trim_end_matches('/').to_string(),
            config,
            http: cliente_http(),
        })
    }
}

/// (caminho, entidade bruta, filtra por vencimento)
const RECURSOS: &[(&str, &str, bool)] = &[
    ("/v1/categorias", "categoria", false),
    ("/v1/conta-financeira", "conta_financeira", false),
    ("/v1/pessoas", "pessoa", false),
    ("/v1/financeiro/eventos-financeiros/contas-a-receber/buscar", "conta_receber", true),
    ("/v1/financeiro/eventos-financeiros/contas-a-pagar/buscar", "conta_pagar", true),
];

#[async_trait::async_trait]
impl Extrator for ExtratorContaAzul {
    async fn extrair(&mut self, entrada: &Entrada) -> Result<Extracao, ErroFonte> {
        let Entrada::Periodo { de, ate, cadastros } = entrada else {
            return Err(ErroFonte::Entrada("a Conta Azul é sincronizada por período".into()));
        };
        let mut ext = Extracao::default();
        for (caminho, entidade, com_periodo) in RECURSOS {
            if !*com_periodo && !*cadastros {
                continue;
            }
            let url = format!("{}{}", self.base_url, caminho);
            let mut pagina = 1u32;
            loop {
                let mut q = vec![("pagina".to_string(), pagina.to_string()), ("tamanho_pagina".to_string(), TAMANHO.to_string())];
                if *com_periodo {
                    q.push(("data_vencimento_de".into(), de.to_string()));
                    q.push(("data_vencimento_ate".into(), ate.to_string()));
                }
                let resp = self.oauth.get_json(&self.http, &url, &q).await?;
                let itens = resp
                    .get("itens")
                    .and_then(|i| i.as_array())
                    .or_else(|| resp.as_array())
                    .cloned()
                    .unwrap_or_default();
                let n = itens.len() as u32;
                for item in itens {
                    match texto(&item, &["id", "uuid"]) {
                        Some(id) => ext.registros.push(RegistroBruto { entidade: (*entidade).into(), id_externo: id, payload: item }),
                        None => ext.avisos.push(format!("{caminho}: item sem id ignorado")),
                    }
                }
                let total = resp.get("itens_totais").and_then(|t| t.as_u64());
                let lidos = (pagina * TAMANHO) as u64;
                if n < TAMANHO || total.is_some_and(|t| lidos >= t) {
                    break;
                }
                pagina += 1;
            }
        }
        // a busca de contas a receber e a pagar filtra por vencimento e pagina até o fim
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

fn status(s: Option<String>) -> &'static str {
    match s.unwrap_or_default().to_uppercase().as_str() {
        "ACQUITTED" | "QUITADO" | "PAGO" | "RECEBIDO" | "LIQUIDADO" => "quitado",
        "CANCELED" | "CANCELLED" | "CANCELADO" | "PERDIDO" | "LOST" => "cancelado",
        _ => "aberto",
    }
}

pub fn normalizar(r: &RegistroBruto, _ctx: &Contexto) -> Result<Vec<Padronizado>, String> {
    let p = &r.payload;
    let id = r.id_externo.clone();
    Ok(match r.entidade.as_str() {
        "categoria" => {
            let tipo = texto(p, &["tipo"]).unwrap_or_default().to_uppercase();
            vec![Padronizado::Categoria(Categoria {
                id_externo: id.clone(),
                nome: texto(p, &["nome", "descricao"]).unwrap_or(id),
                tipo: if tipo.contains("RECEITA") { "receita" } else { "despesa" }.into(),
                grupo_sugerido: None,
            })]
        }
        "conta_financeira" => vec![Padronizado::ContaBancaria(ContaBancaria {
            id_externo: id.clone(),
            nome: texto(p, &["nome"]).unwrap_or_else(|| format!("Conta {id}")),
            banco: texto(p, &["banco", "codigo_banco"]),
            agencia: texto(p, &["agencia"]),
            numero: texto(p, &["numero", "conta"]),
            saldo_inicial: 0.0,
            data_saldo_inicial: None,
        })],
        "pessoa" => vec![Padronizado::Contraparte(Contraparte {
            id_externo: id.clone(),
            nome: texto(p, &["nome", "razao_social"]).unwrap_or(id),
            documento: texto(p, &["documento", "cpf_cnpj", "cnpj", "cpf"]).map(|d| doc_fiscal(&d)),
        })],
        "conta_receber" | "conta_pagar" => {
            let tipo = if r.entidade == "conta_receber" { "receita" } else { "despesa" };
            let st = status(texto(p, &["status", "situacao"]));
            let valor = numero(p, &["total", "valor", "valor_bruto"]).ok_or("evento sem valor total")?;
            let vencimento = data(p, &["data_vencimento", "vencimento"]);
            let competencia = data(p, &["data_competencia", "data_emissao", "data_vencimento"]).ok_or("evento sem data")?;
            let pagamento = if st == "quitado" {
                data(p, &["data_pagamento", "data_quitacao", "data_vencimento"])
            } else {
                None
            };
            vec![Padronizado::Lancamento(Lancamento {
                id_externo: format!("{}:{id}", r.entidade),
                tipo: tipo.into(),
                descricao: texto(p, &["descricao", "observacao"]),
                valor: arred2(valor.abs()),
                valor_pago: numero(p, &["pago"]).filter(|v| *v > 0.0 && st == "quitado").map(arred2),
                data_competencia: competencia,
                data_vencimento: vencimento,
                data_pagamento: pagamento,
                status: st.into(),
                categoria: texto(p, &["categorias.0.id", "categoria.id", "id_categoria"]),
                conta_bancaria: texto(p, &["conta_financeira.id", "id_conta_financeira"]),
                contraparte: texto(p, &["cliente.id", "fornecedor.id", "pessoa.id", "id_cliente", "id_fornecedor"]),
                documento: texto(p, &["numero_documento", "documento"]),
            })]
        }
        outra => return Err(format!("entidade Conta Azul desconhecida: {outra}")),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn renova_token_em_401_e_devolve_config_atualizada() {
        let s = MockServer::start().await;
        Mock::given(method("POST")).and(path("/oauth2/token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token": "novo", "refresh_token": "r2"})))
            .mount(&s).await;
        // token antigo → 401 em qualquer GET
        Mock::given(method("GET")).and(header("authorization", "Bearer velho"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&s).await;
        Mock::given(method("GET")).and(path("/v1/categorias")).and(header("authorization", "Bearer novo"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"itens": [{"id": "c1", "nome": "Vendas", "tipo": "RECEITA"}], "itens_totais": 1})))
            .mount(&s).await;
        Mock::given(method("GET")).and(header("authorization", "Bearer novo"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"itens": [], "itens_totais": 0})))
            .mount(&s).await;
        let cfg = json!({"client_id": "a", "client_secret": "b", "refresh_token": "r1", "access_token": "velho",
                         "base_url": s.uri(), "token_url": format!("{}/oauth2/token", s.uri())});
        let mut ext = ExtratorContaAzul::novo(cfg).unwrap();
        let res = ext
            .extrair(&Entrada::Periodo {
                de: chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
                ate: chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
            cadastros: true,
            })
            .await
            .unwrap();
        assert_eq!(res.registros.len(), 1);
        let nova = res.config_atualizada.unwrap();
        assert_eq!(nova["access_token"], "novo");
        assert_eq!(nova["refresh_token"], "r2");
        let Padronizado::Categoria(c) = &normalizar(&res.registros[0], &Contexto::default()).unwrap()[0] else { panic!() };
        assert_eq!(c.tipo, "receita");
    }
}
