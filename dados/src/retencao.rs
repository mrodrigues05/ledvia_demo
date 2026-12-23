//! Retenção da camada bruta: versões substituídas de um registro saem depois de N anos
//! (padrão 5, `RETENCAO_BRUTO_ANOS`). **Prazo a validar com advogado e especialista fiscal**:
//! 5 anos acompanha o prazo para o Fisco rever um lançamento (CTN, arts. 150 §4º e 173).
//!
//! O que sai: uma versão do payload que foi substituída por outra mais nova da mesma fonte e do
//! mesmo registro (`fonte_id, entidade, id_externo`) há mais de N anos, e que nenhuma tabela
//! padronizada aponta (`bruto_id`). O prazo conta da chegada da versão que a substituiu.
//!
//! O que nunca sai: a versão atual de cada registro (o reprocessamento e o recibo de cada
//! número dependem dela), nem nada que a camada padronizada use. Dados da empresa inteira
//! saem pela exclusão da empresa (`lgpd::excluir`), não por aqui.
//!
//! Relógio errado: o "agora" nunca passa da chegada do registro mais recente do banco, então um
//! servidor com a data no futuro não apaga nada além do que apagaria hoje.

use serde::Serialize;
use sqlx::SqlitePool;

pub const ANOS_PADRAO: i64 = 5;
/// Menos que isso, não: o histórico tem de cobrir o prazo de revisão fiscal.
pub const ANOS_MINIMO: i64 = 5;
const LOTE: i64 = 5_000;

const TABELAS_PADRONIZADAS: &[&str] = &["categorias", "contas_bancarias", "contrapartes", "lancamentos", "movimentos_bancarios", "notas_fiscais"];

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Execucao {
    pub executada_em: String,
    pub anos: i64,
    pub corte: String,
    pub removidos: i64,
    pub ms: i64,
}

/// `RETENCAO_BRUTO_ANOS`, nunca abaixo do mínimo.
pub fn anos_do_ambiente() -> i64 {
    anos_validos(std::env::var("RETENCAO_BRUTO_ANOS").ok().as_deref())
}

fn anos_validos(valor: Option<&str>) -> i64 {
    match valor.map(str::trim).filter(|v| !v.is_empty()) {
        None => ANOS_PADRAO,
        Some(v) => match v.parse::<i64>() {
            Ok(n) if n >= ANOS_MINIMO => n,
            _ => {
                tracing::warn!("RETENCAO_BRUTO_ANOS={v} inválido ou abaixo de {ANOS_MINIMO}; usando {ANOS_PADRAO}");
                ANOS_PADRAO
            }
        },
    }
}

/// Apaga as versões vencidas em lotes curtos (o banco não fica preso) e registra a execução.
pub async fn aplicar(pool: &SqlitePool, anos: i64, agora: chrono::NaiveDateTime) -> Result<Execucao, sqlx::Error> {
    let inicio = std::time::Instant::now();
    let anos = anos.max(ANOS_MINIMO);
    let agora = agora.format("%Y-%m-%d %H:%M:%S").to_string();
    let corte: String = sqlx::query_scalar(
        "SELECT datetime(MIN(?1, COALESCE((SELECT MAX(recebido_em) FROM registros_brutos), ?1)), '-' || ?2 || ' years')",
    )
    .bind(&agora)
    .bind(anos)
    .fetch_one(pool)
    .await?;

    // Numa conexão só, que é descartada no fim (nunca volta ao pool): a tabela temporária dos
    // ids em uso vive nela, e a checagem de chave estrangeira fica desligada só nela. Sem isso,
    // cada versão apagada faria o SQLite procurar `bruto_id` nas seis tabelas padronizadas (sem
    // índice): 200 mil lançamentos lidos por linha apagada. A checagem já está feita aqui:
    // nenhuma versão apagada está em `brutos_em_uso`, e a camada padronizada só passa a apontar
    // para versões novas (a atual de cada registro, que nunca sai).
    let mut c = pool.acquire().await?.detach();
    sqlx::query("PRAGMA foreign_keys = OFF").execute(&mut c).await?;
    sqlx::query("CREATE TEMP TABLE IF NOT EXISTS brutos_em_uso (id INTEGER PRIMARY KEY)").execute(&mut c).await?;
    sqlx::query("DELETE FROM brutos_em_uso").execute(&mut c).await?;
    for t in TABELAS_PADRONIZADAS {
        sqlx::query(sqlx::AssertSqlSafe(format!("INSERT OR IGNORE INTO brutos_em_uso SELECT bruto_id FROM {t} WHERE bruto_id IS NOT NULL")))
            .execute(&mut c)
            .await?;
    }
    let mut removidos = 0_i64;
    loop {
        let r = sqlx::query(
            "DELETE FROM registros_brutos WHERE id IN (
                 SELECT v.id FROM registros_brutos v
                 WHERE v.recebido_em < ?1
                   AND EXISTS (SELECT 1 FROM registros_brutos n
                               WHERE n.fonte_id = v.fonte_id AND n.entidade = v.entidade AND n.id_externo = v.id_externo
                                 AND n.id > v.id AND n.recebido_em < ?1)
                   AND v.id NOT IN (SELECT id FROM brutos_em_uso)
                 LIMIT ?2)",
        )
        .bind(&corte)
        .bind(LOTE)
        .execute(&mut c)
        .await?;
        removidos += r.rows_affected() as i64;
        if (r.rows_affected() as i64) < LOTE {
            break;
        }
        tokio::task::yield_now().await;
    }
    sqlx::query("DELETE FROM brutos_em_uso").execute(&mut c).await?;
    let ms = inicio.elapsed().as_millis() as i64;
    sqlx::query("INSERT INTO retencao_execucoes (executada_em, anos, corte, removidos, ms) VALUES (?, ?, ?, ?, ?)")
        .bind(&agora)
        .bind(anos)
        .bind(&corte)
        .bind(removidos)
        .bind(ms)
        .execute(&mut c)
        .await?;
    Ok(Execucao { executada_em: agora, anos, corte, removidos, ms })
}

/// A execução mais recente (para a tela de operação).
pub async fn ultima(pool: &SqlitePool) -> Result<Option<Execucao>, sqlx::Error> {
    let r: Option<(String, i64, String, i64, i64)> =
        sqlx::query_as("SELECT executada_em, anos, corte, removidos, ms FROM retencao_execucoes ORDER BY id DESC LIMIT 1").fetch_optional(pool).await?;
    Ok(r.map(|(executada_em, anos, corte, removidos, ms)| Execucao { executada_em, anos, corte, removidos, ms }))
}

#[cfg(test)]
mod testes {
    use super::*;
    use chrono::NaiveDateTime;

    fn em(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    #[test]
    fn prazo_nunca_abaixo_do_minimo() {
        assert_eq!(anos_validos(None), 5);
        assert_eq!(anos_validos(Some("10")), 10);
        assert_eq!(anos_validos(Some("2")), 5);
        assert_eq!(anos_validos(Some("cinco")), 5);
    }

    #[tokio::test]
    async fn so_saem_versoes_substituidas_ha_mais_do_prazo() {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::conectar(&format!("sqlite://{}?mode=rwc", dir.path().join("r.db").display())).await.unwrap();
        let cliente: i64 = sqlx::query_scalar("INSERT INTO clientes (nome) VALUES ('Padaria Exemplo') RETURNING id").fetch_one(&pool).await.unwrap();
        let fonte: i64 = sqlx::query_scalar("INSERT INTO fontes (cliente_id, tipo, nome) VALUES (?, 'planilha', 'Extrato') RETURNING id")
            .bind(cliente)
            .fetch_one(&pool)
            .await
            .unwrap();
        let ing: i64 = sqlx::query_scalar("INSERT INTO ingestoes (fonte_id, cliente_id, status) VALUES (?, ?, 'sucesso') RETURNING id")
            .bind(fonte)
            .bind(cliente)
            .fetch_one(&pool)
            .await
            .unwrap();
        let bruto = |reg: &'static str, versao: &'static str, quando: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, i64>(
                    "INSERT INTO registros_brutos (ingestao_id, fonte_id, cliente_id, entidade, id_externo, payload, hash, recebido_em)
                     VALUES (?, ?, ?, 'linha', ?, '{}', ?, ?) RETURNING id",
                )
                .bind(ing)
                .bind(fonte)
                .bind(cliente)
                .bind(reg)
                .bind(versao)
                .bind(quando)
                .fetch_one(&pool)
                .await
                .unwrap()
            }
        };
        // A: a1 (2018) trocada por a2 em 2019; a2 trocada por a3 em 2025. Com corte em 2020, só a1 sai
        let a1 = bruto("A", "a1", "2018-03-01 10:00:00").await;
        let a2 = bruto("A", "a2", "2019-03-01 10:00:00").await;
        let a3 = bruto("A", "a3", "2025-03-01 10:00:00").await;
        // B: versão única de 2015 (atual): fica
        let b1 = bruto("B", "b1", "2015-01-01 10:00:00").await;
        // C: v1 antiga, trocada há muito, mas um lançamento ainda aponta para ela: fica
        let c1 = bruto("C", "c1", "2016-01-01 10:00:00").await;
        let _c2 = bruto("C", "c2", "2017-01-01 10:00:00").await;
        sqlx::query(
            "INSERT INTO lancamentos (cliente_id, fonte_id, id_externo, tipo, descricao, valor, data_competencia, status, bruto_id)
             VALUES (?, ?, 'C', 'despesa', 'Aluguel', 100, '2016-01-01', 'quitado', ?)",
        )
        .bind(cliente)
        .bind(fonte)
        .bind(c1)
        .execute(&pool)
        .await
        .unwrap();

        let ids = || async { sqlx::query_scalar::<_, i64>("SELECT id FROM registros_brutos ORDER BY id").fetch_all(&pool).await.unwrap() };

        // relógio errado (2040): o corte para no registro mais recente (2025) menos 5 anos
        let e = aplicar(&pool, 5, em("2040-01-01 00:00:00")).await.unwrap();
        assert_eq!(e.corte, "2020-03-01 10:00:00");
        assert_eq!(e.removidos, 1, "só a1 (trocada em 2019)");
        assert!(!ids().await.contains(&a1));
        assert!(ids().await.contains(&a2), "a2 foi trocada em 2025: ainda no prazo");

        // de novo, sem nada novo: nada sai
        assert_eq!(aplicar(&pool, 5, em("2040-01-01 00:00:00")).await.unwrap().removidos, 0);
        let restam = ids().await;
        for id in [a2, a3, b1, c1] {
            assert!(restam.contains(&id), "{id} deveria ficar");
        }
        assert_eq!(ultima(&pool).await.unwrap().unwrap().removidos, 0);
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM retencao_execucoes").fetch_one(&pool).await.unwrap();
        assert_eq!(n, 2);
    }
}
