//! Rotas do calendário de obrigações e das guias (demanda L2). Ver `dados::obrigacoes`.

use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::header;
use axum::response::Response;
use axum::{Extension, Json};
use chrono::Local;
use dados::obrigacoes::{self as ob, ErroObrigacao};
use dados::pedidos::Anexo;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::acesso::{self, Usuario};
use crate::api::{AppEstado, ErroApi, exigir_cliente};

impl From<ErroObrigacao> for ErroApi {
    fn from(e: ErroObrigacao) -> Self {
        match e {
            ErroObrigacao::Invalido(m) => ErroApi::requisicao(m),
            ErroObrigacao::NaoEncontrado(m) => ErroApi::nao_encontrado(m),
            ErroObrigacao::Banco(b) => b.into(),
        }
    }
}

#[derive(Deserialize)]
pub struct FiltroMes {
    pub mes: Option<String>,
}

/// GET /api/obrigacoes?mes=AAAA-MM: o mês de vencimento da carteira visível (padrão: o mês de hoje).
pub async fn rota_painel(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(f): Query<FiltroMes>) -> Result<Json<ob::Painel>, ErroApi> {
    let hoje = Local::now().date_naive();
    let mes = f.mes.filter(|m| !m.is_empty()).unwrap_or_else(|| hoje.format("%Y-%m").to_string());
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    Ok(Json(ob::painel(&e.pool, u.escritorio_id, &ids, &mes, hoje, &crate::contas::app_url()).await?))
}

#[derive(Deserialize)]
pub struct NovoPerfil {
    pub tem_folha: bool,
    pub tem_parcelamento: bool,
}

/// PUT /api/clientes/{id}/obrigacoes/perfil `{tem_folha, tem_parcelamento}`
pub async fn rota_perfil(State(e): State<AppEstado>, Path(id): Path<i64>, Json(p): Json<NovoPerfil>) -> Result<Json<Value>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    ob::definir_perfil(&e.pool, id, p.tem_folha, p.tem_parcelamento).await?;
    Ok(Json(json!({"tem_folha": p.tem_folha, "tem_parcelamento": p.tem_parcelamento})))
}

#[derive(Deserialize)]
pub struct NovoResponsavel {
    pub chave: String,
    pub competencia: String,
    pub vencimento: String,
    pub responsavel_id: Option<i64>,
}

/// PUT /api/clientes/{id}/obrigacoes/responsavel
pub async fn rota_responsavel(State(e): State<AppEstado>, Path(id): Path<i64>, Json(r): Json<NovoResponsavel>) -> Result<Json<Value>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    ob::definir_responsavel(&e.pool, id, &r.chave, &r.competencia, &r.vencimento, r.responsavel_id).await?;
    Ok(Json(json!({"ok": true})))
}

/// POST /api/clientes/{id}/guias (multipart: chave, competencia, vencimento, vencimento_guia?, valor?, arquivo)
pub async fn rota_enviar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, mut multipart: Multipart) -> Result<Json<Value>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let (mut chave, mut comp, mut venc, mut venc_guia, mut valor, mut arquivo) = (String::new(), String::new(), String::new(), String::new(), String::new(), None::<Anexo>);
    while let Some(campo) = multipart.next_field().await.map_err(|err| ErroApi::requisicao(format!("envio inválido: {err}")))? {
        match campo.name().unwrap_or("") {
            "chave" => chave = campo.text().await.unwrap_or_default(),
            "competencia" => comp = campo.text().await.unwrap_or_default(),
            "vencimento" => venc = campo.text().await.unwrap_or_default(),
            "vencimento_guia" => venc_guia = campo.text().await.unwrap_or_default(),
            "valor" => valor = campo.text().await.unwrap_or_default(),
            "arquivo" => {
                let nome = campo.file_name().unwrap_or("guia.pdf").to_string();
                let bytes = campo.bytes().await.map_err(|_| ErroApi::requisicao("não foi possível ler o arquivo"))?;
                if !bytes.is_empty() {
                    arquivo = Some(Anexo { nome, tipo: "application/pdf".into(), bytes: bytes.to_vec() });
                }
            }
            _ => {}
        }
    }
    let arquivo = arquivo.ok_or_else(|| ErroApi::requisicao("anexe o PDF da guia"))?;
    let nova = ob::NovaGuia {
        chave: chave.trim(),
        competencia: comp.trim(),
        vencimento: venc.trim(),
        vencimento_guia: Some(venc_guia.as_str()),
        valor_centavos: ob::ler_valor(&valor)?,
        arquivo,
        por: &u.nome,
    };
    let guia = ob::enviar(&e.pool, id, nova).await?;
    Ok(Json(json!({"guia_id": guia})))
}

#[derive(Deserialize)]
pub struct Paga {
    pub paga: bool,
}

/// POST /api/clientes/{id}/guias/{guia}/paga `{paga}`
pub async fn rota_paga(State(e): State<AppEstado>, Path((id, guia)): Path<(i64, i64)>, Json(p): Json<Paga>) -> Result<Json<Value>, ErroApi> {
    ob::marcar_paga(&e.pool, id, guia, p.paga).await?;
    Ok(Json(json!({"paga": p.paga})))
}

/// GET /api/clientes/{id}/guias: as guias enviadas (portal do cliente).
pub async fn rota_do_cliente(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<Json<Vec<ob::GuiaPortal>>, ErroApi> {
    Ok(Json(ob::do_cliente(&e.pool, id).await?))
}

/// GET /api/clientes/{id}/guias/{guia}/arquivo: o PDF. Aberto pelo cliente, registra "aberta em".
pub async fn rota_arquivo(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path((id, guia)): Path<(i64, i64)>) -> Result<Response, ErroApi> {
    let a = ob::abrir(&e.pool, id, guia, u.e_cliente()).await?.ok_or_else(|| ErroApi::nao_encontrado("guia não encontrada"))?;
    let nome: String = a.nome.chars().map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '_' }).collect();
    let mut r = Response::new(Body::from(a.bytes));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, "application/pdf".parse().expect("valor fixo"));
    if let Ok(v) = format!("inline; filename=\"{nome}\"").parse() {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().expect("valor fixo"));
    Ok(r)
}
