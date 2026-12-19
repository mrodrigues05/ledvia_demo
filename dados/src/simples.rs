//! Estimativa do DAS do Simples Nacional, passo a passo.
//!
//! Tabelas da LC 123/2006 com a redação da LC 155/2016 (em vigor desde
//! 2018): alíquota efetiva = (RBT12 × alíquota nominal − parcela a deduzir)
//! ÷ RBT12; DAS = receita bruta do mês × alíquota efetiva. Fator R: folha de
//! 12 meses ÷ RBT12 ≥ 28% leva as atividades sujeitas ao fator R do Anexo V
//! para o Anexo III.
//!
//! É uma ESTIMATIVA para planejamento: não trata segregação de receitas
//! (ST, monofásicos, exportação, ISS retido), sublimite estadual de ICMS/ISS
//! (R$ 3,6 milhões) nem receitas de mais de um anexo. O valor oficial é o do
//! PGDAS-D.

use sqlx::SqlitePool;

pub use motor::simples::*;

#[derive(Debug, thiserror::Error)]
pub enum ErroSimples {
    #[error("{0}")]
    Invalido(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// Receita bruta (grupo receita_bruta da DRE) por mês, em centavos, de `de` a `ate` inclusive.
async fn receita_bruta_meses(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.competencia, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0
           AND a.tipo = 'receita' AND c.grupo_dre = 'receita_bruta'
         GROUP BY a.competencia ORDER BY a.competencia",
    )
    .bind(cliente_id)
    .bind(de)
    .bind(ate)
    .fetch_all(pool)
    .await
}

/// Estima o DAS do mês. `folha_informada` substitui a folha somada das categorias.
/// Lê a base e entrega a conta ao motor (a mesma que roda na página).
pub async fn estimar(pool: &SqlitePool, cliente_id: i64, competencia: &str, folha_informada: Option<f64>) -> Result<EstimativaDas, ErroSimples> {
    let cfg: Option<(Option<String>, Option<String>, i64)> =
        sqlx::query_as("SELECT regime_tributario, anexo_simples, fator_r FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?;
    let Some((regime, anexo, sujeito_fator_r)) = cfg else { return Err(ErroSimples::Invalido("cliente não encontrado".into())) };
    let Some((ini12, fim12)) = janela_12m(competencia) else {
        return Err(ErroSimples::Invalido("competência inválida; use AAAA-MM".into()));
    };
    let meses = receita_bruta_meses(pool, cliente_id, &ini12, &fim12).await?;
    let receita_mes_c: i64 = receita_bruta_meses(pool, cliente_id, competencia, competencia).await?.first().map(|(_, c)| *c).unwrap_or(0);
    let folha = if sujeito_fator_r == 1 {
        Some(match folha_informada {
            Some(f) => (f, vec![], true),
            None => {
                let linhas: Vec<(String, i64)> = sqlx::query_as(
                    "SELECT c.nome, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
                     WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0 AND a.tipo = 'despesa'
                     GROUP BY c.nome",
                )
                .bind(cliente_id)
                .bind(&ini12)
                .bind(&fim12)
                .fetch_all(pool)
                .await?;
                let folha: Vec<(String, i64)> = linhas.into_iter().filter(|(n, _)| e_folha(n)).collect();
                (folha.iter().map(|(_, c)| *c).sum::<i64>() as f64 / 100.0, folha.into_iter().map(|(n, _)| n).collect(), false)
            }
        })
    } else {
        None
    };
    calcular(&InsumosDas {
        competencia,
        anexo: anexo.as_deref(),
        regime: regime.as_deref(),
        receitas_12m_c: &meses,
        receita_mes_c,
        folha,
    })
    .map_err(ErroSimples::Invalido)
}

/// Grava o anexo do Simples e se a atividade está sujeita ao fator R.
pub async fn configurar(pool: &SqlitePool, cliente_id: i64, anexo: Option<&str>, fator_r: bool) -> Result<(), ErroSimples> {
    if anexo.is_some_and(|a| tabela(a).is_none()) {
        return Err(ErroSimples::Invalido("anexo deve ser I, II, III, IV ou V".into()));
    }
    sqlx::query("UPDATE clientes SET anexo_simples = ?, fator_r = ? WHERE id = ?").bind(anexo).bind(fator_r).bind(cliente_id).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn estimativa_sobre_a_demo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let comp = crate::metricas::resumo(&pool, c, None).await.unwrap().competencia;
        // a demo já vem com o Anexo I na padaria (Simples Nacional)
        assert_eq!(estimar(&pool, c, &comp, None).await.unwrap().anexo_aplicado, "I");
        configurar(&pool, c, None, false).await.unwrap();
        assert!(estimar(&pool, c, &comp, None).await.is_err(), "sem anexo configurado");
        configurar(&pool, c, Some("III"), false).await.unwrap();
        let e = estimar(&pool, c, &comp, None).await.unwrap();
        let (_, _, _, ef) = aliquota_efetiva("III", e.rbt12).unwrap();
        assert_eq!(e.aliquota_efetiva, ef);
        assert!((e.das_estimado - arred(e.receita_mes * ef, 2)).abs() < 0.001);
        assert!(e.passos.last().unwrap().starts_with("DAS estimado"));
        // fator R com folha informada: 30% → Anexo III; 10% → Anexo V
        configurar(&pool, c, Some("V"), true).await.unwrap();
        let alta = estimar(&pool, c, &comp, Some(e.rbt12 * 0.30)).await.unwrap();
        assert_eq!(alta.anexo_aplicado, "III");
        let baixa = estimar(&pool, c, &comp, Some(e.rbt12 * 0.10)).await.unwrap();
        assert_eq!(baixa.anexo_aplicado, "V");
        assert!(baixa.das_estimado > alta.das_estimado);
        assert!(configurar(&pool, c, Some("VII"), false).await.is_err());
    }
}
