//! Estimativa do DAS do Simples Nacional, passo a passo.
//!
//! Tabelas da LC 123/2006 com a redação da LC 155/2016 (em vigor desde
//! 2018): alíquota efetiva = (RBT12 × alíquota nominal − parcela a deduzir)
//! ÷ RBT12; DAS = receita bruta do mês × alíquota efetiva. Fator R: folha de
//! 12 meses ÷ RBT12 ≥ 28% leva as atividades sujeitas ao fator R do Anexo V
//! para o Anexo III; a razão é cortada em duas casas, sem arredondar (27,99% é 27%).
//!
//! Dinheiro em centavos inteiros e alíquota em fração exata: só o DAS final é arredondado
//! (metade para cima). O que sai em `f64` é para mostrar.
//!
//! Da competência 01/2027 em diante, os 12 meses terminam no mês anterior ao mês anterior
//! (Res. CGSN 190/2026, conferida no Diário Oficial): ver [`janela_12m`].
//!
//! É uma ESTIMATIVA para planejamento: toda a receita entra num anexo só e sem
//! separar o que já foi recolhido antes. As receitas separadas (ST, monofásicos,
//! exportação, ISS retido, mais de um anexo) ficam em [`crate::segregacao`], a partir
//! das notas. Não trata o sublimite estadual de ICMS/ISS (R$ 3,6 milhões). O valor
//! oficial é o do PGDAS-D.

use std::collections::BTreeMap;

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
/// O mesmo limite em centésimos: é com ele que o anexo é decidido.
pub const FATOR_R_MINIMO_CENTESIMOS: i64 = 28;
/// Primeira competência com a janela de 12 meses e o início de atividade da Res. CGSN 190/2026.
pub const JANELA_NOVA_DESDE: &str = "2027-01";

/// De 01/2027 em diante: tabelas da Res. CGSN 196/2026 (lida no DOU em 29/12/2026). Alíquotas e
/// parcelas iguais às de 2026 da 1ª à 5ª faixa; a 6ª faixa tem a nominal 0,1 ponto menor em 2027 e
/// 2028 ([`Aliquota::na_competencia`]). A divisão entre os tributos muda (CBS e IBS no lugar de PIS e
/// Cofins) e a conta ainda usa a de 2026 nessa divisão. Ver o item 19 das regras.
pub const AVISO_TABELA_2026: &str = "DAS de 2027 com a tabela de 2026 na divisão por tributo: pela Resolução CGSN 196/2026 (conferida no Diário Oficial), o total não muda da 1ª à 5ª faixa e a 6ª faixa tem 0,1 ponto a menos de 03/2027 a 12/2028 (janeiro e fevereiro de 2027 seguem a tabela de 2026 inteira, pela Resolução CGSN 200/2026), o que a conta já usa; muda a divisão, que a conta ainda não usa: CBS e um pouco de IBS no lugar de PIS e Cofins (mesma soma da 1ª à 5ª faixa) e, na 6ª faixa, só a CBS, menor que PIS + Cofins, com IRPJ, CSLL, CPP e IPI um pouco maiores.";

/// Primeira competência com as tabelas de 2027 e 2028 (Res. CGSN 196/2026): a Res. CGSN 200/2026 (DOU de
/// 29/12/2026, lida em 31/12/2026), art. 1º, § 1º, III, suspende de 1º de janeiro a 28 de fevereiro de 2027
/// a aplicação dos Anexos XVIII a XXIII da LC 214/2025 e mantém "o enquadramento das receitas nos Anexos I
/// a V" e "a repartição dos tributos" de 31/12/2026. Janeiro e fevereiro de 2027 usam a tabela de 2026.
pub const TABELA_2027_DESDE: &str = "2027-03";
/// Último mês em que a 6ª faixa tem 0,1 ponto a menos (Res. CGSN 196/2026: 2027 e 2028).
const SEXTA_FAIXA_MENOR_ATE: &str = "2028-12";

/// A competência (AAAA-MM) é de 03/2027 a 12/2028, quando a 6ª faixa tem a nominal 0,1 ponto menor.
pub fn sexta_faixa_menor(competencia: &str) -> bool {
    (TABELA_2027_DESDE..=SEXTA_FAIXA_MENOR_ATE).contains(&competencia)
}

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

/// Colunas da partilha de 2027 e 2028, na ordem de [`reparticao_2027`]: CBS e IBS no lugar de Cofins e
/// PIS/Pasep.
pub const TRIBUTOS_2027: [&str; 8] = ["IRPJ", "CSLL", "CBS", "IBS", "CPP", "IPI", "ICMS", "ISS"];
pub const CBS: usize = 2;
pub const IBS: usize = 3;

/// Repartição do DAS de 2027 e 2028, em centésimos de ponto percentual, na ordem de [`TRIBUTOS_2027`]:
/// Res. CGSN 140/2018, Anexos I a V, "Para os anos-calendário 2027 e 2028", na redação da Res. CGSN
/// 196/2026 (o Anexo V na da Res. CGSN 199/2026, com os mesmos números), lidos célula por célula no
/// Diário Oficial em 31/12/2026; iguais aos Anexos XVIII a XXII da LC 214/2025 (o XX com a correção da
/// LC 227/2026: CBS de 16,41% na 3ª e na 4ª faixa). "-" na tabela é 0: na 6ª faixa o ICMS, o ISS e o IBS
/// não entram (a nota manda calcular os dois impostos pela 5ª faixa quando ainda são devidos no DAS).
/// Ainda não é usada na divisão por tributo do DAS (ver [`AVISO_TABELA_2026`]): só na fatia de CBS + IBS
/// da simulação da reforma.
const REPARTICAO_2027: [Reparticao; 5] = [
    // Anexo I: IRPJ, CSLL, CBS, IBS, CPP, -, ICMS, -
    [
        [550, 350, 1533, 17, 4150, 0, 3400, 0],
        [550, 350, 1533, 17, 4150, 0, 3400, 0],
        [550, 350, 1533, 17, 4200, 0, 3350, 0],
        [550, 350, 1533, 17, 4200, 0, 3350, 0],
        [550, 350, 1533, 17, 4200, 0, 3350, 0],
        [1358, 1006, 3402, 0, 4234, 0, 0, 0],
    ],
    // Anexo II: IRPJ, CSLL, CBS, IBS, CPP, IPI, ICMS, -
    [
        [550, 350, 1385, 15, 3750, 750, 3200, 0],
        [550, 350, 1385, 15, 3750, 750, 3200, 0],
        [550, 350, 1385, 15, 3750, 750, 3200, 0],
        [550, 350, 1385, 15, 3750, 750, 3200, 0],
        [550, 350, 1385, 15, 3750, 750, 3200, 0],
        [853, 753, 2522, 0, 2359, 3513, 0, 0],
    ],
    // Anexo III: IRPJ, CSLL, CBS, IBS, CPP, -, -, ISS
    [
        [400, 350, 1543, 17, 4340, 0, 0, 3350],
        [400, 350, 1691, 19, 4340, 0, 0, 3200],
        [400, 350, 1641, 19, 4340, 0, 0, 3250],
        [400, 350, 1641, 19, 4340, 0, 0, 3250],
        [400, 350, 1543, 17, 4340, 0, 0, 3350],
        [3509, 1504, 1929, 0, 3058, 0, 0, 0],
    ],
    // Anexo IV: IRPJ, CSLL, CBS, IBS, -, -, -, ISS (a CPP fica fora do DAS)
    [
        [1880, 1520, 2126, 24, 0, 0, 0, 4450],
        [1980, 1520, 2473, 27, 0, 0, 0, 4000],
        [2080, 1520, 2374, 26, 0, 0, 0, 4000],
        [1780, 1920, 2275, 25, 0, 0, 0, 4000],
        [1880, 1920, 2176, 24, 0, 0, 0, 4000],
        [5371, 2159, 2470, 0, 0, 0, 0, 0],
    ],
    // Anexo V: IRPJ, CSLL, CBS, IBS, CPP, -, -, ISS
    [
        [2500, 1500, 1696, 19, 2885, 0, 0, 1400],
        [2300, 1500, 1696, 19, 2785, 0, 0, 1700],
        [2400, 1500, 1795, 20, 2385, 0, 0, 1900],
        [2100, 1500, 1894, 21, 2385, 0, 0, 2100],
        [2300, 1250, 1696, 19, 2385, 0, 0, 2350],
        [3510, 1554, 1978, 0, 2958, 0, 0, 0],
    ],
];

/// Repartição de 2027 e 2028 (centésimos de ponto, na ordem de [`TRIBUTOS_2027`]).
pub fn reparticao_2027(anexo: &str, faixa: usize) -> Option<[u32; 8]> {
    let i = ["I", "II", "III", "IV", "V"].iter().position(|a| *a == anexo)?;
    REPARTICAO_2027[i].get(faixa.checked_sub(1)?).copied()
}

/// Repartição de hoje (LC 123/2006) em centésimos de ponto, na ordem de [`TRIBUTOS`].
pub fn reparticao_centesimos(anexo: &str, faixa: usize) -> Option<[u32; 8]> {
    tabela_reparticao(anexo)?.get(faixa.checked_sub(1)?).copied()
}

/// Fatia de cada tributo no DAS (frações na ordem de [`TRIBUTOS`]), como está na tabela.
pub fn reparticao(anexo: &str, faixa: usize) -> Option<[f64; 8]> {
    Some(tabela_reparticao(anexo)?.get(faixa.checked_sub(1)?)?.map(|v| v as f64 / 10_000.0))
}

fn tabela_reparticao(anexo: &str) -> Option<&'static Reparticao> {
    Some(match anexo {
        "I" => &REPARTICAO_I,
        "II" => &REPARTICAO_II,
        "III" => &REPARTICAO_III,
        "IV" => &REPARTICAO_IV,
        "V" => &REPARTICAO_V,
        _ => return None,
    })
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

/// Valor em centavos como fração exata: a média × 12 do início de atividade nem sempre é inteira.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fracao {
    pub num: i128,
    pub den: i128,
}

impl Fracao {
    pub fn inteira(centavos: i64) -> Fracao {
        Fracao { num: centavos as i128, den: 1 }
    }
    /// De um valor em reais (digitado ou já arredondado ao centavo).
    pub fn de_reais(v: f64) -> Fracao {
        Fracao::inteira((v * 100.0).round() as i64)
    }
    /// Em reais, arredondada ao centavo, para mostrar.
    pub fn reais(self) -> f64 {
        dividir(self.num, self.den) as f64 / 100.0
    }
}

/// Divisão arredondada: metade para cima. Só para valores que não são negativos.
fn dividir(num: i128, den: i128) -> i64 {
    ((2 * num + den) / (2 * den)) as i64
}

/// Alíquota efetiva em fração exata, com a faixa que a formou.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aliquota {
    pub faixa: usize,
    pub nominal: f64,
    pub parcela: f64,
    num: i128,
    den: i128,
}

impl Aliquota {
    /// `rbt12` em centavos. `None` se o anexo não existe ou se passa do limite do Simples.
    pub fn nova(anexo: &str, rbt12: Fracao) -> Option<Aliquota> {
        Self::com_corte(anexo, rbt12, false, false)
    }

    /// A alíquota da tabela que vale na competência (AAAA-MM). Em 2027 e 2028 a 6ª faixa dos cinco
    /// anexos tem a nominal 0,1 ponto menor, com a mesma parcela a deduzir (Res. CGSN 140/2018,
    /// Anexos I a V, na redação da Res. CGSN 196/2026, "Vigência: 1º/1/2027 a 31/12/2028").
    pub fn na_competencia(anexo: &str, rbt12: Fracao, competencia: &str) -> Option<Aliquota> {
        Self::com_corte(anexo, rbt12, sexta_faixa_menor(competencia), false)
    }

    /// A última faixa do anexo, com o RBT12 que for: para o RBT12 acima de R$ 4,8 milhões com a receita
    /// do ano em curso dentro do limite (Res. CGSN 140/2018, art. 22, § 5º, como lido em 29/12/2026).
    pub fn ultima_faixa(anexo: &str, rbt12: Fracao, competencia: &str) -> Option<Aliquota> {
        Self::com_corte(anexo, rbt12, sexta_faixa_menor(competencia), true)
    }

    fn com_corte(anexo: &str, rbt12: Fracao, sexta_menor: bool, ultima: bool) -> Option<Aliquota> {
        let t = tabela(anexo)?;
        let i = if ultima { t.len() - 1 } else { t.iter().position(|(lim, ..)| rbt12.num <= (lim * 100.0).round() as i128 * rbt12.den)? };
        let (_, mut nominal, parcela) = t[i];
        if sexta_menor && i == 5 {
            nominal = ((nominal * 1000.0).round() - 1.0) / 1000.0;
        }
        // nominal em milésimos e parcela em centavos: as tabelas não têm mais casas que isso
        let (nom, parc) = ((nominal * 1000.0).round() as i128, (parcela * 100.0).round() as i128);
        // na primeira faixa a efetiva é a nominal (inclusive com RBT12 = 0)
        let (num, den) = if rbt12.num <= 0 { (nom, 1000) } else { (rbt12.num * nom - parc * 1000 * rbt12.den, 1000 * rbt12.num) };
        Some(Aliquota { faixa: i + 1, nominal, parcela, num, den })
    }

    /// Para mostrar e para pesos: nunca para o imposto.
    pub fn valor(&self) -> f64 {
        self.num as f64 / self.den as f64
    }

    /// Imposto sobre a base, arredondado só aqui.
    pub fn sobre(&self, base_centavos: i64) -> i64 {
        dividir(base_centavos.max(0) as i128 * self.num, self.den)
    }

    /// A parte de um tributo (índice de [`TRIBUTOS`]) no imposto sobre a base, com o teto de 5% do
    /// ISS (a sobra vai, em proporção, para os outros tributos). Cada tributo é arredondado sozinho.
    pub fn tributo_sobre(&self, anexo: &str, tributo: usize, base_centavos: i64) -> Option<i64> {
        let pesos = tabela_reparticao(anexo)?.get(self.faixa - 1)?;
        Some(if tributo == ISS && self.iss_no_teto(pesos[ISS]) { dividir(base_centavos.max(0) as i128, 20) } else { self.parte_sobre(pesos[tributo], pesos[ISS], base_centavos) })
    }

    /// A fatia do ISS (centésimos de ponto) passaria de 5% da receita: o ISS para em 5% e a sobra vai,
    /// em proporção, para os outros tributos (LC 123/2006, art. 18, § 1º-B, I; notas dos Anexos III e IV).
    pub fn iss_no_teto(&self, iss: u32) -> bool {
        // iss/10.000 × a/b > 5/100
        20 * iss as i128 * self.num > 10_000 * self.den
    }

    /// A parte de um peso da partilha (centésimos de ponto; não o ISS) no imposto sobre a base, com o
    /// teto do ISS da mesma faixa (`iss`, também em centésimos). Arredondada só aqui.
    pub fn parte_sobre(&self, peso: u32, iss: u32, base_centavos: i64) -> i64 {
        let (peso, base) = (peso as i128, base_centavos.max(0) as i128);
        let (a, b) = (self.num, self.den);
        if self.iss_no_teto(iss) {
            dividir(base * peso * (20 * a - b), (10_000 - iss as i128) * 20 * b)
        } else {
            dividir(base * peso * a, 10_000 * b)
        }
    }
}

/// Alíquota efetiva pela tabela, para mostrar: (faixa 1..6, nominal, parcela, efetiva com 6 casas).
/// None acima do limite do Simples. O imposto sai de [`Aliquota::sobre`].
pub fn aliquota_efetiva(anexo: &str, rbt12: f64) -> Option<(usize, f64, f64, f64)> {
    let a = Aliquota::nova(anexo, Fracao::de_reais(rbt12))?;
    Some((a.faixa, a.nominal, a.parcela, arred(a.valor(), 6)))
}

/// Fator R cortado em casas decimais, sem arredondar: `casas` = 100 para duas, 10.000 para quatro.
fn cortar(folha: i128, receita: i128, casas: i128) -> i64 {
    (folha * casas / receita).min(i64::MAX as i128) as i64
}

/// Menor folha, em centavos, com que o fator R chega a 28% da receita. Sempre para cima: um
/// centavo a menos já fica em 27,99%.
pub fn folha_minima_c(receita_centavos: i64) -> i64 {
    let n = receita_centavos.max(0) as i128 * FATOR_R_MINIMO_CENTESIMOS as i128;
    ((n + 99) / 100) as i64
}

/// Categorias de despesa que contam como folha no fator R (salários, pró-labore, encargos
/// sociais, férias, 13º, FGTS, INSS patronal). Juros e multa nunca são folha, e "encargos" só
/// conta sozinho ou quando o nome diz que é de pessoal ("Encargos financeiros" não é). Provisão
/// (de férias, de 13º) também não: o fator R soma o que foi pago (regra L7, a confirmar).
pub fn e_folha(nome_categoria: &str) -> bool {
    let n = format!(" {} ", normalizar_texto(nome_categoria));
    let tem = |chaves: &[&str]| chaves.iter().any(|k| n.contains(k));
    if tem(&[" juros", " multa", " provis"]) {
        return false;
    }
    if tem(&[" salari", " folha", " pro labore", " prolabore", " fgts", " inss", " ferias", " 13 ", " decimo terceiro", " ordenado"]) {
        return true;
    }
    n == " encargos " || (n.contains(" encargos ") && tem(&[" socia", " trabalhista", " previdencia", " patrona", " pessoal", " funcionario"]))
}

/// "Venda cancelada", "Cancelamento de vendas": a venda que não valeu. Não é o que se paga por causa
/// dela (multa, taxa, comissão, frete), nem cancelamento de assinatura ou contrato, nem venda de bem.
pub fn e_venda_cancelada(nome_categoria: &str) -> bool {
    let n = format!(" {} ", normalizar_texto(nome_categoria));
    let tem = |chaves: &[&str]| chaves.iter().any(|k| n.contains(k));
    tem(&[" venda ", " vendas "])
        && tem(&[" cancelad", " cancelament"])
        && !tem(&[
            " compra", " fornecedor", " multa", " taxa", " tarifa", " juros", " comiss", " frete", " assinatura", " contrato", " plano", " sistema", " software",
            " ponto de venda", " pos venda", " ativo", " imobilizado", " seguro", " custo", " honorario", " indenizac",
        ])
}

/// Despesa numa conta que é o nome da venda ("Vendas", "Vendas de mercadorias", "Receita de vendas"):
/// a devolução lançada em Vendas. Vai para as deduções da DRE como a venda cancelada; o DAS ainda não
/// a abate (pergunta do item 44). Não é o que se paga por causa da venda (imposto, comissão, frete,
/// taxa) nem venda de bem.
pub fn e_venda_estornada(nome_categoria: &str) -> bool {
    let n = format!(" {} ", normalizar_texto(nome_categoria));
    let tem = |chaves: &[&str]| chaves.iter().any(|k| n.contains(k));
    [" venda ", " vendas ", " receita de venda ", " receita de vendas ", " receitas de vendas "].iter().any(|p| n.starts_with(p))
        && !tem(&[
            " compra", " fornecedor", " multa", " taxa", " tarifa", " juros", " comiss", " frete", " assinatura", " contrato", " plano", " sistema", " software",
            " ponto de venda", " pos venda", " ativo", " imobilizado", " seguro", " custo", " honorario", " indenizac", " imposto", " tribut", " icms", " iss ",
            " issqn", " pis", " cofins", " ipi", " simples", " das ", " despesa", " marketing", " publicidade", " propaganda", " brinde", " embalage", " desconto",
        ])
}

/// A categoria é devolução (ou cancelamento) de venda? Ela abate a receita bruta. Devolução de
/// compra não. Quem chama já escolheu as despesas do grupo "deduções".
pub fn e_devolucao_de_venda(nome_categoria: &str) -> bool {
    let n = format!(" {} ", normalizar_texto(nome_categoria));
    let tem = |chaves: &[&str]| chaves.iter().any(|k| n.contains(k));
    (tem(&[" devoluc"]) && !tem(&[" compra", " fornecedor"])) || e_venda_cancelada(nome_categoria)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FatorR {
    pub folha_12m: f64,
    /// Folha ÷ receita com quatro casas, cortadas sem arredondar: 0,2799 = 27,99%.
    pub razao: f64,
    /// A razão cortada em duas casas, em centésimos: é ela que decide o anexo (28 ou mais = III).
    #[serde(default)]
    pub centesimos: i64,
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
    /// Meses usados no RBT12: de 1 a 11 = início de atividade, média × 12; 12 = a soma, mesmo com
    /// mês vazio em empresa antiga; 0 = ainda não há receita na janela.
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
    /// Saldo de devolução de meses anteriores que passou das vendas e abate este mês (Res. CGSN
    /// 140/2018, art. 17, II). Receita do mês = vendas − devoluções − este saldo, nunca abaixo de zero.
    #[serde(default)]
    pub saldo_devolucao_anterior: f64,
    pub das_estimado: f64,
    pub fator_r: Option<FatorR>,
    /// A conta inteira, em português, com os números.
    pub passos: Vec<String>,
    pub avisos: Vec<String>,
    /// Regras de `docs/regras` que mudam só para alguns casos e alcançam este resultado (ver
    /// `regras::POR_RESULTADO`). 19: 6ª faixa em 2027 e 2028 ou indústria (Anexo II) de 2027 em
    /// diante; 44: devolução de venda no mês ou nos 12 meses do RBT12. A tela põe o selo de regra vencida dessas regras só quando o número está aqui.
    #[serde(default)]
    pub regras_afetadas: Vec<u16>,
    /// O RBT12 sem arredondar, para as contas que partem desta. Não vai para fora do motor.
    #[serde(skip)]
    pub(crate) rbt12_exato: Option<Fracao>,
}

impl EstimativaDas {
    /// O RBT12 em centavos, sem arredondar a média × 12.
    pub fn rbt12_em_centavos(&self) -> Fracao {
        self.rbt12_exato.unwrap_or_else(|| Fracao::de_reais(self.rbt12))
    }

    /// Alíquota de um anexo com o RBT12 desta estimativa.
    /// Acima de R$ 4,8 milhões só há estimativa quando o ano em curso está dentro do limite, e aí
    /// vale a última faixa.
    pub fn aliquota(&self, anexo: &str) -> Option<Aliquota> {
        let rbt12 = self.rbt12_em_centavos();
        Aliquota::na_competencia(anexo, rbt12, &self.competencia).or_else(|| Aliquota::ultima_faixa(anexo, rbt12, &self.competencia))
    }

    /// A alíquota efetiva aplicada, com todas as casas (a do campo tem 6, para mostrar).
    pub fn aliquota_cheia(&self) -> f64 {
        self.aliquota(&self.anexo_aplicado).map_or(self.aliquota_efetiva, |a| a.valor())
    }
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

/// Os 12 meses do RBT12 e da folha: (primeiro, último). Até 12/2026, os 12 anteriores à
/// competência. De 01/2027 em diante, os 12 anteriores ao mês anterior (Res. CGSN 190/2026):
/// janeiro de 2027 usa de dezembro de 2025 a novembro de 2026.
pub fn janela_12m(competencia: &str) -> Option<(String, String)> {
    janela_12m_regra(competencia, competencia >= JANELA_NOVA_DESDE)
}

/// [`janela_12m`] com a regra escolhida: `nova` = a de 2027 (para no mês anterior), senão a antiga.
/// A antiga em 2027 serve para mostrar quanto a mudança pesa (tela "Quem é afetado").
pub fn janela_12m_regra(competencia: &str, nova: bool) -> Option<(String, String)> {
    let atraso = i32::from(nova);
    Some((somar_meses(competencia, -12 - atraso)?, somar_meses(competencia, -1 - atraso)?))
}

/// Folha para o fator R. Só existe se a atividade está sujeita a ele.
#[derive(Debug, Clone, Default)]
pub struct FolhaDas {
    /// Folha dos 12 meses de [`janela_12m`], em centavos.
    pub janela_c: i64,
    /// Folha do próprio mês, usada no primeiro mês de atividade.
    pub mes_c: i64,
    pub categorias: Vec<String>,
    /// O usuário digitou a folha de 12 meses.
    pub informada: bool,
}

impl FolhaDas {
    pub fn informada(folha_12m: f64) -> FolhaDas {
        FolhaDas { janela_c: (folha_12m.max(0.0) * 100.0).round() as i64, informada: true, ..Default::default() }
    }

    /// Soma as despesas de folha (mês, categoria, centavos) da janela e do próprio mês. As
    /// categorias são as da janela ou, sem folha nela, as do mês.
    pub fn somar<'a>(competencia: &str, despesas: impl IntoIterator<Item = (&'a str, &'a str, i64)>) -> FolhaDas {
        Self::somar_regra(competencia, competencia >= JANELA_NOVA_DESDE, despesas)
    }

    /// [`FolhaDas::somar`] com a janela da regra escolhida (ver [`janela_12m_regra`]).
    pub fn somar_regra<'a>(competencia: &str, nova: bool, despesas: impl IntoIterator<Item = (&'a str, &'a str, i64)>) -> FolhaDas {
        let (de, ate) = janela_12m_regra(competencia, nova).unwrap_or_default();
        let (mut janela, mut mes) = (BTreeMap::<&str, i64>::new(), BTreeMap::<&str, i64>::new());
        for (m, categoria, c) in despesas.into_iter().filter(|(_, n, _)| e_folha(n)) {
            if m >= de.as_str() && m <= ate.as_str() {
                *janela.entry(categoria).or_default() += c;
            } else if m == competencia {
                *mes.entry(categoria).or_default() += c;
            }
        }
        let (janela_c, mes_c) = (janela.values().sum(), mes.values().sum());
        let categorias = if janela.is_empty() { mes } else { janela }.into_keys().map(str::to_string).collect();
        FolhaDas { janela_c, mes_c, categorias, informada: false }
    }
}

/// O que o cálculo do DAS precisa, já lido da base (servidor) ou do livro (navegador).
#[derive(Debug, Clone)]
pub struct InsumosDas<'a> {
    pub competencia: &'a str,
    pub anexo: Option<&'a str>,
    pub regime: Option<&'a str>,
    /// Receita bruta (grupo receita_bruta) dos meses COM receita na janela, em centavos.
    pub receitas_12m_c: &'a [(String, i64)],
    pub receita_mes_c: i64,
    /// Devoluções de venda (positivas) na janela e no mês, em centavos.
    pub devolucoes_12m_c: &'a [(String, i64)],
    pub devolucao_mes_c: i64,
    /// Meses antes da competência, em ordem: (mês, vendas, devoluções) em centavos. Dão o saldo de
    /// devolução que passou da venda (Res. CGSN 140/2018, art. 17, II), a receita do ano em curso
    /// (última faixa com RBT12 acima de R$ 4,8 milhões) e o aviso da devolução de 2027 sobre venda de
    /// 2026 (art. 144-C, § 2º). Vazio: a conta não vê nada disso.
    pub meses_anteriores_c: &'a [(String, i64, i64)],
    /// O primeiro mês com receita bruta em toda a base: se já havia receita no começo da janela, a
    /// empresa não está em início de atividade e o RBT12 é a soma, mesmo com meses vazios.
    pub primeira_receita: Option<&'a str>,
    /// Data de abertura da empresa no cadastro (AAAA-MM-DD). Com ela, o 1º ano de atividade usa a
    /// média de todos os meses desde a abertura, com ou sem venda (LC 123, art. 18, §§ 1º-2º).
    pub abertura: Option<&'a str>,
    pub folha: Option<FolhaDas>,
}

/// Meses de `de` a `ate`, contando os dois (AAAA-MM).
fn meses_de_a(de: &str, ate: &str) -> i64 {
    match (crate::util::parse_competencia(de), crate::util::parse_competencia(ate)) {
        (Some((a1, m1)), Some((a2, m2))) => (a2 as i64 - a1 as i64) * 12 + m2 as i64 - m1 as i64 + 1,
        _ => 0,
    }
}

/// AAAA-MM-DD → DD/MM/AAAA; AAAA-MM → MM/AAAA.
fn data_br(d: &str) -> String {
    match d.get(8..10) {
        Some(dia) => format!("{dia}/{}", mes_br(&d[..7])),
        None => mes_br(d),
    }
}

/// Como o RBT12 foi montado.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Base {
    /// Soma dos 12 meses.
    Soma,
    /// Início de atividade: média dos meses com receita × 12.
    Media(i64),
    /// Primeiro mês, até 12/2026: a receita do próprio mês × 12.
    ProprioMes,
    /// Primeiro e segundo mês, de 01/2027 em diante: 1ª faixa e fator R de 28%.
    PrimeirosMeses,
}

/// O fator R: (folha, receita) quando há divisão a fazer, ou o valor que a regra fixa.
fn fator_r(base: Base, f: &FolhaDas, receita12_c: i64, receita_mes_c: i64, rbt12: Fracao) -> (FatorR, String) {
    let real = |c: i64| brl(c as f64 / 100.0);
    let fixo = |centesimos: i64, folha_c: i64, porque: &str| {
        let f = FatorR { folha_12m: folha_c as f64 / 100.0, razao: centesimos as f64 / 100.0, centesimos, categorias_folha: f.categorias.clone(), informada: f.informada };
        (f, format!("Fator R = {centesimos}%: {porque}"))
    };
    if base == Base::PrimeirosMeses {
        return fixo(FATOR_R_MINIMO_CENTESIMOS, f.janela_c, "no primeiro e no segundo mês de atividade a regra de 2027 fixa esse valor");
    }
    // a folha somada e a receita são dos mesmos meses: a média × 12 vale para as duas e não muda a
    // razão. A folha digitada já é de 12 meses e se compara com o RBT12
    let proprio_mes = base == Base::ProprioMes && !f.informada && f.janela_c == 0;
    let (folha, receita) = if f.informada {
        (f.janela_c as i128 * rbt12.den, rbt12.num)
    } else if proprio_mes {
        (f.mes_c as i128, receita_mes_c as i128)
    } else if base == Base::ProprioMes {
        // já havia folha, mas ainda não havia receita
        (f.janela_c as i128, 0)
    } else {
        (f.janela_c as i128, receita12_c as i128)
    };
    let folha_12m_c = match base {
        Base::Media(m) if !f.informada => dividir(f.janela_c as i128 * 12, m as i128),
        _ if proprio_mes => f.mes_c * 12,
        _ => f.janela_c,
    };
    // Res. CGSN 140/2018, art. 26: sem folha, 0,01; com folha e sem receita, 0,28
    if folha <= 0 {
        return fixo(1, 0, "sem folha, a regra manda usar 0,01");
    }
    if receita <= 0 {
        return fixo(FATOR_R_MINIMO_CENTESIMOS, folha_12m_c, &format!("há folha ({}) e não há receita antes deste mês, e para isso a regra manda usar 0,28", real(folha_12m_c)));
    }
    let (razao, centesimos) = (cortar(folha, receita, 10_000) as f64 / 10_000.0, cortar(folha, receita, 100));
    let conta = if proprio_mes {
        format!("folha ÷ receita do próprio mês = {} ÷ {}", real(f.mes_c), real(receita_mes_c))
    } else {
        format!("folha de 12 meses ÷ RBT12 = {} ÷ {}", real(folha_12m_c), brl(rbt12.reais()))
    };
    let texto = format!("Fator R = {conta} = {}. A regra corta em duas casas, sem arredondar: {centesimos}%", pct(razao, 2));
    (FatorR { folha_12m: folha_12m_c as f64 / 100.0, razao, centesimos, categorias_folha: f.categorias.clone(), informada: f.informada }, texto)
}

/// Saldo de devolução que passou das vendas nos meses antes da competência e ainda não foi abatido
/// (Res. CGSN 140/2018, art. 17, II): (centavos, meses em que a devolução passou da venda).
fn saldo_de_devolucao(meses: &[(String, i64, i64)], competencia: &str) -> (i64, Vec<String>) {
    let mut ordem: Vec<&(String, i64, i64)> = meses.iter().filter(|(m, ..)| m.as_str() < competencia).collect();
    ordem.sort_by(|a, b| a.0.cmp(&b.0));
    let (mut saldo, mut origem) = (0i64, Vec::new());
    for (m, v, d) in ordem {
        let sobra = d + saldo - v;
        if sobra > 0 {
            if d > v {
                origem.push(m.clone());
            }
            saldo = sobra;
        } else {
            saldo = 0;
            origem.clear();
        }
    }
    (saldo, origem)
}

/// Receita do ano da competência até ela (vendas − devoluções), em centavos. `None` quando a conta não
/// recebeu os meses anteriores e a competência não é janeiro.
fn receita_do_ano(i: &InsumosDas, competencia: &str) -> Option<i64> {
    let ano = competencia.get(..4)?;
    let janeiro = competencia.get(5..7) == Some("01");
    if i.meses_anteriores_c.is_empty() && !janeiro {
        return None;
    }
    let antes: i64 = i.meses_anteriores_c.iter().filter(|(m, ..)| m.starts_with(ano) && m.as_str() < competencia).map(|(_, v, d)| v - d).sum();
    Some(antes + i.receita_mes_c - i.devolucao_mes_c)
}

/// Estima o DAS do mês, passo a passo.
pub fn calcular(i: &InsumosDas) -> Result<EstimativaDas, String> {
    calcular_regra(i, i.competencia >= JANELA_NOVA_DESDE)
}

/// O DAS com a regra dos 12 meses escolhida: `janela_nova` = Res. CGSN 190/2026 (de 01/2027 em
/// diante), senão a de até 12/2026. Os 12 meses dos insumos têm de ser os da mesma regra.
pub fn calcular_regra(i: &InsumosDas, janela_nova: bool) -> Result<EstimativaDas, String> {
    let competencia = i.competencia;
    let Some(anexo) = i.anexo else {
        return Err("informe o anexo do Simples Nacional da empresa (I a V) nos dados tributários do cliente".into());
    };
    let mut avisos = vec!["Estimativa para planejamento: confira o valor oficial no PGDAS-D.".to_string()];
    if i.regime.is_some_and(|r| r != "simples_nacional") {
        avisos.push(format!("O regime cadastrado é \"{}\", não Simples Nacional.", i.regime.unwrap_or_default()));
    }
    let Some((ini12, fim12)) = janela_12m_regra(competencia, janela_nova) else {
        return Err("competência inválida; use AAAA-MM".into());
    };
    let regra_2027 = janela_nova;
    // as tabelas e a indústria seguem o ano, qualquer que seja a regra dos 12 meses
    let ano_2027 = competencia >= JANELA_NOVA_DESDE;
    let real = |c: i64| brl(c as f64 / 100.0);
    let mut passos = Vec::new();
    let meses = i.receitas_12m_c;
    // a devolução abate a receita no mês em que acontece e, se passa da venda, o saldo abate os
    // meses seguintes (Res. CGSN 140/2018, art. 17, II)
    let (saldo_ant_c, origem_saldo) = saldo_de_devolucao(i.meses_anteriores_c, competencia);
    let receita_mes_c = (i.receita_mes_c - i.devolucao_mes_c - saldo_ant_c).max(0);
    let sobra_c = (i.devolucao_mes_c + saldo_ant_c - i.receita_mes_c).max(0);
    if sobra_c > 0 {
        avisos.push(format!(
            "As devoluções{} ({}) passaram das vendas do mês ({}): a sobra de {} abate os meses seguintes (Res. CGSN 140/2018, art. 17, II).",
            if saldo_ant_c > 0 { " do mês e o saldo de meses anteriores" } else { " do mês" },
            real(i.devolucao_mes_c + saldo_ant_c),
            real(i.receita_mes_c),
            real(sobra_c)
        ));
    }
    // devolução em 2027 de venda de 2026: o lançamento não diz de qual venda é, e a regra manda ajustar
    // o período da venda (art. 144-C, § 2º). A conta não muda: só aponta para o contador decidir.
    if competencia.starts_with("2027") && i.devolucao_mes_c > 0 && i.meses_anteriores_c.iter().any(|(m, v, _)| m.starts_with("2026") && *v > 0) {
        avisos.push(format!(
            "Olhe aqui: devolução de venda de {} em {}, e a empresa vendeu em 2026. Se ela desfaz venda de 2026, a Res. CGSN 140/2018, art. 144-C, § 2º (redação da Res. CGSN 196/2026), manda ajustar o período da venda, e não este mês. O lançamento não diz de qual venda é: a conta abateu neste mês, como foi lançado. Decida e, se for de 2026, retifique o PGDAS-D do mês da venda.",
            real(i.devolucao_mes_c),
            mes_br(competencia)
        ));
    }
    if regra_2027 {
        let pulado = somar_meses(competencia, -1).unwrap_or_default();
        passos.push(format!("De 2027 em diante, os 12 meses param um mês antes: vão de {} a {}, e {} fica de fora.", mes_br(&ini12), mes_br(&fim12), mes_br(&pulado)));
        avisos.push("Regra nova de 2027 (Resolução CGSN 190/2026, arts. 21 e 22 da Res. 140, conferida no Diário Oficial): confira os 12 meses no PGDAS-D.".into());
    } else if ano_2027 {
        passos.push(format!("Conta sem a regra de 2027, como até 12/2026: os 12 meses vão de {} a {}.", mes_br(&ini12), mes_br(&fim12)));
    }
    if ano_2027 {
        avisos.push(AVISO_TABELA_2026.into());
    }
    let vendas12_c: i64 = meses.iter().map(|(_, c)| c).sum();
    let devolvido12_c: i64 = i.devolucoes_12m_c.iter().map(|(_, c)| c).sum();
    let soma12_c = (vendas12_c - devolvido12_c).max(0);
    if devolvido12_c > 0 {
        passos.push(format!("Receita dos 12 meses anteriores: vendas de {} − devoluções de {} = {}.", real(vendas12_c), real(devolvido12_c), real(soma12_c)));
    }
    let com_receita = meses.len() as i64;
    // receita no primeiro mês da janela, ou antes, prova que a empresa já existia nos 12 meses
    let ja_existia = i.primeira_receita.is_some_and(|m| m <= ini12.as_str());
    // a data de abertura do cadastro: o mês dela, se é válida e não passa da competência
    let abertura = i.abertura.filter(|d| d.get(..7).is_some_and(|m| crate::util::parse_competencia(m).is_some()));
    let abertura = match abertura {
        Some(d) if &d[..7] > competencia => {
            avisos.push(format!("A data de abertura do cadastro ({}) é depois de {}: a conta não a usou. Confira a data.", data_br(d), mes_br(competencia)));
            None
        }
        a => a,
    };
    // venda antes da abertura: a data está errada ou a empresa já existia; a conta parte da venda
    let inicio = abertura.map(|d| match i.primeira_receita {
        Some(p) if p < &d[..7] => {
            avisos.push(format!("Há receita em {}, antes da data de abertura ({}): a conta conta os meses desde {}. Confira a data no cadastro.", mes_br(p), data_br(d), mes_br(p)));
            p
        }
        _ => &d[..7],
    });
    let base = match inicio {
        // aberta antes dos 12 meses: já passou do 1º ano, e os meses sem venda entram como zero
        Some(m) if m <= ini12.as_str() => Base::Soma,
        Some(m) if m > fim12.as_str() => {
            if regra_2027 {
                Base::PrimeirosMeses
            } else {
                Base::ProprioMes
            }
        }
        Some(m) => Base::Media(meses_de_a(m, &fim12)),
        None => match com_receita {
            12.. => Base::Soma,
            _ if ja_existia => Base::Soma,
            0 if regra_2027 => Base::PrimeirosMeses,
            0 => Base::ProprioMes,
            n => Base::Media(n),
        },
    };
    if let Some(d) = abertura {
        passos.push(format!("Data de abertura usada: {} (cadastro do cliente).", data_br(d)));
    } else if base != Base::Soma {
        avisos.push("Sem data de abertura no cadastro: informe a data de abertura para conferir o RBT12.".into());
    }
    // início de atividade (LC 123, art. 18, §§ 1º-2º): média dos meses × 12
    let rbt12 = match base {
        Base::Soma => Fracao::inteira(soma12_c),
        Base::Media(n) => Fracao { num: soma12_c as i128 * 12, den: n as i128 },
        Base::ProprioMes => Fracao::inteira(receita_mes_c * 12),
        Base::PrimeirosMeses => Fracao::inteira(0),
    };
    let rbt12_reais = rbt12.reais();
    match base {
        Base::Soma if inicio.is_some() => {
            let m = inicio.unwrap_or_default();
            passos.push(format!("A empresa abriu em {}, antes de {}: já passou do 1º ano de atividade, e o RBT12 é a soma dos 12 meses.", mes_br(m), mes_br(&ini12)));
            if com_receita < 12 {
                avisos.push("Os meses sem receita entraram como zero. Se faltam lançamentos neles, a receita e a alíquota estão a menos.".into());
            }
            passos.push(format!("RBT12 (receita bruta de {} a {}) = {}.", mes_br(&ini12), mes_br(&fim12), brl(rbt12_reais)));
        }
        Base::Soma => {
            if com_receita < 12 {
                let desde = mes_br(i.primeira_receita.unwrap_or_default());
                passos.push(format!("Há receita em {com_receita} dos 12 meses, mas a empresa já vendia em {desde}: não é início de atividade, e o RBT12 é a soma dos 12 meses."));
                avisos.push("Os meses sem receita entraram como zero. Se faltam lançamentos neles, a receita e a alíquota estão a menos.".into());
            }
            passos.push(format!("RBT12 (receita bruta de {} a {}) = {}.", mes_br(&ini12), mes_br(&fim12), brl(rbt12_reais)));
        }
        Base::Media(n) if inicio.is_some() => {
            let m = inicio.unwrap_or_default();
            let sem_venda = n - com_receita;
            let vazios = if sem_venda > 0 { format!(", {sem_venda} deles sem venda, que entram como zero") } else { String::new() };
            passos.push(format!(
                "1º ano de atividade: {n} meses de {} a {}{vazios}. RBT12 proporcional = {} ÷ {n} × 12 = {} (LC 123, art. 18, § 2º).",
                mes_br(m),
                mes_br(&fim12),
                real(soma12_c),
                brl(rbt12_reais)
            ));
        }
        Base::Media(n) => {
            passos.push(format!("Há receita em só {n} dos 12 meses anteriores: RBT12 proporcional = {} ÷ {n} × 12 = {}.", real(soma12_c), brl(rbt12_reais)));
            avisos.push(format!(
                "A conta supõe início de atividade: média dos {n} meses com receita × 12. Se a empresa é antiga e só não vendeu nos outros meses, o RBT12 é a soma dos 12 meses ({}): confira no PGDAS-D.",
                real(soma12_c)
            ));
        }
        Base::ProprioMes if inicio.is_some() => {
            passos.push(format!("Primeiro mês de atividade: RBT12 = receita do mês {} × 12 = {} (LC 123, art. 18, § 1º).", real(receita_mes_c), brl(rbt12_reais)));
        }
        Base::PrimeirosMeses if inicio.is_some() => {
            passos.push(format!("A empresa abriu em {}: é o primeiro ou o segundo mês de atividade, que pela regra de 2027 usa a 1ª faixa do anexo.", mes_br(inicio.unwrap_or_default())));
        }
        Base::ProprioMes => {
            passos.push(format!("Primeiro mês com receita: RBT12 = {} × 12 = {}.", real(receita_mes_c), brl(rbt12_reais)));
            avisos.push("Primeiro mês de atividade: o RBT12 usa a receita do próprio mês × 12.".into());
        }
        Base::PrimeirosMeses => {
            passos.push(format!("Sem receita de {} a {}: a conta supõe o primeiro ou o segundo mês de atividade, que pela regra de 2027 usa a 1ª faixa do anexo.", mes_br(&ini12), mes_br(&fim12)));
            avisos.push("A conta supõe empresa no primeiro ou no segundo mês de atividade. Se ela é mais antiga, lance a receita dos meses anteriores.".into());
        }
    }
    // RBT12 acima do limite com o ano em curso dentro dele: última faixa (Res. CGSN 140/2018, art. 22,
    // § 5º). Sem os meses anteriores, o ano só é conhecido em janeiro.
    let acima = rbt12.num > (LIMITE_SIMPLES * 100.0) as i128 * rbt12.den;
    let ano_c = receita_do_ano(i, competencia);
    let ultima = acima && ano_c.is_some_and(|a| a <= (LIMITE_SIMPLES * 100.0) as i64);
    if ultima {
        passos.push(format!(
            "O RBT12 ({}) passa de {}, mas a receita de {} até {} ({}) está dentro do limite: a conta usa a última faixa do anexo (Res. CGSN 140/2018, art. 22, § 5º).",
            brl(rbt12_reais),
            brl(LIMITE_SIMPLES),
            &competencia[..4],
            mes_br(competencia),
            real(ano_c.unwrap_or_default())
        ));
        avisos.push("RBT12 acima de R$ 4,8 milhões com o ano dentro do limite: a conta usou a última faixa. Confira no PGDAS-D e acompanhe a receita do ano, que não pode passar do limite.".into());
    }
    if acima && !ultima {
        // não usar a palavra que as telas procuram para pedir os dados tributários
        return Err(format!(
            "A receita de 12 meses (RBT12) é de {} e passa do limite do Simples Nacional, de {}. Acima do limite a Ledvia não estima o DAS: a empresa pode ter de sair do Simples. Confira o enquadramento e a apuração no PGDAS-D.",
            brl(rbt12_reais),
            brl(LIMITE_SIMPLES)
        ));
    }
    if rbt12.num > 360_000_000 * rbt12.den {
        avisos.push("RBT12 acima do sublimite de R$ 3,6 milhões: ICMS e ISS passam a ser recolhidos fora do DAS (não tratado nesta estimativa).".into());
    }

    // fator R
    let mut aplicado = anexo.to_string();
    let mut fator = None;
    if let Some(f) = &i.folha {
        if let Base::Media(n) = base
            && !f.informada
            && f.janela_c > 0
        {
            passos.push(format!("Folha proporcional, como a receita: {} ÷ {n} × 12 = {}.", real(f.janela_c), real(dividir(f.janela_c as i128 * 12, n as i128))));
        }
        let (r, conta) = fator_r(base, f, soma12_c, receita_mes_c, rbt12);
        let chega = r.centesimos >= FATOR_R_MINIMO_CENTESIMOS;
        aplicado = if chega { "III".into() } else { "V".into() };
        passos.push(format!("{conta} → {} 28%, então a atividade é tributada no Anexo {aplicado}.", if chega { "igual ou acima de" } else { "abaixo de" }));
        if !f.informada && f.categorias.is_empty() {
            avisos.push("Nenhuma categoria de folha encontrada (salários, pró-labore, encargos): informe a folha de 12 meses para um fator R correto.".into());
        }
        fator = Some(r);
    }

    let aliquota = if ultima { Aliquota::ultima_faixa(&aplicado, rbt12, competencia) } else { Aliquota::na_competencia(&aplicado, rbt12, competencia) };
    let Some(aliquota) = aliquota else {
        return Err(format!("anexo inválido: {aplicado}"));
    };
    let Aliquota { faixa, nominal, parcela, .. } = aliquota;
    let efetiva = arred(aliquota.valor(), 6);
    let sexta_faixa_nova = faixa == 6 && sexta_faixa_menor(competencia);
    if sexta_faixa_nova {
        // 0,1 ponto a menos na nominal, com a mesma parcela, é 0,1% da receita do mês
        avisos.push(format!(
            "6ª faixa em {}: a alíquota nominal é 0,1 ponto menor de 03/2027 a 12/2028 (Resolução CGSN 196/2026; janeiro e fevereiro de 2027 seguem a tabela de 2026 pela Resolução CGSN 200/2026, ambas conferidas no Diário Oficial), e a conta já usa essa tabela: são cerca de {} a menos que pela tabela de 2026.",
            mes_br(competencia),
            real((receita_mes_c + 500) / 1000)
        ));
    }
    // indústria no Anexo I: as fontes discordam do ano (regra 19); a conta segue no Anexo II
    if ano_2027 && aplicado == "II" {
        avisos.push("Indústria (Anexo II) de 2027 em diante: as fontes discordam se ela passa para o Anexo I e desde quando (não conferido no texto oficial). A conta segue no Anexo II.".into());
    }
    // o que muda só para alguns casos: a 6ª faixa de 2027 e 2028 e a indústria (regra 19)
    // e a devolução, que abate o mês e o RBT12 (regra 44)
    let mut regras_afetadas = if ano_2027 && (sexta_faixa_nova || aplicado == "II") { vec![19] } else { Vec::new() };
    if i.devolucao_mes_c > 0 || devolvido12_c > 0 || saldo_ant_c > 0 {
        regras_afetadas.push(44);
    }
    passos.push(format!("Anexo {aplicado}, faixa {faixa}: alíquota nominal {} e parcela a deduzir {}.", pct(nominal, 2), brl(parcela)));
    if rbt12.num > 0 {
        passos.push(format!(
            "Alíquota efetiva = ({} × {} − {}) ÷ {} = {} (a conta usa todas as casas; aqui aparecem quatro).",
            brl(rbt12_reais),
            pct(nominal, 2),
            brl(parcela),
            brl(rbt12_reais),
            pct(efetiva, 4)
        ));
    }
    let receita_mes = receita_mes_c as f64 / 100.0;
    let das = aliquota.sobre(receita_mes_c) as f64 / 100.0;
    if saldo_ant_c > 0 {
        let meses: Vec<String> = origem_saldo.iter().map(|m| mes_br(m)).collect();
        passos.push(format!(
            "Saldo de devolução de meses anteriores: em {} as devoluções passaram das vendas, e o que ainda não foi abatido ({}) abate a receita de {} (Res. CGSN 140/2018, art. 17, II).",
            meses.join(", "),
            real(saldo_ant_c),
            mes_br(competencia)
        ));
        let dev = if i.devolucao_mes_c > 0 { format!(" − devoluções de {}", real(i.devolucao_mes_c)) } else { String::new() };
        passos.push(format!("Receita de {}: vendas de {}{dev} − saldo de devolução de meses anteriores de {} = {}.", mes_br(competencia), real(i.receita_mes_c), real(saldo_ant_c), brl(receita_mes)));
    } else if i.devolucao_mes_c > 0 {
        passos.push(format!("Receita de {}: vendas de {} − devoluções de {} = {}.", mes_br(competencia), real(i.receita_mes_c), real(i.devolucao_mes_c), brl(receita_mes)));
    }
    passos.push(format!("DAS estimado = receita bruta de {} ({}) × {} = {}.", mes_br(competencia), brl(receita_mes), pct(efetiva, 4), brl(das)));
    Ok(EstimativaDas {
        competencia: competencia.to_string(),
        estimativa: true,
        anexo_configurado: anexo.to_string(),
        anexo_aplicado: aplicado,
        rbt12: rbt12_reais,
        meses_base: match base {
            Base::Soma => 12,
            Base::Media(n) => n,
            _ => com_receita,
        },
        faixa,
        aliquota_nominal: nominal,
        parcela_deduzir: parcela,
        aliquota_efetiva: efetiva,
        receita_mes,
        devolucoes_mes: i.devolucao_mes_c as f64 / 100.0,
        saldo_devolucao_anterior: saldo_ant_c as f64 / 100.0,
        das_estimado: das,
        fator_r: fator,
        passos,
        avisos,
        regras_afetadas,
        rbt12_exato: Some(rbt12),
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

    /// Partilha de 2027 e 2028 (Res. CGSN 140/2018, Anexos I a V na redação da Res. CGSN 196/2026; Anexo V
    /// na da 199/2026), conferida célula por célula no Diário Oficial em 31/12/2026.
    #[test]
    fn partilha_de_2027_e_2028_do_texto() {
        for anexo in ["I", "II", "III", "IV", "V"] {
            for faixa in 1..=6 {
                let novo = reparticao_2027(anexo, faixa).unwrap();
                let hoje = reparticao_centesimos(anexo, faixa).unwrap();
                assert_eq!(novo.iter().sum::<u32>(), 10_000, "Anexo {anexo}, {faixa}ª faixa: soma 100%");
                if faixa < 6 {
                    // 1ª a 5ª faixa: CBS + IBS = Cofins + PIS/Pasep de hoje e as outras colunas iguais
                    assert_eq!(novo[CBS] + novo[IBS], hoje[COFINS] + hoje[PIS], "Anexo {anexo}, {faixa}ª faixa, CBS + IBS");
                    for k in [0, 1, 4, 5, 6, 7] {
                        assert_eq!(novo[k], hoje[k], "Anexo {anexo}, {faixa}ª faixa, {}", TRIBUTOS_2027[k]);
                    }
                    assert!(novo[IBS] > 0);
                } else {
                    // 6ª faixa: sem IBS, ICMS e ISS; a CBS é menor que Cofins + PIS/Pasep
                    assert_eq!((novo[IBS], novo[ICMS], novo[ISS]), (0, 0, 0), "Anexo {anexo}, 6ª faixa");
                    assert!(novo[CBS] < hoje[COFINS] + hoje[PIS]);
                }
            }
        }
        // células da 6ª faixa, como estão no texto (IRPJ, CSLL, CBS, CPP, IPI)
        assert_eq!(reparticao_2027("I", 6).unwrap()[..5], [1358, 1006, 3402, 0, 4234]);
        assert_eq!(reparticao_2027("II", 6).unwrap()[..6], [853, 753, 2522, 0, 2359, 3513]);
        assert_eq!(reparticao_2027("III", 6).unwrap()[..5], [3509, 1504, 1929, 0, 3058]);
        assert_eq!(reparticao_2027("IV", 6).unwrap()[..3], [5371, 2159, 2470]);
        assert_eq!(reparticao_2027("V", 6).unwrap()[..5], [3510, 1554, 1978, 0, 2958]);
        // Anexo III, 3ª e 4ª faixa: CBS de 16,41% (LC 214 dizia 16,42%; a LC 227/2026 corrigiu)
        assert_eq!(reparticao_2027("III", 3).unwrap()[CBS], 1641);
        assert_eq!(reparticao_2027("VI", 1), None);
        assert_eq!(reparticao_2027("I", 7), None);
        // notas da 5ª faixa de 2027 (ISS fixo em 5%): Anexo III 6,02 / 5,26 / 23,20 / 0,26 / 65,26 e
        // Anexo IV 31,33 / 32,00 / 36,27 / 0,40 do que passa de 5%: é a divisão proporcional, em 2 casas
        for (anexo, nota) in [("III", [602, 526, 2320, 26, 6526]), ("IV", [3133, 3200, 3627, 40, 0])] {
            let p = reparticao_2027(anexo, 5).unwrap();
            for (k, n) in nota.iter().enumerate() {
                let proporcional = p[k] as f64 / (10_000 - p[ISS]) as f64 * 10_000.0;
                assert!((proporcional - *n as f64).abs() <= 0.5, "Anexo {anexo}, nota da 5ª faixa, {}: {proporcional}", TRIBUTOS_2027[k]);
            }
        }
        // a parte de um peso com o ISS no teto: Anexo III, 5ª faixa, RBT12 de R$ 3 milhões (efetiva de
        // 16,812%): CBS + IBS = (16,812% − 5%) × 15,60 ÷ 66,50 da receita
        let a = Aliquota::na_competencia("III", Fracao::inteira(300_000_000), "2027-03").unwrap();
        assert!(a.iss_no_teto(3350));
        assert_eq!(a.parte_sobre(1560, 3350, 300_000_000), 8_312_806);
        assert_eq!(a.tributo_sobre("III", COFINS, 300_000_000).unwrap() + a.tributo_sobre("III", PIS, 300_000_000).unwrap(), 8_312_806);
    }

    /// 12 meses de R$ 50.000 (RBT12 de R$ 600.000).
    fn meses_de_50_mil() -> Vec<(String, i64)> {
        (1..=12).map(|k| (somar_meses("2026-11", -k).unwrap(), 5_000_000)).collect()
    }

    #[test]
    fn devolucao_abate_o_mes_e_o_rbt12() {
        let vendas: Vec<(String, i64)> = (1..=12).map(|k| (somar_meses("2026-11", -k).unwrap(), if k == 1 { 8_333_337 } else { 8_333_333 })).collect();
        let base = InsumosDas { competencia: "2026-11", anexo: Some("I"), regime: Some("simples_nacional"), receitas_12m_c: &vendas, receita_mes_c: 10_000_000, devolucoes_12m_c: &[], devolucao_mes_c: 500_000, meses_anteriores_c: &[], primeira_receita: None, abertura: None, folha: None };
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
        for nao in ["Juros e encargos", "Encargos financeiros", "Encargos bancários", "Encargos de mora", "Encargos sobre empréstimo", "Juros sobre FGTS em atraso", "Provisão de férias", "Provisão de 13º salário"] {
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
            meses_anteriores_c: &[],
            primeira_receita: None,
            abertura: None,
            folha: Some(FolhaDas { janela_c: folha, categorias: vec!["Salários".into()], ..Default::default() }),
        })
        .unwrap();
        assert_eq!((e.fator_r.unwrap().razao, e.anexo_aplicado.as_str()), (0.25, "V"));
    }

    /// `n` meses de receita, terminando no último da janela da competência.
    fn historico(comp: &str, n: i32, centavos: i64) -> Vec<(String, i64)> {
        let fim = janela_12m(comp).unwrap().1;
        (0..n).map(|k| (somar_meses(&fim, -k).unwrap(), centavos)).collect()
    }

    fn com<'a>(comp: &'a str, anexo: &'a str, meses: &'a [(String, i64)], mes_c: i64, folha: Option<FolhaDas>) -> InsumosDas<'a> {
        InsumosDas { competencia: comp, anexo: Some(anexo), regime: Some("simples_nacional"), receitas_12m_c: meses, receita_mes_c: mes_c, devolucoes_12m_c: &[], devolucao_mes_c: 0, meses_anteriores_c: &[], primeira_receita: None, abertura: None, folha }
    }

    fn folha(janela_c: i64, mes_c: i64) -> Option<FolhaDas> {
        Some(FolhaDas { janela_c, mes_c, categorias: vec!["Salários".into()], informada: false })
    }

    #[test]
    fn fator_r_corta_em_duas_casas() {
        // RBT12 de R$ 600.000: 28% são R$ 168.000,00
        let m = meses_de_50_mil();
        let e = |c| calcular(&com("2026-11", "V", &m, 5_000_000, folha(c, 0))).unwrap();
        let abaixo = e(16_799_999);
        let f = abaixo.fator_r.clone().unwrap();
        assert_eq!((abaixo.anexo_aplicado.as_str(), f.centesimos, f.razao), ("V", 27, 0.2799));
        let passo = "Fator R = folha de 12 meses ÷ RBT12 = R$ 167.999,99 ÷ R$ 600.000,00 = 27,99%. A regra corta em duas casas, sem arredondar: 27% → abaixo de 28%, então a atividade é tributada no Anexo V.";
        assert!(abaixo.passos.iter().any(|p| p == passo), "{:?}", abaixo.passos);
        // V: (600.000 × 19,5% − 9.900) ÷ 600.000 = 17,85% → 8.925,00; III: (600.000 × 13,5% − 17.640) ÷ 600.000 = 10,56% → 5.280,00
        assert_eq!(abaixo.das_estimado, 8_925.0);
        let igual = e(16_800_000);
        assert_eq!((igual.anexo_aplicado.as_str(), igual.fator_r.unwrap().centesimos, igual.das_estimado), ("III", 28, 5_280.0));
        // a folha digitada passa pelo mesmo corte
        let d = |v| calcular(&com("2026-11", "V", &m, 5_000_000, Some(FolhaDas::informada(v)))).unwrap().anexo_aplicado;
        assert_eq!((d(167_999.99), d(168_000.0)), ("V".to_string(), "III".to_string()));
    }

    #[test]
    fn fator_r_sem_receita_ou_sem_folha() {
        // primeiro mês: receita de 20.000 e folha de 6.000 do próprio mês = 30% → III, 1ª faixa? RBT12 = 240.000, 2ª faixa
        let e = calcular(&com("2026-11", "V", &[], 2_000_000, folha(0, 600_000))).unwrap();
        assert_eq!((e.anexo_aplicado.as_str(), e.fator_r.unwrap().centesimos, e.rbt12, e.meses_base), ("III", 30, 240_000.0, 0));
        // (240.000 × 11,2% − 9.360) ÷ 240.000 = 7,3% → 1.460,00
        assert_eq!(e.das_estimado, 1_460.0);
        // folha de 25% do próprio mês: V. (240.000 × 18% − 4.500) ÷ 240.000 = 16,125% → 3.225,00
        let e = calcular(&com("2026-11", "V", &[], 2_000_000, folha(0, 500_000))).unwrap();
        assert_eq!((e.anexo_aplicado.as_str(), e.das_estimado), ("V", 3_225.0));
        // havia folha antes e nenhuma receita: 0,28
        let e = calcular(&com("2026-11", "V", &[], 2_000_000, folha(600_000, 0))).unwrap();
        assert_eq!((e.anexo_aplicado.as_str(), e.fator_r.unwrap().razao), ("III", 0.28));
        // receita e nenhuma folha: 0,01
        let e = calcular(&com("2026-11", "V", &meses_de_50_mil(), 2_000_000, folha(0, 600_000))).unwrap();
        assert_eq!((e.anexo_aplicado.as_str(), e.fator_r.unwrap().razao), ("V", 0.01));
    }

    #[test]
    fn a_aliquota_nao_e_arredondada_no_meio() {
        // RBT12 de R$ 1.400.000, Anexo I: 10,7% − 22.500 ÷ 1.400.000 = 9,092857142…%
        // R$ 400.000 × 9,092857142…% = 36.371,4285… → 36.371,43 (com 6 casas, 9,0929% daria 36.371,60)
        let mut m = historico("2026-11", 12, 11_666_666);
        m[0].1 += 8;
        let e = calcular(&com("2026-11", "I", &m, 40_000_000, None)).unwrap();
        assert_eq!((e.rbt12, e.aliquota_efetiva, e.das_estimado), (1_400_000.0, 0.090929, 36_371.43));
        // metade para cima: 1ª faixa do Anexo II, R$ 1,00 × 4,5% = 4,5 centavos → 5
        let a = Aliquota::nova("II", Fracao::inteira(0)).unwrap();
        assert_eq!((a.sobre(100), a.sobre(99), a.sobre(0)), (5, 4, 0));
        // a média × 12 fica inteira: 1.000,00 em 7 meses → RBT12 de 1.714,285714…
        assert_eq!(Fracao { num: 100_000 * 12, den: 7 }.reais(), 1_714.29);
        // teto do ISS, Anexo III, RBT12 de R$ 3.000.000: 21% − 4,188% = 16,812%; 33,5% disso passa de 5%
        let a = Aliquota::nova("III", Fracao::inteira(300_000_000)).unwrap();
        // R$ 10.000: total 1.681,20; ISS 500,00; Cofins 1.181,20 × 12,82 ÷ 66,5 = 227,7141… → 227,71
        assert_eq!((a.sobre(1_000_000), a.tributo_sobre("III", ISS, 1_000_000), a.tributo_sobre("III", COFINS, 1_000_000)), (168_120, Some(50_000), Some(22_771)));
    }

    #[test]
    fn janela_de_2027_para_um_mes_antes() {
        let j = |c| janela_12m(c).unwrap();
        assert_eq!(j("2026-12"), ("2025-12".into(), "2026-11".into()));
        assert_eq!(j("2027-01"), ("2025-12".into(), "2026-11".into()));
        assert_eq!(j("2027-02"), ("2026-01".into(), "2026-12".into()));
        assert_eq!(j("2028-01"), ("2026-12".into(), "2027-11".into()));
        // exemplo da revisão das regras: Anexo III, R$ 60.000 por mês e dezembro de 2026 de R$ 120.000.
        // Janeiro de 2027 soma dez/2025 a nov/2026 = 720.000 → (720.000 × 13,5% − 17.640) ÷ 720.000 = 11,05% → 6.630,00
        let e = calcular(&com("2027-01", "III", &historico("2027-01", 12, 6_000_000), 6_000_000, None)).unwrap();
        assert_eq!((e.rbt12, e.das_estimado), (720_000.0, 6_630.0));
        assert!(e.passos[0].contains("de 12/2025 a 11/2026, e 12/2026 fica de fora"), "{:?}", e.passos);
        assert!(e.avisos.iter().any(|a| a.contains("Resolução CGSN 190/2026")));
        assert!(e.avisos.iter().any(|a| a.starts_with("DAS de 2027 com a tabela de 2026")), "{:?}", e.avisos);
        // em dezembro de 2026 nada muda, nem o texto
        let e = calcular(&com("2026-12", "III", &historico("2026-12", 12, 6_000_000), 6_000_000, None)).unwrap();
        assert!(!e.avisos.iter().chain(&e.passos).any(|a| a.contains("2027") || a.contains("190")));
    }

    #[test]
    fn tabelas_de_2027_ainda_sao_as_de_2026() {
        // mesma receita em 12/2026 e 01/2027 (a janela de 2027 pula 12/2026, que aqui é igual): DAS igual em todo anexo.
        // Anexo III, R$ 60.000 por mês: (720.000 × 13,5% − 17.640) ÷ 720.000 = 11,05% → 6.630,00 nos dois anos
        // RBT12 de 720.000, faixa 3, × 60.000: I (68.400 − 13.860) ÷ 720.000 = 7,575% → 4.545,00;
        // II (72.000 − 13.860) → 8,075% → 4.845,00; IV (73.440 − 12.420) → 8,475% → 5.085,00;
        // V (140.400 − 9.900) → 18,125% → 10.875,00
        for (anexo, das) in [("I", 4_545.0), ("II", 4_845.0), ("III", 6_630.0), ("IV", 5_085.0), ("V", 10_875.0)] {
            let a = calcular(&com("2026-12", anexo, &historico("2026-12", 12, 6_000_000), 6_000_000, None)).unwrap();
            let b = calcular(&com("2027-01", anexo, &historico("2027-01", 12, 6_000_000), 6_000_000, None)).unwrap();
            assert_eq!((a.das_estimado, b.das_estimado), (das, das), "Anexo {anexo}");
            assert_eq!((a.aliquota_nominal, a.parcela_deduzir), (b.aliquota_nominal, b.parcela_deduzir));
        }
        // 6ª faixa: Anexo III, R$ 350.000 por mês, RBT12 de 4.200.000 → (4.200.000 × 33% − 648.000) ÷ 4.200.000
        // = 17,5714…% → 61.500,00 em 2026. Em 2027 e 2028 a nominal é 32,90% (Res. CGSN 140/2018,
        // Anexo III, na redação da Res. CGSN 196/2026, conferida no DOU): 61.150,00, 350,00 a menos. Começa em
        // 03/2027: a Res. CGSN 200/2026, art. 1º, § 1º, III, suspende janeiro e fevereiro (tabela de 2026).
        let e = calcular(&com("2027-03", "III", &historico("2027-03", 12, 35_000_000), 35_000_000, None)).unwrap();
        assert_eq!((e.faixa, e.aliquota_nominal, e.das_estimado), (6, 0.329, 61_150.0));
        assert!(e.avisos.iter().any(|a| a.starts_with("6ª faixa em 03/2027") && a.contains("R$ 350,00")), "{:?}", e.avisos);
        for comp in ["2027-01", "2027-02"] {
            let e = calcular(&com(comp, "III", &historico(comp, 12, 35_000_000), 35_000_000, None)).unwrap();
            assert_eq!((e.faixa, e.aliquota_nominal, e.das_estimado), (6, 0.33, 61_500.0), "{comp}: Res. CGSN 200/2026");
            assert!(!e.avisos.iter().any(|a| a.contains("6ª faixa em")));
        }
        let e = calcular(&com("2026-12", "III", &historico("2026-12", 12, 35_000_000), 35_000_000, None)).unwrap();
        assert_eq!(e.das_estimado, 61_500.0);
        assert!(!e.avisos.iter().any(|a| a.contains("6ª faixa em")));
        let e = calcular(&com("2029-01", "III", &historico("2029-01", 12, 35_000_000), 35_000_000, None)).unwrap();
        assert!(!e.avisos.iter().any(|a| a.contains("6ª faixa em")));
        assert_eq!(e.das_estimado, 61_500.0);
    }

    #[test]
    fn regra_19_so_afeta_a_sexta_faixa_e_a_industria_de_2027() {
        // os mesmos casos de cima: a 6ª faixa de 03/2027 a 12/2028 já com a nominal menor (Res. CGSN 200/2026:
        // janeiro e fevereiro de 2027 com a tabela de 2026, fora do caso)
        let caso = |comp: &str, anexo: &str, mes_c: i64| calcular(&com(comp, anexo, &historico(comp, 12, mes_c), mes_c, None)).unwrap();
        let e = caso("2027-03", "III", 35_000_000);
        assert_eq!((e.faixa, e.das_estimado, e.regras_afetadas.as_slice()), (6, 61_150.0, &[19][..]));
        let e = caso("2027-02", "III", 35_000_000);
        assert_eq!((e.faixa, e.das_estimado), (6, 61_500.0));
        assert!(e.regras_afetadas.is_empty());
        let e = caso("2028-12", "III", 35_000_000);
        assert_eq!(e.regras_afetadas, [19]);
        // faixa 3 em 2027, 6ª faixa em 2026 e em 2029: fora do caso
        let e = caso("2027-01", "III", 6_000_000);
        assert_eq!((e.faixa, e.das_estimado), (3, 6_630.0));
        assert!(e.regras_afetadas.is_empty());
        assert!(caso("2026-12", "III", 35_000_000).regras_afetadas.is_empty());
        assert!(caso("2029-01", "III", 35_000_000).regras_afetadas.is_empty());
        // indústria (Anexo II): de 2027 em diante, em qualquer faixa, com aviso; em 2026, nada
        let e = caso("2027-01", "II", 6_000_000);
        assert_eq!((e.faixa, e.das_estimado, e.regras_afetadas.as_slice()), (3, 4_845.0, &[19][..]));
        assert!(e.avisos.iter().any(|a| a.starts_with("Indústria (Anexo II) de 2027")), "{:?}", e.avisos);
        let e = caso("2026-12", "II", 6_000_000);
        assert_eq!(e.das_estimado, 4_845.0);
        assert!(e.regras_afetadas.is_empty() && !e.avisos.iter().any(|a| a.contains("Indústria")));
        // a lista sai no JSON da rota
        assert!(serde_json::to_string(&caso("2027-01", "II", 6_000_000)).unwrap().contains("\"regras_afetadas\":[19]"));
    }

    #[test]
    fn devolucao_poe_a_regra_44_no_resultado() {
        let vendas: Vec<(String, i64)> = (1..=12).map(|m| (format!("2025-{m:02}"), 8_333_333)).collect();
        let base = InsumosDas { competencia: "2026-01", anexo: Some("I"), regime: Some("simples_nacional"), receitas_12m_c: &vendas, receita_mes_c: 10_000_000, devolucoes_12m_c: &[], devolucao_mes_c: 0, meses_anteriores_c: &[], primeira_receita: None, abertura: None, folha: None };
        let sem = calcular(&base).unwrap();
        assert!(sem.regras_afetadas.is_empty());
        let no_mes = calcular(&InsumosDas { devolucao_mes_c: 500_000, ..base.clone() }).unwrap();
        assert_eq!(no_mes.regras_afetadas, [44]);
        let dev12 = [("2025-06".to_string(), 100_000)];
        let nos_12 = calcular(&InsumosDas { devolucoes_12m_c: &dev12, ..base.clone() }).unwrap();
        assert_eq!(nos_12.regras_afetadas, [44]);
        // o valor não muda por causa do selo
        assert_eq!(calcular(&InsumosDas { devolucao_mes_c: 500_000, ..base.clone() }).unwrap().das_estimado, no_mes.das_estimado);
    }

    #[test]
    fn empresa_nova_em_2027() {
        // exemplo da fonte: Anexo I aberto em janeiro de 2027 com R$ 20.000, R$ 100.000 e R$ 30.000.
        // 1º e 2º meses na 1ª faixa: 800,00 e 4.000,00
        for (comp, mes, das) in [("2027-01", 2_000_000, 800.0), ("2027-02", 10_000_000, 4_000.0)] {
            let e = calcular(&com(comp, "I", &[], mes, None)).unwrap();
            assert_eq!((e.faixa, e.aliquota_efetiva, e.das_estimado, e.meses_base), (1, 0.04, das, 0), "{comp}");
        }
        // 3º mês: só janeiro entra. 20.000 × 12 = 240.000 → (240.000 × 7,3% − 5.940) ÷ 240.000 = 4,825% → 1.447,50
        let e = calcular(&com("2027-03", "I", &[("2027-01".into(), 2_000_000)], 3_000_000, None)).unwrap();
        assert_eq!((e.rbt12, e.aliquota_efetiva, e.das_estimado), (240_000.0, 0.04825, 1_447.5));
        // 1º e 2º meses: fator R de 28% mesmo com folha baixa → Anexo III, 6%
        let e = calcular(&com("2027-02", "V", &[], 1_000_000, folha(0, 10_000))).unwrap();
        assert_eq!((e.anexo_aplicado.as_str(), e.fator_r.unwrap().razao, e.das_estimado), ("III", 0.28, 600.0));
        // aberta em janeiro de 2027, o 13º mês (01/2028) ainda é média: 11 meses, de 01 a 11/2027
        let onze = historico("2028-01", 11, 1_000_000);
        let nova = InsumosDas { primeira_receita: Some("2027-01"), ..com("2028-01", "I", &onze, 0, None) };
        assert_eq!(calcular(&nova).unwrap().meses_base, 11);
        // no 14º (02/2028) a janela vai de 01 a 12/2027: soma, mesmo com um mês vazio
        let onze: Vec<_> = historico("2028-02", 12, 1_000_000).into_iter().filter(|(m, _)| m != "2027-06").collect();
        let e = calcular(&InsumosDas { competencia: "2028-02", receitas_12m_c: &onze, ..nova }).unwrap();
        assert_eq!((e.meses_base, e.rbt12), (12, 110_000.0));
    }

    #[test]
    fn empresa_antiga_com_mes_vazio_usa_a_soma() {
        // teste 7 da revisão das regras: 8 meses de R$ 100.000 e 4 de zero, Anexo I, receita do mês de R$ 100.000
        let m = historico("2026-11", 8, 10_000_000);
        let sem_prova = com("2026-11", "I", &m, 10_000_000, None);
        let e = calcular(&sem_prova).unwrap();
        // sem prova: 1.200.000 → 10,7% − 1,875% = 8,825%
        assert_eq!((e.rbt12, e.das_estimado, e.meses_base), (1_200_000.0, 8_825.0, 8));
        assert!(e.avisos.iter().any(|a| a.contains("supõe início de atividade")));
        // com receita em 06/2025: soma de 800.000 → 10,7% − 2,8125% = 7,8875%
        let e = calcular(&InsumosDas { primeira_receita: Some("2025-06"), ..sem_prova.clone() }).unwrap();
        assert_eq!((e.rbt12, e.das_estimado, e.meses_base), (800_000.0, 7_887.5, 12));
        assert!(e.passos.iter().any(|p| p.contains("já vendia em 06/2025")) && !e.avisos.iter().any(|a| a.contains("supõe")), "{:?}", e.passos);
        // receita só dentro da janela não prova
        let e = calcular(&InsumosDas { primeira_receita: Some("2025-12"), ..sem_prova.clone() }).unwrap();
        assert_eq!(e.meses_base, 8);
        // fator R: 12 meses sem projetar. Folha de 224.000 ÷ 800.000 = 28%
        let e = calcular(&InsumosDas { primeira_receita: Some("2025-06"), abertura: None, folha: folha(22_400_000, 0), anexo: Some("V"), ..sem_prova }).unwrap();
        assert_eq!((e.fator_r.unwrap().folha_12m, e.anexo_aplicado.as_str()), (224_000.0, "III"));
        // antiga sem nenhuma venda na janela: RBT12 zero, 1ª faixa
        let e = calcular(&InsumosDas { primeira_receita: Some("2024-01"), ..com("2026-11", "I", &[], 1_000_000, None) }).unwrap();
        assert_eq!((e.rbt12, e.faixa, e.das_estimado), (0.0, 1, 400.0));
    }

    #[test]
    fn primeiro_ano_usa_os_meses_desde_a_abertura() {
        // 11/2026: janela de 11/2025 a 10/2026. Vendas de R$ 100.000 em 08, 09 e 10/2026
        let m = historico("2026-11", 3, 10_000_000);
        let sem_data = com("2026-11", "I", &m, 10_000_000, None);
        // sem data: média dos 3 meses com venda × 12 = 1.200.000, e pede a data
        let e = calcular(&sem_data).unwrap();
        assert_eq!((e.rbt12, e.das_estimado, e.meses_base), (1_200_000.0, 8_825.0, 3));
        assert!(e.avisos.iter().any(|a| a.contains("informe a data de abertura para conferir o RBT12")), "{:?}", e.avisos);
        // aberta em 10/05/2026: 6 meses (05 a 10), 3 sem venda. 300.000 ÷ 6 × 12 = 600.000 → 3ª faixa:
        // (600.000 × 9,5% − 13.860) ÷ 600.000 = 7,19%
        let e = calcular(&InsumosDas { abertura: Some("2026-05-10"), ..sem_data.clone() }).unwrap();
        assert_eq!((e.rbt12, e.das_estimado, e.meses_base), (600_000.0, 7_190.0, 6));
        assert!(e.passos.iter().any(|p| p == "Data de abertura usada: 10/05/2026 (cadastro do cliente)."), "{:?}", e.passos);
        assert!(e.passos.iter().any(|p| p.contains("6 meses de 05/2026 a 10/2026, 3 deles sem venda")), "{:?}", e.passos);
        assert!(!e.avisos.iter().any(|a| a.contains("supõe") || a.contains("informe a data")), "{:?}", e.avisos);
        // aberta antes da janela: soma dos 12 meses, 300.000 → 2ª faixa: (300.000 × 7,3% − 5.940) ÷ 300.000 = 5,32%
        let e = calcular(&InsumosDas { abertura: Some("2025-03-01"), ..sem_data.clone() }).unwrap();
        assert_eq!((e.rbt12, e.das_estimado, e.meses_base), (300_000.0, 5_320.0, 12));
        assert!(e.passos.iter().any(|p| p.contains("já passou do 1º ano")));
        // venda antes da abertura: a conta parte da venda (02/2026, 9 meses) e avisa
        let e = calcular(&InsumosDas { abertura: Some("2026-05-10"), primeira_receita: Some("2026-02"), ..sem_data.clone() }).unwrap();
        assert_eq!((e.meses_base, e.rbt12), (9, 400_000.0));
        assert!(e.avisos.iter().any(|a| a.contains("antes da data de abertura")));
        // data depois da competência: não entra na conta
        let e = calcular(&InsumosDas { abertura: Some("2026-12-01"), ..sem_data.clone() }).unwrap();
        assert_eq!(e.rbt12, 1_200_000.0);
        assert!(e.avisos.iter().any(|a| a.contains("é depois de 11/2026")));
        // aberta no próprio mês: receita do mês × 12, sem pedir a data
        let e = calcular(&InsumosDas { abertura: Some("2026-11-03"), ..com("2026-11", "I", &[], 1_000_000, None) }).unwrap();
        assert_eq!((e.rbt12, e.das_estimado), (120_000.0, 400.0));
        assert!(!e.avisos.iter().any(|a| a.contains("informe a data")));
        // 2027: aberta em 02/2027, competência 03/2027 é o 2º mês → 1ª faixa
        let e = calcular(&InsumosDas { abertura: Some("2027-02-15"), ..com("2027-03", "I", &[], 1_000_000, None) }).unwrap();
        assert_eq!((e.rbt12, e.faixa), (0.0, 1));
        assert!(e.passos.iter().any(|p| p.contains("A empresa abriu em 02/2027")));
    }

    #[test]
    fn acima_do_limite_a_recusa_diz_o_que_fazer() {
        let e = calcular(&com("2026-11", "I", &historico("2026-11", 12, 40_000_001), 100, None)).unwrap_err();
        assert!(e.contains("R$ 4.800.000,12") && e.contains("passa do limite") && e.contains("PGDAS-D"), "{e}");
        // a tela troca o erro pelo formulário quando lê "anexo"
        assert!(!e.to_lowercase().contains("anexo"), "{e}");
        assert!(calcular(&com("2026-11", "I", &historico("2026-11", 12, 40_000_000), 100, None)).is_ok());
    }

    /// RBT12 acima de R$ 4,8 milhões com o ano em curso dentro do limite: última faixa, em vez de recusar
    /// (Res. CGSN 140/2018, art. 22, § 5º, como lido em 29/12/2026).
    #[test]
    fn rbt12_acima_do_limite_com_o_ano_dentro_usa_a_ultima_faixa() {
        // 12 meses de R$ 450 mil (RBT12 de R$ 5,4 milhões); 2026 até março soma R$ 1,35 milhão
        let janela = historico("2026-03", 12, 45_000_000);
        let ano: Vec<(String, i64, i64)> = ["2026-01", "2026-02"].iter().map(|m| (m.to_string(), 45_000_000, 0)).collect();
        let e = calcular(&InsumosDas { meses_anteriores_c: &ano, ..com("2026-03", "I", &janela, 45_000_000, None) }).unwrap();
        // (5.400.000 × 19% − 378.000) ÷ 5.400.000 = 12%; 450.000 × 12% = 54.000,00
        assert_eq!((e.faixa, e.aliquota_efetiva, e.das_estimado), (6, 0.12, 54_000.0));
        assert!(e.passos.iter().any(|p| p.contains("última faixa") && p.contains("art. 22, § 5º") && p.contains("R$ 1.350.000,00")), "{:?}", e.passos);
        assert_eq!(e.aliquota("I").map(|a| a.faixa), Some(6));
        // 2027: a 6ª faixa tem a nominal 0,1 ponto menor: 11,9% e R$ 53.550,00
        let janela = historico("2027-03", 12, 45_000_000);
        let ano: Vec<(String, i64, i64)> = ["2027-01", "2027-02"].iter().map(|m| (m.to_string(), 45_000_000, 0)).collect();
        let e = calcular(&InsumosDas { meses_anteriores_c: &ano, ..com("2027-03", "I", &janela, 45_000_000, None) }).unwrap();
        assert_eq!((e.faixa, e.das_estimado), (6, 53_550.0));
        // sem os meses do ano a conta não sabe se o ano está dentro: recusa, como antes
        let janela = historico("2026-03", 12, 45_000_000);
        assert!(calcular(&com("2026-03", "I", &janela, 45_000_000, None)).unwrap_err().contains("passa do limite"));
        // em janeiro o ano é o próprio mês
        let janela = historico("2026-01", 12, 45_000_000);
        assert_eq!(calcular(&com("2026-01", "I", &janela, 45_000_000, None)).unwrap().faixa, 6);
        // o ano já passou do limite: recusa
        let janela = historico("2026-12", 12, 45_000_000);
        let ano: Vec<(String, i64, i64)> = (1..=11).map(|k| (format!("2026-{k:02}"), 45_000_000, 0)).collect();
        assert!(calcular(&InsumosDas { meses_anteriores_c: &ano, ..com("2026-12", "I", &janela, 45_000_000, None) }).unwrap_err().contains("passa do limite"));
    }

    /// Devolução maior que a venda: o saldo abate os meses seguintes (Res. CGSN 140/2018, art. 17, II).
    #[test]
    fn saldo_de_devolucao_abate_o_mes_seguinte() {
        let vendas: Vec<(String, i64)> = (1..=12).map(|k| (somar_meses("2026-11", -k).unwrap(), if k == 1 { 8_333_337 } else { 8_333_333 })).collect();
        // outubro: vendas de R$ 10 mil e devoluções de R$ 30 mil, sobram R$ 20 mil
        let antes = [("2026-09".to_string(), 8_333_333, 0), ("2026-10".to_string(), 1_000_000, 3_000_000)];
        let base = InsumosDas { meses_anteriores_c: &antes, ..com("2026-11", "I", &vendas, 10_000_000, None) };
        let e = calcular(&base).unwrap();
        // novembro: 100.000 − 20.000 = 80.000 × 8,45% = 6.760,00 (sem o saldo seriam 8.450,00)
        assert_eq!((e.receita_mes, e.saldo_devolucao_anterior, e.das_estimado), (80_000.0, 20_000.0, 6_760.0));
        assert!(e.passos.iter().any(|p| p.contains("em 10/2026 as devoluções passaram das vendas") && p.contains("R$ 20.000,00") && p.contains("art. 17, II")), "{:?}", e.passos);
        assert!(e.passos.iter().any(|p| p.contains("vendas de R$ 100.000,00 − saldo de devolução de meses anteriores de R$ 20.000,00 = R$ 80.000,00")), "{:?}", e.passos);
        assert!(e.regras_afetadas.contains(&44));
        // o saldo passa da venda de novembro: zera o mês e o resto vai para dezembro, com aviso
        let e = calcular(&InsumosDas { receita_mes_c: 1_500_000, ..base.clone() }).unwrap();
        assert_eq!((e.receita_mes, e.das_estimado), (0.0, 0.0));
        assert!(e.avisos.iter().any(|a| a.contains("a sobra de R$ 5.000,00 abate os meses seguintes")), "{:?}", e.avisos);
        // venda de outubro que cobre a devolução: não há saldo
        let antes = [("2026-10".to_string(), 3_000_000, 3_000_000)];
        assert_eq!(calcular(&InsumosDas { meses_anteriores_c: &antes, ..base }).unwrap().das_estimado, 8_450.0);
        // a sobra se arrasta por mais de um mês até ser abatida
        let antes = [("2026-08".to_string(), 0, 5_000_000), ("2026-09".to_string(), 2_000_000, 0), ("2026-10".to_string(), 1_000_000, 0)];
        assert_eq!(saldo_de_devolucao(&antes, "2026-11"), (2_000_000, vec!["2026-08".to_string()]));
    }

    /// Devolução em 2027 com venda em 2026: o lançamento não diz de qual venda é. A conta não muda e
    /// aponta para o contador (Res. CGSN 140/2018, art. 144-C, § 2º, na redação da Res. CGSN 196/2026).
    #[test]
    fn devolucao_de_2027_com_venda_de_2026_pede_decisao_sem_mudar_a_conta() {
        let janela = historico("2027-03", 12, 8_333_333);
        let antes = [("2026-12".to_string(), 8_333_333, 0), ("2027-01".to_string(), 8_333_333, 0)];
        let base = InsumosDas { devolucao_mes_c: 500_000, ..com("2027-03", "I", &janela, 10_000_000, None) };
        let sem = calcular(&base).unwrap();
        let e = calcular(&InsumosDas { meses_anteriores_c: &antes, ..base.clone() }).unwrap();
        assert_eq!((e.receita_mes, e.das_estimado), (sem.receita_mes, sem.das_estimado));
        assert!(e.avisos.iter().any(|a| a.starts_with("Olhe aqui") && a.contains("R$ 5.000,00") && a.contains("art. 144-C, § 2º")), "{:?}", e.avisos);
        assert!(!sem.avisos.iter().any(|a| a.starts_with("Olhe aqui")));
        // sem devolução no mês, ou em 2028, não há o que decidir
        assert!(!calcular(&InsumosDas { devolucao_mes_c: 0, meses_anteriores_c: &antes, ..base.clone() }).unwrap().avisos.iter().any(|a| a.starts_with("Olhe aqui")));
        let janela = historico("2028-03", 12, 8_333_333);
        assert!(!calcular(&InsumosDas { competencia: "2028-03", receitas_12m_c: &janela, meses_anteriores_c: &antes, ..base }).unwrap().avisos.iter().any(|a| a.starts_with("Olhe aqui")));
    }
}
