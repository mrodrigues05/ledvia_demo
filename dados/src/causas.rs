//! Por que o resultado mudou: lê os lançamentos dos dois meses e entrega a
//! decomposição ao motor (`motor::causas`).

use sqlx::SqlitePool;

pub use motor::causas::*;

/// Lançamentos do mês agregados por linha da DRE, categoria, contraparte e tipo (a devolução não se junta à venda); mesma
/// base da DRE e da ponte (sem cancelados e sem o grupo não operacional).
pub async fn movimentos(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<Movimento>, sqlx::Error> {
    let Some((ini, fim)) = crate::util::intervalo(competencia, competencia) else { return Ok(vec![]) };
    let linhas: Vec<(String, String, Option<String>, i64, i64)> = sqlx::query_as(
        "SELECT CASE WHEN COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'
                     THEN 'nao_classificado_' || l.tipo ELSE c.grupo_dre END AS linha,
                COALESCE(c.nome, 'Sem categoria'), p.nome,
                SUM(CASE WHEN l.tipo = 'receita' THEN 1 ELSE -1 END * CAST(ROUND(l.valor * 100) AS INTEGER)), COUNT(*)
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes p ON p.id = l.contraparte_id
         WHERE l.cliente_id = ? AND l.status <> 'cancelado' AND l.data_competencia >= ? AND l.data_competencia < ?
           AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'
         GROUP BY 1, 2, 3, l.tipo",
    )
    .bind(cliente_id)
    .bind(ini)
    .bind(fim)
    .fetch_all(pool)
    .await?;
    Ok(linhas
        .into_iter()
        .map(|(linha, categoria, contraparte, centavos, qtd)| Movimento { linha, categoria, contraparte, centavos, qtd })
        .collect())
}

/// Por que o resultado mudou do mês anterior para `competencia`.
pub async fn por_que_mudou(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<PorQueMudou>, sqlx::Error> {
    let Some(anterior) = crate::util::somar_meses(competencia, -1) else { return Ok(None) };
    let atual_m = movimentos(pool, cliente_id, competencia).await?;
    let anterior_m = movimentos(pool, cliente_id, &anterior).await?;
    Ok(Some(explicar(competencia, &anterior, &atual_m, &anterior_m)))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn causas_fecham_com_a_ponte_em_todos_os_clientes_da_demo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        for c in &clientes {
            for comp in ["2026-09", "2026-10", "2026-11"] {
                let p = por_que_mudou(&pool, c.id, comp).await.unwrap().unwrap();
                let ponte = crate::recibo::ponte(&pool, c.id, comp).await.unwrap().unwrap();
                assert!(p.confere, "{} {comp}", c.nome);
                assert!((p.resultado_atual - ponte.resultado_atual).abs() < 0.005, "{} {comp}: {} × ponte {}", c.nome, p.resultado_atual, ponte.resultado_atual);
                assert!((p.resultado_anterior - ponte.resultado_anterior).abs() < 0.005);
                assert!(!p.causas.is_empty() && !p.resumo.is_empty());
            }
        }
        // padaria em novembro: o pico de manutenção aparece como causa
        let p = por_que_mudou(&pool, clientes[0].id, "2026-11").await.unwrap().unwrap();
        assert!(p.causas.iter().any(|c| c.titulo.contains("Manutenção")), "{:#?}", p.causas);
    }

    /// A devolução do mesmo cliente e da mesma conta vem separada das vendas dele, na página e no servidor.
    #[tokio::test]
    async fn devolucao_vem_separada_das_vendas() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        sqlx::query(
            "INSERT INTO lancamentos (cliente_id, fonte_id, id_externo, tipo, categoria_id, contraparte_id, descricao, data_competencia, valor, status)
             SELECT cliente_id, fonte_id, 'devolucao', 'despesa', categoria_id, contraparte_id, 'Devolução', data_competencia, 1.23, status
             FROM lancamentos WHERE cliente_id = ? AND tipo = 'receita' AND status <> 'cancelado' AND substr(data_competencia, 1, 7) = '2026-11'
               AND categoria_id IN (SELECT id FROM categorias WHERE grupo_dre = 'receita_bruta') LIMIT 1",
        )
        .bind(c)
        .execute(&pool)
        .await
        .unwrap();
        let chave = |v: Vec<Movimento>| {
            let mut v: Vec<_> = v.into_iter().map(|m| (m.linha, m.categoria, m.contraparte, m.centavos, m.qtd)).collect();
            v.sort();
            v
        };
        let sql = chave(movimentos(&pool, c, "2026-11").await.unwrap());
        assert!(sql.iter().any(|m| m.0 == "receita_bruta" && (m.3, m.4) == (-123, 1)), "{sql:?}");
        assert_eq!(sql, chave(crate::livro::exportar(&pool, c).await.unwrap().unwrap().movimentos("2026-11")));
    }
}
