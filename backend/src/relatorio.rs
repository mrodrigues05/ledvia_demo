//! Rota do relatório do fechamento em Excel. O arquivo é montado em `dados::relatorio`
//! com os mesmos números da tela. O cliente final só baixa mês revisado.

use axum::Extension;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::AppEstado;
use crate::acesso::Usuario;
use crate::api::{ErroApi, exigir_cliente};

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// Monta o relatório do mês com os mesmos números da tela. `pacote`: junta as abas do pacote de
/// revisão (Impostos, Conciliação, Ajustes...), que são do escritório e não do cliente final.
async fn montar(e: &AppEstado, u: &Usuario, id: i64, competencia: &str, pacote: bool) -> Result<dados::relatorio::Relatorio, ErroApi> {
    let cliente = exigir_cliente(&e.pool, id).await?;
    let f = crate::ia::fechamento::listar_filtrado(&e.pool, id, u.e_cliente())
        .await?
        .into_iter()
        .find(|f| f.competencia == competencia)
        .ok_or_else(|| ErroApi::nao_encontrado(if u.e_cliente() { "este mês ainda não foi revisado pelo seu contador" } else { "fechamento não encontrado; gere-o primeiro" }))?;
    if f.desatualizado {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: "os lançamentos ou as notas mudaram depois deste rascunho; gere o fechamento de novo antes de baixar".into() });
    }
    let base = dados::relatorio::base(&e.pool, id, competencia).await?.ok_or_else(|| ErroApi::requisicao("competência inválida; use AAAA-MM"))?;
    let ilegivel = |err: serde_json::Error| ErroApi::interno(format!("não consegui ler o fechamento gravado: {err}"));
    let revisado = (f.status == "revisado").then(|| (f.revisado_por.unwrap_or_default(), f.revisado_em.unwrap_or_default()));
    let marca = dados::marca::obter(&e.pool, u.escritorio_id).await?;
    let logo = dados::marca::logo(&e.pool, u.escritorio_id).await?.map(|(bytes, ..)| bytes);
    let pacote = if pacote && !u.e_cliente() {
        Some(dados::relatorio::carregar_pacote(&e.pool, id, competencia, dados::agenda::agora()).await.map_err(|err| ErroApi::interno(format!("falha ao montar o pacote: {err}")))?)
    } else {
        None
    };
    Ok(dados::relatorio::Relatorio {
        // nome e logo vêm do escritório do usuário, que é o dono do cliente (conferido em `acesso::autorizar`)
        escritorio: marca.nome,
        logo,
        cliente: cliente.nome,
        cnpj: cliente.cnpj,
        revisado,
        metricas: serde_json::from_value(f.metricas).map_err(ilegivel)?,
        explicacao: serde_json::from_value(f.explicacao).map_err(ilegivel)?,
        base,
        pacote,
    })
}

fn arquivo(tipo: &str, nome: &str, bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, tipo.to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{nome}\""))], bytes).into_response()
}

/// O caminho termina em `exportar`, então cada download fica na auditoria. O escritório recebe o
/// Excel completo (com as abas do pacote); o cliente final, as quatro abas do mês revisado.
pub async fn rota_exportar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path((id, competencia)): Path<(i64, String)>) -> Result<Response, ErroApi> {
    let r = montar(&e, &u, id, &competencia, true).await?;
    let nome = dados::relatorio::nome_arquivo(&r.cliente, &competencia, r.revisado.is_none());
    let bytes = tokio::task::spawn_blocking(move || r.xlsx())
        .await
        .map_err(|err| ErroApi::interno(format!("falha ao montar a planilha: {err}")))?
        .map_err(|err| ErroApi::interno(format!("falha ao montar a planilha: {err}")))?;
    Ok(arquivo(XLSX, &nome, bytes))
}

#[derive(serde::Deserialize, Default)]
pub struct Formato {
    /// zip (padrão: Excel e PDF juntos), xlsx ou pdf.
    formato: Option<String>,
}

/// Pacote de revisão do contador: o Excel completo e o guia de leitura em PDF, juntos num .zip
/// ou separados. Só para o escritório (o acesso de cliente é recusado em `acesso::permitido`).
pub async fn rota_pacote(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path((id, competencia)): Path<(i64, String)>,
    axum::extract::Query(q): axum::extract::Query<Formato>,
) -> Result<Response, ErroApi> {
    let formato = q.formato.unwrap_or_else(|| "zip".into());
    if !matches!(formato.as_str(), "zip" | "xlsx" | "pdf") {
        return Err(ErroApi::requisicao("formato deve ser zip, xlsx ou pdf"));
    }
    let r = montar(&e, &u, id, &competencia, true).await?;
    let previa = r.revisado.is_none();
    let falha = |err: String| ErroApi::interno(format!("falha ao montar o pacote: {err}"));
    let (tipo, nome, bytes) = tokio::task::spawn_blocking(move || -> Result<(&'static str, String, Vec<u8>), String> {
        Ok(match formato.as_str() {
            "xlsx" => (XLSX, dados::relatorio::nome_arquivo(&r.cliente, &competencia, previa), r.xlsx().map_err(|e| e.to_string())?),
            "pdf" => ("application/pdf", dados::relatorio::nome_do_pacote(&r.cliente, &competencia, previa, "pdf"), r.guia_pdf()),
            _ => ("application/zip", dados::relatorio::nome_do_pacote(&r.cliente, &competencia, previa, "zip"), r.zip().map_err(|e| e.to_string())?),
        })
    })
    .await
    .map_err(|err| falha(err.to_string()))?
    .map_err(falha)?;
    Ok(arquivo(tipo, &nome, bytes))
}
