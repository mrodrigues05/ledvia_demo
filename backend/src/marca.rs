//! Rotas da marca do escritório (nome e logo do relatório). O escritório vem sempre da sessão,
//! nunca do caminho: não existe endereço para pedir o logo de outro. Quem altera é o sócio
//! (`acesso::permitido`).

use axum::body::Bytes;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use dados::marca::{self, ErroLogo, Marca};
use serde::Deserialize;

use crate::AppEstado;
use crate::acesso::{DetalheAuditoria, Usuario};
use crate::api::ErroApi;

type Alterada = Result<(Extension<DetalheAuditoria>, Json<Marca>), ErroApi>;

pub(crate) async fn rota_obter(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Marca>, ErroApi> {
    Ok(Json(marca::obter(&e.pool, u.escritorio_id).await?))
}

#[derive(Deserialize)]
pub(crate) struct NovoNome {
    nome: String,
}

/// PUT /api/escritorio/marca. Nome vazio volta ao nome do cadastro.
pub(crate) async fn rota_nome(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(n): Json<NovoNome>) -> Alterada {
    let nome = n.nome.split_whitespace().collect::<Vec<_>>().join(" ");
    if nome.chars().count() > marca::MAX_NOME || nome.chars().any(char::is_control) {
        return Err(ErroApi::requisicao(format!("o nome precisa ter até {} letras", marca::MAX_NOME)));
    }
    let antes = marca::obter(&e.pool, u.escritorio_id).await?.nome;
    marca::salvar_nome(&e.pool, u.escritorio_id, &nome).await?;
    let m = marca::obter(&e.pool, u.escritorio_id).await?;
    Ok((Extension(DetalheAuditoria(format!("Nome no relatório: {antes} → {}", m.nome))), Json(m)))
}

/// PUT /api/escritorio/marca/logo, com o arquivo no corpo. O tipo declarado é ignorado: vale o conteúdo.
pub(crate) async fn rota_enviar_logo(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, corpo: Result<Bytes, BytesRejection>) -> Alterada {
    let recusa = |err: ErroLogo| ErroApi { status: if err == ErroLogo::Pesado { StatusCode::PAYLOAD_TOO_LARGE } else { StatusCode::BAD_REQUEST }, mensagem: err.to_string() };
    let corpo = corpo.map_err(|r| if r.status() == StatusCode::PAYLOAD_TOO_LARGE { recusa(ErroLogo::Pesado) } else { ErroApi::requisicao("o envio do logo foi interrompido; tente de novo") })?;
    let logo = marca::conferir_logo(&corpo).map_err(recusa)?;
    marca::salvar_logo(&e.pool, u.escritorio_id, &logo).await?;
    let detalhe = format!("Logo do relatório: novo arquivo, {} x {} pixels", logo.largura, logo.altura);
    Ok((Extension(DetalheAuditoria(detalhe)), Json(marca::obter(&e.pool, u.escritorio_id).await?)))
}

pub(crate) async fn rota_remover_logo(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Alterada {
    marca::remover_logo(&e.pool, u.escritorio_id).await?;
    Ok((Extension(DetalheAuditoria("Logo do relatório: removido".into())), Json(marca::obter(&e.pool, u.escritorio_id).await?)))
}

/// O navegador pode guardar o logo, mas sempre pergunta antes de usar (`no-cache` + `ETag`):
/// quem entra com outro escritório no mesmo computador não recebe o logo do anterior.
pub(crate) async fn rota_logo(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, pedido: HeaderMap) -> Result<Response, ErroApi> {
    let (bytes, tipo, versao) = marca::logo(&e.pool, u.escritorio_id).await?.ok_or_else(|| ErroApi::nao_encontrado("o escritório ainda não enviou um logo"))?;
    let etag = format!("\"{versao}\"");
    let igual = pedido.get(header::IF_NONE_MATCH).is_some_and(|v| v.as_bytes() == etag.as_bytes());
    let nome = if tipo == "image/png" { "logo.png" } else { "logo.jpg" };
    let cabecalhos = [
        (header::CONTENT_TYPE, tipo),
        (header::CONTENT_DISPOSITION, format!("inline; filename=\"{nome}\"")),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".into()),
        (header::CACHE_CONTROL, "private, no-cache".into()),
        (header::VARY, "Authorization".into()),
        (header::ETAG, etag),
    ];
    Ok(if igual { (StatusCode::NOT_MODIFIED, cabecalhos).into_response() } else { (cabecalhos, bytes).into_response() })
}
