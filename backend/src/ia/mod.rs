//! IA agêntica: agente com ferramentas (chat) e explicação do fechamento.
//! Usa o SDK oficial da Anthropic para Rust (`anthropic`).

pub mod agente;
pub mod fechamento;
pub mod ferramentas;
pub mod fila;
pub mod guarda_sql;
pub mod planilha;
pub mod prompt;
pub mod registro;
pub mod regras;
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

/// Origens conhecidas de chamadas à IA (o banco aceita texto livre; quem valida é o código).
pub const ORIGENS: [&str; 8] =
    ["chat", "fechamento", "fechamento_correcao", "leitura_planilha", "classificacao_planilha", "correcao_planilha", "preparar_mes", "rotina"];

/// A que se refere uma chamada à IA, para o registro.
#[derive(Debug, Clone, Default)]
pub struct Chamada {
    pub origem: &'static str,
    pub cliente: Option<i64>,
    /// Cliente que identifica o escritório quando `cliente` é vazio (conversa do escritório todo).
    pub cliente_ref: Option<i64>,
    pub escritorio: Option<i64>,
    /// "conversa:12", "importacao:5", "fechamento:2026-11"...
    pub referencia: Option<String>,
}

/// Resultado de uma chamada, para o registro.
#[derive(Debug, Default)]
pub struct Desfecho<'a> {
    pub usage: Option<&'a anthropic::types::beta::messages::BetaUsage>,
    pub parada: Option<String>,
    pub ferramentas: Vec<String>,
    pub erro: Option<String>,
}

/// Nome do motivo de parada como a API escreve ("tool_use", "end_turn"...).
pub fn nome_parada<T: serde::Serialize>(p: &T) -> Option<String> {
    serde_json::to_value(p).ok().and_then(|v| v.as_str().map(str::to_string))
}

/// Registra uma chamada à IA (tokens, tempo, parada, ferramentas, erro). Nunca falha a operação.
/// Devolve o id do registro, para marcar depois a regra que a resposta quebrar.
pub async fn registrar(pool: &sqlx::SqlitePool, c: &Chamada, modelo: &str, inicio: std::time::Instant, d: Desfecho<'_>) -> Option<i64> {
    debug_assert!(ORIGENS.contains(&c.origem), "origem desconhecida: {}", c.origem);
    let u = d.usage;
    let r = sqlx::query_scalar(
        "INSERT INTO uso_ia (escritorio_id, cliente_id, origem, modelo, tokens_entrada, tokens_saida, tokens_cache_lido, tokens_cache_gravado,
                             duracao_ms, parada, ferramentas, referencia, erro)
         VALUES (COALESCE(?, (SELECT escritorio_id FROM clientes WHERE id = ?)), ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(c.escritorio)
    .bind(c.cliente_ref.or(c.cliente))
    .bind(c.cliente)
    .bind(c.origem)
    .bind(modelo)
    .bind(u.map(|u| u.input_tokens).unwrap_or(0))
    .bind(u.map(|u| u.output_tokens).unwrap_or(0))
    .bind(u.and_then(|u| u.cache_read_input_tokens).unwrap_or(0))
    .bind(u.and_then(|u| u.cache_creation_input_tokens).unwrap_or(0))
    .bind(inicio.elapsed().as_millis() as i64)
    .bind(d.parada)
    .bind((!d.ferramentas.is_empty()).then(|| serde_json::to_string(&d.ferramentas).unwrap_or_default()))
    .bind(&c.referencia)
    .bind(d.erro)
    .fetch_one(pool)
    .await;
    r.map_err(|e| tracing::warn!("não foi possível registrar o uso da IA: {e}")).ok()
}

pub const BETA_FALLBACK: &str = "server-side-fallback-2026-07-01";

/// O que uma conversa pode enxergar: um cliente (conversa de cliente) ou
/// todos os clientes do escritório (conversa do escritório). Nunca outro escritório.
#[derive(Debug, Clone, Default)]
pub struct Escopo {
    pub cliente: Option<i64>,
    pub permitidos: Vec<i64>,
    /// Presente só para usuários do escritório: habilita as ferramentas `propor_*`
    /// (a IA propõe; o contador aprova; o código executa).
    pub proponente: Option<Proponente>,
}

#[derive(Debug, Clone, Default)]
pub struct Proponente {
    pub escritorio_id: i64,
    /// Nome de quem conversa com o assistente (aparece como autor das propostas).
    pub nome: String,
    /// A que as propostas se referem (`conversa:12`).
    pub referencia: Option<String>,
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
