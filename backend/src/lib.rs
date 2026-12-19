//! Contábil IA — back-end (axum). Biblioteca para permitir testes HTTP.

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
