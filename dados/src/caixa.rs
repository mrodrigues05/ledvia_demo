//! Caixa das próximas 13 semanas: lê saldo, títulos em aberto e o histórico
//! recente e entrega ao motor (`motor::caixa::prever`), que faz a conta.

use sqlx::SqlitePool;

pub use motor::caixa::*;

/// (tipo, centavos, vencimento, contraparte, categoria, descricao, transferencia)
type LinhaAberto = (String, i64, String, Option<String>, String, Option<String>, bool);
/// (tipo, centavos, competencia, vencimento, pagamento, contraparte, categoria, transferencia)
type LinhaPago = (String, i64, String, Option<String>, String, Option<String>, String, bool);

/// Transferência entre contas da empresa (mesma regra de `metricas::caixa`): o motor a deixa fora da previsão.
macro_rules! transferencia {
    () => {
        "CASE WHEN c.grupo_dre = 'nao_operacional' AND c.nome LIKE '%transfer%' THEN json('true') ELSE json('false') END"
    };
}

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
    let abertos: Vec<LinhaAberto> = crate::util::de_json_em_lote(sqlx::query_scalar(concat!(
        "SELECT json_group_array(json_array(l.tipo, CAST(ROUND(l.valor * 100) AS INTEGER), COALESCE(l.data_vencimento, l.data_competencia),
                p.nome, COALESCE(c.nome, 'Sem categoria'), l.descricao, ",
        transferencia!(),
        "))
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes p ON p.id = l.contraparte_id
         WHERE l.cliente_id = ? AND l.status = 'aberto'"
    ))
    .bind(cliente_id)
    .fetch_one(pool)
    .await?)?;
    let pagos: Vec<LinhaPago> = crate::util::de_json_em_lote(sqlx::query_scalar(concat!(
        "SELECT json_group_array(json_array(l.tipo, CAST(ROUND(COALESCE(l.valor_pago, l.valor) * 100) AS INTEGER), l.data_competencia,
                l.data_vencimento, l.data_pagamento, p.nome, COALESCE(c.nome, 'Sem categoria'), ",
        transferencia!(),
        "))
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes p ON p.id = l.contraparte_id
         WHERE l.cliente_id = ? AND l.status = 'quitado' AND l.data_pagamento IS NOT NULL
           AND l.data_pagamento > date(?, '-90 days') AND l.data_pagamento <= ?"
    ))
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
            .map(|(tipo, centavos, vencimento, contraparte, categoria, descricao, transferencia)| TituloAberto {
                tipo,
                centavos,
                vencimento,
                contraparte,
                categoria,
                descricao,
                transferencia,
            })
            .collect(),
        pagos: pagos
            .into_iter()
            .map(|(tipo, centavos, competencia, vencimento, pagamento, contraparte, categoria, transferencia)| TituloPago {
                tipo,
                centavos,
                competencia,
                vencimento,
                pagamento,
                contraparte,
                categoria,
                transferencia,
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

    /// Os dois lados de uma transferência entre contas, pagos e em aberto, não mudam a previsão.
    #[tokio::test]
    async fn transferencia_entre_contas_fica_fora_do_caixa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[2].id;
        let antes = previsao(&pool, c).await.unwrap().unwrap();
        let base = entrada(&pool, c).await.unwrap().unwrap().data_base;
        let fonte: i64 = sqlx::query_scalar("SELECT id FROM fontes WHERE cliente_id = ? LIMIT 1").bind(c).fetch_one(&pool).await.unwrap();
        for tipo in ["despesa", "receita"] {
            let cat: i64 = sqlx::query_scalar(
                "INSERT INTO categorias (cliente_id, nome, tipo, grupo_dre, grupo_dre_manual, fonte_id, id_externo)
                 VALUES (?, 'Transferência entre contas', ?, 'nao_operacional', 1, ?, ?) RETURNING id",
            )
            .bind(c)
            .bind(tipo)
            .bind(fonte)
            .bind(format!("cat-transf-{tipo}"))
            .fetch_one(&pool)
            .await
            .unwrap();
            for (i, dias) in [-70, -40, -10, 20].into_iter().enumerate() {
                let status = if dias > 0 { "aberto" } else { "quitado" };
                sqlx::query(
                    "INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, data_competencia, data_vencimento, data_pagamento, status, categoria_id, fonte_id, id_externo)
                     VALUES (?1, ?2, 'Transf. Alfa para Beta', 5000, date(?3, ?4), date(?3, ?4), CASE WHEN ?5 = 'quitado' THEN date(?3, ?4) END, ?5, ?6, ?7, ?8)",
                )
                .bind(c)
                .bind(tipo)
                .bind(&base)
                .bind(format!("{dias} days"))
                .bind(status)
                .bind(cat)
                .bind(fonte)
                .bind(format!("transf-{tipo}-{i}"))
                .execute(&pool)
                .await
                .unwrap();
            }
        }
        let e = entrada(&pool, c).await.unwrap().unwrap();
        assert_eq!(e.pagos.iter().filter(|p| p.transferencia).count(), 6);
        assert_eq!(e.abertos.iter().filter(|t| t.transferencia).count(), 2);
        let depois = prever(&e).unwrap();
        assert_eq!(depois.semanas, antes.semanas);
        assert_eq!(depois.hipoteses, antes.hipoteses);
    }
}
