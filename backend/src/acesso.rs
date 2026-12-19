//! Acesso: login, sessões, papéis, escopo por escritório e auditoria.
//!
//! Regra geral: tudo em `/api` exige sessão, menos saúde, catálogo de
//! fórmulas, login e configuração inicial. A autorização por cliente fica
//! num lugar só ([`autorizar`]), pela rota: qualquer rota com `{id}` de
//! cliente ou de fonte é conferida antes do handler rodar.
//!
//! Papéis:
//! - `socio`: tudo no próprio escritório, inclusive equipe, auditoria, exportação e exclusão de dados (LGPD);
//! - `analista`: tudo no próprio escritório, menos equipe, auditoria, exportação e exclusão;
//! - `cliente`: só a própria empresa — painel, FP&A, fechamentos prontos, chat, envio de arquivos e orçamento.

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqlitePool;

use crate::api::{AppEstado, ErroApi};

const DURACAO_SESSAO_HORAS: i64 = 12;
const MAX_FALHAS: i64 = 5;
const BLOQUEIO_MINUTOS: i64 = 15;
const SENHA_MINIMA: usize = 10;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Usuario {
    pub id: i64,
    pub escritorio_id: i64,
    pub escritorio: String,
    pub nome: String,
    pub email: String,
    pub papel: String,
    pub cliente_id: Option<i64>,
}

impl Usuario {
    pub fn e_cliente(&self) -> bool {
        self.papel == "cliente"
    }
    pub fn e_socio(&self) -> bool {
        self.papel == "socio"
    }
}

// ---------- senhas e tokens ----------

pub fn hash_senha(senha: &str) -> Result<String, ErroApi> {
    let sal = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(senha.as_bytes(), &sal)
        .map(|h| h.to_string())
        .map_err(|e| ErroApi::interno(format!("falha ao proteger a senha: {e}")))
}

fn senha_confere(senha: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(senha.as_bytes(), &h).is_ok())
}

fn novo_token() -> String {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn hash_token(token: &str) -> String {
    dados::util::sha256_hex(token.as_bytes())
}

pub fn validar_senha(senha: &str) -> Result<(), ErroApi> {
    if senha.chars().count() < SENHA_MINIMA {
        return Err(ErroApi::requisicao(format!("a senha precisa ter pelo menos {SENHA_MINIMA} caracteres")));
    }
    Ok(())
}

fn validar_email(email: &str) -> Result<String, ErroApi> {
    let e = email.trim().to_lowercase();
    let ok = e.len() <= 254 && e.split_once('@').is_some_and(|(a, d)| !a.is_empty() && d.contains('.') && !d.starts_with('.'));
    if ok { Ok(e) } else { Err(ErroApi::requisicao("e-mail inválido")) }
}

// ---------- consultas ----------

const SELECT_USUARIO: &str = "SELECT u.id, u.escritorio_id, e.nome AS escritorio, u.nome, u.email, u.papel, u.cliente_id
                              FROM usuarios u JOIN escritorios e ON e.id = u.escritorio_id";

async fn usuario_da_sessao(pool: &SqlitePool, token: &str) -> Result<Option<Usuario>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT_USUARIO} JOIN sessoes s ON s.usuario_id = u.id
         WHERE s.token_hash = ? AND s.expira_em > datetime('now') AND u.ativo = 1"
    )))
    .bind(hash_token(token))
    .fetch_optional(pool)
    .await
}

pub async fn ha_usuarios(pool: &SqlitePool) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM usuarios").fetch_one(pool).await? > 0)
}

/// Ids dos clientes que o usuário pode ver.
pub async fn clientes_visiveis(pool: &SqlitePool, u: &Usuario) -> Result<Vec<i64>, sqlx::Error> {
    if let Some(c) = u.cliente_id {
        return Ok(vec![c]);
    }
    sqlx::query_scalar("SELECT id FROM clientes WHERE escritorio_id = ? ORDER BY id")
        .bind(u.escritorio_id)
        .fetch_all(pool)
        .await
}

async fn criar_sessao(pool: &SqlitePool, usuario_id: i64) -> Result<String, sqlx::Error> {
    let token = novo_token();
    sqlx::query("DELETE FROM sessoes WHERE expira_em <= datetime('now')").execute(pool).await?;
    sqlx::query("INSERT INTO sessoes (token_hash, usuario_id, expira_em) VALUES (?, ?, datetime('now', ?))")
        .bind(hash_token(&token))
        .bind(usuario_id)
        .bind(format!("+{DURACAO_SESSAO_HORAS} hours"))
        .execute(pool)
        .await?;
    Ok(token)
}

async fn obter_usuario(pool: &SqlitePool, id: i64) -> Result<Usuario, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT_USUARIO} WHERE u.id = ?"))).bind(id).fetch_one(pool).await
}

// ---------- autorização ----------

fn token_do_pedido(req: &Request) -> Option<String> {
    req.headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|t| t.trim().to_string())
        .filter(|t| t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit()))
}

fn rota_publica(metodo: &Method, caminho: &str) -> bool {
    !caminho.starts_with("/api/")
        || matches!(
            (metodo.as_str(), caminho),
            ("GET", "/api/saude") | ("GET", "/api/formulas") | ("POST", "/api/login") | ("POST", "/api/configuracao-inicial")
        )
}

/// Cliente da rota: `/api/clientes/{id}/...` ou `/api/fontes/{id}/...` (resolve a fonte).
async fn cliente_da_rota(pool: &SqlitePool, partes: &[&str]) -> Result<Option<Option<i64>>, sqlx::Error> {
    match partes {
        ["api", "clientes", id, ..] => Ok(Some(id.parse().ok())),
        ["api", "fontes", id, ..] if *id != "catalogo" => match id.parse::<i64>() {
            Ok(f) => Ok(Some(sqlx::query_scalar("SELECT cliente_id FROM fontes WHERE id = ?").bind(f).fetch_optional(pool).await?)),
            Err(_) => Ok(Some(None)),
        },
        _ => Ok(None),
    }
}

/// O que cada papel pode fazer, por rota. `Err` = mensagem de recusa.
fn permitido(u: &Usuario, metodo: &Method, partes: &[&str]) -> Result<(), &'static str> {
    let so_socio = "só o sócio do escritório pode fazer isso";
    let so_escritorio = "acesso de cliente não permite essa ação; fale com o seu escritório";
    match partes {
        ["api", "usuarios", ..] | ["api", "auditoria", ..] | ["api", "operacao"] if !u.e_socio() => Err(so_socio),
        ["api", "clientes", _, "exportar"] if !u.e_socio() => Err(so_socio),
        ["api", "clientes", _] if *metodo == Method::DELETE && !u.e_socio() => Err(so_socio),
        _ if !u.e_cliente() => Ok(()),
        // a partir daqui: papel cliente
        ["api", "clientes", _, "resumo" | "fpa" | "saude-fontes" | "ingestoes" | "fontes"] if *metodo == Method::GET => Ok(()),
        ["api", "clientes", _, "fechamentos"] if *metodo == Method::GET => Ok(()),
        ["api", "clientes", _, "orcamento"] if *metodo == Method::PUT => Ok(()),
        ["api", "clientes", _, "orcamento", "importar"] if *metodo == Method::POST => Ok(()),
        ["api", "clientes", _, "arquivos"] if *metodo == Method::POST => Ok(()),
        ["api", "clientes"] | ["api", "eu"] | ["api", "fontes", "catalogo"] if *metodo == Method::GET => Ok(()),
        ["api", "chat"] | ["api", "logout"] if *metodo == Method::POST => Ok(()),
        _ => Err(so_escritorio),
    }
}

fn recusa(status: StatusCode, mensagem: &str) -> Response {
    (status, Json(json!({"erro": mensagem}))).into_response()
}

/// Middleware: autentica, autoriza pela rota e registra na auditoria.
pub async fn autorizar(State(e): State<AppEstado>, mut req: Request, next: Next) -> Response {
    let metodo = req.method().clone();
    let caminho = req.uri().path().to_string();
    if rota_publica(&metodo, &caminho) {
        return next.run(req).await;
    }
    let Some(token) = token_do_pedido(&req) else {
        return recusa(StatusCode::UNAUTHORIZED, "faça login para continuar");
    };
    let u = match usuario_da_sessao(&e.pool, &token).await {
        Ok(Some(u)) => u,
        Ok(None) => return recusa(StatusCode::UNAUTHORIZED, "sessão expirada; faça login de novo"),
        Err(err) => return ErroApi::from(err).into_response(),
    };
    let partes: Vec<&str> = caminho.trim_matches('/').split('/').collect();
    if let Err(m) = permitido(&u, &metodo, &partes) {
        auditar(&e.pool, &u, &metodo, &caminho, None, StatusCode::FORBIDDEN).await;
        return recusa(StatusCode::FORBIDDEN, m);
    }
    let cliente = match cliente_da_rota(&e.pool, &partes).await {
        Ok(c) => c,
        Err(err) => return ErroApi::from(err).into_response(),
    };
    if let Some(cli) = cliente {
        // id inexistente e cliente de outro escritório recebem a mesma resposta (não revela o que existe)
        let Some(cli) = cli else { return recusa(StatusCode::NOT_FOUND, "não encontrado") };
        let dono: Option<Option<i64>> = match sqlx::query_scalar("SELECT escritorio_id FROM clientes WHERE id = ?").bind(cli).fetch_optional(&e.pool).await {
            Ok(d) => d,
            Err(err) => return ErroApi::from(err).into_response(),
        };
        let pode = dono.flatten() == Some(u.escritorio_id) && u.cliente_id.is_none_or(|c| c == cli);
        if !pode {
            return recusa(StatusCode::NOT_FOUND, "cliente não encontrado");
        }
    }
    let cliente_id = cliente.flatten();
    req.extensions_mut().insert(u.clone());
    let resp = next.run(req).await;
    let sensivel = partes.last() == Some(&"exportar") || caminho == "/api/chat";
    if metodo != Method::GET || sensivel {
        auditar(&e.pool, &u, &metodo, &caminho, cliente_id, resp.status()).await;
    }
    resp
}

async fn auditar(pool: &SqlitePool, u: &Usuario, metodo: &Method, caminho: &str, cliente_id: Option<i64>, status: StatusCode) {
    let r = sqlx::query(
        "INSERT INTO auditoria (escritorio_id, usuario_id, usuario_email, metodo, caminho, cliente_id, status) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(u.escritorio_id)
    .bind(u.id)
    .bind(&u.email)
    .bind(metodo.as_str())
    .bind(caminho)
    .bind(cliente_id)
    .bind(status.as_u16() as i64)
    .execute(pool)
    .await;
    if let Err(e) = r {
        tracing::error!("auditoria: {e}");
    }
}

// ---------- rotas de acesso ----------

#[derive(Deserialize)]
pub struct ConfiguracaoInicial {
    pub escritorio: String,
    pub nome: String,
    pub email: String,
    pub senha: String,
}

#[derive(Serialize)]
pub struct Sessao {
    pub token: String,
    pub usuario: Usuario,
}

/// Cria o primeiro escritório e o sócio. Só funciona enquanto não há nenhum usuário.
/// Clientes de bases antigas (sem escritório) passam para este escritório.
pub async fn configuracao_inicial(State(e): State<AppEstado>, Json(c): Json<ConfiguracaoInicial>) -> Result<Json<Sessao>, ErroApi> {
    let email = validar_email(&c.email)?;
    validar_senha(&c.senha)?;
    if c.escritorio.trim().is_empty() || c.nome.trim().is_empty() {
        return Err(ErroApi::requisicao("informe o nome do escritório e o seu nome"));
    }
    let hash = hash_senha(&c.senha)?;
    let mut tx = e.pool.begin().await?;
    let existe: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM usuarios").fetch_one(&mut *tx).await?;
    if existe > 0 {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: "a configuração inicial já foi feita; faça login".into() });
    }
    let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES (?) RETURNING id").bind(c.escritorio.trim()).fetch_one(&mut *tx).await?;
    sqlx::query("UPDATE clientes SET escritorio_id = ? WHERE escritorio_id IS NULL").bind(esc).execute(&mut *tx).await?;
    let id: i64 = sqlx::query_scalar("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, ?, ?, ?, 'socio') RETURNING id")
        .bind(esc)
        .bind(c.nome.trim())
        .bind(&email)
        .bind(hash)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    let token = criar_sessao(&e.pool, id).await?;
    Ok(Json(Sessao { token, usuario: obter_usuario(&e.pool, id).await? }))
}

#[derive(Deserialize)]
pub struct Login {
    pub email: String,
    pub senha: String,
}

pub async fn login(State(e): State<AppEstado>, Json(l): Json<Login>) -> Result<Json<Sessao>, ErroApi> {
    let invalido = || ErroApi { status: StatusCode::UNAUTHORIZED, mensagem: "e-mail ou senha incorretos".into() };
    let linha: Option<(i64, String, i64, Option<String>, i64)> = sqlx::query_as(
        "SELECT id, senha_hash, ativo, CASE WHEN bloqueado_ate > datetime('now') THEN bloqueado_ate END, falhas_login
         FROM usuarios WHERE email = ?",
    )
    .bind(l.email.trim().to_lowercase())
    .fetch_optional(&e.pool)
    .await?;
    let Some((id, hash, ativo, bloqueado, falhas)) = linha else {
        // mesmo custo de uma verificação real: não revela se o e-mail existe
        static FICTICIO: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let h = FICTICIO.get_or_init(|| hash_senha("senha-ficticia-para-tempo-constante").unwrap_or_default());
        let _ = senha_confere(&l.senha, h);
        return Err(invalido());
    };
    if bloqueado.is_some() {
        return Err(ErroApi { status: StatusCode::TOO_MANY_REQUESTS, mensagem: format!("muitas tentativas; tente de novo em {BLOQUEIO_MINUTOS} minutos") });
    }
    if ativo != 1 || !senha_confere(&l.senha, &hash) {
        let bloquear = falhas + 1 >= MAX_FALHAS;
        sqlx::query(
            "UPDATE usuarios SET falhas_login = CASE WHEN ? THEN 0 ELSE falhas_login + 1 END,
                                 bloqueado_ate = CASE WHEN ? THEN datetime('now', ?) ELSE bloqueado_ate END WHERE id = ?",
        )
        .bind(bloquear)
        .bind(bloquear)
        .bind(format!("+{BLOQUEIO_MINUTOS} minutes"))
        .bind(id)
        .execute(&e.pool)
        .await?;
        return Err(invalido());
    }
    sqlx::query("UPDATE usuarios SET falhas_login = 0, bloqueado_ate = NULL WHERE id = ?").bind(id).execute(&e.pool).await?;
    let token = criar_sessao(&e.pool, id).await?;
    Ok(Json(Sessao { token, usuario: obter_usuario(&e.pool, id).await? }))
}

pub async fn logout(State(e): State<AppEstado>, req: Request) -> Result<StatusCode, ErroApi> {
    if let Some(t) = token_do_pedido(&req) {
        sqlx::query("DELETE FROM sessoes WHERE token_hash = ?").bind(hash_token(&t)).execute(&e.pool).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn eu(axum::Extension(u): axum::Extension<Usuario>) -> Json<Usuario> {
    Json(u)
}

// ---------- equipe (sócio) ----------

#[derive(Serialize, sqlx::FromRow)]
pub struct MembroEquipe {
    pub id: i64,
    pub nome: String,
    pub email: String,
    pub papel: String,
    pub cliente_id: Option<i64>,
    pub ativo: bool,
    pub criado_em: String,
}

pub async fn listar_equipe(State(e): State<AppEstado>, axum::Extension(u): axum::Extension<Usuario>) -> Result<Json<Vec<MembroEquipe>>, ErroApi> {
    Ok(Json(
        sqlx::query_as("SELECT id, nome, email, papel, cliente_id, ativo = 1 AS ativo, criado_em FROM usuarios WHERE escritorio_id = ? ORDER BY papel, nome")
            .bind(u.escritorio_id)
            .fetch_all(&e.pool)
            .await?,
    ))
}

#[derive(Deserialize)]
pub struct NovoUsuario {
    pub nome: String,
    pub email: String,
    pub senha: String,
    pub papel: String,
    pub cliente_id: Option<i64>,
}

pub async fn criar_usuario(
    State(e): State<AppEstado>,
    axum::Extension(u): axum::Extension<Usuario>,
    Json(n): Json<NovoUsuario>,
) -> Result<(StatusCode, Json<MembroEquipe>), ErroApi> {
    let email = validar_email(&n.email)?;
    validar_senha(&n.senha)?;
    if n.nome.trim().is_empty() {
        return Err(ErroApi::requisicao("informe o nome"));
    }
    if !["socio", "analista", "cliente"].contains(&n.papel.as_str()) {
        return Err(ErroApi::requisicao("papel deve ser socio, analista ou cliente"));
    }
    let cliente_id = if n.papel == "cliente" {
        let c = n.cliente_id.ok_or_else(|| ErroApi::requisicao("informe a empresa (cliente_id) do usuário cliente"))?;
        let dono: Option<Option<i64>> = sqlx::query_scalar("SELECT escritorio_id FROM clientes WHERE id = ?").bind(c).fetch_optional(&e.pool).await?;
        if dono.flatten() != Some(u.escritorio_id) {
            return Err(ErroApi::nao_encontrado("cliente não encontrado"));
        }
        Some(c)
    } else {
        None
    };
    let hash = hash_senha(&n.senha)?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel, cliente_id) VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(u.escritorio_id)
    .bind(n.nome.trim())
    .bind(&email)
    .bind(hash)
    .bind(&n.papel)
    .bind(cliente_id)
    .fetch_one(&e.pool)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(d) if d.message().contains("UNIQUE") => ErroApi { status: StatusCode::CONFLICT, mensagem: "já existe um usuário com este e-mail".into() },
        _ => err.into(),
    })?;
    let m = sqlx::query_as("SELECT id, nome, email, papel, cliente_id, ativo = 1 AS ativo, criado_em FROM usuarios WHERE id = ?")
        .bind(id)
        .fetch_one(&e.pool)
        .await?;
    Ok((StatusCode::CREATED, Json(m)))
}

#[derive(Deserialize)]
pub struct AlterarAtivo {
    pub ativo: bool,
}

pub async fn alterar_ativo(
    State(e): State<AppEstado>,
    axum::Extension(u): axum::Extension<Usuario>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    Json(a): Json<AlterarAtivo>,
) -> Result<StatusCode, ErroApi> {
    if id == u.id && !a.ativo {
        return Err(ErroApi::requisicao("você não pode desativar o próprio acesso"));
    }
    let n = sqlx::query("UPDATE usuarios SET ativo = ? WHERE id = ? AND escritorio_id = ?")
        .bind(a.ativo)
        .bind(id)
        .bind(u.escritorio_id)
        .execute(&e.pool)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ErroApi::nao_encontrado("usuário não encontrado"));
    }
    if !a.ativo {
        sqlx::query("DELETE FROM sessoes WHERE usuario_id = ?").bind(id).execute(&e.pool).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct RegistroAuditoria {
    pub em: String,
    pub usuario_email: Option<String>,
    pub metodo: String,
    pub caminho: String,
    pub cliente_id: Option<i64>,
    pub status: i64,
}

pub async fn listar_auditoria(State(e): State<AppEstado>, axum::Extension(u): axum::Extension<Usuario>) -> Result<Json<Vec<RegistroAuditoria>>, ErroApi> {
    Ok(Json(
        sqlx::query_as(
            "SELECT em, usuario_email, metodo, caminho, cliente_id, status FROM auditoria
             WHERE escritorio_id = ? ORDER BY id DESC LIMIT 500",
        )
        .bind(u.escritorio_id)
        .fetch_all(&e.pool)
        .await?,
    ))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn u(papel: &str) -> Usuario {
        Usuario {
            id: 1,
            escritorio_id: 1,
            escritorio: "E".into(),
            nome: "N".into(),
            email: "a@b.c".into(),
            papel: papel.into(),
            cliente_id: (papel == "cliente").then_some(3),
        }
    }

    #[test]
    fn papeis() {
        let p = |papel, m: Method, c: &str| permitido(&u(papel), &m, &c.trim_matches('/').split('/').collect::<Vec<_>>()).is_ok();
        assert!(p("socio", Method::GET, "/api/usuarios"));
        assert!(!p("analista", Method::GET, "/api/usuarios"));
        assert!(!p("analista", Method::GET, "/api/clientes/3/exportar"));
        assert!(!p("analista", Method::DELETE, "/api/clientes/3"));
        assert!(p("analista", Method::POST, "/api/clientes/3/fechamentos"));
        assert!(p("cliente", Method::GET, "/api/clientes/3/fpa"));
        assert!(p("cliente", Method::PUT, "/api/clientes/3/orcamento"));
        assert!(p("cliente", Method::POST, "/api/chat"));
        assert!(!p("cliente", Method::POST, "/api/clientes/3/fechamentos"));
        assert!(!p("cliente", Method::POST, "/api/fontes/9/sincronizar"));
        assert!(!p("cliente", Method::POST, "/api/clientes"));
        assert!(!p("cliente", Method::POST, "/api/demo"));
    }

    #[test]
    fn senha_com_argon2() {
        let h = hash_senha("uma senha longa").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(senha_confere("uma senha longa", &h));
        assert!(!senha_confere("outra senha", &h));
        assert!(validar_senha("curta").is_err());
    }

    #[test]
    fn token_e_email() {
        let t = novo_token();
        assert_eq!(t.len(), 64);
        assert_ne!(t, novo_token());
        assert!(validar_email("Ana@Escritorio.com.br").is_ok_and(|e| e == "ana@escritorio.com.br"));
        assert!(validar_email("sem-arroba").is_err());
    }
}
