//! Estimativa do DAS do Simples Nacional, passo a passo.
//!
//! Tabelas da LC 123/2006 com a redação da LC 155/2016 (em vigor desde
//! 2018): alíquota efetiva = (RBT12 × alíquota nominal − parcela a deduzir)
//! ÷ RBT12; DAS = receita bruta do mês × alíquota efetiva. Fator R: folha de
//! 12 meses ÷ RBT12 ≥ 28% leva as atividades sujeitas ao fator R do Anexo V
//! para o Anexo III.
//!
//! É uma ESTIMATIVA para planejamento: toda a receita entra num anexo só, sem separar o
//! que já foi recolhido antes (isso fica em [`crate::segregacao`], a partir das notas).
//! O valor oficial é o do PGDAS-D.

use std::collections::BTreeMap;

use sqlx::SqlitePool;

pub use motor::simples::*;

#[derive(Debug, thiserror::Error)]
pub enum ErroSimples {
    #[error("{0}")]
    Invalido(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// O que a conta do DAS lê da base, para um ou vários meses.
pub struct Base {
    regime: Option<String>,
    pub anexo: Option<String>,
    sujeito_fator_r: bool,
    pub cnae: Option<String>,
    pub nome: String,
    /// Receita bruta (grupo receita_bruta da DRE) por mês, em centavos.
    receitas: BTreeMap<String, i64>,
    /// Devoluções de venda por mês, em centavos (positivas).
    devolucoes: BTreeMap<String, i64>,
    /// (mês, categoria, centavos) das despesas de folha; só com fator R.
    folha: Vec<(String, String, i64)>,
}

impl Base {
    /// Lê o necessário para calcular os meses de `de` a `ate`.
    pub async fn ler(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<Base, ErroSimples> {
        type Cfg = (Option<String>, Option<String>, i64, Option<String>, String);
        let cfg: Option<Cfg> =
            sqlx::query_as("SELECT regime_tributario, anexo_simples, fator_r, cnae, nome FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?;
        let Some((regime, anexo, sujeito, cnae, nome)) = cfg else { return Err(ErroSimples::Invalido("cliente não encontrado".into())) };
        let (Some((ini12, _)), Some(_)) = (janela_12m(de), janela_12m(ate)) else {
            return Err(ErroSimples::Invalido("competência inválida; use AAAA-MM".into()));
        };
        let receitas: Vec<(String, i64)> = sqlx::query_as(
            "SELECT a.competencia, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
             WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0
               AND a.tipo = 'receita' AND c.grupo_dre = 'receita_bruta'
             GROUP BY a.competencia",
        )
        .bind(cliente_id)
        .bind(&ini12)
        .bind(ate)
        .fetch_all(pool)
        .await?;
        let linhas: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT a.competencia, c.nome, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
             WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0
               AND a.tipo = 'despesa' AND c.grupo_dre = 'deducoes'
             GROUP BY a.competencia, c.nome",
        )
        .bind(cliente_id)
        .bind(&ini12)
        .bind(ate)
        .fetch_all(pool)
        .await?;
        let mut devolucoes: BTreeMap<String, i64> = BTreeMap::new();
        for (mes, _, c) in linhas.into_iter().filter(|(_, nome, _)| e_devolucao_de_venda(nome)) {
            *devolucoes.entry(mes).or_default() += c;
        }
        let mut folha: Vec<(String, String, i64)> = Vec::new();
        if sujeito == 1 {
            folha = sqlx::query_as(
                "SELECT a.competencia, c.nome, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
                 WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0 AND a.tipo = 'despesa'
                 GROUP BY a.competencia, c.nome",
            )
            .bind(cliente_id)
            .bind(&ini12)
            .bind(ate)
            .fetch_all(pool)
            .await?;
            folha.retain(|(_, n, _)| e_folha(n));
        }
        Ok(Base { regime, anexo, sujeito_fator_r: sujeito == 1, cnae, nome, receitas: receitas.into_iter().collect(), devolucoes, folha })
    }

    /// Estima o DAS de um mês. `folha_informada` substitui a folha somada das categorias.
    pub fn estimar(&self, competencia: &str, folha_informada: Option<f64>) -> Result<EstimativaDas, ErroSimples> {
        let Some((ini12, fim12)) = janela_12m(competencia) else {
            return Err(ErroSimples::Invalido("competência inválida; use AAAA-MM".into()));
        };
        let nos_12m = |v: &BTreeMap<String, i64>| -> Vec<(String, i64)> { v.range(ini12.clone()..=fim12.clone()).map(|(m, c)| (m.clone(), *c)).collect() };
        let (meses, devolucoes) = (nos_12m(&self.receitas), nos_12m(&self.devolucoes));
        let folha = self.sujeito_fator_r.then(|| match folha_informada {
            Some(f) => (f, vec![], true),
            None => {
                let mut por_cat: BTreeMap<&str, i64> = BTreeMap::new();
                for (_, n, c) in self.folha.iter().filter(|(m, ..)| *m >= ini12 && *m <= fim12) {
                    *por_cat.entry(n).or_default() += c;
                }
                (por_cat.values().sum::<i64>() as f64 / 100.0, por_cat.into_keys().map(str::to_string).collect(), false)
            }
        });
        calcular(&InsumosDas {
            competencia,
            anexo: self.anexo.as_deref(),
            regime: self.regime.as_deref(),
            receitas_12m_c: &meses,
            receita_mes_c: self.receitas.get(competencia).copied().unwrap_or(0),
            devolucoes_12m_c: &devolucoes,
            devolucao_mes_c: self.devolucoes.get(competencia).copied().unwrap_or(0),
            folha,
        })
        .map_err(ErroSimples::Invalido)
    }
}

/// Estima o DAS do mês. Lê a base e entrega a conta ao motor (a mesma que roda na página).
pub async fn estimar(pool: &SqlitePool, cliente_id: i64, competencia: &str, folha_informada: Option<f64>) -> Result<EstimativaDas, ErroSimples> {
    Base::ler(pool, cliente_id, competencia, competencia).await?.estimar(competencia, folha_informada)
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

    #[tokio::test]
    async fn devolucao_lancada_abate_o_mes_e_o_rbt12() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let antes = estimar(&pool, c, "2026-11", None).await.unwrap();
        let separado = |p: crate::segregacao::Painel| p.mes.unwrap();
        let sep_antes = separado(crate::segregacao::painel(&pool, c, "2026-11").await.unwrap().unwrap());
        let fonte: i64 = sqlx::query_scalar("SELECT MIN(id) FROM fontes WHERE cliente_id = ?").bind(c).fetch_one(&pool).await.unwrap();
        for (id, nome) in [(9001, "Devolução de vendas"), (9002, "Devolução de compra")] {
            sqlx::query("INSERT INTO categorias (id, cliente_id, nome, tipo, grupo_dre, fonte_id, id_externo) VALUES (?, ?, ?, 'despesa', 'deducoes', ?, ?)")
                .bind(id).bind(c).bind(nome).bind(fonte).bind(nome).execute(&pool).await.unwrap();
            for (mes, valor) in [("2026-11", 5_000.0), ("2026-10", 10_000.0)] {
                sqlx::query("INSERT INTO lancamentos (cliente_id, tipo, valor, data_competencia, status, categoria_id, fonte_id, id_externo) VALUES (?, 'despesa', ?, ?, 'quitado', ?, ?, ?)")
                    .bind(c).bind(valor).bind(format!("{mes}-10")).bind(id).bind(fonte).bind(format!("{nome}{mes}")).execute(&pool).await.unwrap();
            }
        }
        let e = estimar(&pool, c, "2026-11", None).await.unwrap();
        assert_eq!(arred(antes.receita_mes - e.receita_mes, 2), 5_000.0);
        // a demo tem 10 meses antes de novembro: 10.000 ÷ 10 × 12
        assert_eq!(arred(antes.rbt12 - e.rbt12, 2), 12_000.0);
        // a página, que calcula com o livro, dá o mesmo
        let livro = crate::livro::exportar(&pool, c).await.unwrap().unwrap();
        assert_eq!(livro.simples("2026-11", None).unwrap().das_estimado, e.das_estimado);
        // na conta separada a devolução não volta como receita sem nota
        let sep = separado(crate::segregacao::painel(&pool, c, "2026-11").await.unwrap().unwrap());
        assert!(sep.cheio_centavos <= sep_antes.cheio_centavos, "{} {}", sep.cheio_centavos, sep_antes.cheio_centavos);
    }
}
