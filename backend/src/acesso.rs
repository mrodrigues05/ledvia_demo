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
//!
//! Permissão à parte: honorários do escritório (L8). O sócio cadastra e vê; o analista só vê (e marca
//! envio e pagamento) se o sócio deu a permissão `ve_honorarios`; o cliente vê as próprias cobranças.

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
    /// Segundo fator (aplicativo autenticador) ativo.
    pub segundo_fator: bool,
    /// Analista com permissão de ver os honorários (o sócio sempre vê).
    pub ve_honorarios: bool,
}

impl Usuario {
    /// Vê a carteira de honorários: o sócio, ou o analista com a permissão.
    pub fn ve_honorarios(&self) -> bool {
        self.e_socio() || (self.papel == "analista" && self.ve_honorarios)
    }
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

pub(crate) fn senha_confere(senha: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(senha.as_bytes(), &h).is_ok())
}

pub(crate) fn novo_token() -> String {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub(crate) fn hash_token(token: &str) -> String {
    dados::util::sha256_hex(token.as_bytes())
}

pub fn validar_senha(senha: &str) -> Result<(), ErroApi> {
    if senha.chars().count() < SENHA_MINIMA {
        return Err(ErroApi::requisicao(format!("a senha precisa ter pelo menos {SENHA_MINIMA} caracteres")));
    }
    Ok(())
}

pub(crate) fn validar_email(email: &str) -> Result<String, ErroApi> {
    let e = email.trim().to_lowercase();
    let ok = e.len() <= 254 && e.split_once('@').is_some_and(|(a, d)| !a.is_empty() && d.contains('.') && !d.starts_with('.'));
    if ok { Ok(e) } else { Err(ErroApi::requisicao("e-mail inválido")) }
}

// ---------- consultas ----------

const SELECT_USUARIO: &str = "SELECT u.id, u.escritorio_id, e.nome AS escritorio, u.nome, u.email, u.papel, u.cliente_id,
                                     u.totp_ativo = 1 AS segundo_fator, u.ve_honorarios = 1 AS ve_honorarios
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

/// Usuário dono de uma chave de acesso pessoal (servidor MCP): chave não
/// revogada, dentro da validade, e usuário ativo. Marca o último uso (no máximo uma vez por minuto).
pub(crate) async fn usuario_do_token_api(pool: &SqlitePool, token: &str) -> Result<Option<Usuario>, sqlx::Error> {
    let hash = hash_token(token);
    let u: Option<Usuario> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT_USUARIO} JOIN tokens_api t ON t.usuario_id = u.id
         WHERE t.token_hash = ? AND {} AND u.ativo = 1",
        crate::tokens_api::sql_vigente()
    )))
    .bind(&hash)
    .fetch_optional(pool)
    .await?;
    if u.is_some() {
        sqlx::query(
            "UPDATE tokens_api SET ultimo_uso = datetime('now')
             WHERE token_hash = ? AND (ultimo_uso IS NULL OR ultimo_uso < datetime('now', '-1 minute'))",
        )
        .bind(&hash)
        .execute(pool)
        .await?;
    }
    Ok(u)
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

pub(crate) async fn criar_sessao(pool: &SqlitePool, usuario_id: i64) -> Result<String, sqlx::Error> {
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

pub(crate) async fn obter_usuario(pool: &SqlitePool, id: i64) -> Result<Usuario, sqlx::Error> {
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
    // /api/publico/: link de resposta dos pedidos (o token é a credencial) e webhook do WhatsApp (assinado)
    !caminho.starts_with("/api/")
        || caminho.starts_with("/api/publico/")
        || matches!(
            (metodo.as_str(), caminho),
            ("GET", "/api/saude")
                | ("GET", "/api/formulas")
                | ("POST", "/api/login")
                | ("POST", "/api/configuracao-inicial")
                | ("POST", "/api/cadastro")
                | ("POST", "/api/senha/esqueci")
                | ("POST", "/api/senha/redefinir")
                | ("GET", "/api/senha/token")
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
    let sem_honorarios = "os honorários só aparecem para o sócio e para quem ele der a permissão";
    match partes {
        ["api", "usuarios", ..] | ["api", "auditoria", ..] | ["api", "operacao"] if !u.e_socio() => Err(so_socio),
        ["api", "clientes", _, "exportar" | "exclusao"] if !u.e_socio() => Err(so_socio),
        // piloto: o painel e os parâmetros são do sócio; ocorrências e eventos, de toda a equipe
        ["api", "piloto"] if !u.e_socio() => Err(so_socio),
        ["api", "piloto", sub, ..] if !matches!(*sub, "ocorrencias" | "eventos") && !u.e_socio() => Err(so_socio),
        ["api", "escritorio", "configuracao"] if *metodo != Method::GET && !u.e_socio() => Err(so_socio),
        // nome e logo do relatório: todos leem (o cliente final imprime), só o sócio altera
        ["api", "escritorio", "marca", ..] if *metodo != Method::GET && !u.e_socio() => Err(so_socio),
        ["api", "checklist", "modelo"] if *metodo != Method::GET && !u.e_socio() => Err(so_socio),
        ["api", "clientes", _] if *metodo == Method::DELETE && !u.e_socio() => Err(so_socio),
        // honorários (L8): cadastro e chave Pix só do sócio; a carteira, de quem tem a permissão
        ["api", "honorarios", "pix"] | ["api", "clientes", _, "honorario", ..] if !u.e_socio() => Err(so_socio),
        ["api", "honorarios", ..] if !u.ve_honorarios() => Err(sem_honorarios),
        ["api", "clientes", _, "cobrancas", ..] if !u.e_cliente() && !u.ve_honorarios() => Err(sem_honorarios),
        _ if !u.e_cliente() => Ok(()),
        // a partir daqui: papel cliente
        ["api", "clientes", _, "resumo" | "fpa" | "saude-fontes" | "ingestoes" | "fontes"] if *metodo == Method::GET => Ok(()),
        ["api", "clientes", _, "fechamentos"] if *metodo == Method::GET => Ok(()),
        ["api", "escritorio", "marca"] | ["api", "escritorio", "marca", "logo"] if *metodo == Method::GET => Ok(()),
        // o relatório em Excel do cliente final só sai de mês revisado (conferido na rota)
        ["api", "clientes", _, "fechamentos", _, "exportar"] if *metodo == Method::GET => Ok(()),
        ["api", "clientes", _, "recibo" | "ponte" | "por-que-mudou" | "caixa-13-semanas" | "resultado-por-dia" | "simples" | "presumido" | "mei" | "benchmark"] if *metodo == Method::GET => Ok(()),
        ["api", "clientes", _, "lancamentos", _, "origem"] if *metodo == Method::GET => Ok(()),
        ["api", "clientes", _, "simulacao"] if *metodo == Method::POST => Ok(()),
        ["api", "clientes", _, "pedidos"] if *metodo == Method::GET => Ok(()),
        // guias enviadas pelo escritório: o cliente lista e abre (a abertura fica registrada)
        ["api", "clientes", _, "guias"] | ["api", "clientes", _, "guias", _, "arquivo"] if *metodo == Method::GET => Ok(()),
        // a cobrança de honorários dele, com o Pix (marcar como paga é do escritório)
        ["api", "clientes", _, "cobrancas"] if *metodo == Method::GET => Ok(()),
        ["api", "clientes", _, "pedidos", _, "resposta"] if *metodo == Method::POST => Ok(()),
        ["api", "clientes", _, "orcamento"] if *metodo == Method::PUT => Ok(()),
        ["api", "clientes", _, "orcamento", "importar"] if *metodo == Method::POST => Ok(()),
        ["api", "clientes", _, "arquivos"] if *metodo == Method::POST => Ok(()),
        ["api", "importar"] if *metodo == Method::POST => Ok(()),
        ["api", "importar", "previa"] if *metodo == Method::POST => Ok(()),
        ["api", "importacoes"] | ["api", "importacoes", _] if *metodo == Method::GET => Ok(()),
        ["api", "importacoes", _, "confirmar" | "descartar" | "responder"] if *metodo == Method::POST => Ok(()),
        ["api", "clientes"] | ["api", "eu"] | ["api", "fontes", "catalogo"] | ["api", "regras"] if *metodo == Method::GET => Ok(()),
        ["api", "chat"] | ["api", "logout"] if *metodo == Method::POST => Ok(()),
        ["api", "2fa", ..] => Ok(()),
        // chaves de acesso pessoais (MCP): cada um cuida das suas
        ["api", "tokens-api", ..] => Ok(()),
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
    // com EXIGIR_2FA_SOCIO=1, o sócio sem segundo fator só pode ativá-lo (ou sair)
    if u.e_socio() && !u.segundo_fator && crate::contas::exigir_2fa_socio() && !matches!(partes.as_slice(), ["api", "2fa", ..] | ["api", "eu"] | ["api", "logout"]) {
        return (StatusCode::FORBIDDEN, Json(json!({"erro": "ative o segundo fator (aplicativo autenticador) para continuar", "exige_segundo_fator": true}))).into_response();
    }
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
        let detalhe = resp.extensions().get::<DetalheAuditoria>().map(|d| d.0.as_str()).filter(|d| !d.is_empty());
        registrar(&e.pool, &u, &metodo, &caminho, cliente_id, resp.status(), detalhe).await;
    }
    resp
}

/// O que a ação mudou, de → para. A rota põe nas extensões da resposta e o middleware grava.
#[derive(Clone)]
pub(crate) struct DetalheAuditoria(pub String);

pub(crate) async fn auditar(pool: &SqlitePool, u: &Usuario, metodo: &Method, caminho: &str, cliente_id: Option<i64>, status: StatusCode) {
    registrar(pool, u, metodo, caminho, cliente_id, status, None).await;
}

async fn registrar(pool: &SqlitePool, u: &Usuario, metodo: &Method, caminho: &str, cliente_id: Option<i64>, status: StatusCode, detalhe: Option<&str>) {
    let r = sqlx::query(
        "INSERT INTO auditoria (escritorio_id, usuario_id, usuario_email, metodo, caminho, cliente_id, status, detalhe) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(u.escritorio_id)
    .bind(u.id)
    .bind(&u.email)
    .bind(metodo.as_str())
    .bind(caminho)
    .bind(cliente_id)
    .bind(status.as_u16() as i64)
    .bind(detalhe)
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
    /// Código de 6 dígitos do aplicativo autenticador (quando o segundo fator está ativo).
    #[serde(default)]
    pub codigo: Option<String>,
}

/// id, senha_hash, ativo, bloqueado_ate (se vigente), falhas, totp_ativo, totp_segredo, totp_ultimo_passo.
type LinhaLogin = (i64, String, i64, Option<String>, i64, i64, Option<String>, Option<i64>);

pub async fn login(State(e): State<AppEstado>, Json(l): Json<Login>) -> Result<Response, ErroApi> {
    let invalido = || ErroApi { status: StatusCode::UNAUTHORIZED, mensagem: "e-mail ou senha incorretos".into() };
    let linha: Option<LinhaLogin> = sqlx::query_as(
        "SELECT id, senha_hash, ativo, CASE WHEN bloqueado_ate > datetime('now') THEN bloqueado_ate END, falhas_login,
                totp_ativo, totp_segredo, totp_ultimo_passo
         FROM usuarios WHERE email = ?",
    )
    .bind(l.email.trim().to_lowercase())
    .fetch_optional(&e.pool)
    .await?;
    let Some((id, hash, ativo, bloqueado, falhas, totp_ativo, totp_segredo, ultimo_passo)) = linha else {
        // mesmo custo de uma verificação real: não revela se o e-mail existe
        static FICTICIO: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let h = FICTICIO.get_or_init(|| hash_senha("senha-ficticia-para-tempo-constante").unwrap_or_default());
        let _ = senha_confere(&l.senha, h);
        return Err(invalido());
    };
    if bloqueado.is_some() {
        return Err(ErroApi { status: StatusCode::TOO_MANY_REQUESTS, mensagem: format!("muitas tentativas; tente de novo em {BLOQUEIO_MINUTOS} minutos") });
    }
    let pool = e.pool.clone();
    let falhar = |mensagem: ErroApi| async move {
        let bloquear = falhas + 1 >= MAX_FALHAS;
        sqlx::query(
            "UPDATE usuarios SET falhas_login = CASE WHEN ? THEN 0 ELSE falhas_login + 1 END,
                                 bloqueado_ate = CASE WHEN ? THEN datetime('now', ?) ELSE bloqueado_ate END WHERE id = ?",
        )
        .bind(bloquear)
        .bind(bloquear)
        .bind(format!("+{BLOQUEIO_MINUTOS} minutes"))
        .bind(id)
        .execute(&pool)
        .await?;
        Err::<Response, ErroApi>(mensagem)
    };
    if ativo != 1 || !senha_confere(&l.senha, &hash) {
        return falhar(invalido()).await;
    }
    if totp_ativo == 1 {
        let Some(codigo) = l.codigo.as_deref().filter(|c| !c.trim().is_empty()) else {
            // senha certa: pede o código sem contar como falha
            return Ok((StatusCode::UNAUTHORIZED, Json(json!({"erro": "informe o código do aplicativo autenticador", "segundo_fator": true}))).into_response());
        };
        if crate::recuperacao::e_de_recuperacao(codigo) {
            // sem o celular: código de recuperação (uso único, conta como tentativa se errado)
            let Some(restantes) = crate::recuperacao::usar(&e.pool, id, codigo).await? else {
                return falhar(ErroApi { status: StatusCode::UNAUTHORIZED, mensagem: "código de recuperação inválido ou já usado".into() }).await;
            };
            crate::recuperacao::avisar(&e.pool, id, "Código de recuperação usado", &format!("Alguém entrou no Ledvia com um código de recuperação do seu acesso. Restam {restantes}.")).await?;
        } else {
            let segredo = totp_segredo.as_deref().and_then(|t| e.cofre.decifrar(t).ok()).and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let Some(passo) = crate::totp::verificar(&segredo, codigo, chrono::Utc::now().timestamp(), ultimo_passo) else {
                return falhar(ErroApi { status: StatusCode::UNAUTHORIZED, mensagem: "código do autenticador incorreto".into() }).await;
            };
            sqlx::query("UPDATE usuarios SET totp_ultimo_passo = ? WHERE id = ?").bind(passo).bind(id).execute(&e.pool).await?;
        }
    }
    sqlx::query("UPDATE usuarios SET falhas_login = 0, bloqueado_ate = NULL WHERE id = ?").bind(id).execute(&e.pool).await?;
    let token = criar_sessao(&e.pool, id).await?;
    Ok(Json(Sessao { token, usuario: obter_usuario(&e.pool, id).await? }).into_response())
}

/// Tentativa errada de senha ou código fora do login (desativar o segundo fator, gerar códigos):
/// conta no mesmo limite de tentativas do login.
pub(crate) async fn registrar_falha(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE usuarios SET falhas_login = CASE WHEN falhas_login + 1 >= ?1 THEN 0 ELSE falhas_login + 1 END,
                             bloqueado_ate = CASE WHEN falhas_login + 1 >= ?1 THEN datetime('now', ?2) ELSE bloqueado_ate END WHERE id = ?3",
    )
    .bind(MAX_FALHAS)
    .bind(format!("+{BLOQUEIO_MINUTOS} minutes"))
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Recusa (429) enquanto o acesso está bloqueado por tentativas erradas.
pub(crate) async fn exigir_desbloqueado(pool: &SqlitePool, id: i64) -> Result<(), ErroApi> {
    let bloqueado: bool = sqlx::query_scalar("SELECT COALESCE(bloqueado_ate > datetime('now'), 0) FROM usuarios WHERE id = ?").bind(id).fetch_one(pool).await?;
    if bloqueado {
        return Err(ErroApi { status: StatusCode::TOO_MANY_REQUESTS, mensagem: format!("muitas tentativas; tente de novo em {BLOQUEIO_MINUTOS} minutos") });
    }
    Ok(())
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
    /// Convite enviado e senha ainda não definida.
    pub convite_pendente: bool,
    /// Situação do e-mail do último convite na caixa de saída: pendente | enviado | falhou.
    /// "Enviado" só quando saiu de fato.
    pub convite_envio: Option<String>,
    pub segundo_fator: bool,
    pub ve_honorarios: bool,
}

const SELECT_MEMBRO: &str = "SELECT id, nome, email, papel, cliente_id, ativo = 1 AS ativo, criado_em,
                                    senha_hash = '!convite' AS convite_pendente,
                                    (SELECT m.status FROM emails_sistema m WHERE m.usuario_id = usuarios.id AND m.tipo = 'convite'
                                     ORDER BY m.id DESC LIMIT 1) AS convite_envio,
                                    totp_ativo = 1 AS segundo_fator, ve_honorarios = 1 AS ve_honorarios FROM usuarios";

pub async fn listar_equipe(State(e): State<AppEstado>, axum::Extension(u): axum::Extension<Usuario>) -> Result<Json<Vec<MembroEquipe>>, ErroApi> {
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT_MEMBRO} WHERE escritorio_id = ? ORDER BY papel, nome")))
            .bind(u.escritorio_id)
            .fetch_all(&e.pool)
            .await?,
    ))
}

#[derive(Deserialize)]
pub struct NovoUsuario {
    pub nome: String,
    pub email: String,
    /// Sem senha, o usuário recebe um convite por e-mail para defini-la.
    #[serde(default)]
    pub senha: Option<String>,
    pub papel: String,
    pub cliente_id: Option<i64>,
}

pub async fn criar_usuario(
    State(e): State<AppEstado>,
    axum::Extension(u): axum::Extension<Usuario>,
    Json(n): Json<NovoUsuario>,
) -> Result<(StatusCode, Json<MembroEquipe>), ErroApi> {
    let email = validar_email(&n.email)?;
    let senha = n.senha.as_deref().filter(|s| !s.is_empty());
    if let Some(s) = senha {
        validar_senha(s)?;
    }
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
    // convite: hash inutilizável até a pessoa definir a senha pelo link
    let hash = match senha {
        Some(s) => hash_senha(s)?,
        None => "!convite".to_string(),
    };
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
    if senha.is_none() {
        crate::contas::enviar_convite(&e.pool, id, &u).await?;
    }
    let m = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT_MEMBRO} WHERE id = ?"))).bind(id).fetch_one(&e.pool).await?;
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
        crate::tokens_api::revogar_todas(&e.pool, id).await?;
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
    pub detalhe: Option<String>,
}

pub async fn listar_auditoria(State(e): State<AppEstado>, axum::Extension(u): axum::Extension<Usuario>) -> Result<Json<Vec<RegistroAuditoria>>, ErroApi> {
    Ok(Json(
        sqlx::query_as(
            "SELECT em, usuario_email, metodo, caminho, cliente_id, status, detalhe FROM auditoria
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
            segundo_fator: false,
            ve_honorarios: false,
        }
    }

    #[test]
    fn honorarios_so_socio_cadastra_e_equipe_ve_com_permissao() {
        let pode = |us: &Usuario, m: Method, c: &str| permitido(us, &m, &c.trim_matches('/').split('/').collect::<Vec<_>>()).is_ok();
        let socio = u("socio");
        let analista = u("analista");
        let com = Usuario { ve_honorarios: true, ..u("analista") };
        let cliente = u("cliente");
        // carteira do mês
        assert!(pode(&socio, Method::GET, "/api/honorarios"));
        assert!(!pode(&analista, Method::GET, "/api/honorarios"));
        assert!(pode(&com, Method::GET, "/api/honorarios"));
        assert!(!pode(&cliente, Method::GET, "/api/honorarios"));
        // cadastro, avulsos e chave Pix: só o sócio, mesmo com a permissão
        for (m, c) in [(Method::PUT, "/api/clientes/3/honorario"), (Method::POST, "/api/clientes/3/honorario/extras"), (Method::DELETE, "/api/clientes/3/honorario/extras/9"), (Method::PUT, "/api/honorarios/pix")] {
            assert!(pode(&socio, m.clone(), c), "{c}");
            assert!(!pode(&com, m.clone(), c), "{c}");
            assert!(!pode(&cliente, m, c), "{c}");
        }
        // envio e pagamento: quem vê a carteira
        for c in ["/api/clientes/3/cobrancas/7/paga", "/api/clientes/3/cobrancas/7/enviada"] {
            assert!(pode(&socio, Method::POST, c));
            assert!(pode(&com, Method::POST, c));
            assert!(!pode(&analista, Method::POST, c));
            assert!(!pode(&cliente, Method::POST, c), "o cliente não marca como pago");
        }
        // o cliente vê as próprias cobranças no portal; o analista sem permissão, não
        assert!(pode(&cliente, Method::GET, "/api/clientes/3/cobrancas"));
        assert!(!pode(&analista, Method::GET, "/api/clientes/3/cobrancas"));
        assert!(pode(&com, Method::GET, "/api/clientes/3/cobrancas"));
        // a permissão é dada pelo sócio
        assert!(pode(&socio, Method::PUT, "/api/usuarios/4/honorarios"));
        assert!(!pode(&com, Method::PUT, "/api/usuarios/4/honorarios"));
        // memória do PGDAS-D e DEFIS: escritório, não o cliente final
        assert!(pode(&analista, Method::GET, "/api/clientes/3/pgdas/exportar"));
        assert!(!pode(&cliente, Method::GET, "/api/clientes/3/pgdas"));
        assert!(!pode(&cliente, Method::GET, "/api/clientes/3/defis/exportar"));
    }

    #[test]
    fn papeis() {
        let p = |papel, m: Method, c: &str| permitido(&u(papel), &m, &c.trim_matches('/').split('/').collect::<Vec<_>>()).is_ok();
        assert!(p("socio", Method::GET, "/api/usuarios"));
        assert!(!p("analista", Method::GET, "/api/usuarios"));
        assert!(!p("analista", Method::DELETE, "/api/usuarios/4/2fa"));
        assert!(p("socio", Method::DELETE, "/api/usuarios/4/2fa"));
        assert!(p("cliente", Method::POST, "/api/2fa/codigos"));
        assert!(!p("analista", Method::GET, "/api/clientes/3/exportar"));
        assert!(!p("analista", Method::GET, "/api/clientes/3/exclusao"));
        assert!(!p("cliente", Method::GET, "/api/clientes/3/exclusao"));
        assert!(!p("analista", Method::DELETE, "/api/clientes/3"));
        assert!(p("analista", Method::PATCH, "/api/clientes/3"));
        assert!(!p("cliente", Method::PATCH, "/api/clientes/3"));
        assert!(p("analista", Method::POST, "/api/clientes/3/fechamentos"));
        assert!(p("cliente", Method::GET, "/api/clientes/3/fpa"));
        assert!(p("cliente", Method::PUT, "/api/clientes/3/orcamento"));
        assert!(p("cliente", Method::POST, "/api/chat"));
        assert!(p("cliente", Method::GET, "/api/clientes/3/guias/9/arquivo"));
        assert!(!p("cliente", Method::POST, "/api/clientes/3/guias"));
        assert!(!p("cliente", Method::GET, "/api/obrigacoes"));
        assert!(!p("cliente", Method::POST, "/api/clientes/3/fechamentos"));
        assert!(!p("cliente", Method::POST, "/api/fontes/9/sincronizar"));
        assert!(!p("cliente", Method::POST, "/api/fontes/9/aceitar-contrato"));
        assert!(p("analista", Method::POST, "/api/fontes/9/aceitar-contrato"));
        assert!(!p("cliente", Method::POST, "/api/clientes"));
        assert!(!p("cliente", Method::POST, "/api/demo"));
        assert!(!p("cliente", Method::GET, "/api/clientes/3/sugestoes/categorias"));
        assert!(!p("cliente", Method::GET, "/api/clientes/3/contabil/balancete"));
        assert!(p("analista", Method::GET, "/api/clientes/3/contabil/razao"));
        assert!(!p("cliente", Method::GET, "/api/clientes/3/dominio/exportar"));
        assert!(!p("cliente", Method::PUT, "/api/clientes/3/dominio/contas"));
        assert!(p("analista", Method::GET, "/api/clientes/3/dominio/exportar"));
        assert!(!p("cliente", Method::GET, "/api/clientes/3/checklist"));
        assert!(!p("cliente", Method::GET, "/api/clientes/3/papeis"));
        assert!(p("analista", Method::POST, "/api/clientes/3/papeis/1.1.2.01/assinar"));
        assert!(!p("cliente", Method::GET, "/api/clientes/3/ajustes"));
        assert!(!p("cliente", Method::GET, "/api/reforma/decisao"));
        assert!(p("analista", Method::GET, "/api/reforma/decisao"));
        assert!(!p("cliente", Method::POST, "/api/clientes/3/ajustes/agente"));
        assert!(p("analista", Method::POST, "/api/clientes/3/ajustes/agente"));
        assert!(p("analista", Method::PATCH, "/api/clientes/3/checklist/9"));
        assert!(p("analista", Method::GET, "/api/checklist/modelo"));
        assert!(!p("analista", Method::PUT, "/api/checklist/modelo"));
        assert!(p("socio", Method::PUT, "/api/checklist/modelo"));
        assert!(!p("cliente", Method::POST, "/api/clientes/3/conciliacao"));
        assert!(!p("cliente", Method::GET, "/api/fechamentos/fila"));
        assert!(p("analista", Method::POST, "/api/clientes/3/sugestoes/categorias/aceitar"));
        assert!(!p("analista", Method::PUT, "/api/escritorio/configuracao"));
        for c in ["/api/escritorio/marca", "/api/escritorio/marca/logo"] {
            for papel in ["socio", "analista", "cliente"] {
                assert!(p(papel, Method::GET, c), "{papel} {c}");
                for m in [Method::PUT, Method::DELETE] {
                    assert_eq!(p(papel, m, c), papel == "socio", "{papel} {c}");
                }
            }
        }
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
