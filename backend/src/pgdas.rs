//! Rotas da memória do PGDAS-D e do rascunho da DEFIS (demanda L6). A conta é do motor
//! (`motor::pgdas`); os arquivos saem de `dados::relatorio`. Só o escritório: o cliente final não
//! entra aqui (`acesso::permitido`).

use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::Json;
use dados::pgdas::{DocumentoDefis, DocumentoMemoria};
use serde::Deserialize;

use crate::api::{AppEstado, ErroApi, competencia_ou_padrao, exigir_cliente};

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

#[derive(Deserialize, Default)]
pub struct Filtro {
    pub competencia: Option<String>,
    pub ano: Option<i32>,
    /// xlsx ou pdf, na exportação.
    pub formato: Option<String>,
}

fn formato(f: &Filtro) -> Result<String, ErroApi> {
    let x = f.formato.clone().unwrap_or_else(|| "xlsx".into());
    if matches!(x.as_str(), "xlsx" | "pdf") { Ok(x) } else { Err(ErroApi::requisicao("formato deve ser xlsx ou pdf")) }
}

fn arquivo(formato: &str, nome: String, bytes: Vec<u8>) -> Response {
    let tipo = if formato == "pdf" { "application/pdf" } else { XLSX };
    ([(header::CONTENT_TYPE, tipo.to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{nome}\""))], bytes).into_response()
}

async fn ano_ou_padrao(e: &AppEstado, id: i64, f: &Filtro) -> Result<i32, ErroApi> {
    match f.ano {
        Some(a) => Ok(a),
        None => Ok(competencia_ou_padrao(&e.pool, id, None).await?.get(..4).and_then(|a| a.parse().ok()).unwrap_or(2026)),
    }
}

/// GET /api/clientes/{id}/pgdas?competencia=AAAA-MM
pub async fn rota_memoria(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<Filtro>) -> Result<Json<DocumentoMemoria>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    Ok(Json(dados::pgdas::memoria(&e.pool, id, &comp).await?))
}

/// GET /api/clientes/{id}/pgdas/exportar?competencia=AAAA-MM&formato=xlsx|pdf
pub async fn rota_exportar_memoria(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<Filtro>) -> Result<Response, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let fmt = formato(&f)?;
    let comp = competencia_ou_padrao(&e.pool, id, f.competencia.clone()).await?;
    let doc = dados::pgdas::memoria(&e.pool, id, &comp).await?;
    let (nome, bytes) = tokio::task::spawn_blocking(move || -> Result<(String, Vec<u8>), String> {
        Ok((doc.nome(&fmt), if fmt == "pdf" { doc.pdf() } else { doc.xlsx().map_err(|e| e.to_string())? }))
    })
    .await
    .map_err(|err| ErroApi::interno(format!("falha ao montar o arquivo: {err}")))?
    .map_err(|err| ErroApi::interno(format!("falha ao montar o arquivo: {err}")))?;
    Ok(arquivo(if nome.ends_with(".pdf") { "pdf" } else { "xlsx" }, nome, bytes))
}

/// GET /api/clientes/{id}/defis?ano=AAAA
pub async fn rota_defis(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<Filtro>) -> Result<Json<DocumentoDefis>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let ano = ano_ou_padrao(&e, id, &f).await?;
    Ok(Json(dados::pgdas::defis(&e.pool, id, ano).await?))
}

/// GET /api/clientes/{id}/defis/exportar?ano=AAAA&formato=xlsx|pdf
pub async fn rota_exportar_defis(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<Filtro>) -> Result<Response, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let fmt = formato(&f)?;
    let ano = ano_ou_padrao(&e, id, &f).await?;
    let doc = dados::pgdas::defis(&e.pool, id, ano).await?;
    let (nome, bytes) = tokio::task::spawn_blocking(move || -> Result<(String, Vec<u8>), String> {
        Ok((doc.nome(&fmt), if fmt == "pdf" { doc.pdf() } else { doc.xlsx().map_err(|e| e.to_string())? }))
    })
    .await
    .map_err(|err| ErroApi::interno(format!("falha ao montar o arquivo: {err}")))?
    .map_err(|err| ErroApi::interno(format!("falha ao montar o arquivo: {err}")))?;
    Ok(arquivo(if nome.ends_with(".pdf") { "pdf" } else { "xlsx" }, nome, bytes))
}
