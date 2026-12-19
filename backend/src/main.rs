//! Ledvia — servidor HTTP.
//!
//! Variáveis: DATABASE_URL (padrão sqlite://contabil.db?mode=rwc), PORT (8080),
//! ANTHROPIC_API_KEY (assistente e explicações), MODELO_IA (claude-opus-5-5),
//! CHAVE_CREDENCIAIS (32 bytes base64 para cifrar credenciais das fontes).

use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=info")))
        .init();

    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://contabil.db?mode=rwc".into());
    let porta: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);

    let estado = backend::estado_do_ambiente(&url).await?;
    tracing::info!(
        banco = %url,
        ia = estado.ia.is_some(),
        "Ledvia iniciado em http://localhost:{porta}"
    );
    backend::iniciar_agendador(estado.clone());
    let app = backend::rotas(estado);
    let ouvinte = tokio::net::TcpListener::bind(("0.0.0.0", porta)).await?;
    axum::serve(ouvinte, app).await?;
    Ok(())
}
