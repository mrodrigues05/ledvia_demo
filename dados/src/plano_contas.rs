//! Plano de contas gerencial: de-para editável de categoria → grupo da DRE.
//!
//! A ingestão classifica cada categoria por palavras-chave (`classificar`).
//! Aqui o contador corrige: a escolha dele fica marcada como manual
//! (`grupo_dre_manual = 1`) e nenhuma ingestão futura a sobrescreve.
//! Uma categoria com o mesmo nome e tipo vinda de fontes diferentes
//! (planilha e ERP, por exemplo) é a mesma conta: muda junto.

use serde::Serialize;
use sqlx::SqlitePool;

use crate::classificar::{GRUPOS_DRE, classificar, rotulo_grupo};

#[derive(Debug, thiserror::Error)]
pub enum ErroPlano {
    #[error("{0}")]
    Invalido(String),
    #[error("categoria não encontrada")]
    NaoEncontrada,
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// Grupos aceitos no de-para: os da DRE mais "fora da DRE" (transferências,
/// aportes, empréstimos), que não entram em receita nem despesa.
pub fn grupos_validos() -> Vec<(&'static str, &'static str)> {
    GRUPOS_DRE
        .iter()
        .copied()
        .chain([("nao_operacional", "Fora da DRE (transferências, aportes, empréstimos)")])
        .collect()
}

pub fn rotulo(grupo: &str) -> &str {
    if grupo == "nao_operacional" { "Fora da DRE" } else { rotulo_grupo(grupo) }
}

#[derive(Debug, Clone, Serialize)]
pub struct ContaGerencial {
    /// Id de uma das categorias (a de menor id); serve de chave na edição.
    pub id: i64,
    pub nome: String,
    /// "receita" | "despesa"
    pub tipo: String,
    pub grupo: String,
    pub rotulo_grupo: String,
    /// true = definido pelo contador.
    pub manual: bool,
    /// O que a classificação automática escolheria.
    pub sugerido: String,
    pub lancamentos: i64,
    /// Soma dos lançamentos não cancelados da categoria (todas as datas).
    pub total: f64,
}

/// Plano de contas do cliente, com uso de cada conta. Não classificadas primeiro.
pub async fn listar(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<ContaGerencial>, sqlx::Error> {
    let linhas: Vec<(i64, String, String, String, i64, i64, f64)> = sqlx::query_as(
        "SELECT MIN(c.id), c.nome, c.tipo, MAX(c.grupo_dre), MAX(c.grupo_dre_manual),
                (SELECT COUNT(*) FROM lancamentos l JOIN categorias c2 ON c2.id = l.categoria_id
                  WHERE c2.cliente_id = c.cliente_id AND c2.nome = c.nome AND c2.tipo = c.tipo AND l.status <> 'cancelado'),
                (SELECT COALESCE(SUM(CAST(ROUND(l.valor * 100) AS INTEGER)), 0) / 100.0 FROM lancamentos l JOIN categorias c2 ON c2.id = l.categoria_id
                  WHERE c2.cliente_id = c.cliente_id AND c2.nome = c.nome AND c2.tipo = c.tipo AND l.status <> 'cancelado')
         FROM categorias c WHERE c.cliente_id = ?
         GROUP BY c.nome, c.tipo
         ORDER BY CASE WHEN MAX(c.grupo_dre) = 'nao_classificado' THEN 0 ELSE 1 END, c.tipo DESC, c.nome",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    Ok(linhas
        .into_iter()
        .map(|(id, nome, tipo, grupo, manual, lancamentos, total)| ContaGerencial {
            sugerido: classificar(&nome, &tipo).to_string(),
            rotulo_grupo: rotulo(&grupo).to_string(),
            id,
            nome,
            tipo,
            grupo,
            manual: manual == 1,
            lancamentos,
            total,
        })
        .collect())
}

/// Reclassifica a conta `categoria_id` (e as homônimas do mesmo tipo).
/// `Some(grupo)` grava como manual; `None` volta para a classificação automática.
pub async fn reclassificar(
    pool: &SqlitePool,
    cliente_id: i64,
    categoria_id: i64,
    grupo: Option<&str>,
) -> Result<ContaGerencial, ErroPlano> {
    let (nome, tipo): (String, String) = sqlx::query_as("SELECT nome, tipo FROM categorias WHERE id = ? AND cliente_id = ?")
        .bind(categoria_id)
        .bind(cliente_id)
        .fetch_optional(pool)
        .await?
        .ok_or(ErroPlano::NaoEncontrada)?;
    let (novo, manual) = match grupo {
        Some(g) => {
            if !grupos_validos().iter().any(|(v, _)| *v == g) {
                let lista: Vec<&str> = grupos_validos().iter().map(|(v, _)| *v).collect();
                return Err(ErroPlano::Invalido(format!("grupo '{g}' inválido; use um de: {}", lista.join(", "))));
            }
            (g.to_string(), 1)
        }
        None => (classificar(&nome, &tipo).to_string(), 0),
    };
    sqlx::query("UPDATE categorias SET grupo_dre = ?, grupo_dre_manual = ? WHERE cliente_id = ? AND nome = ? AND tipo = ?")
        .bind(&novo)
        .bind(manual)
        .bind(cliente_id)
        .bind(&nome)
        .bind(&tipo)
        .execute(pool)
        .await?;
    listar(pool, cliente_id)
        .await?
        .into_iter()
        .find(|c| c.nome == nome && c.tipo == tipo)
        .ok_or(ErroPlano::NaoEncontrada)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn reclassifica_e_volta_ao_automatico() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let id = clientes[0].id;

        let plano = listar(&pool, id).await.unwrap();
        assert!(!plano.is_empty());
        assert!(plano.iter().all(|c| !c.manual));
        let conta = plano.iter().find(|c| c.tipo == "despesa" && c.lancamentos > 0).unwrap().clone();

        // muda o grupo: a DRE do mês passa a refletir na hora
        let antes = crate::metricas::dre_mes(&pool, id, "2026-11").await.unwrap();
        let mudada = reclassificar(&pool, id, conta.id, Some("outras_despesas")).await.unwrap();
        assert!(mudada.manual);
        assert_eq!(mudada.grupo, "outras_despesas");
        let depois = crate::metricas::dre_mes(&pool, id, "2026-11").await.unwrap();
        let total = |v: &[(String, f64)]| v.iter().map(|x| x.1).sum::<f64>();
        assert!((total(&antes) - total(&depois)).abs() < 0.05, "reclassificar não cria nem some com dinheiro");

        // volta ao automático
        let auto = reclassificar(&pool, id, conta.id, None).await.unwrap();
        assert!(!auto.manual);
        assert_eq!(auto.grupo, auto.sugerido);

        // validação e isolamento por cliente
        assert!(matches!(reclassificar(&pool, id, conta.id, Some("xpto")).await, Err(ErroPlano::Invalido(_))));
        assert!(matches!(reclassificar(&pool, clientes[1].id, conta.id, None).await, Err(ErroPlano::NaoEncontrada)));
    }
}
