//! Estimativa do DAS do Simples Nacional, passo a passo.
//!
//! Tabelas da LC 123/2006 com a redação da LC 155/2016 (em vigor desde
//! 2018): alíquota efetiva = (RBT12 × alíquota nominal − parcela a deduzir)
//! ÷ RBT12; DAS = receita bruta do mês × alíquota efetiva. Fator R: folha de
//! 12 meses ÷ RBT12 ≥ 28% (cortado em duas casas) leva as atividades sujeitas ao fator R do Anexo V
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
#[derive(Clone)]
pub struct Base {
    regime: Option<String>,
    pub anexo: Option<String>,
    sujeito_fator_r: bool,
    pub cnae: Option<String>,
    pub nome: String,
    /// Receita bruta (grupo receita_bruta da DRE) por mês, em centavos.
    receitas: BTreeMap<String, i64>,
    /// O primeiro mês com receita bruta em toda a base, mesmo antes dos meses lidos.
    primeira_receita: Option<String>,
    /// Data de abertura do cadastro (AAAA-MM-DD).
    abertura: Option<String>,
    /// Devoluções de venda por mês, em centavos (positivas).
    devolucoes: BTreeMap<String, i64>,
    /// (mês, categoria, centavos) das despesas de folha; só com fator R.
    folha: Vec<(String, String, i64)>,
}

impl Base {
    /// Lê o necessário para calcular os meses de `de` a `ate`.
    pub async fn ler(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<Base, ErroSimples> {
        type Cfg = (Option<String>, Option<String>, i64, Option<String>, String, Option<String>);
        let cfg: Option<Cfg> = sqlx::query_as("SELECT regime_tributario, anexo_simples, fator_r, cnae, nome, data_abertura FROM clientes WHERE id = ?")
            .bind(cliente_id)
            .fetch_optional(pool)
            .await?;
        let Some((regime, anexo, sujeito, cnae, nome, abertura)) = cfg else { return Err(ErroSimples::Invalido("cliente não encontrado".into())) };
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
        let primeira_receita: Option<String> = sqlx::query_scalar(
            "SELECT MIN(a.competencia) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
             WHERE a.cliente_id = ? AND a.qtd > 0 AND a.tipo = 'receita' AND c.grupo_dre = 'receita_bruta'",
        )
        .bind(cliente_id)
        .fetch_one(pool)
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
        Ok(Base { regime, anexo, sujeito_fator_r: sujeito == 1, cnae, nome, receitas: receitas.into_iter().collect(), primeira_receita, abertura, devolucoes, folha })
    }

    /// Estima o DAS de um mês. `folha_informada` substitui a folha somada das categorias.
    pub fn estimar(&self, competencia: &str, folha_informada: Option<f64>) -> Result<EstimativaDas, ErroSimples> {
        self.estimar_regra(competencia, folha_informada, competencia >= JANELA_NOVA_DESDE)
    }

    /// Os meses da janela do RBT12 de `competencia` na mesma regra de [`Base::estimar`], com as
    /// vendas e as devoluções de cada um em centavos (mês sem receita vem com zero). Só para mostrar
    /// a conta: quem calcula é o motor.
    pub fn meses_do_rbt12(&self, competencia: &str) -> Vec<(String, i64, i64)> {
        let Some((ini, fim)) = janela_12m_regra(competencia, competencia >= JANELA_NOVA_DESDE) else { return Vec::new() };
        let mut meses = Vec::new();
        let mut m = ini;
        while m <= fim && meses.len() < 12 {
            meses.push((m.clone(), self.receitas.get(&m).copied().unwrap_or(0), self.devolucoes.get(&m).copied().unwrap_or(0)));
            let Some(proximo) = motor::util::somar_meses(&m, 1) else { break };
            m = proximo;
        }
        meses
    }

    /// (mês, vendas, devoluções) de cada mês de `de` até antes de `competencia`, em ordem: o saldo de
    /// devolução, o ano em curso e a venda de 2026 saem daqui, no motor. `de` é o começo da janela, como
    /// no navegador, para a conta não mudar com o tanto de meses lidos.
    pub fn meses_anteriores(&self, de: &str, competencia: &str) -> Vec<(String, i64, i64)> {
        let meses: std::collections::BTreeSet<&String> = self.receitas.keys().chain(self.devolucoes.keys()).filter(|m| m.as_str() >= de && m.as_str() < competencia).collect();
        meses.into_iter().map(|m| (m.clone(), self.receitas.get(m).copied().unwrap_or(0), self.devolucoes.get(m).copied().unwrap_or(0))).collect()
    }

    /// (mês, folha) de cada mês da janela do RBT12 com folha lançada, em centavos. Vazio sem fator R.
    pub fn folha_por_mes(&self, competencia: &str) -> Vec<(String, i64)> {
        let Some((ini, fim)) = janela_12m_regra(competencia, competencia >= JANELA_NOVA_DESDE) else { return Vec::new() };
        let mut por: BTreeMap<String, i64> = BTreeMap::new();
        for (m, _, c) in self.folha.iter().filter(|(m, ..)| *m >= ini && *m <= fim) {
            *por.entry(m.clone()).or_default() += c;
        }
        por.into_iter().collect()
    }

    /// (vendas, devoluções) do próprio mês, em centavos.
    pub fn vendas_do_mes(&self, competencia: &str) -> (i64, i64) {
        (self.receitas.get(competencia).copied().unwrap_or(0), self.devolucoes.get(competencia).copied().unwrap_or(0))
    }

    /// [`Base::estimar`] com a regra dos 12 meses escolhida (`janela_nova` = a de 2027).
    pub fn estimar_regra(&self, competencia: &str, folha_informada: Option<f64>, janela_nova: bool) -> Result<EstimativaDas, ErroSimples> {
        let Some((ini12, fim12)) = janela_12m_regra(competencia, janela_nova) else {
            return Err(ErroSimples::Invalido("competência inválida; use AAAA-MM".into()));
        };
        let nos_12m = |v: &BTreeMap<String, i64>| -> Vec<(String, i64)> { v.range(ini12.clone()..=fim12.clone()).map(|(m, c)| (m.clone(), *c)).collect() };
        let (meses, devolucoes) = (nos_12m(&self.receitas), nos_12m(&self.devolucoes));
        let anteriores = self.meses_anteriores(&ini12, competencia);
        let folha = self.sujeito_fator_r.then(|| match folha_informada {
            Some(f) => FolhaDas::informada(f),
            None => FolhaDas::somar_regra(competencia, janela_nova, self.folha.iter().map(|(m, n, c)| (m.as_str(), n.as_str(), *c))),
        });
        calcular_regra(
            &InsumosDas {
            competencia,
            anexo: self.anexo.as_deref(),
            regime: self.regime.as_deref(),
            receitas_12m_c: &meses,
            receita_mes_c: self.receitas.get(competencia).copied().unwrap_or(0),
            devolucoes_12m_c: &devolucoes,
            devolucao_mes_c: self.devolucoes.get(competencia).copied().unwrap_or(0),
            meses_anteriores_c: &anteriores,
            primeira_receita: self.primeira_receita.as_deref(),
            abertura: self.abertura.as_deref(),
            folha,
            },
            janela_nova,
        )
        .map_err(ErroSimples::Invalido)
    }

    /// O que as regras de 2027 mudam no DAS de `competencia` (tela "Quem é afetado"). Os meses ainda
    /// sem lançamento repetem o último lançado, e a conta diz isso.
    pub fn efeitos_2027(&self, competencia: &str) -> Vec<motor::afetados::Efeito> {
        let mut b = self.clone();
        let suposicao = motor::afetados::completar(&mut b.receitas, competencia);
        motor::afetados::completar_folha(&mut b.folha, competencia);
        let texto = |r: &Result<EstimativaDas, ErroSimples>| r.as_ref().err().map(|e| e.to_string()).unwrap_or_default();
        let com = b.estimar_regra(competencia, None, true);
        let sem = b.estimar_regra(competencia, None, false);
        let anexo_i = com.as_ref().ok().filter(|c| c.anexo_aplicado == "II").map(|_| {
            let mut i = b.clone();
            i.anexo = Some("I".into());
            i.estimar_regra(competencia, None, true)
        });
        let (tc, ts, ti) = (texto(&com), texto(&sem), anexo_i.as_ref().map(texto).unwrap_or_default());
        motor::afetados::do_das(
            com.as_ref().map_err(|_| tc.as_str()),
            sem.as_ref().map_err(|_| ts.as_str()),
            anexo_i.as_ref().map(|r| r.as_ref().map_err(|_| ti.as_str())),
            suposicao.as_deref(),
        )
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
        // a alíquota do campo tem 6 casas; a conta usa todas
        assert_eq!(e.das_estimado, arred(e.receita_mes * e.aliquota_cheia(), 2));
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

    /// Cliente do Anexo V com fator R. `linhas`: (mês, tipo, categoria, reais); o grupo é o que a regra dá.
    async fn cliente(pool: &SqlitePool, linhas: &[(&str, &str, &str, f64)]) {
        sqlx::query("INSERT INTO clientes (id, nome, regime_tributario, anexo_simples, fator_r) VALUES (1, 'Estúdio', 'simples_nacional', 'V', 1)").execute(pool).await.unwrap();
        sqlx::query("INSERT INTO fontes (id, cliente_id, tipo, nome) VALUES (1, 1, 'omie', 'ERP')").execute(pool).await.unwrap();
        for (i, (mes, tipo, categoria, valor)) in linhas.iter().enumerate() {
            sqlx::query("INSERT OR IGNORE INTO categorias (cliente_id, nome, tipo, grupo_dre, fonte_id, id_externo) VALUES (1, ?1, ?2, ?3, 1, ?1)")
                .bind(categoria).bind(tipo).bind(motor::classificar::classificar(categoria, tipo)).execute(pool).await.unwrap();
            sqlx::query("INSERT INTO lancamentos (cliente_id, tipo, valor, data_competencia, status, categoria_id, fonte_id, id_externo) VALUES (1, ?, ?, ?, 'quitado', (SELECT id FROM categorias WHERE cliente_id = 1 AND nome = ?), 1, ?)")
                .bind(tipo).bind(valor).bind(format!("{mes}-10")).bind(categoria).bind(i.to_string()).execute(pool).await.unwrap();
        }
    }

    /// A conta do servidor, já conferida com a da página.
    async fn nos_dois(pool: &SqlitePool, comp: &str) -> EstimativaDas {
        let e = estimar(pool, 1, comp, None).await.unwrap();
        let l = crate::livro::exportar(pool, 1).await.unwrap().unwrap().simples(comp, None).unwrap();
        assert_eq!((&l.passos, &l.avisos, l.das_estimado), (&e.passos, &e.avisos, e.das_estimado), "{comp}");
        e
    }

    #[tokio::test]
    async fn data_de_abertura_do_cadastro_entra_no_rbt12() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let vendas: Vec<_> = ["2026-08", "2026-09", "2026-10", "2026-11"].iter().map(|m| (*m, "receita", "Serviços", 10_000.0)).collect();
        cliente(&pool, &vendas).await;
        // sem data: 30.000 ÷ 3 × 12, e a conta pede a data
        let e = nos_dois(&pool, "2026-11").await;
        assert_eq!((e.rbt12, e.meses_base), (120_000.0, 3));
        assert!(e.avisos.iter().any(|a| a.contains("informe a data de abertura")));
        // data inválida não grava
        let errada = crate::cadastro::Edicao { data_abertura: Some("2026-02-30".into()), ..Default::default() };
        assert!(crate::cadastro::editar(&pool, 1, &errada, false).await.is_err());
        let edicao = crate::cadastro::Edicao { data_abertura: Some("2026-05-10".into()), ..Default::default() };
        let crate::cadastro::Resultado::Salvo { cliente, detalhe } = crate::cadastro::editar(&pool, 1, &edicao, false).await.unwrap() else { panic!("pediu confirmação") };
        assert_eq!((cliente.data_abertura.as_deref(), detalhe.as_str()), (Some("2026-05-10"), "data de abertura: não informado → 10/05/2026"));
        // com a data: 6 meses (05 a 10/2026), 3 sem venda: 30.000 ÷ 6 × 12 = 60.000, no servidor e na página
        let e = nos_dois(&pool, "2026-11").await;
        assert_eq!((e.rbt12, e.meses_base), (60_000.0, 6));
        assert!(e.passos.iter().any(|p| p.contains("Data de abertura usada: 10/05/2026")));
        // texto vazio apaga
        let apaga = crate::cadastro::Edicao { data_abertura: Some(" ".into()), ..Default::default() };
        crate::cadastro::editar(&pool, 1, &apaga, false).await.unwrap();
        assert_eq!(nos_dois(&pool, "2026-11").await.rbt12, 120_000.0);
    }

    #[tokio::test]
    async fn primeiro_mes_usa_a_folha_do_proprio_mes() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        cliente(&pool, &[("2026-11", "receita", "Serviços", 20_000.0), ("2026-11", "despesa", "Salários", 6_000.0)]).await;
        // 6.000 ÷ 20.000 = 30% → Anexo III. RBT12 de 240.000: (240.000 × 11,2% − 9.360) ÷ 240.000 = 7,3% → 1.460,00
        let e = nos_dois(&pool, "2026-11").await;
        let f = e.fator_r.unwrap();
        assert_eq!((e.anexo_aplicado.as_str(), f.razao, f.categorias_folha, e.das_estimado), ("III", 0.30, vec!["Salários".to_string()], 1_460.0));
    }

    #[tokio::test]
    async fn janela_de_2027_mes_vazio_e_venda_cancelada() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        // vende em 11/2025 e de 01 a 12/2026, menos em 05/2026; dezembro foi o dobro
        let meses: Vec<String> = (1..=12).filter(|m| *m != 5).map(|m| format!("2026-{m:02}")).collect();
        let mut linhas = vec![("2025-11", "receita", "Serviços", 1_000.0), ("2027-01", "receita", "Serviços", 10_000.0), ("2027-01", "despesa", "Vendas canceladas", 1_000.0)];
        for m in &meses {
            linhas.push((m, "receita", "Serviços", if m == "2026-12" { 20_000.0 } else { 10_000.0 }));
            linhas.push((m, "despesa", "Salários", 3_000.0));
        }
        cliente(&pool, &linhas).await;
        // 01/2027: de 12/2025 a 11/2026 são 10 meses com venda, e a empresa já vendia em 11/2025: soma de 100.000.
        // Folha de 30.000 = 30% → Anexo III, 6% sobre 10.000 − 1.000 = 540,00
        let e = nos_dois(&pool, "2027-01").await;
        assert_eq!((e.rbt12, e.meses_base, e.fator_r.as_ref().unwrap().folha_12m), (100_000.0, 12, 30_000.0));
        assert_eq!((e.receita_mes, e.devolucoes_mes, e.anexo_aplicado.as_str(), e.das_estimado), (9_000.0, 1_000.0, "III", 540.0));
        // 12/2026 segue a regra antiga: a janela também é de 12/2025 a 11/2026
        assert_eq!(nos_dois(&pool, "2026-12").await.rbt12, 100_000.0);
        // 02/2027: de 01 a 12/2026, com o dezembro dobrado
        assert_eq!(nos_dois(&pool, "2027-02").await.rbt12, 120_000.0);
        // na DRE, a venda cancelada está nas deduções
        let dre = crate::metricas::fechamento(&pool, 1, "2027-01").await.unwrap().dre;
        assert_eq!(dre.iter().find(|l| l.grupo == "deducoes").map(|l| l.valor.abs()), Some(1_000.0), "{dre:?}");
    }
}
