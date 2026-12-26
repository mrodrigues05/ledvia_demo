//! Estimativa do DAS do Simples Nacional, passo a passo.
//!
//! Tabelas da LC 123/2006 com a redação da LC 155/2016 (em vigor desde
//! 2018): alíquota efetiva = (RBT12 × alíquota nominal − parcela a deduzir)
//! ÷ RBT12; DAS = receita bruta do mês × alíquota efetiva. Fator R: folha de
//! 12 meses ÷ RBT12 ≥ 28% leva as atividades sujeitas ao fator R do Anexo V
//! para o Anexo III.
//!
//! É uma ESTIMATIVA para planejamento: toda a receita entra num anexo só e sem
//! separar o que já foi recolhido antes. As receitas separadas (ST, monofásicos,
//! exportação, ISS retido, mais de um anexo) ficam em [`crate::segregacao`], a partir
//! das notas. Não trata o sublimite estadual de ICMS/ISS (R$ 3,6 milhões). O valor
//! oficial é o do PGDAS-D.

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

/// Tributos dentro do DAS, na ordem das colunas de [`partilha`].
pub const TRIBUTOS: [&str; 8] = ["IRPJ", "CSLL", "Cofins", "PIS/Pasep", "CPP", "IPI", "ICMS", "ISS"];
pub const COFINS: usize = 2;
pub const PIS: usize = 3;
pub const IPI: usize = 5;
pub const ICMS: usize = 6;
pub const ISS: usize = 7;
/// Teto do ISS dentro do DAS (LC 123/2006, Anexos III e IV, nota da 5ª faixa).
pub const TETO_ISS: f64 = 0.05;

/// Repartição do DAS por tributo, em centésimos de ponto percentual (LC 123/2006 com a
/// redação da LC 155/2016). Colunas na ordem de [`TRIBUTOS`]; cada faixa soma 100%.
type Reparticao = [[u32; 8]; 6];
const REPARTICAO_I: Reparticao = [
    [550, 350, 1274, 276, 4150, 0, 3400, 0],
    [550, 350, 1274, 276, 4150, 0, 3400, 0],
    [550, 350, 1274, 276, 4200, 0, 3350, 0],
    [550, 350, 1274, 276, 4200, 0, 3350, 0],
    [550, 350, 1274, 276, 4200, 0, 3350, 0],
    [1350, 1000, 2827, 613, 4210, 0, 0, 0],
];
const REPARTICAO_II: Reparticao = [
    [550, 350, 1151, 249, 3750, 750, 3200, 0],
    [550, 350, 1151, 249, 3750, 750, 3200, 0],
    [550, 350, 1151, 249, 3750, 750, 3200, 0],
    [550, 350, 1151, 249, 3750, 750, 3200, 0],
    [550, 350, 1151, 249, 3750, 750, 3200, 0],
    [850, 750, 2096, 454, 2350, 3500, 0, 0],
];
const REPARTICAO_III: Reparticao = [
    [400, 350, 1282, 278, 4340, 0, 0, 3350],
    [400, 350, 1405, 305, 4340, 0, 0, 3200],
    [400, 350, 1364, 296, 4340, 0, 0, 3250],
    [400, 350, 1364, 296, 4340, 0, 0, 3250],
    [400, 350, 1282, 278, 4340, 0, 0, 3350],
    [3500, 1500, 1603, 347, 3050, 0, 0, 0],
];
const REPARTICAO_IV: Reparticao = [
    [1880, 1520, 1767, 383, 0, 0, 0, 4450],
    [1980, 1520, 2055, 445, 0, 0, 0, 4000],
    [2080, 1520, 1973, 427, 0, 0, 0, 4000],
    [1780, 1920, 1890, 410, 0, 0, 0, 4000],
    [1880, 1920, 1808, 392, 0, 0, 0, 4000],
    [5350, 2150, 2055, 445, 0, 0, 0, 0],
];
const REPARTICAO_V: Reparticao = [
    [2500, 1500, 1410, 305, 2885, 0, 0, 1400],
    [2300, 1500, 1410, 305, 2785, 0, 0, 1700],
    [2400, 1500, 1492, 323, 2385, 0, 0, 1900],
    [2100, 1500, 1574, 341, 2385, 0, 0, 2100],
    [2300, 1250, 1410, 305, 2385, 0, 0, 2350],
    [3500, 1550, 1644, 356, 2950, 0, 0, 0],
];

/// Fatia de cada tributo no DAS (frações na ordem de [`TRIBUTOS`]), como está na tabela.
pub fn reparticao(anexo: &str, faixa: usize) -> Option<[f64; 8]> {
    let t = match anexo {
        "I" => &REPARTICAO_I,
        "II" => &REPARTICAO_II,
        "III" => &REPARTICAO_III,
        "IV" => &REPARTICAO_IV,
        "V" => &REPARTICAO_V,
        _ => return None,
    };
    Some(t.get(faixa.checked_sub(1)?)?.map(|v| v as f64 / 10_000.0))
}

/// [`reparticao`] com o teto do ISS: quando a fatia do ISS passaria de 5% da receita, ela
/// para em 5% e a diferença vai, em proporção, para os tributos federais.
pub fn partilha(anexo: &str, faixa: usize, efetiva: f64) -> Option<[f64; 8]> {
    let mut p = reparticao(anexo, faixa)?;
    if p[ISS] * efetiva > TETO_ISS {
        let iss = TETO_ISS / efetiva;
        let sobra = (1.0 - iss) / (1.0 - p[ISS]);
        for (i, v) in p.iter_mut().enumerate() {
            *v = if i == ISS { iss } else { *v * sobra };
        }
    }
    Some(p)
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

/// Categorias de despesa que contam como folha no fator R (salários, pró-labore, encargos
/// sociais, férias, 13º, FGTS, INSS patronal). Juros e multa nunca são folha, e "encargos" só
/// conta sozinho ou quando o nome diz que é de pessoal ("Encargos financeiros" não é).
pub fn e_folha(nome_categoria: &str) -> bool {
    let n = format!(" {} ", normalizar_texto(nome_categoria));
    let tem = |chaves: &[&str]| chaves.iter().any(|k| n.contains(k));
    if tem(&[" juros", " multa"]) {
        return false;
    }
    if tem(&[" salari", " folha", " pro labore", " prolabore", " fgts", " inss", " ferias", " 13 ", " decimo terceiro", " ordenado"]) {
        return true;
    }
    n == " encargos " || (n.contains(" encargos ") && tem(&[" socia", " trabalhista", " previdencia", " patrona", " pessoal", " funcionario"]))
}

/// A categoria é devolução (ou cancelamento) de venda? Ela abate a receita bruta. Devolução de
/// compra não. Quem chama já escolheu as despesas do grupo "deduções".
pub fn e_devolucao_de_venda(nome_categoria: &str) -> bool {
    let n = format!(" {} ", normalizar_texto(nome_categoria));
    let tem = |chaves: &[&str]| chaves.iter().any(|k| n.contains(k));
    (tem(&[" devoluc"]) && !tem(&[" compra", " fornecedor"])) || (tem(&[" venda"]) && tem(&[" cancelad", " cancelament"]))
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
    /// Receita bruta do mês, já sem as devoluções de venda: a base do DAS.
    pub receita_mes: f64,
    /// Devoluções de venda lançadas no mês.
    #[serde(default)]
    pub devolucoes_mes: f64,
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
    /// Devoluções de venda (positivas) nos 12 meses anteriores e no mês, em centavos.
    pub devolucoes_12m_c: &'a [(String, i64)],
    pub devolucao_mes_c: i64,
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
    let mut passos = Vec::new();
    // a devolução abate a receita no mês em que acontece (Res. CGSN 140/2018, art. 17)
    let receita_mes_c = (i.receita_mes_c - i.devolucao_mes_c).max(0);
    if i.devolucao_mes_c > i.receita_mes_c {
        avisos.push(format!("As devoluções do mês ({}) passaram das vendas ({}): a sobra abate os meses seguintes e não entrou nesta conta.", brl(i.devolucao_mes_c as f64 / 100.0), brl(i.receita_mes_c as f64 / 100.0)));
    }
    let vendas12_c: i64 = meses.iter().map(|(_, c)| c).sum();
    let devolvido12_c: i64 = i.devolucoes_12m_c.iter().map(|(_, c)| c).sum();
    let soma12_c = (vendas12_c - devolvido12_c).max(0);
    if devolvido12_c > 0 {
        passos.push(format!(
            "Receita dos 12 meses anteriores: vendas de {} − devoluções de {} = {}.",
            brl(vendas12_c as f64 / 100.0),
            brl(devolvido12_c as f64 / 100.0),
            brl(soma12_c as f64 / 100.0)
        ));
    }
    let meses_base = meses.len() as i64;
    // início de atividade (LC 123, art. 18, §§ 1º-2º): média dos meses × 12
    let rbt12 = if meses_base == 0 {
        avisos.push("Primeiro mês de atividade: o RBT12 usa a receita do próprio mês × 12.".into());
        receita_mes_c as f64 / 100.0 * 12.0
    } else if meses_base < 12 {
        let r = soma12_c as f64 / 100.0 / meses_base as f64 * 12.0;
        passos.push(format!("Há receita em só {meses_base} dos 12 meses anteriores: RBT12 proporcional = {} ÷ {meses_base} × 12 = {}.", brl(soma12_c as f64 / 100.0), brl(r)));
        avisos.push(format!(
            "A conta supõe início de atividade: média dos {meses_base} meses com receita × 12. Se a empresa é antiga e só não vendeu nos outros meses, o RBT12 é a soma dos 12 meses ({}): confira no PGDAS-D.",
            brl(soma12_c as f64 / 100.0)
        ));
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
    if i.devolucao_mes_c > 0 {
        passos.push(format!(
            "Receita de {}: vendas de {} − devoluções de {} = {}.",
            mes_br(competencia),
            brl(i.receita_mes_c as f64 / 100.0),
            brl(i.devolucao_mes_c as f64 / 100.0),
            brl(receita_mes)
        ));
    }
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
        devolucoes_mes: i.devolucao_mes_c as f64 / 100.0,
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
        for anexo in ["I", "II", "III", "IV", "V"] {
            for faixa in 1..=6 {
                let soma: f64 = reparticao(anexo, faixa).unwrap().iter().sum();
                assert!((soma - 1.0).abs() < 1e-9, "anexo {anexo} faixa {faixa}: {soma}");
            }
        }
        // nota da 5ª faixa do Anexo III: ISS fixo em 5% e o resto em 6,02 / 5,26 / 19,28 / 4,18 / 65,26
        let ef = 0.18;
        let p = partilha("III", 5, ef).unwrap();
        assert!((p[ISS] * ef - 0.05).abs() < 1e-12 && (p.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        for (i, nota) in [0.0602, 0.0526, 0.1928, 0.0418, 0.6526].iter().enumerate() {
            assert!((p[i] * ef / (ef - 0.05) - nota).abs() < 6e-5, "{}: {}", TRIBUTOS[i], p[i] * ef / (ef - 0.05));
        }
        assert_eq!(partilha("III", 5, 0.149), reparticao("III", 5));
        assert!(e_folha("Salários e ordenados") && e_folha("Pró-labore") && e_folha("FGTS") && e_folha("13º salário"));
        assert!(!e_folha("Aluguel") && !e_folha("Energia elétrica"));
        assert_eq!(brl(1234567.8), "R$ 1.234.567,80");
    }

    /// 12 meses de R$ 50.000 (RBT12 de R$ 600.000).
    fn meses_de_50_mil() -> Vec<(String, i64)> {
        (1..=12).map(|k| (somar_meses("2026-11", -k).unwrap(), 5_000_000)).collect()
    }

    #[test]
    fn devolucao_abate_o_mes_e_o_rbt12() {
        let vendas: Vec<(String, i64)> = (1..=12).map(|k| (somar_meses("2026-11", -k).unwrap(), if k == 1 { 8_333_337 } else { 8_333_333 })).collect();
        let base = InsumosDas { competencia: "2026-11", anexo: Some("I"), regime: Some("simples_nacional"), receitas_12m_c: &vendas, receita_mes_c: 10_000_000, devolucoes_12m_c: &[], devolucao_mes_c: 500_000, folha: None };
        // RBT12 de R$ 1.000.000, venda de R$ 100.000 e devolução de R$ 5.000: 95.000 × 8,45%
        let e = calcular(&base).unwrap();
        assert_eq!((e.receita_mes, e.devolucoes_mes, e.das_estimado), (95_000.0, 5_000.0, 8_027.5));
        assert!(e.passos.iter().any(|p| p.contains("vendas de R$ 100.000,00 − devoluções de R$ 5.000,00 = R$ 95.000,00")), "{:?}", e.passos);
        // a devolução dos 12 meses abate o RBT12; mês só com devolução não vira mês com receita
        let dev = [("2026-05".to_string(), 10_000_000)];
        let e = calcular(&InsumosDas { devolucoes_12m_c: &dev, devolucao_mes_c: 0, ..base.clone() }).unwrap();
        assert_eq!((e.rbt12, e.meses_base, e.receita_mes), (900_000.0, 12, 100_000.0));
        // devolução maior que a venda: a receita do mês não fica negativa, e avisa
        let e = calcular(&InsumosDas { receita_mes_c: 100_000, ..base }).unwrap();
        assert_eq!((e.receita_mes, e.das_estimado), (0.0, 0.0));
        assert!(e.avisos.iter().any(|a| a.contains("passaram das vendas")), "{:?}", e.avisos);
        assert!(e_devolucao_de_venda("Devoluções de vendas") && e_devolucao_de_venda("Devolução de mercadorias") && e_devolucao_de_venda("Vendas canceladas"));
        assert!(!e_devolucao_de_venda("Devolução de compra") && !e_devolucao_de_venda("ICMS sobre vendas"));
    }

    #[test]
    fn juros_nao_e_folha() {
        for sim in ["Encargos sociais", "Encargos", "Encargos trabalhistas", "Folha e encargos", "Encargos sobre salários", "INSS patronal"] {
            assert!(e_folha(sim), "{sim}");
        }
        for nao in ["Juros e encargos", "Encargos financeiros", "Encargos bancários", "Encargos de mora", "Encargos sobre empréstimo", "Juros sobre FGTS em atraso"] {
            assert!(!e_folha(nao), "{nao}");
        }
        // RBT12 de R$ 600.000: salários de R$ 150.000 dão 25% (Anexo V). Com os R$ 20.000 de juros, daria 28,33% (Anexo III)
        let categorias = [("Salários", 15_000_000i64), ("Juros e encargos", 2_000_000)];
        let folha: i64 = categorias.iter().filter(|(n, _)| e_folha(n)).map(|(_, c)| c).sum();
        let e = calcular(&InsumosDas {
            competencia: "2026-11",
            anexo: Some("V"),
            regime: Some("simples_nacional"),
            receitas_12m_c: &meses_de_50_mil(),
            receita_mes_c: 5_000_000,
            devolucoes_12m_c: &[],
            devolucao_mes_c: 0,
            folha: Some((folha as f64 / 100.0, vec!["Salários".into()], false)),
        })
        .unwrap();
        assert_eq!((e.fator_r.unwrap().razao, e.anexo_aplicado.as_str()), (0.25, "V"));
    }
}
