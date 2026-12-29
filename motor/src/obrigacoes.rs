//! Calendário de obrigações: o que vence no mês para cada cliente, pelo regime.
//!
//! Função pura: recebe o mês de vencimento (`AAAA-MM`) e o perfil do cliente e
//! devolve as guias e declarações que vencem nele, com a data já ajustada pela
//! regra de dia útil de cada uma (feriados nacionais de `calendario`).
//! Todas as regras estão em `docs/piloto/regras-para-validar.md`, a confirmar.

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use crate::calendario::dia_util;

/// O que fazer quando o vencimento cai em fim de semana ou feriado nacional.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ajuste {
    /// passa para o próximo dia útil
    Prorroga,
    /// volta para o dia útil anterior
    Antecipa,
    /// a data é a da lei, sem ajuste (declarações anuais)
    Fixo,
}

/// O que o calendário precisa saber do cliente.
#[derive(Debug, Clone, Copy, Default)]
pub struct Perfil<'a> {
    /// simples_nacional | lucro_presumido | lucro_real | mei (vazio = Simples, como no resto do produto)
    pub regime: Option<&'a str>,
    /// tem empregado registrado: DCTFWeb e FGTS Digital
    pub tem_folha: bool,
    /// tem parcelamento ativo na Receita ou no Simples
    pub tem_parcelamento: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Obrigacao {
    /// chave estável: das | das_mei | dctfweb | fgts | pis_cofins | irpj_csll | defis | dasn_simei | parcelamento
    pub chave: &'static str,
    pub nome: &'static str,
    /// mês (AAAA-MM), trimestre (AAAA-Tn) ou ano (AAAA) a que a obrigação se refere
    pub competencia: String,
    pub vencimento: NaiveDate,
    /// a data antes do ajuste de dia útil
    pub data_legal: NaiveDate,
    pub ajuste: Ajuste,
    /// a regra em uma frase, para a tela mostrar
    pub regra: &'static str,
}

/// O que o calendário ainda não cobre para o perfil (a tela avisa).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Calendario {
    pub mes: String,
    pub obrigacoes: Vec<Obrigacao>,
    pub fora: Vec<&'static str>,
}

fn ajustar(d: NaiveDate, ajuste: Ajuste) -> NaiveDate {
    let mut d = d;
    match ajuste {
        Ajuste::Fixo => d,
        Ajuste::Prorroga => {
            while !dia_util(d) {
                d = d.succ_opt().expect("data dentro do calendário");
            }
            d
        }
        Ajuste::Antecipa => {
            while !dia_util(d) {
                d = d.pred_opt().expect("data dentro do calendário");
            }
            d
        }
    }
}

fn ultimo_dia_util(ano: i32, mes: u32) -> NaiveDate {
    let fim = NaiveDate::from_ymd_opt(ano, mes, 1).expect("mês válido") + Months::new(1) - chrono::Duration::days(1);
    ajustar(fim, Ajuste::Antecipa)
}

/// Nome de cada obrigação, pela chave (a tela e o portal usam o mesmo).
pub fn nome(chave: &str) -> &'static str {
    match chave {
        "das" => "DAS do Simples Nacional",
        "das_mei" => "DAS do MEI",
        "dctfweb" => "DCTFWeb (guia da previdência)",
        "fgts" => "FGTS Digital",
        "pis_cofins" => "PIS e Cofins",
        "irpj_csll" => "IRPJ e CSLL (trimestral)",
        "defis" => "DEFIS (declaração anual do Simples)",
        "dasn_simei" => "DASN-SIMEI (declaração anual do MEI)",
        "parcelamento" => "Parcela do parcelamento",
        _ => "Guia",
    }
}

/// Lê `AAAA-MM`.
pub fn ler_mes(mes: &str) -> Option<NaiveDate> {
    if mes.len() != 7 {
        return None;
    }
    NaiveDate::parse_from_str(&format!("{mes}-01"), "%Y-%m-%d").ok()
}

/// As obrigações que vencem em `mes` (AAAA-MM) para o perfil.
pub fn do_mes(mes: &str, p: &Perfil) -> Option<Calendario> {
    let inicio = ler_mes(mes)?;
    let (ano, m) = (inicio.year(), inicio.month());
    let anterior = inicio - Months::new(1);
    let comp = anterior.format("%Y-%m").to_string();
    let dia = |d: u32| NaiveDate::from_ymd_opt(ano, m, d).expect("dia do mês");
    let mut obs = Vec::new();
    let mut fora = Vec::new();
    let mut por = |chave: &'static str, competencia: String, legal: NaiveDate, ajuste, regra| {
        obs.push(Obrigacao { chave, nome: nome(chave), competencia, vencimento: ajustar(legal, ajuste), data_legal: legal, ajuste, regra });
    };
    let regime = p.regime.unwrap_or("simples_nacional");
    match regime {
        "simples_nacional" => {
            por("das", comp.clone(), dia(20), Ajuste::Prorroga, "dia 20 do mês seguinte; fim de semana ou feriado passa para o próximo dia útil");
            if m == 3 {
                por("defis", (ano - 1).to_string(), dia(31), Ajuste::Fixo, "até 31 de março do ano seguinte");
            }
        }
        "mei" => {
            por("das_mei", comp.clone(), dia(20), Ajuste::Prorroga, "dia 20 do mês seguinte; fim de semana ou feriado passa para o próximo dia útil");
            if m == 5 {
                por("dasn_simei", (ano - 1).to_string(), dia(31), Ajuste::Fixo, "até 31 de maio do ano seguinte");
            }
        }
        "lucro_presumido" => {
            por("pis_cofins", comp.clone(), dia(25), Ajuste::Antecipa, "dia 25 do mês seguinte; fim de semana ou feriado volta para o dia útil anterior");
            if matches!(m, 1 | 4 | 7 | 10) {
                let tri = (anterior.month() - 1) / 3 + 1;
                por("irpj_csll", format!("{}-T{tri}", anterior.year()), ultimo_dia_util(ano, m), Ajuste::Fixo, "último dia útil do mês seguinte ao fim do trimestre (cota única)");
            }
        }
        _ => fora.push("Os impostos do Lucro Real ainda não entram no calendário; só a folha."),
    }
    if p.tem_folha && regime != "mei" {
        por("dctfweb", comp.clone(), dia(20), Ajuste::Antecipa, "dia 20 do mês seguinte; fim de semana ou feriado volta para o dia útil anterior");
    }
    // FGTS: "todos os empregadores" depositam até o dia 20 (Lei 8.036/1990, art. 15), o MEI com
    // empregado também. A DCTFWeb do MEI depende de instrução da Receita ainda não lida.
    if p.tem_folha {
        por("fgts", comp.clone(), dia(20), Ajuste::Antecipa, "dia 20 do mês seguinte; fim de semana ou feriado volta para o dia útil anterior");
    }
    if p.tem_parcelamento {
        por("parcelamento", format!("{ano:04}-{m:02}"), ultimo_dia_util(ano, m), Ajuste::Fixo, "último dia útil do mês");
    }
    obs.sort_by(|a, b| a.vencimento.cmp(&b.vencimento).then(a.chave.cmp(b.chave)));
    Some(Calendario { mes: mes.to_string(), obrigacoes: obs, fora })
}

/// Situação da guia: a_gerar | enviada | aberta | paga.
pub fn situacao(enviada: bool, aberta: bool, paga: bool) -> &'static str {
    if paga {
        "paga"
    } else if aberta {
        "aberta"
    } else if enviada {
        "enviada"
    } else {
        "a_gerar"
    }
}

/// Atrasada: o vencimento passou e a guia não foi paga nem aberta pelo cliente.
/// Aberta sem pagamento informado não conta como atrasada: o escritório não tem o dado.
pub fn atrasada(vencimento: NaiveDate, hoje: NaiveDate, situacao: &str) -> bool {
    vencimento < hoje && matches!(situacao, "a_gerar" | "enviada")
}

#[cfg(test)]
mod testes {
    use super::*;

    fn data(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn perfil(regime: &str, folha: bool) -> Perfil<'_> {
        Perfil { regime: Some(regime), tem_folha: folha, tem_parcelamento: false }
    }
    fn venc(c: &Calendario, chave: &str) -> NaiveDate {
        c.obrigacoes.iter().find(|o| o.chave == chave).unwrap_or_else(|| panic!("sem {chave}")).vencimento
    }

    #[test]
    fn das_prorroga_e_folha_antecipa() {
        // 20/12/2026 é domingo: o DAS vai para 21 (segunda); DCTFWeb e FGTS voltam para 18 (sexta)
        let c = do_mes("2026-12", &perfil("simples_nacional", true)).unwrap();
        assert_eq!(venc(&c, "das"), data("2026-12-21"));
        assert_eq!(venc(&c, "dctfweb"), data("2026-12-18"));
        assert_eq!(venc(&c, "fgts"), data("2026-12-18"));
        assert_eq!(c.obrigacoes[0].competencia, "2026-11");
        assert!(c.obrigacoes.windows(2).all(|w| w[0].vencimento <= w[1].vencimento), "em ordem de vencimento");
    }

    #[test]
    fn sem_folha_so_o_das() {
        let c = do_mes("2026-06", &perfil("simples_nacional", false)).unwrap();
        assert_eq!(c.obrigacoes.iter().map(|o| o.chave).collect::<Vec<_>>(), ["das"]);
        // regime vazio conta como Simples
        assert_eq!(do_mes("2026-06", &Perfil::default()).unwrap().obrigacoes[0].chave, "das");
    }

    #[test]
    fn defis_em_marco_e_dasn_em_maio() {
        let c = do_mes("2027-03", &perfil("simples_nacional", false)).unwrap();
        let d = c.obrigacoes.iter().find(|o| o.chave == "defis").unwrap();
        assert_eq!((d.competencia.as_str(), d.vencimento), ("2026", data("2027-03-31")));
        assert!(do_mes("2027-04", &perfil("simples_nacional", false)).unwrap().obrigacoes.iter().all(|o| o.chave != "defis"));
        let mei = do_mes("2027-05", &perfil("mei", true)).unwrap();
        assert_eq!(venc(&mei, "dasn_simei"), data("2027-05-31"));
        assert!(mei.obrigacoes.iter().all(|o| o.chave != "dctfweb"), "MEI fica fora da DCTFWeb aqui");
        // Lei 8.036/1990, art. 15: "todos os empregadores", o MEI com empregado inclusive
        assert!(mei.obrigacoes.iter().any(|o| o.chave == "fgts"), "MEI com folha deposita o FGTS");
        assert!(do_mes("2027-05", &perfil("mei", false)).unwrap().obrigacoes.iter().all(|o| o.chave != "fgts"));
    }

    #[test]
    fn presumido_mensal_e_trimestral() {
        // 25/04/2027 é domingo: PIS e Cofins antecipam para 23 (sexta)
        let c = do_mes("2027-04", &perfil("lucro_presumido", false)).unwrap();
        assert_eq!(venc(&c, "pis_cofins"), data("2027-04-23"));
        let t = c.obrigacoes.iter().find(|o| o.chave == "irpj_csll").unwrap();
        assert_eq!((t.competencia.as_str(), t.vencimento), ("2027-T1", data("2027-04-30")));
        // janeiro traz o 4º trimestre do ano anterior; fevereiro não tem IRPJ
        assert_eq!(do_mes("2027-01", &perfil("lucro_presumido", false)).unwrap().obrigacoes.iter().find(|o| o.chave == "irpj_csll").unwrap().competencia, "2026-T4");
        assert!(do_mes("2027-02", &perfil("lucro_presumido", false)).unwrap().obrigacoes.iter().all(|o| o.chave != "irpj_csll"));
    }

    #[test]
    fn parcelamento_no_ultimo_dia_util_e_real_avisado() {
        let p = Perfil { regime: Some("lucro_real"), tem_folha: false, tem_parcelamento: true };
        let c = do_mes("2026-10", &p).unwrap();
        // 31/10/2026 é sábado
        assert_eq!(venc(&c, "parcelamento"), data("2026-10-30"));
        assert_eq!(c.fora.len(), 1);
        assert!(do_mes("2026-13", &p).is_none());
        assert!(do_mes("2026-1", &p).is_none());
    }

    #[test]
    fn situacao_e_atraso() {
        assert_eq!(situacao(false, false, false), "a_gerar");
        assert_eq!(situacao(true, false, false), "enviada");
        assert_eq!(situacao(true, true, false), "aberta");
        assert_eq!(situacao(true, true, true), "paga");
        let (v, hoje) = (data("2026-12-18"), data("2026-12-21"));
        assert!(atrasada(v, hoje, "a_gerar"));
        assert!(atrasada(v, hoje, "enviada"));
        assert!(!atrasada(v, hoje, "aberta"));
        assert!(!atrasada(v, v, "a_gerar"), "no dia do vencimento ainda não está atrasada");
    }
}
