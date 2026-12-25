//! Ledvia — servidor HTTP.
//!
//! Variáveis: DATABASE_URL (padrão sqlite://contabil.db?mode=rwc), PORT (8080),
//! ANTHROPIC_API_KEY (assistente e explicações), MODELO_IA (claude-opus-5-5),
//! CHAVE_CREDENCIAIS (32 bytes base64 para cifrar credenciais das fontes),
//! APP_URL (endereço público, para links de e-mail), EMAIL_WEBHOOK_URL /
//! EMAIL_WEBHOOK_TOKEN ou EMAIL_DIR (envio de e-mails), CADASTRO_ABERTO=1,
//! EXIGIR_2FA_SOCIO=1, AGENDADOR=desligado, WHATSAPP_TOKEN / WHATSAPP_PHONE_NUMBER_ID
//! (envio pela Cloud API; também WHATSAPP_TEMPLATE, WHATSAPP_IDIOMA, WHATSAPP_API_URL) e
//! WHATSAPP_APP_SECRET / WHATSAPP_VERIFY_TOKEN (webhook das respostas), RESEND_API_KEY /
//! EMAIL_REMETENTE / EMAIL_RESPONDER_PARA (e-mail pelo Resend) e SENTRY_DSN / SENTRY_AMBIENTE
//! (rastreamento de erros).

use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

fn main() -> anyhow::Result<()> {
    // o Sentry liga antes do runtime, para pegar pânicos desde o começo
    let sentry = backend::observabilidade::iniciar();
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=info")))
        .with(tracing_subscriber::fmt::layer())
        .with(sentry.as_ref().map(|_| backend::observabilidade::camada()))
        .init();
    if sentry.is_some() {
        tracing::info!("rastreamento de erros (Sentry) ligado");
    }
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(servir())
}

async fn servir() -> anyhow::Result<()> {
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://contabil.db?mode=rwc".into());
    let porta: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);

    let estado = backend::estado_do_ambiente(&url).await?;
    tracing::info!(
        banco = %url,
        ia = estado.ia.is_some(),
        "Ledvia iniciado em http://localhost:{porta}"
    );
    backend::iniciar_fila_de_importacoes(estado.clone());
    backend::iniciar_arrumacao_de_arquivos(estado.clone());
    backend::iniciar_agendador(estado.clone());
    backend::iniciar_chaves_de_descricao(estado.clone());
    backend::iniciar_caixa_de_saida(estado.clone());
    let app = backend::rotas(estado);
    let ouvinte = tokio::net::TcpListener::bind(("0.0.0.0", porta)).await?;
    axum::serve(ouvinte, app).await?;
    Ok(())
}
