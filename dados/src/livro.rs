//! Exporta os lançamentos de um cliente como um livro do motor: o mesmo
//! formato que a página monta a partir de uma planilha. Serve para levar um
//! cliente da base para o navegador e para o teste de paridade (as contas em
//! memória do motor têm de bater com as do servidor, em SQL).

use std::collections::HashMap;

use motor::livro::{Empresa, Lancamento, Livro};
use sqlx::SqlitePool;

type Linha = (i64, String, String, Option<String>, Option<String>, f64, Option<f64>, String, Option<String>, Option<String>, Option<String>, String, Option<String>);

/// Nome, regime, anexo, fator R, atividades do Presumido, dados da comparação de regimes, CNAE, abertura e atividade do MEI.
type Cadastro = (String, Option<String>, Option<String>, i64, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

pub async fn exportar(pool: &SqlitePool, cliente_id: i64) -> Result<Option<Livro>, sqlx::Error> {
    let cli: Option<Cadastro> =
        sqlx::query_as("SELECT nome, regime_tributario, anexo_simples, fator_r, atividades_presumido, comparacao_regimes, cnae, data_abertura, atividade_mei FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?;
    let Some((nome, regime, anexo, fator_r, atividades, comparacao, cnae, abertura, mei)) = cli else { return Ok(None) };
    let linhas: Vec<Linha> = sqlx::query_as(
        "SELECT l.id, l.tipo, l.data_competencia, l.data_vencimento, l.data_pagamento, l.valor, l.valor_pago, l.status,
                l.descricao, c.nome, cp.nome, f.nome, cb.nome
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id
         LEFT JOIN contas_bancarias cb ON cb.id = l.conta_bancaria_id
         LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id JOIN fontes f ON f.id = l.fonte_id
         WHERE l.cliente_id = ? ORDER BY l.id",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    let grupos_do_tipo = grupos_do_tipo(pool, cliente_id).await?;
    let centavos = |v: f64| (v * 100.0).round() as i64;
    Ok(Some(Livro {
        empresa: Empresa {
            nome,
            regime_tributario: regime,
            anexo_simples: anexo,
            fator_r: fator_r == 1,
            atividades_presumido: crate::presumido::ler_atividades(atividades.as_deref()),
            comparacao_regimes: crate::comparar::ler_informado(comparacao.as_deref()),
            cnae: cnae.filter(|c| !c.trim().is_empty()),
            data_abertura: abertura,
            atividade_mei: mei,
        },
        lancamentos: linhas
            .into_iter()
            .map(|(id, tipo, comp, venc, pag, valor, pago, status, descricao, categoria, contraparte, fonte, conta_bancaria)| Lancamento {
                id,
                tipo,
                data_competencia: comp,
                data_vencimento: venc,
                data_pagamento: pag,
                centavos: centavos(valor),
                centavos_pagos: pago.map(centavos),
                status,
                descricao,
                categoria,
                contraparte,
                fonte,
                local: None,
                bruto: None,
                conta_bancaria,
            })
            .collect(),
        grupos_do_tipo,
        ..Default::default()
    }))
}

/// Grupo da DRE de cada conta, por tipo: o mesmo nome pode ter um grupo na receita e outro na despesa.
pub(crate) async fn grupos_do_tipo(pool: &SqlitePool, cliente_id: i64) -> Result<HashMap<String, HashMap<String, String>>, sqlx::Error> {
    let linhas: Vec<(String, String, String)> =
        sqlx::query_as("SELECT tipo, nome, grupo_dre FROM categorias WHERE cliente_id = ? ORDER BY id").bind(cliente_id).fetch_all(pool).await?;
    let mut m: HashMap<String, HashMap<String, String>> = HashMap::new();
    for (tipo, nome, grupo) in linhas {
        m.entry(tipo).or_default().insert(nome, grupo);
    }
    Ok(m)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O motor em memória (o que roda na página) dá os mesmos números do servidor.
    #[tokio::test]
    async fn paridade_motor_em_memoria_e_sql() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let hoje = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
        let perto = |a: f64, b: f64, o: &str| assert!((a - b).abs() < 0.005, "{o}: motor {a} × sql {b}");
        for c in &clientes {
            let livro = exportar(&pool, c.id).await.unwrap().unwrap();
            let sql = crate::metricas::resumo(&pool, c.id, None).await.unwrap();
            let mem = livro.resumo(None, &hoje);
            assert_eq!(mem.competencia, sql.competencia);
            perto(mem.receita, sql.receita, "receita");
            perto(mem.despesa, sql.despesa, "despesa");
            perto(mem.caixa_entradas, sql.caixa_entradas, "caixa entradas");
            perto(mem.caixa_saidas, sql.caixa_saidas, "caixa saídas");
            perto(mem.a_receber_vencido, sql.a_receber_vencido, "a receber vencido");
            perto(mem.a_pagar_vencido, sql.a_pagar_vencido, "a pagar vencido");
            assert_eq!(mem.serie.len(), sql.serie.len());
            for (a, b) in mem.serie.iter().zip(&sql.serie) {
                assert_eq!(a.competencia, b.competencia);
                perto(a.resultado, b.resultado, "série");
            }
            for comp in livro.competencias().iter().rev().take(4) {
                let fm = livro.fechamento(comp, &hoje);
                let fs = crate::metricas::fechamento(&pool, c.id, comp).await.unwrap();
                assert_eq!(fm.dre.len(), fs.dre.len(), "{comp}: linhas da DRE");
                for (a, b) in fm.dre.iter().zip(&fs.dre) {
                    assert_eq!(a.grupo, b.grupo);
                    perto(a.valor, b.valor, &a.grupo);
                    perto(a.anterior, b.anterior, &a.grupo);
                }
                assert_eq!(fm.maiores_despesas.len(), fs.maiores_despesas.len());
                for (a, b) in fm.maiores_despesas.iter().zip(&fs.maiores_despesas) {
                    perto(a.valor, b.valor, &a.categoria);
                }
                for (a, b) in fm.concentracao_receita.iter().zip(&fs.concentracao_receita) {
                    perto(a.valor, b.valor, &a.contraparte);
                }
                assert_eq!(fm.qualidade.sem_categoria, fs.qualidade.sem_categoria);
                assert_eq!(fm.qualidade.duplicidades_suspeitas, fs.qualidade.duplicidades_suspeitas);
                assert_eq!(fm.a_receber_vencido.qtd, fs.a_receber_vencido.qtd);

                let pm = livro.ponte(comp).unwrap();
                let ps = crate::recibo::ponte(&pool, c.id, comp).await.unwrap().unwrap();
                perto(pm.resultado_anterior, ps.resultado_anterior, "ponte");
                assert_eq!(pm.passos.len(), ps.passos.len());

                let lm = livro.fpa(comp);
                let ls = crate::fpa::leitura(&pool, c.id, comp).await.unwrap();
                perto(lm.totais.resultado_realizado, ls.totais.resultado_realizado, "fpa resultado");
                perto(lm.totais.resultado_orcado, ls.totais.resultado_orcado, "fpa orçado");
                for (a, b) in lm.projecao.iter().zip(&ls.projecao) {
                    perto(a.resultado, b.resultado, "projeção");
                }
                assert_eq!(lm.indicadores.ponto_equilibrio, ls.indicadores.ponto_equilibrio);
                assert_eq!(lm.indicadores.prazo_recebimento_dias, ls.indicadores.prazo_recebimento_dias);

                match (livro.simples(comp, None), crate::simples::estimar(&pool, c.id, comp, None).await) {
                    (Ok(a), Ok(b)) => {
                        perto(a.das_estimado, b.das_estimado, "DAS");
                        assert_eq!(a.passos, b.passos);
                    }
                    (Err(_), Err(_)) => {}
                    (a, b) => panic!("Simples diverge: {:?} × {:?}", a.is_ok(), b.is_ok()),
                }
                let cen = motor::simulacao::Cenario { receita_pct: Some(0.1), ..Default::default() };
                let sm = livro.simular(comp, &cen).unwrap();
                let ss = crate::simulacao::simular(&pool, c.id, comp, &cen).await.unwrap();
                perto(sm.resultado_simulado, ss.resultado_simulado, "simulação");
                assert_eq!(sm.ponto_equilibrio, ss.ponto_equilibrio);

                for l in &fs.dre {
                    let rm = livro.recibo(comp, &l.grupo, 5).unwrap();
                    let rs = crate::recibo::recibo(&pool, c.id, comp, &l.grupo, 5).await.unwrap().unwrap();
                    assert!(rm.confere);
                    perto(rm.total, rs.total, "recibo");
                    assert_eq!(rm.qtd, rs.qtd);
                }
            }
        }
    }
}
