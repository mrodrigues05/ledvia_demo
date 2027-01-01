//! Rotas da migração da carteira (demanda L9): a lista de clientes do sistema anterior entra em três
//! passos (enviar, conferir, importar). A leitura e a gravação ficam em `dados::importar_carteira`.
//!
//! O arquivo não é guardado: ele traz dados de todas as empresas da carteira. A tela manda o mesmo
//! arquivo de novo a cada ajuste da prévia e na gravação, que confere se a carteira mudou no meio.

use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use dados::importar_carteira::{self as carteira, ErroCarteira, Esperado, Pedido};

use crate::acesso::{DetalheAuditoria, Usuario};
use crate::api::{AppEstado, ErroApi};

/// Uma lista de 20 mil clientes em CSV fica bem abaixo disso.
pub const MAX_ARQUIVO: usize = 10 * 1024 * 1024;

impl From<ErroCarteira> for ErroApi {
    fn from(e: ErroCarteira) -> Self {
        match e {
            ErroCarteira::Invalido(m) => ErroApi::requisicao(m),
            ErroCarteira::Mudou(m) => ErroApi { status: StatusCode::CONFLICT, mensagem: m },
            ErroCarteira::NaoEncontrado(m) => ErroApi::nao_encontrado(m),
            ErroCarteira::Banco(b) => b.into(),
        }
    }
}

struct Envio {
    nome: String,
    bytes: Vec<u8>,
    pedido: Pedido,
    esperado: Esperado,
}

async fn ler_envio(mut multipart: Multipart) -> Result<Envio, ErroApi> {
    let mut arquivo = None;
    let mut pedido = Pedido::default();
    let mut esperado = Esperado::default();
    let invalido = |err: String| ErroApi::requisicao(format!("envio inválido: {err}"));
    while let Some(campo) = multipart.next_field().await.map_err(|e| invalido(e.to_string()))? {
        match campo.name() {
            Some("arquivo") => {
                let nome = campo.file_name().unwrap_or("carteira.csv").to_string();
                let bytes = campo.bytes().await.map_err(|e| invalido(e.to_string()))?;
                arquivo = Some((nome, bytes.to_vec()));
            }
            Some("pedido") => {
                let t = campo.text().await.map_err(|e| invalido(e.to_string()))?;
                pedido = serde_json::from_str(&t).map_err(|e| invalido(format!("pedido: {e}")))?;
            }
            Some("esperado") => {
                let t = campo.text().await.map_err(|e| invalido(e.to_string()))?;
                esperado = serde_json::from_str(&t).map_err(|e| invalido(format!("esperado: {e}")))?;
            }
            _ => {}
        }
    }
    let (nome, bytes) = arquivo.ok_or_else(|| ErroApi::requisicao("envie o arquivo no campo 'arquivo'"))?;
    if bytes.is_empty() {
        return Err(ErroApi::requisicao("arquivo vazio"));
    }
    Ok(Envio { nome, bytes, pedido, esperado })
}

/// `POST /api/carteira/importar/previa` (multipart `arquivo` e, opcional, `pedido` em JSON com o
/// mapeamento e a escolha para quem já existe). Nada é gravado.
pub async fn rota_previa(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, multipart: Multipart) -> Result<Json<carteira::Previa>, ErroApi> {
    let envio = ler_envio(multipart).await?;
    let arq = carteira::abrir(&envio.nome, &envio.bytes)?;
    Ok(Json(carteira::previa(&e.pool, u.escritorio_id, &arq, &envio.pedido).await?))
}

/// `POST /api/carteira/importar` (o mesmo envio da prévia e `esperado` = quantos novos e quantos
/// para atualizar a prévia mostrou). Uma transação só; 409 se a carteira mudou desde a prévia.
pub async fn rota_importar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, multipart: Multipart) -> Result<Response, ErroApi> {
    let envio = ler_envio(multipart).await?;
    let arq = carteira::abrir(&envio.nome, &envio.bytes)?;
    let r = carteira::importar(&e.pool, u.escritorio_id, Some(u.id), &arq, &envio.pedido, envio.esperado).await?;
    let detalhe = format!("importação {} da carteira ({}): {} novos, {} atualizados", r.importacao_id, envio.nome, r.criados, r.atualizados);
    let mut resp = (StatusCode::CREATED, Json(r)).into_response();
    resp.extensions_mut().insert(DetalheAuditoria(detalhe));
    Ok(resp)
}

/// `GET /api/carteira/importacoes`: as últimas importações do escritório.
pub async fn rota_listar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Vec<carteira::ImportacaoResumida>>, ErroApi> {
    Ok(Json(carteira::listar(&e.pool, u.escritorio_id).await?))
}

/// `POST /api/carteira/importacoes/:id/desfazer`.
pub async fn rota_desfazer(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<Response, ErroApi> {
    let d = carteira::desfazer(&e.pool, u.escritorio_id, id).await?;
    let detalhe = format!("desfez a importação {id} da carteira: {} apagados, {} restaurados, {} mantidos", d.apagados, d.restaurados, d.mantidos.len());
    let mut resp = Json(d).into_response();
    resp.extensions_mut().insert(DetalheAuditoria(detalhe));
    Ok(resp)
}

/// `GET /api/carteira/cadastro-pendente`: clientes com cadastro a completar e o que falta.
pub async fn rota_pendencias(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Vec<carteira::PendenciaCliente>>, ErroApi> {
    Ok(Json(carteira::pendencias(&e.pool, u.escritorio_id).await?))
}
