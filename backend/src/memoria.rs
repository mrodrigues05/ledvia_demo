//! Rotas da memória do escritório (anotações do contador sobre o mês).
//! A conta do "resultado sem o que não se repete" é do motor
//! (`motor::causas::sem_nao_recorrentes`); aqui só se guarda e se lê.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::AppEstado;
use crate::acesso::{self, Usuario};
use crate::api::ErroApi;
use dados::memoria::{self as mem, Anotacao, ErroAnotacao, NovaAnotacao};

impl From<ErroAnotacao> for ErroApi {
    fn from(e: ErroAnotacao) -> Self {
        match e {
            ErroAnotacao::Invalida(m) => ErroApi::requisicao(m),
            ErroAnotacao::Banco(b) => b.into(),
        }
    }
}

#[derive(Deserialize)]
pub struct FiltroBusca {
    pub busca: Option<String>,
}

/// GET /api/memoria?busca= — anotações dos clientes visíveis, mais recentes primeiro.
pub async fn rota_listar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(f): Query<FiltroBusca>) -> Result<Json<Vec<Anotacao>>, ErroApi> {
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    Ok(Json(mem::listar(&e.pool, &ids, f.busca.as_deref()).await?))
}

/// POST /api/clientes/{id}/anotacoes — grava ou substitui (mesmo mês e conta).
pub async fn rota_salvar(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path(id): Path<i64>,
    Json(n): Json<NovaAnotacao>,
) -> Result<Json<Anotacao>, ErroApi> {
    dados::pipeline::obter_cliente(&e.pool, id).await?.ok_or_else(|| ErroApi::nao_encontrado(format!("cliente {id} não encontrado")))?;
    Ok(Json(mem::salvar(&e.pool, id, &n, &u.nome).await?))
}

/// DELETE /api/clientes/{id}/anotacoes/{anotacao}
pub async fn rota_apagar(State(e): State<AppEstado>, Path((id, anotacao)): Path<(i64, i64)>) -> Result<StatusCode, ErroApi> {
    if mem::apagar(&e.pool, id, anotacao).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ErroApi::nao_encontrado("anotação não encontrada"))
    }
}
