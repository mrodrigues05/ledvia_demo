//! IA agêntica: agente com ferramentas (chat) e explicação do fechamento.
//! Usa o SDK oficial da Anthropic para Rust (`anthropic`).

pub mod agente;
pub mod fechamento;
pub mod ferramentas;
pub mod fila;
pub mod guarda_sql;
pub mod planilha;
pub mod prompt;
pub use motor::verificador;

use anthropic::types::beta::messages::{BetaContentBlock, BetaMessage};

pub const MODELO_PADRAO: &str = "claude-opus-5-5";

/// Preço de lista por milhão de tokens (US$): entrada, saída, leitura de cache, gravação de cache.
/// Só para estimar custo na tela de operação; a fatura oficial é a do Console.
pub fn preco_por_mtok(modelo: &str) -> Option<(f64, f64, f64, f64)> {
    match modelo {
        "claude-opus-5-5" => Some((4.0, 20.0, 0.20, 5.0)),
        "claude-sonnet-5-5" => Some((2.0, 10.0, 0.10, 2.5)),
        "claude-haiku-5-5" => Some((0.10, 0.50, 0.01, 0.125)),
        _ => None,
    }
}

/// Registra os tokens de uma chamada. `cliente_ref` identifica o escritório
/// (na conversa do escritório todo, qualquer cliente visível serve).
pub async fn registrar_uso(
    pool: &sqlx::SqlitePool,
    cliente: Option<i64>,
    cliente_ref: Option<i64>,
    escritorio: Option<i64>,
    origem: &str,
    modelo: &str,
    u: &anthropic::types::beta::messages::BetaUsage,
) {
    let r = sqlx::query(
        "INSERT INTO uso_ia (escritorio_id, cliente_id, origem, modelo, tokens_entrada, tokens_saida, tokens_cache_lido, tokens_cache_gravado)
         VALUES (COALESCE(?, (SELECT escritorio_id FROM clientes WHERE id = ?)), ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(escritorio)
    .bind(cliente_ref.or(cliente))
    .bind(cliente)
    .bind(origem)
    .bind(modelo)
    .bind(u.input_tokens)
    .bind(u.output_tokens)
    .bind(u.cache_read_input_tokens.unwrap_or(0))
    .bind(u.cache_creation_input_tokens.unwrap_or(0))
    .execute(pool)
    .await;
    if let Err(e) = r {
        tracing::warn!("não foi possível registrar o uso da IA: {e}");
    }
}
pub const BETA_FALLBACK: &str = "server-side-fallback-2026-07-01";

/// O que uma conversa pode enxergar: um cliente (conversa de cliente) ou
/// todos os clientes do escritório (conversa do escritório). Nunca outro escritório.
#[derive(Debug, Clone, Default)]
pub struct Escopo {
    pub cliente: Option<i64>,
    pub permitidos: Vec<i64>,
}

impl Escopo {
    /// Clientes que o SQL pode ler.
    pub fn clientes_sql(&self) -> Vec<i64> {
        match self.cliente {
            Some(c) => vec![c],
            None => self.permitidos.clone(),
        }
    }

    /// Cliente de uma ferramenta: o da conversa ou, na conversa do escritório, o pedido (se permitido).
    pub fn resolver(&self, pedido: Option<i64>) -> Result<i64, String> {
        if let Some(c) = self.cliente {
            return Ok(c);
        }
        match pedido {
            Some(c) if self.permitidos.contains(&c) => Ok(c),
            Some(c) => Err(format!("cliente {c} não encontrado")),
            None => Err("informe cliente_id (conversa do escritório todo)".into()),
        }
    }

    /// Filtro opcional (verificações e fontes): só clientes permitidos.
    pub fn filtro(&self, pedido: Option<i64>) -> Result<Option<i64>, String> {
        match (self.cliente, pedido) {
            (Some(c), _) => Ok(Some(c)),
            (None, None) => Ok(None),
            (None, Some(c)) => self.resolver(Some(c)).map(Some),
        }
    }

    pub fn ve(&self, cliente: i64) -> bool {
        self.clientes_sql().contains(&cliente)
    }
}

/// Cliente da API + modelo configurado.
#[derive(Clone)]
pub struct Ia {
    pub cliente: anthropic::Client,
    pub modelo: String,
}

impl Ia {
    /// Cria a partir do ambiente (ANTHROPIC_API_KEY, ANTHROPIC_AUTH_TOKEN ou
    /// perfil do `ant auth login`). `None` se não houver credencial.
    pub fn do_ambiente() -> Option<Ia> {
        let modelo = modelo_configurado();
        // `Client::from_env()` adia a falha de credencial para a primeira
        // requisição; por isso verificamos antes se existe alguma credencial.
        if !credencial_disponivel() {
            tracing::warn!("IA não configurada: defina ANTHROPIC_API_KEY (ou faça `ant auth login`) para habilitar o assistente.");
            return None;
        }
        match anthropic::Client::from_env() {
            Ok(cliente) => Some(Ia { cliente, modelo }),
            Err(e) => {
                tracing::warn!("IA não configurada ({e}). Defina ANTHROPIC_API_KEY para habilitar o assistente.");
                None
            }
        }
    }
}

fn env_definida(nome: &str) -> bool {
    std::env::var(nome).is_ok_and(|v| !v.trim().is_empty())
}

/// Há credencial para a API? Chave/token no ambiente, perfil do `ant` CLI
/// (ANTHROPIC_PROFILE, ANTHROPIC_CONFIG_DIR ou ~/.config/anthropic) ou
/// identidade de workload.
pub fn credencial_disponivel() -> bool {
    if ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_PROFILE", "ANTHROPIC_CONFIG_DIR", "ANTHROPIC_FEDERATION_RULE_ID"]
        .iter()
        .any(|v| env_definida(v))
    {
        return true;
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    base.is_some_and(|b| b.join("anthropic").is_dir())
}

/// Modelo configurado (para /api/saude), mesmo sem credencial.
pub fn modelo_configurado() -> String {
    std::env::var("MODELO_IA").ok().filter(|m| !m.trim().is_empty()).unwrap_or_else(|| MODELO_PADRAO.into())
}

/// Depois de um fallback no servidor, blocos de raciocínio e chamadas de
/// ferramenta ANTES do último bloco `fallback` vieram do modelo que recusou:
/// removemos esses blocos (mantendo textos e o próprio `fallback`) antes de
/// devolver a mensagem na conversa.
pub fn limpar_antes_do_fallback(msg: &mut BetaMessage) {
    let Some(pos) = msg.content.iter().rposition(|b| b.kind() == "fallback") else { return };
    let mut i = 0;
    msg.content.retain(|b| {
        let manter = i >= pos || matches!(b, BetaContentBlock::Text(_));
        i += 1;
        manter
    });
}
