//! Resumo da folha (demanda L7): ler o arquivo do sistema de folha, conferir e lançar a folha do
//! mês. As contas são do motor (`motor::resumo_folha`); a gravação, do pipeline (`dados::folha`).

use axum::extract::{Multipart, Path, State};
use axum::{Extension, Json};
use dados::folha::{self, ErroFolha, FolhaImportada, Lancada, Previa};
use motor::resumo_folha::Mapeamento;
use serde::Deserialize;

use crate::acesso::{DetalheAuditoria, Usuario};
use crate::api::{AppEstado, ErroApi};

impl From<ErroFolha> for ErroApi {
    fn from(e: ErroFolha) -> Self {
        match e {
            ErroFolha::Invalido(m) => ErroApi::requisicao(m),
            ErroFolha::NaoEncontrado(m) => ErroApi::nao_encontrado(m),
            ErroFolha::Banco(b) => b.into(),
            ErroFolha::Armazem(a) => a.into(),
            ErroFolha::Pipeline(p) => p.into(),
        }
    }
}

/// `GET /api/clientes/{id}/folha`: as folhas já lançadas, da mais nova para a mais antiga.
pub(crate) async fn rota_listar(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<Json<Vec<FolhaImportada>>, ErroApi> {
    crate::api::exigir_cliente(&e.pool, id).await?;
    Ok(Json(folha::listar(&e.pool, id).await?))
}

/// `POST /api/clientes/{id}/folha/previa` (multipart: `arquivo`, `competencia`): nada entra na base.
pub(crate) async fn rota_previa(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, mut multipart: Multipart) -> Result<Json<Previa>, ErroApi> {
    crate::api::exigir_cliente(&e.pool, id).await?;
    let (mut arquivo, mut competencia) = (None, None);
    while let Some(campo) = multipart.next_field().await.map_err(|err| ErroApi::requisicao(format!("multipart inválido: {err}")))? {
        match campo.name() {
            Some("arquivo") => {
                let nome = campo.file_name().unwrap_or("folha.csv").to_string();
                let bytes = campo.bytes().await.map_err(|err| ErroApi::requisicao(format!("falha ao ler o arquivo: {err}")))?;
                arquivo = Some((nome, bytes.to_vec()));
            }
            Some("competencia") => competencia = campo.text().await.ok().map(|t| t.trim().to_string()),
            _ => {}
        }
    }
    let (nome, bytes) = arquivo.ok_or_else(|| ErroApi::requisicao("envie o resumo da folha no campo 'arquivo'"))?;
    let competencia = competencia.ok_or_else(|| ErroApi::requisicao("informe a competência (AAAA-MM)"))?;
    Ok(Json(folha::ler(&e.pool, &e.armazem, u.escritorio_id, id, &competencia, &nome, &bytes, None, &u.email).await?))
}

#[derive(Deserialize)]
pub struct Pedido {
    arquivo_id: i64,
    competencia: String,
    /// Colunas escolhidas pelo escritório; sem elas, vale a estrutura lembrada ou a das regras.
    #[serde(default)]
    mapeamento: Option<Mapeamento>,
}

/// `POST /api/clientes/{id}/folha/reler`: outra competência ou outra coluna, do arquivo guardado.
pub(crate) async fn rota_reler(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(p): Json<Pedido>) -> Result<Json<Previa>, ErroApi> {
    crate::api::exigir_cliente(&e.pool, id).await?;
    Ok(Json(folha::reler(&e.pool, &e.armazem, u.escritorio_id, id, &p.competencia, p.arquivo_id, p.mapeamento).await?))
}

/// `POST /api/clientes/{id}/folha/lancar`: refaz as contas do arquivo guardado e lança.
pub(crate) async fn rota_lancar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(p): Json<Pedido>) -> Result<(Extension<DetalheAuditoria>, Json<Lancada>), ErroApi> {
    crate::api::exigir_cliente(&e.pool, id).await?;
    let l = folha::lancar(&e.pool, &e.cofre, &e.armazem, u.escritorio_id, id, &p.competencia, p.arquivo_id, p.mapeamento, &u.email).await?;
    let t = &l.folha.totais;
    let detalhe = format!(
        "folha de {} lançada de {}: {} títulos, proventos {}, INSS da empresa {}, FGTS {}",
        motor::simples::mes_br(&p.competencia),
        l.folha.nome,
        l.folha.titulos.len(),
        motor::resumo_folha::brl_c(t.proventos),
        motor::resumo_folha::brl_c(t.inss_empresa),
        motor::resumo_folha::brl_c(t.fgts)
    );
    Ok((Extension(DetalheAuditoria(detalhe)), Json(l)))
}
