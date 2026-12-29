//! MEI: lê da base o ano até a competência e entrega ao motor ([`motor::mei`]).

use sqlx::SqlitePool;

pub use motor::mei::*;

use crate::simples::ErroSimples;

/// O painel do MEI na competência. Sem atividade informada, vem sem estimativa.
pub async fn painel(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Painel, ErroSimples> {
    let Some((ano, _)) = crate::util::parse_competencia(competencia) else {
        return Err(ErroSimples::Invalido("competência inválida; use AAAA-MM".into()));
    };
    let cfg: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT atividade_mei, data_abertura FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?;
    let Some((atividade, abertura)) = cfg else { return Err(ErroSimples::Invalido("cliente não encontrado".into())) };
    let linhas = crate::presumido::linhas(pool, cliente_id, &format!("{ano}-01"), competencia).await?;
    motor::mei::painel(&Insumos { competencia, atividade: atividade.as_deref().unwrap_or_default(), abertura: abertura.as_deref(), linhas: &linhas })
        .map_err(ErroSimples::Invalido)
}

/// Grava a atividade do MEI (`None` ou vazio = não informado).
pub async fn configurar(pool: &SqlitePool, cliente_id: i64, atividade: Option<&str>) -> Result<(), ErroSimples> {
    let atividade = atividade.filter(|a| !a.is_empty());
    validar(atividade).map_err(ErroSimples::Invalido)?;
    sqlx::query("UPDATE clientes SET atividade_mei = ? WHERE id = ?").bind(atividade).bind(cliente_id).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn mei_com_atividade_e_abertura_do_cadastro() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let v = painel(&pool, c, "2026-11").await.unwrap();
        assert!(v.estimativa.is_none() && v.atividade.is_none());
        assert!(configurar(&pool, c, Some("x")).await.is_err());
        configurar(&pool, c, Some("servicos")).await.unwrap();
        sqlx::query("UPDATE clientes SET data_abertura = '2026-07-10' WHERE id = ?").bind(c).execute(&pool).await.unwrap();
        let e = painel(&pool, c, "2026-11").await.unwrap().estimativa.unwrap();
        assert_eq!((e.das_centavos, e.limite_centavos, e.meses_no_limite), (8_605, 4_050_000, 6));
        // a receita é a da base, desde julho
        assert!(e.receita_ano_centavos > 0);
        configurar(&pool, c, Some("")).await.unwrap();
        assert!(painel(&pool, c, "2026-11").await.unwrap().estimativa.is_none());
    }
}
