//! Estimativa do Lucro Presumido: lê da base o ano até a competência e entrega ao motor
//! ([`motor::presumido`]), a mesma conta que roda na página.

use sqlx::SqlitePool;

pub use motor::presumido::*;

use crate::simples::ErroSimples;

/// O painel do trimestre da competência. Sem atividade informada, vem sem estimativa.
pub async fn painel(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Painel, ErroSimples> {
    let Some((ano, _)) = crate::util::parse_competencia(competencia) else {
        return Err(ErroSimples::Invalido("competência inválida; use AAAA-MM".into()));
    };
    let cfg: Option<(Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT regime_tributario, atividades_presumido, comparacao_regimes FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?;
    let Some((regime, atividades, informado)) = cfg else { return Err(ErroSimples::Invalido("cliente não encontrado".into())) };
    // a alíquota do ISS do município é a mesma informada para a comparação de regimes
    let iss_pontos = crate::comparar::ler_informado(informado.as_deref()).iss_pontos;
    let atividades = ler_atividades(atividades.as_deref());
    let linhas = linhas(pool, cliente_id, &format!("{ano}-01"), competencia).await?;
    let primeiro = primeiro_mes(pool, cliente_id).await?;
    motor::presumido::painel(&Insumos {
        competencia,
        regime: regime.as_deref(),
        atividades: &atividades,
        linhas: &linhas,
        primeiro_mes: primeiro.as_deref(),
        hoje: &chrono::Local::now().format("%Y-%m-%d").to_string(),
        parametros: Default::default(),
        iss_pontos,
    })
    .map_err(ErroSimples::Invalido)
}

/// O total de cada categoria por mês, de `de` a `ate`.
pub(crate) async fn linhas(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<Vec<Linha>, sqlx::Error> {
    let linhas: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT a.competencia, a.tipo, COALESCE(c.grupo_dre, 'nao_classificado'), COALESCE(c.nome, 'Sem categoria'), SUM(a.centavos)
         FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0
         GROUP BY 1, 2, 3, 4",
    )
    .bind(cliente_id)
    .bind(de)
    .bind(ate)
    .fetch_all(pool)
    .await?;
    Ok(linhas.into_iter().map(|(mes, tipo, grupo, categoria, centavos)| Linha { mes, tipo, grupo, categoria, centavos }).collect())
}

/// O primeiro mês com lançamento na base.
pub(crate) async fn primeiro_mes(pool: &SqlitePool, cliente_id: i64) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT MIN(competencia) FROM agregado_mensal WHERE cliente_id = ? AND qtd > 0").bind(cliente_id).fetch_one(pool).await
}

/// A coluna gravada → a lista do motor. Ausente ou ilegível = não informado.
pub(crate) fn ler_atividades(coluna: Option<&str>) -> Vec<Parte> {
    coluna.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
}

/// Grava as atividades do cliente no Lucro Presumido (lista vazia = não informado).
pub async fn configurar(pool: &SqlitePool, cliente_id: i64, atividades: &[Parte]) -> Result<(), ErroSimples> {
    validar(atividades).map_err(ErroSimples::Invalido)?;
    let texto = (!atividades.is_empty()).then(|| serde_json::to_string(atividades).unwrap_or_default());
    sqlx::query("UPDATE clientes SET atividades_presumido = ? WHERE id = ?").bind(texto).bind(cliente_id).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn os_clientes_do_presumido_da_demo_tem_o_cartao() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let todos = crate::demo::carregar_demo_ampliada(&pool, &cofre).await.unwrap();
        let mut n = 0;
        for c in todos.iter().filter(|c| c.regime_tributario.as_deref() == Some("lucro_presumido")) {
            n += 1;
            for comp in ["2026-02", "2026-09", "2026-11"] {
                let v = painel(&pool, c.id, comp).await.unwrap();
                let e = v.estimativa.unwrap_or_else(|| panic!("{} sem atividade", c.nome));
                assert!(e.total_centavos > 0 && e.receita_centavos > 0, "{}", c.nome);
                assert!(v.lancado.unwrap().irpj_csll_centavos > 0, "{}", c.nome);
                // a receita é a da DRE dos mesmos meses, ao centavo
                let dre: f64 = sqlx::query_scalar(
                    "SELECT SUM(l.valor) FROM lancamentos l JOIN categorias k ON k.id = l.categoria_id WHERE l.cliente_id = ? AND l.status <> 'cancelado'
                       AND l.tipo = 'receita' AND k.grupo_dre = 'receita_bruta' AND substr(l.data_competencia, 1, 7) IN (SELECT value FROM json_each(?))",
                )
                .bind(c.id)
                .bind(serde_json::to_string(&e.meses.iter().map(|m| &m.competencia).collect::<Vec<_>>()).unwrap())
                .fetch_one(&pool)
                .await
                .unwrap();
                assert_eq!((dre * 100.0).round() as i64, e.receita_centavos, "{}", c.nome);
                // a página, que calcula com o livro, dá o mesmo
                let livro = crate::livro::exportar(&pool, c.id).await.unwrap().unwrap();
                let l = livro.presumido(comp, &chrono::Local::now().format("%Y-%m-%d").to_string()).unwrap();
                assert_eq!(serde_json::to_value(&l.estimativa).unwrap(), serde_json::to_value(&e).unwrap());
            }
        }
        assert_eq!(n, 3);
    }

    #[tokio::test]
    async fn escolha_do_escritorio_com_duas_atividades() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[1].id;
        configurar(&pool, c, &[]).await.unwrap();
        let v = painel(&pool, c, "2026-11").await.unwrap();
        assert!(v.estimativa.is_none() && v.atividades.is_empty());
        let duas = [Parte { atividade: "servicos".into(), parte_pontos: 7_000 }, Parte { atividade: "comercio_industria".into(), parte_pontos: 3_000 }];
        configurar(&pool, c, &duas).await.unwrap();
        let v = painel(&pool, c, "2026-11").await.unwrap();
        assert_eq!(v.atividades, duas);
        assert_eq!(v.estimativa.unwrap().atividades.len(), 2);
        assert!(configurar(&pool, c, &duas[..1]).await.is_err(), "não soma 100%");
        assert!(painel(&pool, c, "2026-13").await.is_err());
    }
}
