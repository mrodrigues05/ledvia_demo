//! Pedidos de pendência pelo WhatsApp: número da empresa, link de resposta sem
//! login (item a item, com foto do comprovante), lembretes e o webhook da
//! Cloud API da Meta para receber as respostas.
//!
//! Variáveis do webhook: `WHATSAPP_VERIFY_TOKEN` (verificação do endereço) e
//! `WHATSAPP_APP_SECRET` (assinatura de cada entrega). As de envio estão em
//! `dados::whatsapp`.

use axum::Extension;
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppEstado;
use crate::acesso::Usuario;
use crate::api::ErroApi;
use dados::pedidos::{self, Anexo, Envio};
use dados::whatsapp::EnviadorWhatsapp;

/// Endereço público e se a API do WhatsApp está configurada.
pub fn envio() -> Envio {
    Envio { app_url: crate::contas::app_url(), whatsapp_api: EnviadorWhatsapp::do_ambiente().is_some() }
}

fn var(n: &str) -> Option<String> {
    std::env::var(n).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

async fn exigir_cliente(e: &AppEstado, id: i64) -> Result<(), ErroApi> {
    dados::pipeline::obter_cliente(&e.pool, id).await?.map(|_| ()).ok_or_else(|| ErroApi::nao_encontrado("cliente não encontrado"))
}

/// GET /api/clientes/{id}/whatsapp
pub async fn rota_obter(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<Json<Value>, ErroApi> {
    exigir_cliente(&e, id).await?;
    let numero = pedidos::whatsapp_do_cliente(&e.pool, id).await?;
    Ok(Json(json!({"whatsapp": numero, "api_configurada": envio().whatsapp_api})))
}

#[derive(Deserialize)]
pub struct NovoNumero {
    pub whatsapp: Option<String>,
}

/// PUT /api/clientes/{id}/whatsapp `{whatsapp}` (vazio ou nulo apaga)
pub async fn rota_definir(State(e): State<AppEstado>, Path(id): Path<i64>, Json(n): Json<NovoNumero>) -> Result<Json<Value>, ErroApi> {
    exigir_cliente(&e, id).await?;
    let numero = pedidos::definir_whatsapp(&e.pool, id, n.whatsapp.as_deref()).await?;
    Ok(Json(json!({"whatsapp": numero, "api_configurada": envio().whatsapp_api})))
}

/// POST /api/clientes/{id}/pedidos/{pedido}/lembrar
pub async fn rota_lembrar(State(e): State<AppEstado>, Path((id, pedido)): Path<(i64, i64)>) -> Result<Json<pedidos::Lembrete>, ErroApi> {
    exigir_cliente(&e, id).await?;
    Ok(Json(pedidos::lembrar(&e.pool, &e.cofre, id, pedido, &envio()).await?))
}

fn arquivo(a: Anexo) -> Response {
    let nome: String = a.nome.chars().map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '_' }).collect();
    let mut r = Response::new(Body::from(a.bytes));
    let h = r.headers_mut();
    if let Ok(v) = a.tipo.parse() {
        h.insert(header::CONTENT_TYPE, v);
    }
    if let Ok(v) = format!("attachment; filename=\"{nome}\"").parse() {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().expect("valor fixo"));
    r
}

/// GET /api/clientes/{id}/pedidos/{pedido}/respostas/{resposta}/anexo
pub async fn rota_anexo(
    State(e): State<AppEstado>,
    Extension(_u): Extension<Usuario>,
    Path((id, pedido, resposta)): Path<(i64, i64, i64)>,
) -> Result<Response, ErroApi> {
    let a = pedidos::anexo(&e.pool, id, pedido, resposta).await?.ok_or_else(|| ErroApi::nao_encontrado("anexo não encontrado"))?;
    Ok(arquivo(a))
}

// ---------- link de resposta (público, sem login) ----------

fn token_valido(t: &str) -> bool {
    t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit())
}

async fn pedido_do_link(e: &AppEstado, token: &str) -> Result<pedidos::PedidoPublico, ErroApi> {
    if !token_valido(token) {
        return Err(ErroApi::nao_encontrado("link inválido"));
    }
    pedidos::por_link(&e.pool, token).await?.ok_or_else(|| ErroApi::nao_encontrado("este link expirou ou o pedido já foi encerrado; fale com o escritório"))
}

/// GET /api/publico/pedidos/{token}
pub async fn rota_publico(State(e): State<AppEstado>, Path(token): Path<String>) -> Result<Json<pedidos::PedidoPublico>, ErroApi> {
    Ok(Json(pedido_do_link(&e, &token).await?))
}

/// POST /api/publico/pedidos/{token}/respostas (multipart: tipo, ref_id, texto, arquivo?)
pub async fn rota_publico_responder(
    State(e): State<AppEstado>,
    Path(token): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<pedidos::PedidoPublico>, ErroApi> {
    let p = pedido_do_link(&e, &token).await?;
    // itens iguais (a mesma tarifa todo mês) vêm juntos: vários `ref_id`, uma resposta
    let (mut tipo, mut refs, mut texto, mut anexo) = (None::<String>, Vec::<i64>::new(), String::new(), None::<Anexo>);
    while let Some(campo) = multipart.next_field().await.map_err(|err| ErroApi::requisicao(format!("envio inválido: {err}")))? {
        match campo.name().unwrap_or("") {
            "tipo" => tipo = Some(campo.text().await.unwrap_or_default()),
            "ref_id" => {
                if let Some(r) = campo.text().await.ok().and_then(|t| t.trim().parse().ok()) {
                    refs.push(r);
                }
            }
            "texto" => texto = campo.text().await.unwrap_or_default(),
            "arquivo" => {
                let nome = campo.file_name().unwrap_or("comprovante").to_string();
                let tipo_arq = campo.content_type().unwrap_or("application/octet-stream").to_string();
                let bytes = campo.bytes().await.map_err(|_| ErroApi::requisicao("não foi possível ler o arquivo"))?;
                if !bytes.is_empty() {
                    anexo = Some(Anexo { nome, tipo: tipo_arq, bytes: bytes.to_vec() });
                }
            }
            _ => {}
        }
    }
    let Some(tipo) = tipo.filter(|_| !refs.is_empty() && refs.len() <= 40) else { return Err(ErroApi::requisicao("informe o item")) };
    // confere todos antes de gravar; o comprovante fica no primeiro, o texto vale para todos
    if refs.iter().any(|r| !p.itens.iter().any(|i| i.tipo == tipo && i.ref_id == *r)) {
        return Err(ErroApi::requisicao("item não faz parte deste pedido"));
    }
    for (n, r) in refs.into_iter().enumerate() {
        let t = if n > 0 && texto.trim().is_empty() { "Mesmo comprovante do primeiro item do grupo" } else { texto.as_str() };
        pedidos::responder_item(&e.pool, p.id, Some((&tipo, r)), t, anexo.take(), "link", None).await?;
    }
    Ok(Json(pedido_do_link(&e, &token).await?))
}

// ---------- webhook da Cloud API ----------

#[derive(Deserialize)]
pub struct Verificacao {
    #[serde(rename = "hub.mode")]
    pub modo: Option<String>,
    #[serde(rename = "hub.verify_token")]
    pub token: Option<String>,
    #[serde(rename = "hub.challenge")]
    pub desafio: Option<String>,
}

/// GET /api/publico/whatsapp — a Meta confirma o endereço do webhook.
pub async fn rota_verificar(Query(v): Query<Verificacao>) -> Response {
    match (var("WHATSAPP_VERIFY_TOKEN"), v.modo.as_deref(), v.token, v.desafio) {
        (Some(esperado), Some("subscribe"), Some(t), Some(d)) if t == esperado => d.into_response(),
        _ => StatusCode::FORBIDDEN.into_response(),
    }
}

/// POST /api/publico/whatsapp — mensagens recebidas. Confere a assinatura, responde
/// 200 na hora e processa em segundo plano (baixar foto pode demorar).
pub async fn rota_webhook(State(e): State<AppEstado>, cab: HeaderMap, corpo: Bytes) -> Response {
    let Some(segredo) = var("WHATSAPP_APP_SECRET") else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"erro": "WhatsApp não configurado"}))).into_response();
    };
    let assinatura = cab.get("x-hub-signature-256").and_then(|v| v.to_str().ok());
    if !dados::whatsapp::assinatura_valida(&segredo, &corpo, assinatura) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(v) = serde_json::from_slice::<Value>(&corpo) else { return StatusCode::BAD_REQUEST.into_response() };
    let mensagens = dados::whatsapp::mensagens_do_webhook(&v);
    if !mensagens.is_empty() {
        tokio::spawn(async move {
            for m in mensagens {
                if let Err(err) = processar(&e, m).await {
                    tracing::error!("whatsapp: {err}");
                }
            }
        });
    }
    StatusCode::OK.into_response()
}

/// Uma mensagem recebida: grava no pedido aberto do número e confirma o recebimento.
pub async fn processar(e: &AppEstado, m: dados::whatsapp::Recebida) -> Result<(), String> {
    let enviador = EnviadorWhatsapp::do_ambiente();
    let anexo = match (&m.midia, &enviador) {
        (Some((media, nome)), Some(env)) => match env.baixar_midia(media).await {
            Ok((tipo, bytes)) => Some(Anexo { nome: nome.clone().unwrap_or_else(|| format!("whatsapp-{media}")), tipo, bytes }),
            Err(err) => {
                tracing::warn!("whatsapp: anexo não baixado: {err}");
                None
            }
        },
        _ => None,
    };
    let texto = if m.midia.is_some() && anexo.is_none() && m.texto.is_empty() { "(enviou um arquivo que não foi possível baixar)".to_string() } else { m.texto.clone() };
    let anexo = anexo.filter(|a| pedidos::tipo_anexo_aceito(&a.tipo));
    let Some((pedido, cliente)) = pedidos::receber_whatsapp(&e.pool, &m.de, &texto, anexo, &m.id).await.map_err(|err| err.to_string())? else {
        return Ok(()); // número sem pedido aberto: não guarda nada
    };
    let Some(env) = enviador else { return Ok(()) };
    // confirmação com o que ainda falta (texto livre: a janela de 24 h acabou de abrir)
    let det = pedidos::obter(&e.pool, cliente, pedido).await.map_err(|err| err.to_string())?;
    let mut lista = pedidos::detalhar(&e.pool, &e.cofre, cliente, vec![det], true, &crate::contas::app_url()).await.map_err(|err| err.to_string())?;
    let d = lista.pop().ok_or("pedido sumiu")?;
    let texto = pedidos::mensagem_recebido(&d.valor, d.link.as_deref().unwrap_or(""));
    env.enviar_texto(&m.de, &texto).await
}
