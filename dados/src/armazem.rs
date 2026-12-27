//! Arquivos originais (planilhas e extratos enviados) fora do banco, endereçados pelo
//! conteúdo: a chave é o SHA-256 dos bytes, então o mesmo arquivo é guardado uma vez só e a
//! leitura confere que voltou intacto.
//!
//! Destino por `ARQUIVOS_URL`:
//! - `s3://bucket/prefixo?endpoint=...&region=...` (S3, R2, B2...): produção, fora do servidor.
//!   Credenciais em `ARQUIVOS_ACCESS_KEY_ID`/`ARQUIVOS_SECRET_ACCESS_KEY`, ou nas do Litestream
//!   (`LITESTREAM_ACCESS_KEY_ID`/`LITESTREAM_SECRET_ACCESS_KEY`), ou nas padrão da AWS.
//! - `file:///caminho`: pasta local.
//! - `memory://`: só em memória (testes).
//! - sem a variável: pasta `arquivos/` ao lado do banco.
//!
//! O banco guarda só os metadados (nome, tamanho, sha256). Por que fora: o banco não cresce com
//! arquivos que quase nunca são lidos, e a réplica do banco (cópia completa diária, 14 dias) não
//! carrega os mesmos arquivos de novo todo dia.

use std::path::{Path as CaminhoLocal, PathBuf};
use std::sync::Arc;

use object_store::local::LocalFileSystem;
use object_store::memory::InMemory;
use object_store::path::Path;
use object_store::prefix::PrefixStore;
use object_store::{ObjectStore, ObjectStoreExt};

#[derive(Debug, thiserror::Error)]
pub enum ErroArmazem {
    #[error("arquivo {0} não encontrado no armazenamento")]
    NaoEncontrado(String),
    #[error("arquivo {0} voltou diferente do que foi guardado (hash não confere)")]
    Corrompido(String),
    #[error("{0}")]
    Loja(#[from] object_store::Error),
    #[error("configuração de ARQUIVOS_URL: {0}")]
    Configuracao(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
    #[error("escrita do arquivo: {0}")]
    Escrita(#[from] std::io::Error),
}

#[derive(Clone)]
pub struct Armazem {
    loja: Arc<dyn ObjectStore>,
    /// Para a tela e o log, sem credenciais: `s3://bucket`, `pasta local`, `memória`.
    pub destino: String,
    /// Fica fora do servidor (bucket)?
    pub fora_do_servidor: bool,
}

impl std::fmt::Debug for Armazem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Armazem").field("destino", &self.destino).finish()
    }
}

fn chave(sha: &str) -> Path {
    // dois níveis evitam pastas com milhões de arquivos
    Path::from(format!("{}/{sha}", sha.get(..2).unwrap_or("00")))
}

fn variavel(nomes: &[&str]) -> Option<String> {
    nomes.iter().find_map(|n| std::env::var(n).ok().filter(|v| !v.trim().is_empty()))
}

/// Destino dos arquivos ao lado da réplica do banco: o mesmo bucket, no prefixo
/// `arquivos-originais` (o Litestream escreve no caminho dele, sem conflito), com o mesmo
/// endpoint e região; uma pasta de réplica `file:///x` vira `file:///x-arquivos`.
pub fn junto_da_replica(replica: &str) -> Option<String> {
    let (esquema, resto) = replica.trim().split_once("://")?;
    let (caminho, consulta) = resto.split_once('?').unwrap_or((resto, ""));
    match esquema {
        "s3" => {
            let bucket = caminho.split('/').next().filter(|b| !b.is_empty())?;
            let mantidos: Vec<&str> = consulta
                .split('&')
                .filter(|p| matches!(p.split_once('=').map(|(k, _)| k), Some("endpoint" | "region" | "force-path-style")))
                .collect();
            let q = if mantidos.is_empty() { String::new() } else { format!("?{}", mantidos.join("&")) };
            Some(format!("s3://{bucket}/arquivos-originais{q}"))
        }
        "file" => Some(format!("file://{}-arquivos", caminho.trim_end_matches('/'))),
        _ => None,
    }
}

impl Armazem {
    /// Só em memória (testes).
    pub fn memoria() -> Self {
        Armazem { loja: Arc::new(InMemory::new()), destino: "memória".into(), fora_do_servidor: false }
    }

    /// Pasta local (criada se não existir).
    pub fn pasta(dir: &CaminhoLocal) -> Result<Self, ErroArmazem> {
        std::fs::create_dir_all(dir).map_err(|e| ErroArmazem::Configuracao(format!("não consegui criar {}: {e}", dir.display())))?;
        let loja = LocalFileSystem::new_with_prefix(dir)?;
        Ok(Armazem { loja: Arc::new(loja), destino: "pasta local".into(), fora_do_servidor: false })
    }

    /// A partir de uma URL (ver o topo do módulo).
    pub fn de_url(url: &str) -> Result<Self, ErroArmazem> {
        let (esquema, resto) = url.split_once("://").ok_or_else(|| ErroArmazem::Configuracao(format!("URL sem esquema: {url}")))?;
        match esquema {
            "memory" => Ok(Self::memoria()),
            "file" => Self::pasta(CaminhoLocal::new(resto.split('?').next().unwrap_or(resto))),
            "s3" => {
                let (caminho, consulta) = resto.split_once('?').unwrap_or((resto, ""));
                let (bucket, prefixo) = caminho.split_once('/').unwrap_or((caminho, ""));
                if bucket.is_empty() {
                    return Err(ErroArmazem::Configuracao("informe o bucket: s3://bucket/prefixo".into()));
                }
                let mut b = object_store::aws::AmazonS3Builder::from_env().with_bucket_name(bucket);
                if let Some(k) = variavel(&["ARQUIVOS_ACCESS_KEY_ID", "LITESTREAM_ACCESS_KEY_ID"]) {
                    b = b.with_access_key_id(k);
                }
                if let Some(s) = variavel(&["ARQUIVOS_SECRET_ACCESS_KEY", "LITESTREAM_SECRET_ACCESS_KEY"]) {
                    b = b.with_secret_access_key(s);
                }
                for par in consulta.split('&').filter(|p| !p.is_empty()) {
                    let (k, v) = par.split_once('=').unwrap_or((par, ""));
                    b = match k {
                        "endpoint" => b.with_endpoint(v).with_allow_http(v.starts_with("http://")),
                        "region" => b.with_region(v),
                        "force-path-style" => b.with_virtual_hosted_style_request(v != "true"),
                        outro => return Err(ErroArmazem::Configuracao(format!("parâmetro desconhecido em ARQUIVOS_URL: {outro}"))),
                    };
                }
                let s3 = b.build()?;
                let loja: Arc<dyn ObjectStore> =
                    if prefixo.trim_matches('/').is_empty() { Arc::new(s3) } else { Arc::new(PrefixStore::new(s3, prefixo.trim_matches('/'))) };
                Ok(Armazem { loja, destino: format!("s3://{bucket}"), fora_do_servidor: true })
            }
            outro => Err(ErroArmazem::Configuracao(format!("esquema não suportado: {outro} (use s3://, file:// ou memory://)"))),
        }
    }

    /// `ARQUIVOS_URL`; sem ela, junto da réplica do banco (`LITESTREAM_REPLICA_URL`, ver
    /// [`junto_da_replica`]), para o backup cobrir os dois; sem nenhuma, a pasta `arquivos/` ao
    /// lado do banco (`url_banco`, sqlite://...).
    pub fn do_ambiente(url_banco: &str) -> Result<Self, ErroArmazem> {
        if let Some(url) = variavel(&["ARQUIVOS_URL"]) {
            return Self::de_url(&url);
        }
        if let Some(url) = variavel(&["LITESTREAM_REPLICA_URL"]).and_then(|r| junto_da_replica(&r)) {
            return Self::de_url(&url);
        }
        let caminho = url_banco.strip_prefix("sqlite://").unwrap_or(url_banco);
        let caminho = caminho.split('?').next().unwrap_or(caminho);
        if caminho.is_empty() || caminho.starts_with(":memory:") {
            return Ok(Self::memoria());
        }
        let pasta = CaminhoLocal::new(caminho).parent().map(PathBuf::from).unwrap_or_default().join("arquivos");
        Self::pasta(&pasta)
    }

    /// Guarda os bytes e devolve o sha256. Conteúdo já guardado não é enviado de novo.
    pub async fn guardar(&self, bytes: &[u8]) -> Result<String, ErroArmazem> {
        let sha = crate::util::sha256_hex(bytes);
        let k = chave(&sha);
        match self.loja.head(&k).await {
            Ok(m) if m.size == bytes.len() as u64 => return Ok(sha),
            Ok(_) | Err(object_store::Error::NotFound { .. }) => {}
            Err(e) => return Err(e.into()),
        }
        self.loja.put(&k, bytes.to_vec().into()).await?;
        Ok(sha)
    }

    /// Lê e confere o hash.
    pub async fn ler(&self, sha: &str) -> Result<Vec<u8>, ErroArmazem> {
        let bytes = match self.loja.get(&chave(sha)).await {
            Ok(r) => r.bytes().await?,
            Err(object_store::Error::NotFound { .. }) => return Err(ErroArmazem::NaoEncontrado(sha.into())),
            Err(e) => return Err(e.into()),
        };
        if crate::util::sha256_hex(&bytes) != sha {
            return Err(ErroArmazem::Corrompido(sha.into()));
        }
        Ok(bytes.to_vec())
    }

    /// Copia para `destino` aos poucos (sem carregar o arquivo na memória) e confere o hash no
    /// fim. Com erro, o que já foi escrito não vale.
    pub async fn copiar(&self, sha: &str, destino: &mut (dyn std::io::Write + Send)) -> Result<(), ErroArmazem> {
        use futures::TryStreamExt;
        use sha2::{Digest, Sha256};
        let mut partes = match self.loja.get(&chave(sha)).await {
            Ok(r) => r.into_stream(),
            Err(object_store::Error::NotFound { .. }) => return Err(ErroArmazem::NaoEncontrado(sha.into())),
            Err(e) => return Err(e.into()),
        };
        let mut conta = Sha256::new();
        while let Some(b) = partes.try_next().await? {
            conta.update(&b);
            destino.write_all(&b)?;
        }
        if hex::encode(conta.finalize()) != sha { Err(ErroArmazem::Corrompido(sha.into())) } else { Ok(()) }
    }

    /// Os sha256 guardados.
    pub async fn listar(&self) -> Result<Vec<String>, ErroArmazem> {
        use futures::TryStreamExt;
        let itens: Vec<object_store::ObjectMeta> = self.loja.list(None).try_collect().await?;
        Ok(itens.into_iter().filter_map(|m| m.location.filename().map(str::to_string)).filter(|n| n.len() == 64).collect())
    }

    /// Apaga (sem erro se já não existe).
    pub async fn apagar(&self, sha: &str) -> Result<(), ErroArmazem> {
        match self.loja.delete(&chave(sha)).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod testes {

    #[test]
    fn cloudflare_r2_pela_url_da_replica() {
        let replica = "s3://ledvia-backup/ledvia.db?endpoint=https://abc123.r2.cloudflarestorage.com&region=auto";
        let arquivos = junto_da_replica(replica).unwrap();
        assert_eq!(arquivos, "s3://ledvia-backup/arquivos-originais?endpoint=https://abc123.r2.cloudflarestorage.com&region=auto");
        // monta sem rede (região "auto" e endpoint do R2 aceitos pelo cliente S3)
        let a = Armazem::de_url(&arquivos).unwrap();
        assert!(a.fora_do_servidor);
        assert_eq!(a.destino, "s3://ledvia-backup");
    }

    use super::*;

    #[tokio::test]
    async fn guarda_uma_vez_le_conferindo_e_apaga() {
        let dir = tempfile::tempdir().unwrap();
        for a in [Armazem::memoria(), Armazem::pasta(dir.path()).unwrap()] {
            let sha = a.guardar(b"data;valor\n01/11;10,00\n").await.unwrap();
            assert_eq!(a.guardar(b"data;valor\n01/11;10,00\n").await.unwrap(), sha);
            assert_eq!(a.ler(&sha).await.unwrap(), b"data;valor\n01/11;10,00\n");
            assert_eq!(a.listar().await.unwrap(), vec![sha.clone()]);
            a.apagar(&sha).await.unwrap();
            a.apagar(&sha).await.unwrap();
            assert!(matches!(a.ler(&sha).await, Err(ErroArmazem::NaoEncontrado(_))));
        }
        // arquivo adulterado na pasta: a leitura recusa
        let a = Armazem::pasta(dir.path()).unwrap();
        let sha = a.guardar(b"original").await.unwrap();
        std::fs::write(dir.path().join(&sha[..2]).join(&sha), b"adulterado").unwrap();
        assert!(matches!(a.ler(&sha).await, Err(ErroArmazem::Corrompido(_))));
    }

    #[test]
    fn arquivos_vao_junto_da_replica_do_banco() {
        assert_eq!(
            junto_da_replica("s3://ledvia-backup/ledvia.db?endpoint=https://conta.r2.cloudflarestorage.com&region=auto&sync-interval=1s").as_deref(),
            Some("s3://ledvia-backup/arquivos-originais?endpoint=https://conta.r2.cloudflarestorage.com&region=auto")
        );
        assert_eq!(junto_da_replica("s3://b/ledvia.db").as_deref(), Some("s3://b/arquivos-originais"));
        assert_eq!(junto_da_replica("file:///backup/ledvia/").as_deref(), Some("file:///backup/ledvia-arquivos"));
        assert_eq!(junto_da_replica("gs://b/x"), None);
        assert_eq!(junto_da_replica("s3://"), None);
    }

    #[test]
    fn urls() {
        assert!(Armazem::de_url("ftp://x").is_err());
        assert!(Armazem::de_url("s3://").is_err());
        let a = Armazem::de_url("s3://ledvia-backup/arquivos?endpoint=https://conta.r2.cloudflarestorage.com&region=auto").unwrap();
        assert_eq!((a.destino.as_str(), a.fora_do_servidor), ("s3://ledvia-backup", true));
        assert!(Armazem::de_url("s3://b/p?nada=1").is_err());
        let dir = tempfile::tempdir().unwrap();
        let banco = format!("sqlite://{}/ledvia.db?mode=rwc", dir.path().display());
        let a = Armazem::do_ambiente(&banco).unwrap();
        assert_eq!(a.destino, "pasta local");
        assert!(dir.path().join("arquivos").is_dir());
    }
}
