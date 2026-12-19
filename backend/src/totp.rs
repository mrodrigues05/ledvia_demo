//! Segundo fator por aplicativo autenticador (TOTP, RFC 6238: HMAC-SHA1,
//! passos de 30 s, 6 dígitos). Funciona com Google Authenticator, Microsoft
//! Authenticator, 1Password, Authy etc.

use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use sha1::Sha1;

pub const PASSO_SEGUNDOS: i64 = 30;
const ALFABETO: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Base32 (RFC 4648) sem preenchimento, como os aplicativos esperam.
pub fn base32(bytes: &[u8]) -> String {
    let mut saida = String::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for &b in bytes {
        buffer = (buffer << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            saida.push(ALFABETO[((buffer >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        saida.push(ALFABETO[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    saida
}

pub fn de_base32(texto: &str) -> Option<Vec<u8>> {
    let mut saida = Vec::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for c in texto.chars().filter(|c| !c.is_whitespace() && *c != '=') {
        let v = ALFABETO.iter().position(|&a| a as char == c.to_ascii_uppercase())? as u32;
        buffer = (buffer << 5) | v;
        bits += 5;
        if bits >= 8 {
            saida.push((buffer >> (bits - 8)) as u8);
            bits -= 8;
        }
    }
    Some(saida)
}

/// 20 bytes aleatórios (160 bits, o recomendado para HMAC-SHA1), em base32.
pub fn novo_segredo() -> String {
    let mut b = [0u8; 20];
    OsRng.fill_bytes(&mut b);
    base32(&b)
}

/// Código de `digitos` dígitos para o passo `passo` (= unix / 30).
pub fn codigo(segredo: &[u8], passo: u64, digitos: u32) -> u32 {
    let mut mac = Hmac::<Sha1>::new_from_slice(segredo).expect("HMAC aceita qualquer tamanho de chave");
    mac.update(&passo.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let i = (h[19] & 0x0f) as usize;
    let n = u32::from_be_bytes([h[i] & 0x7f, h[i + 1], h[i + 2], h[i + 3]]);
    n % 10u32.pow(digitos)
}

/// Confere o código de 6 dígitos com tolerância de um passo para cada lado
/// (relógio do celular adiantado ou atrasado). Devolve o passo aceito, que
/// deve ser guardado para recusar o mesmo código de novo (`ultimo_passo`).
pub fn verificar(segredo_base32: &str, digitado: &str, unix: i64, ultimo_passo: Option<i64>) -> Option<i64> {
    let digitado: String = digitado.chars().filter(|c| !c.is_whitespace()).collect();
    if digitado.len() != 6 || !digitado.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let valor: u32 = digitado.parse().ok()?;
    let segredo = de_base32(segredo_base32)?;
    let atual = unix / PASSO_SEGUNDOS;
    (-1..=1).map(|d| atual + d).filter(|p| *p >= 0 && ultimo_passo.is_none_or(|u| *p > u)).find(|p| codigo(&segredo, *p as u64, 6) == valor)
}

/// URI `otpauth://` para cadastrar no aplicativo (vira QR code na tela).
pub fn uri(segredo_base32: &str, email: &str, emissor: &str) -> String {
    let cod = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'@' => (b as char).to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    format!("otpauth://totp/{}:{}?secret={segredo_base32}&issuer={}&algorithm=SHA1&digits=6&period=30", cod(emissor), cod(email), cod(emissor))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn vetores_da_rfc_6238() {
        // Apêndice B da RFC 6238 (SHA1, chave ASCII "12345678901234567890", 8 dígitos)
        let k = b"12345678901234567890";
        for (t, esperado) in [(59u64, 94287082u32), (1111111109, 7081804), (1111111111, 14050471), (1234567890, 89005924), (2000000000, 69279037)] {
            assert_eq!(codigo(k, t / 30, 8), esperado, "t = {t}");
        }
    }

    #[test]
    fn base32_ida_e_volta() {
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(de_base32("MZXW6YTBOI").unwrap(), b"foobar");
        let s = novo_segredo();
        assert_eq!(s.len(), 32);
        assert_eq!(de_base32(&s).unwrap().len(), 20);
    }

    #[test]
    fn janela_e_reuso() {
        let s = base32(b"12345678901234567890");
        let agora = 1_111_111_111;
        let c = format!("{:06}", codigo(b"12345678901234567890", (agora / 30) as u64, 6));
        let passo = verificar(&s, &c, agora, None).expect("código atual vale");
        assert!(verificar(&s, &c, agora + 30, None).is_some(), "tolera um passo de atraso");
        assert!(verificar(&s, &c, agora + 90, None).is_none(), "código velho não vale");
        assert!(verificar(&s, &c, agora, Some(passo)).is_none(), "o mesmo código não vale duas vezes");
        assert!(verificar(&s, "12345", agora, None).is_none());
        assert!(uri(&s, "ana@x.com", "Ledvia").starts_with("otpauth://totp/Ledvia:ana@x.com?secret="));
    }
}
