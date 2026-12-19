//! Utilitários de parsing para formatos brasileiros (valores, datas, texto).

use chrono::{Datelike, NaiveDate};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

/// Arredonda para 2 casas (centavos).
pub fn arred2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Minúsculas, sem acentos, só letras/dígitos separados por um espaço.
/// "Data de Competência" → "data de competencia"; "Valor (R$)" → "valor r".
pub fn normalizar_texto(s: &str) -> String {
    let sem_acento: String = s
        .nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase();
    let mut saida = String::with_capacity(sem_acento.len());
    let mut espaco = false;
    for c in sem_acento.chars() {
        if c.is_alphanumeric() {
            if espaco && !saida.is_empty() {
                saida.push(' ');
            }
            saida.push(c);
            espaco = false;
        } else {
            espaco = true;
        }
    }
    saida
}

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

/// Converte valores em formato brasileiro (ou internacional) para f64.
/// Aceita "R$ 1.234,56", "1234,56", "1234.56", "1,234.56", "(300,00)",
/// "-300,00", "300,00-", "300,00 D" (débito) e "300,00 C".
pub fn parse_valor(s: &str) -> Option<f64> {
    let mut t = s.trim().to_uppercase();
    if t.is_empty() {
        return None;
    }
    let mut negativo = false;
    if t.starts_with('(') && t.ends_with(')') {
        negativo = true;
        t = t[1..t.len() - 1].to_string();
    }
    t = t.replace("R$", "").replace(['\u{a0}', ' '], "");
    if let Some(r) = t.strip_suffix('D') {
        negativo = true;
        t = r.to_string();
    } else if let Some(r) = t.strip_suffix('C') {
        t = r.to_string();
    }
    if let Some(r) = t.strip_suffix('-') {
        negativo = !negativo;
        t = r.to_string();
    }
    if let Some(r) = t.strip_prefix('-') {
        negativo = !negativo;
        t = r.to_string();
    } else if let Some(r) = t.strip_prefix('+') {
        t = r.to_string();
    }
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') {
        return None;
    }
    let ult_ponto = t.rfind('.');
    let ult_virgula = t.rfind(',');
    let numero = match (ult_ponto, ult_virgula) {
        (Some(p), Some(v)) => {
            if v > p {
                t.replace('.', "").replace(',', ".")
            } else {
                t.replace(',', "")
            }
        }
        (None, Some(_)) => {
            if t.matches(',').count() > 1 {
                t.replace(',', "")
            } else {
                t.replace(',', ".")
            }
        }
        (Some(p), None) => {
            // Só ponto: "1.234" e "1.234.567" são milhar (padrão BR);
            // "1234.5" / "1234.56" são decimal (exportação de sistemas).
            let decimais = t.len() - p - 1;
            if t.matches('.').count() > 1 || decimais == 3 {
                t.replace('.', "")
            } else {
                t.clone()
            }
        }
        (None, None) => t.clone(),
    };
    let v: f64 = numero.parse().ok()?;
    Some(if negativo { -v } else { v })
}

/// Converte datas comuns em planilhas e sistemas brasileiros para `NaiveDate`.
/// Aceita dd/mm/aaaa, dd/mm/aa, dd-mm-aaaa, dd.mm.aaaa, aaaa-mm-dd (com hora
/// opcional), aaaammdd, mm/aaaa e aaaa-mm (→ dia 1) e número serial do Excel.
pub fn parse_data(s: &str) -> Option<NaiveDate> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    // ISO com hora: "2026-11-05T10:00:00-03:00" ou "2026-11-05 10:00:00"
    if t.len() >= 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-' {
        return NaiveDate::parse_from_str(&t[..10], "%Y-%m-%d").ok();
    }
    for fmt in ["%d/%m/%Y", "%d-%m-%Y", "%d.%m.%Y"] {
        if t.len() != 10 {
            break;
        }
        if let Ok(d) = NaiveDate::parse_from_str(t, fmt) {
            return Some(d);
        }
    }
    // "05/11/2026 10:30"
    if t.len() > 10 && t.as_bytes().get(2) == Some(&b'/')
        && let Ok(d) = NaiveDate::parse_from_str(&t[..10], "%d/%m/%Y") {
            return Some(d);
        }
    if let Ok(d) = NaiveDate::parse_from_str(t, "%d/%m/%y") {
        return Some(d);
    }
    if t.len() == 8 && t.chars().all(|c| c.is_ascii_digit()) {
        return NaiveDate::parse_from_str(t, "%Y%m%d").ok();
    }
    // Competência "11/2026" ou "2026-11"
    if let Some((m, a)) = t.split_once('/')
        && a.len() == 4
            && let (Ok(m), Ok(a)) = (m.parse::<u32>(), a.parse::<i32>()) {
                return NaiveDate::from_ymd_opt(a, m, 1);
            }
    if t.len() == 7 && t.as_bytes()[4] == b'-'
        && let (Ok(a), Ok(m)) = (t[..4].parse::<i32>(), t[5..].parse::<u32>()) {
            return NaiveDate::from_ymd_opt(a, m, 1);
        }
    // Serial do Excel (dias desde 1899-12-30)
    if let Ok(n) = t.parse::<f64>()
        && (20000.0..80000.0).contains(&n) {
            return NaiveDate::from_ymd_opt(1899, 12, 30)?
                .checked_add_signed(chrono::Duration::days(n.trunc() as i64));
        }
    None
}

/// Data no formato ISO usado no banco.
pub fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Valida e normaliza uma competência "AAAA-MM".
pub fn parse_competencia(s: &str) -> Option<(i32, u32)> {
    let t = s.trim();
    if t.len() != 7 || t.as_bytes()[4] != b'-' {
        return None;
    }
    let a: i32 = t[..4].parse().ok()?;
    let m: u32 = t[5..].parse().ok()?;
    (1..=12).contains(&m).then_some((a, m))
}

/// Competência anterior: "2026-01" → "2025-12".
pub fn competencia_anterior(c: &str) -> Option<String> {
    let (a, m) = parse_competencia(c)?;
    Some(if m == 1 {
        format!("{}-12", a - 1)
    } else {
        format!("{a}-{:02}", m - 1)
    })
}

/// Soma `k` meses a uma competência AAAA-MM (k pode ser negativo).
pub fn somar_meses(c: &str, k: i32) -> Option<String> {
    let (a, m) = parse_competencia(c)?;
    let total = a * 12 + (m as i32 - 1) + k;
    Some(format!("{:04}-{:02}", total.div_euclid(12), total.rem_euclid(12) + 1))
}

/// Intervalo semiaberto [início, fim) das datas de uma faixa de competências,
/// de `de` até `ate` inclusive: ("2026-09", "2026-11") → ("2026-09-01", "2026-12-01").
/// Comparar `data >= início AND data < fim` usa os índices por data (ao contrário
/// de `substr(data, 1, 7) = ?`, que obriga a ler todas as linhas do cliente).
pub fn intervalo(de: &str, ate: &str) -> Option<(String, String)> {
    parse_competencia(de)?;
    Some((format!("{de}-01"), format!("{}-01", somar_meses(ate, 1)?)))
}

/// Intervalo de um único mês.
pub fn intervalo_mes(c: &str) -> Option<(String, String)> {
    intervalo(c, c)
}

/// Último dia do mês da competência.
pub fn fim_do_mes(c: &str) -> Option<NaiveDate> {
    let (a, m) = parse_competencia(c)?;
    let (a2, m2) = if m == 12 { (a + 1, 1) } else { (a, m + 1) };
    NaiveDate::from_ymd_opt(a2, m2, 1)?.pred_opt()
}

/// Competência "AAAA-MM" de uma data.
pub fn competencia_de(d: NaiveDate) -> String {
    format!("{}-{:02}", d.year(), d.month())
}

/// Formata em reais: 1234.5 → "R$ 1.234,50".
pub fn formatar_reais(v: f64) -> String {
    let negativo = v < 0.0;
    let centavos = (v.abs() * 100.0).round() as i64;
    let inteiro = (centavos / 100).to_string();
    let mut com_milhar = String::new();
    for (i, c) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i).is_multiple_of(3) {
            com_milhar.push('.');
        }
        com_milhar.push(c);
    }
    format!(
        "{}R$ {},{:02}",
        if negativo { "-" } else { "" },
        com_milhar,
        centavos % 100
    )
}

/// Decodifica bytes de arquivo: UTF-8 (com ou sem BOM) ou, se inválido,
/// Latin-1/Windows-1252 (comum em exportações de sistemas brasileiros).
pub fn decodificar_texto(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn valores_brasileiros() {
        assert_eq!(parse_valor("1.234,56"), Some(1234.56));
        assert_eq!(parse_valor("R$ 1.234,56"), Some(1234.56));
        assert_eq!(parse_valor("(300,00)"), Some(-300.0));
        assert_eq!(parse_valor("-300,00"), Some(-300.0));
        assert_eq!(parse_valor("300,00-"), Some(-300.0));
        assert_eq!(parse_valor("1234.56"), Some(1234.56));
        assert_eq!(parse_valor("1,234.56"), Some(1234.56));
        assert_eq!(parse_valor("1.234"), Some(1234.0));
        assert_eq!(parse_valor("1.234.567,8"), Some(1234567.8));
        assert_eq!(parse_valor("150"), Some(150.0));
        assert_eq!(parse_valor("50,00 D"), Some(-50.0));
        assert_eq!(parse_valor("abc"), None);
        assert_eq!(parse_valor(""), None);
    }

    #[test]
    fn datas_brasileiras() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        assert_eq!(parse_data("05/11/2026"), Some(d));
        assert_eq!(parse_data("05/11/26"), Some(d));
        assert_eq!(parse_data("2026-11-05"), Some(d));
        assert_eq!(parse_data("2026-11-05T10:00:00-03:00"), Some(d));
        assert_eq!(parse_data("20261105"), Some(d));
        assert_eq!(parse_data("05.11.2026"), Some(d));
        assert_eq!(parse_data("11/2026"), NaiveDate::from_ymd_opt(2026, 11, 1));
        assert_eq!(parse_data("2026-11"), NaiveDate::from_ymd_opt(2026, 11, 1));
        assert_eq!(parse_data("46331"), Some(d)); // serial Excel
        assert_eq!(parse_data("32/13/2026"), None);
    }

    #[test]
    fn texto_e_competencias() {
        assert_eq!(normalizar_texto("  Data de Competência "), "data de competencia");
        assert_eq!(normalizar_texto("Histórico/Descrição"), "historico descricao");
        assert_eq!(so_digitos("12.345.678/0001-90"), "12345678000190");
        assert_eq!(competencia_anterior("2026-01").unwrap(), "2025-12");
        assert_eq!(fim_do_mes("2026-02").unwrap().to_string(), "2026-02-28");
        assert_eq!(formatar_reais(1234.5), "R$ 1.234,50");
        assert_eq!(formatar_reais(-0.5), "-R$ 0,50");
        assert_eq!(formatar_reais(1234567.0), "R$ 1.234.567,00");
    }
}
