//! Métricas determinísticas (SQL) do painel e do fechamento mensal.
//! A IA nunca calcula números: ela só explica o que sai daqui.
//!
//! Convenção: `margem`, `variacao_pct` e `participacao` são FRAÇÕES
//! (0.12 = 12%). `variacao_pct` é `null` quando o valor anterior é zero.

use std::collections::HashMap;

use sqlx::SqlitePool;

pub use motor::metricas::*;
use crate::util::{arred2, competencia_anterior, fim_do_mes, intervalo_mes, iso, parse_competencia, somar_meses};

/// [início, fim) das datas do mês; competência inválida vira um intervalo vazio.
fn mes(c: &str) -> (String, String) {
    intervalo_mes(c).unwrap_or_default()
}

/// Último mês com lançamentos do cliente (competência).
pub async fn ultima_competencia(pool: &SqlitePool, cliente_id: i64) -> Result<Option<String>, sqlx::Error> {
    // ORDER BY ... LIMIT 1 percorre o índice (cliente, data) de trás para frente
    sqlx::query_scalar(
        "SELECT substr(data_competencia, 1, 7) FROM lancamentos WHERE cliente_id = ? AND status <> 'cancelado'
         ORDER BY data_competencia DESC LIMIT 1",
    )
        .bind(cliente_id)
        .fetch_optional(pool)
        .await
}

/// Competência padrão do painel: o último mês FECHADO com dados. O mês
/// corrente ainda está em andamento e daria uma leitura parcial (e enganosa).
pub async fn competencia_padrao(pool: &SqlitePool, cliente_id: i64) -> Result<String, sqlx::Error> {
    let atual = crate::util::competencia_de(chrono::Local::now().date_naive());
    let fechada: Option<String> = sqlx::query_scalar(
        "SELECT substr(data_competencia, 1, 7) FROM lancamentos
         WHERE cliente_id = ? AND status <> 'cancelado' AND data_competencia < ?
         ORDER BY data_competencia DESC LIMIT 1",
    )
    .bind(cliente_id)
    .bind(format!("{atual}-01"))
    .fetch_optional(pool)
    .await?;
    match fechada {
        Some(c) => Ok(c),
        None => Ok(ultima_competencia(pool, cliente_id).await?.unwrap_or(atual)),
    }
}

/// Receita e despesa por competência (exclui cancelados e não operacionais).
async fn receita_despesa(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<(f64, f64), sqlx::Error> {
    let (r, d): (f64, f64) = sqlx::query_as(
        "SELECT COALESCE(SUM(CASE WHEN a.tipo = 'receita' THEN a.centavos END), 0) / 100.0,
                COALESCE(SUM(CASE WHEN a.tipo = 'despesa' THEN a.centavos END), 0) / 100.0
         FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia = ? AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_one(pool)
    .await?;
    Ok((arred2(r), arred2(d)))
}

/// Entradas e saídas do mês, sem a transferência entre contas da empresa. Desconta dos dois lados
/// só o que aparece nos dois (a menor das pontas): o saldo não muda e ponta sem par continua contando.
async fn caixa(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<(f64, f64), sqlx::Error> {
    // mesma regra de vw_fluxo_caixa_mensal, por intervalo de data_pagamento (indexado)
    let (e, s): (f64, f64) = sqlx::query_as(
        "SELECT (e - MIN(te, ts)) / 100.0, (s - MIN(te, ts)) / 100.0 FROM (
            SELECT COALESCE(SUM(CASE WHEN tipo = 'receita' THEN c END), 0) AS e, COALESCE(SUM(CASE WHEN tipo = 'despesa' THEN c END), 0) AS s,
                   COALESCE(SUM(CASE WHEN tipo = 'receita' AND t THEN c END), 0) AS te, COALESCE(SUM(CASE WHEN tipo = 'despesa' AND t THEN c END), 0) AS ts
            FROM (SELECT tipo, CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) AS c,
                         categoria_id IN (SELECT id FROM categorias WHERE cliente_id = ?1 AND grupo_dre = 'nao_operacional' AND nome LIKE '%transfer%') AS t
                  FROM lancamentos WHERE cliente_id = ?1 AND data_pagamento >= ?2 AND data_pagamento < ?3 AND status = 'quitado'))",
    )
    .bind(cliente_id)
    .bind(mes(competencia).0)
    .bind(mes(competencia).1)
    .fetch_one(pool)
    .await?;
    Ok((arred2(e), arred2(s)))
}

/// Vencidos no fim do mês (ou hoje, se o mês está em curso): títulos com
/// vencimento anterior à referência que estavam em aberto naquela data
/// (ainda abertos ou pagos depois).
async fn vencidos(pool: &SqlitePool, cliente_id: i64, competencia: &str, tipo: &str) -> Result<(f64, i64), sqlx::Error> {
    // referência: fim do mês, ou hoje se o mês ainda não terminou
    let hoje = chrono::Local::now().date_naive();
    let fim = fim_do_mes(competencia).map(|f| iso(f.min(hoje))).unwrap_or_default();
    // "em aberto na data" = ainda não pago OU pago depois dela; as duas partes
    // usam o índice (cliente, data_pagamento) sem ler o histórico inteiro.
    let (v, q): (f64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(CAST(ROUND(valor * 100) AS INTEGER)), 0) / 100.0, COUNT(*) FROM (
            SELECT valor FROM lancamentos WHERE cliente_id = ?1 AND data_pagamento IS NULL
              AND tipo = ?2 AND status <> 'cancelado' AND data_vencimento IS NOT NULL AND data_vencimento < ?3
            UNION ALL
            SELECT valor FROM lancamentos WHERE cliente_id = ?1 AND data_pagamento > ?3
              AND tipo = ?2 AND status <> 'cancelado' AND data_vencimento IS NOT NULL AND data_vencimento < ?3)",
    )
    .bind(cliente_id)
    .bind(tipo)
    .bind(&fim)
    .fetch_one(pool)
    .await?;
    Ok((arred2(v), q))
}

async fn sem_categoria(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ? AND data_competencia >= ? AND data_competencia < ?
         AND status <> 'cancelado' AND categoria_id IS NULL",
    )
    .bind(cliente_id)
    .bind(mes(competencia).0)
    .bind(mes(competencia).1)
    .fetch_one(pool)
    .await
}

async fn nao_conciliados(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM movimentos_bancarios WHERE cliente_id = ? AND origem = 'banco' AND data >= ? AND data < ? AND lancamento_id IS NULL",
    )
    .bind(cliente_id)
    .bind(mes(competencia).0)
    .bind(mes(competencia).1)
    .fetch_one(pool)
    .await
}

/// Lançamentos excedentes em grupos com mesmo tipo, valor, data de
/// competência e contraparte (suspeita de duplicidade).
async fn duplicidades(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(n - 1), 0) FROM (
            SELECT COUNT(*) AS n FROM lancamentos
            WHERE cliente_id = ? AND data_competencia >= ? AND data_competencia < ? AND status <> 'cancelado'
            GROUP BY tipo, valor, data_competencia, COALESCE(contraparte_id, -1), COALESCE(descricao, '')
            HAVING COUNT(*) > 1)",
    )
    .bind(cliente_id)
    .bind(mes(competencia).0)
    .bind(mes(competencia).1)
    .fetch_one(pool)
    .await
}

pub async fn resumo(pool: &SqlitePool, cliente_id: i64, competencia: Option<String>) -> Result<Resumo, sqlx::Error> {
    let competencia = match competencia {
        Some(c) => c,
        None => competencia_padrao(pool, cliente_id).await?,
    };
    let (receita, despesa) = receita_despesa(pool, cliente_id, &competencia).await?;
    let resultado = arred2(receita - despesa);
    let (entradas, saidas) = caixa(pool, cliente_id, &competencia).await?;
    let serie: Vec<(String, f64, f64)> = sqlx::query_as(
        "SELECT a.competencia,
                ROUND(COALESCE(SUM(CASE WHEN a.tipo = 'receita' THEN a.centavos END), 0) / 100.0, 2),
                ROUND(COALESCE(SUM(CASE WHEN a.tipo = 'despesa' THEN a.centavos END), 0) / 100.0, 2)
         FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0
           AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'
         GROUP BY a.competencia ORDER BY a.competencia DESC LIMIT 12",
    )
    .bind(cliente_id)
    .bind(somar_meses(&competencia, -11).unwrap_or_default())
    .bind(&competencia)
    .fetch_all(pool)
    .await?;
    Ok(Resumo {
        receita,
        despesa,
        resultado,
        margem: fracao(resultado, receita),
        caixa_entradas: entradas,
        caixa_saidas: saidas,
        a_receber_vencido: vencidos(pool, cliente_id, &competencia, "receita").await?.0,
        a_pagar_vencido: vencidos(pool, cliente_id, &competencia, "despesa").await?.0,
        serie: serie
            .into_iter()
            .rev()
            .map(|(c, r, d)| PontoSerie { competencia: c, receita: r, despesa: d, resultado: arred2(r - d) })
            .collect(),
        qualidade: QualidadeResumo {
            sem_categoria: sem_categoria(pool, cliente_id, &competencia).await?,
            movimentos_nao_conciliados: nao_conciliados(pool, cliente_id, &competencia).await?,
        },
        competencia,
    })
}

// ---------- fechamento ----------

/// DRE do mês por linha, em reais. O estorno abate a linha: Σ que somam − Σ que subtraem = resultado.
pub(crate) async fn dre_mes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<(String, f64)>, sqlx::Error> {
    let linhas = crate::recibo::contribuicoes(pool, cliente_id, competencia).await?;
    Ok(linhas.into_iter().map(|(g, c)| { let v = motor::classificar::sinal_da_linha(&g) * c; (g, v as f64 / 100.0) }).collect())
}

async fn despesas_por_categoria(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<(String, f64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT COALESCE(categoria, 'Sem categoria'), SUM(CAST(ROUND(valor * 100) AS INTEGER)) / 100.0 FROM vw_lancamentos
         WHERE cliente_id = ? AND data_competencia >= ? AND data_competencia < ? AND tipo = 'despesa'
           AND status <> 'cancelado' AND grupo_dre <> 'nao_operacional'
         GROUP BY 1 ORDER BY 2 DESC",
    )
    .bind(cliente_id)
    .bind(mes(competencia).0)
    .bind(mes(competencia).1)
    .fetch_all(pool)
    .await
}

/// Os números que decidem se um rascunho ainda vale: resultado, caixa, DRE e notas de venda, sem o resto do
/// fechamento (vencidos, maiores despesas, concentração), que custa caro em cliente grande.
pub struct NumerosDoMes {
    pub resultado: f64,
    pub entradas: f64,
    pub saidas: f64,
    pub dre: Vec<(String, f64)>,
    /// Vendas pelas notas fiscais: mudam também quando o CNPJ do cliente é corrigido.
    pub notas_saida: f64,
}

/// Vendas do mês pelas notas fiscais que valem.
async fn notas_de_venda(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<f64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(venda_centavos), 0) / 100.0 FROM vw_notas_validas WHERE cliente_id = ? AND data_emissao >= ? AND data_emissao < ? AND venda_centavos > 0",
    )
    .bind(cliente_id)
    .bind(mes(competencia).0)
    .bind(mes(competencia).1)
    .fetch_one(pool)
    .await
}

pub async fn numeros_do_mes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<NumerosDoMes, sqlx::Error> {
    let (receita, despesa) = receita_despesa(pool, cliente_id, competencia).await?;
    let (entradas, saidas) = caixa(pool, cliente_id, competencia).await?;
    // só as linhas que o fechamento mostra, para comparar a mesma coisa
    let linhas = linhas_dre();
    let mut dre = dre_mes(pool, cliente_id, competencia).await?;
    dre.retain(|(g, _)| linhas.iter().any(|(l, _)| l == g));
    Ok(NumerosDoMes { resultado: arred2(receita - despesa), entradas, saidas, dre, notas_saida: notas_de_venda(pool, cliente_id, competencia).await? })
}

/// Os números de cada mês na base de hoje, para comparar com os meses aprovados. Sai dos totais por
/// mês (`agregado_contabil`), de uma vez: a lista de fechamentos chama com todos os meses do cliente.
pub async fn base_por_mes(pool: &SqlitePool, cliente_id: i64, competencia: Option<&str>) -> Result<HashMap<String, BaseDoMes>, sqlx::Error> {
    let mut meses: HashMap<String, BaseDoMes> = HashMap::new();
    let linhas: Vec<(String, String, bool, i64)> = sqlx::query_as(
        "SELECT a.competencia, CASE WHEN COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'
                     THEN 'nao_classificado_' || a.tipo ELSE c.grupo_dre END AS linha, a.tipo = 'receita', SUM(a.centavos)
         FROM agregado_contabil a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ?1 AND a.qtd > 0 AND COALESCE(c.grupo_dre, '') <> 'nao_operacional' AND (?2 IS NULL OR a.competencia = ?2)
         GROUP BY 1, 2, 3",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    for (comp, linha, receita, centavos) in linhas {
        meses.entry(comp).or_default().somar(&linha, receita, centavos);
    }
    let caixa: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT pagamento, e, s, MIN(te, ts) FROM (
            SELECT a.pagamento, COALESCE(SUM(CASE WHEN a.tipo = 'receita' THEN a.pagos END), 0) AS e, COALESCE(SUM(CASE WHEN a.tipo = 'despesa' THEN a.pagos END), 0) AS s,
                   COALESCE(SUM(CASE WHEN a.tipo = 'receita' AND c.grupo_dre = 'nao_operacional' AND c.nome LIKE '%transfer%' THEN a.pagos END), 0) AS te,
                   COALESCE(SUM(CASE WHEN a.tipo = 'despesa' AND c.grupo_dre = 'nao_operacional' AND c.nome LIKE '%transfer%' THEN a.pagos END), 0) AS ts
            FROM agregado_contabil a LEFT JOIN categorias c ON c.id = a.categoria_id
            WHERE a.cliente_id = ?1 AND a.qtd > 0 AND a.status = 'quitado' AND a.pagamento <> '' AND (?2 IS NULL OR a.pagamento = ?2)
            GROUP BY a.pagamento)",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    for (comp, e, s, t) in caixa {
        let m = meses.entry(comp).or_default();
        (m.entradas, m.saidas, m.entre_contas) = (e - t, s - t, t);
    }
    Ok(meses)
}

/// Métricas do fechamento mensal (formato do contrato da API).
pub async fn fechamento(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<MetricasFechamento, sqlx::Error> {
    let _ = parse_competencia(competencia);
    let anterior_c = competencia_anterior(competencia).unwrap_or_default();
    let atual = dre_mes(pool, cliente_id, competencia).await?;
    let anterior = dre_mes(pool, cliente_id, &anterior_c).await?;
    let valor_de = |v: &[(String, f64)], g: &str| v.iter().find(|(x, _)| x == g).map(|(_, v)| *v).unwrap_or(0.0);
    let dre = linhas_dre()
        .into_iter()
        .filter_map(|(g, rotulo)| {
            let (a, b) = (valor_de(&atual, g), valor_de(&anterior, g));
            (a != 0.0 || b != 0.0 || g == "receita_bruta").then(|| LinhaDre {
                grupo: g.to_string(),
                rotulo: rotulo.to_string(),
                valor: arred2(a),
                anterior: arred2(b),
                variacao_pct: variacao(a, b),
            })
        })
        .collect();

    let (receita, despesa) = receita_despesa(pool, cliente_id, competencia).await?;
    let resultado = arred2(receita - despesa);
    let (entradas, saidas) = caixa(pool, cliente_id, competencia).await?;
    let (rv, rq) = vencidos(pool, cliente_id, competencia, "receita").await?;
    let (pv, pq) = vencidos(pool, cliente_id, competencia, "despesa").await?;

    let desp_atual = despesas_por_categoria(pool, cliente_id, competencia).await?;
    let desp_ant = despesas_por_categoria(pool, cliente_id, &anterior_c).await?;
    let maiores_despesas = desp_atual
        .iter()
        .take(5)
        .map(|(c, v)| {
            let a = valor_de(&desp_ant, c);
            DespesaCategoria { categoria: c.clone(), valor: *v, anterior: arred2(a), variacao_pct: variacao(*v, a) }
        })
        .collect();

    let conc: Vec<(String, f64)> = sqlx::query_as(
        "SELECT COALESCE(contraparte, 'Sem cliente identificado'), SUM(CAST(ROUND(valor * 100) AS INTEGER)) / 100.0 FROM vw_lancamentos
         WHERE cliente_id = ? AND data_competencia >= ? AND data_competencia < ? AND tipo = 'receita'
           AND status <> 'cancelado' AND grupo_dre <> 'nao_operacional'
         GROUP BY 1 ORDER BY 2 DESC LIMIT 5",
    )
    .bind(cliente_id)
    .bind(mes(competencia).0)
    .bind(mes(competencia).1)
    .fetch_all(pool)
    .await?;
    let concentracao_receita = conc
        .into_iter()
        .map(|(c, v)| Concentracao { contraparte: c, valor: v, participacao: fracao(v, receita) })
        .collect();

    let notas = notas_de_venda(pool, cliente_id, competencia).await?;
    let receita_bruta = arred2(valor_de(&atual, "receita_bruta"));

    Ok(MetricasFechamento {
        competencia: competencia.to_string(),
        receita,
        despesa,
        dre,
        resultado,
        margem: fracao(resultado, receita),
        caixa: Caixa { entradas, saidas, saldo: arred2(entradas - saidas) },
        a_receber_vencido: Vencido { valor: rv, qtd: rq },
        a_pagar_vencido: Vencido { valor: pv, qtd: pq },
        maiores_despesas,
        concentracao_receita,
        notas_vs_receita: NotasVsReceita { notas_saida: notas, receita_lancada: receita_bruta, diferenca: arred2(notas - receita_bruta) },
        qualidade: qualidade(pool, cliente_id, competencia).await?,
    })
}

/// Qualidade do mês agora: sem categoria, extrato sem conciliar e possíveis duplicados.
pub async fn qualidade(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Qualidade, sqlx::Error> {
    Ok(Qualidade {
        sem_categoria: sem_categoria(pool, cliente_id, competencia).await?,
        movimentos_nao_conciliados: nao_conciliados(pool, cliente_id, competencia).await?,
        duplicidades_suspeitas: duplicidades(pool, cliente_id, competencia).await?,
    })
}
