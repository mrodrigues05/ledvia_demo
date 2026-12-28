//! E-mails do sistema (conta e operação) e os enviadores de e-mail.
//!
//! Mesmo padrão dos avisos ao cliente: quem gera só grava na caixa de saída
//! (`emails_sistema`); um laço em segundo plano despacha com o enviador
//! configurado. Sem enviador, os e-mails ficam pendentes e o sócio vê a
//! contagem na tela de operação.
//!
//! Enviadores incluídos (escolha por variável de ambiente):
//! - `RESEND_API_KEY` (+ `EMAIL_REMETENTE`, `EMAIL_RESPONDER_PARA`): Resend (plano grátis
//!   com cerca de 3 mil e-mails por mês; o remetente precisa ser de um domínio verificado lá);
//! - `EMAIL_WEBHOOK_URL` (+ `EMAIL_WEBHOOK_TOKEN`): POST JSON `{para, assunto, texto}`
//!   para um serviço de e-mail transacional ou um relé próprio;
//! - `EMAIL_DIR`: grava cada e-mail como arquivo `.eml` (desenvolvimento e piloto).

use serde::Serialize;
use sqlx::SqlitePool;

use crate::avisos::Enviador;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct EmailSistema {
    pub id: i64,
    pub tipo: String,
    pub destino: String,
    pub assunto: String,
    pub corpo: String,
    pub status: String,
    pub criado_em: String,
}

/// Grava um e-mail na caixa de saída. `tipo`: redefinir_senha | convite | alerta_operacao.
pub async fn enfileirar(
    pool: &SqlitePool,
    escritorio_id: Option<i64>,
    usuario_id: Option<i64>,
    tipo: &str,
    destino: &str,
    assunto: &str,
    corpo: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO emails_sistema (escritorio_id, usuario_id, tipo, destino, assunto, corpo) VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(escritorio_id)
    .bind(usuario_id)
    .bind(tipo)
    .bind(destino)
    .bind(assunto)
    .bind(corpo)
    .fetch_one(pool)
    .await
}

/// Alerta de operação para os sócios ativos do escritório (fonte com erro,
/// lote de fechamentos com falha...). Não repete um alerta igual ainda pendente.
/// Devolve quantos e-mails entraram na fila.
pub async fn alertar_socios(pool: &SqlitePool, escritorio_id: i64, assunto: &str, corpo: &str) -> Result<usize, sqlx::Error> {
    let r = sqlx::query(
        "INSERT INTO emails_sistema (escritorio_id, usuario_id, tipo, destino, assunto, corpo)
         SELECT ?1, u.id, 'alerta_operacao', u.email, ?2, ?3 FROM usuarios u
         WHERE u.escritorio_id = ?1 AND u.papel = 'socio' AND u.ativo = 1
           AND NOT EXISTS (SELECT 1 FROM emails_sistema m WHERE m.usuario_id = u.id AND m.assunto = ?2 AND m.status = 'pendente')",
    )
    .bind(escritorio_id)
    .bind(assunto)
    .bind(corpo)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() as usize)
}

/// Até 5 tentativas por e-mail; depois fica como `falhou` para o sócio ver.
const MAX_TENTATIVAS: i64 = 5;

/// Envia os e-mails pendentes. Depois do envio, apaga links de uso único do corpo.
pub async fn despachar<E: Enviador>(pool: &SqlitePool, enviador: &E, limite: i64) -> Result<(usize, usize), sqlx::Error> {
    let pendentes: Vec<EmailSistema> = sqlx::query_as(
        "SELECT id, tipo, destino, assunto, corpo, status, criado_em FROM emails_sistema
         WHERE status = 'pendente' ORDER BY id LIMIT ?",
    )
    .bind(limite)
    .fetch_all(pool)
    .await?;
    let (mut ok, mut falhas) = (0, 0);
    for m in pendentes {
        match enviador.enviar(&m.destino, &m.assunto, &m.corpo).await {
            Ok(()) => {
                let corpo = if m.tipo == "alerta_operacao" { m.corpo.clone() } else { "[link de uso único removido após o envio]".to_string() };
                sqlx::query("UPDATE emails_sistema SET status = 'enviado', enviado_em = datetime('now'), erro = NULL, corpo = ? WHERE id = ?")
                    .bind(corpo)
                    .bind(m.id)
                    .execute(pool)
                    .await?;
                ok += 1;
            }
            Err(e) => {
                sqlx::query(
                    "UPDATE emails_sistema SET tentativas = tentativas + 1, erro = ?,
                        status = CASE WHEN tentativas + 1 >= ? THEN 'falhou' ELSE 'pendente' END WHERE id = ?",
                )
                .bind(e)
                .bind(MAX_TENTATIVAS)
                .bind(m.id)
                .execute(pool)
                .await?;
                falhas += 1;
            }
        }
    }
    Ok((ok, falhas))
}

/// Uma mensagem que ainda não saiu (ou falhou), para o escritório ver a fila.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NaFila {
    /// convite | redefinir_senha | alerta_operacao | aviso (ao cliente: pedido, mês revisado)
    pub tipo: String,
    pub canal: String,
    pub destino: String,
    pub assunto: String,
    /// pendente | falhou
    pub status: String,
    pub criado_em: String,
    pub erro: Option<String>,
}

/// O que está na caixa de saída sem ter saído: e-mails do escritório e avisos aos
/// clientes de `clientes` (ids). Sem o corpo: convites levam link de uso único.
pub async fn fila(pool: &SqlitePool, escritorio_id: i64, clientes: &[i64], limite: i64) -> Result<Vec<NaFila>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM (
            SELECT tipo, 'email' AS canal, destino, assunto, status, criado_em, erro FROM emails_sistema
             WHERE escritorio_id = ?1 AND status IN ('pendente', 'falhou')
            UNION ALL
            SELECT 'aviso', canal, destino, assunto, status, criado_em, erro FROM avisos
             WHERE status NOT IN ('enviado', 'cancelado') AND cliente_id IN (SELECT value FROM json_each(?2))
         ) ORDER BY criado_em DESC LIMIT ?3",
    )
    .bind(escritorio_id)
    .bind(serde_json::to_string(clientes).unwrap_or_else(|_| "[]".into()))
    .bind(limite)
    .fetch_all(pool)
    .await
}

/// Contagem por status (tela de operação).
pub async fn contagem(pool: &SqlitePool) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as("SELECT status, COUNT(*) FROM emails_sistema GROUP BY status ORDER BY status").fetch_all(pool).await
}

// ---------- enviadores ----------

/// Grava cada e-mail num arquivo `.eml` (abre em qualquer cliente de e-mail).
pub struct EnviadorArquivo {
    pub dir: std::path::PathBuf,
}

impl Enviador for EnviadorArquivo {
    fn canal(&self) -> &'static str {
        "email"
    }
    async fn enviar(&self, destino: &str, assunto: &str, corpo: &str) -> Result<(), String> {
        tokio::fs::create_dir_all(&self.dir).await.map_err(|e| e.to_string())?;
        let nome = format!(
            "{}-{}.eml",
            chrono::Utc::now().format("%Y%m%dT%H%M%S%.6f"),
            crate::util::sha256_hex(format!("{destino}{assunto}").as_bytes()).get(..8).unwrap_or("x")
        );
        let texto = format!("To: {destino}\r\nSubject: {assunto}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{corpo}\r\n");
        tokio::fs::write(self.dir.join(nome), texto).await.map_err(|e| e.to_string())
    }
}

/// POST JSON para um serviço de e-mail transacional (ou relé próprio).
pub struct EnviadorWebhook {
    pub url: String,
    pub token: Option<String>,
    pub http: reqwest::Client,
}

impl Enviador for EnviadorWebhook {
    fn canal(&self) -> &'static str {
        "email"
    }
    async fn enviar(&self, destino: &str, assunto: &str, corpo: &str) -> Result<(), String> {
        let mut req = self.http.post(&self.url).json(&serde_json::json!({"para": destino, "assunto": assunto, "texto": corpo}));
        if let Some(t) = &self.token {
            req = req.bearer_auth(t);
        }
        let r = req.timeout(std::time::Duration::from_secs(20)).send().await.map_err(|e| e.to_string())?;
        if r.status().is_success() { Ok(()) } else { Err(format!("provedor respondeu {}", r.status())) }
    }
}

/// Remetente de teste do Resend: só entrega para o e-mail dono da conta. Serve para conferir a
/// chave antes de verificar o domínio.
pub const REMETENTE_TESTE_RESEND: &str = "Ledvia <onboarding@resend.dev>";

/// Resend (api.resend.com): POST /emails com `{from, to, subject, text}`.
pub struct EnviadorResend {
    pub chave: String,
    pub remetente: String,
    pub responder_para: Option<String>,
    pub base_url: String,
    pub http: reqwest::Client,
}

impl EnviadorResend {
    pub fn novo(chave: String, remetente: Option<String>, responder_para: Option<String>) -> Self {
        EnviadorResend {
            chave,
            remetente: remetente.unwrap_or_else(|| REMETENTE_TESTE_RESEND.into()),
            responder_para,
            base_url: "https://api.resend.com".into(),
            http: reqwest::Client::new(),
        }
    }
}

impl Enviador for EnviadorResend {
    fn canal(&self) -> &'static str {
        "email"
    }
    async fn enviar(&self, destino: &str, assunto: &str, corpo: &str) -> Result<(), String> {
        let mut msg = serde_json::json!({"from": self.remetente, "to": [destino], "subject": assunto, "text": corpo});
        if let Some(r) = &self.responder_para {
            msg["reply_to"] = r.as_str().into();
        }
        let r = self
            .http
            .post(format!("{}/emails", self.base_url))
            .bearer_auth(&self.chave)
            .json(&msg)
            .timeout(std::time::Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| format!("Resend fora do ar: {e}"))?;
        let status = r.status();
        // o plano grátis limita as requisições por segundo: um respiro entre e-mails
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        if status.is_success() {
            return Ok(());
        }
        // a mensagem de erro do Resend explica (domínio não verificado, chave inválida...)
        let detalhe = r.json::<serde_json::Value>().await.ok().and_then(|v| v["message"].as_str().map(String::from)).unwrap_or_default();
        Err(format!("Resend respondeu {status}: {detalhe}").trim_end_matches([':', ' ']).to_string())
    }
}

/// O enviador configurado no ambiente, se houver.
pub enum EnviadorConfigurado {
    Resend(EnviadorResend),
    Webhook(EnviadorWebhook),
    Arquivo(EnviadorArquivo),
}

impl EnviadorConfigurado {
    pub fn do_ambiente() -> Option<Self> {
        let var = |n: &str| std::env::var(n).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        if let Some(chave) = var("RESEND_API_KEY") {
            return Some(Self::Resend(EnviadorResend::novo(chave, var("EMAIL_REMETENTE"), var("EMAIL_RESPONDER_PARA"))));
        }
        if let Ok(url) = std::env::var("EMAIL_WEBHOOK_URL")
            && !url.trim().is_empty()
        {
            return Some(Self::Webhook(EnviadorWebhook {
                url,
                token: std::env::var("EMAIL_WEBHOOK_TOKEN").ok().filter(|t| !t.is_empty()),
                http: reqwest::Client::new(),
            }));
        }
        std::env::var("EMAIL_DIR").ok().filter(|d| !d.trim().is_empty()).map(|d| Self::Arquivo(EnviadorArquivo { dir: d.into() }))
    }

    pub fn descricao(&self) -> &'static str {
        match self {
            Self::Resend(r) if r.remetente == REMETENTE_TESTE_RESEND => "Resend (remetente de teste: só entrega para o dono da conta; defina EMAIL_REMETENTE)",
            Self::Resend(_) => "Resend",
            Self::Webhook(_) => "webhook",
            Self::Arquivo(_) => "arquivo",
        }
    }
}

impl Enviador for EnviadorConfigurado {
    fn canal(&self) -> &'static str {
        "email"
    }
    async fn enviar(&self, destino: &str, assunto: &str, corpo: &str) -> Result<(), String> {
        match self {
            Self::Resend(r) => r.enviar(destino, assunto, corpo).await,
            Self::Webhook(w) => w.enviar(destino, assunto, corpo).await,
            Self::Arquivo(a) => a.enviar(destino, assunto, corpo).await,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn arquivo_e_remocao_do_link() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let dir = tempfile::tempdir().unwrap();
        enfileirar(&pool, None, None, "redefinir_senha", "ana@x.com", "Redefinir senha", "Link: https://app/redefinir?token=abc").await.unwrap();
        enfileirar(&pool, None, None, "alerta_operacao", "socio@x.com", "Fonte com erro", "A fonte Omie falhou.").await.unwrap();
        let e = EnviadorArquivo { dir: dir.path().into() };
        assert_eq!(despachar(&pool, &e, 10).await.unwrap(), (2, 0));
        let corpos: Vec<String> = sqlx::query_scalar("SELECT corpo FROM emails_sistema ORDER BY id").fetch_all(&pool).await.unwrap();
        assert!(!corpos[0].contains("token=abc"), "link de uso único não fica guardado");
        assert_eq!(corpos[1], "A fonte Omie falhou.");
        let arquivos: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(arquivos.len(), 2);
    }

    #[tokio::test]
    async fn webhook_com_falha_e_nova_tentativa() {
        use wiremock::matchers::{header, method};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let srv = MockServer::start().await;
        Mock::given(method("POST")).and(header("authorization", "Bearer t")).respond_with(ResponseTemplate::new(500)).up_to_n_times(1).mount(&srv).await;
        Mock::given(method("POST")).respond_with(ResponseTemplate::new(202)).mount(&srv).await;
        enfileirar(&pool, None, None, "convite", "bia@x.com", "Convite", "Link").await.unwrap();
        let w = EnviadorWebhook { url: srv.uri(), token: Some("t".into()), http: reqwest::Client::new() };
        assert_eq!(despachar(&pool, &w, 10).await.unwrap(), (0, 1));
        assert_eq!(despachar(&pool, &w, 10).await.unwrap(), (1, 0), "segue pendente e é reenviado");
    }

    #[tokio::test]
    async fn resend_envia_e_explica_a_recusa() {
        use wiremock::matchers::{body_partial_json, header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let srv = MockServer::start().await;
        Mock::given(method("POST")).and(path("/emails")).and(header("authorization", "Bearer re_teste"))
            .and(body_partial_json(serde_json::json!({"to": ["bia@x.com"], "from": "Ledvia <avisos@ledvia.com.br>", "reply_to": "contato@escritorio.com.br", "subject": "Convite"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"id": "e1"}))).mount(&srv).await;
        Mock::given(method("POST")).and(path("/emails"))
            .respond_with(ResponseTemplate::new(403).set_body_json(serde_json::json!({"statusCode": 403, "name": "validation_error", "message": "The ledvia.com.br domain is not verified."})))
            .mount(&srv).await;
        let mut r = EnviadorResend::novo("re_teste".into(), Some("Ledvia <avisos@ledvia.com.br>".into()), Some("contato@escritorio.com.br".into()));
        r.base_url = srv.uri();
        enfileirar(&pool, None, None, "convite", "bia@x.com", "Convite", "Link").await.unwrap();
        assert_eq!(despachar(&pool, &r, 10).await.unwrap(), (1, 0));
        // domínio não verificado: o motivo fica gravado para a tela de operação
        enfileirar(&pool, None, None, "convite", "outro@x.com", "Outro", "Link").await.unwrap();
        assert_eq!(despachar(&pool, &r, 10).await.unwrap(), (0, 1));
        let erro: String = sqlx::query_scalar("SELECT erro FROM emails_sistema WHERE destino = 'outro@x.com'").fetch_one(&pool).await.unwrap();
        assert_eq!(erro, "Resend respondeu 403 Forbidden: The ledvia.com.br domain is not verified.");
        assert_eq!(EnviadorResend::novo("k".into(), None, None).remetente, REMETENTE_TESTE_RESEND);
    }
}
