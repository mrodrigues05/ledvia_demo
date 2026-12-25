//! Rotas das oportunidades da carteira. A conta é do motor
//! (`motor::oportunidades`); aqui só se escolhe os clientes e se guarda a decisão.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};

use crate::AppEstado;
use crate::acesso::{self, Usuario};
use crate::api::ErroApi;
use dados::oportunidades::{self as op, OportunidadeCliente, Totais};

#[derive(Serialize)]
pub struct Lista {
    pub itens: Vec<OportunidadeCliente>,
    pub totais: Totais,
}

#[derive(Deserialize)]
pub struct FiltroCompetencia {
    pub competencia: Option<String>,
}

impl From<op::ErroDecisao> for ErroApi {
    fn from(e: op::ErroDecisao) -> Self {
        match e {
            op::ErroDecisao::Invalida(m) => ErroApi::requisicao(m),
            op::ErroDecisao::Banco(b) => b.into(),
        }
    }
}

fn validar_competencia(c: &Option<String>) -> Result<(), ErroApi> {
    match c {
        Some(c) if dados::util::parse_competencia(c).is_none() => Err(ErroApi::requisicao("competência inválida; use AAAA-MM")),
        _ => Ok(()),
    }
}

/// GET /api/oportunidades — a carteira inteira, maior valor primeiro (cada cliente no seu último mês fechado).
pub async fn rota_carteira(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Lista>, ErroApi> {
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    // clientes em paralelo (leituras; o pool tem várias conexões), 4 por vez
    use futures::{StreamExt, TryStreamExt};
    let por_cliente: Vec<Vec<_>> = futures::stream::iter(ids.into_iter().map(|id| op::do_cliente(&e.pool, id, None)))
        .buffered(4)
        .try_collect()
        .await?;
    let mut itens: Vec<_> = por_cliente.into_iter().flatten().collect();
    itens.sort_by(|a, b| b.oportunidade.valor_centavos.cmp(&a.oportunidade.valor_centavos).then(a.cliente.cmp(&b.cliente)));
    let totais = op::totais(&itens);
    Ok(Json(Lista { itens, totais }))
}

/// GET /api/reforma/decisao — a próxima janela de opção do Simples (IBS/CBS por fora)
/// para cada cliente do Simples da carteira, com a conta do motor (`motor::reforma::decidir`).
pub async fn rota_decisao_reforma(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<dados::reforma::DecisaoCarteira>, ErroApi> {
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    let hoje = chrono::Local::now().date_naive();
    Ok(Json(dados::reforma::decisao_carteira(&e.pool, &ids, hoje).await?))
}

/// GET /api/clientes/{id}/oportunidades?competencia=AAAA-MM
pub async fn rota_cliente(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroCompetencia>) -> Result<Json<Lista>, ErroApi> {
    validar_competencia(&f.competencia)?;
    let itens = op::do_cliente(&e.pool, id, f.competencia.as_deref()).await?;
    let totais = op::totais(&itens);
    Ok(Json(Lista { itens, totais }))
}

#[derive(Deserialize)]
pub struct PedidoDecisao {
    pub chave: String,
    pub competencia: Option<String>,
    /// aceita | descartada | reabrir
    pub decisao: String,
}

/// POST /api/clientes/{id}/oportunidades/decisao
pub async fn rota_decidir(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path(id): Path<i64>,
    Json(p): Json<PedidoDecisao>,
) -> Result<Json<OportunidadeCliente>, ErroApi> {
    validar_competencia(&p.competencia)?;
    let o = op::decidir(&e.pool, id, &p.chave, p.competencia.as_deref(), &p.decisao, &u.nome).await?;
    o.map(Json).ok_or_else(|| ErroApi::nao_encontrado("oportunidade não encontrada"))
}
