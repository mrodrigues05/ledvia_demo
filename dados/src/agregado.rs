//! Conferência do agregado mensal (migração 0011) contra os lançamentos.
//! O agregado é mantido por gatilhos; esta conferência prova que ele bate
//! com a soma direta e, se um dia não bater, `reconstruir` o refaz.

use sqlx::SqlitePool;

/// Linhas (competência, tipo, categoria) em que agregado e soma direta divergem
/// em qualquer centavo (a comparação é inteira, exata). Vazio = consistente.
pub async fn divergencias(pool: &SqlitePool, cliente_id: Option<i64>) -> Result<Vec<(i64, String, String, i64, f64, f64)>, sqlx::Error> {
    divergencias_desde(pool, cliente_id, None).await
}

/// Como `divergencias`, só a partir da competência `desde` (AAAA-MM): a conferência depois
/// de cada leitura olha os últimos meses, a tela de operação olha tudo.
pub async fn divergencias_desde(
    pool: &SqlitePool,
    cliente_id: Option<i64>,
    desde: Option<&str>,
) -> Result<Vec<(i64, String, String, i64, f64, f64)>, sqlx::Error> {
    sqlx::query_as(
        "WITH direto AS (
            SELECT cliente_id, substr(data_competencia, 1, 7) AS competencia, tipo, COALESCE(categoria_id, 0) AS categoria_id,
                   SUM(CAST(ROUND(valor * 100) AS INTEGER)) AS centavos
            FROM lancamentos WHERE status <> 'cancelado' AND (?1 IS NULL OR cliente_id = ?1)
              AND (?2 IS NULL OR data_competencia >= ?2 || '-01') GROUP BY 1, 2, 3, 4),
         agregado AS (
            SELECT cliente_id, competencia, tipo, categoria_id, centavos FROM agregado_mensal
            WHERE qtd > 0 AND (?1 IS NULL OR cliente_id = ?1) AND (?2 IS NULL OR competencia >= ?2)),
         chaves AS (SELECT cliente_id, competencia, tipo, categoria_id FROM direto
                    UNION SELECT cliente_id, competencia, tipo, categoria_id FROM agregado)
         SELECT k.cliente_id, k.competencia, k.tipo, k.categoria_id, COALESCE(a.centavos, 0) / 100.0, COALESCE(d.centavos, 0) / 100.0
         FROM chaves k
         LEFT JOIN agregado a USING (cliente_id, competencia, tipo, categoria_id)
         LEFT JOIN direto d USING (cliente_id, competencia, tipo, categoria_id)
         WHERE COALESCE(a.centavos, 0) <> COALESCE(d.centavos, 0)",
    )
    .bind(cliente_id)
    .bind(desde)
    .fetch_all(pool)
    .await
}

/// Refaz os agregados (mensal e contábil) a partir dos lançamentos (todas as empresas).
pub async fn reconstruir(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM agregado_contabil").execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO agregado_contabil (cliente_id, tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status, centavos, pagos, qtd, centavos_menos, pagos_menos)
         SELECT cliente_id, tipo, COALESCE(categoria_id, 0), COALESCE(conta_bancaria_id, 0), substr(data_competencia, 1, 7),
                COALESCE(substr(data_pagamento, 1, 7), ''), status,
                SUM(CAST(ROUND(valor * 100) AS INTEGER)), SUM(CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER)), COUNT(*),
                SUM(CASE WHEN CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) < CAST(ROUND(valor * 100) AS INTEGER) THEN CAST(ROUND(valor * 100) AS INTEGER) ELSE 0 END),
                SUM(CASE WHEN CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) < CAST(ROUND(valor * 100) AS INTEGER) THEN CAST(ROUND(valor_pago * 100) AS INTEGER) ELSE 0 END)
         FROM lancamentos WHERE status <> 'cancelado' GROUP BY 1, 2, 3, 4, 5, 6, 7",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM agregado_mensal").execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO agregado_mensal (cliente_id, competencia, tipo, categoria_id, centavos, qtd)
         SELECT cliente_id, substr(data_competencia, 1, 7), tipo, COALESCE(categoria_id, 0),
                SUM(CAST(ROUND(valor * 100) AS INTEGER)), COUNT(*)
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
        crate::lgpd::excluir(&pool, &crate::armazem::Armazem::memoria(), c).await.unwrap();
        assert!(divergencias(&pool, None).await.unwrap().is_empty(), "após excluir o cliente");

        // reconstruir é idempotente
        reconstruir(&pool).await.unwrap();
        assert!(divergencias(&pool, None).await.unwrap().is_empty());
    }

    /// Dinheiro exato: 10.000 lançamentos de R$ 0,10 somam R$ 1.000,00 em
    /// centavos inteiros. A soma ingênua em ponto flutuante erra a 10ª casa.
    #[tokio::test]
    async fn somas_em_centavos_sao_exatas() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let c = clientes[0].id;
        let fonte: i64 = sqlx::query_scalar("SELECT id FROM fontes WHERE cliente_id = ? LIMIT 1").bind(c).fetch_one(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        for i in 0..10_000 {
            sqlx::query(
                "INSERT INTO lancamentos (cliente_id, tipo, valor, data_competencia, status, fonte_id, id_externo)
                 VALUES (?, 'receita', 0.1, '2031-03-10', 'aberto', ?, ?)",
            )
            .bind(c)
            .bind(fonte)
            .bind(format!("centavo-{i}"))
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        // somando em f64, um a um (como faria um laço ou um banco sem soma compensada), erra
        let flutuante = (0..10_000).fold(0.0_f64, |acc, _| acc + 0.1);
        assert_ne!(flutuante, 1000.0, "ponto flutuante acumula erro (por isso os centavos)");

        let agregado: f64 = sqlx::query_scalar("SELECT valor FROM vw_dre_agregada WHERE cliente_id = ? AND competencia = '2031-03'")
            .bind(c).fetch_one(&pool).await.unwrap();
        let visao: f64 = sqlx::query_scalar("SELECT SUM(valor) FROM vw_dre_mensal WHERE cliente_id = ? AND competencia = '2031-03'")
            .bind(c).fetch_one(&pool).await.unwrap();
        let resumo = crate::metricas::resumo(&pool, c, Some("2031-03".into())).await.unwrap();
        assert_eq!(agregado, 1000.0);
        assert_eq!(visao, 1000.0);
        assert_eq!(resumo.receita, 1000.0);
        assert!(divergencias(&pool, Some(c)).await.unwrap().is_empty());
    }
}
