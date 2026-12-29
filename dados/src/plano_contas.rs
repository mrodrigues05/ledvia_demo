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
        // contagem e soma por conta vêm do agregado mensal (mantido por gatilhos, sem os cancelados)
        "WITH por_conta AS (
             SELECT categoria_id, SUM(qtd) AS qtd, SUM(centavos) AS centavos FROM agregado_mensal
             WHERE cliente_id = ?1 AND qtd > 0 GROUP BY categoria_id)
         SELECT MIN(c.id), c.nome, c.tipo, MAX(c.grupo_dre), MAX(c.grupo_dre_manual),
                COALESCE(SUM(p.qtd), 0), COALESCE(SUM(p.centavos), 0) / 100.0
         FROM categorias c LEFT JOIN por_conta p ON p.categoria_id = c.id
         WHERE c.cliente_id = ?1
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

/// Versão das regras de `motor::classificar`. Suba quando uma regra mudar de grupo um nome já
/// usado. 2: venda de ativo, outras receitas, juros de empréstimo e palavras curtas (12/2026).
/// 3: venda cancelada vai para as deduções (12/2026). 4: devolução lançada em Vendas (despesa na
/// conta "Vendas") também vai para as deduções (12/2026).
const VERSAO_REGRAS: i64 = 4;

/// Aplica as regras atuais às categorias que o código classificou, uma vez por versão (na
/// abertura do banco). Não toca no que uma pessoa escolheu: a classificação manual e a de
/// planilha importada, que passa pela revisão da equipe antes de gravar. Devolve quantas mudaram.
pub async fn atualizar_automaticas(pool: &SqlitePool) -> Result<usize, sqlx::Error> {
    let feita: Option<i64> = sqlx::query_scalar("SELECT versao FROM regras_aplicadas WHERE regra = 'classificacao' AND versao = ?")
        .bind(VERSAO_REGRAS)
        .fetch_optional(pool)
        .await?;
    if feita.is_some() {
        return Ok(0);
    }
    let mut tx = pool.begin().await?;
    // a escrita vem primeiro: se dois processos abrem o banco juntos, só um segue
    let minha = sqlx::query("INSERT OR IGNORE INTO regras_aplicadas (regra, versao) VALUES ('classificacao', ?)").bind(VERSAO_REGRAS).execute(&mut *tx).await?;
    if minha.rows_affected() == 0 {
        return Ok(0);
    }
    let categorias: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT c.id, c.nome, c.tipo, c.grupo_dre FROM categorias c JOIN fontes f ON f.id = c.fonte_id
         WHERE c.grupo_dre_manual = 0 AND f.tipo <> 'planilha_lida'",
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut mudaram = 0;
    for (id, nome, tipo, grupo) in categorias {
        let novo = classificar(&nome, &tipo);
        if novo != grupo {
            sqlx::query("UPDATE categorias SET grupo_dre = ? WHERE id = ?").bind(novo).bind(id).execute(&mut *tx).await?;
            mudaram += 1;
        }
    }
    tx.commit().await?;
    Ok(mudaram)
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

    #[tokio::test]
    async fn regra_nova_chega_as_categorias_gravadas_sem_mexer_na_escolha_de_pessoa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        sqlx::query("INSERT INTO clientes (id, nome) VALUES (1, 'X')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO fontes (id, cliente_id, tipo, nome) VALUES (1, 1, 'omie', 'ERP'), (2, 1, 'planilha_lida', 'Planilha')").execute(&pool).await.unwrap();
        // como um banco de antes da mudança
        for (id, nome, tipo, grupo, manual, fonte) in [
            (1, "Venda de ativo imobilizado", "receita", "receita_bruta", 0, 1),
            (2, "Juros de empréstimo", "despesa", "nao_operacional", 0, 1),
            (3, "Manutenção das máquinas", "despesa", "deducoes", 0, 1),
            (4, "Outras receitas", "receita", "receita_bruta", 1, 1), // o contador escolheu
            (5, "Outras receitas", "receita", "receita_bruta", 0, 2), // revisada por pessoa na importação
            (6, "Aluguel", "despesa", "despesas_operacionais", 0, 1),
            (7, "Vendas de mercadorias", "despesa", "custos", 0, 1), // devolução lançada em Vendas
        ] {
            sqlx::query("INSERT INTO categorias (id, cliente_id, nome, tipo, grupo_dre, grupo_dre_manual, fonte_id, id_externo) VALUES (?, 1, ?, ?, ?, ?, ?, ?)")
                .bind(id).bind(nome).bind(tipo).bind(grupo).bind(manual).bind(fonte).bind(id.to_string())
                .execute(&pool).await.unwrap();
        }
        let grupos = || async { sqlx::query_scalar::<_, String>("SELECT grupo_dre FROM categorias ORDER BY id").fetch_all(&pool).await.unwrap() };
        // já aplicada quando o banco abriu: não roda de novo
        assert_eq!(atualizar_automaticas(&pool).await.unwrap(), 0);
        assert_eq!(grupos().await[0], "receita_bruta");
        sqlx::query("DELETE FROM regras_aplicadas").execute(&pool).await.unwrap();
        assert_eq!(atualizar_automaticas(&pool).await.unwrap(), 4);
        assert_eq!(grupos().await, ["outras_receitas", "despesas_financeiras", "despesas_operacionais", "receita_bruta", "receita_bruta", "despesas_operacionais", "deducoes"]);
        assert_eq!(atualizar_automaticas(&pool).await.unwrap(), 0);
    }
}
