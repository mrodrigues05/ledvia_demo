//! A conversa com o governo fica atrás de uma interface: em produção, HTTP com o certificado do
//! cliente na conexão (TLS mútuo); nos testes, respostas gravadas (XML e JSON fictícios).
//!
//! Variáveis: `NOTAS_GOV_AMBIENTE=homologacao` usa os endereços de teste do governo (padrão:
//! produção). `ICP_BRASIL_CA=/caminho/cadeia.pem` acrescenta as raízes da ICP-Brasil, que os
//! servidores da SEFAZ podem usar e que não vêm no sistema operacional.

use std::time::Duration;

use super::{nfe, nfse};

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ErroTransporte {
    /// Não houve conversa: rede, serviço fora do ar ou conexão recusada.
    #[error("{0}")]
    Rede(String),
    /// O servidor recusou o certificado (HTTP 401, 403, 495, 496).
    #[error("{0}")]
    Certificado(String),
    /// O certificado guardado não serve para abrir a conexão.
    #[error("{0}")]
    Identidade(String),
}

/// (status HTTP, corpo).
pub type Resposta = (u16, String);

#[async_trait::async_trait]
pub trait Transporte: Send + Sync {
    /// 1 produção, 2 homologação (vai no pedido da NF-e).
    fn tp_amb(&self) -> u8;
    /// SOAP da Distribuição DF-e da NF-e.
    async fn nfe(&self, identidade_pem: &str, envelope: String) -> Result<Resposta, ErroTransporte>;
    /// Lote da NFS-e a partir do NSU.
    async fn nfse(&self, identidade_pem: &str, nsu: u64) -> Result<Resposta, ErroTransporte>;
}

pub struct TransporteHttp {
    homologacao: bool,
    raizes_extras: Vec<reqwest::Certificate>,
}

impl TransporteHttp {
    pub fn do_ambiente() -> Self {
        let homologacao = std::env::var("NOTAS_GOV_AMBIENTE").is_ok_and(|v| v.trim() == "homologacao");
        let raizes_extras = std::env::var("ICP_BRASIL_CA")
            .ok()
            .and_then(|c| std::fs::read(c.trim()).map_err(|e| tracing::warn!("ICP_BRASIL_CA não abriu: {e}")).ok())
            .and_then(|b| reqwest::Certificate::from_pem_bundle(&b).map_err(|e| tracing::warn!("ICP_BRASIL_CA inválida: {e}")).ok())
            .unwrap_or_default();
        TransporteHttp { homologacao, raizes_extras }
    }

    fn cliente(&self, identidade_pem: &str) -> Result<reqwest::Client, ErroTransporte> {
        let id = reqwest::Identity::from_pem(identidade_pem.as_bytes())
            .map_err(|_| ErroTransporte::Identidade("o certificado guardado não abre a conexão: envie o certificado de novo".into()))?;
        let mut b = reqwest::Client::builder().identity(id).timeout(Duration::from_secs(60)).user_agent("ledvia/0.1");
        for r in &self.raizes_extras {
            b = b.add_root_certificate(r.clone());
        }
        b.build().map_err(|_| ErroTransporte::Identidade("o certificado guardado não abre a conexão: envie o certificado de novo".into()))
    }
}

fn erro_rede(servico: &str, e: reqwest::Error) -> ErroTransporte {
    tracing::warn!(servico, erro = %e, "notas do governo: sem conversa");
    ErroTransporte::Rede(format!(
        "não consegui falar com {servico} agora (sem rede, serviço fora do ar ou conexão recusada). Tento de novo sozinho mais tarde"
    ))
}

async fn ler(servico: &str, r: reqwest::Response) -> Result<Resposta, ErroTransporte> {
    let status = r.status().as_u16();
    if matches!(status, 401 | 403 | 495 | 496) {
        return Err(ErroTransporte::Certificado(format!(
            "{servico} recusou o certificado (HTTP {status}). Confira se é o A1 do próprio cliente e se não venceu"
        )));
    }
    let corpo = r.text().await.map_err(|e| erro_rede(servico, e))?;
    Ok((status, corpo))
}

#[async_trait::async_trait]
impl Transporte for TransporteHttp {
    fn tp_amb(&self) -> u8 {
        if self.homologacao { 2 } else { 1 }
    }

    async fn nfe(&self, identidade_pem: &str, envelope: String) -> Result<Resposta, ErroTransporte> {
        let url = if self.homologacao { nfe::URL_HOMOLOGACAO } else { nfe::URL_PRODUCAO };
        let r = self
            .cliente(identidade_pem)?
            .post(url)
            .header("Content-Type", format!("application/soap+xml; charset=utf-8; action=\"{}\"", nfe::SOAP_ACTION))
            .body(envelope)
            .send()
            .await
            .map_err(|e| erro_rede("a SEFAZ", e))?;
        ler("a SEFAZ", r).await
    }

    async fn nfse(&self, identidade_pem: &str, nsu: u64) -> Result<Resposta, ErroTransporte> {
        let base = if self.homologacao { nfse::URL_HOMOLOGACAO } else { nfse::URL_PRODUCAO };
        let r = self
            .cliente(identidade_pem)?
            .get(nfse::url(base, nsu))
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| erro_rede("o Ambiente Nacional da NFS-e", e))?;
        ler("o Ambiente Nacional da NFS-e", r).await
    }
}

/// Respostas gravadas, na ordem; guarda o que foi pedido. Para testes (inclusive do back-end).
#[derive(Default)]
pub struct TransporteGravado {
    pub nfe: std::sync::Mutex<std::collections::VecDeque<Result<Resposta, ErroTransporte>>>,
    pub nfse: std::sync::Mutex<std::collections::VecDeque<Result<Resposta, ErroTransporte>>>,
    /// "nfe:<envelope>" ou "nfse:<nsu>"
    pub pedidos: std::sync::Mutex<Vec<String>>,
}

impl TransporteGravado {
    pub fn gravar_nfe(&self, status: u16, corpo: impl Into<String>) {
        self.nfe.lock().expect("trava").push_back(Ok((status, corpo.into())));
    }
    pub fn gravar_nfse(&self, status: u16, corpo: impl Into<String>) {
        self.nfse.lock().expect("trava").push_back(Ok((status, corpo.into())));
    }
}

#[async_trait::async_trait]
impl Transporte for TransporteGravado {
    fn tp_amb(&self) -> u8 {
        2
    }
    async fn nfe(&self, _: &str, envelope: String) -> Result<Resposta, ErroTransporte> {
        self.pedidos.lock().expect("trava").push(format!("nfe:{envelope}"));
        self.nfe.lock().expect("trava").pop_front().unwrap_or_else(|| Err(ErroTransporte::Rede("sem resposta gravada".into())))
    }
    async fn nfse(&self, _: &str, nsu: u64) -> Result<Resposta, ErroTransporte> {
        self.pedidos.lock().expect("trava").push(format!("nfse:{nsu}"));
        self.nfse.lock().expect("trava").pop_front().unwrap_or_else(|| Err(ErroTransporte::Rede("sem resposta gravada".into())))
    }
}
