//! Chaves de acesso pessoais: a credencial do servidor MCP (`/mcp`).
//! A chave aparece uma vez, na criação; o banco guarda só o hash (SHA-256).
//! Cada chave age como o próprio usuário, com o escopo dele.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::AppEstado;
use crate::acesso::{self, Usuario};
use crate::api::ErroApi;

/// Prefixo das chaves (facilita reconhecer uma chave vazada).
pub const PREFIXO: &str = "ldv_";
const MAX_ATIVAS: i64 = 10;
const MAX_NOME: usize = 60;
/// Validade de uma chave, contada da criação. Vencida, deixa de valer; basta criar outra.
pub const VALIDADE_DIAS: i64 = 90;

/// Condição SQL (tabela `t` = `tokens_api`) de chave ainda dentro da validade.
pub fn sql_vigente() -> String {
    format!("t.revogado_em IS NULL AND t.criado_em > datetime('now', '-{VALIDADE_DIAS} days')")
}

/// Colunas devolvidas na lista, com o fim da validade.
fn sql_colunas() -> String {
    format!("t.id, t.nome, t.prefixo, t.criado_em, t.ultimo_uso, datetime(t.criado_em, '+{VALIDADE_DIAS} days') AS expira_em")
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct TokenApi {
    pub id: i64,
    pub nome: String,
    /// Começo da chave, para reconhecer qual é qual (`ldv_1a2b…`).
    pub prefixo: String,
    pub criado_em: String,
    pub ultimo_uso: Option<String>,
    /// Até quando a chave vale (UTC).
    pub expira_em: String,
}

#[derive(Debug, Serialize)]
pub struct TokenCriado {
    #[serde(flatten)]
    pub token: TokenApi,
    /// A chave inteira: mostrada só agora.
    pub chave: String,
}

#[derive(Deserialize)]
pub struct NovoToken {
    pub nome: String,
}

/// Extrai a chave de um `Authorization: Bearer ldv_…` (formato conferido).
pub fn chave_do_cabecalho(valor: Option<&str>) -> Option<String> {
    let t = valor?.strip_prefix("Bearer ")?.trim();
    let resto = t.strip_prefix(PREFIXO)?;
    (resto.len() == 64 && resto.chars().all(|c| c.is_ascii_hexdigit())).then(|| t.to_string())
}

/// GET /api/tokens-api — as chaves ativas (não revogadas e na validade) do próprio usuário.
pub async fn rota_listar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Vec<TokenApi>>, ErroApi> {
    let lista = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM tokens_api t WHERE t.usuario_id = ? AND {} ORDER BY t.id DESC",
        sql_colunas(),
        sql_vigente()
    )))
    .bind(u.id)
    .fetch_all(&e.pool)
    .await?;
    Ok(Json(lista))
}

/// POST /api/tokens-api — cria uma chave (devolvida uma única vez).
pub async fn rota_criar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(n): Json<NovoToken>) -> Result<Json<TokenCriado>, ErroApi> {
    let nome = n.nome.trim();
    if nome.is_empty() || nome.chars().count() > MAX_NOME {
        return Err(ErroApi::requisicao(format!("dê um nome à chave (até {MAX_NOME} caracteres), por exemplo \"Claude Code do notebook\"")));
    }
    let ativas: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM tokens_api t WHERE t.usuario_id = ? AND {}", sql_vigente())))
        .bind(u.id)
        .fetch_one(&e.pool)
        .await?;
    if ativas >= MAX_ATIVAS {
        return Err(ErroApi::requisicao(format!("limite de {MAX_ATIVAS} chaves ativas; revogue uma que não usa mais")));
    }
    let chave = format!("{PREFIXO}{}", acesso::novo_token());
    let prefixo: String = chave.chars().take(PREFIXO.len() + 6).collect();
    let id: i64 = sqlx::query_scalar("INSERT INTO tokens_api (usuario_id, nome, token_hash, prefixo) VALUES (?, ?, ?, ?) RETURNING id")
        .bind(u.id)
        .bind(nome)
        .bind(acesso::hash_token(&chave))
        .bind(&prefixo)
        .fetch_one(&e.pool)
        .await?;
    let token = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {} FROM tokens_api t WHERE t.id = ?", sql_colunas())))
        .bind(id)
        .fetch_one(&e.pool)
        .await?;
    Ok(Json(TokenCriado { token, chave }))
}

/// Revoga todas as chaves de um usuário (troca de senha, segundo fator zerado, acesso desativado).
pub async fn revogar_todas<'e, E: sqlx::SqliteExecutor<'e>>(executor: E, usuario_id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE tokens_api SET revogado_em = datetime('now') WHERE usuario_id = ? AND revogado_em IS NULL")
        .bind(usuario_id)
        .execute(executor)
        .await?;
    Ok(())
}

/// DELETE /api/tokens-api/{id} — revoga na hora (só as próprias chaves).
pub async fn rota_revogar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<StatusCode, ErroApi> {
    let r = sqlx::query("UPDATE tokens_api SET revogado_em = datetime('now') WHERE id = ? AND usuario_id = ? AND revogado_em IS NULL")
        .bind(id)
        .bind(u.id)
        .execute(&e.pool)
        .await?;
    if r.rows_affected() == 0 {
        return Err(ErroApi::nao_encontrado("chave não encontrada"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_aceita_chave_no_formato() {
        let boa = format!("ldv_{}", "a1".repeat(32));
        assert_eq!(chave_do_cabecalho(Some(&format!("Bearer {boa}"))), Some(boa.clone()));
        assert_eq!(chave_do_cabecalho(Some(&format!("Bearer {}", "a1".repeat(32)))), None, "token de sessão não serve");
        assert_eq!(chave_do_cabecalho(Some("Bearer ldv_curta")), None);
        assert_eq!(chave_do_cabecalho(Some(&boa)), None, "sem Bearer");
        assert_eq!(chave_do_cabecalho(None), None);
    }
}
