//! Estimativa do Lucro Presumido, passo a passo: IRPJ e CSLL do trimestre, PIS/Cofins
//! cumulativos de cada mês até [`crate::transicao::ULTIMA_COMPETENCIA`] e, depois, a CBS.
//!
//! - Base do IRPJ e da CSLL = receita bruta × percentual de presunção da atividade
//!   (Lei 9.249/1995, arts. 15 e 20) + outras receitas, inteiras.
//! - IRPJ = 15% da base + 10% do que passa de R$ 20 mil por mês do período; CSLL = 9%.
//! - LC 224/2025: na parte da receita acima de R$ 1,25 milhão no trimestre, o percentual de
//!   presunção sobe 10% (32% vira 35,2%). IRPJ desde janeiro de 2026, CSLL desde abril.
//!   A LC 239/2026 dobra o acréscimo para 20% (32% vira 38,4%): IRPJ desde janeiro de 2027, CSLL
//!   desde março de 2027. No quarto trimestre a conta é refeita pelo limite do ano (IN RFB 2.305/2025, na redação da
//!   2.306/2026).
//!
//! A atividade é escolha do escritório; o motor não deduz do CNAE. É uma ESTIMATIVA: abate as
//! retenções na fonte (regra 54), soma o ISS com a alíquota informada (regra 55) e não trata ICMS
//! nem folha. Regras 40 a 43 e 54 a 57 de docs/piloto/regras-para-validar.md, a confirmar por um contador.
//!
//! [`calcular`] não depende do regime cadastrado: serve também para comparar com o Simples.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::reforma::Parametros;
use crate::simples::{brl, e_devolucao_de_venda, e_folha};
use crate::transicao::{CUMULATIVO, ORIGEM_DA_DATA, ULTIMA_COMPETENCIA, mes_extenso};
use crate::util::{normalizar_texto, parse_competencia, somar_meses};

// Percentuais em centésimos de ponto (1.500 = 15%): a conta é toda em inteiros.
const IRPJ: i64 = 1_500;
const ADICIONAL: i64 = 1_000;
const CSLL: i64 = 900;
/// O adicional do IRPJ incide sobre a base que passa disto, por mês do período (R$ 20 mil).
const ISENTO_ADICIONAL_MES: i64 = 2_000_000;
/// LC 224/2025: receita do trimestre acima da qual a presunção sobe 10% (R$ 5 milhões ÷ 4).
pub(crate) const LIMITE_TRIMESTRE: i64 = 125_000_000;
/// Só serviços e até isto no ano: a lei permite 16% no IRPJ (Lei 9.250/1995, art. 40). A tela avisa.
const SERVICO_PEQUENO_ANO: i64 = 12_000_000;

/// Uma atividade e os percentuais de presunção dela, em centésimos de ponto.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Atividade {
    pub chave: &'static str,
    pub rotulo: &'static str,
    #[serde(rename = "presuncao_irpj_pontos")]
    pub irpj: i64,
    #[serde(rename = "presuncao_csll_pontos")]
    pub csll: i64,
}

const COMBUSTIVEIS: &str = "combustiveis";
const SERVICOS: &str = "servicos";

pub const ATIVIDADES: [Atividade; 7] = [
    Atividade { chave: "comercio_industria", rotulo: "Comércio ou indústria", irpj: 800, csll: 1_200 },
    Atividade { chave: SERVICOS, rotulo: "Serviços em geral", irpj: 3_200, csll: 3_200 },
    Atividade { chave: "transporte_carga", rotulo: "Transporte de cargas", irpj: 800, csll: 1_200 },
    Atividade { chave: "transporte_passageiros", rotulo: "Transporte de passageiros", irpj: 1_600, csll: 1_200 },
    Atividade { chave: "hospitalar", rotulo: "Serviços hospitalares", irpj: 800, csll: 1_200 },
    Atividade { chave: COMBUSTIVEIS, rotulo: "Revenda de combustíveis", irpj: 160, csll: 1_200 },
    Atividade { chave: "obra_com_material", rotulo: "Obra por empreitada com todo o material", irpj: 800, csll: 1_200 },
];

pub fn atividade(chave: &str) -> Option<&'static Atividade> {
    ATIVIDADES.iter().find(|a| a.chave == chave)
}

/// A atividade escolhida e a parte da receita que é dela (10.000 = 100%).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parte {
    pub atividade: String,
    pub parte_pontos: i64,
}

/// Confere a escolha do escritório: atividades conhecidas, sem repetir, somando 100%.
/// Lista vazia vale: é "não informado".
pub fn validar(partes: &[Parte]) -> Result<(), String> {
    let mut vistas = BTreeSet::new();
    for p in partes {
        if atividade(&p.atividade).is_none() {
            return Err(format!("atividade desconhecida: {}", p.atividade));
        }
        if !vistas.insert(&p.atividade) {
            return Err("a mesma atividade foi informada duas vezes".into());
        }
        if !(1..=10_000).contains(&p.parte_pontos) {
            return Err("a parte de cada atividade deve ficar entre 0,01% e 100%".into());
        }
    }
    if !partes.is_empty() && partes.iter().map(|p| p.parte_pontos).sum::<i64>() != 10_000 {
        return Err("as partes da receita precisam somar 100%".into());
    }
    Ok(())
}

/// O total de uma categoria num mês, como sai da base ou do livro.
#[derive(Debug, Clone)]
pub struct Linha {
    pub mes: String,
    /// receita | despesa
    pub tipo: String,
    pub grupo: String,
    pub categoria: String,
    pub centavos: i64,
}

/// O que a conta usa de um mês, em centavos.
#[derive(Debug, Clone, Default)]
pub(crate) struct Mes {
    receita: i64,
    devolucoes: i64,
    /// Receitas financeiras e outras: entram inteiras na base.
    outras: i64,
    sem_grupo: i64,
    /// Compras que dão crédito de CBS.
    compras: i64,
    /// O que os clientes retiveram na fonte e se abate do imposto (regra 40-A).
    pub(crate) retido: Retido,
    /// CSRF/PCC sem a parte de cada imposto: não se abate, vira aviso.
    retido_conjunto: i64,
}

/// Retenções na fonte de um período, por imposto, em centavos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Retido {
    #[serde(rename = "irpj_centavos")]
    pub irpj: i64,
    #[serde(rename = "csll_centavos")]
    pub csll: i64,
    #[serde(rename = "pis_cofins_centavos")]
    pub pis_cofins: i64,
    #[serde(rename = "iss_centavos")]
    pub iss: i64,
}

impl Retido {
    fn somar(&mut self, o: &Retido) {
        self.irpj += o.irpj;
        self.csll += o.csll;
        self.pis_cofins += o.pis_cofins;
        self.iss += o.iss;
    }
}

/// A conta é de imposto retido na fonte? Devolve onde ele se abate. "IRRF", "IR retido", "CSLL retida",
/// "PIS retido", "Cofins retida", "ISS retido". A retenção conjunta (CSRF, PCC, 4,65%) vem sem a parte de
/// cada imposto e fica fora, com aviso.
pub(crate) fn retencao(categoria: &str) -> Option<&'static str> {
    let n = normalizar_texto(categoria);
    let palavras: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let tem = |w: &[&str]| palavras.iter().any(|p| w.contains(p));
    let retida = n.contains("retid") || n.contains("retenc") || tem(&["irrf"]);
    if !retida || n.contains("parcelament") || n.contains("multa") || n.contains("juros") {
        return None;
    }
    if tem(&["csrf", "pcc"]) || (tem(&["csll"]) && tem(&["pis", "cofins"])) {
        return Some("conjunta");
    }
    if tem(&["csll"]) {
        Some("csll")
    } else if tem(&["pis", "cofins"]) {
        Some("pis_cofins")
    } else if tem(&["iss", "issqn"]) {
        Some("iss")
    } else if tem(&["ir", "irpj", "irrf"]) {
        Some("irpj")
    } else {
        None
    }
}

impl Mes {
    /// Receita bruta do mês já sem as devoluções, nunca abaixo de zero.
    pub(crate) fn liquida(&self) -> i64 {
        (self.receita - self.devolucoes).max(0)
    }
    pub(crate) fn sem_grupo(&self) -> i64 {
        self.sem_grupo
    }
    /// CBS do mês: (débito sobre a receita, crédito das compras).
    pub(crate) fn cbs(&self, cbs: i64) -> (i64, i64) {
        (vezes(self.liquida(), cbs), vezes(self.compras, cbs))
    }
}

/// O adicional do IRPJ de uma base, com o limite de `meses` meses.
pub(crate) fn adicional(base: i64, meses: i64) -> i64 {
    vezes((base - meses * ISENTO_ADICIONAL_MES).max(0), ADICIONAL)
}

/// PIS (0,65%) + Cofins (3%) cumulativos sobre uma receita.
pub(crate) fn pis_cofins(receita: i64) -> i64 {
    vezes(receita, pontos(CUMULATIVO))
}

/// A atividade paga ISS (serviço) ou ICMS (venda de mercadoria e transporte)?
pub fn paga_iss(chave: &str) -> bool {
    matches!(chave, SERVICOS | "hospitalar" | "obra_com_material")
}

pub(crate) fn por_mes(linhas: &[Linha]) -> BTreeMap<&str, Mes> {
    let mut meses: BTreeMap<&str, Mes> = BTreeMap::new();
    for l in linhas {
        let m = meses.entry(&l.mes).or_default();
        if let Some(onde) = retencao(&l.categoria) {
            match onde {
                "irpj" => m.retido.irpj += l.centavos,
                "csll" => m.retido.csll += l.centavos,
                "pis_cofins" => m.retido.pis_cofins += l.centavos,
                "iss" => m.retido.iss += l.centavos,
                _ => m.retido_conjunto += l.centavos,
            }
            continue;
        }
        match (l.tipo.as_str(), l.grupo.as_str()) {
            ("receita", "receita_bruta") => m.receita += l.centavos,
            ("receita", "receitas_financeiras" | "outras_receitas") => m.outras += l.centavos,
            ("receita", "nao_classificado") => m.sem_grupo += l.centavos,
            ("despesa", "deducoes") if e_devolucao_de_venda(&l.categoria) => m.devolucoes += l.centavos,
            // a mesma regra de compras com crédito da transição e do simulador da reforma
            ("despesa", "custos" | "despesas_operacionais" | "outras_despesas") if !e_folha(&l.categoria) => m.compras += l.centavos,
            _ => {}
        }
    }
    meses
}

#[derive(Debug, Clone)]
pub struct Insumos<'a> {
    /// A conta vai do início do trimestre até este mês.
    pub competencia: &'a str,
    pub regime: Option<&'a str>,
    pub atividades: &'a [Parte],
    /// Totais por categoria, de janeiro do ano até a competência.
    pub linhas: &'a [Linha],
    /// O primeiro mês com lançamento na base: antes dele não há dado, e não "receita zero".
    pub primeiro_mes: Option<&'a str>,
    /// AAAA-MM-DD: o mês em curso ainda recebe lançamentos, então o trimestre dele não fechou.
    pub hoje: &'a str,
    pub parametros: Parametros,
    /// ISS do município sobre a receita de serviços, em centésimos de ponto (2% a 5%).
    /// `None` = não informado: a conta avisa e não estima o ISS.
    pub iss_pontos: Option<i64>,
}

/// A receita de uma atividade no trimestre e a base que ela gera, em centavos.
#[derive(Debug, Clone, Serialize)]
pub struct ReceitaDaAtividade {
    pub atividade: String,
    pub rotulo: String,
    pub receita_centavos: i64,
    pub presuncao_irpj_pontos: i64,
    pub presuncao_csll_pontos: i64,
    pub base_irpj_centavos: i64,
    pub base_csll_centavos: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Trimestral {
    pub base_centavos: i64,
    pub imposto_centavos: i64,
    /// Só no IRPJ.
    pub adicional_centavos: i64,
    /// O que sai no quarto trimestre pelo limite do ano (LC 224/2025).
    pub ajuste_centavos: i64,
    /// O imposto devido no trimestre, antes das retenções.
    pub total_centavos: i64,
    /// Retido na fonte pelos clientes no trimestre (abate do imposto).
    pub retido_centavos: i64,
    /// total − retido, nunca abaixo de zero: o que vai na guia.
    pub a_pagar_centavos: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Mensal {
    pub competencia: String,
    pub receita_centavos: i64,
    /// "PIS/Cofins" ou "CBS".
    pub tributo: &'static str,
    /// `None` = o motor não estima (CBS de quem revende combustíveis).
    pub centavos: Option<i64>,
    /// PIS e Cofins retidos na fonte no mês (só até a CBS).
    pub retido_centavos: i64,
    /// centavos − retido, nunca abaixo de zero.
    pub a_pagar_centavos: Option<i64>,
    /// ISS do mês já sem o retido. `None` = não é serviço ou falta a alíquota do município.
    pub iss_centavos: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Bloco {
    pub titulo: String,
    pub passos: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Estimativa {
    pub competencia: String,
    /// "4º trimestre de 2026".
    pub trimestre: String,
    /// "outubro a novembro de 2026".
    pub periodo: String,
    /// A competência é o último mês do trimestre e já terminou.
    pub completo: bool,
    /// Receita bruta do período, já sem as devoluções.
    pub receita_centavos: i64,
    pub outras_receitas_centavos: i64,
    pub atividades: Vec<ReceitaDaAtividade>,
    pub irpj: Trimestral,
    pub csll: Trimestral,
    pub meses: Vec<Mensal>,
    /// IRPJ + CSLL + PIS/Cofins ou CBS devidos, antes das retenções e sem o ISS. É a base da comparação de regimes.
    pub total_centavos: i64,
    /// Retenções na fonte do período, por imposto.
    pub retido: Retido,
    /// ISS do período, já sem o retido (`None` = sem serviço ou sem alíquota).
    pub iss_centavos: Option<i64>,
    /// O que vai nas guias: federais menos o retido, mais o ISS.
    pub a_pagar_centavos: i64,
    pub blocos: Vec<Bloco>,
    pub premissas: Vec<String>,
    pub avisos: Vec<String>,
}

pub(crate) fn r(c: i64) -> String {
    brl(c as f64 / 100.0)
}

/// 3.520 → "35,2%".
pub(crate) fn p(pontos: i64) -> String {
    let s = format!("{},{:02}", pontos / 100, pontos % 100);
    format!("{}%", s.trim_end_matches('0').trim_end_matches(','))
}

pub(crate) fn pontos(fracao: f64) -> i64 {
    (fracao * 10_000.0).round() as i64
}

/// `centavos × pontos`, arredondado ao centavo.
pub(crate) fn vezes(centavos: i64, pontos: i64) -> i64 {
    ((centavos as i128 * pontos as i128 + 5_000) / 10_000) as i64
}

/// Reparte um valor pelas atividades; a última leva o arredondamento, então a soma é exata.
pub(crate) fn repartir(total: i64, partes: &[Parte]) -> Vec<i64> {
    let mut resta = total;
    let mut v: Vec<i64> = partes
        .iter()
        .map(|x| {
            let c = vezes(total, x.parte_pontos).min(resta);
            resta -= c;
            c
        })
        .collect();
    if let Some(u) = v.last_mut() {
        *u += resta;
    }
    v
}

#[derive(Clone, Copy, PartialEq)]
enum Imposto {
    Irpj,
    Csll,
}

impl Imposto {
    fn nome(self) -> &'static str {
        if self == Imposto::Irpj { "IRPJ" } else { "CSLL" }
    }
    fn presuncao(self, a: &Atividade) -> i64 {
        if self == Imposto::Irpj { a.irpj } else { a.csll }
    }
    /// O primeiro trimestre do ano em que o acréscimo da LC 224/2025 vale (`None` = não vale).
    fn acrescimo_desde(self, ano: i32) -> Option<u32> {
        match (ano, self) {
            (..=2025, _) => None,
            // noventena: a CSLL só a partir de abril de 2026
            (2026, Imposto::Csll) => Some(2),
            _ => Some(1),
        }
    }
    /// Quanto da receita do trimestre já tem o acréscimo de 20% da LC 239/2026 (o resto, 10%).
    fn receita_a_20(self, t: &Tri) -> i64 {
        match (t.ano, t.n, self) {
            (..=2026, ..) => 0,
            // noventena: a CSLL só a partir de março; a lei não diz como dividir o trimestre
            (2027, 1, Imposto::Csll) => t.marco.clamp(0, t.receita),
            _ => t.receita,
        }
    }
    /// (imposto, adicional)
    fn sobre(self, base: i64) -> (i64, i64) {
        match self {
            Imposto::Irpj => (vezes(base, IRPJ), adicional(base, 3)),
            Imposto::Csll => (vezes(base, CSLL), 0),
        }
    }
}

/// Um trimestre do ano: receita bruta líquida, a parte do terceiro mês e outras receitas.
#[derive(Clone, Copy, Default)]
struct Tri {
    ano: i32,
    n: u32,
    /// Receita do último mês do trimestre; só é usada no primeiro (março).
    marco: i64,
    receita: i64,
    outras: i64,
}

/// A base presumida de uma atividade no trimestre.
struct Base {
    receita: i64,
    /// Receita no percentual com 10% de acréscimo.
    a_10: i64,
    /// Receita no percentual com 20% de acréscimo.
    a_20: i64,
    base: i64,
}

/// A base de cada atividade, com `acima` da receita no percentual aumentado. Quando o trimestre
/// tem os dois acréscimos, o excedente se divide na proporção da receita dos meses.
fn bases(i: Imposto, t: &Tri, acima: i64, partes: &[Parte]) -> Vec<Base> {
    let nova = i.receita_a_20(t);
    repartir(t.receita, partes)
        .into_iter()
        .zip(repartir(acima, partes))
        .zip(partes)
        .map(|((receita, ac), x)| {
            let ac = ac.min(receita);
            let a_20 = if t.receita > 0 { ((ac as i128 * nova as i128 + t.receita as i128 / 2) / t.receita as i128) as i64 } else { 0 };
            let a_10 = ac - a_20;
            let pr = atividade(&x.atividade).map(|a| i.presuncao(a)).unwrap_or(0);
            Base { receita, a_10, a_20, base: vezes(receita - ac, pr) + vezes(a_10, pr * 11 / 10) + vezes(a_20, pr * 12 / 10) }
        })
        .collect()
}

fn imposto_do_tri(i: Imposto, t: Tri, acima: i64, partes: &[Parte]) -> i64 {
    let base = bases(i, &t, acima, partes).iter().map(|b| b.base).sum::<i64>() + t.outras;
    let (a, b) = i.sobre(base);
    a + b
}

/// As leis do acréscimo da presunção que valem no ano.
fn leis(ano: i32) -> &'static str {
    if ano >= 2027 { "LC 224/2025 e LC 239/2026" } else { "LC 224/2025" }
}

/// O acerto do quarto trimestre pelo limite do ano: (receita acima no trimestre, a deduzir, passos).
fn acerto_do_ano(i: Imposto, tris: &[Tri; 4], desde: u32, partes: &[Parte]) -> (i64, i64, Vec<String>) {
    let validos = &tris[desde as usize - 1..];
    let acima = |t: &Tri| (t.receita - LIMITE_TRIMESTRE).max(0);
    let (quarto, antes) = (&validos[validos.len() - 1], &validos[..validos.len() - 1]);
    let soma_antes: i64 = antes.iter().map(acima).sum();
    if soma_antes + acima(quarto) == 0 {
        return (0, 0, vec![]);
    }
    let limite = LIMITE_TRIMESTRE * validos.len() as i64;
    let receita: i64 = validos.iter().map(|t| t.receita).sum();
    let no_ano = (receita - limite).max(0);
    let de = if desde == 1 { "no ano" } else { "de abril a dezembro" };
    let mut passos = vec![format!("Acerto do ano ({}): receita {de} de {}; limite de {}; acima do limite, {}.", leis(antes[0].ano), r(receita), r(limite), r(no_ano))];
    let no_quarto = (no_ano - soma_antes).clamp(0, acima(quarto));
    if no_quarto < acima(quarto) {
        passos.push(format!("Acima do limite só neste trimestre seriam {}, mas {} já contaram nos anteriores: aqui entram {}.", r(acima(quarto)), r(soma_antes), r(no_quarto)));
    }
    let mut deduzir = 0;
    if no_ano < soma_antes {
        for t in antes {
            let a = acima(t);
            let certo = ((a as i128 * no_ano as i128 + soma_antes as i128 / 2) / soma_antes as i128) as i64;
            deduzir += imposto_do_tri(i, *t, a, partes) - imposto_do_tri(i, *t, certo, partes);
        }
        passos.push(format!("Os trimestres anteriores contaram {} acima do limite, e o ano só tem {}. Refeitos, dão {} de {} a menos, que sai deste trimestre.", r(soma_antes), r(no_ano), r(deduzir), i.nome()));
    }
    (no_quarto, deduzir, passos)
}

/// Estima os impostos federais do trimestre da competência, até ela.
pub fn calcular(i: &Insumos) -> Result<Estimativa, String> {
    let comp = i.competencia;
    let Some((ano, mes)) = parse_competencia(comp) else { return Err("competência inválida; use AAAA-MM".into()) };
    if i.atividades.is_empty() {
        return Err("informe a atividade da empresa nos dados tributários do cliente".into());
    }
    validar(i.atividades)?;
    let partes = i.atividades;
    let n_tri = (mes - 1) / 3 + 1;
    let inicio = format!("{ano}-{:02}", (n_tri - 1) * 3 + 1);
    let fim = format!("{ano}-{:02}", n_tri * 3);
    let mes_terminou = somar_meses(comp, 1).is_some_and(|m| i.hoje.get(..7).is_some_and(|h| h >= m.as_str()));
    let completo = comp == fim && mes_terminou;

    let meses = por_mes(i.linhas);
    let mut tris: [Tri; 4] = std::array::from_fn(|k| Tri { ano, n: k as u32 + 1, ..Tri::default() });
    for (m, v) in meses.iter().filter(|(m, _)| **m <= comp) {
        if let Some((a, k)) = parse_competencia(m)
            && a == ano
        {
            let t = &mut tris[(k as usize - 1) / 3];
            t.receita += v.receita - v.devolucoes;
            if k == 3 {
                t.marco = v.receita - v.devolucoes;
            }
            t.outras += v.outras;
        }
    }
    for t in &mut tris {
        t.receita = t.receita.max(0);
    }
    let atual = tris[n_tri as usize - 1];
    let do_periodo: Vec<(String, Mes)> = (0..3)
        .filter_map(|k| somar_meses(&inicio, k))
        .filter(|m| m.as_str() <= comp)
        .map(|m| {
            let v = meses.get(m.as_str()).cloned().unwrap_or_default();
            (m, v)
        })
        .collect();
    let soma = |f: fn(&Mes) -> i64| do_periodo.iter().map(|(_, m)| f(m)).sum::<i64>();
    let (vendas, devolucoes, sem_grupo) = (soma(|m| m.receita), soma(|m| m.devolucoes), soma(|m| m.sem_grupo));
    let mut avisos = Vec::new();
    let mut ret_tri = Retido::default();
    for (_, m) in &do_periodo {
        ret_tri.somar(&m.retido);
    }
    let conjunto: i64 = do_periodo.iter().map(|(_, m)| m.retido_conjunto).sum();
    if conjunto > 0 {
        avisos.push(format!("{} de retenção conjunta (CSLL, PIS e Cofins) ficaram fora do abatimento: lance cada imposto na sua conta (CSLL 1%, PIS 0,65%, Cofins 3%).", r(conjunto)));
    }

    // ── receita ──
    let mut passos = vec![if devolucoes > 0 {
        format!("Receita bruta: vendas de {} − devoluções de {} = {}.", r(vendas), r(devolucoes), r(atual.receita))
    } else {
        format!("Receita bruta: {}.", r(atual.receita))
    }];
    if partes.len() > 1 {
        for (x, rec) in partes.iter().zip(repartir(atual.receita, partes)) {
            passos.push(format!("{}: {} da receita = {}.", rotulo(x), p(x.parte_pontos), r(rec)));
        }
    }
    if atual.outras > 0 {
        passos.push(format!("Outras receitas (financeiras, ganhos e demais): {}. Entram inteiras na base, sem presunção.", r(atual.outras)));
    }
    let mut blocos = vec![Bloco { titulo: "Receita".into(), passos }];

    // ── IRPJ e CSLL ──
    let mut teve_acrescimo = false;
    let mut rateio_da_csll = false;
    let mut da_atividade: Vec<ReceitaDaAtividade> = partes
        .iter()
        .zip(repartir(atual.receita, partes))
        .map(|(x, rec)| {
            let a = atividade(&x.atividade);
            ReceitaDaAtividade {
                atividade: x.atividade.clone(),
                rotulo: rotulo(x).into(),
                receita_centavos: rec,
                presuncao_irpj_pontos: a.map_or(0, |a| a.irpj),
                presuncao_csll_pontos: a.map_or(0, |a| a.csll),
                base_irpj_centavos: 0,
                base_csll_centavos: 0,
            }
        })
        .collect();
    let mut trimestral = |imp: Imposto| -> Trimestral {
        let desde = imp.acrescimo_desde(ano).filter(|d| *d <= n_tri);
        let mut acima = if desde.is_some() { (atual.receita - LIMITE_TRIMESTRE).max(0) } else { 0 };
        let (mut deduzir, mut passos_ano) = (0, vec![]);
        if let Some(d) = desde {
            let houve = tris[d as usize - 1..n_tri as usize].iter().any(|t| t.receita > LIMITE_TRIMESTRE);
            teve_acrescimo |= houve;
            // o acerto precisa do ano inteiro: mês sem dado não é mês sem venda
            let janela = format!("{ano}-{:02}", (d - 1) * 3 + 1);
            let tem_o_ano = i.primeiro_mes.is_some_and(|m| m <= janela.as_str());
            if houve && n_tri == 4 && completo && tem_o_ano {
                (acima, deduzir, passos_ano) = acerto_do_ano(imp, &tris, d, partes);
            } else if houve && n_tri == 4 {
                avisos.push(format!(
                    "{}: o acerto do limite do ano (LC 224/2025) não entrou, porque {}. O valor pode cair.",
                    imp.nome(),
                    if completo { "a base não tem o ano inteiro" } else { "o ano ainda não terminou" }
                ));
            }
        }
        let mut passos = passos_ano;
        if acima > 0 {
            let nova = imp.receita_a_20(&atual);
            let quanto = if nova == 0 {
                "sobe 10%"
            } else if nova == atual.receita {
                "sobe 20%"
            } else {
                "sobe 10% na parte de janeiro e fevereiro e 20% na de março"
            };
            if nova > 0 && nova < atual.receita {
                rateio_da_csll = true;
            }
            passos.push(format!("Receita acima de {} no trimestre: {}. Nela o percentual de presunção {quanto} ({}).", r(LIMITE_TRIMESTRE), r(acima), leis(ano)));
        }
        let mut base = atual.outras;
        for (Base { receita: rec, a_10, a_20, base: b }, (x, saida)) in bases(imp, &atual, acima, partes).into_iter().zip(partes.iter().zip(da_atividade.iter_mut())) {
            let pr = atividade(&x.atividade).map_or(0, |a| imp.presuncao(a));
            base += b;
            if imp == Imposto::Irpj { saida.base_irpj_centavos = b } else { saida.base_csll_centavos = b }
            let mut conta = format!("{} × {}", r(rec - a_10 - a_20), p(pr));
            for (valor, pontos) in [(a_10, pr * 11 / 10), (a_20, pr * 12 / 10)] {
                if valor > 0 {
                    conta += &format!(" + {} × {}", r(valor), p(pontos));
                }
            }
            passos.push(format!("{}: {conta} = {}.", rotulo(x), r(b)));
        }
        if atual.outras > 0 || partes.len() > 1 {
            passos.push(format!("Base de cálculo{} = {}.", if atual.outras > 0 { format!(", com {} de outras receitas", r(atual.outras)) } else { String::new() }, r(base)));
        }
        let (imposto, adicional) = imp.sobre(base);
        let aliquota = if imp == Imposto::Irpj { IRPJ } else { CSLL };
        passos.push(format!("{}: {} × {} = {}.", imp.nome(), r(base), p(aliquota), r(imposto)));
        if imp == Imposto::Irpj {
            let isento = 3 * ISENTO_ADICIONAL_MES;
            passos.push(if adicional > 0 {
                format!("Adicional: ({} − {}) × {} = {}. O limite é de {} por mês do trimestre.", r(base), r(isento), p(ADICIONAL), r(adicional), r(ISENTO_ADICIONAL_MES))
            } else {
                format!("Adicional: a base não passa de {} no trimestre ({} por mês). Não há.", r(isento), r(ISENTO_ADICIONAL_MES))
            });
        }
        let bruto = imposto + adicional;
        let ajuste = deduzir.min(bruto);
        if deduzir > bruto {
            avisos.push(format!("{}: o acerto do ano ({}) passa do imposto do trimestre ({}). O contador confere o que fazer com a diferença.", imp.nome(), r(deduzir), r(bruto)));
        }
        let total = bruto - ajuste;
        let retido = if imp == Imposto::Irpj { ret_tri.irpj } else { ret_tri.csll };
        let a_pagar = (total - retido).max(0);
        if adicional > 0 || ajuste > 0 {
            let mut conta = r(imposto);
            if adicional > 0 {
                conta += &format!(" + {}", r(adicional));
            }
            if ajuste > 0 {
                conta += &format!(" − {}", r(ajuste));
            }
            passos.push(format!("{} do trimestre: {conta} = {}.", imp.nome(), r(total)));
        }
        if retido > 0 {
            passos.push(format!("Retido na fonte pelos clientes: {} − {} = {} a pagar.", r(total), r(retido), r(a_pagar)));
            if retido > total {
                avisos.push(format!("{}: o retido na fonte ({}) passa do imposto do trimestre ({}). A sobra de {} pode ser compensada depois; o contador confere.", imp.nome(), r(retido), r(total), r(retido - total)));
            }
        }
        blocos.push(Bloco { titulo: imp.nome().into(), passos });
        Trimestral { base_centavos: base, imposto_centavos: imposto, adicional_centavos: adicional, ajuste_centavos: ajuste, total_centavos: total, retido_centavos: retido, a_pagar_centavos: a_pagar }
    };
    let irpj = trimestral(Imposto::Irpj);
    let csll = trimestral(Imposto::Csll);

    // ── PIS/Cofins ou CBS, mês a mês ──
    let combustiveis = partes.iter().position(|x| x.atividade == COMBUSTIVEIS);
    let (cumulativo, cbs) = (pontos(CUMULATIVO), pontos(i.parametros.cbs));
    let mut passos = Vec::new();
    let mut mensais = Vec::new();
    let mut passos_iss: Vec<String> = Vec::new();
    for (m, v) in &do_periodo {
        let receita = v.liquida();
        if v.devolucoes > v.receita {
            avisos.push(format!("Em {}, as devoluções passaram das vendas: PIS/Cofins e CBS do mês ficaram em zero.", mes_extenso(m)));
        }
        let (tributo, valor) = if m.as_str() <= ULTIMA_COMPETENCIA {
            let fora = combustiveis.map_or(0, |k| repartir(receita, partes)[k]);
            let valor = vezes(receita - fora, cumulativo);
            passos.push(format!(
                "{}: PIS 0,65% + Cofins 3% = {} × {} = {}.{}",
                mes_extenso(m),
                r(receita - fora),
                p(cumulativo),
                r(valor),
                if fora > 0 { format!(" Os {} de combustíveis ficam fora: já foram recolhidos na refinaria ou na distribuidora.", r(fora)) } else { String::new() }
            ));
            let ret = v.retido.pis_cofins;
            if ret > 0 {
                passos.push(format!("{}: PIS e Cofins retidos na fonte: {} − {} = {} a pagar.", mes_extenso(m), r(valor), r(ret), r((valor - ret).max(0))));
                if ret > valor {
                    avisos.push(format!("Em {}, o PIS e a Cofins retidos ({}) passaram do devido ({}). O contador confere a compensação.", mes_extenso(m), r(ret), r(valor)));
                }
            }
            ("PIS/Cofins", Some(valor))
        } else if combustiveis.is_some() {
            ("CBS", None)
        } else {
            let (debito, credito) = v.cbs(cbs);
            let valor = (debito - credito).max(0);
            passos.push(format!("{}: CBS = {} × {} − crédito das compras de {} × {} = {} − {} = {}.", mes_extenso(m), r(receita), p(cbs), r(v.compras), p(cbs), r(debito), r(credito), r(valor)));
            if credito > debito {
                avisos.push(format!("Em {}, o crédito de CBS passou do débito em {}: a conta não leva essa sobra para o mês seguinte.", mes_extenso(m), r(credito - debito)));
            }
            ("CBS", Some(valor))
        };
        let retido = if tributo == "PIS/Cofins" { v.retido.pis_cofins } else { 0 };
        if tributo == "CBS" && v.retido.pis_cofins > 0 {
            avisos.push(format!("Em {}, há PIS ou Cofins retidos, mas o mês já é de CBS: a conta não abate. O contador confere.", mes_extenso(m)));
        }
        // ISS: serviço paga ao município, mês a mês, com a alíquota informada
        let servico: i64 = repartir(receita, partes).into_iter().zip(partes).filter(|(_, x)| paga_iss(&x.atividade)).map(|(c, _)| c).sum();
        let iss = match (servico > 0, i.iss_pontos) {
            (true, Some(a)) => {
                let devido = vezes(servico, a);
                let pagar = (devido - v.retido.iss).max(0);
                let mut t = format!("{}: ISS = serviços de {} × {} = {}", mes_extenso(m), r(servico), p(a), r(devido));
                if v.retido.iss > 0 {
                    t += &format!("; retido pelo tomador {}; a pagar {}", r(v.retido.iss), r(pagar));
                }
                passos_iss.push(t + ".");
                Some(pagar)
            }
            _ => None,
        };
        mensais.push(Mensal { competencia: m.clone(), receita_centavos: receita, tributo, centavos: valor, retido_centavos: retido, a_pagar_centavos: valor.map(|x| (x - retido).max(0)), iss_centavos: iss });
    }
    let tem_servico = partes.iter().any(|x| paga_iss(&x.atividade));
    if tem_servico && i.iss_pontos.is_none() {
        avisos.push("O ISS não entrou: informe a alíquota do município (de 2% a 5%) nos dados da comparação de regimes.".into());
    }
    let tem_cbs = mensais.iter().any(|m| m.tributo == "CBS");
    let tem_pis = mensais.iter().any(|m| m.tributo != "CBS");
    if tem_cbs && combustiveis.is_some() {
        avisos.push("A CBS dos combustíveis tem regra própria e não está nesta conta: o total fica sem ela.".into());
    }
    if !passos.is_empty() {
        let titulo = match (tem_pis, tem_cbs) {
            (true, true) => "PIS/Cofins e CBS",
            (false, _) => "CBS",
            _ => "PIS/Cofins",
        };
        blocos.push(Bloco { titulo: titulo.into(), passos });
    }
    if !passos_iss.is_empty() {
        if ano >= 2029 {
            passos_iss.push("De 2029 a 2032 o ISS cai aos poucos e o IBS entra no lugar (EC 132/2023). A conta usa o ISS cheio.".into());
        }
        blocos.push(Bloco { titulo: "ISS".into(), passos: passos_iss });
    }

    // ── avisos e premissas ──
    if !completo {
        avisos.insert(0, format!("O trimestre ainda não fechou: a conta vai até {}. O que entrar até o fim de {} aumenta o valor.", mes_extenso(comp), mes_extenso(&fim)));
    }
    if let Some(reg) = i.regime
        && reg != "lucro_presumido"
    {
        avisos.push("A empresa não está cadastrada no Lucro Presumido.".into());
    }
    if let Some(m) = i.primeiro_mes
        && m > inicio.as_str()
        && m <= comp
    {
        avisos.push(format!(
            "Os lançamentos começam em {}. Se a empresa abriu nesse mês, o limite do adicional do IRPJ é menor ({} por mês de atividade). Se não, faltam meses na conta.",
            mes_extenso(m),
            r(ISENTO_ADICIONAL_MES)
        ));
    }
    if sem_grupo > 0 {
        avisos.push(format!("{} de receita sem grupo da DRE ficaram fora da conta: classifique no plano de contas.", r(sem_grupo)));
    }
    if partes.iter().any(|x| x.atividade == "obra_com_material") {
        avisos.push("Os 8% e 12% da obra só valem quando a construtora fornece todo o material. Sem isso, é serviço: 32%.".into());
    }
    if partes.iter().any(|x| x.atividade == "hospitalar") {
        avisos.push("Os percentuais de serviço hospitalar pedem sociedade empresária e as normas da Anvisa. Consulta médica simples é serviço em geral: 32%.".into());
    }
    if partes.iter().all(|x| x.atividade == SERVICOS) && tris.iter().map(|t| t.receita).sum::<i64>() <= SERVICO_PEQUENO_ANO {
        avisos.push(format!("Quem só presta serviços e fatura até {} no ano pode usar 16% no IRPJ, menos nas profissões regulamentadas. Esta conta usa 32%.", r(SERVICO_PEQUENO_ANO)));
    }
    if teve_acrescimo {
        avisos.push("O acréscimo da presunção (LC 224/2025) é discutido no STF e há liminares nos dois sentidos. A conta aplica a regra; quem tem decisão própria segue a decisão.".into());
    }
    if rateio_da_csll {
        avisos.push("CSLL do 1º trimestre de 2027: o acréscimo passa de 10% para 20% em março, e a lei não diz como dividir o trimestre. Dividimos pela receita dos meses, até a Receita Federal publicar a regra.".into());
    }
    let mut premissas = vec![
        "Estimativa para planejar, a confirmar pelo contador. O valor oficial é o da apuração do escritório.".to_string(),
        "Regime de competência, com a atividade e a divisão da receita que o escritório informou.".into(),
        "Abate o que os clientes retiveram na fonte, pela conta lançada com \"retido\" no nome (IR, CSLL, PIS, Cofins e ISS). Não inclui ICMS, IPI nem encargos da folha.".into(),
        "Bem vendido entra na base só pelo ganho. Se a venda inteira foi lançada em outras receitas, a conta fica maior que a certa.".into(),
    ];
    if tem_pis {
        premissas.push("A conta não tira o ICMS da base do PIS e da Cofins: quem paga ICMS tende a dever menos.".into());
        premissas.push(format!("PIS e Cofins vão até {}. {ORIGEM_DA_DATA}", mes_extenso(ULTIMA_COMPETENCIA)));
    }
    if tem_cbs {
        premissas.push(format!("CBS de {}, a alíquota de {}; o IBS fica fora. Saúde, educação, transporte de passageiros e profissões regulamentadas podem ter redução ou regra própria, e a conta usa a alíquota cheia.", p(cbs), i.parametros.ano));
        premissas.push("A receita lançada é tratada como preço sem a CBS, que também fica fora da base do IRPJ e da CSLL. Compras com crédito = custos e despesas sem folha, impostos e financeiras.".into());
    }
    let total = irpj.total_centavos + csll.total_centavos + mensais.iter().filter_map(|m| m.centavos).sum::<i64>();
    let iss_centavos = mensais.iter().filter_map(|m| m.iss_centavos).reduce(|a, b| a + b);
    let a_pagar = irpj.a_pagar_centavos + csll.a_pagar_centavos + mensais.iter().filter_map(|m| m.a_pagar_centavos).sum::<i64>() + iss_centavos.unwrap_or(0);
    if a_pagar != total {
        let mut conta = format!(": {}", r(total));
        let ret = ret_tri.irpj + ret_tri.csll + mensais.iter().map(|m| m.retido_centavos).sum::<i64>();
        if ret > 0 {
            conta += &format!("; retidos na fonte: {}", r(ret));
        }
        let federais = irpj.a_pagar_centavos + csll.a_pagar_centavos + mensais.iter().filter_map(|m| m.a_pagar_centavos).sum::<i64>();
        let mut passos = vec![format!("Federais devidos{conta}.")];
        passos.push(format!("Guias: IRPJ {} + CSLL {} + {} {}{} = {}.", r(irpj.a_pagar_centavos), r(csll.a_pagar_centavos), if tem_cbs { "PIS/Cofins ou CBS" } else { "PIS/Cofins" }, r(federais - irpj.a_pagar_centavos - csll.a_pagar_centavos), iss_centavos.map_or(String::new(), |x| format!(" + ISS {}", r(x))), r(a_pagar)));
        blocos.push(Bloco { titulo: "A pagar".into(), passos });
    }
    let periodo = if comp == inicio {
        mes_extenso(comp)
    } else {
        let de = mes_extenso(&inicio);
        format!("{} a {}", de.split(' ').next().unwrap_or_default(), mes_extenso(comp))
    };
    Ok(Estimativa {
        competencia: comp.into(),
        trimestre: format!("{n_tri}º trimestre de {ano}"),
        periodo,
        completo,
        receita_centavos: atual.receita,
        outras_receitas_centavos: atual.outras,
        atividades: da_atividade,
        irpj,
        csll,
        meses: mensais,
        total_centavos: total,
        retido: ret_tri,
        iss_centavos,
        a_pagar_centavos: a_pagar,
        blocos,
        premissas,
        avisos,
    })
}

fn rotulo(x: &Parte) -> &'static str {
    atividade(&x.atividade).map_or("Atividade", |a| a.rotulo)
}

/// O que já foi lançado desses impostos no mesmo período, para ver ao lado. Não é diferença a
/// pagar nem a recuperar: a guia lançada pode ser de outro trimestre.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lancado {
    pub irpj_csll_centavos: i64,
    pub pis_cofins_cbs_centavos: i64,
    /// Contas somadas.
    pub contas: Vec<String>,
}

/// A conta tem um destes impostos no nome? Retenção, parcelamento, multa e juros não contam.
pub(crate) fn e_imposto(categoria: &str, siglas: &[&str]) -> bool {
    let n = normalizar_texto(categoria);
    !["retid", "retenc", "parcelament", "multa", "juros"].iter().any(|k| n.contains(k)) && n.split(|c: char| !c.is_alphanumeric()).any(|w| siglas.contains(&w))
}

/// Soma, do início do trimestre até a competência, as despesas cuja conta diz o imposto no nome.
pub fn lancado(competencia: &str, linhas: &[Linha]) -> Option<Lancado> {
    let (ano, mes) = parse_competencia(competencia)?;
    let inicio = format!("{ano}-{:02}", (mes - 1) / 3 * 3 + 1);
    let (mut lucro, mut receita, mut contas) = (0, 0, BTreeSet::new());
    for l in linhas.iter().filter(|l| l.tipo == "despesa" && l.mes >= inicio && l.mes.as_str() <= competencia) {
        let tem = |chaves: &[&str]| e_imposto(&l.categoria, chaves);
        if tem(&["irpj", "csll"]) {
            lucro += l.centavos;
        } else if tem(&["pis", "cofins", "cbs"]) {
            receita += l.centavos;
        } else {
            continue;
        }
        contas.insert(l.categoria.clone());
    }
    (!contas.is_empty()).then(|| Lancado { irpj_csll_centavos: lucro, pis_cofins_cbs_centavos: receita, contas: contas.into_iter().collect() })
}

/// O que a tela mostra: as atividades que existem, a escolha do escritório e a conta
/// (`None` enquanto a atividade não foi informada).
#[derive(Debug, Clone, Serialize)]
pub struct Painel {
    pub opcoes: &'static [Atividade],
    pub atividades: Vec<Parte>,
    pub estimativa: Option<Estimativa>,
    /// Só para o escritório.
    pub lancado: Option<Lancado>,
}

/// Monta o painel: a mesma função no servidor e no navegador.
pub fn painel(i: &Insumos) -> Result<Painel, String> {
    parse_competencia(i.competencia).ok_or("competência inválida; use AAAA-MM")?;
    let estimativa = if i.atividades.is_empty() { None } else { Some(calcular(i)?) };
    Ok(Painel { opcoes: &ATIVIDADES, atividades: i.atividades.to_vec(), estimativa, lancado: lancado(i.competencia, i.linhas) })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn so(a: &str) -> Vec<Parte> {
        vec![Parte { atividade: a.into(), parte_pontos: 10_000 }]
    }
    fn l(mes: &str, tipo: &str, grupo: &str, categoria: &str, reais: i64) -> Linha {
        Linha { mes: mes.into(), tipo: tipo.into(), grupo: grupo.into(), categoria: categoria.into(), centavos: reais * 100 }
    }
    fn venda(mes: &str, reais: i64) -> Linha {
        l(mes, "receita", "receita_bruta", "Vendas", reais)
    }
    fn conta(comp: &str, partes: &[Parte], linhas: &[Linha]) -> Estimativa {
        let primeiro = format!("{}-01", &comp[..4]);
        calcular(&Insumos { competencia: comp, regime: Some("lucro_presumido"), atividades: partes, linhas, primeiro_mes: Some(&primeiro), hoje: "2028-01-05", parametros: Parametros::default(), iss_pontos: None }).unwrap()
    }
    /// Receita igual nos três meses de cada trimestre.
    fn ano(ano: i32, tris: &[i64]) -> Vec<Linha> {
        tris.iter().enumerate().flat_map(|(k, v)| (1..=3).map(move |m| venda(&format!("{ano}-{:02}", k * 3 + m), v / 3))).collect()
    }

    #[test]
    fn cada_atividade_com_300_mil_no_trimestre() {
        // conferido à parte, em Python com Decimal: (IRPJ com adicional, CSLL, PIS/Cofins)
        for (a, irpj, csll, pis) in [
            ("comercio_industria", 360_000, 324_000, 1_095_000),
            ("servicos", 1_800_000, 864_000, 1_095_000),
            ("transporte_carga", 360_000, 324_000, 1_095_000),
            ("transporte_passageiros", 720_000, 324_000, 1_095_000),
            ("hospitalar", 360_000, 324_000, 1_095_000),
            ("combustiveis", 72_000, 324_000, 0),
            ("obra_com_material", 360_000, 324_000, 1_095_000),
        ] {
            let e = conta("2026-06", &so(a), &ano(2026, &[0, 300_000]));
            assert_eq!((e.irpj.total_centavos, e.csll.total_centavos), (irpj, csll), "{a}");
            assert_eq!(e.meses.iter().filter_map(|m| m.centavos).sum::<i64>(), pis, "{a}");
            assert_eq!(e.total_centavos, irpj + csll + pis, "{a}");
            assert!(e.completo);
        }
        assert_eq!(ATIVIDADES.len(), 7);
    }

    #[test]
    fn acima_do_limite_do_trimestre_so_o_excedente_sobe() {
        // 1º trimestre de 2026: o IRPJ já tem o acréscimo, a CSLL ainda não
        let e = conta("2026-03", &so("servicos"), &ano(2026, &[1_500_000]));
        // 1.250.000 × 32% + 250.000 × 35,2% = 488.000; 15% + 10% de 428.000
        assert_eq!((e.irpj.base_centavos, e.irpj.total_centavos), (48_800_000, 7_320_000 + 4_280_000));
        assert_eq!((e.csll.base_centavos, e.csll.total_centavos), (48_000_000, 4_320_000));
        assert!(e.avisos.iter().any(|a| a.contains("STF")));
        // no 2º trimestre, os dois
        let e = conta("2026-06", &so("servicos"), &ano(2026, &[0, 1_500_000]));
        assert_eq!((e.irpj.base_centavos, e.csll.base_centavos), (48_800_000, 48_800_000));
        // em 2025 não havia
        let e = conta("2025-06", &so("servicos"), &ano(2025, &[0, 1_500_000]));
        assert_eq!(e.irpj.base_centavos, 48_000_000);
        assert!(!e.avisos.iter().any(|a| a.contains("STF")));
        // no limite exato, nada
        assert_eq!(conta("2027-03", &so("servicos"), &ano(2027, &[1_250_000 / 3 * 3])).irpj.base_centavos, 1_249_998 * 32);
    }

    #[test]
    fn em_2027_o_acrescimo_dobra_e_a_csll_muda_em_marco() {
        // 1º tri de 2027: 300 mil, 300 mil e 900 mil. Acima: 250 mil, 60% em março
        let linhas = vec![venda("2027-01", 300_000), venda("2027-02", 300_000), venda("2027-03", 900_000)];
        let e = conta("2027-03", &so("servicos"), &linhas);
        // IRPJ: 1.250.000 × 32% + 250.000 × 38,4% = 496.000
        assert_eq!((e.irpj.base_centavos, e.irpj.total_centavos), (49_600_000, 7_440_000 + 4_360_000));
        // CSLL: 400.000 + 100.000 × 35,2% + 150.000 × 38,4% = 492.800
        assert_eq!((e.csll.base_centavos, e.csll.total_centavos), (49_280_000, 4_435_200));
        assert!(e.blocos[2].passos[1].contains("100.000,00 × 35,2% + R$ 150.000,00 × 38,4%"), "{:?}", e.blocos[2].passos);
        assert!(e.avisos.iter().any(|a| a.contains("a lei não diz como dividir")));
        // a partir do 2º trimestre, os dois a 20%, sem divisão
        let e = conta("2027-06", &so("comercio_industria"), &ano(2027, &[0, 1_500_000]));
        assert_eq!((e.irpj.base_centavos, e.csll.base_centavos), (10_000_000 + 2_400_000, 15_000_000 + 3_600_000));
        assert!(!e.avisos.iter().any(|a| a.contains("dividir")) && e.blocos[1].passos[0].contains("LC 239/2026"));
        // dezembro de 2026 segue com 10%
        let e = conta("2026-12", &so("servicos"), &ano(2026, &[1_250_001, 1_250_001, 1_250_001, 1_500_000]));
        assert!(e.blocos[1].passos.iter().any(|x| x.contains("35,2%")) && !e.blocos[1].passos.iter().any(|x| x.contains("38,4%")));
        // fevereiro: ainda não há receita a 20% na CSLL
        let e = conta("2027-02", &so("servicos"), &[venda("2027-01", 700_000), venda("2027-02", 800_000)]);
        assert_eq!((e.irpj.base_centavos, e.csll.base_centavos), (49_600_000, 48_800_000));
    }

    #[test]
    fn quarto_trimestre_devolve_o_acrescimo_se_o_ano_ficou_no_limite() {
        // 2027: 1,5 milhão no 1º e pouco no resto; o ano fica em 3,3 milhões
        let e = conta("2027-12", &so("servicos"), &ano(2027, &[1_500_000, 600_000, 600_000, 600_000]));
        // IRPJ do 1º tri: 250.000 × 6,4% = 16.000 de base × 25%. CSLL: um terço (março) a 6,4%
        // (250.000 × 12,8% ÷ 3) e dois terços a 3,2%: 10.666,67 de base × 9% = 960,00
        assert_eq!((e.irpj.ajuste_centavos, e.csll.ajuste_centavos), (400_000, 96_000));
        assert_eq!(e.irpj.total_centavos, 192_000 * 15 + 132_000 * 10 - 400_000);
        assert!(e.blocos[1].passos[1].contains("R$ 4.000,00 de IRPJ a menos"), "{:?}", e.blocos[1]);
        // sem o ano inteiro na base, não devolve nada e avisa
        let linhas = ano(2027, &[1_500_000, 600_000, 600_000, 600_000]);
        let i = Insumos { competencia: "2027-12", regime: None, atividades: &so("servicos"), linhas: &linhas, primeiro_mes: Some("2027-03"), hoje: "2028-01-05", parametros: Parametros::default(), iss_pontos: None };
        let e = calcular(&i).unwrap();
        assert_eq!(e.irpj.ajuste_centavos, 0);
        assert!(e.avisos.iter().any(|a| a.contains("não tem o ano inteiro")), "{:?}", e.avisos);
        // dezembro em curso: o ano ainda pode passar do limite
        let e = calcular(&Insumos { primeiro_mes: Some("2027-01"), hoje: "2027-12-27", ..i }).unwrap();
        assert!(!e.completo && e.irpj.ajuste_centavos == 0 && e.avisos[0].contains("ainda não fechou"), "{:?}", e.avisos);
        // em novembro ainda não se sabe
        let e = conta("2027-11", &so("servicos"), &linhas);
        assert_eq!(e.irpj.ajuste_centavos, 0);
        assert!(e.avisos.iter().any(|a| a.contains("o ano ainda não terminou")));
    }

    #[test]
    fn quarto_trimestre_com_excesso_parcial_e_limite_menor_da_csll_em_2026() {
        // 1,65 + 1,65 + 0,9 + 1,2 = 5,4 milhões. IRPJ: acima no ano, 0,4; já contados, 0,8
        let linhas = ano(2026, &[1_650_000, 1_650_000, 900_000, 1_200_000]);
        let e = conta("2026-12", &so("servicos"), &linhas);
        // metade do acréscimo volta: 400.000 × 3,2% = 12.800 de base × 25%
        assert_eq!(e.irpj.ajuste_centavos, 320_000);
        // CSLL: abril a dezembro = 3,75 milhões, no limite: volta tudo, 400.000 × 3,2% × 9%
        assert_eq!(e.csll.ajuste_centavos, 115_200);
        assert!(e.blocos[2].passos[0].contains("R$ 3.750.000,00; acima do limite, R$ 0,00"), "{:?}", e.blocos[2].passos);
        // último trimestre forte: só entra o que passa do limite do ano
        let e = conta("2027-12", &so("servicos"), &ano(2027, &[900_000, 900_000, 1_500_000, 2_400_000]));
        // ano 5,7; acima 0,7; já contados 0,25; aqui 0,45 (e não 1,15)
        assert_eq!(e.irpj.base_centavos, 2_400_000 * 32 + 45_000_000 * 64 / 1_000);
        assert_eq!(e.irpj.ajuste_centavos, 0);
    }

    #[test]
    fn outras_receitas_entram_inteiras_e_fora_do_limite() {
        let mut linhas = ano(2026, &[0, 1_200_000]);
        linhas.push(l("2026-05", "receita", "receitas_financeiras", "Rendimentos", 100_000));
        linhas.push(l("2026-05", "receita", "nao_operacional", "Aporte de sócio", 900_000));
        linhas.push(l("2026-05", "receita", "nao_classificado", "PIX", 700));
        let e = conta("2026-06", &so("comercio_industria"), &linhas);
        assert_eq!((e.irpj.base_centavos, e.csll.base_centavos), (19_600_000, 24_400_000));
        // PIS/Cofins só sobre a receita bruta
        assert_eq!(e.meses.iter().filter_map(|m| m.centavos).sum::<i64>(), 4_380_000);
        assert!(!e.avisos.iter().any(|a| a.contains("STF")), "não passou do limite");
        assert!(e.avisos.iter().any(|a| a.starts_with("R$ 700,00 de receita sem grupo")));
    }

    #[test]
    fn devolucao_abate_e_duas_atividades_somam_ao_centavo() {
        let partes = vec![Parte { atividade: "comercio_industria".into(), parte_pontos: 3_333 }, Parte { atividade: "servicos".into(), parte_pontos: 6_667 }];
        let linhas = [
            Linha { centavos: 10_000_001, ..venda("2026-04", 0) },
            l("2026-04", "despesa", "deducoes", "Devoluções de vendas", 1_000),
            l("2026-04", "despesa", "deducoes", "ICMS sobre vendas", 5_000),
        ];
        let e = conta("2026-04", &partes, &linhas);
        assert_eq!(e.receita_centavos, 9_900_001);
        assert_eq!(e.atividades.iter().map(|a| a.receita_centavos).sum::<i64>(), 9_900_001);
        assert_eq!(e.irpj.base_centavos, vezes(3_299_670, 800) + vezes(6_600_331, 3_200));
        assert!(!e.completo && e.periodo == "abril de 2026" && e.trimestre == "2º trimestre de 2026");
        assert!(e.avisos[0].contains("até abril de 2026"));
    }

    #[test]
    fn a_virada_para_a_cbs_segue_a_data_da_transicao() {
        let mut linhas = ano(2027, &[360_000]);
        linhas.push(l("2027-03", "despesa", "custos", "Compra de insumos", 20_000));
        linhas.push(l("2027-03", "despesa", "despesas_operacionais", "Salários", 50_000));
        let e = conta("2027-03", &so("servicos"), &linhas);
        // os mesmos números do teste da transição: 4.380 de PIS/Cofins, 10.400 de CBS
        let m: Vec<_> = e.meses.iter().map(|m| (m.tributo, m.centavos)).collect();
        assert_eq!(m, vec![("PIS/Cofins", Some(438_000)), ("PIS/Cofins", Some(438_000)), ("CBS", Some(1_040_000))]);
        assert_eq!(e.blocos.last().unwrap().titulo, "PIS/Cofins e CBS");
        // combustíveis: a CBS não é estimada, e a tela diz
        let e = conta("2027-03", &so("combustiveis"), &linhas);
        assert_eq!(e.meses[2].centavos, None);
        assert!(e.avisos.iter().any(|a| a.contains("CBS dos combustíveis")));
    }

    #[test]
    fn sem_atividade_nao_estima_e_a_escolha_e_conferida() {
        let i = Insumos { competencia: "2026-11", regime: None, atividades: &[], linhas: &[venda("2026-11", 10)], primeiro_mes: None, hoje: "2028-01-05", parametros: Parametros::default(), iss_pontos: None };
        assert!(calcular(&i).unwrap_err().contains("atividade"));
        assert!(painel(&i).unwrap().estimativa.is_none());
        assert!(painel(&Insumos { competencia: "2026-13", ..i }).is_err());
        assert!(validar(&[]).is_ok());
        assert!(validar(&so("padaria")).is_err());
        assert!(validar(&[so("servicos"), so("servicos")].concat()).is_err());
        assert!(validar(&[Parte { atividade: "servicos".into(), parte_pontos: 9_000 }]).unwrap_err().contains("100%"));
        assert!(validar(&[Parte { atividade: "servicos".into(), parte_pontos: 10_001 }]).is_err());
    }

    #[test]
    fn o_que_ja_foi_lancado_no_trimestre() {
        let linhas = [
            l("2026-09", "despesa", "deducoes", "PIS e COFINS", 999),
            l("2026-10", "despesa", "deducoes", "PIS e COFINS", 100),
            l("2026-11", "despesa", "impostos_sobre_lucro", "IRPJ e CSLL", 200),
            l("2026-11", "despesa", "impostos_sobre_lucro", "Parcelamento de IRPJ", 50),
            l("2026-11", "despesa", "deducoes", "ISS sobre serviços", 30),
        ];
        let v = lancado("2026-11", &linhas).unwrap();
        assert_eq!((v.irpj_csll_centavos, v.pis_cofins_cbs_centavos), (20_000, 10_000));
        assert_eq!(v.contas, vec!["IRPJ e CSLL", "PIS e COFINS"]);
        assert_eq!(lancado("2026-08", &linhas), None);
    }

    fn com_centavos(mes: &str, tipo: &str, grupo: &str, categoria: &str, centavos: i64) -> Linha {
        Linha { mes: mes.into(), tipo: tipo.into(), grupo: grupo.into(), categoria: categoria.into(), centavos }
    }

    #[test]
    fn adicional_do_irpj_na_fronteira_de_60_mil() {
        // serviços, 32%: R$ 187.500 no trimestre dão base de exatamente R$ 60.000
        let tri = |receita_centavos: i64| -> Vec<Linha> { vec![com_centavos("2025-03", "receita", "receita_bruta", "Vendas", receita_centavos)] };
        let e = conta("2025-03", &so("servicos"), &tri(18_750_000));
        assert_eq!((e.irpj.base_centavos, e.irpj.adicional_centavos), (6_000_000, 0), "exatamente R$ 60 mil: sem adicional");
        assert!(e.blocos[1].passos.iter().any(|p| p.contains("Não há")));
        // um centavo de base acima: 10% de R$ 0,01 arredonda para zero
        let e = conta("2025-03", &so("servicos"), &tri(18_750_004));
        assert_eq!((e.irpj.base_centavos, e.irpj.adicional_centavos), (6_000_001, 0));
        // cinco centavos acima: meio centavo arredonda para cima
        let e = conta("2025-03", &so("servicos"), &tri(18_750_016));
        assert_eq!((e.irpj.base_centavos, e.irpj.adicional_centavos), (6_000_005, 1));
        // R$ 1.000 de base acima: R$ 100 de adicional
        let e = conta("2025-03", &so("servicos"), &tri(18_750_000 + 312_500));
        assert_eq!((e.irpj.base_centavos, e.irpj.adicional_centavos, e.irpj.imposto_centavos), (6_100_000, 10_000, 915_000));
        assert_eq!(e.irpj.total_centavos, 925_000);
    }

    #[test]
    fn retencoes_na_fonte_abatem_cada_imposto() {
        assert_eq!(retencao("IRRF retido na fonte"), Some("irpj"));
        assert_eq!(retencao("IR retido"), Some("irpj"));
        assert_eq!(retencao("CSLL retida"), Some("csll"));
        assert_eq!(retencao("Cofins retida na fonte"), Some("pis_cofins"));
        assert_eq!(retencao("ISS retido pelo tomador"), Some("iss"));
        assert_eq!(retencao("CSRF retida (PCC)"), Some("conjunta"));
        assert_eq!(retencao("IRPJ e CSLL"), None);
        assert_eq!(retencao("Multa sobre IRPJ retido"), None);
        // serviços, R$ 100 mil por mês no 2º trimestre de 2025
        let mut linhas = ano(2025, &[0, 300_000]);
        linhas.retain(|x| x.mes.as_str() >= "2025-04");
        let sem = conta("2025-06", &so("servicos"), &linhas);
        linhas.push(l("2025-04", "despesa", "despesas_operacionais", "IRRF retido na fonte", 1_500));
        linhas.push(l("2025-05", "despesa", "outras_despesas", "CSLL retida", 1_000));
        linhas.push(l("2025-06", "despesa", "despesas_operacionais", "PIS retido", 650));
        linhas.push(l("2025-06", "despesa", "despesas_operacionais", "Cofins retida", 3_000));
        let e = conta("2025-06", &so("servicos"), &linhas);
        // o devido não muda (é a base da comparação de regimes); a guia sim
        assert_eq!(e.total_centavos, sem.total_centavos);
        assert_eq!((e.irpj.retido_centavos, e.irpj.a_pagar_centavos), (150_000, e.irpj.total_centavos - 150_000));
        assert_eq!((e.csll.retido_centavos, e.csll.a_pagar_centavos), (100_000, e.csll.total_centavos - 100_000));
        let junho = &e.meses[2];
        assert_eq!((junho.centavos, junho.retido_centavos, junho.a_pagar_centavos), (Some(365_000), 365_000, Some(0)));
        assert_eq!(e.retido, Retido { irpj: 150_000, csll: 100_000, pis_cofins: 365_000, iss: 0 });
        assert_eq!(e.a_pagar_centavos, e.total_centavos - 150_000 - 100_000 - 365_000);
        assert!(e.blocos.iter().any(|b| b.titulo == "A pagar"));
        // a retenção não vira compra com crédito
        assert_eq!(por_mes(&linhas)["2025-04"].compras, 0);
        // retido maior que o imposto: guia zerada e aviso da sobra
        linhas.push(l("2025-04", "despesa", "despesas_operacionais", "IR retido", 1_000_000));
        let e = conta("2025-06", &so("servicos"), &linhas);
        assert_eq!(e.irpj.a_pagar_centavos, 0);
        assert!(e.avisos.iter().any(|a| a.starts_with("IRPJ: o retido na fonte")));
    }

    #[test]
    fn iss_dos_servicos_com_a_aliquota_do_municipio() {
        let duas = [Parte { atividade: "servicos".into(), parte_pontos: 6_000 }, Parte { atividade: "comercio_industria".into(), parte_pontos: 4_000 }];
        let linhas = vec![venda("2025-04", 100_000), l("2025-04", "despesa", "despesas_operacionais", "ISS retido", 500)];
        let base = Insumos { competencia: "2025-04", regime: Some("lucro_presumido"), atividades: &duas, linhas: &linhas, primeiro_mes: Some("2025-01"), hoje: "2028-01-05", parametros: Parametros::default(), iss_pontos: None };
        let sem = calcular(&base).unwrap();
        assert_eq!(sem.iss_centavos, None);
        assert!(sem.avisos.iter().any(|a| a.contains("alíquota do município")));
        // 60% de R$ 100 mil × 3% = R$ 1.800, menos R$ 500 retidos
        let e = calcular(&Insumos { iss_pontos: Some(300), ..base.clone() }).unwrap();
        assert_eq!(e.meses[0].iss_centavos, Some(130_000));
        assert_eq!(e.iss_centavos, Some(130_000));
        assert_eq!(e.total_centavos, sem.total_centavos, "o ISS fica fora do total federal");
        assert_eq!(e.a_pagar_centavos, e.total_centavos + 130_000);
        let bloco = e.blocos.iter().find(|b| b.titulo == "ISS").unwrap();
        assert!(bloco.passos[0].contains("R$ 60.000,00 × 3% = R$ 1.800,00"), "{:?}", bloco.passos);
        // só comércio: sem ISS e sem aviso
        let c = calcular(&Insumos { atividades: &so("comercio_industria"), iss_pontos: Some(300), ..base }).unwrap();
        assert_eq!(c.iss_centavos, None);
        assert!(!c.avisos.iter().any(|a| a.contains("ISS")));
    }
}
