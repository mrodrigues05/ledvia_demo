//! Simples Nacional × Lucro Presumido: lê da base os lançamentos, as notas e o que o escritório
//! informou, e entrega ao motor ([`motor::comparar`]).

use std::collections::BTreeMap;

use sqlx::SqlitePool;

pub use motor::comparar::*;

use crate::presumido::Parte;
use crate::simples::ErroSimples;

type Cadastro = (Option<String>, Option<String>, i64, Option<String>, Option<String>, Option<String>, Option<String>);

pub async fn painel(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Painel, ErroSimples> {
    painel_em(pool, cliente_id, competencia, &chrono::Local::now().format("%Y-%m-%d").to_string()).await
}

async fn painel_em(pool: &SqlitePool, cliente_id: i64, competencia: &str, hoje: &str) -> Result<Painel, ErroSimples> {
    let de = primeiro_mes_lido(competencia).map_err(ErroSimples::Invalido)?;
    let cfg: Option<Cadastro> =
        sqlx::query_as("SELECT regime_tributario, anexo_simples, fator_r, cnae, atividades_presumido, comparacao_regimes, data_abertura FROM clientes WHERE id = ?")
            .bind(cliente_id)
            .fetch_optional(pool)
            .await?;
    let Some((regime, anexo, fator_r, cnae, atividades, informado, abertura)) = cfg else { return Err(ErroSimples::Invalido("cliente não encontrado".into())) };
    let linhas = crate::presumido::linhas(pool, cliente_id, &de, competencia).await?;
    let primeiro = crate::presumido::primeiro_mes(pool, cliente_id).await?;
    // as notas só valem na janela da comparação
    let itens = match crate::util::somar_meses(competencia, -23) {
        Some(m) => crate::segregacao::itens_por_mes(pool, cliente_id, &m, competencia).await?,
        None => BTreeMap::new(),
    };
    motor::comparar::painel(&Insumos {
        competencia,
        hoje,
        regime: regime.as_deref(),
        anexo: anexo.as_deref(),
        fator_r: fator_r == 1,
        cnae: cnae.as_deref(),
        atividades: &crate::presumido::ler_atividades(atividades.as_deref()),
        informado: &ler_informado(informado.as_deref()),
        linhas: &linhas,
        itens: &itens,
        primeiro_mes: primeiro.as_deref(),
        abertura: abertura.as_deref(),
        parametros: Default::default(),
    })
    .map_err(ErroSimples::Invalido)
}

/// A coluna gravada → o que o motor lê. Ausente ou ilegível = nada informado.
pub(crate) fn ler_informado(coluna: Option<&str>) -> Informado {
    coluna.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
}

/// Grava o que o escritório informou e, se vierem, as atividades. Ou grava tudo, ou nada.
pub async fn configurar(pool: &SqlitePool, cliente_id: i64, informado: &Informado, atividades: Option<&[Parte]>) -> Result<(), ErroSimples> {
    informado.validar().map_err(ErroSimples::Invalido)?;
    if let Some(a) = atividades {
        crate::presumido::configurar(pool, cliente_id, a).await?;
    }
    let texto = (*informado != Informado::default()).then(|| serde_json::to_string(informado).unwrap_or_default());
    sqlx::query("UPDATE clientes SET comparacao_regimes = ? WHERE id = ?").bind(texto).bind(cliente_id).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    const HOJE: &str = "2026-12-27";

    #[tokio::test]
    async fn a_demo_so_tem_vencedor_depois_que_o_escritorio_informa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let todos = crate::demo::carregar_demo_ampliada(&pool, &cofre).await.unwrap();
        for c in &todos {
            let regime = c.regime_tributario.as_deref();
            let v = painel_em(&pool, c.id, "2026-11", HOJE).await.unwrap();
            assert_eq!((v.comparacao.situacao, v.comparacao.meses.len()), ("falta_informar", 11), "{}", c.nome);
            assert!(v.comparacao.diferenca_centavos.is_none() && !v.comparacao.faltam.is_empty());
            // o DAS de cada mês é o da tela do Simples, ao centavo, quando não há nota
            if regime == Some("simples_nacional") {
                let mut das = 0;
                let sem_notas = crate::segregacao::painel(&pool, c.id, "2026-11").await.unwrap().is_none();
                for m in &v.comparacao.meses {
                    das += (crate::simples::estimar(&pool, c.id, m, None).await.unwrap().das_estimado * 100.0).round() as i64;
                }
                let aqui: i64 = v.comparacao.linhas.iter().filter_map(|l| l.simples_centavos).sum();
                assert!(if sem_notas { das == aqui } else { das >= aqui }, "{}: {das} {aqui}", c.nome);
            }
            let informado = Informado {
                anexo: Some("III".into()),
                iss_pontos: Some(300),
                icms_pontos: Some(400),
                ipi_pontos: Some(0),
                rat_pontos: Some(200),
                terceiros_pontos: Some(580),
                ..Default::default()
            };
            let ativ = [Parte { atividade: "servicos".into(), parte_pontos: 10_000 }];
            configurar(&pool, c.id, &informado, Some(&ativ)).await.unwrap();
            let v = painel_em(&pool, c.id, "2026-11", HOJE).await.unwrap();
            let k = &v.comparacao;
            assert!(k.faltam.is_empty(), "{}: {:?}", c.nome, k.faltam);
            if k.situacao != "sem_simples" {
                assert_eq!(k.linhas.iter().map(|l| l.simples_centavos.unwrap()).sum::<i64>(), k.simples_centavos.unwrap());
                assert_eq!(k.linhas.iter().map(|l| l.presumido_centavos.unwrap()).sum::<i64>(), k.presumido_centavos.unwrap());
            }
            // a página, que calcula com o livro, dá o mesmo quando não há notas
            if crate::segregacao::itens_por_mes(&pool, c.id, "2026-01", "2026-11").await.unwrap().is_empty() {
                let livro = crate::livro::exportar(&pool, c.id).await.unwrap().unwrap();
                assert_eq!(serde_json::to_value(livro.comparar("2026-11", HOJE).unwrap()).unwrap(), serde_json::to_value(&v).unwrap(), "{}", c.nome);
            }
        }
    }

    /// Aberta em 06/2026, primeira venda em 08/2026: em novembro, 5 meses de atividade.
    #[tokio::test]
    async fn empresa_aberta_ha_5_meses_tem_o_mesmo_das_da_estimativa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        sqlx::query("INSERT INTO clientes (id, nome, regime_tributario, anexo_simples, fator_r) VALUES (1, 'Loja Nova', 'simples_nacional', 'I', 0)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO fontes (id, cliente_id, tipo, nome) VALUES (1, 1, 'omie', 'ERP')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO categorias (cliente_id, nome, tipo, grupo_dre, fonte_id, id_externo) VALUES (1, 'Vendas', 'receita', 'receita_bruta', 1, 'v')").execute(&pool).await.unwrap();
        for (k, (mes, valor)) in [("2026-08", 40_000.0), ("2026-09", 50_000.0), ("2026-10", 60_000.0), ("2026-11", 70_000.0)].iter().enumerate() {
            sqlx::query("INSERT INTO lancamentos (cliente_id, tipo, valor, data_competencia, status, categoria_id, fonte_id, id_externo) VALUES (1, 'receita', ?, ?, 'quitado', (SELECT id FROM categorias WHERE nome = 'Vendas'), 1, ?)")
                .bind(valor).bind(format!("{mes}-10")).bind(k.to_string()).execute(&pool).await.unwrap();
        }
        let das_do_mes = async |m: &str| (crate::simples::estimar(&pool, 1, m, None).await.unwrap().das_estimado * 100.0).round() as i64;
        let total = |v: &Painel| v.comparacao.linhas.iter().filter_map(|l| l.simples_centavos).sum::<i64>();
        let sem_data = total(&painel_em(&pool, 1, "2026-11", HOJE).await.unwrap());
        let edicao = crate::cadastro::Edicao { data_abertura: Some("2026-06-01".into()), ..Default::default() };
        crate::cadastro::editar(&pool, 1, &edicao, false).await.unwrap();
        let v = painel_em(&pool, 1, "2026-11", HOJE).await.unwrap();
        let mut das = 0;
        for m in &v.comparacao.meses {
            das += das_do_mes(m).await;
        }
        assert_eq!(total(&v), das, "{:?}", v.comparacao.meses);
        // a data muda a conta: a média conta os meses sem venda desde a abertura, e o DAS cai
        assert!(das < sem_data, "{das} {sem_data}");
        assert!(v.comparacao.avisos.iter().any(|a| a.contains("desde a abertura (01/06/2026, cadastro do cliente)")), "{:?}", v.comparacao.avisos);
        // e a página, que calcula com o livro, dá o mesmo
        let livro = crate::livro::exportar(&pool, 1).await.unwrap().unwrap();
        assert_eq!(serde_json::to_value(livro.comparar("2026-11", HOJE).unwrap()).unwrap(), serde_json::to_value(&v).unwrap());
    }

    #[tokio::test]
    async fn valor_invalido_nao_grava_nada() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let bom = Informado { icms_pontos: Some(350), ..Default::default() };
        configurar(&pool, c, &bom, None).await.unwrap();
        let ativ = [Parte { atividade: "comercio_industria".into(), parte_pontos: 9_000 }];
        assert!(configurar(&pool, c, &Informado::default(), Some(&ativ)).await.is_err());
        assert!(configurar(&pool, c, &Informado { iss_pontos: Some(900), ..Default::default() }, None).await.is_err());
        let v = painel_em(&pool, c, "2026-11", HOJE).await.unwrap();
        assert!(v.informado == bom && v.atividades.is_empty());
        assert!(painel_em(&pool, c, "2026-13", HOJE).await.is_err());
    }
}
