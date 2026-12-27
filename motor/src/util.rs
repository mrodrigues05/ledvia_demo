//! Utilitários puros para formatos brasileiros (valores, datas, texto, competências).
//! Sem banco e sem relógio: rodam igual no servidor e no navegador (WebAssembly).

use chrono::{Datelike, NaiveDate};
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

/// CPF ou CNPJ sem pontuação, em maiúsculas. Desde 31/07/2026 a Receita emite CNPJ
/// **alfanumérico** (12 letras ou números + 2 dígitos verificadores): apagar as letras juntaria
/// empresas diferentes no mesmo documento. "12.abc.345/01de-35" → "12ABC34501DE35".
/// Texto em volta ("CNPJ 12.345.678/0001-90") sai quando o que sobra em dígitos é um CPF ou CNPJ.
pub fn doc_fiscal(s: &str) -> String {
    let doc: String = s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
    if e_cnpj(&doc) || doc.bytes().all(|b| b.is_ascii_digit()) {
        return doc;
    }
    let digitos: String = doc.chars().filter(char::is_ascii_digit).collect();
    // sem dígito nenhum é texto no lugar do documento ("ISENTO", campo de modelo não preenchido)
    if matches!(digitos.len(), 0 | 11 | 14) { digitos } else { doc }
}

/// Tem a forma de um CNPJ (numérico ou alfanumérico), já sem pontuação. Não confere os dígitos
/// verificadores: ver [`cnpj_confere`].
pub fn e_cnpj(doc: &str) -> bool {
    let b = doc.as_bytes();
    b.len() == 14 && b[..12].iter().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase()) && b[12..].iter().all(u8::is_ascii_digit)
}

/// Os dois dígitos verificadores batem (módulo 11 com o valor ASCII − 48 de cada posição, a regra
/// que a Receita definiu para as letras; para números dá o cálculo de sempre).
pub fn cnpj_confere(doc: &str) -> bool {
    if !e_cnpj(doc) {
        return false;
    }
    let v: Vec<u32> = doc.bytes().map(|c| u32::from(c - 48)).collect();
    let dv = |n: usize| {
        let soma: u32 = v[..n].iter().rev().enumerate().map(|(i, x)| x * (2 + (i as u32 % 8))).sum();
        match soma % 11 {
            0 | 1 => 0,
            r => 11 - r,
        }
    };
    dv(12) == v[12] && dv(13) == v[13]
}

/// Chave de acesso (NF-e, 44 posições; NFS-e nacional, 50) sem o prefixo do atributo `Id`
/// ("NFe…", "NFS…"). A chave leva o CNPJ do emitente, então também tem letras.
pub fn chave_fiscal(s: &str) -> String {
    let c: String = s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
    c.trim_start_matches(|c: char| c.is_ascii_uppercase()).to_string()
}

/// "12ABC34501DE35" → "12.ABC.345/01DE-35"; 11 dígitos → CPF; outro tamanho fica como veio.
pub fn formatar_documento(d: &str) -> String {
    let n = doc_fiscal(d);
    if e_cnpj(&n) {
        format!("{}.{}.{}/{}-{}", &n[0..2], &n[2..5], &n[5..8], &n[8..12], &n[12..14])
    } else if n.len() == 11 && n.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}.{}.{}-{}", &n[0..3], &n[3..6], &n[6..9], &n[9..11])
    } else {
        d.to_string()
    }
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
    // `get(..10)` e não `[..10]`: o corte pode cair no meio de um caractere acentuado
    if t.len() >= 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-' {
        return NaiveDate::parse_from_str(t.get(..10)?, "%Y-%m-%d").ok();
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
        && let Some(dia) = t.get(..10)
        && let Ok(d) = NaiveDate::parse_from_str(dia, "%d/%m/%Y") {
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


/// "1 lançamento", "3 lançamentos", "18.547 títulos": número com ponto de milhar e concordância, sem "(s)".
pub fn qtd<T: std::fmt::Display + PartialEq + From<u8>>(n: T, singular: &str, plural: &str) -> String {
    let palavra = if n == T::from(1) { singular } else { plural };
    format!("{} {palavra}", milhar(&n.to_string()))
}

/// Ponto a cada três dígitos de um inteiro ("18547" → "18.547"); outro texto volta igual.
pub fn milhar(n: &str) -> String {
    let (sinal, d) = n.strip_prefix('-').map_or(("", n), |r| ("-", r));
    if d.len() <= 3 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return n.to_string();
    }
    let mut s = String::with_capacity(d.len() + d.len() / 3);
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            s.push('.');
        }
        s.push(c);
    }
    format!("{sinal}{s}")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cnpj_alfanumerico_nao_perde_as_letras() {
        // o exemplo do manual da Receita, com e sem pontuação
        assert_eq!(doc_fiscal("12.ABC.345/01DE-35"), "12ABC34501DE35");
        assert_eq!(doc_fiscal("12.abc.345/01de-35"), "12ABC34501DE35");
        assert!(cnpj_confere("12ABC34501DE35") && !cnpj_confere("12ABC34501DE36"));
        assert_ne!(doc_fiscal("12.ABC.345/01DE-35"), doc_fiscal("12.XYZ.345/01KW-35"));
        // os de sempre continuam iguais
        assert_eq!(doc_fiscal("12.345.678/0001-90"), "12345678000190");
        assert_eq!(doc_fiscal("CNPJ: 12.345.678/0001-90"), "12345678000190");
        assert_eq!(doc_fiscal(" 123.456.789-09 "), "12345678909");
        assert_eq!(doc_fiscal("Consumidor"), "");
        assert_eq!(doc_fiscal("12.ABC.345/01D"), "12ABC34501D", "digitado pela metade: não perde as letras");
        assert_eq!(doc_fiscal(""), "");
        assert!(cnpj_confere("00000000000191") && !cnpj_confere("12345678000190"));
        // letra nos dígitos verificadores ou tamanho errado não é CNPJ
        assert!(!e_cnpj("12ABC34501DEA5") && !e_cnpj("12ABC34501DE3") && !e_cnpj("12abc34501de35"));
        assert_eq!(formatar_documento("12ABC34501DE35"), "12.ABC.345/01DE-35");
    }

    #[test]
    fn chave_de_acesso_com_letras() {
        let chave = "3526081 2ABC34501DE35550010000000011000000019".replace(' ', "");
        assert_eq!(chave.len(), 44);
        assert_eq!(chave_fiscal(&format!("NFe{chave}")), chave);
        assert_eq!(chave_fiscal("NFS35503082123"), "35503082123");
        assert_eq!(chave_fiscal("3526 0812 ABC3"), "35260812ABC3");
    }

    #[test]
    fn data_com_acento_nao_derruba() {
        // corte por byte no meio de um caractere: tem de devolver None, não entrar em pânico
        assert_eq!(parse_data("2026-11-0é"), None);
        assert_eq!(parse_data("05/11/202é 10:30"), None);
        assert_eq!(parse_data("2026-11-05T10:00"), NaiveDate::from_ymd_opt(2026, 11, 5));
        assert_eq!(parse_data("05/11/2026 10:30"), NaiveDate::from_ymd_opt(2026, 11, 5));
    }

    #[test]
    fn quantidade_com_milhar() {
        assert_eq!(qtd(1usize, "título", "títulos"), "1 título");
        assert_eq!(qtd(999usize, "título", "títulos"), "999 títulos");
        assert_eq!(qtd(18547usize, "título", "títulos"), "18.547 títulos");
        assert_eq!(qtd(1234567i64, "título", "títulos"), "1.234.567 títulos");
        assert_eq!(qtd(-2500i64, "dia", "dias"), "-2.500 dias");
    }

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
        assert_eq!(competencia_anterior("2026-01").unwrap(), "2025-12");
        assert_eq!(fim_do_mes("2026-02").unwrap().to_string(), "2026-02-28");
        assert_eq!(formatar_reais(1234.5), "R$ 1.234,50");
        assert_eq!(formatar_reais(-0.5), "-R$ 0,50");
        assert_eq!(formatar_reais(1234567.0), "R$ 1.234.567,00");
    }
}

