//! Dias úteis para os prazos do fechamento: segunda a sexta, menos os feriados
//! nacionais (fixos, mais a Sexta-feira Santa, que depende da Páscoa).
//! Carnaval e Corpus Christi são ponto facultativo e contam como dia útil;
//! feriados estaduais e municipais não entram. A validar com o escritório.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

/// Domingo de Páscoa (algoritmo de Meeus/Jones/Butcher, calendário gregoriano).
pub fn pascoa(ano: i32) -> NaiveDate {
    let a = ano % 19;
    let b = ano / 100;
    let c = ano % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let mes = (h + l - 7 * m + 114) / 31;
    let dia = (h + l - 7 * m + 114) % 31 + 1;
    NaiveDate::from_ymd_opt(ano, mes as u32, dia as u32).expect("data da Páscoa válida")
}

/// Feriado nacional (Lei 662/1949 e alterações, mais a Sexta-feira Santa).
pub fn feriado_nacional(d: NaiveDate) -> bool {
    const FIXOS: [(u32, u32); 9] = [(1, 1), (4, 21), (5, 1), (9, 7), (10, 12), (11, 2), (11, 15), (11, 20), (12, 25)];
    FIXOS.contains(&(d.month(), d.day())) || d == pascoa(d.year()) - Duration::days(2)
}

pub fn dia_util(d: NaiveDate) -> bool {
    !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) && !feriado_nacional(d)
}

/// O `n`-ésimo dia útil (1 = primeiro) do mês seguinte à competência `AAAA-MM`:
/// é assim que os escritórios combinam prazo de fechamento ("até o 5º dia útil").
pub fn prazo_dia_util(competencia: &str, n: u32) -> Option<NaiveDate> {
    let inicio = NaiveDate::parse_from_str(&format!("{competencia}-01"), "%Y-%m-%d").ok()?;
    let mut d = inicio.checked_add_months(chrono::Months::new(1))?;
    let mut contados = 0;
    loop {
        if dia_util(d) {
            contados += 1;
            if contados >= n.max(1) {
                return Some(d);
            }
        }
        d = d.succ_opt()?;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn data(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn pascoa_de_anos_conhecidos() {
        assert_eq!(pascoa(2024), data("2024-03-31"));
        assert_eq!(pascoa(2025), data("2025-04-20"));
        assert_eq!(pascoa(2026), data("2026-04-05"));
        assert_eq!(pascoa(2027), data("2027-03-28"));
    }

    #[test]
    fn feriados_e_fins_de_semana() {
        assert!(feriado_nacional(data("2026-04-03"))); // Sexta-feira Santa
        assert!(feriado_nacional(data("2026-11-20"))); // Consciência Negra
        assert!(!dia_util(data("2026-12-25")));
        assert!(!dia_util(data("2026-12-26"))); // sábado
        assert!(dia_util(data("2026-02-16"))); // Carnaval: ponto facultativo
    }

    #[test]
    fn prazo_pula_fim_de_semana_e_feriado() {
        // dezembro/2026 → janeiro/2027: 1º é feriado (sexta), 2 e 3 fim de semana
        assert_eq!(prazo_dia_util("2026-12", 1), Some(data("2027-01-04")));
        assert_eq!(prazo_dia_util("2026-12", 5), Some(data("2027-01-08")));
        // outubro/2026 → novembro: 2 (seg) Finados, 1 domingo
        assert_eq!(prazo_dia_util("2026-10", 1), Some(data("2026-11-03")));
        // março/2026 → abril: 3 é Sexta-feira Santa
        assert_eq!(prazo_dia_util("2026-03", 3), Some(data("2026-04-06")));
        assert_eq!(prazo_dia_util("2026-13", 1), None);
    }
}
