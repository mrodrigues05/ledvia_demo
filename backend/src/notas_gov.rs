//! Rotas de "Notas direto do governo" (demanda L1). A regra mora em `dados::notas_gov`.
//!
//! Só a equipe do escritório usa (o papel cliente cai na recusa geral de `acesso::permitido`).
//! O certificado entra por aqui e nunca sai: a resposta traz titular, CNPJ e validade.

use std::sync::{Arc, OnceLock};

use axum::extract::{Multipart, Path, State};
use axum::{Extension, Json};
use dados::notas_gov::{self, ErroNotasGov, Quem, Transporte};

use crate::AppEstado;
use crate::acesso::{DetalheAuditoria, Usuario};
use crate::api::{ErroApi, exigir_cliente};

impl From<ErroNotasGov> for ErroApi {
    fn from(e: ErroNotasGov) -> Self {
        match e {
            ErroNotasGov::Invalido(m) => ErroApi::requisicao(m),
            ErroNotasGov::Banco(b) => b.into(),
        }
    }
}

static TRANSPORTE: OnceLock<Arc<dyn Transporte>> = OnceLock::new();

/// Troca a conversa com o governo (testes com respostas gravadas). Vale para o processo todo.
pub fn usar_transporte(t: Arc<dyn Transporte>) {
    let _ = TRANSPORTE.set(t);
}

fn transporte() -> Arc<dyn Transporte> {
    TRANSPORTE.get_or_init(|| Arc::new(notas_gov::TransporteHttp::do_ambiente())).clone()
}

fn hoje() -> chrono::NaiveDate {
    dados::agenda::agora().date()
}

pub async fn rota_estado(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<Json<notas_gov::Estado>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(notas_gov::estado(&e.pool, id, hoje()).await?))
}

/// Multipart: `arquivo` (.pfx/.p12), `senha` e `uf`.
pub(crate) async fn rota_enviar_certificado(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    Extension(u): Extension<Usuario>,
    mut multipart: Multipart,
) -> Result<(Extension<DetalheAuditoria>, Json<notas_gov::InfoCertificado>), ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let (mut pfx, mut senha, mut uf) = (Vec::new(), String::new(), String::new());
    while let Some(campo) = multipart.next_field().await.map_err(|err| ErroApi::requisicao(format!("envio inválido: {err}")))? {
        match campo.name() {
            Some("arquivo") => pfx = campo.bytes().await.map_err(|_| ErroApi::requisicao("não consegui ler o arquivo do certificado"))?.to_vec(),
            Some("senha") => senha = campo.text().await.unwrap_or_default(),
            Some("uf") => uf = campo.text().await.unwrap_or_default(),
            _ => {}
        }
    }
    if pfx.is_empty() {
        return Err(ErroApi::requisicao("envie o arquivo .pfx do certificado A1"));
    }
    let envio = notas_gov::EnvioCertificado { pfx: &pfx, senha: &senha, uf: &uf, quem: &u.email };
    let info = notas_gov::salvar_certificado(&e.pool, &e.cofre, id, envio, hoje()).await?;
    let detalhe = format!("certificado A1 enviado: {} ({}), válido até {}", info.titular, info.documento, info.valido_ate);
    Ok((Extension(DetalheAuditoria(detalhe)), Json(info)))
}

pub(crate) async fn rota_remover_certificado(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<(Extension<DetalheAuditoria>, Json<serde_json::Value>), ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    if !notas_gov::remover_certificado(&e.pool, id).await? {
        return Err(ErroApi::nao_encontrado("este cliente não tem certificado guardado"));
    }
    Ok((Extension(DetalheAuditoria("certificado A1 removido".into())), Json(serde_json::json!({"removido": true}))))
}

/// "Buscar agora": NF-e e NFS-e. O que o governo não deixa agora (intervalo de 1 hora) volta
/// como resultado com erro, sem derrubar o outro serviço.
pub async fn rota_buscar(State(e): State<AppEstado>, Path(id): Path<i64>, Extension(u): Extension<Usuario>) -> Result<Json<Vec<notas_gov::ResultadoBusca>>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let t = transporte();
    let quem = Quem { usuario_id: Some(u.id), nome: u.email.clone() };
    let mut saida = Vec::new();
    for (s, _) in notas_gov::SERVICOS {
        match notas_gov::buscar(&e.pool, &e.cofre, t.as_ref(), id, s, &quem, dados::agenda::agora()).await {
            Ok(r) => saida.push(r),
            Err(ErroNotasGov::Invalido(m)) if saida.is_empty() && m.contains("envie o certificado") => return Err(ErroApi::requisicao(m)),
            Err(ErroNotasGov::Invalido(m)) => saida.push(notas_gov::ResultadoBusca {
                servico: s.into(),
                notas_novas: 0,
                resumos_novos: 0,
                documentos: 0,
                ingestao_id: None,
                erro: Some(m.clone()),
                mensagem: m,
            }),
            Err(err) => return Err(err.into()),
        }
    }
    Ok(Json(saida))
}

/// Chamado pelo agendador a cada minuto.
pub async fn executar_pendentes(e: &AppEstado) -> Result<usize, sqlx::Error> {
    let t = transporte();
    Ok(notas_gov::executar_pendentes(&e.pool, &e.cofre, t.as_ref(), dados::agenda::agora()).await?.len())
}
