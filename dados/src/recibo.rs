//! "Número com recibo": de qualquer linha da DRE até os lançamentos que a
//! somam e, de cada lançamento, até o registro bruto exatamente como veio da
//! fonte. E a ponte do resultado: do resultado do mês anterior ao deste,
//! grupo a grupo, com a soma conferida ao centavo.
//!
//! Tudo em centavos inteiros (mesma regra do agregado), então a soma dos
//! lançamentos listados bate exatamente com o número mostrado na tela.

use serde::Serialize;
use sqlx::SqlitePool;

use crate::metricas::linhas_dre;
use crate::util::intervalo_mes;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct LinhaRecibo {
    pub id: i64,
    pub data_competencia: String,
    pub descricao: Option<String>,
    pub contraparte: Option<String>,
    pub categoria: Option<String>,
    pub tipo: String,
    pub valor: f64,
    pub status: String,
    pub fonte: String,
    pub fonte_tipo: String,
    pub bruto_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Recibo {
    pub competencia: String,
    pub grupo: String,
    pub rotulo: String,
    /// Como o número é calculado (texto do catálogo de fórmulas).
    pub formula: String,
    pub total: f64,
    pub qtd: i64,
    /// Soma dos lançamentos do grupo, recalculada direto da base, igual ao total.
    pub confere: bool,
    /// Os maiores lançamentos (até `limite`); `total` e `qtd` cobrem todos.
    pub lancamentos: Vec<LinhaRecibo>,
}

/// Filtro SQL do grupo (sobre `l` = lançamentos e `c` = categorias).
fn filtro_grupo(grupo: &str) -> Option<&'static str> {
    Some(match grupo {
        "receita" => "l.tipo = 'receita' AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'",
        "despesa" => "l.tipo = 'despesa' AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'",
        "nao_classificado_receita" => "l.tipo = 'receita' AND COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'",
        "nao_classificado_despesa" => "l.tipo = 'despesa' AND COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'",
        _ => return None,
    })
}

pub fn rotulo(grupo: &str) -> Option<String> {
    match grupo {
        "receita" => Some("Receita do mês".into()),
        "despesa" => Some("Despesa do mês".into()),
        g => linhas_dre().into_iter().find(|(x, _)| *x == g).map(|(_, r)| r.to_string()),
    }
}

/// Lançamentos que compõem um número da DRE do mês. `grupo`: um grupo da DRE
/// (receita_bruta, custos...), nao_classificado_receita|despesa, receita ou despesa.
pub async fn recibo(pool: &SqlitePool, cliente_id: i64, competencia: &str, grupo: &str, limite: i64) -> Result<Option<Recibo>, sqlx::Error> {
    let Some(rot) = rotulo(grupo) else { return Ok(None) };
    let Some((ini, fim)) = intervalo_mes(competencia) else { return Ok(None) };
    // grupo comum: valor do grupo vindo do plano de contas (sem SQL dinâmico com texto do usuário)
    let filtro = filtro_grupo(grupo).unwrap_or("COALESCE(c.grupo_dre, 'nao_classificado') = ?4 AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'");
    let base = format!(
        "FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id
         LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id JOIN fontes f ON f.id = l.fonte_id
         WHERE l.cliente_id = ?1 AND l.data_competencia >= ?2 AND l.data_competencia < ?3 AND l.status <> 'cancelado' AND {filtro}"
    );
    let (centavos, qtd): (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT COALESCE(SUM(CAST(ROUND(l.valor * 100) AS INTEGER)), 0), COUNT(*) {base}")))
        .bind(cliente_id)
        .bind(&ini)
        .bind(&fim)
        .bind(grupo)
        .fetch_one(pool)
        .await?;
    let lancamentos: Vec<LinhaRecibo> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT l.id, l.data_competencia, l.descricao, cp.nome AS contraparte, c.nome AS categoria, l.tipo, l.valor, l.status,
                f.nome AS fonte, f.tipo AS fonte_tipo, l.bruto_id
         {base} ORDER BY l.valor DESC, l.id LIMIT ?5"
    )))
    .bind(cliente_id)
    .bind(&ini)
    .bind(&fim)
    .bind(grupo)
    .bind(limite)
    .fetch_all(pool)
    .await?;
    // o número que a tela mostra (agregado mantido por gatilhos), para conferir
    let mostrado = numero_da_tela(pool, cliente_id, competencia, grupo).await?;
    let formula = match grupo {
        "receita" | "despesa" => crate::formulas::FORMULAS.iter().find(|f| f.id == grupo),
        _ => crate::formulas::FORMULAS.iter().find(|f| f.id == "dre_grupo"),
    }
    .map(|f| f.formula.to_string())
    .unwrap_or_default();
    Ok(Some(Recibo {
        competencia: competencia.to_string(),
        grupo: grupo.to_string(),
        rotulo: rot,
        formula,
        total: centavos as f64 / 100.0,
        qtd,
        confere: mostrado == centavos,
        lancamentos,
    }))
}

/// O número da DRE em centavos, lido do agregado (o que painel e fechamento usam).
async fn numero_da_tela(pool: &SqlitePool, cliente_id: i64, competencia: &str, grupo: &str) -> Result<i64, sqlx::Error> {
    let filtro = match grupo {
        "receita" => "a.tipo = 'receita' AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'",
        "despesa" => "a.tipo = 'despesa' AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'",
        "nao_classificado_receita" => "a.tipo = 'receita' AND COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'",
        "nao_classificado_despesa" => "a.tipo = 'despesa' AND COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'",
        _ => "COALESCE(c.grupo_dre, 'nao_classificado') = ?3 AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'",
    };
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COALESCE(SUM(a.centavos), 0) FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ?1 AND a.competencia = ?2 AND a.qtd > 0 AND {filtro}"
    )))
    .bind(cliente_id)
    .bind(competencia)
    .bind(grupo)
    .fetch_one(pool)
    .await
}

#[derive(Debug, Clone, Serialize)]
pub struct Origem {
    pub lancamento: LinhaRecibo,
    pub entidade: Option<String>,
    pub id_externo: Option<String>,
    /// O registro exatamente como veio da fonte (JSON).
    pub payload: Option<serde_json::Value>,
    pub recebido_em: Option<String>,
    pub ingestao_id: Option<i64>,
}

/// Do lançamento ao registro bruto da fonte.
pub async fn origem(pool: &SqlitePool, cliente_id: i64, lancamento_id: i64) -> Result<Option<Origem>, sqlx::Error> {
    let lanc: Option<LinhaRecibo> = sqlx::query_as(
        "SELECT l.id, l.data_competencia, l.descricao, cp.nome AS contraparte, c.nome AS categoria, l.tipo, l.valor, l.status,
                f.nome AS fonte, f.tipo AS fonte_tipo, l.bruto_id
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id
         LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id JOIN fontes f ON f.id = l.fonte_id
         WHERE l.id = ? AND l.cliente_id = ?",
    )
    .bind(lancamento_id)
    .bind(cliente_id)
    .fetch_optional(pool)
    .await?;
    let Some(lancamento) = lanc else { return Ok(None) };
    let bruto: Option<(String, String, String, String, i64)> = match lancamento.bruto_id {
        Some(b) => sqlx::query_as("SELECT entidade, id_externo, payload, recebido_em, ingestao_id FROM registros_brutos WHERE id = ? AND cliente_id = ?")
            .bind(b)
            .bind(cliente_id)
            .fetch_optional(pool)
            .await?,
        None => None,
    };
    Ok(Some(match bruto {
        Some((entidade, id_externo, payload, recebido_em, ingestao)) => Origem {
            lancamento,
            entidade: Some(entidade),
            id_externo: Some(id_externo),
            payload: serde_json::from_str(&payload).ok(),
            recebido_em: Some(recebido_em),
            ingestao_id: Some(ingestao),
        },
        None => Origem { lancamento, entidade: None, id_externo: None, payload: None, recebido_em: None, ingestao_id: None },
    }))
}

// ---------- ponte do resultado ----------

#[derive(Debug, Clone, Serialize)]
pub struct PassoPonte {
    pub grupo: String,
    pub rotulo: String,
    /// Contribuição do grupo para o resultado (receita +, despesa −) em cada mês.
    pub anterior: f64,
    pub atual: f64,
    /// Quanto o grupo mudou o resultado: atual − anterior.
    pub efeito: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Ponte {
    pub competencia: String,
    pub competencia_anterior: String,
    pub resultado_anterior: f64,
    pub resultado_atual: f64,
    /// Grupos com efeito diferente de zero, do maior efeito (em módulo) ao menor.
    pub passos: Vec<PassoPonte>,
    /// resultado anterior + Σ efeitos = resultado atual, ao centavo.
    pub confere: bool,
}

/// Contribuição de cada grupo ao resultado do mês, em centavos (receita +, despesa −).
pub(crate) async fn contribuicoes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT CASE WHEN COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'
                     THEN 'nao_classificado_' || a.tipo ELSE c.grupo_dre END AS g,
                SUM(CASE WHEN a.tipo = 'receita' THEN a.centavos ELSE -a.centavos END)
         FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia = ? AND a.qtd > 0 AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'
         GROUP BY g",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await
}

/// Ponte do resultado: do mês anterior ao atual, quanto cada grupo da DRE somou ou tirou.
pub async fn ponte(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<Ponte>, sqlx::Error> {
    let Some(anterior_c) = crate::util::somar_meses(competencia, -1) else { return Ok(None) };
    let atual = contribuicoes(pool, cliente_id, competencia).await?;
    let anterior = contribuicoes(pool, cliente_id, &anterior_c).await?;
    let valor = |v: &[(String, i64)], g: &str| v.iter().find(|(x, _)| x == g).map(|(_, c)| *c).unwrap_or(0);
    let mut passos: Vec<(PassoPonte, i64)> = linhas_dre()
        .into_iter()
        .filter_map(|(g, rot)| {
            let (a, b) = (valor(&anterior, g), valor(&atual, g));
            (a != b).then(|| {
                (PassoPonte { grupo: g.into(), rotulo: rot.into(), anterior: a as f64 / 100.0, atual: b as f64 / 100.0, efeito: (b - a) as f64 / 100.0 }, b - a)
            })
        })
        .collect();
    passos.sort_by_key(|(_, e)| -e.abs());
    let r_ant: i64 = anterior.iter().map(|(_, c)| c).sum();
    let r_atu: i64 = atual.iter().map(|(_, c)| c).sum();
    let soma_efeitos: i64 = passos.iter().map(|(_, e)| e).sum();
    Ok(Some(Ponte {
        competencia: competencia.to_string(),
        competencia_anterior: anterior_c,
        resultado_anterior: r_ant as f64 / 100.0,
        resultado_atual: r_atu as f64 / 100.0,
        confere: r_ant + soma_efeitos == r_atu,
        passos: passos.into_iter().map(|(p, _)| p).collect(),
    }))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn recibo_bate_com_a_dre_e_a_ponte_fecha() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let c = clientes[0].id;
        let comp = crate::metricas::resumo(&pool, c, None).await.unwrap().competencia;
        let m = crate::metricas::fechamento(&pool, c, &comp).await.unwrap();
        for linha in &m.dre {
            let r = recibo(&pool, c, &comp, &linha.grupo, 5).await.unwrap().expect("grupo conhecido");
            assert!(r.confere, "{}: soma direta = agregado", linha.grupo);
            assert!((r.total - linha.valor).abs() < 0.005, "{}: recibo {} × DRE {}", linha.grupo, r.total, linha.valor);
            assert!(r.lancamentos.len() as i64 <= r.qtd.min(5));
        }
        let r = recibo(&pool, c, &comp, "receita", 3).await.unwrap().unwrap();
        let resumo = crate::metricas::resumo(&pool, c, Some(comp.clone())).await.unwrap();
        assert!((r.total - resumo.receita).abs() < 0.005);
        assert!(recibo(&pool, c, &comp, "grupo_que_nao_existe", 3).await.unwrap().is_none());

        // do lançamento ao bruto
        let o = origem(&pool, c, r.lancamentos[0].id).await.unwrap().unwrap();
        assert!(o.payload.is_some() && o.entidade.is_some(), "lançamento da demo tem registro bruto");
        let outro = clientes[1].id;
        assert!(origem(&pool, outro, r.lancamentos[0].id).await.unwrap().is_none(), "não vaza para outro cliente");

        // ponte: anterior + efeitos = atual, e o atual é o resultado do resumo
        let p = ponte(&pool, c, &comp).await.unwrap().unwrap();
        assert!(p.confere);
        assert!((p.resultado_atual - resumo.resultado).abs() < 0.005);
        let soma: f64 = p.passos.iter().map(|x| x.efeito).sum();
        assert!((p.resultado_anterior + soma - p.resultado_atual).abs() < 0.005);
    }
}
