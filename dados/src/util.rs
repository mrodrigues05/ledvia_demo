//! Utilitários de parsing para formatos brasileiros (valores, datas, texto).
//! As funções puras vivem no motor (compartilhadas com a página em WebAssembly).

use sha2::{Digest, Sha256};

pub use motor::util::*;


/// Mantém só os dígitos (CPF/CNPJ).
pub fn so_digitos(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// sha256 em hexadecimal.
pub fn sha256_hex(dados: &[u8]) -> String {
    hex::encode(Sha256::digest(dados))
}

/// Hash determinístico de um JSON: `serde_json::Map` é ordenado por chave
/// (sem a feature `preserve_order`), então a serialização é estável.
pub fn hash_json(v: &serde_json::Value) -> String {
    sha256_hex(v.to_string().as_bytes())
}

