//! Ferramentas do agente. Cada execução devolve o texto para o modelo e o
//! evento `passo` para a interface.

use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use super::guarda_sql;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ConsultarSql {
    /// Um único comando SELECT (ou WITH ... SELECT) em SQLite sobre as tabelas/views do dicionário de dados.
    pub sql: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CalcularFechamento {
    /// Mês no formato AAAA-MM, por exemplo 2026-11.
    pub competencia: String,
    /// Id do cliente. Obrigatório só quando a conversa é do escritório todo; ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AnalisarFpa {
    /// Mês de referência no formato AAAA-MM, por exemplo 2026-11. A projeção cobre os 3 meses seguintes.
    pub competencia: String,
    /// Id do cliente. Obrigatório só quando a conversa é do escritório todo; ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Conta {
    /// Nome curto do que está sendo calculado, por exemplo "variação da receita".
    pub rotulo: String,
    /// Expressão com números em ponto decimal (1234.56, sem separador de milhar), + - * / ( ) e as funções
    /// soma, media, min, max, abs, arred(x, casas), variacao(atual, base), participacao(parte, todo).
    pub expressao: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Calcular {
    /// Uma ou mais contas; cada uma é calculada pelo motor em Rust.
    pub contas: Vec<Conta>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct VerificarQualidade {
    /// Id do cliente para conversas do escritório todo; null = todos os clientes. Ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ListarFontes {
    /// Id do cliente para conversas do escritório todo; null = todos os clientes. Ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExplicarVariacao {
    /// Mês no formato AAAA-MM; a comparação é com o mês anterior.
    pub competencia: String,
    /// Id do cliente. Obrigatório só quando a conversa é do escritório todo; ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PreverCaixa {
    /// Id do cliente. Obrigatório só quando a conversa é do escritório todo; ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CompararCnae {
    /// Id do cliente. Obrigatório só quando a conversa é do escritório todo; ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CompararNotas {
    /// Mês no formato AAAA-MM, por exemplo 2026-11.
    pub competencia: String,
    /// Id do cliente. Obrigatório só quando a conversa é do escritório todo; ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EstimarDas {
    /// Mês de apuração no formato AAAA-MM, por exemplo 2026-11.
    pub competencia: String,
    /// Id do cliente. Obrigatório só quando a conversa é do escritório todo; ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
    /// Folha de salários dos mesmos 12 meses do RBT12, em reais, quando o usuário informar. null = somar das categorias de folha.
    pub folha_12m: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AjusteCenario {
    /// Grupo da DRE: receita_bruta, deducoes, custos, despesas_operacionais, despesas_financeiras, outras_receitas ou impostos.
    pub grupo: String,
    /// Variação percentual em fração (0.10 = +10%, -0.05 = -5%). null = sem variação percentual.
    pub pct: Option<f64>,
    /// Valor em reais somado ao grupo (positivo aumenta o grupo). null = sem valor fixo.
    pub valor: Option<f64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SimularCenario {
    /// Mês base da simulação, AAAA-MM.
    pub competencia: String,
    /// Id do cliente. Obrigatório só quando a conversa é do escritório todo; ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
    /// Variação da receita bruta em fração (0.10 = +10%). null = receita igual.
    pub receita_pct: Option<f64>,
    /// Se deduções e custos acompanham a variação de receita (custos variáveis). null = sim.
    pub custos_acompanham_receita: Option<bool>,
    /// Ajustes adicionais por grupo da DRE.
    pub ajustes: Vec<AjusteCenario>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProporReclassificacao {
    /// Id do cliente. Obrigatório só na conversa do escritório todo.
    pub cliente_id: Option<i64>,
    /// Id da categoria (tabela categorias) a mover.
    pub categoria_id: i64,
    /// Grupo da DRE de destino: receita_bruta, deducoes, custos, despesas_operacionais, receitas_financeiras, despesas_financeiras, impostos_sobre_lucro, outras_receitas, outras_despesas ou nao_operacional.
    pub grupo: String,
    /// Por que mover, em uma ou duas frases, citando o que nos dados levou à proposta.
    pub motivo: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProporPedidoAoCliente {
    /// Id do cliente. Obrigatório só na conversa do escritório todo.
    pub cliente_id: Option<i64>,
    /// Assunto curto do pedido (até 140 caracteres).
    pub assunto: String,
    /// Texto do pedido ao cliente, cordial e objetivo, listando o que falta.
    pub corpo: String,
    /// Por que pedir.
    pub motivo: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProporIgnorarDuplicidade {
    /// Id do cliente. Obrigatório só na conversa do escritório todo.
    pub cliente_id: Option<i64>,
    /// Id do lançamento que sai dos cálculos.
    pub ignorar: i64,
    /// Id do lançamento que fica.
    pub manter: i64,
    /// Por que parece duplicado (mesmo valor, data próxima, fontes diferentes…).
    pub motivo: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProporGerarFechamento {
    /// Id do cliente. Obrigatório só na conversa do escritório todo.
    pub cliente_id: Option<i64>,
    /// Mês no formato AAAA-MM.
    pub competencia: String,
    /// Por que gerar agora.
    pub motivo: String,
}

pub const FERRAMENTAS_DE_PROPOSTA: [&str; 4] = ["propor_reclassificacao", "propor_pedido_ao_cliente", "propor_ignorar_duplicidade", "propor_gerar_fechamento"];

/// Entrada de uma ferramenta `propor_*` → (cliente pedido, ação, motivo).
fn acao_proposta(nome: &str, entrada: &Value) -> Result<(Option<i64>, crate::acoes::Acao, String), String> {
    use crate::acoes::Acao;
    let invalida = |e: serde_json::Error| format!("entrada inválida: {e}");
    Ok(match nome {
        "propor_reclassificacao" => {
            let e: ProporReclassificacao = serde_json::from_value(entrada.clone()).map_err(invalida)?;
            (e.cliente_id, Acao::ReclassificarConta { categoria_id: e.categoria_id, grupo: e.grupo }, e.motivo)
        }
        "propor_pedido_ao_cliente" => {
            let e: ProporPedidoAoCliente = serde_json::from_value(entrada.clone()).map_err(invalida)?;
            (e.cliente_id, Acao::PedirAoCliente { assunto: e.assunto, corpo: e.corpo, itens: vec![] }, e.motivo)
        }
        "propor_ignorar_duplicidade" => {
            let e: ProporIgnorarDuplicidade = serde_json::from_value(entrada.clone()).map_err(invalida)?;
            (e.cliente_id, Acao::IgnorarDuplicidade { ignorar: e.ignorar, manter: e.manter }, e.motivo)
        }
        _ => {
            let e: ProporGerarFechamento = serde_json::from_value(entrada.clone()).map_err(invalida)?;
            (e.cliente_id, Acao::GerarFechamento { competencia: e.competencia }, e.motivo)
        }
    })
}

async fn propor(pool: &SqlitePool, escopo: &super::Escopo, nome: &str, entrada: &Value) -> Execucao {
    let Some(p) = &escopo.proponente else {
        return erro(nome, entrada, "propostas de ação só na conversa de usuários do escritório".into());
    };
    let (pedido, acao, motivo) = match acao_proposta(nome, entrada) {
        Ok(x) => x,
        Err(m) => return erro(nome, entrada, m),
    };
    let cliente = match escopo.resolver(pedido) {
        Ok(c) => c,
        Err(m) => return erro(nome, entrada, m),
    };
    let origem = crate::acoes::Origem { escritorio_id: p.escritorio_id, origem: "chat", referencia: p.referencia.clone(), criada_por: Some(&p.nome) };
    match crate::acoes::propor(pool, &origem, cliente, &acao, Some(&motivo)).await {
        Ok(prop) => {
            let resumo = format!("proposta {} aguardando aprovação: {}", prop.id, prop.resumo);
            Execucao {
                para_modelo: json!({"proposta_id": prop.id, "estado": "pendente", "resumo": prop.resumo,
                    "aviso": "Nada foi executado. O contador precisa aprovar na tela; diga isso na resposta."}).to_string(),
                erro: false,
                passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo, "proposta": prop}),
                sql_executado: None,
                resumo,
            }
        }
        Err(m) => erro(nome, entrada, format!("proposta recusada pela validação: {m}")),
    }
}

pub struct Execucao {
    /// Conteúdo devolvido ao modelo (JSON em texto).
    pub para_modelo: String,
    pub erro: bool,
    /// Evento `passo` do contrato.
    pub passo: Value,
    /// SQL efetivamente executado (auditoria).
    pub sql_executado: Option<String>,
    pub resumo: String,
}

fn erro(ferramenta: &str, entrada: &Value, msg: String) -> Execucao {
    Execucao {
        para_modelo: msg.clone(),
        erro: true,
        passo: json!({"ferramenta": ferramenta, "entrada": entrada, "resumo": format!("erro: {msg}")}),
        sql_executado: None,
        resumo: format!("erro: {msg}"),
    }
}

pub async fn executar(
    pool: &SqlitePool,
    pool_leitura: &SqlitePool,
    escopo: &super::Escopo,
    nome: &str,
    entrada: &Value,
) -> Execucao {
    if FERRAMENTAS_DE_PROPOSTA.contains(&nome) {
        return propor(pool, escopo, nome, entrada).await;
    }
    match nome {
        "consultar_sql" => {
            let Ok(e) = serde_json::from_value::<ConsultarSql>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe {\"sql\": \"...\"}".into());
            };
            match guarda_sql::executar(pool_leitura, &e.sql, &escopo.clientes_sql()).await {
                Ok(r) => {
                    let n = r.linhas.len();
                    let resumo = if r.truncado {
                        format!("{n} linhas (resultado truncado)")
                    } else if n == 1 {
                        "1 linha".to_string()
                    } else {
                        format!("{n} linhas")
                    };
                    let para_modelo = json!({
                        "colunas": r.colunas, "linhas": r.linhas, "total_linhas": n,
                        "truncado": r.truncado,
                    })
                    .to_string();
                    let passo = json!({
                        "ferramenta": nome, "entrada": entrada, "resumo": resumo,
                        "sql": e.sql, "colunas": r.colunas,
                        "linhas": r.linhas.iter().take(50).collect::<Vec<_>>(),
                    });
                    Execucao { para_modelo, erro: false, passo, sql_executado: Some(r.sql), resumo }
                }
                Err(msg) => {
                    let mut ex = erro(nome, entrada, msg);
                    ex.passo["sql"] = json!(e.sql);
                    ex
                }
            }
        }
        "calcular_fechamento" => {
            let Ok(e) = serde_json::from_value::<CalcularFechamento>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe {\"competencia\": \"AAAA-MM\"}".into());
            };
            if dados::util::parse_competencia(&e.competencia).is_none() {
                return erro(nome, entrada, "competência inválida; use AAAA-MM".into());
            }
            let cliente = match escopo.resolver(e.cliente_id) {
                Ok(c) => c,
                Err(m) => return erro(nome, entrada, m),
            };
            match dados::metricas::fechamento(pool, cliente, &e.competencia).await {
                Ok(m) => {
                    let resumo = format!(
                        "Fechamento {}: resultado {}",
                        e.competencia,
                        dados::util::formatar_reais(m.resultado)
                    );
                    Execucao {
                        para_modelo: serde_json::to_string(&m).unwrap_or_default(),
                        erro: false,
                        passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo}),
                        sql_executado: None,
                        resumo,
                    }
                }
                Err(err) => erro(nome, entrada, format!("falha ao calcular: {err}")),
            }
        }
        "analisar_fpa" => {
            let Ok(e) = serde_json::from_value::<AnalisarFpa>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe {\"competencia\": \"AAAA-MM\"}".into());
            };
            if dados::util::parse_competencia(&e.competencia).is_none() {
                return erro(nome, entrada, "competência inválida; use AAAA-MM".into());
            }
            let cliente = match escopo.resolver(e.cliente_id) {
                Ok(c) => c,
                Err(m) => return erro(nome, entrada, m),
            };
            match dados::fpa::leitura(pool, cliente, &e.competencia).await {
                Ok(l) => {
                    let resumo = format!(
                        "FP&A {}: resultado {} ({} do orçado)",
                        e.competencia,
                        dados::util::formatar_reais(l.totais.resultado_realizado),
                        dados::util::formatar_reais(l.totais.desvio_resultado)
                    );
                    Execucao {
                        para_modelo: serde_json::to_string(&l).unwrap_or_default(),
                        erro: false,
                        passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo}),
                        sql_executado: None,
                        resumo,
                    }
                }
                Err(err) => erro(nome, entrada, format!("falha ao analisar: {err}")),
            }
        }
        "calcular" => {
            let Ok(e) = serde_json::from_value::<Calcular>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe {\"contas\": [{\"rotulo\": \"...\", \"expressao\": \"...\"}]}".into());
            };
            if e.contas.is_empty() || e.contas.len() > 50 {
                return erro(nome, entrada, "envie de 1 a 50 contas".into());
            }
            let itens: Vec<(String, String)> = e.contas.into_iter().map(|c| (c.rotulo, c.expressao)).collect();
            let r = dados::calculadora::avaliar_lote(&itens);
            let falhas = r.iter().filter(|x| x.erro.is_some()).count();
            let resumo = if falhas == 0 {
                format!("{} pelo motor", dados::util::qtd(r.len(), "conta feita", "contas feitas"))
            } else {
                format!("{}, {falhas} com erro", dados::util::qtd(r.len(), "conta", "contas"))
            };
            Execucao {
                para_modelo: json!({"resultados": r}).to_string(),
                erro: falhas == r.len(),
                passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo, "resultados": r}),
                sql_executado: None,
                resumo,
            }
        }
        "verificar_qualidade" => {
            let e = serde_json::from_value::<VerificarQualidade>(entrada.clone()).unwrap_or(VerificarQualidade { cliente_id: None });
            let filtro = match escopo.filtro(e.cliente_id) {
                Ok(f) => f,
                Err(m) => return erro(nome, entrada, m),
            };
            match qualidade(pool, filtro).await.map(|v| filtrar_qualidade(v, escopo)) {
                Ok(v) => {
                    let resumo = format!("{} verificações de qualidade", v.as_array().map(|a| a.len()).unwrap_or(0));
                    Execucao {
                        para_modelo: v.to_string(),
                        erro: false,
                        passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo}),
                        sql_executado: None,
                        resumo,
                    }
                }
                Err(err) => erro(nome, entrada, format!("falha na verificação: {err}")),
            }
        }
        "listar_fontes" => {
            let e = serde_json::from_value::<ListarFontes>(entrada.clone()).unwrap_or(ListarFontes { cliente_id: None });
            let filtro = match escopo.filtro(e.cliente_id) {
                Ok(f) => f,
                Err(m) => return erro(nome, entrada, m),
            };
            match fontes(pool, filtro).await.map(|v| filtrar_lista(v, escopo)) {
                Ok(v) => {
                    let resumo = format!("{} fontes", v.as_array().map(|a| a.len()).unwrap_or(0));
                    Execucao {
                        para_modelo: v.to_string(),
                        erro: false,
                        passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo}),
                        sql_executado: None,
                        resumo,
                    }
                }
                Err(err) => erro(nome, entrada, format!("falha ao listar fontes: {err}")),
            }
        }
        "explicar_variacao" => {
            let Ok(e) = serde_json::from_value::<ExplicarVariacao>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe {\"competencia\": \"AAAA-MM\"}".into());
            };
            let cliente = match escopo.resolver(e.cliente_id) {
                Ok(c) => c,
                Err(m) => return erro(nome, entrada, m),
            };
            // escritório: com a memória (anotações do contador e resultado sem o que não se repete)
            let com_memoria = if escopo.proponente.is_some() {
                dados::memoria::por_que_com_memoria(pool, cliente, &e.competencia).await
            } else {
                dados::causas::por_que_mudou(pool, cliente, &e.competencia)
                    .await
                    .map(|o| o.map(|base| dados::memoria::PorQueComMemoria { base, anotacoes: vec![], anteriores: vec![], sem_nao_recorrentes: None }))
            };
            match com_memoria {
                Ok(Some(m)) => {
                    let p = &m.base;
                    let resumo = format!("{} causas; variação {}", p.causas.len(), dados::util::formatar_reais(p.variacao));
                    let para_modelo = if escopo.proponente.is_some() {
                        serde_json::to_string(&m)
                    } else {
                        serde_json::to_string(p)
                    };
                    Execucao {
                        para_modelo: para_modelo.unwrap_or_default(),
                        erro: false,
                        passo: json!({
                            "ferramenta": nome,
                            "entrada": entrada,
                            "resumo": resumo,
                            "colunas": ["causa", "efeito no resultado"],
                            "linhas": p.causas.iter().map(|c| json!([c.titulo, c.efeito])).collect::<Vec<_>>(),
                        }),
                        sql_executado: None,
                        resumo,
                    }
                }
                Ok(None) => erro(nome, entrada, "competência inválida; use AAAA-MM".into()),
                Err(err) => erro(nome, entrada, format!("falha ao explicar a variação: {err}")),
            }
        }
        "comparar_cnae" => {
            let Ok(e) = serde_json::from_value::<CompararCnae>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe {\"cliente_id\": 1} na conversa do escritório".into());
            };
            let cliente = match escopo.resolver(e.cliente_id) {
                Ok(c) => c,
                Err(m) => return erro(nome, entrada, m),
            };
            match dados::benchmark::comparar(pool, cliente).await {
                Ok(Some(b)) => {
                    let resumo = b.benchmark.resumo.clone();
                    let linhas: Vec<Value> = b
                        .benchmark
                        .indicadores
                        .iter()
                        .map(|i| json!([i.rotulo, i.empresa, i.mediana, i.impacto_mensal]))
                        .collect();
                    Execucao {
                        para_modelo: serde_json::to_string(&b).unwrap_or_default(),
                        erro: false,
                        passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo,
                                      "colunas": ["indicador", "empresa", "mediana do grupo", "ganho/mês na mediana"], "linhas": linhas}),
                        sql_executado: None,
                        resumo,
                    }
                }
                Ok(None) => erro(nome, entrada, "cliente não encontrado".into()),
                Err(err) => erro(nome, entrada, format!("falha na comparação: {err}")),
            }
        }
        "prever_caixa" => {
            let Ok(e) = serde_json::from_value::<PreverCaixa>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe {\"cliente_id\": 1} na conversa do escritório".into());
            };
            let cliente = match escopo.resolver(e.cliente_id) {
                Ok(c) => c,
                Err(m) => return erro(nome, entrada, m),
            };
            match dados::caixa::previsao(pool, cliente).await {
                Ok(Some(p)) => {
                    let resumo = p.resumo.clone();
                    // para a IA: as semanas sem a lista de itens (os maiores vão no resumo de cada semana)
                    let semanas: Vec<_> = p
                        .semanas
                        .iter()
                        .map(|w| {
                            let mut itens = w.itens.clone();
                            itens.sort_by(|a, b| b.valor.total_cmp(&a.valor));
                            json!({"semana": w.semana, "inicio": w.inicio, "entradas": w.entradas, "saidas": w.saidas,
                                   "saldo_final": w.saldo_final, "maiores": itens.into_iter().take(3).collect::<Vec<_>>()})
                        })
                        .collect();
                    let para_modelo = json!({"data_base": p.data_base, "tem_saldo": p.tem_saldo, "saldo_atual": p.saldo_atual,
                        "menor_saldo": p.menor_saldo, "semana_menor": p.semana_menor, "primeira_negativa": p.primeira_negativa,
                        "falta": p.falta, "total_duvidoso": p.total_duvidoso, "resumo": p.resumo, "alavancas": p.alavancas,
                        "premissas": p.premissas, "semanas": semanas});
                    Execucao {
                        para_modelo: para_modelo.to_string(),
                        erro: false,
                        passo: json!({
                            "ferramenta": nome,
                            "entrada": entrada,
                            "resumo": resumo,
                            "colunas": ["semana", "entradas", "saídas", "saldo no fim"],
                            "linhas": p.semanas.iter().map(|w| json!([w.inicio, w.entradas, w.saidas, w.saldo_final])).collect::<Vec<_>>(),
                        }),
                        sql_executado: None,
                        resumo,
                    }
                }
                Ok(None) => erro(nome, entrada, "sem extrato nem pagamentos lançados: não há base para prever o caixa".into()),
                Err(err) => erro(nome, entrada, format!("falha ao prever o caixa: {err}")),
            }
        }
        "comparar_notas" => {
            let Ok(e) = serde_json::from_value::<CompararNotas>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe {\"competencia\": \"AAAA-MM\"}".into());
            };
            let cliente = match escopo.resolver(e.cliente_id) {
                Ok(c) => c,
                Err(m) => return erro(nome, entrada, m),
            };
            match dados::notas::do_mes(pool, cliente, &e.competencia).await {
                Ok(Some(d)) => {
                    let r = &d.resumo;
                    let reais = |c: i64| dados::util::formatar_reais(c as f64 / 100.0);
                    let resumo = format!("Notas {}: {} em notas, {} de receita, diferença {}", e.competencia, reais(r.notas_centavos), reais(r.receita_centavos), reais(r.diferenca_centavos));
                    Execucao {
                        para_modelo: serde_json::to_string(&d.para_ia()).unwrap_or_default(),
                        erro: false,
                        passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo}),
                        sql_executado: None,
                        resumo,
                    }
                }
                Ok(None) => erro(nome, entrada, "competência inválida; use AAAA-MM".into()),
                Err(err) => erro(nome, entrada, format!("não foi possível comparar: {err}")),
            }
        }
        "estimar_das" => {
            let Ok(e) = serde_json::from_value::<EstimarDas>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe {\"competencia\": \"AAAA-MM\"}".into());
            };
            let cliente = match escopo.resolver(e.cliente_id) {
                Ok(c) => c,
                Err(m) => return erro(nome, entrada, m),
            };
            match dados::simples::estimar(pool, cliente, &e.competencia, e.folha_12m).await {
                Ok(d) => {
                    // com notas item a item, a IA recebe também a conta com as receitas separadas
                    let separado = dados::segregacao::painel(pool, cliente, &e.competencia).await.ok().flatten().map(|p| p.para_ia());
                    let resumo = format!(
                        "DAS estimado {}: {} (Anexo {}, alíquota efetiva {:.2}%)",
                        e.competencia,
                        dados::util::formatar_reais(d.das_estimado),
                        d.anexo_aplicado,
                        d.aliquota_efetiva * 100.0
                    );
                    let mut para_modelo = serde_json::to_value(&d).unwrap_or_default();
                    if let Some(p) = separado {
                        para_modelo["receitas_separadas"] = json!(p);
                    }
                    Execucao {
                        para_modelo: para_modelo.to_string(),
                        erro: false,
                        passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo}),
                        sql_executado: None,
                        resumo,
                    }
                }
                Err(err) => erro(nome, entrada, format!("não foi possível estimar: {err}")),
            }
        }
        "simular_cenario" => {
            let Ok(e) = serde_json::from_value::<SimularCenario>(entrada.clone()) else {
                return erro(nome, entrada, "entrada inválida: informe competencia, receita_pct, custos_acompanham_receita e ajustes".into());
            };
            let cliente = match escopo.resolver(e.cliente_id) {
                Ok(c) => c,
                Err(m) => return erro(nome, entrada, m),
            };
            let cenario = dados::simulacao::Cenario {
                receita_pct: e.receita_pct,
                custos_acompanham_receita: e.custos_acompanham_receita,
                ajustes: e
                    .ajustes
                    .into_iter()
                    .map(|a| dados::simulacao::AjusteGrupo { grupo: a.grupo, pct: a.pct, valor: a.valor })
                    .collect(),
            };
            match dados::simulacao::simular(pool, cliente, &e.competencia, &cenario).await {
                Ok(s) => {
                    let resumo = format!(
                        "Cenário {}: resultado {} → {}",
                        e.competencia,
                        dados::util::formatar_reais(s.resultado_base),
                        dados::util::formatar_reais(s.resultado_simulado)
                    );
                    Execucao {
                        para_modelo: serde_json::to_string(&s).unwrap_or_default(),
                        erro: false,
                        passo: json!({"ferramenta": nome, "entrada": entrada, "resumo": resumo}),
                        sql_executado: None,
                        resumo,
                    }
                }
                Err(err) => erro(nome, entrada, format!("não foi possível simular: {err}")),
            }
        }
        outro => erro(outro, entrada, format!("ferramenta desconhecida: {outro}")),
    }
}

/// Mantém só itens de clientes do escopo (lista com `cliente_id`).
fn filtrar_lista(v: Value, escopo: &super::Escopo) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.into_iter().filter(|x| x["cliente_id"].as_i64().is_some_and(|c| escopo.ve(c))).collect()),
        outro => outro,
    }
}

/// Verificações de qualidade: remove clientes fora do escopo e recalcula o total por verificação.
fn filtrar_qualidade(v: Value, escopo: &super::Escopo) -> Value {
    match v {
        Value::Array(a) => Value::Array(
            a.into_iter()
                .map(|mut item| {
                    let por = filtrar_lista(item["por_cliente"].take(), escopo);
                    let total: i64 = por.as_array().map(|x| x.iter().filter_map(|c| c["qtd"].as_i64()).sum()).unwrap_or(0);
                    item["por_cliente"] = por;
                    item["total"] = json!(total);
                    item
                })
                .collect(),
        ),
        outro => outro,
    }
}

/// Verificações de qualidade (por cliente), com exemplos.
pub async fn qualidade(pool: &SqlitePool, cliente_id: Option<i64>) -> Result<Value, sqlx::Error> {
    // (nome, descrição, SQL de contagem, SQL de exemplos); `?1` = cliente_id ou NULL
    let checagens: &[(&str, &str, &str)] = &[
        (
            "lancamentos_sem_categoria",
            "Lançamentos não cancelados sem categoria (entram como não classificados na DRE)",
            "SELECT l.cliente_id, COUNT(*) AS qtd, SUM(CAST(ROUND(l.valor * 100) AS INTEGER)) / 100.0 AS valor,
                    group_concat(l.descricao || ' (' || l.data_competencia || ')', '; ') AS exemplos
             FROM lancamentos l WHERE l.categoria_id IS NULL AND l.status <> 'cancelado'
               AND (?1 IS NULL OR l.cliente_id = ?1) GROUP BY l.cliente_id",
        ),
        (
            "movimentos_nao_conciliados",
            "Movimentos do extrato sem lançamento correspondente",
            "SELECT m.cliente_id, COUNT(*) AS qtd, SUM(CAST(ROUND(m.valor * 100) AS INTEGER)) / 100.0 AS valor,
                    group_concat(m.data || ' ' || m.tipo || ' ' || m.valor || ' ' || COALESCE(m.descricao, ''), '; ') AS exemplos
             FROM movimentos_bancarios m WHERE m.origem = 'banco' AND m.lancamento_id IS NULL
               AND (?1 IS NULL OR m.cliente_id = ?1) GROUP BY m.cliente_id",
        ),
        (
            "duplicidades_suspeitas",
            "Lançamentos com mesmo tipo, valor, data de competência e contraparte",
            "SELECT cliente_id, SUM(n - 1) AS qtd, SUM((n - 1) * CAST(ROUND(valor * 100) AS INTEGER)) / 100.0 AS valor,
                    group_concat(data_competencia || ' ' || valor || ' ' || COALESCE(descricao, ''), '; ') AS exemplos
             FROM (SELECT cliente_id, tipo, valor, data_competencia, contraparte_id, MAX(descricao) AS descricao, COUNT(*) AS n
                   FROM lancamentos WHERE status <> 'cancelado' AND (?1 IS NULL OR cliente_id = ?1)
                   GROUP BY cliente_id, tipo, valor, data_competencia, contraparte_id HAVING COUNT(*) > 1)
             GROUP BY cliente_id",
        ),
        (
            "quitados_sem_conta",
            "Títulos quitados sem conta bancária informada",
            "SELECT cliente_id, COUNT(*) AS qtd, SUM(CAST(ROUND(valor * 100) AS INTEGER)) / 100.0 AS valor,
                    group_concat(descricao || ' (' || data_pagamento || ')', '; ') AS exemplos
             FROM lancamentos WHERE status = 'quitado' AND conta_bancaria_id IS NULL
               AND (?1 IS NULL OR cliente_id = ?1) GROUP BY cliente_id",
        ),
        (
            "titulos_vencidos",
            "Títulos em aberto com vencimento já passado (hoje)",
            "SELECT cliente_id, COUNT(*) AS qtd, SUM(CAST(ROUND(valor * 100) AS INTEGER)) / 100.0 AS valor,
                    group_concat(tipo || ' ' || COALESCE(contraparte, '?') || ' ' || valor || ' venc. ' || data_vencimento, '; ') AS exemplos
             FROM vw_titulos_abertos WHERE dias_atraso > 0 AND (?1 IS NULL OR cliente_id = ?1) GROUP BY cliente_id",
        ),
    ];
    let mut saida = Vec::new();
    for (nome, descricao, sql) in checagens {
        let linhas: Vec<(i64, i64, Option<f64>, Option<String>)> =
            sqlx::query_as(*sql).bind(cliente_id).fetch_all(pool).await?;
        let por_cliente: Vec<Value> = linhas
            .into_iter()
            .map(|(c, q, v, ex)| {
                let ex: String = ex.unwrap_or_default().chars().take(600).collect();
                json!({"cliente_id": c, "qtd": q, "valor": v.unwrap_or(0.0), "exemplos": ex})
            })
            .collect();
        let total: i64 = por_cliente.iter().filter_map(|v| v["qtd"].as_i64()).sum();
        saida.push(json!({"verificacao": nome, "descricao": descricao, "total": total, "por_cliente": por_cliente}));
    }
    Ok(Value::Array(saida))
}

/// (fonte, cliente, nome do cliente, tipo, status, última ingestão, brutos, lançamentos, movimentos do banco, movimentos do ERP, notas)
type LinhaFonte = (i64, i64, String, String, String, Option<String>, i64, i64, i64, i64, i64);

/// Fontes, últimas ingestões e volumes por camada.
pub async fn fontes(pool: &SqlitePool, cliente_id: Option<i64>) -> Result<Value, sqlx::Error> {
    let linhas: Vec<LinhaFonte> = sqlx::query_as(
        "SELECT f.id, f.cliente_id, c.nome, f.tipo, f.status, f.ultima_ingestao,
                (SELECT COUNT(*) FROM registros_brutos r WHERE r.fonte_id = f.id),
                (SELECT COUNT(*) FROM lancamentos l WHERE l.fonte_id = f.id),
                (SELECT COUNT(*) FROM movimentos_bancarios m WHERE m.fonte_id = f.id AND m.origem = 'banco'),
                (SELECT COUNT(*) FROM movimentos_bancarios m WHERE m.fonte_id = f.id AND m.origem = 'erp'),
                (SELECT COUNT(*) FROM notas_fiscais n WHERE n.fonte_id = f.id)
         FROM fontes f JOIN clientes c ON c.id = f.cliente_id
         WHERE (?1 IS NULL OR f.cliente_id = ?1) ORDER BY f.cliente_id, f.id",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    let mut saida = Vec::new();
    for (id, cli, cli_nome, tipo, status, ultima, brutos, lanc, movs, movs_erp, nfs) in linhas {
        let ultima_ing: Option<(String, String, i64, i64, Option<String>)> = sqlx::query_as(
            "SELECT status, iniciada_em, brutos_novos, brutos_iguais, erro FROM ingestoes WHERE fonte_id = ? ORDER BY id DESC LIMIT 1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await?;
        saida.push(json!({
            "fonte_id": id, "cliente_id": cli, "cliente": cli_nome, "tipo": tipo, "status": status,
            "ultima_ingestao": ultima,
            "camada_bruta": {"registros": brutos},
            "camada_padronizada": {"lancamentos": lanc, "movimentos_bancarios": movs, "movimentos_erp": movs_erp, "notas_fiscais": nfs},
            "ultima_execucao": ultima_ing.map(|(s, em, n, i, e)| json!({"status": s, "em": em, "brutos_novos": n, "brutos_iguais": i, "erro": e})),
        }));
    }
    Ok(Value::Array(saida))
}
