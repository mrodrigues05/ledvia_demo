//! "Quem é afetado": lê cada cliente da carteira e entrega ao motor ([`motor::afetados`]), que refaz
//! as contas com e sem cada mudança de 2027.

use sqlx::SqlitePool;

pub use motor::afetados::*;

use crate::simples::{Base, ErroSimples, JANELA_NOVA_DESDE};

/// Os clientes `ids` por regra de 2027, no DAS (ou no trimestre) de `competencia`.
pub async fn painel(pool: &SqlitePool, ids: &[i64], competencia: &str) -> Result<Painel, ErroSimples> {
    if crate::util::parse_competencia(competencia).is_none() || competencia < JANELA_NOVA_DESDE {
        return Err(ErroSimples::Invalido(format!("use uma competência de {JANELA_NOVA_DESDE} em diante (AAAA-MM)")));
    }
    let mut clientes = Vec::new();
    for &id in ids {
        let cfg: Option<(String, Option<String>)> = sqlx::query_as("SELECT nome, regime_tributario FROM clientes WHERE id = ?").bind(id).fetch_optional(pool).await?;
        let Some((nome, regime)) = cfg else { continue };
        let efeitos = match regime.as_deref() {
            Some("simples_nacional") => Base::ler(pool, id, competencia, competencia).await?.efeitos_2027(competencia),
            Some("lucro_presumido") => {
                let ultimos: Vec<(String, i64)> = sqlx::query_as(
                    "SELECT a.competencia, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
                     WHERE a.cliente_id = ? AND a.competencia < ? AND a.qtd > 0 AND a.tipo = 'receita' AND c.grupo_dre = 'receita_bruta'
                     GROUP BY a.competencia ORDER BY a.competencia DESC LIMIT 3",
                )
                .bind(id)
                .bind(competencia)
                .fetch_all(pool)
                .await?;
                do_presumido(&ultimos).into_iter().collect()
            }
            _ => Vec::new(),
        };
        clientes.push((id, nome, efeitos));
    }
    Ok(agrupar(competencia, clientes))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn a_demo_tem_afetados_pela_janela_de_2027_com_a_conta() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let ids: Vec<i64> = crate::demo::carregar_demo(&pool, &cofre).await.unwrap().iter().map(|c| c.id).collect();
        let p = painel(&pool, &ids, "2027-01").await.unwrap();
        assert_eq!(p.clientes_olhados, 4);
        let j = p.regras.iter().find(|r| r.caso == "janela_12m").unwrap();
        assert!(!j.afetados.is_empty());
        for a in &j.afetados {
            let e = &a.efeito;
            assert_eq!(e.diferenca_centavos, Some(e.com_centavos.unwrap() - e.sem_centavos.unwrap()));
            assert!(e.conta[0].contains("ainda não lançada"), "{:?}", e.conta);
        }
        assert!(painel(&pool, &ids, "2026-11").await.is_err());
    }
}
