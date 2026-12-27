//! `GET /api/ia/registro`: cada chamada à IA do escritório (o que pediu, quanto
//! demorou, por que parou, quais ferramentas, custo estimado, erro) e o resumo
//! dos últimos 30 dias por origem. É o que permite melhorar os agentes com dado.

use axum::Json;
use axum::extract::{Query, State};
use axum::Extension;
use serde::{Deserialize, Serialize};

use crate::acesso::Usuario;
use crate::api::{AppEstado, ErroApi};
use crate::ia::regras;

#[derive(Debug, Deserialize)]
pub struct Filtro {
    pub origem: Option<String>,
    pub referencia: Option<String>,
    pub limite: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ChamadaRegistrada {
    pub id: i64,
    pub criado_em: String,
    pub origem: String,
    pub modelo: String,
    pub cliente_id: Option<i64>,
    pub cliente: Option<String>,
    pub referencia: Option<String>,
    pub duracao_ms: Option<i64>,
    pub parada: Option<String>,
    pub ferramentas: Vec<String>,
    pub tokens_entrada: i64,
    pub tokens_saida: i64,
    pub tokens_cache_lido: i64,
    pub custo_usd: Option<f64>,
    pub erro: Option<String>,
    /// Regras de comportamento que a resposta desta chamada quebrou.
    pub regras: Vec<String>,
}

/// Uma regra da IA e quantas respostas a quebraram em 30 dias.
#[derive(Debug, Serialize)]
pub struct RegraConferida {
    #[serde(flatten)]
    pub regra: &'static regras::Regra,
    pub falhas_30d: usize,
}

#[derive(Debug, Serialize)]
pub struct ResumoOrigem {
    pub origem: String,
    pub chamadas: usize,
    pub erros: usize,
    pub p50_ms: Option<i64>,
    pub p95_ms: Option<i64>,
    pub tokens_entrada: i64,
    pub tokens_saida: i64,
    /// Fração dos tokens de entrada que vieram do cache.
    pub taxa_cache: Option<f64>,
    pub custo_usd: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Registro {
    pub chamadas: Vec<ChamadaRegistrada>,
    pub resumo_30d: Vec<ResumoOrigem>,
    pub regras: Vec<RegraConferida>,
}

/// origem, modelo, duração, entrada, saída, cache lido, cache gravado, erro (ou regra quebrada).
type LinhaMes = (String, String, Option<i64>, i64, i64, i64, i64, Option<String>);

pub fn custo(modelo: &str, ent: i64, sai: i64, lido: i64, gravado: i64) -> Option<f64> {
    super::preco_por_mtok(modelo).map(|(e, s, l, g)| (ent as f64 * e + sai as f64 * s + lido as f64 * l + gravado as f64 * g) / 1e6)
}

fn percentil(ordenados: &[i64], p: f64) -> Option<i64> {
    if ordenados.is_empty() {
        return None;
    }
    let i = ((ordenados.len() as f64 - 1.0) * p).round() as usize;
    Some(ordenados[i])
}

type Linha = (i64, String, String, String, Option<i64>, Option<String>, Option<String>, Option<i64>, Option<String>, Option<String>, i64, i64, i64, i64, Option<String>);

pub async fn rota(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(f): Query<Filtro>) -> Result<Json<Registro>, ErroApi> {
    let limite = f.limite.unwrap_or(100).clamp(1, 500);
    let linhas: Vec<Linha> = sqlx::query_as(
        "SELECT x.id, x.criado_em, x.origem, x.modelo, x.cliente_id, c.nome, x.referencia, x.duracao_ms, x.parada, x.ferramentas,
                x.tokens_entrada, x.tokens_saida, x.tokens_cache_lido, x.tokens_cache_gravado, x.erro
         FROM uso_ia x LEFT JOIN clientes c ON c.id = x.cliente_id
         WHERE x.escritorio_id = ? AND (? IS NULL OR x.origem = ?) AND (? IS NULL OR x.referencia = ?)
         ORDER BY x.id DESC LIMIT ?",
    )
    .bind(u.escritorio_id)
    .bind(&f.origem)
    .bind(&f.origem)
    .bind(&f.referencia)
    .bind(&f.referencia)
    .bind(limite)
    .fetch_all(&e.pool)
    .await?;
    let chamadas = linhas
        .into_iter()
        .map(|r| ChamadaRegistrada {
            custo_usd: custo(&r.3, r.10, r.11, r.12, r.13),
            id: r.0,
            criado_em: r.1,
            origem: r.2,
            modelo: r.3,
            cliente_id: r.4,
            cliente: r.5,
            referencia: r.6,
            duracao_ms: r.7,
            parada: r.8,
            ferramentas: r.9.and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default(),
            tokens_entrada: r.10,
            tokens_saida: r.11,
            tokens_cache_lido: r.12,
            regras: r.14.as_deref().and_then(regras::do_registro).unwrap_or_default().iter().map(|id| regras::regra(id).map(|x| x.nome).unwrap_or(id).to_string()).collect(),
            erro: r.14.filter(|e| regras::do_registro(e).is_none()),
        })
        .collect();

    let mes: Vec<LinhaMes> = sqlx::query_as(
        "SELECT origem, modelo, duracao_ms, tokens_entrada, tokens_saida, tokens_cache_lido, tokens_cache_gravado, erro
         FROM uso_ia WHERE escritorio_id = ? AND criado_em >= datetime('now', '-30 days')",
    )
    .bind(u.escritorio_id)
    .fetch_all(&e.pool)
    .await?;
    let quebradas: Vec<String> = mes.iter().filter_map(|l| l.7.as_deref().and_then(regras::do_registro)).flatten().collect();
    let conferidas = regras::REGRAS.iter().map(|r| RegraConferida { regra: r, falhas_30d: quebradas.iter().filter(|q| *q == r.id).count() }).collect();
    let mut por: std::collections::BTreeMap<String, Vec<_>> = Default::default();
    for l in mes {
        por.entry(l.0.clone()).or_default().push(l);
    }
    let resumo_30d = por
        .into_iter()
        .map(|(origem, ls)| {
            let mut tempos: Vec<i64> = ls.iter().filter_map(|l| l.2).collect();
            tempos.sort_unstable();
            let ent: i64 = ls.iter().map(|l| l.3).sum();
            let lido: i64 = ls.iter().map(|l| l.5).sum();
            let custos: Vec<Option<f64>> = ls.iter().map(|l| custo(&l.1, l.3, l.4, l.5, l.6)).collect();
            ResumoOrigem {
                origem,
                chamadas: ls.len(),
                erros: ls.iter().filter(|l| l.7.as_deref().is_some_and(|e| regras::do_registro(e).is_none())).count(),
                p50_ms: percentil(&tempos, 0.5),
                p95_ms: percentil(&tempos, 0.95),
                tokens_entrada: ent,
                tokens_saida: ls.iter().map(|l| l.4).sum(),
                taxa_cache: (ent + lido > 0).then(|| lido as f64 / (ent + lido) as f64),
                custo_usd: custos.iter().all(Option::is_some).then(|| custos.iter().flatten().sum::<f64>()),
            }
        })
        .collect();
    Ok(Json(Registro { chamadas, resumo_30d, regras: conferidas }))
}
