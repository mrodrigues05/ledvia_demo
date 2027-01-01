//! Cofre de credenciais: a configuração de cada fonte (chaves de API, tokens
//! OAuth) é cifrada com ChaCha20-Poly1305 antes de ir para o banco.
//!
//! Chave: variável `CHAVE_CREDENCIAIS` (32 bytes em base64). Em
//! desenvolvimento, se ausente, uma chave é gerada uma única vez no arquivo
//! local `.chave_credenciais` (no .gitignore).

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

#[derive(Clone)]
pub struct Cofre {
    cifra: ChaCha20Poly1305,
}

#[derive(Debug, thiserror::Error)]
pub enum ErroCofre {
    #[error("chave de credenciais inválida: {0}")]
    ChaveInvalida(String),
    #[error("não foi possível decifrar a configuração da fonte (chave trocada?)")]
    Decifrar,
    #[error("erro de E/S no arquivo da chave: {0}")]
    Io(#[from] std::io::Error),
}

/// Em produção (endereço público em https) a chave vem do ambiente e é guardada fora do servidor;
/// a chave em arquivo é só para desenvolvimento.
pub fn chave_obrigatoria(app_url: Option<&str>) -> bool {
    app_url.is_some_and(|u| u.trim().to_ascii_lowercase().starts_with("https://"))
}

/// Arquivo legível só pelo dono do processo (0600 no Unix).
fn gravar_so_dono(caminho: &Path, conteudo: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut op = std::fs::OpenOptions::new();
    op.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        op.mode(0o600);
    }
    op.open(caminho)?.write_all(conteudo)
}

impl Cofre {
    pub fn com_chave(chave: &[u8; 32]) -> Self {
        Cofre { cifra: ChaCha20Poly1305::new(Key::from_slice(chave)) }
    }

    /// Lê `CHAVE_CREDENCIAIS`; sem ela, usa/gera `arquivo_dev`.
    pub fn do_ambiente(arquivo_dev: &Path) -> Result<Self, ErroCofre> {
        if let Ok(b64) = std::env::var("CHAVE_CREDENCIAIS") {
            return Self::de_base64(b64.trim());
        }
        if chave_obrigatoria(std::env::var("APP_URL").ok().as_deref()) {
            return Err(ErroCofre::ChaveInvalida(
                "CHAVE_CREDENCIAIS não definida com APP_URL em https (produção): defina a chave (32 bytes em base64) e guarde uma cópia fora do servidor".into(),
            ));
        }
        if arquivo_dev.exists() {
            let conteudo = std::fs::read_to_string(arquivo_dev)?;
            return Self::de_base64(conteudo.trim());
        }
        let chave = ChaCha20Poly1305::generate_key(&mut OsRng);
        gravar_so_dono(arquivo_dev, B64.encode(chave).as_bytes())?;
        tracing::warn!(
            "CHAVE_CREDENCIAIS não definida: gerei uma chave de desenvolvimento em {}. \
             Em produção, defina CHAVE_CREDENCIAIS (32 bytes em base64).",
            arquivo_dev.display()
        );
        Self::de_base64(&B64.encode(chave))
    }

    fn de_base64(b64: &str) -> Result<Self, ErroCofre> {
        let bytes = B64.decode(b64).map_err(|e| ErroCofre::ChaveInvalida(e.to_string()))?;
        let chave: [u8; 32] = bytes
            .try_into()
            .map_err(|_| ErroCofre::ChaveInvalida("precisa ter 32 bytes".into()))?;
        Ok(Self::com_chave(&chave))
    }

    /// Cifra um JSON → base64(nonce || texto cifrado).
    pub fn cifrar(&self, valor: &serde_json::Value) -> String {
        let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
        let cifrado = self
            .cifra
            .encrypt(&nonce, valor.to_string().as_bytes())
            .expect("cifrar em memória não falha");
        let mut saida = nonce.to_vec();
        saida.extend_from_slice(&cifrado);
        B64.encode(saida)
    }

    pub fn decifrar(&self, texto: &str) -> Result<serde_json::Value, ErroCofre> {
        let bytes = B64.decode(texto).map_err(|_| ErroCofre::Decifrar)?;
        if bytes.len() < 12 {
            return Err(ErroCofre::Decifrar);
        }
        let (nonce, cifrado) = bytes.split_at(12);
        let claro = self
            .cifra
            .decrypt(Nonce::from_slice(nonce), cifrado)
            .map_err(|_| ErroCofre::Decifrar)?;
        serde_json::from_slice(&claro).map_err(|_| ErroCofre::Decifrar)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cifra_e_decifra() {
        let cofre = Cofre::com_chave(&[7u8; 32]);
        let cfg = serde_json::json!({"app_key": "123", "app_secret": "segredo"});
        let c = cofre.cifrar(&cfg);
        assert!(!c.contains("segredo"));
        assert_eq!(cofre.decifrar(&c).unwrap(), cfg);
        let outro = Cofre::com_chave(&[8u8; 32]);
        assert!(outro.decifrar(&c).is_err());
    }

    #[test]
    fn gera_chave_dev_uma_vez() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join(".chave");
        // Garante que a variável de ambiente não interfere no teste.
        if std::env::var("CHAVE_CREDENCIAIS").is_ok() {
            return;
        }
        let a = Cofre::do_ambiente(&arq).unwrap();
        let b = Cofre::do_ambiente(&arq).unwrap();
        let c = a.cifrar(&serde_json::json!({"x": 1}));
        assert_eq!(b.decifrar(&c).unwrap()["x"], 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&arq).unwrap().permissions().mode() & 0o777, 0o600, "só o dono lê a chave");
        }
    }

    #[test]
    fn producao_exige_a_chave_no_ambiente() {
        assert!(chave_obrigatoria(Some("https://app.ledvia.com.br")));
        assert!(chave_obrigatoria(Some(" HTTPS://app.ledvia.com.br/")));
        assert!(!chave_obrigatoria(Some("http://localhost:8080")));
        assert!(!chave_obrigatoria(None));
    }
}
