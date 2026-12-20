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


/// "1 lançamento", "3 lançamentos": número e concordância, sem "(s)".
pub fn qtd<T: std::fmt::Display + PartialEq + From<u8>>(n: T, singular: &str, plural: &str) -> String {
    let palavra = if n == T::from(1) { singular } else { plural };
    format!("{n} {palavra}")
}

#[cfg(test)]
mod testes_qtd {
    #[test]
    fn concorda_com_o_numero() {
        assert_eq!(super::qtd(1usize, "item", "itens"), "1 item");
        assert_eq!(super::qtd(0i64, "item", "itens"), "0 itens");
        assert_eq!(super::qtd(16usize, "pendência", "pendências"), "16 pendências");
    }
}
