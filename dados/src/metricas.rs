//! Métricas determinísticas (SQL) do painel e do fechamento mensal.
//! A IA nunca calcula números: ela só explica o que sai daqui.
//!
//! Convenção: `margem`, `variacao_pct` e `participacao` são FRAÇÕES
//! (0.12 = 12%). `variacao_pct` é `null` quando o valor anterior é zero.

use serde::Serialize;
use sqlx::SqlitePool;

use crate::classificar::{GRUPOS_DRE, rotulo_grupo};
use crate::util::{arred2, competencia_anterior, fim_do_mes, intervalo_mes, iso, parse_competencia, somar_meses};

/// [início, fim) das datas do mês; competência inválida vira um intervalo vazio.
fn mes(c: &str) -> (String, String) {
    intervalo_mes(c).unwrap_or_default()
}

/// Grupos que entram no resultado com sinal positivo (os demais, negativo).
/// O resultado é calculado por tipo (receita − despesa), o que também cobre
/// categorias não classificadas.
/// Linhas da DRE no fechamento: os grupos do plano, com "não classificado"
/// separado em receitas e despesas (para não somar sinais opostos).
pub(crate) fn linhas_dre() -> Vec<(&'static str, &'static str)> {
    GRUPOS_DRE
        .iter()
        .filter(|(g, _)| *g != "nao_classificado")
        .map(|(g, _)| (*g, rotulo_grupo(g)))
        .chain([
            ("nao_classificado_receita", "Receitas não classificadas"),
            ("nao_classificado_despesa", "Despesas não classificadas"),
        ])
        .collect()
}

fn arred4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

fn fracao(parte: f64, total: f64) -> f64 {
    if total.abs() < 0.005 { 0.0 } else { arred4(parte / total) }
}

fn variacao(atual: f64, anterior: f64) -> Option<f64> {
    if anterior.abs() < 0.005 { None } else { Some(arred4((atual - anterior) / anterior.abs())) }
}

#[derive(Debug, Clone, Serialize)]
pub struct PontoSerie {
    pub competencia: String,
    pub receita: f64,
    pub despesa: f64,
    pub resultado: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct QualidadeResumo {
    pub sem_categoria: i64,
    pub movimentos_nao_conciliados: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Resumo {
    pub competencia: String,
    pub receita: f64,
    pub despesa: f64,
    pub resultado: f64,
    pub margem: f64,
    pub caixa_entradas: f64,
    pub caixa_saidas: f64,
    pub a_receber_vencido: f64,
    pub a_pagar_vencido: f64,
    pub serie: Vec<PontoSerie>,
    pub qualidade: QualidadeResumo,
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

async fn caixa(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<(f64, f64), sqlx::Error> {
    // mesma regra de vw_fluxo_caixa_mensal, por intervalo de data_pagamento (indexado)
    let (e, s): (f64, f64) = sqlx::query_as(
        "SELECT COALESCE(SUM(CASE WHEN tipo = 'receita' THEN CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) END), 0) / 100.0,
                COALESCE(SUM(CASE WHEN tipo = 'despesa' THEN CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) END), 0) / 100.0
         FROM lancamentos WHERE cliente_id = ? AND data_pagamento >= ? AND data_pagamento < ? AND status = 'quitado'",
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
        "SELECT COUNT(*) FROM movimentos_bancarios WHERE cliente_id = ? AND data >= ? AND data < ? AND lancamento_id IS NULL",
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

#[derive(Debug, Clone, Serialize)]
pub struct LinhaDre {
    pub grupo: String,
    pub rotulo: String,
    pub valor: f64,
    pub anterior: f64,
    pub variacao_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Caixa {
    pub entradas: f64,
    pub saidas: f64,
    pub saldo: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Vencido {
    pub valor: f64,
    pub qtd: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DespesaCategoria {
    pub categoria: String,
    pub valor: f64,
    pub anterior: f64,
    pub variacao_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Concentracao {
    pub contraparte: String,
    pub valor: f64,
    pub participacao: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotasVsReceita {
    pub notas_saida: f64,
    pub receita_lancada: f64,
    pub diferenca: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Qualidade {
    pub sem_categoria: i64,
    pub movimentos_nao_conciliados: i64,
    pub duplicidades_suspeitas: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MetricasFechamento {
    pub competencia: String,
    pub receita: f64,
    pub despesa: f64,
    pub dre: Vec<LinhaDre>,
    pub resultado: f64,
    pub margem: f64,
    pub caixa: Caixa,
    pub a_receber_vencido: Vencido,
    pub a_pagar_vencido: Vencido,
    pub maiores_despesas: Vec<DespesaCategoria>,
    pub concentracao_receita: Vec<Concentracao>,
    pub notas_vs_receita: NotasVsReceita,
    pub qualidade: Qualidade,
}

pub(crate) async fn dre_mes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<(String, f64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT CASE WHEN COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'
                     THEN 'nao_classificado_' || a.tipo ELSE c.grupo_dre END AS g,
                SUM(a.centavos) / 100.0
         FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia = ? AND a.qtd > 0 AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'
         GROUP BY g",
    )
        .bind(cliente_id)
        .bind(competencia)
        .fetch_all(pool)
        .await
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

    let notas: f64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(CAST(ROUND(valor_total * 100) AS INTEGER)), 0) / 100.0 FROM notas_fiscais
         WHERE cliente_id = ? AND data_emissao >= ? AND data_emissao < ? AND tipo = 'saida' AND COALESCE(situacao, 'autorizada') <> 'cancelada'",
    )
    .bind(cliente_id)
    .bind(mes(competencia).0)
    .bind(mes(competencia).1)
    .fetch_one(pool)
    .await?;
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
        qualidade: Qualidade {
            sem_categoria: sem_categoria(pool, cliente_id, competencia).await?,
            movimentos_nao_conciliados: nao_conciliados(pool, cliente_id, competencia).await?,
            duplicidades_suspeitas: duplicidades(pool, cliente_id, competencia).await?,
        },
    })
}
