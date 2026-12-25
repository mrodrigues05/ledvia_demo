//! Rotas da exportação para o Domínio (equipe do escritório; o cliente final não vê).
//! O preparo e o de-para ficam em `dados::dominio`; o arquivo, em `motor::dominio`.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppEstado;
use crate::acesso::Usuario;
use crate::api::{ErroApi, exigir_cliente};
use dados::dominio::{ErroDominio, ItemDepara, Preparo};

impl From<ErroDominio> for ErroApi {
    fn from(e: ErroDominio) -> Self {
        match e {
            ErroDominio::Invalido(m) => ErroApi::requisicao(m),
            ErroDominio::SemLancamentos => ErroApi::nao_encontrado("cliente sem lançamentos"),
            ErroDominio::Banco(b) => b.into(),
        }
    }
}

#[derive(Deserialize)]
pub struct Filtro {
    pub competencia: Option<String>,
}

async fn competencia(e: &AppEstado, id: i64, f: &Filtro) -> Result<String, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    match f.competencia.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) if dados::util::parse_competencia(c).is_none() => Err(ErroApi::requisicao("competência inválida; use AAAA-MM")),
        Some(c) => Ok(c.to_string()),
        None => Ok(dados::metricas::competencia_padrao(&e.pool, id).await?),
    }
}

/// O que entra no arquivo da competência, o de-para de cada conta e o que falta.
pub async fn rota_preparo(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<Filtro>) -> Result<Json<Preparo>, ErroApi> {
    let c = competencia(&e, id, &f).await?;
    Ok(Json(dados::dominio::preparar(&e.pool, id, &c).await?))
}

#[derive(Deserialize)]
pub struct NovoDepara {
    pub contas: Vec<ItemDepara>,
}

pub async fn rota_depara(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(d): Json<NovoDepara>) -> Result<Json<Value>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let n = dados::dominio::salvar_depara(&e.pool, id, &d.contas, &u.nome).await?;
    Ok(Json(json!({"salvas": n})))
}

/// O arquivo para o Domínio. Só sai pronto (fechamento revisado, CNPJ e de-para completo);
/// cada download fica registrado para avisar quando o mês já saiu antes.
pub async fn rota_exportar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Query(f): Query<Filtro>) -> Result<Response, ErroApi> {
    let c = competencia(&e, id, &f).await?;
    let p = dados::dominio::preparar(&e.pool, id, &c).await?;
    let Some(conteudo) = p.conteudo.clone().filter(|_| p.pronto) else {
        return Err(ErroApi::requisicao(format!("o arquivo ainda não pode sair: {}", p.pendencias.join("; "))));
    };
    dados::dominio::registrar(&e.pool, id, &p, &conteudo, &u.nome).await?;
    let cnpj = p.cnpj.as_deref().unwrap_or("").chars().filter(|c| c.is_ascii_digit()).collect::<String>();
    let nome = format!("attachment; filename=\"dominio-{cnpj}-{c}.txt\"");
    Ok(([(header::CONTENT_TYPE, "text/plain; charset=us-ascii".to_string()), (header::CONTENT_DISPOSITION, nome)], conteudo).into_response())
}
