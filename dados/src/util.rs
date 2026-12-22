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


pub use motor::util::qtd;

/// Muitas linhas de uma vez: a consulta devolve **uma** linha com `json_group_array(json_array(...))`
/// e o Rust lê o JSON. O sqlx passa cada linha do SQLite por um canal (~16 µs por linha);
/// para 30 mil títulos são 500 ms contra 40 ms assim. Use só em leituras grandes.
pub fn de_json_em_lote<T: serde::de::DeserializeOwned>(json: Option<String>) -> Result<Vec<T>, sqlx::Error> {
    match json {
        None => Ok(Vec::new()),
        Some(j) => serde_json::from_str(&j).map_err(|e| sqlx::Error::Decode(Box::new(e))),
    }
}

#[cfg(test)]
mod testes_qtd {
    #[test]
    fn concorda_com_o_numero() {
        assert_eq!(super::qtd(1usize, "item", "itens"), "1 item");
        assert_eq!(super::qtd(0i64, "item", "itens"), "0 itens");
        assert_eq!(super::qtd(16usize, "pendência", "pendências"), "16 pendências");
    }

    #[test]
    fn lote_em_json() {
        let v: Vec<(String, i64, Option<String>)> = super::de_json_em_lote(Some(r#"[["a",1,null],["b",2,"x"]]"#.into())).unwrap();
        assert_eq!(v, vec![("a".into(), 1, None), ("b".into(), 2, Some("x".into()))]);
        assert!(super::de_json_em_lote::<(i64,)>(None).unwrap().is_empty());
        assert!(super::de_json_em_lote::<(i64,)>(Some("[[\"x\"]]".into())).is_err());
    }
}
