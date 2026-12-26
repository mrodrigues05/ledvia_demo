//! Higiene dos dados, com aprovação do escritório:
//! - sugestão de categoria para lançamentos sem categoria, pelo histórico do
//!   próprio cliente (mesma contraparte, depois mesma descrição);
//! - sugestão de conciliação para movimentos do extrato que a conciliação
//!   automática não ligou (valor ou data um pouco diferentes).
//!
//! Tudo determinístico e explicado: cada sugestão diz de onde veio. Nada é
//! aplicado sem o clique de alguém do escritório; a categoria aceita fica
//! marcada como manual (a próxima sincronização não a desfaz).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::util::normalizar_texto;

/// Confiança mínima (fração do histórico na categoria sugerida).
pub const CONFIANCA_MINIMA: f64 = 0.6;
/// Lançamentos de histórico mínimos para sugerir.
pub const BASE_MINIMA: i64 = 2;

#[derive(Debug, Clone, Serialize)]
pub struct SugestaoCategoria {
    pub lancamento_id: i64,
    pub data: String,
    pub tipo: String,
    pub descricao: Option<String>,
    pub contraparte: Option<String>,
    pub valor: f64,
    pub categoria_id: i64,
    pub categoria: String,
    /// Fração do histórico que está na categoria sugerida (0 a 1).
    pub confianca: f64,
    /// Quantos lançamentos do histórico sustentam a sugestão.
    pub base: i64,
    pub motivo: String,
}

/// Chave de descrição: as duas primeiras palavras com 3+ letras, sem números
/// (tira datas, notas e parcelas: "PIX ENEL 03/2026" → "pix enel").
pub fn chave_descricao(d: &str) -> Option<String> {
    let n = normalizar_texto(d);
    let palavras: Vec<&str> = n.split_whitespace().filter(|p| p.len() >= 3 && !p.chars().any(|c| c.is_ascii_digit())).take(2).collect();
    (!palavras.is_empty()).then(|| palavras.join(" "))
}

/// Calcula a chave das descrições que ainda não a têm (lançamentos novos ou com a
/// descrição trocada: o gatilho da migração 0049 apaga a chave). Em lotes, para não
/// prender o banco; depois da primeira vez só pega o que mudou.
pub async fn preencher_chaves(pool: &SqlitePool, cliente_id: i64) -> Result<u64, sqlx::Error> {
    let mut total = 0;
    loop {
        let lote: Vec<(i64, Option<String>)> =
            sqlx::query_as("SELECT id, descricao FROM lancamentos WHERE cliente_id = ? AND chave_descricao IS NULL LIMIT 5000")
                .bind(cliente_id)
                .fetch_all(pool)
                .await?;
        if lote.is_empty() {
            return Ok(total);
        }
        let pares: Vec<(i64, String)> = lote.iter().map(|(id, d)| (*id, d.as_deref().and_then(chave_descricao).unwrap_or_default())).collect();
        sqlx::query(
            "UPDATE lancamentos SET chave_descricao = j.value ->> '$[1]'
             FROM json_each(?) j WHERE lancamentos.id = j.value ->> '$[0]'",
        )
        .bind(serde_json::to_string(&pares).unwrap_or_default())
        .execute(pool)
        .await?;
        total += pares.len() as u64;
        if lote.len() < 5000 {
            return Ok(total);
        }
    }
}

/// Histórico de categorias por (tipo, chave da descrição), só das chaves pedidas;
/// `desde` (AAAA-MM-DD) limita pela competência.
pub async fn historico_por_chave(
    pool: &SqlitePool,
    cliente_id: i64,
    chaves: &[String],
    desde: Option<&str>,
) -> Result<HashMap<(String, String), HashMap<i64, i64>>, sqlx::Error> {
    let mut h: HashMap<(String, String), HashMap<i64, i64>> = HashMap::new();
    let unicas: HashSet<&String> = chaves.iter().filter(|c| !c.is_empty()).collect();
    if unicas.is_empty() {
        return Ok(h);
    }
    preencher_chaves(pool, cliente_id).await?;
    let linhas: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT tipo, chave_descricao, categoria_id, COUNT(*) FROM lancamentos
         WHERE cliente_id = ?1 AND chave_descricao IN (SELECT value FROM json_each(?2))
           AND categoria_id IS NOT NULL AND status <> 'cancelado' AND (?3 IS NULL OR data_competencia >= ?3)
         GROUP BY 1, 2, 3",
    )
    .bind(cliente_id)
    .bind(serde_json::to_string(&unicas).unwrap_or_default())
    .bind(desde)
    .fetch_all(pool)
    .await?;
    for (tipo, k, cat, n) in linhas {
        *h.entry((tipo, k)).or_default().entry(cat).or_default() += n;
    }
    Ok(h)
}

/// A categoria mais frequente de um histórico, se passar dos limites.
pub(crate) fn melhor(contagem: &HashMap<i64, i64>) -> Option<(i64, f64, i64)> {
    let total: i64 = contagem.values().sum();
    let (&cat, &n) = contagem.iter().max_by_key(|(c, n)| (**n, -**c))?;
    let conf = n as f64 / total as f64;
    (n >= BASE_MINIMA && conf >= CONFIANCA_MINIMA).then_some((cat, (conf * 100.0).round() / 100.0, n))
}

/// id, competência, tipo, descrição, contraparte_id, contraparte, valor.
type LinhaPendente = (i64, String, String, Option<String>, Option<i64>, Option<String>, f64);
/// id, descrição, contraparte, valor pago, data de pagamento, dias de distância.
type LinhaCandidato = (i64, Option<String>, Option<String>, f64, String, i64);

pub async fn sugestoes_categoria(pool: &SqlitePool, cliente_id: i64, limite: usize) -> Result<Vec<SugestaoCategoria>, sqlx::Error> {
    let pendentes: Vec<LinhaPendente> = sqlx::query_as(
        "SELECT l.id, l.data_competencia, l.tipo, l.descricao, l.contraparte_id, cp.nome, l.valor
         FROM lancamentos l LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id
         WHERE l.cliente_id = ? AND l.categoria_id IS NULL AND l.status <> 'cancelado'
         ORDER BY l.valor DESC LIMIT 2000",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    // sem lançamento sem categoria não há o que sugerir: o histórico (a parte cara) nem é lido
    if pendentes.is_empty() {
        return Ok(Vec::new());
    }
    // histórico só das contrapartes e das chaves de descrição dos pendentes (agrupado no banco)
    let cps: Vec<i64> = pendentes.iter().filter_map(|p| p.4).collect::<HashSet<_>>().into_iter().collect();
    let por_contraparte: Vec<(String, i64, i64, i64)> = if cps.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT tipo, contraparte_id, categoria_id, COUNT(*) FROM lancamentos
             WHERE cliente_id = ? AND contraparte_id IN (SELECT value FROM json_each(?))
               AND categoria_id IS NOT NULL AND status <> 'cancelado'
             GROUP BY 1, 2, 3",
        )
        .bind(cliente_id)
        .bind(serde_json::to_string(&cps).unwrap_or_default())
        .fetch_all(pool)
        .await?
    };
    let chaves: Vec<String> = pendentes.iter().filter_map(|p| p.3.as_deref().and_then(chave_descricao)).collect();
    let hist_desc = historico_por_chave(pool, cliente_id, &chaves, None).await?;
    let nomes: HashMap<i64, String> = sqlx::query_as::<_, (i64, String)>("SELECT id, nome FROM categorias WHERE cliente_id = ?")
        .bind(cliente_id)
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect();
    let mut hist_cp: HashMap<(String, i64), HashMap<i64, i64>> = HashMap::new();
    for (tipo, cp, cat, n) in por_contraparte {
        *hist_cp.entry((tipo, cp)).or_default().entry(cat).or_default() += n;
    }

    let mut saida = Vec::new();
    for (id, data, tipo, descricao, cp_id, cp_nome, valor) in pendentes {
        let por_cp = cp_id.and_then(|c| hist_cp.get(&(tipo.clone(), c))).and_then(melhor);
        let (sugestao, motivo) = match por_cp {
            Some((cat, conf, n)) => {
                let total = cp_id.and_then(|c| hist_cp.get(&(tipo.clone(), c))).map(|h| h.values().sum::<i64>()).unwrap_or(n);
                (Some((cat, conf, n)), format!("{n} de {total} lançamentos de {} estão nesta categoria", cp_nome.clone().unwrap_or_default()))
            }
            None => {
                let chave = descricao.as_deref().and_then(chave_descricao);
                match chave.as_ref().and_then(|k| hist_desc.get(&(tipo.clone(), k.clone()))).and_then(|h| melhor(h).map(|m| (m, h.values().sum::<i64>()))) {
                    Some(((cat, conf, n), total)) => (Some((cat, conf, n)), format!("{n} de {total} lançamentos com descrição \"{}…\" estão nesta categoria", chave.unwrap_or_default())),
                    None => (None, String::new()),
                }
            }
        };
        if let Some((cat, confianca, base)) = sugestao {
            saida.push(SugestaoCategoria {
                lancamento_id: id,
                data,
                tipo,
                descricao,
                contraparte: cp_nome,
                valor,
                categoria_id: cat,
                categoria: nomes.get(&cat).cloned().unwrap_or_default(),
                confianca,
                base,
                motivo,
            });
            if saida.len() >= limite {
                break;
            }
        }
    }
    Ok(saida)
}

#[derive(Debug, Clone, Deserialize)]
pub struct Aceite {
    pub lancamento_id: i64,
    pub categoria_id: i64,
}

/// Aplica categorias escolhidas pelo escritório. Confere que lançamento e
/// categoria são do cliente e do mesmo tipo; ignora o resto. Devolve quantos mudou.
pub async fn aplicar_categorias(pool: &SqlitePool, cliente_id: i64, itens: &[Aceite]) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let mut n = 0;
    for a in itens {
        n += sqlx::query(
            "UPDATE lancamentos SET categoria_id = ?1, categoria_manual = 1
             WHERE id = ?2 AND cliente_id = ?3
               AND tipo = (SELECT tipo FROM categorias WHERE id = ?1 AND cliente_id = ?3)",
        )
        .bind(a.categoria_id)
        .bind(a.lancamento_id)
        .bind(cliente_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    }
    tx.commit().await?;
    Ok(n)
}

// ---------- conciliação assistida ----------

#[derive(Debug, Clone, Serialize)]
pub struct Candidato {
    pub lancamento_id: i64,
    pub descricao: Option<String>,
    pub contraparte: Option<String>,
    pub valor: f64,
    pub data_pagamento: String,
    pub pontos: i64,
    pub motivos: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SugestaoConciliacao {
    pub movimento_id: i64,
    pub data: String,
    pub tipo: String,
    pub valor: f64,
    pub descricao: Option<String>,
    pub candidatos: Vec<Candidato>,
}

/// Pontuação de um par movimento × lançamento (0 a 100). Regras fixas:
/// valor exato 50 (diferença até 1%: 30; até 5%: 10); data a até 3 dias 30
/// (até 10: 20; até 30: 5); nome da contraparte na descrição do extrato 20.
pub fn pontuar(valor_mov: f64, valor_lanc: f64, dias: i64, nome_na_descricao: bool) -> (i64, Vec<String>) {
    let mut p = 0;
    let mut m = Vec::new();
    let dif = (valor_mov - valor_lanc).abs();
    let rel = if valor_mov.abs() > 0.0 { dif / valor_mov.abs() } else { 1.0 };
    if dif < 0.005 {
        p += 50;
        m.push("mesmo valor".to_string());
    } else if rel <= 0.01 {
        p += 30;
        m.push(format!("valor difere {:.2}%", rel * 100.0).replace('.', ","));
    } else if rel <= 0.05 {
        p += 10;
        m.push(format!("valor difere {:.1}%", rel * 100.0).replace('.', ","));
    }
    match dias {
        0..=3 => {
            p += 30;
            m.push(format!("pagamento a {}", crate::util::qtd(dias, "dia", "dias")));
        }
        4..=10 => {
            p += 20;
            m.push(format!("pagamento a {dias} dias"));
        }
        11..=30 => {
            p += 5;
            m.push(format!("pagamento a {dias} dias"));
        }
        _ => {}
    }
    if nome_na_descricao {
        p += 20;
        m.push("contraparte citada no extrato".to_string());
    }
    (p, m)
}

/// Pontuação mínima para aparecer como sugestão.
pub const PONTOS_MINIMOS: i64 = 50;

/// Até 3 lançamentos que podem ser o par de um movimento sem conciliação (pontuação ≥ mínima).
pub async fn candidatos_do_movimento(pool: &SqlitePool, cliente_id: i64, mid: i64, data: &str, tipo: &str, valor: f64, descricao: Option<&str>) -> Result<Vec<Candidato>, sqlx::Error> {
    let tipo_lanc = if tipo == "credito" { "receita" } else { "despesa" };
    let candidatos: Vec<LinhaCandidato> = sqlx::query_as(
        "SELECT l.id, l.descricao, cp.nome, COALESCE(l.valor_pago, l.valor), l.data_pagamento,
                CAST(ABS(julianday(l.data_pagamento) - julianday(?2)) AS INTEGER)
         FROM lancamentos l LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id
         WHERE l.cliente_id = ?1 AND l.tipo = ?3 AND l.status = 'quitado' AND l.data_pagamento IS NOT NULL
           AND l.data_pagamento BETWEEN date(?2, '-30 days') AND date(?2, '+30 days')
           AND ABS(COALESCE(l.valor_pago, l.valor) - ?4) <= ?4 * 0.05 + 0.005
           AND NOT EXISTS (SELECT 1 FROM movimentos_bancarios m2 WHERE m2.lancamento_id = l.id)
           AND NOT EXISTS (SELECT 1 FROM conciliacoes_rejeitadas r WHERE r.movimento_id = ?5 AND r.lancamento_id = l.id)
         LIMIT 50",
    )
    .bind(cliente_id)
    .bind(data)
    .bind(tipo_lanc)
    .bind(valor)
    .bind(mid)
    .fetch_all(pool)
    .await?;
    let desc_norm = descricao.map(normalizar_texto).unwrap_or_default();
    let mut c: Vec<Candidato> = candidatos
        .into_iter()
        .map(|(lid, d, cp, v, dp, dias)| {
            let nome_na_desc = cp.as_deref().map(normalizar_texto).and_then(|n| n.split_whitespace().find(|p| p.len() >= 4).map(String::from)).is_some_and(|p| desc_norm.contains(&p));
            let (pontos, motivos) = pontuar(valor, v, dias, nome_na_desc);
            Candidato { lancamento_id: lid, descricao: d, contraparte: cp, valor: v, data_pagamento: dp, pontos, motivos }
        })
        .filter(|c| c.pontos >= PONTOS_MINIMOS)
        .collect();
    c.sort_by_key(|c| (-c.pontos, c.lancamento_id));
    c.truncate(3);
    Ok(c)
}

pub async fn sugestoes_conciliacao(pool: &SqlitePool, cliente_id: i64, limite: usize) -> Result<Vec<SugestaoConciliacao>, sqlx::Error> {
    let movimentos: Vec<(i64, String, String, f64, Option<String>)> = sqlx::query_as(
        "SELECT id, data, tipo, valor, descricao FROM movimentos_bancarios
         WHERE cliente_id = ? AND origem = 'banco' AND lancamento_id IS NULL ORDER BY data DESC, id DESC LIMIT 500",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    let mut saida = Vec::new();
    for (mid, data, tipo, valor, descricao) in movimentos {
        let c = candidatos_do_movimento(pool, cliente_id, mid, &data, &tipo, valor, descricao.as_deref()).await?;
        if !c.is_empty() {
            saida.push(SugestaoConciliacao { movimento_id: mid, data, tipo, valor, descricao, candidatos: c });
            if saida.len() >= limite {
                break;
            }
        }
    }
    Ok(saida)
}

#[derive(Debug, thiserror::Error)]
pub enum ErroConciliacao {
    #[error("{0}")]
    Invalido(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// O lançamento de conta do ERP nasce da mesma baixa que quitou o título: ligar os dois não prova nada.
pub const MOVIMENTO_DO_ERP: &str = "este movimento foi lançado no ERP, não veio do banco: para conciliar, envie o extrato OFX da conta";

/// Liga um movimento a um lançamento escolhido pelo escritório.
pub async fn conciliar_manual(pool: &SqlitePool, cliente_id: i64, movimento: i64, lancamento: i64) -> Result<(), ErroConciliacao> {
    let mov: Option<(String, Option<i64>, String)> =
        sqlx::query_as("SELECT tipo, lancamento_id, origem FROM movimentos_bancarios WHERE id = ? AND cliente_id = ?").bind(movimento).bind(cliente_id).fetch_optional(pool).await?;
    let Some((tipo, atual, origem)) = mov else { return Err(ErroConciliacao::Invalido("movimento não encontrado".into())) };
    if origem != "banco" {
        return Err(ErroConciliacao::Invalido(MOVIMENTO_DO_ERP.into()));
    }
    if atual.is_some() {
        return Err(ErroConciliacao::Invalido("este movimento já está conciliado; desfaça antes".into()));
    }
    let tipo_lanc: Option<String> = sqlx::query_scalar("SELECT tipo FROM lancamentos WHERE id = ? AND cliente_id = ?").bind(lancamento).bind(cliente_id).fetch_optional(pool).await?;
    match tipo_lanc.as_deref() {
        None => return Err(ErroConciliacao::Invalido("lançamento não encontrado".into())),
        Some(t) if (t == "receita") != (tipo == "credito") => {
            return Err(ErroConciliacao::Invalido("sentidos diferentes: crédito liga com receita e débito com despesa".into()));
        }
        _ => {}
    }
    let usado: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM movimentos_bancarios WHERE lancamento_id = ?").bind(lancamento).fetch_one(pool).await?;
    if usado > 0 {
        return Err(ErroConciliacao::Invalido("este lançamento já está ligado a outro movimento".into()));
    }
    sqlx::query("DELETE FROM conciliacoes_rejeitadas WHERE movimento_id = ? AND lancamento_id = ?").bind(movimento).bind(lancamento).execute(pool).await?;
    sqlx::query("UPDATE movimentos_bancarios SET lancamento_id = ? WHERE id = ?").bind(lancamento).bind(movimento).execute(pool).await?;
    Ok(())
}

/// Desfaz a conciliação e lembra o par recusado (a automática não religa).
pub async fn desfazer_conciliacao(pool: &SqlitePool, cliente_id: i64, movimento: i64) -> Result<bool, sqlx::Error> {
    let atual: Option<Option<i64>> =
        sqlx::query_scalar("SELECT lancamento_id FROM movimentos_bancarios WHERE id = ? AND cliente_id = ?").bind(movimento).bind(cliente_id).fetch_optional(pool).await?;
    let Some(Some(lanc)) = atual else { return Ok(false) };
    let mut tx = pool.begin().await?;
    sqlx::query("INSERT OR IGNORE INTO conciliacoes_rejeitadas (movimento_id, lancamento_id) VALUES (?, ?)").bind(movimento).bind(lanc).execute(&mut *tx).await?;
    sqlx::query("UPDATE movimentos_bancarios SET lancamento_id = NULL WHERE id = ?").bind(movimento).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn chave_e_pontos() {
        assert_eq!(chave_descricao("PIX ENEL 03/2026 parc 2").as_deref(), Some("pix enel"));
        assert_eq!(chave_descricao("Aluguel sala 12").as_deref(), Some("aluguel sala"));
        assert_eq!(chave_descricao("12 34"), None);
        assert_eq!(pontuar(100.0, 100.0, 1, false).0, 80);
        assert_eq!(pontuar(100.0, 100.5, 7, true).0, 70);
        assert_eq!(pontuar(100.0, 104.0, 25, false).0, 15);
        assert!(pontuar(100.0, 120.0, 40, true).0 < PONTOS_MINIMOS);
    }

    #[tokio::test]
    async fn chave_guardada_acompanha_a_descricao() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        // a importação já deixa todas calculadas, iguais às de chave_descricao
        let faltando: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ? AND chave_descricao IS NULL")
            .bind(c).fetch_one(&pool).await.unwrap();
        assert_eq!(faltando, 0);
        let todas: Vec<(Option<String>, String)> = sqlx::query_as("SELECT descricao, chave_descricao FROM lancamentos WHERE cliente_id = ?")
            .bind(c).fetch_all(&pool).await.unwrap();
        for (d, k) in &todas {
            assert_eq!(d.as_deref().and_then(chave_descricao).unwrap_or_default(), *k, "{d:?}");
        }
        // trocar a descrição apaga a chave; a próxima leitura recalcula
        let id: i64 = sqlx::query_scalar("SELECT id FROM lancamentos WHERE cliente_id = ? LIMIT 1").bind(c).fetch_one(&pool).await.unwrap();
        sqlx::query("UPDATE lancamentos SET descricao = 'Energia Elétrica loja 2' WHERE id = ?").bind(id).execute(&pool).await.unwrap();
        let k: Option<String> = sqlx::query_scalar("SELECT chave_descricao FROM lancamentos WHERE id = ?").bind(id).fetch_one(&pool).await.unwrap();
        assert_eq!(k, None);
        assert_eq!(preencher_chaves(&pool, c).await.unwrap(), 1);
        let k: Option<String> = sqlx::query_scalar("SELECT chave_descricao FROM lancamentos WHERE id = ?").bind(id).fetch_one(&pool).await.unwrap();
        assert_eq!(k.as_deref(), Some("energia eletrica"));
        let h = historico_por_chave(&pool, c, &["energia eletrica".into()], None).await.unwrap();
        assert!(h.keys().all(|(_, k)| k == "energia eletrica"));
    }

    #[tokio::test]
    async fn sugere_aplica_e_sobrevive_a_sincronizacao() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        // tira a categoria de lançamentos de uma contraparte com histórico firme
        let (cp, cat): (i64, i64) = sqlx::query_as(
            "SELECT contraparte_id, categoria_id FROM lancamentos WHERE cliente_id = ? AND contraparte_id IS NOT NULL AND categoria_id IS NOT NULL
             GROUP BY 1, 2 HAVING COUNT(*) >= 4 ORDER BY COUNT(*) DESC LIMIT 1",
        )
        .bind(c)
        .fetch_one(&pool)
        .await
        .unwrap();
        let alvo: Vec<i64> = sqlx::query_scalar("SELECT id FROM lancamentos WHERE cliente_id = ? AND contraparte_id = ? AND categoria_id = ? LIMIT 2")
            .bind(c).bind(cp).bind(cat).fetch_all(&pool).await.unwrap();
        for id in &alvo {
            sqlx::query("UPDATE lancamentos SET categoria_id = NULL WHERE id = ?").bind(id).execute(&pool).await.unwrap();
        }
        let s = sugestoes_categoria(&pool, c, 500).await.unwrap();
        for id in &alvo {
            let sug = s.iter().find(|x| x.lancamento_id == *id).expect("sugestão para o lançamento");
            assert_eq!(sug.categoria_id, cat);
            assert!(sug.confianca >= CONFIANCA_MINIMA && sug.motivo.contains("lançamentos de"));
        }
        let itens: Vec<Aceite> = alvo.iter().map(|&l| Aceite { lancamento_id: l, categoria_id: cat }).collect();
        assert_eq!(aplicar_categorias(&pool, c, &itens).await.unwrap(), 2);
        // categoria de outro cliente ou de outro tipo não entra
        let outra: i64 = sqlx::query_scalar("SELECT id FROM categorias WHERE cliente_id <> ? LIMIT 1").bind(c).fetch_one(&pool).await.unwrap();
        assert_eq!(aplicar_categorias(&pool, c, &[Aceite { lancamento_id: alvo[0], categoria_id: outra }]).await.unwrap(), 0);
        // a sincronização (reprocessar) não desfaz a escolha do escritório
        let fonte: i64 = sqlx::query_scalar("SELECT fonte_id FROM lancamentos WHERE id = ?").bind(alvo[0]).fetch_one(&pool).await.unwrap();
        sqlx::query("UPDATE lancamentos SET categoria_id = NULL, categoria_manual = 0 WHERE id = ?").bind(alvo[1]).execute(&pool).await.unwrap();
        crate::pipeline::reprocessar(&pool, fonte).await.unwrap();
        let depois: Option<i64> = sqlx::query_scalar("SELECT categoria_id FROM lancamentos WHERE id = ?").bind(alvo[0]).fetch_one(&pool).await.unwrap();
        assert_eq!(depois, Some(cat), "manual fica");
        assert!(crate::agregado::divergencias(&pool, Some(c)).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn conciliacao_assistida_e_recusa_lembrada() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        // um movimento conciliado vira "quase igual": valor 0,5% diferente e 6 dias depois
        let (mov, lanc): (i64, i64) =
            sqlx::query_as("SELECT id, lancamento_id FROM movimentos_bancarios WHERE cliente_id = ? AND lancamento_id IS NOT NULL LIMIT 1").bind(c).fetch_one(&pool).await.unwrap();
        sqlx::query("UPDATE movimentos_bancarios SET lancamento_id = NULL, valor = ROUND(valor * 1.005, 2), data = date(data, '+6 days') WHERE id = ?")
            .bind(mov).execute(&pool).await.unwrap();
        assert_eq!(crate::pipeline::conciliar(&pool, c).await.unwrap(), 0, "a automática não liga (exige valor e data quase exatos)");
        let s = sugestoes_conciliacao(&pool, c, 500).await.unwrap();
        let sug = s.iter().find(|x| x.movimento_id == mov).expect("sugestão para o movimento");
        assert_eq!(sug.candidatos[0].lancamento_id, lanc);
        conciliar_manual(&pool, c, mov, lanc).await.unwrap();
        assert!(conciliar_manual(&pool, c, mov, lanc).await.is_err(), "já conciliado");
        assert!(desfazer_conciliacao(&pool, c, mov).await.unwrap());
        // volta ao valor exato: a automática ligaria, mas o par foi recusado
        sqlx::query("UPDATE movimentos_bancarios SET valor = (SELECT COALESCE(valor_pago, valor) FROM lancamentos WHERE id = ?), data = (SELECT data_pagamento FROM lancamentos WHERE id = ?) WHERE id = ?")
            .bind(lanc).bind(lanc).bind(mov).execute(&pool).await.unwrap();
        crate::pipeline::conciliar(&pool, c).await.unwrap();
        let ligado: Option<i64> = sqlx::query_scalar("SELECT lancamento_id FROM movimentos_bancarios WHERE id = ?").bind(mov).fetch_one(&pool).await.unwrap();
        assert_ne!(ligado, Some(lanc), "par recusado não volta");
        assert!(!sugestoes_conciliacao(&pool, c, 500).await.unwrap().iter().any(|x| x.candidatos.iter().any(|k| x.movimento_id == mov && k.lancamento_id == lanc)));
    }
}
