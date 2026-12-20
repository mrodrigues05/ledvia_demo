//! Estimativa do DAS do Simples Nacional, passo a passo.
//!
//! Tabelas da LC 123/2006 com a redação da LC 155/2016 (em vigor desde
//! 2018): alíquota efetiva = (RBT12 × alíquota nominal − parcela a deduzir)
//! ÷ RBT12; DAS = receita bruta do mês × alíquota efetiva. Fator R: folha de
//! 12 meses ÷ RBT12 ≥ 28% leva as atividades sujeitas ao fator R do Anexo V
//! para o Anexo III.
//!
//! É uma ESTIMATIVA para planejamento: não trata segregação de receitas
//! (ST, monofásicos, exportação, ISS retido), sublimite estadual de ICMS/ISS
//! (R$ 3,6 milhões) nem receitas de mais de um anexo. O valor oficial é o do
//! PGDAS-D.

use serde::{Deserialize, Serialize};

use crate::util::{normalizar_texto, somar_meses};

/// (limite superior da faixa de RBT12, alíquota nominal, parcela a deduzir)
type Faixa = (f64, f64, f64);

pub const ANEXO_I: [Faixa; 6] = [
    (180_000.0, 0.04, 0.0),
    (360_000.0, 0.073, 5_940.0),
    (720_000.0, 0.095, 13_860.0),
    (1_800_000.0, 0.107, 22_500.0),
    (3_600_000.0, 0.143, 87_300.0),
    (4_800_000.0, 0.19, 378_000.0),
];
pub const ANEXO_II: [Faixa; 6] = [
    (180_000.0, 0.045, 0.0),
    (360_000.0, 0.078, 5_940.0),
    (720_000.0, 0.10, 13_860.0),
    (1_800_000.0, 0.112, 22_500.0),
    (3_600_000.0, 0.147, 85_500.0),
    (4_800_000.0, 0.30, 720_000.0),
];
pub const ANEXO_III: [Faixa; 6] = [
    (180_000.0, 0.06, 0.0),
    (360_000.0, 0.112, 9_360.0),
    (720_000.0, 0.135, 17_640.0),
    (1_800_000.0, 0.16, 35_640.0),
    (3_600_000.0, 0.21, 125_640.0),
    (4_800_000.0, 0.33, 648_000.0),
];
pub const ANEXO_IV: [Faixa; 6] = [
    (180_000.0, 0.045, 0.0),
    (360_000.0, 0.09, 8_100.0),
    (720_000.0, 0.102, 12_420.0),
    (1_800_000.0, 0.14, 39_780.0),
    (3_600_000.0, 0.22, 183_780.0),
    (4_800_000.0, 0.33, 828_000.0),
];
pub const ANEXO_V: [Faixa; 6] = [
    (180_000.0, 0.155, 0.0),
    (360_000.0, 0.18, 4_500.0),
    (720_000.0, 0.195, 9_900.0),
    (1_800_000.0, 0.205, 17_100.0),
    (3_600_000.0, 0.23, 62_100.0),
    (4_800_000.0, 0.305, 540_000.0),
];

pub const LIMITE_SIMPLES: f64 = 4_800_000.0;
pub const FATOR_R_MINIMO: f64 = 0.28;

pub fn tabela(anexo: &str) -> Option<&'static [Faixa; 6]> {
    Some(match anexo {
        "I" => &ANEXO_I,
        "II" => &ANEXO_II,
        "III" => &ANEXO_III,
        "IV" => &ANEXO_IV,
        "V" => &ANEXO_V,
        _ => return None,
    })
}

pub fn arred(v: f64, casas: i32) -> f64 {
    let f = 10f64.powi(casas);
    (v * f).round() / f
}

/// Alíquota efetiva pela tabela: (faixa 1..6, nominal, parcela, efetiva).
/// None acima do limite do Simples.
pub fn aliquota_efetiva(anexo: &str, rbt12: f64) -> Option<(usize, f64, f64, f64)> {
    let t = tabela(anexo)?;
    if rbt12 > LIMITE_SIMPLES {
        return None;
    }
    let (i, &(_, nominal, parcela)) = t.iter().enumerate().find(|(_, (lim, _, _))| rbt12 <= *lim)?;
    // na primeira faixa a efetiva é a nominal (inclusive com RBT12 = 0)
    let efetiva = if rbt12 <= 0.0 { nominal } else { (rbt12 * nominal - parcela) / rbt12 };
    Some((i + 1, nominal, parcela, arred(efetiva, 6)))
}

/// Categorias de despesa que contam como folha no fator R (salários,
/// pró-labore, encargos, férias, 13º, FGTS, INSS patronal).
pub fn e_folha(nome_categoria: &str) -> bool {
    let n = format!(" {} ", normalizar_texto(nome_categoria));
    [" salari", " folha", " pro labore", " prolabore", " pro-labore", " encargos", " fgts", " inss", " ferias", " 13 ", " decimo terceiro", " ordenado"]
        .iter()
        .any(|k| n.contains(k))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FatorR {
    pub folha_12m: f64,
    pub razao: f64,
    pub categorias_folha: Vec<String>,
    /// A folha veio informada pelo usuário (e não somada das categorias).
    pub informada: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EstimativaDas {
    pub competencia: String,
    pub estimativa: bool,
    pub anexo_configurado: String,
    pub anexo_aplicado: String,
    pub rbt12: f64,
    /// Meses com receita usados no RBT12 (menos de 12 = início de atividade, proporcionalizado).
    pub meses_base: i64,
    pub faixa: usize,
    pub aliquota_nominal: f64,
    pub parcela_deduzir: f64,
    pub aliquota_efetiva: f64,
    pub receita_mes: f64,
    pub das_estimado: f64,
    pub fator_r: Option<FatorR>,
    /// A conta inteira, em português, com os números.
    pub passos: Vec<String>,
    pub avisos: Vec<String>,
}

pub fn brl(v: f64) -> String {
    let neg = v < 0.0;
    let c = (v.abs() * 100.0).round() as i64;
    let (int, cent) = (c / 100, c % 100);
    let s = int.to_string();
    let mut com_pontos = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            com_pontos.push('.');
        }
        com_pontos.push(ch);
    }
    format!("{}R$ {com_pontos},{cent:02}", if neg { "−" } else { "" })
}

pub fn pct(v: f64, casas: usize) -> String {
    format!("{:.*}%", casas, v * 100.0).replace('.', ",")
}

/// Os 12 meses anteriores à competência: (primeiro, último).
pub fn janela_12m(competencia: &str) -> Option<(String, String)> {
    Some((somar_meses(competencia, -12)?, somar_meses(competencia, -1)?))
}

/// O que o cálculo do DAS precisa, já lido da base (servidor) ou do livro (navegador).
#[derive(Debug, Clone)]
pub struct InsumosDas<'a> {
    pub competencia: &'a str,
    pub anexo: Option<&'a str>,
    pub regime: Option<&'a str>,
    /// Receita bruta (grupo receita_bruta) dos meses COM receita nos 12 anteriores, em centavos.
    pub receitas_12m_c: &'a [(String, i64)],
    pub receita_mes_c: i64,
    /// Só se a atividade está sujeita ao fator R: (folha de 12 meses, categorias somadas, informada pelo usuário).
    pub folha: Option<(f64, Vec<String>, bool)>,
}

/// Estima o DAS do mês, passo a passo.
pub fn calcular(i: &InsumosDas) -> Result<EstimativaDas, String> {
    let competencia = i.competencia;
    let Some(anexo) = i.anexo else {
        return Err("informe o anexo do Simples Nacional da empresa (I a V) nos dados tributários do cliente".into());
    };
    let mut avisos = vec!["Estimativa para planejamento: confira o valor oficial no PGDAS-D.".to_string()];
    if i.regime.is_some_and(|r| r != "simples_nacional") {
        avisos.push(format!("O regime cadastrado é \"{}\", não Simples Nacional.", i.regime.unwrap_or_default()));
    }
    let Some((ini12, fim12)) = janela_12m(competencia) else {
        return Err("competência inválida; use AAAA-MM".into());
    };
    let meses = i.receitas_12m_c;
    let receita_mes_c = i.receita_mes_c;
    let soma12_c: i64 = meses.iter().map(|(_, c)| c).sum();
    let meses_base = meses.len() as i64;
    let mut passos = Vec::new();
    // início de atividade (LC 123, art. 18, §§ 1º-2º): média dos meses × 12
    let rbt12 = if meses_base == 0 {
        avisos.push("Primeiro mês de atividade: o RBT12 usa a receita do próprio mês × 12.".into());
        receita_mes_c as f64 / 100.0 * 12.0
    } else if meses_base < 12 {
        let r = soma12_c as f64 / 100.0 / meses_base as f64 * 12.0;
        passos.push(format!("Há receita em só {meses_base} dos 12 meses anteriores: RBT12 proporcional = {} ÷ {meses_base} × 12 = {}.", brl(soma12_c as f64 / 100.0), brl(r)));
        r
    } else {
        soma12_c as f64 / 100.0
    };
    let rbt12 = arred(rbt12, 2);
    if meses_base >= 12 {
        passos.push(format!("RBT12 (receita bruta de {} a {}) = {}.", mes_br(&ini12), mes_br(&fim12), brl(rbt12)));
    }
    if rbt12 > LIMITE_SIMPLES {
        return Err(format!("RBT12 de {} passa do limite do Simples Nacional ({}).", brl(rbt12), brl(LIMITE_SIMPLES)));
    }
    if rbt12 > 3_600_000.0 {
        avisos.push("RBT12 acima do sublimite de R$ 3,6 milhões: ICMS e ISS passam a ser recolhidos fora do DAS (não tratado nesta estimativa).".into());
    }

    // fator R
    let mut aplicado = anexo.to_string();
    let mut fator = None;
    if let Some((folha, categorias, informada)) = i.folha.clone() {
        // início de atividade: a receita foi anualizada acima; a folha somada da base
        // cobre os mesmos meses e é anualizada do mesmo jeito (a informada já é de 12 meses)
        let folha = if !informada && (1..12).contains(&meses_base) {
            let anual = arred(folha / meses_base as f64 * 12.0, 2);
            passos.push(format!("Folha proporcional, como a receita: {} ÷ {meses_base} × 12 = {}.", brl(folha), brl(anual)));
            anual
        } else {
            folha
        };
        let razao = if rbt12 > 0.0 { arred(folha / rbt12, 4) } else { 0.0 };
        aplicado = if razao >= FATOR_R_MINIMO { "III".into() } else { "V".into() };
        passos.push(format!(
            "Fator R = folha de 12 meses ÷ RBT12 = {} ÷ {} = {} → {} 28%, então a atividade é tributada no Anexo {aplicado}.",
            brl(folha),
            brl(rbt12),
            pct(razao, 2),
            if razao >= FATOR_R_MINIMO { "igual ou acima de" } else { "abaixo de" }
        ));
        if !informada && categorias.is_empty() {
            avisos.push("Nenhuma categoria de folha encontrada (salários, pró-labore, encargos): informe a folha de 12 meses para um fator R correto.".into());
        }
        fator = Some(FatorR { folha_12m: arred(folha, 2), razao, categorias_folha: categorias, informada });
    }

    let Some((faixa, nominal, parcela, efetiva)) = aliquota_efetiva(&aplicado, rbt12) else {
        return Err(format!("anexo inválido: {aplicado}"));
    };
    passos.push(format!("Anexo {aplicado}, faixa {faixa}: alíquota nominal {} e parcela a deduzir {}.", pct(nominal, 2), brl(parcela)));
    if rbt12 > 0.0 {
        passos.push(format!(
            "Alíquota efetiva = ({} × {} − {}) ÷ {} = {}.",
            brl(rbt12),
            pct(nominal, 2),
            brl(parcela),
            brl(rbt12),
            pct(efetiva, 4)
        ));
    }
    let receita_mes = receita_mes_c as f64 / 100.0;
    let das = arred(receita_mes * efetiva, 2);
    passos.push(format!("DAS estimado = receita bruta de {} ({}) × {} = {}.", mes_br(competencia), brl(receita_mes), pct(efetiva, 4), brl(das)));
    Ok(EstimativaDas {
        competencia: competencia.to_string(),
        estimativa: true,
        anexo_configurado: anexo.to_string(),
        anexo_aplicado: aplicado,
        rbt12,
        meses_base,
        faixa,
        aliquota_nominal: nominal,
        parcela_deduzir: parcela,
        aliquota_efetiva: efetiva,
        receita_mes,
        das_estimado: das,
        fator_r: fator,
        passos,
        avisos,
    })
}

pub fn mes_br(c: &str) -> String {
    crate::util::parse_competencia(c).map(|(a, m)| format!("{m:02}/{a}")).unwrap_or_else(|| c.to_string())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tabelas_da_lc_155() {
        // exemplos conferidos à mão: (RBT12 × nominal − parcela) ÷ RBT12
        assert_eq!(aliquota_efetiva("I", 1_000_000.0), Some((4, 0.107, 22_500.0, 0.0845)));
        assert_eq!(aliquota_efetiva("I", 150_000.0).unwrap().3, 0.04);
        assert_eq!(aliquota_efetiva("III", 360_000.0).unwrap().3, 0.086);
        assert_eq!(aliquota_efetiva("III", 360_000.01).unwrap().0, 3);
        assert_eq!(aliquota_efetiva("V", 500_000.0).unwrap().3, 0.1752);
        assert_eq!(aliquota_efetiva("II", 0.0).unwrap().3, 0.045);
        assert!(aliquota_efetiva("I", 4_800_000.01).is_none());
        assert!(aliquota_efetiva("VI", 1.0).is_none());
        // continuidade: no limite das faixas 1 a 5 as duas fórmulas dão a mesma
        // efetiva (a 6ª salta de propósito: acima de R$ 3,6 mi ICMS/ISS saem do DAS)
        for anexo in ["I", "II", "III", "IV", "V"] {
            let t = tabela(anexo).unwrap();
            for w in t[..5].windows(2) {
                let lim = w[0].0;
                let a = (lim * w[0].1 - w[0].2) / lim;
                let b = (lim * w[1].1 - w[1].2) / lim;
                assert!((a - b).abs() < 1e-9, "anexo {anexo} no limite {lim}: {a} × {b}");
            }
        }
        assert!(e_folha("Salários e ordenados") && e_folha("Pró-labore") && e_folha("FGTS") && e_folha("13º salário"));
        assert!(!e_folha("Aluguel") && !e_folha("Energia elétrica"));
        assert_eq!(brl(1234567.8), "R$ 1.234.567,80");
    }
}
