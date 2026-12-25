//! Reforma tributária para empresas do Simples: ficar com o IBS/CBS dentro
//! do DAS ou recolher por fora (regime regular), a partir de 2027.
//!
//! A conta é toda daqui; a IA só explica. Base legal (resumo nosso, não texto
//! da lei; ver [`legislacao`]):
//! - LC 214/2025, art. 41, § 3º: a empresa do Simples pode optar por recolher
//!   IBS e CBS pelo regime regular, fora do DAS; o restante segue no DAS.
//! - LC 214/2025, art. 47, § 9º: quem compra de empresa do Simples que NÃO
//!   optou só toma crédito igual ao IBS/CBS pago dentro do DAS.
//! - LC 214/2025, art. 519 e Anexos XVIII a XXII: CBS e IBS tomam, na
//!   partilha do DAS, o lugar de PIS e Cofins.
//!
//! Aproximações (todas aparecem nas premissas):
//! - a fatia de CBS+IBS no DAS é a soma das fatias de Cofins e PIS/Pasep da
//!   partilha atual (LC 123/2006, Anexos I a V); nas faixas conferidas
//!   (Anexo I e Anexo III, faixa 1) a soma bate com os anexos da LC 214;
//! - o crédito por fora é a alíquota sobre as compras com crédito (custos e
//!   despesas sem folha, impostos e despesas financeiras), sem tratar
//!   fornecedores do Simples, que transferem crédito menor;
//! - não trata o teto de 5% do ISS na faixa 5 nem a redistribuição da faixa 6.
//!
//! Alíquotas são parâmetros. A referência da CBS de 2027 (10,5%) foi fixada pelo
//! Senado em dez/2026 (Resolução 61/2026, segundo a imprensa especializada;
//! conferir no Diário Oficial). Conferir com um especialista tributário antes de
//! recomendar ao cliente.

use serde::{Deserialize, Serialize};

use crate::simples::{aliquota_efetiva, arred, brl, pct};

/// Fatia de Cofins + PIS/Pasep na partilha do DAS, por anexo e faixa (LC 123/2006,
/// redação da LC 155/2016). Conferir com os Anexos XVIII a XXII da LC 214/2025.
pub fn fatia_cbs_ibs(anexo: &str, faixa: usize) -> Option<f64> {
    // (Cofins, PIS/Pasep) em % do DAS, faixas 1 a 6
    let t: [(f64, f64); 6] = match anexo {
        "I" => [(12.74, 2.76), (12.74, 2.76), (12.74, 2.76), (12.74, 2.76), (12.74, 2.76), (28.27, 6.13)],
        "II" => [(11.51, 2.49), (11.51, 2.49), (11.51, 2.49), (11.51, 2.49), (11.51, 2.49), (20.96, 4.54)],
        "III" => [(12.82, 2.78), (14.05, 3.05), (13.64, 2.96), (13.64, 2.96), (12.82, 2.78), (16.03, 3.47)],
        "IV" => [(17.67, 3.83), (20.55, 4.45), (19.73, 4.27), (18.90, 4.10), (18.08, 3.92), (20.55, 4.45)],
        "V" => [(14.10, 3.05), (14.10, 3.05), (14.92, 3.23), (15.74, 3.41), (14.10, 3.05), (16.44, 3.56)],
        _ => return None,
    };
    let (cofins, pis) = *t.get(faixa.checked_sub(1)?)?;
    Some(arred((cofins + pis) / 100.0, 6))
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Parametros {
    pub ano: i32,
    /// Alíquota da CBS no ano (fração).
    pub cbs: f64,
    /// Alíquota do IBS no ano (fração).
    pub ibs: f64,
}

impl Default for Parametros {
    /// 2027: CBS = referência − 0,1 p.p. e IBS = 0,1% (LC 214/2025). Referência
    /// da CBS em 10,5%, fixada pelo Senado em dez/2026 (o TCU havia calculado 11,3%).
    fn default() -> Self {
        Parametros { ano: 2027, cbs: 0.104, ibs: 0.001 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Referencia {
    pub norma: String,
    pub dispositivo: String,
    /// Resumo nosso, não o texto da lei.
    pub resumo: String,
    pub link: String,
}

const LC214: &str = "https://www.planalto.gov.br/ccivil_03/leis/lcp/lcp214.htm";
const LC123: &str = "https://www.planalto.gov.br/ccivil_03/leis/lcp/lcp123.htm";

/// A legislação que cada passo cita. Base curada: resumo nosso e link oficial.
pub fn legislacao() -> Vec<Referencia> {
    let r = |norma: &str, dispositivo: &str, resumo: &str, link: &str| Referencia {
        norma: norma.into(),
        dispositivo: dispositivo.into(),
        resumo: resumo.into(),
        link: link.into(),
    };
    vec![
        r("LC 214/2025", "art. 41, § 3º", "A empresa do Simples pode optar por recolher IBS e CBS pelo regime regular, fora do DAS; os demais tributos continuam no DAS. A opção é semestral.", LC214),
        r("LC 214/2025", "art. 47, § 9º", "Quem compra de empresa do Simples que não fez a opção toma crédito só do valor de IBS e CBS pago dentro do DAS.", LC214),
        r("LC 214/2025", "art. 519 e Anexos XVIII a XXII", "Na partilha do DAS, CBS e IBS ocupam o lugar de PIS e Cofins a partir de 2027.", LC214),
        r("LC 214/2025", "arts. 343 a 346 (transição)", "Em 2027 e 2028 a CBS é a alíquota de referência menos 0,1 ponto e o IBS fica em 0,1%; o IBS sobe de 2029 a 2033.", LC214),
        r("LC 123/2006", "art. 18 e Anexos I a V", "Alíquota efetiva do DAS = (RBT12 × nominal − parcela a deduzir) ÷ RBT12, com a partilha por tributo em cada faixa.", LC123),
    ]
}

#[derive(Debug, Clone)]
pub struct Insumos<'a> {
    pub empresa: &'a str,
    pub anexo: &'a str,
    /// Receita bruta dos últimos 12 meses (RBT12), em reais.
    pub rbt12: f64,
    /// Compras com direito a crédito nos últimos 12 meses, em reais.
    pub compras_creditaveis: f64,
    /// Parte das vendas feita a empresas que tomam crédito (0 a 1).
    pub fracao_b2b: f64,
    pub parametros: Parametros,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Cenario {
    pub nome: String,
    /// O que a empresa paga em 12 meses (DAS + IBS/CBS por fora, se houver).
    pub custo_empresa: f64,
    /// Crédito de IBS/CBS que os clientes empresa tomam em 12 meses.
    pub credito_clientes: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Simulacao {
    pub empresa: String,
    pub parametros: Parametros,
    pub anexo: String,
    pub faixa: usize,
    pub aliquota_efetiva: f64,
    pub fatia_cbs_ibs: f64,
    pub fracao_b2b: f64,
    pub dentro: Cenario,
    pub por_fora: Cenario,
    /// por_fora − dentro (positivo = optar custa mais à empresa).
    pub custo_extra: f64,
    /// Crédito a mais que os clientes empresa ganham com a opção.
    pub credito_extra: f64,
    /// ficar_no_das | optar_por_fora | avaliar_com_clientes
    pub indicacao: String,
    pub resumo: String,
    pub passos: Vec<String>,
    pub premissas: Vec<String>,
    pub legislacao: Vec<Referencia>,
}

/// Compara os dois caminhos em 12 meses.
pub fn simular(i: &Insumos) -> Result<Simulacao, String> {
    if i.rbt12 <= 0.0 {
        return Err("sem receita nos últimos 12 meses para simular".into());
    }
    let Some((faixa, _, _, ef)) = aliquota_efetiva(i.anexo, i.rbt12) else {
        return Err("anexo inválido ou receita acima do limite do Simples".into());
    };
    let fatia = fatia_cbs_ibs(i.anexo, faixa).ok_or("anexo inválido")?;
    let p = i.parametros;
    let aliq = p.cbs + p.ibs;
    let b2b = i.fracao_b2b.clamp(0.0, 1.0);
    let compras = i.compras_creditaveis.max(0.0);

    let das = arred(i.rbt12 * ef, 2);
    let no_das = arred(das * fatia, 2);
    let credito_dentro = arred(no_das * b2b, 2);

    let das_sem = arred(das - no_das, 2);
    let debito = arred(i.rbt12 * aliq, 2);
    let credito_compras = arred(compras * aliq, 2);
    let regular = arred((debito - credito_compras).max(0.0), 2);
    let custo_fora = arred(das_sem + regular, 2);
    let credito_fora = arred(debito * b2b, 2);

    let custo_extra = arred(custo_fora - das, 2);
    let credito_extra = arred(credito_fora - credito_dentro, 2);

    let passos = vec![
        format!("Receita dos últimos 12 meses (RBT12) = {}; Anexo {}, faixa {faixa}, alíquota efetiva {} (LC 123/2006, art. 18).", brl(i.rbt12), i.anexo, pct(ef, 4)),
        format!("DAS de 12 meses = {} × {} = {}.", brl(i.rbt12), pct(ef, 4), brl(das)),
        format!("Fatia de CBS+IBS dentro do DAS nesta faixa = {} (no lugar de PIS e Cofins; LC 214/2025, art. 519) → {} × {} = {}.", pct(fatia, 2), brl(das), pct(fatia, 2), brl(no_das)),
        format!("Ficando no DAS, os clientes empresa ({} das vendas) tomam crédito só desse valor: {} × {} = {} (LC 214/2025, art. 47, § 9º).", pct(b2b, 0), brl(no_das), pct(b2b, 0), brl(credito_dentro)),
        format!("Optando por fora (LC 214/2025, art. 41, § 3º), o DAS perde essa fatia: {} − {} = {}.", brl(das), brl(no_das), brl(das_sem)),
        format!("IBS/CBS por fora: débito {} × {} = {}; crédito das compras {} × {} = {}; a pagar = {}.", brl(i.rbt12), pct(aliq, 2), brl(debito), brl(compras), pct(aliq, 2), brl(credito_compras), brl(regular)),
        format!("Custo da empresa: no DAS {} · por fora {} + {} = {} → diferença {}.", brl(das), brl(das_sem), brl(regular), brl(custo_fora), brl(custo_extra)),
        format!("Crédito dos clientes empresa por fora = {} × {} = {} → {} a mais que no DAS.", brl(debito), pct(b2b, 0), brl(credito_fora), brl(credito_extra)),
    ];

    let (indicacao, resumo) = if custo_extra <= 0.0 {
        ("optar_por_fora", format!("Recolher IBS/CBS por fora custa {} a menos por ano e ainda dá {} a mais de crédito aos clientes empresa.", brl(-custo_extra), brl(credito_extra)))
    } else if b2b > 0.0 && credito_extra > custo_extra {
        ("avaliar_com_clientes", format!("Por fora a empresa paga {} a mais por ano, mas os clientes empresa ganham {} de crédito: vale conversar com eles sobre repassar parte disso no preço.", brl(custo_extra), brl(credito_extra)))
    } else {
        ("ficar_no_das", format!("Ficar no DAS economiza {} por ano; o crédito extra dos clientes ({}) não cobre a diferença.", brl(custo_extra), brl(credito_extra)))
    };

    let premissas = vec![
        format!("Alíquotas de {}: CBS {} e IBS {} (parâmetros editáveis; a referência da CBS de 2027 ainda tinha valores divergentes nas fontes).", p.ano, pct(p.cbs, 2), pct(p.ibs, 2)),
        "Fatia de CBS+IBS no DAS = fatias de Cofins + PIS/Pasep da partilha atual (LC 123/2006); conferir com os Anexos XVIII a XXII da LC 214/2025.".into(),
        "Receita e compras dos próximos 12 meses iguais às dos últimos 12.".into(),
        "Crédito integral das compras; fornecedores do Simples transferem crédito menor e reduzem esse valor.".into(),
        "Não trata o teto de 5% do ISS na faixa 5, receitas de mais de um anexo, imunidades nem reduções de alíquota por setor.".into(),
        "Conferir com um especialista tributário antes de recomendar a opção ao cliente.".into(),
    ];

    Ok(Simulacao {
        empresa: i.empresa.into(),
        parametros: p,
        anexo: i.anexo.into(),
        faixa,
        aliquota_efetiva: ef,
        fatia_cbs_ibs: fatia,
        fracao_b2b: b2b,
        dentro: Cenario { nome: "Ficar no DAS".into(), custo_empresa: das, credito_clientes: credito_dentro },
        por_fora: Cenario { nome: "IBS/CBS por fora".into(), custo_empresa: custo_fora, credito_clientes: credito_fora },
        custo_extra,
        credito_extra,
        indicacao: indicacao.into(),
        resumo,
        passos,
        premissas,
        legislacao: legislacao(),
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ins(anexo: &'static str, rbt12: f64, compras: f64, b2b: f64) -> Insumos<'static> {
        Insumos { empresa: "X", anexo, rbt12, compras_creditaveis: compras, fracao_b2b: b2b, parametros: Parametros::default() }
    }

    #[test]
    fn fatias_conferidas_com_a_lc_214() {
        // Anexo I: CBS 15,33 + IBS 0,17 = 15,50; Anexo III faixa 1: 15,43 + 0,17 = 15,60
        assert!((fatia_cbs_ibs("I", 1).unwrap() - 0.155).abs() < 1e-9);
        assert!((fatia_cbs_ibs("III", 1).unwrap() - 0.156).abs() < 1e-9);
        assert!(fatia_cbs_ibs("V", 7).is_none());
        assert!(fatia_cbs_ibs("VI", 1).is_none());
    }

    #[test]
    fn conta_fecha() {
        let s = simular(&ins("III", 1_000_000.0, 300_000.0, 0.8)).unwrap();
        let (faixa, _, _, ef) = aliquota_efetiva("III", 1_000_000.0).unwrap();
        assert_eq!(faixa, 4);
        let das = arred(1_000_000.0 * ef, 2);
        assert_eq!(s.dentro.custo_empresa, das);
        let fatia = fatia_cbs_ibs("III", 4).unwrap();
        let esperado_fora = arred(das - arred(das * fatia, 2), 2) + arred(1_000_000.0 * 0.105 - 300_000.0 * 0.105, 2);
        assert!((s.por_fora.custo_empresa - esperado_fora).abs() < 0.02);
        assert!((s.custo_extra - (s.por_fora.custo_empresa - das)).abs() < 0.02);
        assert_eq!(s.passos.len(), 8);
        assert!(s.legislacao.iter().any(|r| r.dispositivo.contains("47")));
    }

    #[test]
    fn indicacoes() {
        // muita compra com crédito: por fora fica mais barato
        assert_eq!(simular(&ins("I", 600_000.0, 580_000.0, 0.5)).unwrap().indicacao, "optar_por_fora");
        // serviço sem compras e só pessoa física: fica no DAS
        assert_eq!(simular(&ins("III", 600_000.0, 0.0, 0.0)).unwrap().indicacao, "ficar_no_das");
        // serviço B2B: crédito dos clientes supera o custo extra
        let s = simular(&ins("III", 600_000.0, 200_000.0, 1.0)).unwrap();
        assert_eq!(s.indicacao, "avaliar_com_clientes", "{s:?}");
    }

    #[test]
    fn sem_receita_ou_acima_do_limite() {
        assert!(simular(&ins("III", 0.0, 0.0, 0.0)).is_err());
        assert!(simular(&ins("III", 5_000_000.0, 0.0, 0.0)).is_err());
    }
}
