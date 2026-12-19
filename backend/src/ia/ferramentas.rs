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
pub struct EstimarDas {
    /// Mês de apuração no formato AAAA-MM, por exemplo 2026-11.
    pub competencia: String,
    /// Id do cliente. Obrigatório só quando a conversa é do escritório todo; ignorado quando a conversa já é de um cliente.
    pub cliente_id: Option<i64>,
    /// Folha de salários dos 12 meses anteriores, em reais, quando o usuário informar. null = somar das categorias de folha.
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
                format!("{} conta(s) feitas pelo motor", r.len())
            } else {
                format!("{} conta(s), {falhas} com erro", r.len())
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
                    let resumo = format!(
                        "DAS estimado {}: {} (Anexo {}, alíquota efetiva {:.2}%)",
                        e.competencia,
                        dados::util::formatar_reais(d.das_estimado),
                        d.anexo_aplicado,
                        d.aliquota_efetiva * 100.0
                    );
                    Execucao {
                        para_modelo: serde_json::to_string(&d).unwrap_or_default(),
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
             FROM movimentos_bancarios m WHERE m.lancamento_id IS NULL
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

/// (fonte, cliente, nome do cliente, tipo, status, última ingestão, brutos, lançamentos, movimentos, notas)
type LinhaFonte = (i64, i64, String, String, String, Option<String>, i64, i64, i64, i64);

/// Fontes, últimas ingestões e volumes por camada.
pub async fn fontes(pool: &SqlitePool, cliente_id: Option<i64>) -> Result<Value, sqlx::Error> {
    let linhas: Vec<LinhaFonte> = sqlx::query_as(
        "SELECT f.id, f.cliente_id, c.nome, f.tipo, f.status, f.ultima_ingestao,
                (SELECT COUNT(*) FROM registros_brutos r WHERE r.fonte_id = f.id),
                (SELECT COUNT(*) FROM lancamentos l WHERE l.fonte_id = f.id),
                (SELECT COUNT(*) FROM movimentos_bancarios m WHERE m.fonte_id = f.id),
                (SELECT COUNT(*) FROM notas_fiscais n WHERE n.fonte_id = f.id)
         FROM fontes f JOIN clientes c ON c.id = f.cliente_id
         WHERE (?1 IS NULL OR f.cliente_id = ?1) ORDER BY f.cliente_id, f.id",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    let mut saida = Vec::new();
    for (id, cli, cli_nome, tipo, status, ultima, brutos, lanc, movs, nfs) in linhas {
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
            "camada_padronizada": {"lancamentos": lanc, "movimentos_bancarios": movs, "notas_fiscais": nfs},
            "ultima_execucao": ultima_ing.map(|(s, em, n, i, e)| json!({"status": s, "em": em, "brutos_novos": n, "brutos_iguais": i, "erro": e})),
        }));
    }
    Ok(Value::Array(saida))
}
