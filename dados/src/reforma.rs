//! Simulador da reforma tributária: lê receita e compras da base e entrega a
//! conta ao motor (`motor::reforma`).

use sqlx::SqlitePool;

pub use motor::reforma::*;

use crate::simples::{e_folha, estimar, janela_12m, ErroSimples};

/// Parte das vendas a empresas quando o escritório não informa.
pub const FRACAO_B2B_PADRAO: f64 = 0.5;

/// Simula ficar no DAS × recolher IBS/CBS por fora com os 12 meses anteriores à competência.
pub async fn simular_cliente(
    pool: &SqlitePool,
    cliente_id: i64,
    competencia: &str,
    fracao_b2b: Option<f64>,
    parametros: Parametros,
) -> Result<Simulacao, ErroSimples> {
    let e = estimar(pool, cliente_id, competencia, None).await?;
    let nome: String = sqlx::query_scalar("SELECT nome FROM clientes WHERE id = ?").bind(cliente_id).fetch_one(pool).await?;
    let Some((ini12, fim12)) = janela_12m(competencia) else {
        return Err(ErroSimples::Invalido("competência inválida; use AAAA-MM".into()));
    };
    // compras com crédito: custos e despesas operacionais/outras, sem folha
    // (impostos, despesas financeiras e folha não geram crédito de IBS/CBS)
    let linhas: Vec<(String, i64)> = sqlx::query_as(
        "SELECT c.nome, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0 AND a.tipo = 'despesa'
           AND c.grupo_dre IN ('custos', 'despesas_operacionais', 'outras_despesas')
         GROUP BY c.nome",
    )
    .bind(cliente_id)
    .bind(&ini12)
    .bind(&fim12)
    .fetch_all(pool)
    .await?;
    let compras_c: i64 = linhas.iter().filter(|(n, _)| !e_folha(n)).map(|(_, c)| c.abs()).sum();
    let mut compras = compras_c as f64 / 100.0;
    if e.meses_base > 0 && e.meses_base < 12 {
        compras = compras / e.meses_base as f64 * 12.0; // como o RBT12 proporcional
    }
    let informada = fracao_b2b.is_some();
    let mut s = simular(&Insumos {
        empresa: &nome,
        anexo: &e.anexo_aplicado,
        rbt12: e.rbt12,
        compras_creditaveis: compras,
        fracao_b2b: fracao_b2b.unwrap_or(FRACAO_B2B_PADRAO),
        parametros,
    })
    .map_err(ErroSimples::Invalido)?;
    s.premissas.insert(0, format!("Compras com crédito = custos e despesas sem folha, impostos e financeiras de 12 meses: {}.", crate::simples::brl(compras)));
    if !informada {
        s.premissas.insert(0, "Vendas a empresas em 50% da receita: informe a parte real para afinar.".into());
    }
    if e.meses_base > 0 && e.meses_base < 12 {
        s.premissas.insert(0, format!("Só {} meses com receita: receita e compras anualizadas (média × 12).", e.meses_base));
    }
    Ok(s)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn simula_a_padaria_com_conta_e_lei() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let padaria = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        crate::simples::configurar(&pool, padaria, Some("I"), false).await.unwrap();
        let comp = crate::metricas::competencia_padrao(&pool, padaria).await.unwrap();
        let s = simular_cliente(&pool, padaria, &comp, None, Parametros::default()).await.unwrap();
        assert_eq!(s.anexo, "I");
        assert!(s.dentro.custo_empresa > 0.0 && s.por_fora.custo_empresa > 0.0);
        assert!(s.premissas.iter().any(|p| p.contains("50%")));
        assert!(s.premissas.iter().any(|p| p.starts_with("Compras com crédito")));
        assert!(!s.legislacao.is_empty());
        let s2 = simular_cliente(&pool, padaria, &comp, Some(1.0), Parametros::default()).await.unwrap();
        assert!(s2.credito_extra > s.credito_extra);
        assert!(!s2.premissas.iter().any(|p| p.contains("50%")));
    }
}
