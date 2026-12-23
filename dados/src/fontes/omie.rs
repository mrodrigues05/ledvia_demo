//! Plugin `omie`: ERP Omie via API JSON-RPC.
//!
//! POST https://app.omie.com.br/api/v1/<recurso>/ com
//! `{call, app_key, app_secret, param: [{pagina, registros_por_pagina, ...}]}`.
//!
//! ATENÇÃO: o mapeamento de campos segue a documentação pública do Omie
//! (developer.omie.com.br) e precisa ser validado contra contas reais antes
//! de ir para produção.

use chrono::NaiveDate;
use serde_json::{Value, json};

use super::http::{cfg_obrigatorio, cfg_texto, cliente_http};
use super::{Entrada, ErroFonte, Extracao, Extrator, data, numero, texto};
use crate::modelo::{Categoria, ContaBancaria, Contexto, Contraparte, Lancamento, Padronizado, RegistroBruto};
use crate::util::{arred2, so_digitos};

const BASE_PADRAO: &str = "https://app.omie.com.br/api/v1";
const POR_PAGINA: u32 = 100;

pub struct ExtratorOmie {
    app_key: String,
    app_secret: String,
    base_url: String,
    http: reqwest::Client,
}

/// (recurso, call, chave da lista na resposta, entidade bruta, campo id, usa período)
const RECURSOS: &[(&str, &str, &str, &str, &str, bool)] = &[
    ("geral/categorias", "ListarCategorias", "categoria_cadastro", "categoria", "codigo", false),
    ("geral/contacorrente", "ListarContasCorrentes", "ListarContasCorrentes", "conta_corrente", "nCodCC", false),
    ("geral/clientes", "ListarClientes", "clientes_cadastro", "cliente", "codigo_cliente_omie", false),
    ("financas/contareceber", "ListarContasReceber", "conta_receber_cadastro", "conta_receber", "codigo_lancamento_omie", true),
    ("financas/contapagar", "ListarContasPagar", "conta_pagar_cadastro", "conta_pagar", "codigo_lancamento_omie", true),
];

impl ExtratorOmie {
    pub fn novo(config: Value) -> Result<Self, ErroFonte> {
        Ok(ExtratorOmie {
            app_key: cfg_obrigatorio(&config, "app_key")?,
            app_secret: cfg_obrigatorio(&config, "app_secret")?,
            base_url: cfg_texto(&config, "base_url").unwrap_or_else(|| BASE_PADRAO.into()).trim_end_matches('/').to_string(),
            http: cliente_http(),
        })
    }

    async fn chamar(&self, recurso: &str, call: &str, param: Value) -> Result<Value, ErroFonte> {
        let url = format!("{}/{}/", self.base_url, recurso);
        let corpo = json!({"call": call, "app_key": self.app_key, "app_secret": self.app_secret, "param": [param]});
        let resp = self.http.post(&url).json(&corpo).send().await?;
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or(Value::Null);
        if let Some(falha) = v.get("faultstring").and_then(|f| f.as_str()) {
            // O Omie responde "não existem registros" como erro quando a lista é vazia.
            if falha.to_lowercase().contains("não existem registros") || falha.contains("5113") {
                return Ok(json!({"total_de_paginas": 0}));
            }
            if falha.to_lowercase().contains("app_key") || falha.to_lowercase().contains("app_secret") {
                return Err(ErroFonte::Autenticacao(falha.into()));
            }
            return Err(ErroFonte::Api(format!("{call}: {falha}")));
        }
        if !status.is_success() {
            return Err(ErroFonte::Api(format!("{call}: HTTP {status}")));
        }
        Ok(v)
    }
}

fn br(d: NaiveDate) -> String {
    d.format("%d/%m/%Y").to_string()
}

#[async_trait::async_trait]
impl Extrator for ExtratorOmie {
    async fn extrair(&mut self, entrada: &Entrada) -> Result<Extracao, ErroFonte> {
        let Entrada::Periodo { de, ate, cadastros } = entrada else {
            return Err(ErroFonte::Entrada("o Omie é sincronizado por período, não por arquivo".into()));
        };
        let mut ext = Extracao::default();
        for (recurso, call, chave_lista, entidade, campo_id, com_periodo) in RECURSOS {
            if !*com_periodo && !*cadastros {
                continue;
            }
            let mut pagina = 1u32;
            loop {
                let mut param = json!({"pagina": pagina, "registros_por_pagina": POR_PAGINA});
                if *com_periodo {
                    // Sem janela completa declarada: pela documentação pública, este filtro
                    // parece ser por data de inclusão/alteração, não vencimento. Ausência aqui
                    // não prova exclusão. Validar contra uma conta real antes de declarar.
                    param["filtrar_por_data_de"] = json!(br(*de));
                    param["filtrar_por_data_ate"] = json!(br(*ate));
                    param["apenas_importado_api"] = json!("N");
                }
                if *call == "ListarClientes" {
                    param["apenas_importado_api"] = json!("N");
                }
                let resp = self.chamar(recurso, call, param).await?;
                let itens = resp.get(*chave_lista).and_then(|l| l.as_array()).cloned().unwrap_or_default();
                for item in itens {
                    match texto(&item, &[campo_id]) {
                        Some(id) => ext.registros.push(RegistroBruto { entidade: (*entidade).into(), id_externo: id, payload: item }),
                        None => ext.avisos.push(format!("{call}: registro sem {campo_id} ignorado")),
                    }
                }
                let total = resp.get("total_de_paginas").and_then(|t| t.as_u64()).unwrap_or(1) as u32;
                if pagina >= total {
                    break;
                }
                pagina += 1;
            }
        }
        Ok(ext)
    }
}

fn status_titulo(s: Option<String>) -> &'static str {
    match s.unwrap_or_default().to_uppercase().as_str() {
        "RECEBIDO" | "PAGO" | "LIQUIDADO" => "quitado",
        "CANCELADO" => "cancelado",
        _ => "aberto", // A VENCER, ATRASADO, VENCE HOJE, PARCIAL...
    }
}

pub fn normalizar(r: &RegistroBruto, _ctx: &Contexto) -> Result<Vec<Padronizado>, String> {
    let p = &r.payload;
    let id = r.id_externo.clone();
    Ok(match r.entidade.as_str() {
        "categoria" => {
            let nome = texto(p, &["descricao", "descricao_padrao"]).unwrap_or_else(|| id.clone());
            let receita = texto(p, &["conta_receita"]).as_deref() == Some("S") || id.starts_with("1.");
            vec![Padronizado::Categoria(Categoria { id_externo: id, nome, tipo: if receita { "receita" } else { "despesa" }.into(), grupo_sugerido: None })]
        }
        "conta_corrente" => vec![Padronizado::ContaBancaria(ContaBancaria {
            id_externo: id.clone(),
            nome: texto(p, &["descricao"]).unwrap_or_else(|| format!("Conta {id}")),
            banco: texto(p, &["codigo_banco"]),
            agencia: texto(p, &["codigo_agencia"]),
            numero: texto(p, &["numero_conta_corrente"]),
            saldo_inicial: numero(p, &["saldo_inicial"]).map(arred2).unwrap_or(0.0),
            data_saldo_inicial: data(p, &["saldo_data"]),
        })],
        "cliente" => vec![Padronizado::Contraparte(Contraparte {
            id_externo: id.clone(),
            nome: texto(p, &["razao_social", "nome_fantasia"]).unwrap_or_else(|| format!("Cliente {id}")),
            documento: texto(p, &["cnpj_cpf"]).map(|d| so_digitos(&d)),
        })],
        "conta_receber" | "conta_pagar" => {
            let tipo = if r.entidade == "conta_receber" { "receita" } else { "despesa" };
            let valor = numero(p, &["valor_documento"]).ok_or("título sem valor_documento")?;
            let vencimento = data(p, &["data_vencimento"]);
            let status = status_titulo(texto(p, &["status_titulo"]));
            // A listagem não traz a data da baixa em todos os casos; usamos a
            // previsão/vencimento como aproximação quando o título está quitado.
            let pagamento = if status == "quitado" {
                data(p, &["data_pagamento", "data_previsao", "data_vencimento"])
            } else {
                None
            };
            let competencia = data(p, &["data_emissao", "data_registro", "data_vencimento"])
                .ok_or("título sem data de emissão/vencimento")?;
            vec![Padronizado::Lancamento(Lancamento {
                id_externo: format!("{}:{id}", r.entidade),
                tipo: tipo.into(),
                descricao: texto(p, &["observacao", "numero_documento"]),
                valor: arred2(valor.abs()),
                valor_pago: None,
                data_competencia: competencia,
                data_vencimento: vencimento,
                data_pagamento: pagamento,
                status: status.into(),
                categoria: texto(p, &["codigo_categoria"]),
                conta_bancaria: texto(p, &["id_conta_corrente"]),
                contraparte: texto(p, &["codigo_cliente_fornecedor"]),
                documento: texto(p, &["numero_documento", "numero_documento_fiscal"]),
            })]
        }
        outra => return Err(format!("entidade Omie desconhecida: {outra}")),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use wiremock::matchers::{body_partial_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn pagina_e_mapeia_contas_a_receber() {
        let servidor = MockServer::start().await;
        let vazio = |chave: &str| json!({"pagina": 1, "total_de_paginas": 1, chave: []});
        Mock::given(method("POST")).and(path("/geral/categorias/"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "pagina": 1, "total_de_paginas": 1,
                "categoria_cadastro": [{"codigo": "1.01.01", "descricao": "Vendas de produtos", "conta_receita": "S"}]
            })))
            .mount(&servidor).await;
        Mock::given(method("POST")).and(path("/geral/contacorrente/"))
            .respond_with(ResponseTemplate::new(200).set_body_json(vazio("ListarContasCorrentes")))
            .mount(&servidor).await;
        Mock::given(method("POST")).and(path("/geral/clientes/"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "pagina": 1, "total_de_paginas": 1,
                "clientes_cadastro": [{"codigo_cliente_omie": 501, "razao_social": "Cliente A Ltda", "cnpj_cpf": "11.222.333/0001-44"}]
            })))
            .mount(&servidor).await;
        // duas páginas de contas a receber
        Mock::given(method("POST")).and(path("/financas/contareceber/"))
            .and(body_partial_json(json!({"param": [{"pagina": 1}]})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "pagina": 1, "total_de_paginas": 2,
                "conta_receber_cadastro": [{"codigo_lancamento_omie": 9001, "valor_documento": 1500.0,
                    "data_emissao": "01/11/2026", "data_vencimento": "10/11/2026", "status_titulo": "RECEBIDO",
                    "codigo_categoria": "1.01.01", "codigo_cliente_fornecedor": 501}]
            })))
            .mount(&servidor).await;
        Mock::given(method("POST")).and(path("/financas/contareceber/"))
            .and(body_partial_json(json!({"param": [{"pagina": 2}]})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "pagina": 2, "total_de_paginas": 2,
                "conta_receber_cadastro": [{"codigo_lancamento_omie": 9002, "valor_documento": 800.5,
                    "data_emissao": "05/11/2026", "data_vencimento": "05/12/2026", "status_titulo": "A VENCER",
                    "codigo_categoria": "1.01.01", "codigo_cliente_fornecedor": 501}]
            })))
            .mount(&servidor).await;
        Mock::given(method("POST")).and(path("/financas/contapagar/"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"faultstring": "ERROR: Não existem registros para a página [1]!", "faultcode": "SOAP-ENV:Client-5113"})))
            .mount(&servidor).await;

        let mut ext = ExtratorOmie::novo(json!({"app_key": "k", "app_secret": "s", "base_url": servidor.uri()})).unwrap();
        let periodo = Entrada::Periodo {
            de: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            ate: NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
            cadastros: true,
        };
        let res = ext.extrair(&periodo).await.unwrap();
        let receber: Vec<_> = res.registros.iter().filter(|r| r.entidade == "conta_receber").collect();
        assert_eq!(receber.len(), 2, "deve seguir a paginação");
        assert_eq!(res.registros.len(), 4);

        let p = normalizar(receber[0], &Contexto::default()).unwrap();
        let Padronizado::Lancamento(l) = &p[0] else { panic!() };
        assert_eq!(l.tipo, "receita");
        assert_eq!(l.valor, 1500.0);
        assert_eq!(l.status, "quitado");
        assert_eq!(l.data_competencia, "2026-11-01");
        assert_eq!(l.data_pagamento.as_deref(), Some("2026-11-10"));
        assert_eq!(l.categoria.as_deref(), Some("1.01.01"));
        assert_eq!(l.contraparte.as_deref(), Some("501"));
        let p2 = normalizar(receber[1], &Contexto::default()).unwrap();
        let Padronizado::Lancamento(l2) = &p2[0] else { panic!() };
        assert_eq!((l2.status.as_str(), l2.data_pagamento.clone()), ("aberto", None));

        let cat = res.registros.iter().find(|r| r.entidade == "categoria").unwrap();
        let Padronizado::Categoria(c) = &normalizar(cat, &Contexto::default()).unwrap()[0] else { panic!() };
        assert_eq!(c.tipo, "receita");
    }
}
