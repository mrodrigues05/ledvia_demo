//! Contas: recuperar senha, convite por e-mail, segundo fator (TOTP) e
//! cadastro de novo escritório.
//!
//! Os e-mails vão para a caixa de saída `emails_sistema` e são enviados pelo
//! enviador configurado (veja `dados::emails`). Os links levam um token de uso
//! único; guardamos só o hash dele, e o corpo do e-mail perde o link depois
//! do envio.
//!
//! Variáveis: `APP_URL` (endereço público, para os links), `CADASTRO_ABERTO=1`
//! (permite criar escritórios pela tela de cadastro), `EXIGIR_2FA_SOCIO=1`
//! (sócio sem segundo fator só consegue ativá-lo).

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::acesso::{self, Sessao, Usuario};
use crate::api::{AppEstado, ErroApi};

const VALIDADE_REDEFINIR_MIN: i64 = 60;
const VALIDADE_CONVITE_HORAS: i64 = 72;
/// Pedidos de redefinição por usuário por hora (evita encher a caixa de alguém).
const MAX_PEDIDOS_HORA: i64 = 3;

fn ligado(var: &str) -> bool {
    std::env::var(var).is_ok_and(|v| matches!(v.trim(), "1" | "true" | "sim" | "ligado"))
}

pub fn cadastro_aberto() -> bool {
    ligado("CADASTRO_ABERTO")
}

pub fn exigir_2fa_socio() -> bool {
    ligado("EXIGIR_2FA_SOCIO")
}

pub(crate) fn app_url() -> String {
    std::env::var("APP_URL").unwrap_or_else(|_| "http://localhost:8080".into()).trim_end_matches('/').to_string()
}

async fn criar_token(pool: &SqlitePool, usuario_id: i64, finalidade: &str, validade: &str) -> Result<String, sqlx::Error> {
    let token = acesso::novo_token();
    // um token vivo por finalidade: o novo invalida os anteriores
    sqlx::query("UPDATE tokens_conta SET usado_em = datetime('now') WHERE usuario_id = ? AND finalidade = ? AND usado_em IS NULL")
        .bind(usuario_id)
        .bind(finalidade)
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO tokens_conta (token_hash, usuario_id, finalidade, expira_em) VALUES (?, ?, ?, datetime('now', ?))")
        .bind(acesso::hash_token(&token))
        .bind(usuario_id)
        .bind(finalidade)
        .bind(validade)
        .execute(pool)
        .await?;
    Ok(token)
}

/// Enfileira o e-mail de convite (usuário criado sem senha).
pub async fn enviar_convite(pool: &SqlitePool, usuario_id: i64, quem_convidou: &Usuario) -> Result<(), sqlx::Error> {
    let (nome, email): (String, String) = sqlx::query_as("SELECT nome, email FROM usuarios WHERE id = ?").bind(usuario_id).fetch_one(pool).await?;
    let token = criar_token(pool, usuario_id, "convite", &format!("+{VALIDADE_CONVITE_HORAS} hours")).await?;
    let corpo = format!(
        "Olá, {nome}.\n\n{} convidou você para a Ledvia do {}.\n\nPara definir sua senha e entrar, abra o link abaixo (vale por {VALIDADE_CONVITE_HORAS} horas e só pode ser usado uma vez):\n{}/redefinir?token={token}\n\nSe você não esperava este convite, ignore este e-mail.",
        quem_convidou.nome,
        quem_convidou.escritorio,
        app_url()
    );
    dados::emails::enfileirar(pool, Some(quem_convidou.escritorio_id), Some(usuario_id), "convite", &email, "Seu acesso à Ledvia", &corpo).await?;
    Ok(())
}

// ---------- recuperar senha ----------

#[derive(Deserialize)]
pub struct PedidoRedefinicao {
    pub email: String,
}

/// Sempre responde 202 (não revela se o e-mail existe).
pub async fn esqueci_senha(State(e): State<AppEstado>, Json(p): Json<PedidoRedefinicao>) -> Result<(StatusCode, Json<Value>), ErroApi> {
    let resposta = (StatusCode::ACCEPTED, Json(json!({"mensagem": "Se o e-mail estiver cadastrado, enviamos um link para criar uma nova senha."})));
    let linha: Option<(i64, i64, String, i64)> =
        sqlx::query_as("SELECT id, escritorio_id, nome, ativo FROM usuarios WHERE email = ?").bind(p.email.trim().to_lowercase()).fetch_optional(&e.pool).await?;
    let Some((id, escritorio, nome, ativo)) = linha else { return Ok(resposta) };
    if ativo != 1 {
        return Ok(resposta);
    }
    let recentes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tokens_conta WHERE usuario_id = ? AND finalidade = 'redefinir' AND criado_em > datetime('now', '-1 hour')")
        .bind(id)
        .fetch_one(&e.pool)
        .await?;
    if recentes >= MAX_PEDIDOS_HORA {
        return Ok(resposta);
    }
    let token = criar_token(&e.pool, id, "redefinir", &format!("+{VALIDADE_REDEFINIR_MIN} minutes")).await?;
    let corpo = format!(
        "Olá, {nome}.\n\nRecebemos um pedido para criar uma nova senha na Ledvia. Abra o link abaixo (vale por {VALIDADE_REDEFINIR_MIN} minutos e só pode ser usado uma vez):\n{}/redefinir?token={token}\n\nSe não foi você, ignore este e-mail: sua senha continua a mesma.",
        app_url()
    );
    let email: String = sqlx::query_scalar("SELECT email FROM usuarios WHERE id = ?").bind(id).fetch_one(&e.pool).await?;
    dados::emails::enfileirar(&e.pool, Some(escritorio), Some(id), "redefinir_senha", &email, "Nova senha na Ledvia", &corpo).await?;
    Ok(resposta)
}

#[derive(Deserialize)]
pub struct ConsultaToken {
    pub token: String,
}

#[derive(Serialize)]
pub struct InfoToken {
    pub finalidade: String,
    pub nome: String,
    pub email: String,
}

async fn token_valido(pool: &SqlitePool, token: &str) -> Result<Option<(String, i64, String, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT t.token_hash, t.usuario_id, t.finalidade, u.nome FROM tokens_conta t JOIN usuarios u ON u.id = t.usuario_id
         WHERE t.token_hash = ? AND t.usado_em IS NULL AND t.expira_em > datetime('now') AND u.ativo = 1",
    )
    .bind(acesso::hash_token(token.trim()))
    .fetch_optional(pool)
    .await
}

/// Para a tela de "definir senha" saber se o link vale e cumprimentar a pessoa.
pub async fn consultar_token(State(e): State<AppEstado>, Query(c): Query<ConsultaToken>) -> Result<Json<InfoToken>, ErroApi> {
    let Some((_, uid, finalidade, nome)) = token_valido(&e.pool, &c.token).await? else {
        return Err(ErroApi { status: StatusCode::GONE, mensagem: "este link expirou ou já foi usado; peça um novo".into() });
    };
    let email: String = sqlx::query_scalar("SELECT email FROM usuarios WHERE id = ?").bind(uid).fetch_one(&e.pool).await?;
    Ok(Json(InfoToken { finalidade, nome, email }))
}

#[derive(Deserialize)]
pub struct Redefinicao {
    pub token: String,
    pub senha: String,
}

/// Define a nova senha (redefinição ou convite). Encerra as sessões abertas e revoga as chaves de acesso.
/// Com segundo fator ativo, a pessoa ainda precisa do código para entrar.
pub async fn redefinir_senha(State(e): State<AppEstado>, Json(r): Json<Redefinicao>) -> Result<Json<Value>, ErroApi> {
    acesso::validar_senha(&r.senha)?;
    let Some((hash_tok, uid, _, _)) = token_valido(&e.pool, &r.token).await? else {
        return Err(ErroApi { status: StatusCode::GONE, mensagem: "este link expirou ou já foi usado; peça um novo".into() });
    };
    let hash = acesso::hash_senha(&r.senha)?;
    let mut tx = e.pool.begin().await?;
    let usado = sqlx::query("UPDATE tokens_conta SET usado_em = datetime('now') WHERE token_hash = ? AND usado_em IS NULL")
        .bind(&hash_tok)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if usado == 0 {
        return Err(ErroApi { status: StatusCode::GONE, mensagem: "este link já foi usado".into() });
    }
    sqlx::query("UPDATE usuarios SET senha_hash = ?, falhas_login = 0, bloqueado_ate = NULL WHERE id = ?").bind(hash).bind(uid).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM sessoes WHERE usuario_id = ?").bind(uid).execute(&mut *tx).await?;
    // a troca de senha também revoga as chaves de acesso pessoais (MCP)
    crate::tokens_api::revogar_todas(&mut *tx, uid).await?;
    tx.commit().await?;
    Ok(Json(json!({"mensagem": "Senha definida. Entre com o seu e-mail e a nova senha. As chaves de acesso (MCP) foram revogadas; crie novas se precisar."})))
}

/// Sócio reenvia o convite de quem ainda não definiu a senha.
pub async fn reenviar_convite(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<StatusCode, ErroApi> {
    let pendente: Option<bool> = sqlx::query_scalar("SELECT senha_hash = '!convite' FROM usuarios WHERE id = ? AND escritorio_id = ? AND ativo = 1")
        .bind(id)
        .bind(u.escritorio_id)
        .fetch_optional(&e.pool)
        .await?;
    match pendente {
        None => Err(ErroApi::nao_encontrado("usuário não encontrado")),
        Some(false) => Err(ErroApi { status: StatusCode::CONFLICT, mensagem: "este usuário já definiu a senha".into() }),
        Some(true) => {
            enviar_convite(&e.pool, id, &u).await?;
            Ok(StatusCode::ACCEPTED)
        }
    }
}

// ---------- segundo fator ----------

#[derive(Serialize)]
pub struct InicioSegundoFator {
    pub segredo: String,
    pub uri: String,
}

/// Gera um segredo novo (ainda inativo) e devolve a chave e a URI do QR code.
pub async fn iniciar_2fa(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<InicioSegundoFator>, ErroApi> {
    if u.segundo_fator {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: "o segundo fator já está ativo; desative antes de trocar de aparelho".into() });
    }
    let segredo = crate::totp::novo_segredo();
    sqlx::query("UPDATE usuarios SET totp_segredo = ?, totp_ativo = 0, totp_ultimo_passo = NULL WHERE id = ?")
        .bind(e.cofre.cifrar(&json!(segredo)))
        .bind(u.id)
        .execute(&e.pool)
        .await?;
    let uri = crate::totp::uri(&segredo, &u.email, "Ledvia");
    Ok(Json(InicioSegundoFator { segredo, uri }))
}

#[derive(Deserialize)]
pub struct CodigoSegundoFator {
    pub codigo: String,
    /// Exigida para desativar.
    #[serde(default)]
    pub senha: Option<String>,
}

/// Código do aplicativo ou, sem o celular, um código de recuperação (gasta e avisa por e-mail).
async fn conferir_codigo_ou_recuperacao(e: &AppEstado, uid: i64, codigo: &str, para: &str) -> Result<(), ErroApi> {
    if !crate::recuperacao::e_de_recuperacao(codigo) {
        let r = conferir_codigo(e, uid, codigo).await;
        if r.is_err() {
            acesso::registrar_falha(&e.pool, uid).await?;
        }
        return r;
    }
    let Some(restantes) = crate::recuperacao::usar(&e.pool, uid, codigo).await? else {
        acesso::registrar_falha(&e.pool, uid).await?;
        return Err(ErroApi::requisicao("código de recuperação inválido ou já usado"));
    };
    crate::recuperacao::avisar(&e.pool, uid, "Código de recuperação usado", &format!("Um código de recuperação foi usado para {para}. Restam {restantes}.")).await?;
    Ok(())
}

async fn conferir_codigo(e: &AppEstado, uid: i64, codigo: &str) -> Result<(), ErroApi> {
    let (cifrado, ultimo): (Option<String>, Option<i64>) =
        sqlx::query_as("SELECT totp_segredo, totp_ultimo_passo FROM usuarios WHERE id = ?").bind(uid).fetch_one(&e.pool).await?;
    let segredo = cifrado
        .and_then(|c| e.cofre.decifrar(&c).ok())
        .and_then(|v| v.as_str().map(String::from))
        .ok_or_else(|| ErroApi::requisicao("comece a configuração do segundo fator de novo"))?;
    let passo = crate::totp::verificar(&segredo, codigo, chrono::Utc::now().timestamp(), ultimo)
        .ok_or_else(|| ErroApi::requisicao("código incorreto; confira o horário do celular e tente de novo"))?;
    sqlx::query("UPDATE usuarios SET totp_ultimo_passo = ? WHERE id = ?").bind(passo).bind(uid).execute(&e.pool).await?;
    Ok(())
}

#[derive(Serialize)]
pub struct CodigosRecuperacao {
    /// Mostrados uma vez só; no banco fica o hash.
    pub codigos: Vec<String>,
}

/// Ativa o segundo fator depois de conferir o primeiro código e devolve os códigos de recuperação.
pub async fn ativar_2fa(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(c): Json<CodigoSegundoFator>) -> Result<Json<CodigosRecuperacao>, ErroApi> {
    conferir_codigo(&e, u.id, &c.codigo).await?;
    sqlx::query("UPDATE usuarios SET totp_ativo = 1 WHERE id = ?").bind(u.id).execute(&e.pool).await?;
    Ok(Json(CodigosRecuperacao { codigos: crate::recuperacao::substituir(&e.pool, u.id).await? }))
}

/// Quantos códigos de recuperação ainda valem.
pub async fn codigos_restantes(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Value>, ErroApi> {
    Ok(Json(json!({"restantes": crate::recuperacao::restantes(&e.pool, u.id).await?, "total": crate::recuperacao::QUANTIDADE})))
}

/// Gera códigos novos (os antigos deixam de valer). Exige a senha e um código.
pub async fn gerar_codigos(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(c): Json<CodigoSegundoFator>) -> Result<Json<CodigosRecuperacao>, ErroApi> {
    if !u.segundo_fator {
        return Err(ErroApi::requisicao("ative o segundo fator antes"));
    }
    conferir_senha(&e, u.id, c.senha.as_deref()).await?;
    conferir_codigo_ou_recuperacao(&e, u.id, &c.codigo, "gerar códigos novos").await?;
    Ok(Json(CodigosRecuperacao { codigos: crate::recuperacao::substituir(&e.pool, u.id).await? }))
}

async fn conferir_senha(e: &AppEstado, uid: i64, senha: Option<&str>) -> Result<(), ErroApi> {
    acesso::exigir_desbloqueado(&e.pool, uid).await?;
    let hash: String = sqlx::query_scalar("SELECT senha_hash FROM usuarios WHERE id = ?").bind(uid).fetch_one(&e.pool).await?;
    if !senha.is_some_and(|s| acesso::senha_confere(s, &hash)) {
        acesso::registrar_falha(&e.pool, uid).await?;
        return Err(ErroApi { status: StatusCode::UNAUTHORIZED, mensagem: "senha incorreta".into() });
    }
    Ok(())
}

/// O sócio zera o segundo fator de alguém da equipe que perdeu o celular e os códigos. A pessoa
/// sai de todas as sessões e configura de novo no próximo login. Fica na auditoria.
pub async fn zerar_2fa(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, axum::extract::Path(id): axum::extract::Path<i64>) -> Result<StatusCode, ErroApi> {
    if id == u.id {
        return Err(ErroApi::requisicao("para o seu próprio acesso, use um código de recuperação em Conta"));
    }
    let n = sqlx::query("UPDATE usuarios SET totp_ativo = 0, totp_segredo = NULL, totp_ultimo_passo = NULL WHERE id = ? AND escritorio_id = ?")
        .bind(id)
        .bind(u.escritorio_id)
        .execute(&e.pool)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ErroApi::nao_encontrado("usuário não encontrado"));
    }
    crate::recuperacao::apagar(&e.pool, id).await?;
    sqlx::query("DELETE FROM sessoes WHERE usuario_id = ?").bind(id).execute(&e.pool).await?;
    crate::tokens_api::revogar_todas(&e.pool, id).await?;
    crate::recuperacao::avisar(&e.pool, id, "Segundo fator zerado", &format!("{} zerou o segundo fator do seu acesso. No próximo login, configure o aplicativo autenticador de novo. As chaves de acesso (MCP) foram revogadas.", u.nome)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Desativa (ou troca de aparelho): exige a senha e um código do aplicativo ou de recuperação.
pub async fn desativar_2fa(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(c): Json<CodigoSegundoFator>) -> Result<StatusCode, ErroApi> {
    conferir_senha(&e, u.id, c.senha.as_deref()).await?;
    conferir_codigo_ou_recuperacao(&e, u.id, &c.codigo, "desativar o segundo fator").await?;
    sqlx::query("UPDATE usuarios SET totp_ativo = 0, totp_segredo = NULL, totp_ultimo_passo = NULL WHERE id = ?").bind(u.id).execute(&e.pool).await?;
    crate::recuperacao::apagar(&e.pool, u.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- cadastro de escritório ----------

#[derive(Deserialize)]
pub struct Cadastro {
    pub escritorio: String,
    pub nome: String,
    pub email: String,
    pub senha: String,
}

/// Cria um escritório novo e o sócio. Só com `CADASTRO_ABERTO=1`.
pub async fn cadastrar_escritorio(State(e): State<AppEstado>, Json(c): Json<Cadastro>) -> Result<(StatusCode, Json<Sessao>), ErroApi> {
    if !cadastro_aberto() {
        return Err(ErroApi { status: StatusCode::FORBIDDEN, mensagem: "o cadastro de novos escritórios está fechado; fale com a Ledvia".into() });
    }
    let email = acesso::validar_email(&c.email)?;
    acesso::validar_senha(&c.senha)?;
    if c.escritorio.trim().is_empty() || c.nome.trim().is_empty() {
        return Err(ErroApi::requisicao("informe o nome do escritório e o seu nome"));
    }
    let hash = acesso::hash_senha(&c.senha)?;
    let mut tx = e.pool.begin().await?;
    let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES (?) RETURNING id").bind(c.escritorio.trim()).fetch_one(&mut *tx).await?;
    let id: i64 = sqlx::query_scalar("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, ?, ?, ?, 'socio') RETURNING id")
        .bind(esc)
        .bind(c.nome.trim())
        .bind(&email)
        .bind(hash)
        .fetch_one(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(d) if d.message().contains("UNIQUE") => ErroApi { status: StatusCode::CONFLICT, mensagem: "já existe uma conta com este e-mail; faça login".into() },
            _ => err.into(),
        })?;
    tx.commit().await?;
    let token = acesso::criar_sessao(&e.pool, id).await?;
    Ok((StatusCode::CREATED, Json(Sessao { token, usuario: acesso::obter_usuario(&e.pool, id).await? })))
}

/// Limpeza periódica: sessões e tokens vencidos.
pub async fn limpar_vencidos(pool: &SqlitePool) -> Result<u64, sqlx::Error> {
    let a = sqlx::query("DELETE FROM sessoes WHERE expira_em <= datetime('now')").execute(pool).await?.rows_affected();
    let b = sqlx::query("DELETE FROM tokens_conta WHERE expira_em <= datetime('now', '-7 days')").execute(pool).await?.rows_affected();
    Ok(a + b)
}
