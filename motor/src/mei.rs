//! MEI: o DAS-MEI fixo do mês, o limite de receita do ano e a DASN-SIMEI, passo a passo.
//!
//! - DAS-MEI = INSS (5% do salário mínimo; 12% para o transportador autônomo de cargas)
//!   mais R$ 1,00 de ICMS (comércio, indústria, transporte) e/ou R$ 5,00 de ISS (serviços).
//!   LC 123/2006, art. 18-A, § 3º, V; art. 18-F para o transportador.
//! - Limite: R$ 81.000,00 no ano (R$ 251.600,00 para o transportador). No ano em que a empresa
//!   abre, R$ 6.750,00 por mês desde a abertura, contando o mês dela (art. 18-A, §§ 1º e 2º).
//! - Passou até 20%: segue MEI até dezembro, paga o excesso pelo Simples no vencimento de janeiro
//!   e sai do MEI em 1º de janeiro. Passou mais de 20%: sai do MEI desde janeiro do ano (ou desde a
//!   abertura) e recolhe tudo pelo Simples (art. 18-A, § 7º, III e IV; § 10).
//! - DASN-SIMEI: até 31 de maio do ano seguinte. Atraso: 2% ao mês sobre os tributos declarados,
//!   até 20%, mínimo de R$ 50,00 (Resolução CGSN 140/2018; artigo exato a confirmar).
//!
//! Regras 60 a 62 de docs/piloto/regras-para-validar.md, a confirmar pelo contador. Os valores de
//! 2026 dependem do salário mínimo do ano: [`SALARIO_MINIMO`].

use serde::Serialize;

use crate::presumido::{Bloco, Linha, por_mes, r};
use crate::transicao::mes_extenso;
use crate::util::{parse_competencia, somar_meses};

/// Salário mínimo por ano, em centavos. 2026: R$ 1.621,00 (Decreto de dezembro de 2025, a confirmar).
/// Ano sem valor usa o último conhecido e avisa.
pub const SALARIO_MINIMO: [(i32, i64); 3] = [(2024, 141_200), (2025, 151_800), (2026, 162_100)];
/// Limite do ano e por mês de atividade, em centavos.
pub const LIMITE_ANO: i64 = 8_100_000;
pub const LIMITE_ANO_TAC: i64 = 25_160_000;
const ICMS: i64 = 100;
const ISS: i64 = 500;
/// CBS e IBS do DAS-MEI de 2027 em diante, em milésimos de real: R$ 0,994 + R$ 0,006 = R$ 1,00 (Res. CGSN
/// 140/2018, art. 101, IV, e Anexo XIII, na redação da Res. CGSN 190/2026, lidos no DOU em 29/12/2026).
pub const CBS_MEI_MILESIMOS: i64 = 994;
pub const IBS_MEI_MILESIMOS: i64 = 6;
/// Primeira competência com a CBS e o IBS no DAS-MEI. Leitura nossa, a confirmar: o art. 101, IV, vale
/// para todo o ano de 2027, embora a CBS e o IBS das outras empresas comecem em 1º/03/2027 (acordo no STF).
pub const CBS_MEI_DESDE: &str = "2027-01";
/// Multa mínima da DASN-SIMEI entregue com atraso.
const MULTA_MINIMA: i64 = 5_000;
/// Alíquota do Simples usada só para estimar o DAS do excesso até 20% (primeira faixa), em centésimos de ponto.
const COMPLEMENTAR_COMERCIO: i64 = 400;
const COMPLEMENTAR_SERVICO: i64 = 600;

/// Uma atividade do MEI: o que entra no DAS fixo.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Atividade {
    pub chave: &'static str,
    pub rotulo: &'static str,
    /// INSS em centésimos de ponto do salário mínimo (500 = 5%).
    pub inss_pontos: i64,
    pub icms: bool,
    pub iss: bool,
}

pub const ATIVIDADES: [Atividade; 4] = [
    Atividade { chave: "comercio_industria", rotulo: "Comércio ou indústria", inss_pontos: 500, icms: true, iss: false },
    Atividade { chave: "servicos", rotulo: "Serviços", inss_pontos: 500, icms: false, iss: true },
    Atividade { chave: "comercio_servicos", rotulo: "Comércio e serviços", inss_pontos: 500, icms: true, iss: true },
    Atividade { chave: "transportador_cargas", rotulo: "Transportador autônomo de cargas (MEI caminhoneiro)", inss_pontos: 1_200, icms: true, iss: false },
];

pub fn atividade(chave: &str) -> Option<&'static Atividade> {
    ATIVIDADES.iter().find(|a| a.chave == chave)
}

pub fn validar(chave: Option<&str>) -> Result<(), String> {
    match chave {
        Some(c) if atividade(c).is_none() => Err(format!("atividade do MEI desconhecida: {c}")),
        _ => Ok(()),
    }
}

/// O salário mínimo do ano e se ele é conhecido.
pub fn salario_minimo(ano: i32) -> (i64, bool) {
    match SALARIO_MINIMO.iter().find(|(a, _)| *a == ano) {
        Some((_, v)) => (*v, true),
        None => {
            let (_, v) = SALARIO_MINIMO.iter().rfind(|(a, _)| *a < ano).unwrap_or(&SALARIO_MINIMO[0]);
            (*v, false)
        }
    }
}

/// CBS + IBS do DAS-MEI da competência (AAAA-MM), em centavos: R$ 1,00 de 2027 em diante, para toda
/// atividade (o inciso IV do art. 101 não depende dela). As duas partes somam um real exato.
pub fn cbs_ibs(competencia: &str) -> i64 {
    if competencia >= CBS_MEI_DESDE { (CBS_MEI_MILESIMOS + IBS_MEI_MILESIMOS) / 10 } else { 0 }
}

/// O DAS-MEI do mês: (INSS, ICMS, ISS).
pub fn das(a: &Atividade, ano: i32) -> (i64, i64, i64) {
    let (sm, _) = salario_minimo(ano);
    ((sm * a.inss_pontos + 5_000) / 10_000, if a.icms { ICMS } else { 0 }, if a.iss { ISS } else { 0 })
}

/// O limite do ano: inteiro, ou proporcional aos meses desde a abertura quando ela cai no ano.
/// Devolve (limite, meses que contam).
pub fn limite(ano: i32, abertura: Option<&str>, tac: bool) -> (i64, u32) {
    let cheio = if tac { LIMITE_ANO_TAC } else { LIMITE_ANO };
    let meses = abertura.and_then(|d| parse_competencia(d.get(..7)?)).map_or(12, |(a, m)| match a.cmp(&ano) {
        std::cmp::Ordering::Less => 12,
        std::cmp::Ordering::Equal => 13 - m,
        std::cmp::Ordering::Greater => 0,
    });
    // arredondado ao centavo: R$ 251.600 ÷ 12 não é exato
    ((cheio * meses as i64 + 6) / 12, meses)
}

/// Onde a receita do ano está frente ao limite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Situacao {
    Dentro,
    /// 80% do limite ou mais.
    Perto,
    /// Passou, até 20% acima.
    Ate20,
    /// Passou mais de 20%.
    Acima20,
}

pub fn situacao(receita: i64, limite: i64) -> Situacao {
    if receita * 5 > limite * 6 {
        Situacao::Acima20
    } else if receita > limite {
        Situacao::Ate20
    } else if receita * 5 >= limite * 4 {
        Situacao::Perto
    } else {
        Situacao::Dentro
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Dasn {
    /// Ano declarado.
    pub ano: i32,
    /// AAAA-MM-DD.
    pub prazo: String,
    pub receita_centavos: i64,
    /// DAS-MEI dos meses de atividade do ano: base da multa por atraso.
    pub das_do_ano_centavos: i64,
    /// Multa se entregue até um mês depois do prazo (2%, mínimo R$ 50,00).
    pub multa_um_mes_centavos: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Estimativa {
    pub competencia: String,
    pub atividade: String,
    pub rotulo: String,
    pub inss_centavos: i64,
    pub icms_centavos: i64,
    pub iss_centavos: i64,
    /// CBS + IBS (R$ 1,00 de 2027 em diante; zero antes).
    pub cbs_ibs_centavos: i64,
    pub das_centavos: i64,
    pub salario_minimo_centavos: i64,
    /// AAAA-MM-DD: dia 20 do mês seguinte.
    pub vencimento: String,
    /// Receita de janeiro (ou da abertura) até a competência, sem as devoluções.
    pub receita_ano_centavos: i64,
    pub limite_centavos: i64,
    pub meses_no_limite: u32,
    pub situacao: Situacao,
    /// Quanto passou do limite (0 se não passou).
    pub excesso_centavos: i64,
    /// Estimativa do DAS sobre o excesso quando passou até 20%.
    pub das_excesso_centavos: Option<i64>,
    /// No ritmo da média dos meses com receita, quanto o ano fecha.
    pub projecao_ano_centavos: i64,
    pub dasn: Dasn,
    pub blocos: Vec<Bloco>,
    pub avisos: Vec<String>,
    pub premissas: Vec<String>,
}

pub struct Insumos<'a> {
    pub competencia: &'a str,
    pub atividade: &'a str,
    /// AAAA-MM-DD, do cadastro.
    pub abertura: Option<&'a str>,
    /// Totais por categoria do ano até a competência (mesma forma do Presumido).
    pub linhas: &'a [Linha],
}

fn pct(pontos: i64) -> String {
    crate::presumido::p(pontos)
}

pub fn calcular(i: &Insumos) -> Result<Estimativa, String> {
    let Some((ano, mes)) = parse_competencia(i.competencia) else { return Err("competência inválida; use AAAA-MM".into()) };
    let a = atividade(i.atividade).ok_or_else(|| format!("atividade do MEI desconhecida: {}", i.atividade))?;
    let tac = a.chave == "transportador_cargas";
    let (sm, sm_conhecido) = salario_minimo(ano);
    let (inss, icms, iss) = das(a, ano);
    let cbs_ibs = cbs_ibs(i.competencia);
    let total = inss + icms + iss + cbs_ibs;
    let mut avisos = Vec::new();
    if !sm_conhecido {
        avisos.push(format!("O salário mínimo de {ano} ainda não está na conta: usamos {}. O DAS muda quando o novo valor sair.", r(sm)));
    }

    // ── DAS do mês ──
    let mut passos = vec![format!("INSS: {} do salário mínimo de {} = {}.", pct(a.inss_pontos), r(sm), r(inss))];
    if icms > 0 {
        passos.push(format!("ICMS (comércio, indústria ou transporte): {}.", r(icms)));
    }
    if iss > 0 {
        passos.push(format!("ISS (serviços): {}.", r(iss)));
    }
    if cbs_ibs > 0 {
        passos.push(format!(
            "CBS de R$ 0,994 + IBS de R$ 0,006 = {}, para toda atividade, de 2027 em diante (Res. CGSN 140/2018, art. 101, IV, e Anexo XIII, na redação da Res. CGSN 190/2026).",
            r(cbs_ibs)
        ));
        avisos.push("CBS e IBS no DAS-MEI (a confirmar): a conta põe o R$ 1,00 desde janeiro de 2027, pela Res. CGSN 190/2026. A CBS e o IBS das outras empresas começam em 1º/03/2027 (acordo no STF); se o do MEI também começar em março, o DAS de janeiro e fevereiro de 2027 fica R$ 1,00 menor. Como a guia arredonda cada parte (R$ 0,994 e R$ 0,006) não foi lido; o total de R$ 1,00 é exato.".into());
    }
    let vencimento = somar_meses(i.competencia, 1).map(|m| format!("{m}-20")).unwrap_or_default();
    passos.push(format!("DAS-MEI de {}: {} = {}. Vence em 20/{}. O valor é fixo: não depende da receita do mês.", mes_extenso(i.competencia), [inss, icms, iss, cbs_ibs].iter().filter(|v| **v > 0).map(|v| r(*v)).collect::<Vec<_>>().join(" + "), r(total), vencimento.get(5..7).unwrap_or_default().to_string() + "/" + vencimento.get(..4).unwrap_or_default()));
    let mut blocos = vec![Bloco { titulo: "DAS-MEI do mês".into(), passos }];

    // ── limite do ano ──
    let (lim, meses_lim) = limite(ano, i.abertura, tac);
    if meses_lim == 0 || i.abertura.and_then(|d| d.get(..7)).is_some_and(|d| d > i.competencia) {
        return Err("a competência é anterior à abertura da empresa".into());
    }
    let inicio = format!("{ano}-{:02}", 13 - meses_lim);
    let meses = por_mes(i.linhas);
    let do_ano: Vec<(&str, i64)> = meses.iter().filter(|(m, _)| **m >= inicio.as_str() && **m <= i.competencia && m.starts_with(&ano.to_string())).map(|(m, v)| (*m, v.liquida())).collect();
    let receita: i64 = do_ano.iter().map(|(_, v)| v).sum();
    let decorridos = (mes as i64 - (13 - meses_lim as i64) + 1).max(1);
    let projecao = receita + receita * (12 - mes as i64) / decorridos;
    let sit = situacao(receita, lim);
    let excesso = (receita - lim).max(0);
    let mut passos = Vec::new();
    passos.push(if meses_lim < 12 {
        format!("Limite de {ano}: a empresa abriu em {}, então são {meses_lim} meses × {} = {}.", mes_extenso(&inicio), r((if tac { LIMITE_ANO_TAC } else { LIMITE_ANO }) / 12), r(lim))
    } else {
        format!("Limite de {ano}: {}.", r(lim))
    });
    passos.push(format!("Receita de {} a {}: {} ({}% do limite).", mes_extenso(&inicio).split(' ').next().unwrap_or_default(), mes_extenso(i.competencia), r(receita), if lim > 0 { receita * 100 / lim } else { 0 }));
    let mut das_excesso = None;
    match sit {
        Situacao::Dentro => passos.push(format!("Dentro do limite: faltam {} para chegar a ele.", r(lim - receita))),
        Situacao::Perto => {
            passos.push(format!("Perto do limite: faltam {}.", r(lim - receita)));
            avisos.push(format!("A receita já passou de 80% do limite de {ano}. Combine com o cliente o que fazer antes de passar."));
        }
        Situacao::Ate20 => {
            let aliq = if a.iss && !a.icms { COMPLEMENTAR_SERVICO } else { COMPLEMENTAR_COMERCIO };
            let v = (excesso * aliq + 5_000) / 10_000;
            das_excesso = Some(v);
            passos.push(format!("Passou do limite em {} (até 20%). A empresa segue MEI até dezembro e sai em 1º de janeiro de {}.", r(excesso), ano + 1));
            passos.push(format!("Imposto sobre o excesso, pelo Simples, no vencimento do DAS de janeiro: {} × {} = {} (estimativa pela 1ª faixa).", r(excesso), pct(aliq), r(v)));
            avisos.push(format!("Passou do limite do MEI em até 20%: a empresa vira microempresa no Simples em 1º de janeiro de {}. Avise o cliente e planeje o novo regime.", ano + 1));
        }
        Situacao::Acima20 => {
            passos.push(format!("Passou do limite em {}, mais de 20%. A empresa sai do MEI desde {} e recolhe pelo Simples todos os meses desde então, abatendo o DAS-MEI pago.", r(excesso), mes_extenso(&inicio)));
            avisos.push("Passou mais de 20% do limite do MEI: o desenquadramento volta ao início do ano (ou à abertura). O DAS de cada mês precisa ser refeito pelo Simples. Fale com o cliente já.".into());
        }
    }
    if matches!(sit, Situacao::Dentro | Situacao::Perto) && projecao > lim && mes < 12 {
        passos.push(format!("No ritmo de {} por mês, o ano fecha em cerca de {}, acima do limite.", r(receita / decorridos), r(projecao)));
        avisos.push(format!("No ritmo atual, a receita passa do limite do MEI antes de dezembro (projeção de {}).", r(projecao)));
    }
    blocos.push(Bloco { titulo: "Limite do ano".into(), passos });

    // ── DASN-SIMEI ──
    let das_ano = total * meses_lim as i64;
    let multa = (das_ano * 2 / 100).max(MULTA_MINIMA);
    let dasn = Dasn { ano, prazo: format!("{}-05-31", ano + 1), receita_centavos: receita, das_do_ano_centavos: das_ano, multa_um_mes_centavos: multa };
    blocos.push(Bloco {
        titulo: "Declaração anual (DASN-SIMEI)".into(),
        passos: vec![
            format!("A declaração de {ano} vai até 31/05/{}, com a receita do ano inteiro (até agora, {}).", ano + 1, r(receita)),
            format!("Atraso: 2% ao mês sobre os tributos declarados ({} = {} meses × {}), até 20%, com mínimo de {}. Um mês de atraso: {}.", r(das_ano), meses_lim, r(total), r(MULTA_MINIMA), r(multa)),
        ],
    });

    let premissas = vec![
        "Estimativa para planejar, a confirmar pelo contador. A guia oficial sai do PGMEI.".to_string(),
        "Receita = receita bruta lançada menos devoluções. O limite conta tudo o que a empresa faturou, com ou sem nota.".into(),
        "O MEI pode ter um empregado, com salário mínimo ou o piso da categoria; os encargos dele não estão nesta conta.".into(),
        "Reforma tributária: o MEI segue no DAS fixo; de 2027 em diante ele soma R$ 1,00 de CBS e IBS (Res. CGSN 190/2026; o mês de início está a confirmar).".into(),
    ];
    Ok(Estimativa {
        competencia: i.competencia.into(),
        atividade: a.chave.into(),
        rotulo: a.rotulo.into(),
        inss_centavos: inss,
        icms_centavos: icms,
        iss_centavos: iss,
        cbs_ibs_centavos: cbs_ibs,
        das_centavos: total,
        salario_minimo_centavos: sm,
        vencimento,
        receita_ano_centavos: receita,
        limite_centavos: lim,
        meses_no_limite: meses_lim,
        situacao: sit,
        excesso_centavos: excesso,
        das_excesso_centavos: das_excesso,
        projecao_ano_centavos: projecao,
        dasn,
        blocos,
        avisos,
        premissas,
    })
}

/// O que a tela mostra: as atividades, a escolhida e a conta (`None` sem atividade).
#[derive(Debug, Clone, Serialize)]
pub struct Painel {
    pub opcoes: &'static [Atividade],
    pub atividade: Option<String>,
    pub estimativa: Option<Estimativa>,
}

pub fn painel(i: &Insumos) -> Result<Painel, String> {
    parse_competencia(i.competencia).ok_or("competência inválida; use AAAA-MM")?;
    let estimativa = if i.atividade.is_empty() { None } else { Some(calcular(i)?) };
    Ok(Painel { opcoes: &ATIVIDADES, atividade: (!i.atividade.is_empty()).then(|| i.atividade.to_string()), estimativa })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn venda(mes: &str, centavos: i64) -> Linha {
        Linha { mes: mes.into(), tipo: "receita".into(), grupo: "receita_bruta".into(), categoria: "Vendas".into(), centavos }
    }
    fn conta(comp: &str, ativ: &str, abertura: Option<&str>, linhas: &[Linha]) -> Estimativa {
        calcular(&Insumos { competencia: comp, atividade: ativ, abertura, linhas }).unwrap()
    }

    #[test]
    fn das_fixo_por_atividade_em_2026() {
        // 5% de R$ 1.621,00 = R$ 81,05
        let c = conta("2026-05", "comercio_industria", None, &[]);
        assert_eq!((c.inss_centavos, c.icms_centavos, c.iss_centavos, c.das_centavos), (8_105, 100, 0, 8_205));
        assert_eq!(conta("2026-05", "servicos", None, &[]).das_centavos, 8_605);
        assert_eq!(conta("2026-05", "comercio_servicos", None, &[]).das_centavos, 8_705);
        // caminhoneiro: 12% = R$ 194,52 + ICMS
        assert_eq!(conta("2026-05", "transportador_cargas", None, &[]).das_centavos, 19_552);
        assert_eq!(c.vencimento, "2026-06-20");
        // 2025: salário mínimo de R$ 1.518,00
        assert_eq!(conta("2025-12", "servicos", None, &[]).das_centavos, 7_590 + 500);
        assert_eq!(conta("2026-12", "servicos", None, &[]).vencimento, "2027-01-20");
    }

    /// De 2027 em diante o DAS-MEI soma CBS de R$ 0,994 e IBS de R$ 0,006 (Res. CGSN 140/2018, art. 101,
    /// IV, e Anexo XIII, na redação da Res. CGSN 190/2026): R$ 1,00 a mais para toda atividade.
    #[test]
    fn cbs_e_ibs_somam_um_real_de_2027_em_diante() {
        assert_eq!(cbs_ibs("2026-12"), 0);
        assert_eq!(cbs_ibs("2027-01"), 100);
        assert_eq!(cbs_ibs("2030-06"), 100);
        // serviços em 01/2027, ainda com o salário mínimo de 2026: 81,05 + 5,00 + 1,00 = 87,05
        let c = conta("2027-01", "servicos", None, &[]);
        assert_eq!((c.cbs_ibs_centavos, c.das_centavos), (100, 8_705));
        assert!(c.blocos[0].passos.iter().any(|p| p.contains("CBS de R$ 0,994 + IBS de R$ 0,006 = R$ 1,00") && p.contains("art. 101, IV")), "{:?}", c.blocos[0].passos);
        assert!(c.avisos.iter().any(|a| a.contains("a confirmar") && a.contains("1º/03/2027")));
        // caminhoneiro: 194,52 + 1,00 de ICMS + 1,00 de CBS e IBS
        assert_eq!(conta("2027-05", "transportador_cargas", None, &[]).das_centavos, 19_652);
        // dezembro de 2026 não muda
        let c = conta("2026-12", "servicos", None, &[]);
        assert_eq!((c.cbs_ibs_centavos, c.das_centavos), (0, 8_605));
        assert!(!c.avisos.iter().any(|a| a.contains("CBS")));
        // a DASN de 2027 soma o R$ 1,00 dos 12 meses
        assert_eq!(conta("2027-03", "servicos", None, &[]).dasn.das_do_ano_centavos, 8_705 * 12);
    }

    #[test]
    fn ano_sem_salario_minimo_usa_o_ultimo_e_avisa() {
        let c = conta("2027-02", "servicos", None, &[]);
        assert_eq!(c.salario_minimo_centavos, 162_100);
        assert!(c.avisos.iter().any(|a| a.contains("salário mínimo de 2027")));
    }

    #[test]
    fn limite_proporcional_aos_meses_desde_a_abertura() {
        assert_eq!(limite(2026, None, false), (8_100_000, 12));
        assert_eq!(limite(2026, Some("2025-03-10"), false), (8_100_000, 12));
        // abriu em julho: julho a dezembro = 6 × R$ 6.750 = R$ 40.500
        assert_eq!(limite(2026, Some("2026-07-31"), false), (4_050_000, 6));
        assert_eq!(limite(2026, Some("2026-12-01"), false), (675_000, 1));
        assert_eq!(limite(2026, Some("2026-01-01"), false), (8_100_000, 12));
        assert_eq!(limite(2026, Some("2027-01-01"), false).1, 0);
        // caminhoneiro: R$ 251.600 ÷ 12 × 5 = R$ 104.833,33
        assert_eq!(limite(2026, Some("2026-08-02"), true), (10_483_333, 5));
    }

    #[test]
    fn fronteiras_do_limite() {
        let lim = 4_050_000;
        assert_eq!(situacao(lim, lim), Situacao::Perto, "exatamente no limite ainda é dentro (perto)");
        assert_eq!(situacao(lim + 1, lim), Situacao::Ate20);
        assert_eq!(situacao(lim * 6 / 5, lim), Situacao::Ate20, "exatamente 20% acima ainda é até 20%");
        assert_eq!(situacao(lim * 6 / 5 + 1, lim), Situacao::Acima20);
        assert_eq!(situacao(lim * 4 / 5, lim), Situacao::Perto);
        assert_eq!(situacao(lim * 4 / 5 - 1, lim), Situacao::Dentro);
    }

    #[test]
    fn mei_aberto_em_julho_no_limite_proporcional() {
        let abertura = Some("2026-07-15");
        // exatamente R$ 40.500 de julho a novembro: no limite, sem excesso
        let no_limite = [venda("2026-07", 810_000), venda("2026-08", 810_000), venda("2026-09", 810_000), venda("2026-10", 810_000), venda("2026-11", 810_000)];
        let c = conta("2026-11", "servicos", abertura, &no_limite);
        assert_eq!((c.receita_ano_centavos, c.limite_centavos, c.excesso_centavos), (4_050_000, 4_050_000, 0));
        assert_eq!(c.situacao, Situacao::Perto);
        assert!(c.das_excesso_centavos.is_none());
        // receita antes da abertura (lançamento errado) não conta
        let mut com_antes = no_limite.to_vec();
        com_antes.push(venda("2026-06", 100_000));
        assert_eq!(conta("2026-11", "servicos", abertura, &com_antes).receita_ano_centavos, 4_050_000);
        // R$ 1.000 a mais: até 20%, DAS do excesso a 6% (serviço)
        let mut mais = no_limite.to_vec();
        mais.push(venda("2026-11", 100_000));
        let c = conta("2026-11", "servicos", abertura, &mais);
        assert_eq!((c.situacao, c.excesso_centavos, c.das_excesso_centavos), (Situacao::Ate20, 100_000, Some(6_000)));
        assert!(c.avisos.iter().any(|a| a.contains("1º de janeiro de 2027")));
        // mais de 20%: desenquadramento desde a abertura
        mais.push(venda("2026-11", 10_000_000));
        let c = conta("2026-11", "servicos", abertura, &mais);
        assert_eq!(c.situacao, Situacao::Acima20);
        assert!(c.blocos[1].passos.iter().any(|p| p.contains("desde julho de 2026")));
    }

    #[test]
    fn projecao_avisa_antes_de_estourar() {
        // R$ 7.000 por mês até junho: R$ 42.000, no ritmo fecha em R$ 84.000
        let linhas: Vec<Linha> = (1..=6).map(|m| venda(&format!("2026-{m:02}"), 700_000)).collect();
        let c = conta("2026-06", "comercio_industria", None, &linhas);
        assert_eq!((c.situacao, c.projecao_ano_centavos), (Situacao::Dentro, 8_400_000));
        assert!(c.avisos.iter().any(|a| a.contains("No ritmo atual")));
    }

    #[test]
    fn dasn_prazo_e_multa_minima() {
        let c = conta("2026-12", "servicos", Some("2026-10-01"), &[venda("2026-10", 100_000)]);
        assert_eq!(c.dasn.prazo, "2027-05-31");
        assert_eq!(c.dasn.das_do_ano_centavos, 3 * 8_605);
        assert_eq!(c.dasn.multa_um_mes_centavos, 5_000, "2% de R$ 258,15 fica abaixo do mínimo de R$ 50");
    }

    #[test]
    fn atividade_e_competencia_invalidas() {
        assert!(calcular(&Insumos { competencia: "2026-05", atividade: "x", abertura: None, linhas: &[] }).is_err());
        assert!(calcular(&Insumos { competencia: "2026-05", atividade: "servicos", abertura: Some("2026-08-01"), linhas: &[] }).is_err());
        assert!(validar(Some("x")).is_err() && validar(None).is_ok() && validar(Some("servicos")).is_ok());
        assert!(painel(&Insumos { competencia: "2026-05", atividade: "", abertura: None, linhas: &[] }).unwrap().estimativa.is_none());
    }
}
