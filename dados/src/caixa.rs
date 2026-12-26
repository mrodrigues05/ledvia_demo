//! Caixa das próximas 13 semanas: lê saldo, títulos em aberto e o histórico
//! recente e entrega ao motor (`motor::caixa::prever`), que faz a conta.

use sqlx::SqlitePool;

pub use motor::caixa::*;

/// (tipo, centavos, vencimento, contraparte, categoria, descricao)
type LinhaAberto = (String, i64, String, Option<String>, String, Option<String>);
/// (tipo, centavos, competencia, vencimento, pagamento, contraparte, categoria)
type LinhaPago = (String, i64, String, Option<String>, String, Option<String>, String);

/// Último dia com extrato; sem extrato, o último pagamento lançado.
async fn data_base(pool: &SqlitePool, cliente_id: i64) -> Result<Option<(String, bool)>, sqlx::Error> {
    let extrato: Option<String> = sqlx::query_scalar("SELECT MAX(data) FROM movimentos_bancarios WHERE cliente_id = ? AND origem = 'banco'")
        .bind(cliente_id)
        .fetch_one(pool)
        .await?;
    if let Some(d) = extrato {
        return Ok(Some((d, true)));
    }
    let pago: Option<String> = sqlx::query_scalar("SELECT MAX(data_pagamento) FROM lancamentos WHERE cliente_id = ? AND status = 'quitado'")
        .bind(cliente_id)
        .fetch_one(pool)
        .await?;
    Ok(pago.map(|d| (d, false)))
}

/// Saldo das contas na data base: saldo inicial + créditos − débitos do extrato.
async fn saldo(pool: &SqlitePool, cliente_id: i64, ate: &str) -> Result<Option<i64>, sqlx::Error> {
    let contas: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contas_bancarias WHERE cliente_id = ?").bind(cliente_id).fetch_one(pool).await?;
    if contas == 0 {
        return Ok(None);
    }
    let s: i64 = sqlx::query_scalar(
        "SELECT (SELECT COALESCE(SUM(CAST(ROUND(saldo_inicial * 100) AS INTEGER)), 0) FROM contas_bancarias WHERE cliente_id = ?1)
              + (SELECT COALESCE(SUM(CASE WHEN tipo = 'credito' THEN 1 ELSE -1 END * CAST(ROUND(valor * 100) AS INTEGER)), 0)
                 FROM movimentos_bancarios WHERE cliente_id = ?1 AND origem = 'banco' AND data <= ?2)",
    )
    .bind(cliente_id)
    .bind(ate)
    .fetch_one(pool)
    .await?;
    Ok(Some(s))
}

pub async fn entrada(pool: &SqlitePool, cliente_id: i64) -> Result<Option<EntradaCaixa>, sqlx::Error> {
    let Some((base, com_extrato)) = data_base(pool, cliente_id).await? else { return Ok(None) };
    let base = base.chars().take(10).collect::<String>();
    let saldo_centavos = if com_extrato { saldo(pool, cliente_id, &base).await? } else { None };
    // em lote (um JSON só): um cliente grande tem dezenas de milhares de títulos
    let abertos: Vec<LinhaAberto> = crate::util::de_json_em_lote(sqlx::query_scalar(
        "SELECT json_group_array(json_array(l.tipo, CAST(ROUND(l.valor * 100) AS INTEGER), COALESCE(l.data_vencimento, l.data_competencia),
                p.nome, COALESCE(c.nome, 'Sem categoria'), l.descricao))
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes p ON p.id = l.contraparte_id
         WHERE l.cliente_id = ? AND l.status = 'aberto'",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await?)?;
    let pagos: Vec<LinhaPago> = crate::util::de_json_em_lote(sqlx::query_scalar(
        "SELECT json_group_array(json_array(l.tipo, CAST(ROUND(COALESCE(l.valor_pago, l.valor) * 100) AS INTEGER), l.data_competencia,
                l.data_vencimento, l.data_pagamento, p.nome, COALESCE(c.nome, 'Sem categoria')))
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes p ON p.id = l.contraparte_id
         WHERE l.cliente_id = ? AND l.status = 'quitado' AND l.data_pagamento IS NOT NULL
           AND l.data_pagamento > date(?, '-90 days') AND l.data_pagamento <= ?",
    )
    .bind(cliente_id)
    .bind(&base)
    .bind(format!("{base}T99"))
    .fetch_one(pool)
    .await?)?;
    Ok(Some(EntradaCaixa {
        data_base: base,
        saldo_centavos,
        abertos: abertos
            .into_iter()
            .map(|(tipo, centavos, vencimento, contraparte, categoria, descricao)| TituloAberto { tipo, centavos, vencimento, contraparte, categoria, descricao })
            .collect(),
        pagos: pagos
            .into_iter()
            .map(|(tipo, centavos, competencia, vencimento, pagamento, contraparte, categoria)| TituloPago {
                tipo,
                centavos,
                competencia,
                vencimento,
                pagamento,
                contraparte,
                categoria,
            })
            .collect(),
    }))
}

/// Previsão de caixa das próximas 13 semanas; None sem nenhum dado de caixa.
pub async fn previsao(pool: &SqlitePool, cliente_id: i64) -> Result<Option<PrevisaoCaixa>, sqlx::Error> {
    Ok(entrada(pool, cliente_id).await?.as_ref().and_then(prever))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn previsao_dos_clientes_da_demo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        for c in &clientes {
            let p = previsao(&pool, c.id).await.unwrap().expect("demo tem extrato");
            assert!(p.tem_saldo, "{}", c.nome);
            assert_eq!(p.semanas.len(), 13);
            assert!(p.semanas.iter().any(|w| !w.itens.is_empty()), "{}", c.nome);
            let ultimo = p.semanas.last().unwrap();
            let fluxo: f64 = p.semanas.iter().map(|w| w.entradas - w.saidas).sum();
            assert!((ultimo.saldo_final - (p.saldo_atual + fluxo)).abs() < 0.01, "{}", c.nome);
        }
        // a empresa de tecnologia fica no vermelho perto de março; cobrar os vencidos cobre
        let p = previsao(&pool, clientes[1].id).await.unwrap().unwrap();
        assert!(p.falta > 0.0 && p.resumo.starts_with("Vai faltar"), "{}", p.resumo);
        assert!(p.alavancas[0].contains("cobre a falta inteira"), "{:?}", p.alavancas);
        let p = previsao(&pool, clientes[2].id).await.unwrap().unwrap();
        assert_eq!(p.falta, 0.0, "{}", p.resumo);
    }
}
