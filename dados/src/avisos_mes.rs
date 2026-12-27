//! Avisos do mês em curso (conta que faltou, gasto fora do padrão, venda sem nota): lê a base e
//! entrega ao motor (`motor::avisos`), que decide. Só o escritório vê; nada é gravado nem enviado.
//!
//! Não confundir com [`crate::avisos`], a caixa de saída de e-mails ao cliente.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use serde::Serialize;
use sqlx::SqlitePool;

pub use motor::avisos::*;

use crate::util::{competencia_de, de_json_em_lote, iso, somar_meses};

#[derive(Debug, Clone, Serialize)]
pub struct AvisosDoMes {
    pub competencia: String,
    /// Último dia do mês com lançamento; `None` = nada chegou.
    pub ate: Option<String>,
    /// Do maior valor para o menor. Não some: dois avisos podem falar do mesmo dinheiro.
    pub avisos: Vec<Aviso>,
    /// O que não deu para avaliar, e por quê.
    pub sem_avaliar: Vec<String>,
}

/// O que a carteira mostra de cada cliente.
#[derive(Debug, Clone, Serialize)]
pub struct ResumoAvisos {
    pub cliente_id: i64,
    pub competencia: String,
    pub ate: Option<String>,
    pub qtd: usize,
    pub maior: Option<Maior>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Maior {
    pub titulo: String,
    pub centavos: i64,
}

/// (receita, conta, contraparte, [[fonte, data, centavos, cancelado]])
type LinhaSerie = (bool, Option<String>, Option<String>, Vec<(i64, String, i64, bool)>);

fn dia(t: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(t.get(..10)?, "%Y-%m-%d").ok()
}

/// Os lançamentos que podem ser "a conta de todo mês". Contraparte que aparece dezenas de vezes fica no
/// banco: é compra ou venda frequente, e um cliente grande tem milhares delas.
pub async fn repetidas(pool: &SqlitePool, cliente_id: i64, competencia: &str, hoje: NaiveDate) -> Result<Repetidas, sqlx::Error> {
    let inicio = somar_meses(competencia, -MESES_HISTORICO).unwrap_or_default();
    let (de, fim) = crate::util::intervalo(&inicio, competencia).unwrap_or_default();
    let maximo = (MESES_HISTORICO as i64 + 1) * MAX_NO_MES as i64;
    let series: Vec<LinhaSerie> = de_json_em_lote(
        sqlx::query_scalar(
            "SELECT json_group_array(json_array(json(iif(x.tipo = 'receita', 'true', 'false')), c.nome, p.nome, json(x.itens))) FROM (
                SELECT tipo, categoria_id, contraparte_id,
                       json_group_array(json_array(fonte_id, data_competencia, CAST(ROUND(valor * 100) AS INTEGER), json(iif(status = 'cancelado', 'true', 'false')))) AS itens
                FROM lancamentos WHERE cliente_id = ?1 AND data_competencia >= ?2 AND data_competencia < ?3 AND (tipo = 'despesa' OR contraparte_id IS NOT NULL)
                GROUP BY tipo, categoria_id, contraparte_id HAVING COUNT(*) <= ?4) x
             LEFT JOIN categorias c ON c.id = x.categoria_id LEFT JOIN contrapartes p ON p.id = x.contraparte_id",
        )
        .bind(cliente_id)
        .bind(&de)
        .bind(&fim)
        .bind(maximo)
        .fetch_one(pool)
        .await?,
    )?;
    let lancados = series
        .into_iter()
        .flat_map(|(receita, conta, contraparte, itens)| {
            itens.into_iter().filter_map(move |(fonte, data, centavos, cancelado)| {
                Some(Lancado { receita, conta: conta.clone(), contraparte: contraparte.clone(), fonte, data: dia(&data)?, centavos, cancelado })
            })
        })
        .collect();
    let meses_com_dado: Vec<String> = sqlx::query_scalar("SELECT DISTINCT competencia FROM agregado_mensal WHERE cliente_id = ? AND competencia >= ? AND competencia < ? AND qtd > 0")
        .bind(cliente_id)
        .bind(&inicio)
        .bind(competencia)
        .fetch_all(pool)
        .await?;
    // ajuste lançado pelo escritório não diz até onde o dado do cliente chegou
    let ate: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT l.fonte_id, l.tipo, MAX(l.data_competencia) FROM lancamentos l JOIN fontes f ON f.id = l.fonte_id
         WHERE l.cliente_id = ? AND l.data_competencia >= ? AND l.data_competencia <= ? AND l.status <> 'cancelado' AND f.tipo <> 'ajuste' GROUP BY 1, 2",
    )
    .bind(cliente_id)
    .bind(format!("{competencia}-01"))
    .bind(format!("{}T99", iso(hoje)))
    .fetch_all(pool)
    .await?;
    let ate: HashMap<_, _> = ate.into_iter().filter_map(|(f, t, d)| Some(((f, t == "receita"), dia(&d)?))).collect();
    Ok(Repetidas { competencia: competencia.to_string(), lancados, meses_com_dado: meses_com_dado.into_iter().collect::<BTreeSet<_>>(), ate })
}

/// Os avisos do mês de `hoje`, com o que chegou até agora.
pub async fn do_cliente(pool: &SqlitePool, cliente_id: i64, hoje: NaiveDate) -> Result<AvisosDoMes, sqlx::Error> {
    let competencia = competencia_de(hoje);
    let rep = repetidas(pool, cliente_id, &competencia, hoje).await?;
    let Some(ate) = rep.ate.values().max().copied() else {
        let motivo = format!("Ainda não chegou lançamento de {}: sem dado do mês, nada é avisado.", motor::simples::mes_br(&competencia));
        return Ok(AvisosDoMes { competencia, ate: None, avisos: vec![], sem_avaliar: vec![motivo] });
    };
    let (mut avisos, mut sem_avaliar) = contas_que_faltaram(&rep);
    if let Some(e) = crate::diario::em_curso(pool, cliente_id, &competencia, hoje, MESES_HISTORICO).await? {
        let (a, m) = gastos_fora_do_padrao(&e, motor::diario::fora_do_padrao(&e));
        avisos.extend(a);
        sem_avaliar.extend(m);
    }
    match crate::notas::em_curso(pool, cliente_id, &competencia, hoje).await? {
        Ok(n) => {
            let (a, m) = vendas_e_notas(&n.costume, n.vendas_sem_nota, n.notas_sem_venda, n.ate);
            avisos.extend(a);
            sem_avaliar.extend(m);
        }
        Err(motivo) => sem_avaliar.push(motivo),
    }
    ordenar(&mut avisos);
    Ok(AvisosDoMes { competencia, ate: Some(iso(ate)), avisos, sem_avaliar })
}

/// Um resumo por cliente. A carteira pede à parte, para a tela não esperar por esta conta.
pub async fn carteira(pool: &SqlitePool, clientes: &[i64], hoje: NaiveDate) -> Result<Vec<ResumoAvisos>, sqlx::Error> {
    let mut saida = Vec::with_capacity(clientes.len());
    for &cliente_id in clientes {
        let a = do_cliente(pool, cliente_id, hoje).await?;
        let maior = a.avisos.first().map(|x| Maior { titulo: x.titulo.clone(), centavos: x.centavos });
        saida.push(ResumoAvisos { cliente_id, competencia: a.competencia, ate: a.ate, qtd: a.avisos.len(), maior });
    }
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn conta_que_faltou_no_banco() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        crate::demo::carregar_demo(&pool, &crate::cofre::Cofre::com_chave(&[3; 32])).await.unwrap();
        let hoje = crate::demo::data_corte();
        let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM clientes ORDER BY id").fetch_all(&pool).await.unwrap();
        let faltou = |a: &AvisosDoMes| a.avisos.iter().filter(|x| x.tipo == "conta_faltou").map(|x| (x.titulo.clone(), x.centavos)).collect::<Vec<_>>();
        for id in &ids {
            let a = do_cliente(&pool, *id, hoje).await.unwrap();
            assert_eq!((a.competencia.as_str(), faltou(&a)), ("2026-12", vec![]), "na demo toda conta mensal chegou");
            assert!(a.avisos.windows(2).all(|w| w[0].centavos >= w[1].centavos));
        }
        // apaga o aluguel de dezembro de uma empresa: aparece, com o valor de costume
        let (id, valor): (i64, f64) = sqlx::query_as(
            "SELECT l.cliente_id, l.valor FROM lancamentos l JOIN categorias c ON c.id = l.categoria_id
             WHERE c.nome = 'Aluguel' AND l.data_competencia >= '2026-12-01' AND l.data_competencia <= '2026-12-12' LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM lancamentos WHERE cliente_id = ? AND data_competencia >= '2026-12-01' AND categoria_id IN (SELECT id FROM categorias WHERE nome = 'Aluguel')")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        let a = do_cliente(&pool, id, hoje).await.unwrap();
        let f = faltou(&a);
        assert_eq!(f.len(), 1, "{a:?}");
        assert!(f[0].0.contains("Aluguel") && (f[0].1 as f64 / 100.0 - valor).abs() <= valor * 0.1, "{f:?}");
        let c = carteira(&pool, &[id], hoje).await.unwrap();
        assert_eq!((c[0].qtd, c[0].maior.as_ref().map(|m| m.centavos)), (a.avisos.len(), a.avisos.first().map(|x| x.centavos)));
        // mês sem nada: não inventa, diz por quê
        let a = do_cliente(&pool, id, NaiveDate::from_ymd_opt(2027, 1, 10).unwrap()).await.unwrap();
        assert!(a.ate.is_none() && a.avisos.is_empty() && a.sem_avaliar[0].contains("01/2027"), "{a:?}");
    }
}
