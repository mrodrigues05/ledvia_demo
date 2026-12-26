//! Oportunidades da carteira: lê a base e entrega a conta ao motor
//! (`motor::oportunidades`). Também guarda a decisão do escritório.

use serde::Serialize;
use sqlx::SqlitePool;

pub use motor::oportunidades::*;

use crate::util::{fim_do_mes, iso};

#[derive(Debug, Clone, Serialize)]
pub struct Decisao {
    pub decisao: String,
    pub competencia: String,
    pub valor_centavos: i64,
    pub decidida_por: Option<String>,
    pub decidida_em: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OportunidadeCliente {
    pub cliente_id: i64,
    pub cliente: String,
    pub competencia: String,
    #[serde(flatten)]
    pub oportunidade: Oportunidade,
    pub decisao: Option<Decisao>,
}

/// As oportunidades de um cliente na competência (padrão: o último mês fechado), em ordem de valor.
pub async fn do_cliente(
    pool: &SqlitePool,
    cliente_id: i64,
    competencia: Option<&str>,
) -> Result<Vec<OportunidadeCliente>, sqlx::Error> {
    let Some((nome, regime, fator_r_sujeito)): Option<(String, Option<String>, i64)> =
        sqlx::query_as("SELECT nome, regime_tributario, fator_r FROM clientes WHERE id = ?")
            .bind(cliente_id)
            .fetch_optional(pool)
            .await?
    else {
        return Ok(vec![]);
    };
    // a previsão de caixa é de hoje: só entra quando se olha o mês atual
    let mes_atual = competencia.is_none();
    let competencia = match competencia {
        Some(c) => c.to_string(),
        None => crate::metricas::competencia_padrao(pool, cliente_id).await?,
    };
    let mut achadas: Vec<Oportunidade> = Vec::new();

    // fator R: só para Simples com atividade sujeita a ele e anexo configurado
    if regime.as_deref() == Some("simples_nacional")
        && fator_r_sujeito == 1
        && let Ok(e) = crate::simples::estimar(pool, cliente_id, &competencia, None).await
        && let Some(f) = &e.fator_r
        && e.meses_base >= 6
        && let Some(mut o) = fator_r(&nome, &competencia, e.rbt12, f.folha_12m)
    {
        if e.meses_base < 12 {
            o.premissas.insert(0, format!("Só {} meses com receita: receita e folha anualizadas (média × 12), como manda a regra de início de atividade.", e.meses_base));
        }
        achadas.push(o);
    }

    // DAS com tributo já recolhido antes: só para o Simples com notas item a item
    if regime.as_deref() == Some("simples_nacional")
        && let Some(h) = crate::segregacao::historico_ate(pool, cliente_id, &competencia).await?
        && let Some(o) = motor::segregacao::oportunidade(&nome, &h)
    {
        achadas.push(o);
    }

    // despesas acima do padrão: 12 meses até a competência, por categoria; só despesas
    // operacionais, financeiras e outras (custos e impostos andam com a receita)
    if let Some(inicio) = crate::util::somar_meses(&competencia, -11) {
        let linhas: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT c.nome, a.competencia, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
             WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0 AND a.tipo = 'despesa'
               AND c.grupo_dre IN ('despesas_operacionais', 'despesas_financeiras', 'outras_despesas')
             GROUP BY c.nome, a.competencia ORDER BY c.nome, a.competencia",
        )
        .bind(cliente_id)
        .bind(&inicio)
        .bind(&competencia)
        .fetch_all(pool)
        .await?;
        let mut series: Vec<(String, Vec<(String, i64)>)> = Vec::new();
        for (categoria, mes, c) in linhas {
            if crate::simples::e_folha(&categoria) {
                continue; // folha é decisão de pessoas, não desperdício
            }
            match series.last_mut() {
                Some((cat, v)) if *cat == categoria => v.push((mes, c)),
                _ => series.push((categoria, vec![(mes, c)])),
            }
        }
        achadas.extend(despesas_acima(&nome, &competencia, &series));
    }

    // recebíveis vencidos no fim do mês (ou hoje, se o mês está em curso)
    if let Some(fim) = fim_do_mes(&competencia) {
        let referencia = fim.min(chrono::Local::now().date_naive());
        let ref_iso = iso(referencia);
        // em lote (um JSON só): pode haver dezenas de milhares de títulos vencidos
        let titulos: Vec<(Option<String>, i64, String)> = crate::util::de_json_em_lote(sqlx::query_scalar(
            "SELECT json_group_array(json_array(p.nome, CAST(ROUND(l.valor * 100) AS INTEGER), l.data_vencimento)) FROM lancamentos l
             LEFT JOIN contrapartes p ON p.id = l.contraparte_id
             WHERE l.cliente_id = ?1 AND l.tipo = 'receita' AND l.status <> 'cancelado'
               AND l.data_vencimento IS NOT NULL AND l.data_vencimento < ?2
               AND (l.data_pagamento IS NULL OR l.data_pagamento > ?2)",
        )
        .bind(cliente_id)
        .bind(&ref_iso)
        .fetch_one(pool)
        .await?)?;
        let titulos: Vec<TituloVencido> = titulos
            .into_iter()
            .map(|(devedor, centavos, venc)| TituloVencido {
                devedor: devedor.unwrap_or_else(|| motor::oportunidades::SEM_DEVEDOR.into()),
                centavos,
                dias_atraso: chrono::NaiveDate::parse_from_str(
                    venc.get(..10).unwrap_or(&venc),
                    "%Y-%m-%d",
                )
                .map(|d| (referencia - d).num_days())
                .unwrap_or(0),
            })
            .collect();
        if let Some(o) =
            recebiveis_vencidos(&nome, &referencia.format("%d/%m/%Y").to_string(), &titulos)
        {
            achadas.push(o);
        }
    }

    if mes_atual
        && let Some(p) = crate::caixa::previsao(pool, cliente_id).await?
        && let Some(o) = motor::oportunidades::falta_de_caixa(&nome, &p)
    {
        achadas.push(o);
    }

    ordenar(&mut achadas);
    let decisoes: Vec<(String, String, String, i64, Option<String>, String)> = sqlx::query_as(
        "SELECT chave, decisao, competencia, valor_centavos, decidida_por, decidida_em FROM oportunidades_decisoes WHERE cliente_id = ?",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    Ok(achadas
        .into_iter()
        .map(|o| {
            let decisao = decisoes.iter().find(|d| d.0 == o.chave).map(|d| Decisao {
                decisao: d.1.clone(),
                competencia: d.2.clone(),
                valor_centavos: d.3,
                decidida_por: d.4.clone(),
                decidida_em: d.5.clone(),
            });
            OportunidadeCliente {
                cliente_id,
                cliente: nome.clone(),
                competencia: competencia.clone(),
                oportunidade: o,
                decisao,
            }
        })
        .collect())
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Totais {
    pub economia_anual_centavos: i64,
    pub economia_potencial_centavos: i64,
    /// Parte da economia por ano que ainda não desconta o imposto de renda do sócio (pró-labore).
    pub antes_do_irpf_centavos: i64,
    pub pontual_centavos: i64,
    pub caixa_centavos: i64,
    pub imposto_centavos: i64,
    pub risco_centavos: i64,
    /// O que a abertura mostra: economia por ano (impostos e despesas), imposto e caixa a
    /// recuperar. Gasto pontual (a conferir) e risco ficam fora: não são dinheiro achado.
    pub encontrado_centavos: i64,
    pub abertas: usize,
    pub aceitas: usize,
    pub clientes: usize,
}

/// Soma por natureza, sem as descartadas.
pub fn totais(itens: &[OportunidadeCliente]) -> Totais {
    let mut t = Totais::default();
    let mut clientes: Vec<i64> = Vec::new();
    for i in itens {
        match i.decisao.as_ref().map(|d| d.decisao.as_str()) {
            Some("descartada") => continue,
            Some("aceita") => t.aceitas += 1,
            _ => t.abertas += 1,
        }
        if !clientes.contains(&i.cliente_id) {
            clientes.push(i.cliente_id);
        }
        let v = i.oportunidade.valor_centavos;
        if i.oportunidade.ressalva.as_deref() == Some(ANTES_DO_IRPF) {
            t.antes_do_irpf_centavos += v;
        }
        match i.oportunidade.natureza.as_str() {
            "economia_anual" => t.economia_anual_centavos += v,
            "economia_potencial" => t.economia_potencial_centavos += v,
            "gasto_pontual" => t.pontual_centavos += v,
            "caixa_a_recuperar" => t.caixa_centavos += v,
            "imposto_a_recuperar" => t.imposto_centavos += v,
            "risco" => t.risco_centavos += v,
            _ => {}
        }
    }
    t.clientes = clientes.len();
    t.encontrado_centavos = t.economia_anual_centavos + t.economia_potencial_centavos + t.imposto_centavos + t.caixa_centavos;
    t
}

#[derive(Debug, thiserror::Error)]
pub enum ErroDecisao {
    #[error("{0}")]
    Invalida(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// Registra "aceita" ou "descartada" (ou "reabrir", que apaga a decisão). A
/// oportunidade precisa existir agora: o valor guardado é o que o motor calculou.
pub async fn decidir(
    pool: &SqlitePool,
    cliente_id: i64,
    chave: &str,
    competencia: Option<&str>,
    decisao: &str,
    por: &str,
) -> Result<Option<OportunidadeCliente>, ErroDecisao> {
    if decisao == "reabrir" {
        sqlx::query("DELETE FROM oportunidades_decisoes WHERE cliente_id = ? AND chave = ?")
            .bind(cliente_id)
            .bind(chave)
            .execute(pool)
            .await?;
    } else if !matches!(decisao, "aceita" | "descartada") {
        return Err(ErroDecisao::Invalida(
            "decisão deve ser aceita, descartada ou reabrir".into(),
        ));
    }
    let atuais = do_cliente(pool, cliente_id, competencia).await?;
    let Some(atual) = atuais.into_iter().find(|o| o.oportunidade.chave == chave) else {
        return Err(ErroDecisao::Invalida(
            "essa oportunidade não aparece mais para este cliente e mês".into(),
        ));
    };
    if decisao == "reabrir" {
        return Ok(Some(atual));
    }
    sqlx::query(
        "INSERT INTO oportunidades_decisoes (cliente_id, chave, competencia, decisao, natureza, valor_centavos, decidida_por)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (cliente_id, chave) DO UPDATE SET competencia = excluded.competencia, decisao = excluded.decisao,
           natureza = excluded.natureza, valor_centavos = excluded.valor_centavos, decidida_por = excluded.decidida_por,
           decidida_em = datetime('now')",
    )
    .bind(cliente_id)
    .bind(chave)
    .bind(&atual.competencia)
    .bind(decisao)
    .bind(&atual.oportunidade.natureza)
    .bind(atual.oportunidade.valor_centavos)
    .bind(por)
    .execute(pool)
    .await?;
    Ok(do_cliente(pool, cliente_id, Some(&atual.competencia))
        .await?
        .into_iter()
        .find(|o| o.oportunidade.chave == chave))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn demo_tem_oportunidades_e_decisao_fica_guardada() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let mut todas = Vec::new();
        for c in &clientes {
            todas.extend(do_cliente(&pool, c.id, None).await.unwrap());
        }
        assert!(
            !todas.is_empty(),
            "a demo deve ter ao menos uma oportunidade"
        );
        assert!(
            todas
                .iter()
                .all(|o| o.oportunidade.valor_centavos > 0 && !o.oportunidade.passos.is_empty())
        );
        let o = todas[0].clone();
        let d = decidir(
            &pool,
            o.cliente_id,
            &o.oportunidade.chave,
            None,
            "descartada",
            "Sócia",
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(d.decisao.unwrap().decisao, "descartada");
        let t = totais(&do_cliente(&pool, o.cliente_id, None).await.unwrap());
        assert!(
            t.abertas + t.aceitas
                < todas
                    .iter()
                    .filter(|x| x.cliente_id == o.cliente_id)
                    .count()
        );
        let r = decidir(
            &pool,
            o.cliente_id,
            &o.oportunidade.chave,
            None,
            "reabrir",
            "Sócia",
        )
        .await
        .unwrap()
        .unwrap();
        assert!(r.decisao.is_none());
        assert!(
            decidir(&pool, o.cliente_id, "nao_existe", None, "aceita", "x")
                .await
                .is_err()
        );
        assert!(
            decidir(
                &pool,
                o.cliente_id,
                &o.oportunidade.chave,
                None,
                "talvez",
                "x"
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn juros_fora_do_padrao_aparecem_e_nao_entram_na_folha() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[3].id;
        let folha = |e: crate::simples::EstimativaDas| e.fator_r.unwrap().folha_12m;
        let antes = folha(crate::simples::estimar(&pool, c, "2026-11", None).await.unwrap());
        let fonte: i64 = sqlx::query_scalar("SELECT MIN(id) FROM fontes WHERE cliente_id = ?").bind(c).fetch_one(&pool).await.unwrap();
        let cat: i64 = sqlx::query_scalar(
            "INSERT INTO categorias (cliente_id, nome, tipo, grupo_dre, fonte_id, id_externo) VALUES (?, 'Juros e encargos', 'despesa', 'despesas_financeiras', ?, 'x-juros') RETURNING id",
        )
        .bind(c)
        .bind(fonte)
        .fetch_one(&pool)
        .await
        .unwrap();
        // R$ 1.000 por mês até agosto; R$ 3.000 de setembro a novembro
        for m in 1..=11 {
            sqlx::query("INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, data_competencia, status, categoria_id, fonte_id, id_externo) VALUES (?, 'despesa', 'juros', ?, ?, 'aberto', ?, ?, ?)")
                .bind(c)
                .bind(if m >= 9 { 3000.0 } else { 1000.0 })
                .bind(format!("2026-{m:02}-10"))
                .bind(cat)
                .bind(fonte)
                .bind(format!("x-juros-{m}"))
                .execute(&pool)
                .await
                .unwrap();
        }
        let o = do_cliente(&pool, c, Some("2026-11")).await.unwrap();
        let juros = o.iter().find(|o| o.oportunidade.chave == "despesa_acima:Juros e encargos").expect("alta de juros");
        // excesso de R$ 2.000 por mês × 12
        assert_eq!(juros.oportunidade.valor_centavos, 2_400_000);
        assert_eq!(folha(crate::simples::estimar(&pool, c, "2026-11", None).await.unwrap()), antes);
    }

    #[tokio::test]
    async fn fator_r_aparece_para_simples_no_anexo_v_com_folha_baixa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let padaria = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        crate::simples::configurar(&pool, padaria, Some("V"), true)
            .await
            .unwrap();
        // sem a folha dos funcionários, sobra só o pró-labore: fator R bem abaixo de 28%
        sqlx::query("DELETE FROM lancamentos WHERE cliente_id = ? AND categoria_id IN (SELECT id FROM categorias WHERE nome = 'Salários')")
            .bind(padaria)
            .execute(&pool)
            .await
            .unwrap();
        let o = do_cliente(&pool, padaria, None).await.unwrap();
        let f = o
            .iter()
            .find(|x| x.oportunidade.tipo == "fator_r")
            .expect("fator R");
        assert_eq!(f.oportunidade.natureza, "economia_anual");
        assert!(
            f.oportunidade.premissas[0].contains("anualizadas"),
            "a demo tem menos de 12 meses"
        );
    }
}
