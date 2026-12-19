//! Ledvia — back-end (axum). Biblioteca para permitir testes HTTP.

pub mod acesso;
pub mod api;
pub mod ia;

use std::path::Path;
use std::sync::Arc;

pub use api::{AppEstado, Estado, rotas};

/// Monta o estado da aplicação a partir do ambiente.
pub async fn estado_do_ambiente(url_banco: &str) -> anyhow::Result<AppEstado> {
    let pool = dados::conectar(url_banco).await?;
    let pool_leitura = dados::conectar_leitura(url_banco).await?;
    let cofre = dados::cofre::Cofre::do_ambiente(Path::new(".chave_credenciais"))?;
    Ok(Arc::new(Estado { pool, pool_leitura, cofre, ia: ia::Ia::do_ambiente() }))
}

/// Agendador das sincronizações: a cada minuto, executa as fontes cuja hora
/// chegou. Desligue com `AGENDADOR=desligado` (por exemplo, com várias
/// instâncias e um processo de agendamento separado).
pub fn iniciar_agendador(estado: AppEstado) {
    if std::env::var("AGENDADOR").is_ok_and(|v| v == "desligado") {
        tracing::info!("agendador desligado (AGENDADOR=desligado)");
        return;
    }
    tokio::spawn(async move {
        let mut relogio = tokio::time::interval(std::time::Duration::from_secs(60));
        relogio.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            relogio.tick().await;
            match dados::agenda::executar_pendentes(&estado.pool, &estado.cofre, dados::agenda::agora()).await {
                Ok(feitas) if !feitas.is_empty() => tracing::info!(n = feitas.len(), "sincronizações agendadas executadas"),
                Ok(_) => {}
                Err(e) => tracing::error!("agendador: {e}"),
            }
        }
    });
}
