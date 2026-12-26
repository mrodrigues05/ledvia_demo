//! Plugin `omie`: ERP Omie via API JSON-RPC.
//!
//! POST https://app.omie.com.br/api/v1/<recurso>/ com
//! `{call, app_key, app_secret, param: [{pagina, registros_por_pagina, ...}]}`.
//!
//! ATENÇÃO: o mapeamento de campos segue a documentação pública do Omie
//! (developer.omie.com.br) e precisa ser validado contra contas reais antes
//! de ir para produção.
//!
//! # Extrato de conta corrente (`financas/extrato`, `ListarExtrato`)
//!
//! É o extrato **do Omie**, não o do banco: traz o que foi lançado, baixado ou previsto no ERP, e a
//! linha "Conta Recebida"/"Conta Paga" nasce da baixa do próprio título. Por isso entra com
//! `origem = "erp"`: não concilia, não soma no caixa e não vira receita nem despesa. O extrato do
//! banco continua sendo o OFX, e os dois podem cobrir a mesma conta e o mesmo período sem contar
//! duas vezes. "Conciliado" no Omie também não muda a origem: é uma marca do ERP.
//!
//! De onde vem cada campo (pesquisa de 26/12/2026; a página oficial não abriu nesta rede):
//! - Central de ajuda do Omie: o serviço existe e o saldo atual dele inclui previsões; limite de 240
//!   chamadas por minuto e 4 simultâneas por método.
//! - Código público de terceiros que chama a API: `nCodCC`, `dPeriodoInicial`/`dPeriodoFinal`
//!   (dd/mm/aaaa), sem paginação conhecida, resposta em `listaMovimentos`; as linhas de saldo do dia
//!   vêm no meio da lista, sem `cNatureza` e com valor zero; a natureza vem P/R com sinal no valor,
//!   embora a documentação diga D/C com valor absoluto (aceitamos as duas formas).
//! - **A validar com conta real:** tudo acima, mais o texto de `cOrigem` nas transferências, a lista
//!   completa de `cSituacao` e se `nCodLancamento` é único na conta.

use chrono::{NaiveDate, Utc};
use serde_json::{Value, json};

use super::http::{cfg_obrigatorio, cfg_texto, cliente_http};
use super::{Entrada, ErroFonte, Extracao, Extrator, data, numero, texto};
use crate::modelo::{Categoria, ContaBancaria, Contexto, Contraparte, Lancamento, Movimento, Padronizado, RegistroBruto};
use crate::util::{arred2, doc_fiscal};

const BASE_PADRAO: &str = "https://app.omie.com.br/api/v1";
const POR_PAGINA: u32 = 100;
/// Entidade bruta de uma linha do extrato de conta corrente do Omie.
pub const LANCAMENTO_CC: &str = "lancamento_cc";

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

/// Linha de saldo do dia ("SALDO ANTERIOR", "SALDO"), que vem no meio dos lançamentos. Sem natureza
/// e com valor é outra coisa: segue adiante e a leitura acusa.
fn linha_de_saldo(item: &Value) -> bool {
    texto(item, &["cNatureza"]).is_none() && numero(item, &["nValorDocumento"]).unwrap_or(0.0) == 0.0
}

/// Insistir só prolonga: rede fora ou limite de consumo do Omie (cada erro reinicia a espera).
fn parar_extrato(e: &ErroFonte) -> bool {
    let m = e.to_string().to_lowercase();
    matches!(e, ErroFonte::Rede(_) | ErroFonte::Autenticacao(_)) || ["too many requests", "consumo", "http 429", "http 425"].iter().any(|t| m.contains(t))
}

impl ExtratorOmie {
    /// Códigos das contas correntes, quando a sincronização veio sem os cadastros.
    async fn codigos_das_contas(&self) -> Result<Vec<String>, ErroFonte> {
        let mut contas = Vec::new();
        let mut pagina = 1;
        loop {
            let resp = self.chamar("geral/contacorrente", "ListarContasCorrentes", json!({"pagina": pagina, "registros_por_pagina": POR_PAGINA})).await?;
            contas.extend(resp.get("ListarContasCorrentes").and_then(|l| l.as_array()).into_iter().flatten().filter_map(|c| texto(c, &["nCodCC"])));
            if pagina >= resp.get("total_de_paginas").and_then(|t| t.as_u64()).unwrap_or(1) {
                return Ok(contas);
            }
            pagina += 1;
        }
    }

    /// Lançamentos de conta corrente do período, conta a conta. É um complemento dos títulos: falha
    /// aqui vira aviso, e a sincronização dos títulos segue.
    async fn extrato(&self, contas: &[String], de: NaiveDate, ate: NaiveDate, ext: &mut Extracao) {
        for conta in contas {
            let codigo = conta.parse::<i64>().map(|n| json!(n)).unwrap_or_else(|_| json!(conta));
            let param = json!({"nCodCC": codigo, "dPeriodoInicial": br(de), "dPeriodoFinal": br(ate)});
            let resp = match self.chamar("financas/extrato", "ListarExtrato", param).await {
                Ok(r) => r,
                Err(e) => {
                    ext.avisos.push(format!("extrato do Omie não lido (conta {conta}): {e}. Os títulos foram lidos normalmente"));
                    if parar_extrato(&e) {
                        return;
                    }
                    continue;
                }
            };
            let paginas = numero(&resp, &["total_de_paginas", "nTotPaginas"]).unwrap_or(0.0);
            let Some(itens) = resp.get("listaMovimentos").and_then(|l| l.as_array()) else {
                // o "não existem registros" do Omie chega aqui com zero páginas
                if resp.get("total_de_paginas").and_then(|t| t.as_u64()) != Some(0) {
                    ext.avisos.push(format!("extrato do Omie (conta {conta}): a resposta veio sem a lista de lançamentos"));
                }
                continue;
            };
            if paginas > 1.0 {
                ext.avisos.push(format!("extrato do Omie (conta {conta}): a resposta tem {paginas} páginas e só a primeira foi lida"));
            }
            let mut vistos = std::collections::HashSet::new();
            for item in itens.iter().filter(|i| !linha_de_saldo(i)) {
                let Some(id) = texto(item, &["nCodLancamento"]) else {
                    ext.avisos.push(format!("extrato do Omie (conta {conta}): lançamento sem nCodLancamento ignorado"));
                    continue;
                };
                if !vistos.insert(id.clone()) {
                    ext.avisos.push(format!("extrato do Omie (conta {conta}): o código {id} veio em mais de uma linha e só a última ficou"));
                }
                let mut payload = item.clone();
                if let Some(o) = payload.as_object_mut() {
                    o.insert("conta".into(), json!(conta));
                }
                // a conta entra no código: os dois lados de uma transferência não se sobrescrevem
                ext.registros.push(RegistroBruto { entidade: LANCAMENTO_CC.into(), id_externo: format!("{conta}:{id}"), payload });
            }
        }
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
        // até hoje: dali para a frente só há previsão
        let ate = (*ate).min(Utc::now().date_naive());
        if *de <= ate {
            let contas = if *cadastros {
                Ok(ext.registros.iter().filter(|r| r.entidade == "conta_corrente").map(|r| r.id_externo.clone()).collect())
            } else {
                self.codigos_das_contas().await
            };
            match contas {
                Ok(contas) => self.extrato(&contas, *de, ate, &mut ext).await,
                Err(e) => ext.avisos.push(format!("extrato do Omie não lido: {e}. Os títulos foram lidos normalmente")),
            }
        }
        Ok(ext)
    }
}

/// Linha do extrato do Omie → movimento com origem "erp"; previsão ainda não aconteceu e fica fora.
fn lancamento_cc(r: &RegistroBruto) -> Result<Vec<Padronizado>, String> {
    let p = &r.payload;
    let erro = |m: &str| format!("extrato do Omie, lançamento {}: {m}", r.id_externo);
    let situacao = texto(p, &["cSituacao"]).unwrap_or_default().to_lowercase();
    if ["previsto", "atrasado"].contains(&situacao.as_str()) {
        return Ok(vec![]);
    }
    let valor = numero(p, &["nValorDocumento"]).ok_or_else(|| erro("sem nValorDocumento"))?;
    let natureza = texto(p, &["cNatureza"]).unwrap_or_default().to_uppercase();
    let tipo = match natureza.as_str() {
        "P" | "D" => "debito",
        "R" | "C" if valor >= 0.0 => "credito",
        "R" | "C" => return Err(erro("natureza de entrada com valor negativo")),
        _ => return Err(erro(&format!("natureza desconhecida '{natureza}'"))),
    };
    let partes: Vec<String> = [&["cOrigem"][..], &["cRazCliente", "cDesCliente"], &["cObservacoes"]].iter().filter_map(|c| texto(p, c)).collect();
    Ok(vec![Padronizado::Movimento(Movimento {
        id_externo: r.id_externo.clone(),
        conta_bancaria: texto(p, &["conta"]),
        data: data(p, &["dDataLancamento"]).ok_or_else(|| erro("sem dDataLancamento"))?,
        tipo: tipo.into(),
        valor: arred2(valor.abs()),
        descricao: (!partes.is_empty()).then(|| partes.join(" - ")),
        origem: "erp".into(),
    })])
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
            documento: texto(p, &["cnpj_cpf"]).map(|d| doc_fiscal(&d)),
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
        LANCAMENTO_CC => lancamento_cc(r)?,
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

    /// Conta 3001 com OFX próprio; os dois lados de uma transferência para a 3002.
    async fn omie_com_extrato(extrato_3001: ResponseTemplate) -> MockServer {
        let s = MockServer::start().await;
        let lista = |chave: &str, itens: Value| ResponseTemplate::new(200).set_body_json(json!({"pagina": 1, "total_de_paginas": 1, chave: itens}));
        for (caminho, resposta) in [
            ("/geral/categorias/", lista("categoria_cadastro", json!([]))),
            ("/geral/clientes/", lista("clientes_cadastro", json!([]))),
            ("/geral/contacorrente/", lista("ListarContasCorrentes", json!([
                {"nCodCC": 3001, "descricao": "Conta corrente", "saldo_inicial": 1000.0, "saldo_data": "01/01/2026"},
                {"nCodCC": 3002, "descricao": "Aplicação"}]))),
            ("/financas/contareceber/", lista("conta_receber_cadastro", json!([
                {"codigo_lancamento_omie": 9001, "valor_documento": 1500.0, "data_emissao": "01/11/2026", "data_vencimento": "10/11/2026",
                 "status_titulo": "RECEBIDO", "id_conta_corrente": 3001}]))),
            ("/financas/contapagar/", lista("conta_pagar_cadastro", json!([]))),
        ] {
            Mock::given(method("POST")).and(path(caminho)).respond_with(resposta).mount(&s).await;
        }
        Mock::given(method("POST")).and(path("/financas/extrato/"))
            .and(body_partial_json(json!({"call": "ListarExtrato", "param": [{"nCodCC": 3001, "dPeriodoInicial": "01/11/2026", "dPeriodoFinal": "30/11/2026"}]})))
            .respond_with(extrato_3001).mount(&s).await;
        Mock::given(method("POST")).and(path("/financas/extrato/")).and(body_partial_json(json!({"param": [{"nCodCC": 3002}]})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"nCodCC": 3002, "listaMovimentos": [
                {"nCodLancamento": 71, "dDataLancamento": "12/11/2026", "nValorDocumento": 400.0, "cNatureza": "R", "cSituacao": "Não conciliado", "cOrigem": "Transferência"}]})))
            .mount(&s).await;
        s
    }

    fn extrato_3001() -> Value {
        json!({"nCodCC": 3001, "nSaldoAnterior": 1000.0, "listaMovimentos": [
            {"nCodLancamento": 1, "dDataLancamento": "01/11/2026", "cDesCliente": "SALDO ANTERIOR", "nValorDocumento": 0, "nSaldo": 1000.0},
            {"nCodLancamento": 70, "dDataLancamento": "10/11/2026", "nValorDocumento": 1500.0, "cNatureza": "R", "cSituacao": "Conciliado", "cOrigem": "Conta Recebida", "cRazCliente": "Cliente A Ltda"},
            {"nCodLancamento": 71, "dDataLancamento": "12/11/2026", "nValorDocumento": -400.0, "cNatureza": "P", "cSituacao": "Não conciliado", "cOrigem": "Transferência"},
            {"nCodLancamento": 72, "dDataLancamento": "13/11/2026", "nValorDocumento": 15.9, "cNatureza": "D", "cObservacoes": "Tarifa"},
            {"nCodLancamento": 73, "dDataLancamento": "28/11/2026", "nValorDocumento": -90.0, "cNatureza": "P", "cSituacao": "Previsto"},
            {"nCodLancamento": 2, "dDataLancamento": "30/11/2026", "cDesCliente": "SALDO", "nValorDocumento": 0, "nSaldo": 2084.1}]})
    }

    fn novembro(cadastros: bool) -> Entrada {
        Entrada::Periodo { de: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(), ate: NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(), cadastros }
    }

    /// Tudo o que decide número ou pendência, para comparar antes e depois do extrato do Omie.
    async fn numeros(pool: &sqlx::SqlitePool, c: i64) -> Value {
        let agora = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(12, 0, 0).unwrap();
        let mut papeis = Vec::new();
        for p in crate::papeis::listar(pool, c, "2026-11").await.unwrap().unwrap_or_default() {
            papeis.push(crate::papeis::detalhe(pool, c, "2026-11", &p.conta).await.unwrap());
        }
        let mut fpa = json!(crate::fpa::leitura(pool, c, "2026-11").await.unwrap());
        fpa.as_object_mut().unwrap().remove("calculado_em_ms");
        json!({
            "caixa": crate::caixa::entrada(pool, c).await.unwrap().map(|e| (e.data_base, e.saldo_centavos)),
            "metricas": crate::metricas::fechamento(pool, c, "2026-11").await.unwrap(),
            "resumo": crate::metricas::resumo(pool, c, Some("2026-11".into())).await.unwrap(),
            "fpa": fpa,
            "papeis": papeis,
            "ajustes": crate::ajustes::candidatos(pool, c, "2026-11", agora.date()).await.unwrap(),
            "pedido": crate::pedidos::rascunho(pool, c, "Escritório").await.unwrap(),
            "checklist": crate::checklist::medir(pool, c, "2026-11", agora).await.unwrap().nao_conciliados,
            "conferencia": crate::conferencia::rodar(pool, c).await.unwrap(),
            "sugestoes": crate::higiene::sugestoes_conciliacao(pool, c, 50).await.unwrap(),
            "conciliados": sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM movimentos_bancarios WHERE lancamento_id IS NOT NULL").fetch_one(pool).await.unwrap(),
            "receitas": sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM lancamentos WHERE tipo = 'receita'").fetch_one(pool).await.unwrap(),
        })
    }

    #[tokio::test]
    async fn extrato_do_omie_nao_concilia_nao_soma_e_nao_duplica() {
        use crate::pipeline::{criar_cliente, criar_fonte, fonte_de_arquivo, ingerir};
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[1; 32]);
        let cli = criar_cliente(&pool, "Exemplo", None, None, None).await.unwrap().id;

        // 1ª vez sem o serviço de extrato no ar: os títulos entram e o motivo vira aviso
        let fora = omie_com_extrato(ResponseTemplate::new(500)).await;
        let f = criar_fonte(&pool, &cofre, cli, "omie", "Omie", Some(&json!({"app_key": "k", "app_secret": "s", "base_url": fora.uri()}))).await.unwrap().id;
        let i = ingerir(&pool, &cofre, f, novembro(true)).await.unwrap();
        assert_eq!((i.status.as_str(), i.padronizados["lancamentos"]), ("sucesso", 1));
        assert!(i.avisos.iter().any(|a| a.contains("conta 3001") && a.contains("HTTP 500")), "{:?}", i.avisos);
        // a conta 3002 respondeu: limpa para medir sem nenhum lançamento do ERP
        sqlx::query("DELETE FROM movimentos_bancarios").execute(&pool).await.unwrap();
        let antes = numeros(&pool, cli).await;

        // com o extrato: 3 lançamentos da conta 3001 e 1 da 3002, sem saldo do dia nem previsão
        let s = omie_com_extrato(ResponseTemplate::new(200).set_body_json(extrato_3001())).await;
        sqlx::query("UPDATE fontes SET config_cifrada = ? WHERE id = ?")
            .bind(cofre.cifrar(&json!({"app_key": "k", "app_secret": "s", "base_url": s.uri()}))).bind(f).execute(&pool).await.unwrap();
        for cadastros in [true, false] {
            let i = ingerir(&pool, &cofre, f, novembro(cadastros)).await.unwrap();
            assert!(i.avisos.is_empty(), "{:?}", i.avisos);
            assert_eq!(i.padronizados["movimentos_erp"], 4);
            assert!(!i.padronizados.contains_key("conciliacoes") && !i.padronizados.contains_key("movimentos_bancarios"));
            let linhas: Vec<(String, f64, String)> = sqlx::query_as("SELECT tipo, valor, origem FROM movimentos_bancarios ORDER BY id_externo").fetch_all(&pool).await.unwrap();
            let erp = |t: &str, v: f64| (t.to_string(), v, "erp".to_string());
            assert_eq!(linhas, vec![erp("credito", 1500.0), erp("debito", 400.0), erp("debito", 15.9), erp("credito", 400.0)], "reenvio não duplica");
            assert_eq!(numeros(&pool, cli).await, antes, "o extrato do ERP não muda número nem pendência");
        }

        // nem à mão, nem direto no banco
        let (mov, lanc): (i64, i64) = sqlx::query_as("SELECT m.id, l.id FROM movimentos_bancarios m, lancamentos l WHERE m.valor = 1500").fetch_one(&pool).await.unwrap();
        let e = crate::higiene::conciliar_manual(&pool, cli, mov, lanc).await.unwrap_err();
        assert!(e.to_string().contains("OFX"), "{e}");
        assert!(sqlx::query("UPDATE movimentos_bancarios SET lancamento_id = ? WHERE id = ?").bind(lanc).bind(mov).execute(&pool).await.is_err());

        // o OFX da mesma conta e período concilia o título e é o único que soma no caixa
        let ofx = "<OFX><BANKACCTFROM><BANKID>001<ACCTID>5678</BANKACCTFROM><STMTTRN><TRNTYPE>CREDIT<DTPOSTED>20261110<TRNAMT>1500.00<FITID>A1</STMTTRN></OFX>";
        let banco = fonte_de_arquivo(&pool, &cofre, cli, "ofx", "Extrato").await.unwrap().id;
        let i = ingerir(&pool, &cofre, banco, Entrada::Arquivo { nome: "e.ofx".into(), bytes: ofx.into() }).await.unwrap();
        assert_eq!((i.padronizados["movimentos_bancarios"], i.padronizados["conciliacoes"]), (1, 1));
        let caixa = crate::caixa::entrada(&pool, cli).await.unwrap().unwrap();
        assert_eq!((caixa.data_base.as_str(), caixa.saldo_centavos), ("2026-11-10", Some(250_000)), "1.000 de abertura + 1.500 do banco");
        let com_ofx = numeros(&pool, cli).await;
        ingerir(&pool, &cofre, f, novembro(false)).await.unwrap();
        assert_eq!(numeros(&pool, cli).await, com_ofx, "sincronizar depois do OFX também não duplica");
    }

    #[test]
    fn linha_estranha_do_extrato_vira_erro_e_nao_palpite() {
        let ler = |p: Value| normalizar(&RegistroBruto { entidade: LANCAMENTO_CC.into(), id_externo: "1:2".into(), payload: p }, &Contexto::default());
        assert!(!linha_de_saldo(&json!({"nValorDocumento": 10.0})), "sem natureza e com valor não some calado");
        assert!(ler(json!({"nValorDocumento": 10.0, "dDataLancamento": "01/11/2026"})).unwrap_err().contains("natureza"));
        assert!(ler(json!({"nValorDocumento": -10.0, "cNatureza": "R", "dDataLancamento": "01/11/2026"})).is_err());
        assert!(ler(json!({"nValorDocumento": 10.0, "cNatureza": "R"})).unwrap_err().contains("dDataLancamento"));
        assert!(ler(json!({"nValorDocumento": 10.0, "cNatureza": "R", "cSituacao": "Previsto"})).unwrap().is_empty());
    }

    #[tokio::test]
    async fn limite_de_consumo_para_na_primeira_conta() {
        let s = MockServer::start().await;
        Mock::given(method("POST")).respond_with(ResponseTemplate::new(429)).expect(1).mount(&s).await;
        let e = ExtratorOmie::novo(json!({"app_key": "k", "app_secret": "s", "base_url": s.uri()})).unwrap();
        let mut ext = Extracao::default();
        let d = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        e.extrato(&["1".into(), "2".into(), "3".into()], d, d, &mut ext).await;
        assert_eq!(ext.avisos.len(), 1);
    }
}
