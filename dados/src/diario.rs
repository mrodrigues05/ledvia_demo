//! Resultado por dia, semana, quinzena e mês: lê os lançamentos já somados por
//! dia e conta e entrega ao motor (`motor::diario::montar`), que faz a conta.

use std::collections::HashMap;

use chrono::NaiveDate;
use sqlx::SqlitePool;

pub use motor::diario::*;

use crate::util::{competencia_de, fim_do_mes, iso, parse_competencia, somar_meses};

/// Maiores lançamentos do dia listados em "o que mudou".
const MAIORES: i64 = 5;

/// (data, tipo, centavos, quantidade, conta, grupo)
type LinhaDia = (String, String, i64, i64, String, String);
/// (nome, tipo, alimenta, última data, última receita)
type LinhaFonte = (String, String, String, Option<String>, Option<String>);

/// O mês em curso, se já tem lançamento; senão, o último que tem.
pub async fn competencia_padrao(pool: &SqlitePool, cliente_id: i64, hoje: NaiveDate) -> Result<String, sqlx::Error> {
    let ultima: Option<String> = sqlx::query_scalar(
        "SELECT substr(data_competencia, 1, 7) FROM lancamentos WHERE cliente_id = ? AND status <> 'cancelado' AND data_competencia <= ?
         ORDER BY data_competencia DESC LIMIT 1",
    )
    .bind(cliente_id)
    .bind(format!("{}T99", iso(hoje)))
    .fetch_optional(pool)
    .await?;
    Ok(ultima.unwrap_or_else(|| competencia_de(hoje)))
}

/// Os meses pedidos (em ordem), somados por dia, tipo e conta. Soma antes de juntar os nomes, para
/// ler só o índice de cobertura; o que está sem categoria (pouco) é identificado pela contraparte.
pub async fn meses(pool: &SqlitePool, cliente_id: i64, competencias: &[String]) -> Result<Vec<Mes>, sqlx::Error> {
    let (Some(primeiro), Some(ultimo)) = (competencias.first(), competencias.last()) else { return Ok(vec![]) };
    let (inicio, fim) = crate::util::intervalo(primeiro, ultimo).unwrap_or_default();
    let linhas: Vec<LinhaDia> = crate::util::de_json_em_lote(
        sqlx::query_scalar(
            "SELECT json_group_array(json_array(x.dia, x.tipo, x.centavos, x.qtd,
                    COALESCE(c.nome, 'Sem categoria' || COALESCE(': ' || p.nome, '')), COALESCE(c.grupo_dre, 'nao_classificado')))
             FROM (SELECT substr(data_competencia, 1, 10) AS dia, tipo, categoria_id, NULL AS contraparte_id,
                          SUM(CAST(ROUND(valor * 100) AS INTEGER)) AS centavos, COUNT(*) AS qtd
                   FROM lancamentos
                   WHERE cliente_id = ?1 AND data_competencia >= ?2 AND data_competencia < ?3 AND status <> 'cancelado' AND categoria_id IS NOT NULL
                   GROUP BY 1, 2, 3
                   UNION ALL
                   SELECT substr(data_competencia, 1, 10), tipo, NULL, contraparte_id, SUM(CAST(ROUND(valor * 100) AS INTEGER)), COUNT(*)
                   FROM lancamentos
                   WHERE cliente_id = ?1 AND data_competencia >= ?2 AND data_competencia < ?3 AND status <> 'cancelado' AND categoria_id IS NULL
                   GROUP BY 1, 2, 4) x
             LEFT JOIN categorias c ON c.id = x.categoria_id LEFT JOIN contrapartes p ON p.id = x.contraparte_id
             WHERE COALESCE(c.grupo_dre, '') <> 'nao_operacional'",
        )
        .bind(cliente_id)
        .bind(&inicio)
        .bind(&fim)
        .fetch_one(pool)
        .await?,
    )?;
    let mut por_mes: HashMap<String, Vec<Movimento>> = HashMap::new();
    for (data, tipo, centavos, qtd, conta, grupo) in linhas {
        let Ok(d) = NaiveDate::parse_from_str(&data, "%Y-%m-%d") else {
            return Err(sqlx::Error::Decode(format!("data de competência inválida: {data}").into()));
        };
        por_mes.entry(competencia_de(d)).or_default().push(Movimento {
            dia: chrono::Datelike::day(&d),
            receita: tipo == "receita",
            centavos,
            qtd,
            conta,
            grupo,
        });
    }
    Ok(competencias.iter().map(|c| Mes { competencia: c.clone(), movimentos: por_mes.remove(c).unwrap_or_default() }).collect())
}

/// Última data com dado de cada fonte, até `ate`, olhando de `desde` em diante.
async fn fontes(pool: &SqlitePool, cliente_id: i64, desde: &str, ate: NaiveDate) -> Result<Vec<Fonte>, sqlx::Error> {
    let linhas: Vec<LinhaFonte> = sqlx::query_as(
        "SELECT f.nome, f.tipo, x.alimenta, x.ultima, x.receita FROM (
            SELECT fonte_id, 'resultado' AS alimenta, MAX(data_competencia) AS ultima, MAX(CASE WHEN tipo = 'receita' THEN data_competencia END) AS receita
            FROM lancamentos WHERE cliente_id = ?1 AND data_competencia >= ?2 AND data_competencia <= ?3 AND status <> 'cancelado' GROUP BY fonte_id
            UNION ALL
            SELECT fonte_id, 'extrato', MAX(data), NULL FROM movimentos_bancarios WHERE cliente_id = ?1 AND origem = 'banco' AND data >= ?2 AND data <= ?3 GROUP BY fonte_id
            UNION ALL
            SELECT fonte_id, 'notas', MAX(data_emissao), NULL FROM notas_fiscais WHERE cliente_id = ?1 AND data_emissao >= ?2 AND data_emissao <= ?3 GROUP BY fonte_id
         ) x JOIN fontes f ON f.id = x.fonte_id ORDER BY x.alimenta = 'resultado' DESC, x.alimenta, f.nome",
    )
    .bind(cliente_id)
    .bind(desde)
    .bind(format!("{}T99", iso(ate)))
    .fetch_all(pool)
    .await?;
    let data = |s: Option<String>| s.and_then(|s| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok());
    Ok(linhas
        .into_iter()
        .map(|(nome, tipo, alimenta, ultima, receita)| Fonte {
            nome,
            tipo,
            alimenta: match alimenta.as_str() {
                "extrato" => "extrato",
                "notas" => "notas",
                _ => "resultado",
            },
            ultima: data(ultima),
            ultima_receita: data(receita),
        })
        .collect())
}

/// O mês em curso e os `quantos` anteriores, sem o que só a projeção usa. Para os avisos do mês.
pub async fn em_curso(pool: &SqlitePool, cliente_id: i64, competencia: &str, hoje: NaiveDate, quantos: i32) -> Result<Option<Entrada>, sqlx::Error> {
    let competencias: Vec<String> = (0..=quantos).rev().filter_map(|k| somar_meses(competencia, -k)).collect();
    let mut anteriores = meses(pool, cliente_id, &competencias).await?;
    let Some(atual) = anteriores.pop() else { return Ok(None) };
    let fontes = fontes(pool, cliente_id, &format!("{competencia}-01"), hoje).await?;
    Ok(Some(Entrada { hoje, atual, anteriores, fontes, dado_depois: false, aprovado: None, dre_mudou: false, do_dia: vec![] }))
}

async fn maiores_do_dia(pool: &SqlitePool, cliente_id: i64, dia: &str) -> Result<Vec<Lancamento>, sqlx::Error> {
    let linhas: Vec<(String, String, String, i64)> = sqlx::query_as(
        "SELECT COALESCE(l.descricao, p.nome, c.nome, 'Sem descrição'), COALESCE(c.nome, 'Sem categoria'), l.tipo, CAST(ROUND(l.valor * 100) AS INTEGER)
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes p ON p.id = l.contraparte_id
         WHERE l.cliente_id = ?1 AND l.data_competencia >= ?2 AND l.data_competencia < (?2 || 'U') AND l.status <> 'cancelado'
           AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'
         ORDER BY l.valor DESC, l.id LIMIT ?3",
    )
    .bind(cliente_id)
    .bind(dia)
    .bind(MAIORES)
    .fetch_all(pool)
    .await?;
    Ok(linhas.into_iter().map(|(descricao, conta, tipo, centavos)| Lancamento { descricao, conta, receita: tipo == "receita", centavos }).collect())
}

/// Resultado do mês por período, visto em `hoje`. `None` se não há o que mostrar.
pub async fn resultado(pool: &SqlitePool, cliente_id: i64, competencia: &str, hoje: NaiveDate, periodo: Periodo) -> Result<Option<Resultado>, sqlx::Error> {
    let (Some(_), Some(fim)) = (parse_competencia(competencia), fim_do_mes(competencia)) else { return Ok(None) };
    let competencias: Vec<String> = (0..=MESES_ANTERIORES as i32).rev().filter_map(|k| somar_meses(competencia, -k)).collect();
    let mut anteriores = meses(pool, cliente_id, &competencias).await?;
    let Some(atual) = anteriores.pop() else { return Ok(None) };
    let desde = format!("{}-01", competencias[0]);
    let dado_depois: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM lancamentos WHERE cliente_id = ? AND data_competencia > ? AND data_competencia <= ? AND tipo = 'receita' AND status <> 'cancelado')",
    )
    .bind(cliente_id)
    .bind(format!("{}T99", iso(fim)))
    .bind(format!("{}T99", iso(hoje)))
    .fetch_one(pool)
    .await?;
    let gravadas: Option<String> = sqlx::query_scalar(
        "SELECT metricas FROM fechamentos WHERE cliente_id = ? AND competencia = ? AND status = 'revisado'",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_optional(pool)
    .await?;
    let gravadas: Option<serde_json::Value> = gravadas.and_then(|m| serde_json::from_str(&m).ok());
    let dre_mudou = match &gravadas {
        Some(m) => crate::metricas::base_por_mes(pool, cliente_id, Some(competencia)).await?.remove(competencia).unwrap_or_default().mudou_depois(m).dre,
        None => false,
    };
    let mut e = Entrada {
        hoje,
        atual,
        anteriores,
        fontes: fontes(pool, cliente_id, &desde, fim.min(hoje)).await?,
        dado_depois,
        aprovado: gravadas.as_ref().and_then(|m| m["resultado"].as_f64()).map(|v| (v * 100.0).round() as i64),
        dre_mudou,
        do_dia: vec![],
    };
    let dia = corte(&e);
    if dia > 0 && !completo(&e) {
        e.do_dia = maiores_do_dia(pool, cliente_id, &format!("{competencia}-{dia:02}")).await?;
    }
    Ok(montar(&e, periodo))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn centavos(v: f64) -> i64 {
        (v * 100.0).round() as i64
    }

    #[tokio::test]
    async fn demo_fecha_com_a_dre_em_todo_mes_completo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        for c in &clientes {
            for m in 1..=11 {
                let comp = format!("2026-{m:02}");
                let dre = centavos(crate::metricas::fechamento(&pool, c.id, &comp).await.unwrap().resultado);
                for p in [Periodo::Dia, Periodo::Semana, Periodo::Quinzena, Periodo::Mes] {
                    let r = resultado(&pool, c.id, &comp, hoje, p).await.unwrap().unwrap();
                    assert_eq!(r.situacao, "completo", "{} {comp}", c.nome);
                    assert_eq!(r.periodos.last().unwrap().acumulado, dre, "{} {comp} {p:?}", c.nome);
                    assert_eq!(r.periodos.iter().map(|x| x.valores.resultado).sum::<i64>(), dre);
                }
            }
            let r = resultado(&pool, c.id, "2026-12", hoje, Periodo::Dia).await.unwrap().unwrap();
            assert_eq!((r.situacao, r.periodos.len(), r.previa), ("em_curso", 31, true), "{}", c.nome);
            assert!(r.dado_ate.as_deref().unwrap() <= "2026-12-15");
            let p = r.projecao.unwrap();
            assert_eq!(p.testes.len(), 6, "{}", c.nome);
            assert!(p.minimo.unwrap() <= p.resultado && p.resultado <= p.maximo.unwrap());
            assert_eq!(r.periodos.last().unwrap().acumulado, p.resultado);
            assert!(!r.mudanca.unwrap().lancamentos.is_empty(), "{}", c.nome);
            assert!(r.fontes.iter().any(|f| f.alimenta == "extrato" && f.ate.is_some()));
        }
        // a manutenção de novembro da padaria é apontada, com o que passou do habitual
        let r = resultado(&pool, clientes[0].id, "2026-11", hoje, Periodo::Dia).await.unwrap().unwrap();
        assert!(r.fora_do_padrao.iter().any(|f| f.conta == "Manutenção de equipamentos" && f.data == "2026-11-22"), "{:?}", r.fora_do_padrao);
        assert_eq!(competencia_padrao(&pool, clientes[0].id, hoje).await.unwrap(), "2026-12");
    }
}
