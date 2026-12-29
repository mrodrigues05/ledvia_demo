//! Catálogo de plugins de fontes de dados.
//!
//! Cada plugin tem dois papéis:
//! - EXTRATOR (`Extrator`): busca na API ou lê o arquivo e devolve registros
//!   brutos. Precisa da configuração (credenciais).
//! - NORMALIZADOR (`normalizar`): converte UM registro bruto em registros
//!   padronizados. Função pura, sem credenciais nem rede — por isso dá para
//!   reprocessar tudo a partir da camada bruta sem chamar a fonte de novo.
//!
//! Para adicionar uma fonte nova (outro ERP, open finance, banco via CSV...)
//! basta implementar os dois papéis e registrá-la em `catalogo()`,
//! `criar_extrator()` e `normalizar()`.

pub mod bling;
pub mod conta_azul;
pub mod http;
pub mod notas_xml;
pub mod ofx;
pub mod omie;
pub mod planilha;
pub mod planilha_lida;

use chrono::NaiveDate;
use serde::Serialize;

use crate::modelo::{Contexto, Padronizado, RegistroBruto};

#[derive(Debug, Clone, Serialize)]
pub struct CampoConfig {
    pub nome: &'static str,
    pub rotulo: &'static str,
    pub segredo: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plugin {
    pub tipo: &'static str,
    pub nome: &'static str,
    pub descricao: &'static str,
    /// "api" | "arquivo"
    pub modo: &'static str,
    pub campos_config: Vec<CampoConfig>,
    pub extensoes: Vec<&'static str>,
}

const fn campo(nome: &'static str, rotulo: &'static str, segredo: bool) -> CampoConfig {
    CampoConfig { nome, rotulo, segredo }
}

/// Catálogo exposto em `GET /api/fontes/catalogo`.
pub fn catalogo() -> Vec<Plugin> {
    vec![
        Plugin {
            tipo: "planilha",
            nome: "Planilha (CSV/XLSX)",
            descricao: "Lançamentos financeiros em planilha. Colunas reconhecidas automaticamente \
                        (data, vencimento, pagamento, descrição, valor, tipo, categoria, conta, \
                        cliente/fornecedor, status, documento), formatos brasileiros.",
            modo: "arquivo",
            campos_config: vec![],
            extensoes: vec![".csv", ".xlsx", ".xls"],
        },
        Plugin {
            tipo: "planilha_lida",
            nome: "Planilha de qualquer formato (leitura com IA)",
            descricao: "Livro caixa, extrato, contas a pagar e receber, DRE mês a mês, várias empresas \
                        no mesmo arquivo. A leitura (com IA ou, sem ela, por regras) acha a estrutura e as contas; o motor \
                        aplica a leitura a todas as linhas e confere a soma ao centavo.",
            modo: "arquivo",
            campos_config: vec![],
            extensoes: vec![".csv", ".xlsx", ".xls", ".txt"],
        },
        Plugin {
            tipo: "ofx",
            nome: "Extrato bancário OFX",
            descricao: "Extrato no padrão OFX exportado pelo internet banking. Vira movimentos \
                        bancários e é conciliado automaticamente com os lançamentos.",
            modo: "arquivo",
            campos_config: vec![],
            extensoes: vec![".ofx"],
        },
        Plugin {
            tipo: "nfe_xml",
            nome: "XML de notas fiscais",
            descricao: "NF-e, NFC-e e NFS-e em XML, soltas ou num .zip, com os cancelamentos. A \
                        venda e a compra saem do CFOP e do CNPJ do cliente.",
            modo: "arquivo",
            campos_config: vec![],
            extensoes: vec![".xml", ".zip"],
        },
        Plugin {
            tipo: "omie",
            nome: "Omie",
            descricao: "ERP Omie via API (categorias, contas correntes, clientes/fornecedores, \
                        contas a receber e a pagar, lançamentos de conta corrente). O extrato do Omie \
                        é o registro do ERP: para conciliar com o banco, envie o OFX.",
            modo: "api",
            campos_config: vec![campo("app_key", "App Key", false), campo("app_secret", "App Secret", true)],
            extensoes: vec![],
        },
        Plugin {
            tipo: "conta_azul",
            nome: "Conta Azul",
            descricao: "Conta Azul via API v2 (OAuth2): categorias, contas financeiras, pessoas, \
                        contas a receber e a pagar.",
            modo: "api",
            campos_config: vec![
                campo("client_id", "Client ID", false),
                campo("client_secret", "Client Secret", true),
                campo("refresh_token", "Refresh token", true),
            ],
            extensoes: vec![],
        },
        Plugin {
            tipo: "bling",
            nome: "Bling",
            descricao: "Bling via API v3 (OAuth2): categorias, contas, contatos, contas a receber \
                        e a pagar, NF-e.",
            modo: "api",
            campos_config: vec![
                campo("client_id", "Client ID", false),
                campo("client_secret", "Client Secret", true),
                campo("refresh_token", "Refresh token", true),
            ],
            extensoes: vec![],
        },
    ]
}

/// O período dos títulos é filtrado pelo vencimento (o que permite varrer um mês antigo que
/// ainda tem título em aberto). Omie fica de fora: o filtro dele parece ser por inclusão ou
/// alteração (a validar com uma conta real), e aí a janela recente já pega as mudanças.
pub fn filtra_titulos_por_vencimento(tipo: &str) -> bool {
    matches!(tipo, "conta_azul" | "bling")
}

pub fn plugin(tipo: &str) -> Option<Plugin> {
    catalogo().into_iter().find(|p| p.tipo == tipo)
}

/// Tipo de plugin de arquivo pela extensão do nome.
pub fn detectar_tipo_arquivo(nome: &str) -> Option<&'static str> {
    let n = nome.to_lowercase();
    if n.ends_with(".csv") || n.ends_with(".xlsx") || n.ends_with(".xls") || n.ends_with(".txt") {
        Some("planilha")
    } else if n.ends_with(".ofx") {
        Some("ofx")
    } else if n.ends_with(".xml") || n.ends_with(".zip") {
        Some("nfe_xml")
    } else {
        None
    }
}

/// O que o extrator recebe.
#[derive(Debug, Clone)]
pub enum Entrada {
    /// Fontes de API: período a consultar. `cadastros`: traz também categorias, contas e
    /// pessoas (listas inteiras, sem filtro de data); a sincronização agendada pede só uma vez
    /// por dia.
    Periodo { de: NaiveDate, ate: NaiveDate, cadastros: bool },
    /// Fontes de arquivo.
    Arquivo { nome: String, bytes: Vec<u8> },
    /// Vários arquivos num envio só (notas fiscais): uma leitura, uma conferência.
    Arquivos { arquivos: Vec<(String, Vec<u8>)> },
}

impl Entrada {
    pub fn descricao(&self) -> String {
        match self {
            Entrada::Periodo { de, ate, cadastros } => {
                format!("Período {} a {}{}", de.format("%d/%m/%Y"), ate.format("%d/%m/%Y"), if *cadastros { "" } else { " (sem cadastros)" })
            }
            Entrada::Arquivo { nome, .. } => format!("Arquivo {nome}"),
            Entrada::Arquivos { arquivos } => match arquivos.as_slice() {
                [(nome, _)] => format!("Arquivo {nome}"),
                v => format!("{} arquivos", v.len()),
            },
        }
    }
}

#[derive(Debug, Default)]
pub struct Extracao {
    pub registros: Vec<RegistroBruto>,
    pub avisos: Vec<String>,
    /// Configuração alterada durante a extração (ex.: token OAuth renovado);
    /// o pipeline cifra e grava de novo.
    pub config_atualizada: Option<serde_json::Value>,
    /// Envio que SUBSTITUI estes meses (AAAA-MM) da fonte: lançamentos da
    /// fonte nesses meses que não vieram neste envio são removidos (a camada
    /// bruta guarda o histórico). Planilhas: o arquivo novo é a verdade.
    pub substituir_competencias: Option<Vec<String>>,
    /// Janelas que a fonte devolveu **por inteiro**: tudo dessas entidades com a data no
    /// período veio neste envio. Um lançamento já gravado que cai na janela e não veio foi
    /// excluído na origem (`pipeline::detectar_exclusoes`). Declare só quando o filtro da API
    /// é pela mesma data comparada aqui; na dúvida, não declare.
    pub janelas_completas: Vec<JanelaCompleta>,
}

/// Qual data do lançamento o filtro da API usa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoJanela {
    Vencimento,
    Competencia,
}

#[derive(Debug, Clone)]
pub struct JanelaCompleta {
    /// Entidades brutas cobertas (ex.: "conta_receber").
    pub entidades: Vec<String>,
    pub campo: CampoJanela,
    /// AAAA-MM-DD, inclusivo.
    pub de: String,
    pub ate: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ErroFonte {
    #[error("tipo de fonte desconhecido: {0}")]
    TipoDesconhecido(String),
    #[error("configuração inválida: {0}")]
    Config(String),
    #[error("entrada inválida para esta fonte: {0}")]
    Entrada(String),
    #[error("arquivo inválido: {0}")]
    Arquivo(String),
    #[error("credenciais recusadas pela fonte: {0}")]
    Autenticacao(String),
    #[error("erro na API da fonte: {0}")]
    Api(String),
    #[error("erro de rede: {0}")]
    Rede(#[from] reqwest::Error),
}

#[async_trait::async_trait]
pub trait Extrator: Send {
    async fn extrair(&mut self, entrada: &Entrada) -> Result<Extracao, ErroFonte>;
}

/// Cria o extrator de um tipo de fonte com a configuração (já decifrada).
pub fn criar_extrator(tipo: &str, config: serde_json::Value) -> Result<Box<dyn Extrator>, ErroFonte> {
    Ok(match tipo {
        "planilha" => Box::new(planilha::ExtratorPlanilha),
        "planilha_lida" => Box::new(planilha_lida::ExtratorPlanilhaLida),
        "ofx" => Box::new(ofx::ExtratorOfx),
        "nfe_xml" => Box::new(notas_xml::ExtratorNotas),
        "omie" => Box::new(omie::ExtratorOmie::novo(config)?),
        "conta_azul" => Box::new(conta_azul::ExtratorContaAzul::novo(config)?),
        "bling" => Box::new(bling::ExtratorBling::novo(config)?),
        outro => return Err(ErroFonte::TipoDesconhecido(outro.into())),
    })
}

/// Normaliza um registro bruto de qualquer plugin. Erros são por registro e
/// viram avisos na ingestão.
pub fn normalizar(tipo: &str, registro: &RegistroBruto, ctx: &Contexto) -> Result<Vec<Padronizado>, String> {
    match tipo {
        "planilha" => planilha::normalizar(registro, ctx),
        "planilha_lida" => planilha_lida::normalizar(registro, ctx),
        "ofx" => ofx::normalizar(registro, ctx),
        "nfe_xml" => notas_xml::normalizar(registro, ctx),
        "omie" => omie::normalizar(registro, ctx),
        "conta_azul" => conta_azul::normalizar(registro, ctx),
        "bling" => bling::normalizar(registro, ctx),
        outro => Err(format!("tipo de fonte desconhecido: {outro}")),
    }
}

// ---------- utilitários para ler payloads JSON de APIs ----------

/// Um passo de um caminho como `categorias.0.id`: chave de objeto ou posição de lista.
fn descer<'a>(v: &'a serde_json::Value, parte: &str) -> Option<&'a serde_json::Value> {
    match v {
        serde_json::Value::Array(l) => parte.parse::<usize>().ok().and_then(|i| l.get(i)),
        _ => v.get(parte),
    }
}

/// Primeiro campo presente e não vazio, como texto.
pub(crate) fn texto(v: &serde_json::Value, caminhos: &[&str]) -> Option<String> {
    for c in caminhos {
        let mut atual = v;
        let mut ok = true;
        for parte in c.split('.') {
            match descer(atual, parte) {
                Some(x) => atual = x,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let s = match atual {
            serde_json::Value::String(s) => s.trim().to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => b.to_string(),
            _ => continue,
        };
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

/// Primeiro campo numérico presente (número JSON ou texto em formato BR).
pub(crate) fn numero(v: &serde_json::Value, caminhos: &[&str]) -> Option<f64> {
    for c in caminhos {
        let mut atual = v;
        let mut ok = true;
        for parte in c.split('.') {
            match descer(atual, parte) {
                Some(x) => atual = x,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let n = match atual {
            serde_json::Value::Number(n) => n.as_f64(),
            serde_json::Value::String(s) => crate::util::parse_valor(s),
            _ => None,
        };
        if n.is_some() {
            return n;
        }
    }
    None
}

/// Primeira data presente, em ISO.
pub(crate) fn data(v: &serde_json::Value, caminhos: &[&str]) -> Option<String> {
    for c in caminhos {
        if let Some(d) = texto(v, &[c]).and_then(|s| crate::util::parse_data(&s)) {
            return Some(crate::util::iso(d));
        }
    }
    None
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn caminho_desce_em_lista() {
        let v = serde_json::json!({"categorias": [{"id": "c1"}, {"id": "c2"}], "valor": "1.234,50"});
        assert_eq!(texto(&v, &["categorias.0.id"]).as_deref(), Some("c1"));
        assert_eq!(texto(&v, &["categorias.1.id"]).as_deref(), Some("c2"));
        assert_eq!(texto(&v, &["categorias.5.id", "categorias.x", "categorias.0.id"]).as_deref(), Some("c1"));
        assert_eq!(numero(&v, &["valor"]), Some(1234.5));
    }
}
