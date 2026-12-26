//! Rastreamento de erros (Sentry, plano grátis). Liga só com `SENTRY_DSN`.
//!
//! O que vai: erros do servidor (`tracing::error!`, todo 500 passa por aí), pânicos e erros da tela
//! (`POST /api/erros-tela`), com os avisos e informações anteriores como trilha. O que não vai:
//! corpo de requisição, usuário, IP, cabeçalhos. Antes de sair, cada texto passa por [`limpar`]:
//! e-mail, CPF/CNPJ, telefone, token e valor em R$ viram marcadores. Os dados financeiros dos
//! clientes não saem do servidor.

use std::sync::LazyLock;

use regex::Regex;
use sentry::protocol::Event;

/// Substituições aplicadas a todo texto que sai para o Sentry.
static PADROES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}", "[e-mail]"),
        (r"(?i)(token|senha|password|secret|chave|key|code)=[^&\s]+", "$1=[oculto]"),
        (r"(?i)bearer\s+[A-Za-z0-9._~+/=-]+", "Bearer [oculto]"),
        // chave de acesso (NF-e 44, NFS-e 50): leva o CNPJ do emitente dentro
        (r"(?i)\b(NFe|NFS)?\d{6}[0-9A-Z]{12,18}\d{26}\b", "[chave]"),
        // numérico ou alfanumérico (letras nas 12 primeiras posições, desde jul/2026)
        (r"(?i)\b[0-9A-Z]{2}\.?[0-9A-Z]{3}\.?[0-9A-Z]{3}/?[0-9A-Z]{4}-?\d{2}\b", "[cnpj]"),
        (r"\b\d{3}\.?\d{3}\.?\d{3}-?\d{2}\b", "[cpf]"),
        (r"\+?\b55\s?\(?\d{2}\)?\s?9?\d{4}-?\d{4}\b|\(\d{2}\)\s?9?\d{4}-?\d{4}", "[telefone]"),
        (r"R\$\s?-?[\d.]+(,\d{1,2})?", "R$ [valor]"),
    ]
    .into_iter()
    .map(|(p, s)| (Regex::new(p).unwrap(), s))
    .collect()
});

pub fn limpar(texto: &str) -> String {
    let mut t = texto.to_string();
    for (re, troca) in PADROES.iter() {
        t = re.replace_all(&t, *troca).into_owned();
    }
    t
}

fn limpar_evento(mut e: Event<'static>) -> Event<'static> {
    e.request = None;
    e.user = None;
    e.server_name = None;
    // pilha da linha do log (~100 KB em cada erro); a pilha de um pânico vai na exceção e fica
    e.threads.values.clear();
    if let Some(m) = &e.message {
        e.message = Some(limpar(m));
    }
    for x in e.exception.values.iter_mut() {
        if let Some(v) = &x.value {
            x.value = Some(limpar(v));
        }
    }
    if let Some(l) = e.logentry.as_mut() {
        l.message = limpar(&l.message);
        l.params.clear();
    }
    // campos do tracing (fonte_id, erro...) chegam como contexto
    for c in e.contexts.values_mut() {
        if let sentry::protocol::Context::Other(mapa) = c {
            for v in mapa.values_mut() {
                if let Some(s) = v.as_str() {
                    *v = limpar(s).into();
                }
            }
        }
    }
    for v in e.extra.values_mut() {
        if let Some(s) = v.as_str() {
            *v = limpar(s).into();
        }
    }
    e.breadcrumbs.values.iter_mut().for_each(|b| {
        if let Some(m) = &b.message {
            b.message = Some(limpar(m));
        }
        b.data.clear();
    });
    e
}

/// Liga o Sentry se houver `SENTRY_DSN`. Guarde o retorno até o fim do programa (ele envia o que
/// estiver na fila ao sair).
pub fn iniciar() -> Option<sentry::ClientInitGuard> {
    let dsn = std::env::var("SENTRY_DSN").ok().filter(|d| !d.trim().is_empty())?;
    let mut opcoes = sentry::ClientOptions::default();
    opcoes.release = Some(concat!("ledvia@", env!("CARGO_PKG_VERSION")).into());
    opcoes.environment = Some(std::env::var("SENTRY_AMBIENTE").unwrap_or_else(|_| "producao".into()).into());
    opcoes.send_default_pii = false;
    opcoes.attach_stacktrace = false;
    opcoes.max_breadcrumbs = 30;
    opcoes.before_send = Some(std::sync::Arc::new(|e| Some(limpar_evento(e))));
    opcoes.before_breadcrumb = Some(std::sync::Arc::new(|mut b| {
        b.message = b.message.map(|m| limpar(&m));
        b.data.clear();
        Some(b)
    }));
    let guarda = sentry::init((dsn, opcoes));
    guarda.is_enabled().then_some(guarda)
}

/// Camadas do `tracing`: erros viram eventos; avisos e informações, trilha do próximo erro.
pub fn camada<S>() -> impl tracing_subscriber::Layer<S>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    use sentry::integrations::tracing::{BreadcrumbLayer, ErrorLayer};
    use tracing_subscriber::Layer;
    use tracing_subscriber::filter::{LevelFilter, filter_fn};
    ErrorLayer::new()
        .with_filter(LevelFilter::ERROR)
        .and_then(BreadcrumbLayer::new().with_filter(filter_fn(|m| matches!(*m.level(), tracing::Level::WARN | tracing::Level::INFO))))
}

/// Erro vindo da tela (`frontend/src/erros.ts`).
#[derive(serde::Deserialize)]
pub struct ErroTela {
    mensagem: String,
    #[serde(default)]
    pilha: String,
    #[serde(default)]
    rota: String,
    #[serde(default)]
    origem: String,
}

/// Rota pública (a tela de login também pode quebrar): limite de tamanho na rota e de quantidade
/// aqui, para ninguém lotar o plano grátis do Sentry.
pub async fn rota_erro_tela(axum::Json(e): axum::Json<ErroTela>) -> axum::http::StatusCode {
    use std::sync::atomic::{AtomicU64, Ordering};
    const POR_MINUTO: u64 = 30;
    static JANELA: AtomicU64 = AtomicU64::new(0);
    static CONTAGEM: AtomicU64 = AtomicU64::new(0);
    let minuto = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0);
    if JANELA.swap(minuto, Ordering::Relaxed) != minuto {
        CONTAGEM.store(0, Ordering::Relaxed);
    }
    if CONTAGEM.fetch_add(1, Ordering::Relaxed) >= POR_MINUTO {
        return axum::http::StatusCode::TOO_MANY_REQUESTS;
    }
    let corta = |t: &str, n: usize| t.chars().take(n).collect::<String>();
    tracing::error!(
        target: "tela",
        rota = %corta(&e.rota, 200),
        origem = %corta(&e.origem, 20),
        pilha = %corta(&e.pilha, 3000),
        "erro na tela: {}",
        corta(&e.mensagem, 500)
    );
    axum::http::StatusCode::NO_CONTENT
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn limpa_dados_pessoais_e_valores() {
        let t = limpar(
            "falha ao avisar ana.souza@cliente.com.br (CNPJ 11.222.333/0001-81, CPF 123.456.789-09, tel (11) 98765-4321) \
             sobre R$ 12.345,67; link https://app/redefinir?token=abc123&x=1 Authorization: Bearer re_xyz.9",
        );
        assert_eq!(
            t,
            "falha ao avisar [e-mail] (CNPJ [cnpj], CPF [cpf], tel [telefone]) sobre R$ [valor]; \
             link https://app/redefinir?token=[oculto]&x=1 Authorization: Bearer [oculto]"
        );
        assert_eq!(limpar("CNPJ 11222333000181 e 12345678909"), "CNPJ [cnpj] e [cpf]");
        assert_eq!(limpar("CNPJ 12.ABC.345/01DE-35 e 12ABC34501DE35"), "CNPJ [cnpj] e [cnpj]");
        assert_eq!(limpar("nota 35260812ABC34501DE35550010000000011000000019 recusada"), "nota [chave] recusada");
        // mensagem comum continua legível
        assert_eq!(limpar("tempo esgotado depois de 30 segundos na fonte 12"), "tempo esgotado depois de 30 segundos na fonte 12");
        // números técnicos (ids, portas, contagens) ficam
        assert_eq!(limpar("fonte_id=12 HTTP 503 em 2026-12-24, 5000 linhas"), "fonte_id=12 HTTP 503 em 2026-12-24, 5000 linhas");
    }

    #[test]
    fn evento_sai_sem_requisicao_nem_usuario() {
        let mut e = Event { message: Some("erro com bia@x.com".into()), ..Default::default() };
        let mut campos = std::collections::BTreeMap::new();
        campos.insert("erro".to_string(), serde_json::Value::from("Omie recusou a chave do CNPJ 11.222.333/0001-81"));
        e.contexts.insert("Rust Tracing Fields".into(), sentry::protocol::Context::Other(campos));
        e.request = Some(Default::default());
        e.user = Some(sentry::User { email: Some("bia@x.com".into()), ..Default::default() });
        let e = limpar_evento(e);
        assert!(e.request.is_none() && e.user.is_none());
        assert_eq!(e.message.as_deref(), Some("erro com [e-mail]"));
        let sentry::protocol::Context::Other(c) = &e.contexts["Rust Tracing Fields"] else { panic!() };
        assert_eq!(c["erro"], "Omie recusou a chave do CNPJ [cnpj]");
    }
}
