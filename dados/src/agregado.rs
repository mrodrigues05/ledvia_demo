//! Conferência do agregado mensal (migração 0011) contra os lançamentos.
//! O agregado é mantido por gatilhos; esta conferência prova que ele bate
//! com a soma direta e, se um dia não bater, `reconstruir` o refaz.

use sqlx::SqlitePool;

/// Linhas (competência, tipo, categoria) em que agregado e soma direta divergem
/// em mais de meio centavo. Vazio = consistente.
pub async fn divergencias(pool: &SqlitePool, cliente_id: Option<i64>) -> Result<Vec<(i64, String, String, i64, f64, f64)>, sqlx::Error> {
    sqlx::query_as(
        "WITH direto AS (
            SELECT cliente_id, substr(data_competencia, 1, 7) AS competencia, tipo, COALESCE(categoria_id, 0) AS categoria_id,
                   SUM(valor) AS valor
            FROM lancamentos WHERE status <> 'cancelado' AND (?1 IS NULL OR cliente_id = ?1) GROUP BY 1, 2, 3, 4),
         agregado AS (
            SELECT cliente_id, competencia, tipo, categoria_id, valor FROM agregado_mensal
            WHERE qtd > 0 AND (?1 IS NULL OR cliente_id = ?1)),
         chaves AS (SELECT cliente_id, competencia, tipo, categoria_id FROM direto
                    UNION SELECT cliente_id, competencia, tipo, categoria_id FROM agregado)
         SELECT k.cliente_id, k.competencia, k.tipo, k.categoria_id, COALESCE(a.valor, 0.0), COALESCE(d.valor, 0.0)
         FROM chaves k
         LEFT JOIN agregado a USING (cliente_id, competencia, tipo, categoria_id)
         LEFT JOIN direto d USING (cliente_id, competencia, tipo, categoria_id)
         WHERE abs(COALESCE(a.valor, 0.0) - COALESCE(d.valor, 0.0)) > 0.005",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await
}

/// Refaz o agregado a partir dos lançamentos (todas as empresas).
pub async fn reconstruir(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM agregado_mensal").execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO agregado_mensal (cliente_id, competencia, tipo, categoria_id, valor, qtd)
         SELECT cliente_id, substr(data_competencia, 1, 7), tipo, COALESCE(categoria_id, 0), SUM(valor), COUNT(*)
         FROM lancamentos WHERE status <> 'cancelado' GROUP BY 1, 2, 3, 4",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn gatilhos_mantem_o_agregado_em_toda_escrita() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        assert!(divergencias(&pool, None).await.unwrap().is_empty(), "após a carga");

        let c = clientes[0].id;
        // cancelar, mudar valor, mudar mês, mudar categoria, excluir lançamento e categoria
        for sql in [
            "UPDATE lancamentos SET status = 'cancelado' WHERE id IN (SELECT id FROM lancamentos WHERE cliente_id = ?1 LIMIT 5)",
            "UPDATE lancamentos SET status = 'aberto' WHERE id IN (SELECT id FROM lancamentos WHERE cliente_id = ?1 AND status = 'cancelado' LIMIT 2)",
            "UPDATE lancamentos SET valor = valor * 1.5 WHERE id IN (SELECT id FROM lancamentos WHERE cliente_id = ?1 LIMIT 7)",
            "UPDATE lancamentos SET data_competencia = '2025-01-15' WHERE id IN (SELECT id FROM lancamentos WHERE cliente_id = ?1 LIMIT 3)",
            "UPDATE lancamentos SET categoria_id = NULL WHERE id IN (SELECT id FROM lancamentos WHERE cliente_id = ?1 LIMIT 4)",
            "DELETE FROM lancamentos WHERE id IN (SELECT id FROM lancamentos WHERE cliente_id = ?1 LIMIT 6)",
            "DELETE FROM categorias WHERE id = (SELECT categoria_id FROM lancamentos WHERE cliente_id = ?1 AND categoria_id IS NOT NULL LIMIT 1)",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql)).bind(c).execute(&pool).await.unwrap();
            assert!(divergencias(&pool, Some(c)).await.unwrap().is_empty(), "depois de: {sql}");
        }
        // reprocessar a fonte e excluir o cliente inteiro
        let fonte: i64 = sqlx::query_scalar("SELECT id FROM fontes WHERE cliente_id = ? LIMIT 1").bind(c).fetch_one(&pool).await.unwrap();
        crate::pipeline::reprocessar(&pool, fonte).await.unwrap();
        assert!(divergencias(&pool, None).await.unwrap().is_empty(), "após reprocessar");
        crate::lgpd::excluir(&pool, c).await.unwrap();
        assert!(divergencias(&pool, None).await.unwrap().is_empty(), "após excluir o cliente");

        // reconstruir é idempotente
        reconstruir(&pool).await.unwrap();
        assert!(divergencias(&pool, None).await.unwrap().is_empty());
    }
}
