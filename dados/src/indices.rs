//! Guarda dos índices (ver a migração 0040): nenhum índice redundante, e as consultas que
//! justificam os índices que parecem sobrar continuam usando cada um.

#[cfg(test)]
mod testes {
    use sqlx::Row;

    async fn banco() -> (sqlx::SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}?mode=rwc", dir.path().join("i.db").display());
        (crate::conectar(&url).await.unwrap(), dir)
    }

    async fn plano(pool: &sqlx::SqlitePool, sql: &str) -> String {
        let linhas = sqlx::query(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {sql}"))).fetch_all(pool).await.unwrap();
        linhas.iter().map(|l| l.get::<String, _>(3)).collect::<Vec<_>>().join(" | ")
    }

    #[tokio::test]
    async fn nenhum_indice_e_o_comeco_de_outro() {
        let (pool, _d) = banco().await;
        let tabelas: Vec<String> =
            sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '_sqlx%'")
                .fetch_all(&pool)
                .await
                .unwrap();
        let mut redundantes = Vec::new();
        for t in tabelas {
            // (nome, único, parcial, colunas; expressão vira "<expr>")
            let mut idx: Vec<(String, bool, bool, Vec<String>)> = Vec::new();
            let lista = sqlx::query(sqlx::AssertSqlSafe(format!("PRAGMA index_list('{t}')"))).fetch_all(&pool).await.unwrap();
            for l in lista {
                let nome: String = l.get(1);
                let cols = sqlx::query(sqlx::AssertSqlSafe(format!("PRAGMA index_xinfo('{nome}')"))).fetch_all(&pool).await.unwrap();
                let cols: Vec<String> = cols
                    .iter()
                    .filter(|c| c.get::<i64, _>(5) == 1)
                    .map(|c| c.get::<Option<String>, _>(2).unwrap_or_else(|| "<expr>".into()))
                    .collect();
                idx.push((nome, l.get::<i64, _>(2) == 1, l.get::<i64, _>(4) == 1, cols));
            }
            for a in &idx {
                for b in &idx {
                    let (unico_a, parcial) = (a.1, a.2 || b.2);
                    if a.0 == b.0 || parcial || unico_a || a.3.contains(&"<expr>".to_string()) {
                        continue;
                    }
                    if a.3.len() <= b.3.len() && b.3[..a.3.len()] == a.3[..] {
                        redundantes.push(format!("{t}: {} {:?} é o começo de {} {:?}", a.0, a.3, b.0, b.3));
                    }
                }
            }
        }
        assert!(redundantes.is_empty(), "índices redundantes:\n{}", redundantes.join("\n"));
    }

    #[tokio::test]
    async fn os_indices_que_parecem_sobrar_tem_uso() {
        let (pool, _d) = banco().await;
        // o assistente pergunta por faixa de valor
        let p = plano(&pool, "SELECT COUNT(*) FROM vw_lancamentos WHERE cliente_id = 1 AND tipo = 'despesa' AND valor > 10000").await;
        assert!(p.contains("ix_lanc_cliente_tipo_valor"), "{p}");
        // duplicidade entre fontes pelo valor ao centavo
        let p = plano(
            &pool,
            "SELECT a.id, b.id FROM lancamentos a JOIN lancamentos b ON b.cliente_id = a.cliente_id AND b.id > a.id
             AND b.fonte_id <> a.fonte_id AND b.tipo = a.tipo
             AND CAST(ROUND(b.valor * 100) AS INTEGER) = CAST(ROUND(a.valor * 100) AS INTEGER) WHERE a.cliente_id = 1",
        )
        .await;
        assert!(p.contains("ix_lanc_centavos"), "{p}");
        // reprocessar a camada bruta: última versão de cada registro
        let p = plano(
            &pool,
            "SELECT r.id FROM registros_brutos r WHERE r.fonte_id = 1 AND r.id = (SELECT MAX(r2.id) FROM registros_brutos r2
             WHERE r2.fonte_id = r.fonte_id AND r2.entidade = r.entidade AND r2.id_externo = r.id_externo)",
        )
        .await;
        assert!(p.contains("ix_brutos_ultima_versao"), "{p}");
    }
}
