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

/// O caminho termina em `exportar`, então cada download fica na auditoria.
pub async fn rota_exportar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path((id, competencia)): Path<(i64, String)>) -> Result<Response, ErroApi> {
    let cliente = exigir_cliente(&e.pool, id).await?;
    let f = crate::ia::fechamento::listar_filtrado(&e.pool, id, u.e_cliente())
        .await?
        .into_iter()
        .find(|f| f.competencia == competencia)
        .ok_or_else(|| ErroApi::nao_encontrado(if u.e_cliente() { "este mês ainda não foi revisado pelo seu contador" } else { "fechamento não encontrado; gere-o primeiro" }))?;
    if f.desatualizado {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: "os lançamentos ou as notas mudaram depois deste rascunho; gere o fechamento de novo antes de baixar".into() });
    }
    let base = dados::relatorio::base(&e.pool, id, &competencia).await?.ok_or_else(|| ErroApi::requisicao("competência inválida; use AAAA-MM"))?;
    let ilegivel = |err: serde_json::Error| ErroApi::interno(format!("não consegui ler o fechamento gravado: {err}"));
    let revisado = (f.status == "revisado").then(|| (f.revisado_por.unwrap_or_default(), f.revisado_em.unwrap_or_default()));
    let nome = dados::relatorio::nome_arquivo(&cliente.nome, &competencia, revisado.is_none());
    let marca = dados::marca::obter(&e.pool, u.escritorio_id).await?;
    let logo = dados::marca::logo(&e.pool, u.escritorio_id).await?.map(|(bytes, ..)| bytes);
    let relatorio = dados::relatorio::Relatorio {
        // nome e logo vêm do escritório do usuário, que é o dono do cliente (conferido em `acesso::autorizar`)
        escritorio: marca.nome,
        logo,
        cliente: cliente.nome,
        cnpj: cliente.cnpj,
        revisado,
        metricas: serde_json::from_value(f.metricas).map_err(ilegivel)?,
        explicacao: serde_json::from_value(f.explicacao).map_err(ilegivel)?,
        base,
    };
    let bytes = tokio::task::spawn_blocking(move || relatorio.xlsx())
        .await
        .map_err(|err| ErroApi::interno(format!("falha ao montar a planilha: {err}")))?
        .map_err(|err| ErroApi::interno(format!("falha ao montar a planilha: {err}")))?;
    Ok(([(header::CONTENT_TYPE, XLSX.to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{nome}\""))], bytes).into_response())
}
