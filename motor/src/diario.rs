//! Resultado por dia, semana, quinzena e mês, com a projeção do fim do mês.
//!
//! Somar os lançamentos por dia engana: aluguel e salários caem num dia só e o
//! mês parece perdido na primeira semana. Aqui cada gasto entra no ritmo certo:
//!
//! - **Estorno** (receita lançada em conta de gasto): abate o gasto da conta; não é venda.
//! - **Receita**: no dia da competência. Receitas financeiras e outras também,
//!   mas ficam fora do ritmo de vendas.
//! - **Custo variável** (grupo "Custos" da DRE, menos folha): anda com a
//!   receita. Total do mês repartido pelos dias na proporção da receita.
//! - **Imposto** (deduções, IRPJ e CSLL): igual, na proporção da receita.
//! - **Custo fixo** (as demais despesas que se repetem): total do mês dividido
//!   por igual entre os dias. Até o lançamento chegar vale o previsto (mediana
//!   dos 3 meses anteriores, como em `crate::caixa`); depois vale o real.
//! - **Fora do padrão**: conta que não apareceu em todos os meses anteriores, ou
//!   o que passou do habitual em 20% e R$ 1.000 (mesmos limites de
//!   `crate::oportunidades`). Entra inteiro no dia em que chegou.
//!
//! Mês completo não tem estimativa: o acumulado do último dia é o resultado da
//! DRE, ao centavo. Tudo em centavos inteiros; o JSON sai em reais.
//!
//! A faixa da projeção é o erro medido: a mesma conta é refeita nos meses
//! anteriores, no mesmo dia, só com os lançamentos de competência até aquele dia
//! e os meses que vieram antes. A IA não participa.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use serde::{Serialize, Serializer};

use crate::classificar::tipo_do_grupo;
use crate::oportunidades::{ALTA_MINIMA_DESPESA, PICO_MINIMO};
use crate::simples::{brl, e_folha};
use crate::util::{competencia_de, fim_do_mes, iso, qtd};

/// Meses anteriores usados para o ritmo de vendas, as taxas e o custo fixo previsto.
pub const JANELA: usize = 3;
/// Com menos meses que isso não dá para saber o que se repete: não há projeção.
pub const MINIMO_HISTORICO: usize = 2;
/// Meses em que a projeção é refeita para medir o erro (máximo e mínimo).
pub const MESES_TESTE: usize = 6;
pub const MINIMO_TESTES: usize = 3;
/// Quantos meses anteriores a entrada precisa trazer.
pub const MESES_ANTERIORES: usize = JANELA + MESES_TESTE;
/// Peso do ritmo do mês = vendas ÷ (vendas + 100). Escolha a priori (credibilidade): o acaso de n
/// vendas mexe no total em cerca de 1/√n, e de um mês para outro o normal é variar perto de 10%.
const VENDAS_MEIO_PESO: i64 = 100;
/// Conta com mais lançamentos que isso por mês é frequente (como em `crate::caixa`).
const MAX_MENSAL: i64 = 2;

fn em_reais<S: Serializer>(c: &i64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64(*c as f64 / 100.0)
}

fn em_reais_op<S: Serializer>(c: &Option<i64>, s: S) -> Result<S::Ok, S::Error> {
    match c {
        Some(c) => em_reais(c, s),
        None => s.serialize_none(),
    }
}

// ---------------------------------------------------------------- entrada

/// Soma dos lançamentos de uma conta num dia de competência (sem cancelados nem não operacionais).
#[derive(Debug, Clone, PartialEq)]
pub struct Movimento {
    pub dia: u32,
    pub receita: bool,
    pub centavos: i64,
    pub qtd: i64,
    /// Nome da categoria; sem categoria, "Sem categoria: contraparte".
    pub conta: String,
    pub grupo: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mes {
    pub competencia: String,
    pub movimentos: Vec<Movimento>,
}

/// Até onde vai o dado de uma fonte (datas até o fim do mês ou hoje, o que vier antes).
#[derive(Debug, Clone, PartialEq)]
pub struct Fonte {
    pub nome: String,
    pub tipo: String,
    /// resultado | extrato | notas
    pub alimenta: &'static str,
    pub ultima: Option<NaiveDate>,
    pub ultima_receita: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lancamento {
    pub descricao: String,
    pub conta: String,
    pub receita: bool,
    pub centavos: i64,
}

#[derive(Debug, Clone)]
pub struct Entrada {
    pub hoje: NaiveDate,
    pub atual: Mes,
    /// Os `MESES_ANTERIORES` meses seguidos antes deste, em ordem crescente; mês sem lançamento vem vazio.
    pub anteriores: Vec<Mes>,
    pub fontes: Vec<Fonte>,
    /// Já existe receita de meses seguintes na base: o mês terminou de chegar.
    pub dado_depois: bool,
    /// Resultado do fechamento aprovado pelo contador, se houver.
    pub aprovado: Option<i64>,
    /// As linhas da DRE aprovada já não são as da base (o resultado pode até ser o mesmo).
    pub dre_mudou: bool,
    /// Maiores lançamentos do dia do corte (ver [`corte`]).
    pub do_dia: Vec<Lancamento>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Periodo {
    Dia,
    Semana,
    Quinzena,
    Mes,
}

impl Periodo {
    pub fn ler(s: &str) -> Option<Self> {
        Some(match s {
            "dia" => Periodo::Dia,
            "semana" => Periodo::Semana,
            "quinzena" => Periodo::Quinzena,
            "mes" => Periodo::Mes,
            _ => return None,
        })
    }
    pub fn nome(self) -> &'static str {
        match self {
            Periodo::Dia => "dia",
            Periodo::Semana => "semana",
            Periodo::Quinzena => "quinzena",
            Periodo::Mes => "mes",
        }
    }
}

// ---------------------------------------------------------------- saída

/// Os valores de um período (ou do mês). resultado = receita − as quatro saídas.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct Valores {
    #[serde(serialize_with = "em_reais")]
    pub receita: i64,
    #[serde(serialize_with = "em_reais")]
    pub custo_variavel: i64,
    #[serde(serialize_with = "em_reais")]
    pub custo_fixo: i64,
    #[serde(serialize_with = "em_reais")]
    pub fora_do_padrao: i64,
    #[serde(serialize_with = "em_reais")]
    pub imposto: i64,
    #[serde(serialize_with = "em_reais")]
    pub resultado: i64,
}

impl Valores {
    fn somar(&mut self, o: &Valores) {
        self.receita += o.receita;
        self.custo_variavel += o.custo_variavel;
        self.custo_fixo += o.custo_fixo;
        self.fora_do_padrao += o.fora_do_padrao;
        self.imposto += o.imposto;
        self.resultado += o.resultado;
    }
    fn fechar(mut self) -> Self {
        self.resultado = self.receita - self.custo_variavel - self.custo_fixo - self.fora_do_padrao - self.imposto;
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Faixa {
    pub inicio: String,
    pub fim: String,
    /// com_dado | sem_lancamento (não dá para dizer se foi zero ou se falta dado) | parcial | previsto
    pub estado: &'static str,
    pub dias_com_dado: u32,
    pub dias_previstos: u32,
    #[serde(flatten)]
    pub valores: Valores,
    #[serde(serialize_with = "em_reais")]
    pub acumulado: i64,
    pub passos: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Teste {
    pub competencia: String,
    pub dia: u32,
    #[serde(serialize_with = "em_reais")]
    pub projetado: i64,
    #[serde(serialize_with = "em_reais")]
    pub realizado: i64,
    /// realizado − projetado
    #[serde(serialize_with = "em_reais")]
    pub erro: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Projecao {
    #[serde(serialize_with = "em_reais")]
    pub resultado: i64,
    #[serde(serialize_with = "em_reais_op")]
    pub minimo: Option<i64>,
    #[serde(serialize_with = "em_reais_op")]
    pub maximo: Option<i64>,
    /// Mediana do tamanho do erro nos meses testados.
    #[serde(serialize_with = "em_reais_op")]
    pub erro_mediano: Option<i64>,
    /// Por que não há faixa, quando não há.
    pub sem_faixa: Option<String>,
    pub testes: Vec<Teste>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Equilibrio {
    /// ja_se_pagou | previsto | nao_se_paga | sem_base
    pub estado: &'static str,
    pub data: Option<String>,
    /// Quanto ainda falta vender, a partir do último dia com dado.
    #[serde(serialize_with = "em_reais_op")]
    pub falta_vender: Option<i64>,
    /// Custo fixo do mês mais o que veio fora do padrão.
    #[serde(serialize_with = "em_reais")]
    pub a_cobrir: i64,
    pub texto: String,
    /// A conta de `falta_vender` (vazia sem base).
    pub passos: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Causa {
    pub rotulo: &'static str,
    /// Efeito no resultado projetado.
    #[serde(serialize_with = "em_reais")]
    pub efeito: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LancamentoSaida {
    pub descricao: String,
    pub conta: String,
    /// receita | despesa
    pub tipo: &'static str,
    #[serde(serialize_with = "em_reais")]
    pub valor: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Mudanca {
    pub data: String,
    pub data_anterior: String,
    #[serde(serialize_with = "em_reais")]
    pub acumulado_anterior: i64,
    #[serde(serialize_with = "em_reais")]
    pub acumulado: i64,
    #[serde(serialize_with = "em_reais")]
    pub projecao_anterior: i64,
    #[serde(serialize_with = "em_reais")]
    pub projecao: i64,
    #[serde(serialize_with = "em_reais")]
    pub variacao: i64,
    /// A soma dos efeitos é a variação da projeção, ao centavo.
    pub causas: Vec<Causa>,
    pub lancamentos: Vec<LancamentoSaida>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ContaFixa {
    pub conta: String,
    /// chegou | parcial | previsto | nao_chegou (mês completo sem a conta)
    pub estado: &'static str,
    #[serde(serialize_with = "em_reais_op")]
    pub previsto: Option<i64>,
    #[serde(serialize_with = "em_reais")]
    pub lancado: i64,
    /// O que entra no custo fixo do mês (sem a parte fora do padrão).
    #[serde(serialize_with = "em_reais")]
    pub usado: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ForaDoPadrao {
    pub conta: String,
    pub data: String,
    #[serde(serialize_with = "em_reais")]
    pub valor: i64,
    pub motivo: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FonteSaida {
    pub nome: String,
    pub tipo: String,
    pub alimenta: &'static str,
    pub ate: Option<String>,
    pub dias_atras: Option<i64>,
}

/// Um número com a conta por trás, no formato de "Ver a conta".
#[derive(Debug, Clone, Serialize)]
pub struct Conta {
    pub chave: &'static str,
    pub titulo: &'static str,
    #[serde(serialize_with = "em_reais")]
    pub valor: i64,
    pub passos: Vec<String>,
    pub premissas: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Resultado {
    pub competencia: String,
    pub periodo: &'static str,
    /// Sempre true, menos no mês aprovado cujo resultado e cujas linhas da DRE ainda são os da base.
    pub previa: bool,
    /// completo | em_curso | faltam_dados (o mês acabou, mas o dado não chegou até o fim)
    pub situacao: &'static str,
    /// Último dia com dado que a conta usa; null se o mês não tem dado.
    pub dado_ate: Option<String>,
    pub fontes: Vec<FonteSaida>,
    /// Soma dos períodos: a DRE no mês completo, a projeção no mês em curso, só o lançado se não há histórico.
    pub total: Valores,
    #[serde(serialize_with = "em_reais")]
    pub acumulado_ate_o_dado: i64,
    pub periodos: Vec<Faixa>,
    pub projecao: Option<Projecao>,
    pub sem_projecao: Option<String>,
    pub equilibrio: Equilibrio,
    pub mudanca: Option<Mudanca>,
    pub custos_fixos: Vec<ContaFixa>,
    pub fora_do_padrao: Vec<ForaDoPadrao>,
    pub contas: Vec<Conta>,
    pub avisos: Vec<String>,
}

// ---------------------------------------------------------------- aritmética

fn rs(c: i64) -> String {
    brl(c as f64 / 100.0)
}

/// a × b ÷ c em inteiros, arredondado ao mais próximo. Zero se c = 0.
fn proporcao(a: i64, b: i64, c: i64) -> i64 {
    if c == 0 {
        return 0;
    }
    let (n, d) = if c < 0 { (-(a as i128) * b as i128, -(c as i128)) } else { (a as i128 * b as i128, c as i128) };
    (2 * n + d).div_euclid(2 * d) as i64
}

fn mediana(v: &[i64]) -> i64 {
    let mut v = v.to_vec();
    v.sort_unstable();
    match v.len() {
        0 => 0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]).div_euclid(2),
    }
}

/// Reparte o total pelos pesos. Arredonda o acumulado, não cada parte: o resto
/// se espalha e a soma das partes é o total, ao centavo. Sem pesos, por igual.
pub fn repartir(total: i64, pesos: &[i64]) -> Vec<i64> {
    let soma: i64 = pesos.iter().sum();
    let iguais = soma <= 0 || pesos.iter().any(|p| *p < 0);
    let soma = if iguais { pesos.len() as i64 } else { soma };
    let (mut peso, mut antes) = (0i64, 0i64);
    pesos
        .iter()
        .map(|p| {
            peso += if iguais { 1 } else { *p };
            let ate = proporcao(total, peso, soma);
            let parte = ate - antes;
            antes = ate;
            parte
        })
        .collect()
}

fn dias_do_mes(competencia: &str) -> u32 {
    fim_do_mes(competencia).map_or(30, |d| d.day())
}

fn dm(d: NaiveDate) -> String {
    format!("{:02}/{:02}", d.day(), d.month())
}

fn data_br(s: &str) -> String {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map(dm).unwrap_or_else(|_| s.to_string())
}

fn pct(parte: i64, total: i64) -> String {
    format!("{:.1}%", if total == 0 { 0.0 } else { parte as f64 / total as f64 * 100.0 }).replace('.', ",")
}

// ---------------------------------------------------------------- classificação

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Natureza {
    Venda,
    OutraReceita,
    Variavel,
    Imposto,
    Fixo,
}

/// Receita lançada em conta de gasto (devolução de compra, reembolso): abate o gasto.
fn estorno(m: &Movimento) -> bool {
    m.receita && tipo_do_grupo(&m.grupo) == Some("despesa")
}

/// A natureza sai do grupo da DRE; folha lançada em "Custos" é fixa.
fn natureza(m: &Movimento) -> Natureza {
    match (m.receita && !estorno(m), m.grupo.as_str()) {
        (true, "receitas_financeiras" | "outras_receitas") => Natureza::OutraReceita,
        (true, _) => Natureza::Venda,
        (false, "deducoes" | "impostos_sobre_lucro") => Natureza::Imposto,
        (false, "custos" | "receita_bruta") if !e_folha(&m.conta) => Natureza::Variavel,
        _ => Natureza::Fixo,
    }
}

/// O valor dentro da natureza: o estorno entra negativo.
fn valor(m: &Movimento) -> i64 {
    if estorno(m) { -m.centavos } else { m.centavos }
}

/// Quantos lançamentos contam para saber se a conta já chegou: o estorno não é a conta.
fn vezes(m: &Movimento) -> i64 {
    if estorno(m) { 0 } else { m.qtd }
}

/// O gasto do movimento, já com o estorno abatido. `None`: é receita.
pub fn gasto(m: &Movimento) -> Option<i64> {
    (!m.receita || estorno(m)).then(|| valor(m))
}

fn soma(mes: &[Movimento], filtro: impl Fn(&Movimento) -> bool) -> i64 {
    mes.iter().filter(|m| filtro(m)).map(valor).sum()
}

fn vendas(mes: &Mes) -> i64 {
    soma(&mes.movimentos, |m| natureza(m) == Natureza::Venda)
}

fn resultado_lancado(movs: &[Movimento]) -> i64 {
    movs.iter().map(|m| if m.receita { m.centavos } else { -m.centavos }).sum()
}

/// O que uma conta fez em cada mês da janela.
#[derive(Default, Clone)]
struct Historico {
    totais: Vec<i64>,
    qtds: Vec<i64>,
    primeiro_dia: u32,
}

impl Historico {
    fn recorrente(&self, meses: usize) -> bool {
        self.totais.len() == meses
    }
}

fn historico_por_conta(hist: &[&Mes], n: Natureza) -> BTreeMap<String, Historico> {
    let mut saida: BTreeMap<String, Historico> = BTreeMap::new();
    for mes in hist {
        let mut do_mes: BTreeMap<&str, (i64, i64, u32)> = BTreeMap::new();
        for m in mes.movimentos.iter().filter(|m| natureza(m) == n) {
            let e = do_mes.entry(&m.conta).or_insert((0, 0, 31));
            *e = (e.0 + valor(m), e.1 + vezes(m), e.2.min(m.dia));
        }
        for (c, (total, q, dia)) in do_mes {
            let h = saida.entry(c.to_string()).or_insert_with(|| Historico { primeiro_dia: 31, ..Default::default() });
            h.totais.push(total);
            h.qtds.push(q);
            h.primeiro_dia = h.primeiro_dia.min(dia);
        }
    }
    saida
}

// ---------------------------------------------------------------- estimativa do mês

/// Os totais do mês vistos no fim do dia `corte`, e como cada um se reparte nos dias.
#[derive(Debug, Clone)]
struct Estimativa {
    corte: u32,
    completo: bool,
    /// Vendas por dia: reais até o corte, previstas depois.
    vendas: Vec<i64>,
    outras: Vec<i64>,
    /// Receita lançada em conta de gasto, já abatida dos gastos.
    estornos: i64,
    vendas_ate: i64,
    vendas_resto: i64,
    /// Média do que entrou depois do corte nos meses anteriores e o ritmo do mês (10.000 = igual).
    resto_habitual: i64,
    ritmo: i64,
    variavel: i64,
    variavel_lancado: i64,
    imposto: i64,
    imposto_lancado: i64,
    hist_vendas: i64,
    hist_variavel: i64,
    hist_imposto: i64,
    fixas: Vec<ContaFixa>,
    fora: Vec<(u32, ForaDoPadrao)>,
    faltando: Vec<(String, i64)>,
}

impl Estimativa {
    fn fixo(&self) -> i64 {
        self.fixas.iter().map(|f| f.usado).sum()
    }
    fn total(&self) -> Valores {
        Valores {
            receita: self.vendas.iter().sum::<i64>() + self.outras.iter().sum::<i64>(),
            custo_variavel: self.variavel,
            custo_fixo: self.fixo(),
            fora_do_padrao: self.fora.iter().map(|f| f.1.valor).sum(),
            imposto: self.imposto,
            resultado: 0,
        }
        .fechar()
    }
    /// Dia a dia; a soma é [`Self::total`], ao centavo.
    fn serie(&self) -> Vec<Valores> {
        let n = self.vendas.len();
        let variavel = repartir(self.variavel, &self.vendas);
        let imposto = repartir(self.imposto, &self.vendas);
        let fixo = repartir(self.fixo(), &vec![1; n]);
        let mut fora = vec![0i64; n];
        for (dia, f) in &self.fora {
            fora[(*dia as usize).clamp(1, n) - 1] += f.valor;
        }
        (0..n)
            .map(|i| {
                Valores {
                    receita: self.vendas[i] + self.outras[i],
                    custo_variavel: variavel[i],
                    custo_fixo: fixo[i],
                    fora_do_padrao: fora[i],
                    imposto: imposto[i],
                    resultado: 0,
                }
                .fechar()
            })
            .collect()
    }
    fn ate_corte(&self) -> Valores {
        let mut v = Valores::default();
        self.serie().iter().take(self.corte as usize).for_each(|d| v.somar(d));
        v
    }
    fn acumulado_ate_corte(&self) -> i64 {
        self.ate_corte().resultado
    }
}

/// Os `JANELA` meses imediatamente antes de `indice` que têm lançamento.
fn janela(meses: &[Mes], indice: usize) -> Vec<&Mes> {
    meses[indice.saturating_sub(JANELA)..indice].iter().filter(|m| !m.movimentos.is_empty()).collect()
}

/// Estima o mês com o que se sabe no fim do dia `corte`. Receita com data depois do corte não
/// conta; despesa já lançada com data à frente conta (é um gasto conhecido). Com `hist` curto
/// demais e mês incompleto, devolve só o lançado, até o corte.
fn estimar(competencia: &str, movs: &[Movimento], hist: &[&Mes], corte: u32, completo: bool) -> Estimativa {
    let dias = dias_do_mes(competencia);
    let corte = if completo { dias } else { corte.min(dias) };
    let com_historico = hist.len() >= MINIMO_HISTORICO;
    let projeta = com_historico && !completo;
    // sem projeção, a série para no último dia com dado
    let tamanho = if projeta || completo { dias } else { corte };
    let movs: Vec<&Movimento> = movs.iter().filter(|m| m.dia <= corte || (projeta && !m.receita)).collect();

    // ---- receita
    let (mut vendas_dia, mut outras) = (vec![0i64; tamanho as usize], vec![0i64; tamanho as usize]);
    for m in &movs {
        match natureza(m) {
            Natureza::Venda => vendas_dia[m.dia as usize - 1] += m.centavos,
            Natureza::OutraReceita => outras[m.dia as usize - 1] += m.centavos,
            _ => {}
        }
    }
    let vendas_ate: i64 = vendas_dia.iter().sum();
    let hist_vendas: i64 = hist.iter().map(|m| vendas(m)).sum();
    let restam = (dias - corte) as i64;
    let (mut resto_habitual, mut ritmo) = (0, 10_000);
    if projeta && restam > 0 {
        let (mut antes, mut depois, mut dias_depois, mut dias_hist) = (0, 0, 0, 0);
        for h in hist {
            let n = dias_do_mes(&h.competencia);
            dias_hist += n as i64;
            dias_depois += n.saturating_sub(corte) as i64;
            antes += soma(&h.movimentos, |m| natureza(m) == Natureza::Venda && m.dia <= corte);
            depois += soma(&h.movimentos, |m| natureza(m) == Natureza::Venda && m.dia > corte);
        }
        resto_habitual = if dias_depois > 0 { proporcao(depois, restam, dias_depois) } else { proporcao(hist_vendas, restam, dias_hist) };
        if antes > 0 {
            // poucas vendas dizem pouco sobre o ritmo: com `VENDAS_MEIO_PESO` ele conta pela metade
            let q: i64 = movs.iter().filter(|m| natureza(m) == Natureza::Venda).map(|m| m.qtd).sum();
            let bruto = proporcao(vendas_ate * hist.len() as i64, 10_000, antes).clamp(5_000, 20_000);
            ritmo = 10_000 + proporcao(bruto - 10_000, q, q + VENDAS_MEIO_PESO);
        }
    }
    let vendas_resto = proporcao(resto_habitual, ritmo, 10_000);
    if projeta && restam > 0 {
        for (i, v) in repartir(vendas_resto, &vec![1; restam as usize]).into_iter().enumerate() {
            vendas_dia[corte as usize + i] = v;
        }
    }
    let vendas_mes = vendas_ate + vendas_resto;

    // ---- o que anda com a receita: taxa dos meses anteriores, nunca menos que o já lançado
    let de = |n: Natureza| movs.iter().filter(move |m| natureza(m) == n);
    let hist_de = |n: Natureza| hist.iter().map(|h| soma(&h.movimentos, |m| natureza(m) == n)).sum::<i64>();
    let (hist_variavel, hist_imposto) = (hist_de(Natureza::Variavel), hist_de(Natureza::Imposto));
    let variavel_lancado: i64 = de(Natureza::Variavel).map(|m| valor(m)).sum();
    let variavel = if projeta { variavel_lancado.max(proporcao(hist_variavel, vendas_mes, hist_vendas)) } else { variavel_lancado };
    let imposto_lancado: i64 = de(Natureza::Imposto).map(|m| valor(m)).sum();
    let mut faltando = Vec::new();
    let mut imposto = imposto_lancado;
    if com_historico {
        let habitos = historico_por_conta(hist, Natureza::Imposto);
        let contas: BTreeSet<&String> = habitos.keys().chain(de(Natureza::Imposto).map(|m| &m.conta)).collect();
        imposto = 0;
        for c in contas {
            let (lancado, q) = de(Natureza::Imposto).filter(|m| m.conta == *c).fold((0, 0), |a, m| (a.0 + valor(m), a.1 + vezes(m)));
            let h = habitos.get(c);
            let total_h: i64 = h.map_or(0, |h| h.totais.iter().sum());
            if completo {
                imposto += lancado;
                if q == 0 && h.is_some_and(|h| h.recorrente(hist.len())) {
                    faltando.push((c.clone(), proporcao(total_h, vendas_mes, hist_vendas)));
                }
                continue;
            }
            // a guia do mês chegou na época de sempre: vale o real, e a taxa só sobre o que falta vender
            let chegou = h.is_some_and(|h| h.recorrente(hist.len()) && q >= mediana(&h.qtds) && corte >= h.primeiro_dia);
            imposto += if chegou {
                lancado + proporcao(total_h, vendas_resto, hist_vendas)
            } else {
                lancado.max(proporcao(total_h, vendas_mes, hist_vendas))
            };
        }
    }

    // ---- fixo e fora do padrão, conta por conta
    let habitos = if com_historico { historico_por_conta(hist, Natureza::Fixo) } else { BTreeMap::new() };
    let nomes: BTreeSet<&String> = habitos.iter().filter(|(_, h)| h.recorrente(hist.len())).map(|(c, _)| c).chain(de(Natureza::Fixo).map(|m| &m.conta)).collect();
    let (mut fixas, mut fora) = (Vec::new(), Vec::new());
    let data = |dia: u32| format!("{competencia}-{dia:02}");
    for c in nomes {
        let mut da_conta: Vec<&&Movimento> = de(Natureza::Fixo).filter(|m| m.conta == *c).collect();
        da_conta.sort_by_key(|m| m.dia);
        let lancado: i64 = da_conta.iter().map(|m| valor(m)).sum();
        let q: i64 = da_conta.iter().map(|m| vezes(m)).sum();
        if !com_historico {
            fixas.push(ContaFixa { conta: c.clone(), estado: "chegou", previsto: None, lancado, usado: lancado });
            continue;
        }
        let Some(h) = habitos.get(c).filter(|h| h.recorrente(hist.len())) else {
            let vezes = habitos.get(c).map_or(0, |h| h.totais.len());
            let motivo = if vezes == 0 {
                format!("Não apareceu nos {} meses anteriores: não é conta de todo mês.", hist.len())
            } else {
                format!("Apareceu em {vezes} dos {} meses anteriores: não é conta de todo mês.", hist.len())
            };
            for m in da_conta {
                fora.push((m.dia, ForaDoPadrao { conta: c.clone(), data: data(m.dia), valor: valor(m), motivo: motivo.clone() }));
            }
            continue;
        };
        let previsto = mediana(&h.totais).max(0);
        let habitual = mediana(&h.qtds);
        let total = if completo {
            lancado
        } else if habitual > MAX_MENSAL {
            // conta frequente: o que já veio mais o previsto dos dias que faltam
            let ate: i64 = da_conta.iter().filter(|m| m.dia <= corte).map(|m| valor(m)).sum();
            lancado.max(ate + proporcao(previsto, restam, dias as i64))
        } else if q >= habitual {
            lancado
        } else {
            lancado.max(previsto)
        };
        let alto = lancado as f64 > previsto as f64 * (1.0 + ALTA_MINIMA_DESPESA);
        let excesso = if alto && lancado - previsto >= (PICO_MINIMO * 100.0) as i64 { lancado - previsto } else { 0 };
        if excesso > 0 {
            // o que passou do habitual cai no dia em que passou (com estorno no meio, até o excesso líquido)
            let (mut acumulado, mut resta) = (0, excesso);
            for m in &da_conta {
                let antes = acumulado.max(previsto);
                acumulado += valor(m);
                if acumulado > antes && resta > 0 {
                    let passou = (acumulado - antes).min(resta);
                    resta -= passou;
                    let motivo = format!("{} no mês contra {} de costume (mediana dos {} meses anteriores).", rs(lancado), rs(previsto), hist.len());
                    fora.push((m.dia, ForaDoPadrao { conta: c.clone(), data: data(m.dia), valor: passou, motivo }));
                }
            }
        }
        let estado = match (q, completo) {
            (0, true) => "nao_chegou",
            (0, false) => "previsto",
            (_, true) => "chegou",
            _ if habitual > MAX_MENSAL || q < habitual => "parcial",
            _ => "chegou",
        };
        if estado == "nao_chegou" {
            faltando.push((c.clone(), previsto));
        }
        fixas.push(ContaFixa { conta: c.clone(), estado, previsto: Some(previsto), lancado, usado: total - excesso });
    }
    fixas.sort_by(|a, b| b.usado.cmp(&a.usado).then_with(|| a.conta.cmp(&b.conta)));
    fora.sort_by(|a, b| b.1.valor.cmp(&a.1.valor).then_with(|| a.0.cmp(&b.0)));

    Estimativa {
        corte,
        completo,
        vendas: vendas_dia,
        outras,
        estornos: movs.iter().filter(|m| estorno(m)).map(|m| m.centavos).sum(),
        vendas_ate,
        vendas_resto,
        resto_habitual,
        ritmo,
        variavel,
        variavel_lancado,
        imposto,
        imposto_lancado,
        hist_vendas,
        hist_variavel,
        hist_imposto,
        fixas,
        fora,
        faltando,
    }
}

// ---------------------------------------------------------------- até onde vai o dado

fn dias_de_venda(mes: &Mes) -> impl Iterator<Item = NaiveDate> + '_ {
    mes.movimentos
        .iter()
        .filter(|m| natureza(m) == Natureza::Venda)
        .filter_map(|m| NaiveDate::parse_from_str(&format!("{}-{:02}", mes.competencia, m.dia), "%Y-%m-%d").ok())
}

/// O mês acabou e o dado dele chegou inteiro.
pub fn completo(e: &Entrada) -> bool {
    let acabou = fim_do_mes(&e.atual.competencia).is_some_and(|f| f < e.hoje);
    acabou && !e.atual.movimentos.is_empty() && (e.dado_depois || e.aprovado.is_some() || ultimo_dia(e).0 == dias_do_mes(&e.atual.competencia))
}

/// Último dia do mês com dado confiável (0 = nenhum) e os avisos.
fn ultimo_dia(e: &Entrada) -> (u32, Vec<String>) {
    let mut avisos = Vec::new();
    let do_mes = |d: Option<NaiveDate>| d.filter(|d| competencia_de(*d) == e.atual.competencia);
    let fontes: Vec<&Fonte> = e.fontes.iter().filter(|f| f.alimenta == "resultado" && f.tipo != "ajuste").collect();
    // com mais de uma fonte de vendas, vale a mais atrasada
    let de_venda = fontes.iter().filter(|f| do_mes(f.ultima_receita).is_some()).filter_map(|f| do_mes(f.ultima)).min();
    let Some(mut ate) = de_venda.or_else(|| fontes.iter().filter_map(|f| do_mes(f.ultima)).max()) else {
        return (0, avisos);
    };
    // dias seguidos sem venda além do que já aconteceu: é dado que falta, não venda zero
    let mut datas: Vec<NaiveDate> = e.anteriores.iter().rev().take(JANELA).flat_map(dias_de_venda).collect();
    let no_mes: Vec<NaiveDate> = dias_de_venda(&e.atual).filter(|d| *d <= ate).collect();
    datas.extend(&no_mes);
    datas.sort_unstable();
    let maior = datas.windows(2).map(|p| (p[1] - p[0]).num_days()).max();
    match (no_mes.iter().max(), maior) {
        (Some(ultima), Some(maior)) if (ate - *ultima).num_days() > maior.max(1) => {
            avisos.push(format!(
                "Há despesas até {}, mas a última venda é de {}. O maior intervalo sem venda até aqui foi de {}: tratamos como dado que ainda não chegou, não como venda zero.",
                dm(ate),
                dm(*ultima),
                qtd(maior, "dia", "dias")
            ));
            ate = *ultima;
        }
        (None, Some(_)) => avisos.push("Nenhuma venda lançada neste mês: confira se o dado já chegou.".into()),
        _ => {}
    }
    (ate.day(), avisos)
}

/// O dia do mês até onde a conta usa o dado (0 = nenhum). No mês completo, o último dia.
pub fn corte(e: &Entrada) -> u32 {
    if completo(e) { dias_do_mes(&e.atual.competencia) } else { ultimo_dia(e).0 }
}

/// Só os gastos fora do padrão do mês, sem a projeção (usado nos avisos do mês em curso).
/// `None` = sem meses anteriores suficientes para saber.
pub fn fora_do_padrao(e: &Entrada) -> Option<Vec<ForaDoPadrao>> {
    let hist = janela(&e.anteriores, e.anteriores.len());
    (hist.len() >= MINIMO_HISTORICO)
        .then(|| estimar(&e.atual.competencia, &e.atual.movimentos, &hist, corte(e), completo(e)).fora.into_iter().map(|f| f.1).collect())
}

// ---------------------------------------------------------------- erro medido

/// Refaz a projeção nos meses anteriores, no mesmo dia do mês. Cada mês usa só os lançamentos
/// com competência até aquele dia e os meses antes dele. `meses` em ordem crescente.
pub fn medir_erro(meses: &[Mes], dia: u32) -> Vec<Teste> {
    let inicio = meses.len().saturating_sub(MESES_TESTE);
    (inicio..meses.len())
        .filter(|i| !meses[*i].movimentos.is_empty())
        .filter_map(|i| {
            let hist = janela(meses, i);
            if hist.len() < MINIMO_HISTORICO {
                return None;
            }
            let m = &meses[i];
            let dia = dia.min(dias_do_mes(&m.competencia));
            let sabido: Vec<Movimento> = m.movimentos.iter().filter(|x| x.dia <= dia).cloned().collect();
            let projetado = estimar(&m.competencia, &sabido, &hist, dia, false).total().resultado;
            let realizado = resultado_lancado(&m.movimentos);
            Some(Teste { competencia: m.competencia.clone(), dia, projetado, realizado, erro: realizado - projetado })
        })
        .collect()
}

fn projetar(resultado: i64, meses: &[Mes], dia: u32) -> Projecao {
    let testes = medir_erro(meses, dia);
    if testes.len() < MINIMO_TESTES {
        let sem_faixa = Some(format!(
            "Ainda não dá para medir o erro: a projeção foi refeita em {} e são precisos pelo menos {MINIMO_TESTES}.",
            qtd(testes.len() as i64, "mês anterior", "meses anteriores")
        ));
        return Projecao { resultado, minimo: None, maximo: None, erro_mediano: None, sem_faixa, testes };
    }
    let erros: Vec<i64> = testes.iter().map(|t| t.erro).collect();
    let tamanhos: Vec<i64> = erros.iter().map(|e| e.abs()).collect();
    Projecao {
        resultado,
        minimo: Some(resultado + erros.iter().copied().min().unwrap_or(0).min(0)),
        maximo: Some(resultado + erros.iter().copied().max().unwrap_or(0).max(0)),
        erro_mediano: Some(mediana(&tamanhos)),
        sem_faixa: None,
        testes,
    }
}

// ---------------------------------------------------------------- montagem

fn equilibrio(e: &Estimativa, competencia: &str, tem_base: bool) -> Equilibrio {
    let t = e.total();
    let a_cobrir = t.custo_fixo + t.fora_do_padrao;
    let base = |texto: &str| Equilibrio { estado: "sem_base", data: None, falta_vender: None, a_cobrir, texto: texto.into(), passos: vec![] };
    if !tem_base {
        return base("Sem histórico para saber o custo fixo do mês inteiro.");
    }
    if a_cobrir <= 0 {
        return base("O mês não tem custo fixo lançado nem previsto.");
    }
    // o que sobra de cada venda depois do custo variável e do imposto
    let mut acumulado = 0;
    let mut ate_corte = 0;
    let mut dia = None;
    for (i, v) in e.serie().iter().enumerate() {
        acumulado += v.receita - v.custo_variavel - v.imposto;
        if (i as u32) < e.corte {
            ate_corte = acumulado;
        }
        // o dia só vale se dali até o fim do mês a conta continuar coberta
        dia = if acumulado >= a_cobrir { dia.or(Some(i as u32 + 1)) } else { None };
    }
    let data = dia.map(|d| format!("{competencia}-{d:02}"));
    let (venda, sobra): (i64, i64) = (e.vendas.iter().sum(), e.vendas.iter().sum::<i64>() - t.custo_variavel - t.imposto);
    let falta = (a_cobrir - ate_corte).max(0);
    // para cima: faltar um centavo ainda é faltar
    let falta_vender = (sobra > 0).then(|| ((falta as i128 * venda as i128 + sobra as i128 - 1) / sobra as i128) as i64);
    let ate = if e.completo { "no mês".to_string() } else { format!("até o dia {}", e.corte) };
    let mut passos = vec![
        format!("A cobrir: {} de custo fixo do mês inteiro + {} fora do padrão = {}.", rs(t.custo_fixo), rs(t.fora_do_padrao), rs(a_cobrir)),
        format!("Já sobrou da receita, depois do custo variável e do imposto, {ate}: {}.", rs(ate_corte)),
    ];
    if falta > 0 {
        passos.push(format!("Falta cobrir: {} − {} = {}.", rs(a_cobrir), rs(ate_corte), rs(falta)));
    }
    if let Some(v) = falta_vender.filter(|v| *v > 0) {
        passos.push(format!("De {} de vendas do mês sobram {}. Falta vender: {} × {} ÷ {} = {}.", rs(venda), rs(sobra), rs(falta), rs(venda), rs(sobra), rs(v)));
    }
    if let Some(d) = &data {
        let previsto = if dia.is_some_and(|d| d > e.corte) { " previsto" } else { "" };
        passos.push(format!("Dia{previsto} em que o que sobrou chega a {}: {}.", rs(a_cobrir), data_br(d)));
    }
    if let Some(d) = dia.filter(|d| *d <= e.corte) {
        return Equilibrio {
            estado: "ja_se_pagou",
            texto: format!(
                "O mês se pagou em {}: o que sobrou das vendas cobriu {} de custo fixo{}.",
                data_br(&format!("{competencia}-{d:02}")),
                rs(a_cobrir),
                if t.fora_do_padrao > 0 { " e gastos fora do padrão" } else { "" }
            ),
            data,
            falta_vender: Some(0),
            a_cobrir,
            passos,
        };
    }
    let Some(falta_vender) = falta_vender else {
        return Equilibrio {
            estado: "nao_se_paga",
            data: None,
            falta_vender: None,
            a_cobrir,
            texto: "As vendas não cobrem nem o custo variável e o imposto: vender mais, com essa margem, não paga o mês.".into(),
            passos,
        };
    };
    let conta = format!("de cada R$ 100 vendidos sobram {} depois do custo variável e do imposto", rs(proporcao(10_000, sobra, venda)));
    match data {
        Some(d) => Equilibrio {
            estado: "previsto",
            texto: format!("No ritmo previsto, o mês se paga em {}. Falta vender {}: {conta}.", data_br(&d), rs(falta_vender)),
            data: Some(d),
            falta_vender: Some(falta_vender),
            a_cobrir,
            passos,
        },
        None => Equilibrio {
            estado: "nao_se_paga",
            data: None,
            falta_vender: Some(falta_vender),
            a_cobrir,
            passos,
            texto: format!("{} vender {}: {conta}.", if e.completo { "O mês não se pagou. Faltou" } else { "No ritmo previsto, o mês não se paga. Falta" }, rs(falta_vender)),
        },
    }
}

/// Início (dia) de cada período do mês.
fn inicios(competencia: &str, ultimo: u32, p: Periodo) -> Vec<u32> {
    let segunda = |d: u32| {
        NaiveDate::parse_from_str(&format!("{competencia}-{d:02}"), "%Y-%m-%d").is_ok_and(|x| x.weekday() == chrono::Weekday::Mon)
    };
    (1..=ultimo)
        .filter(|d| {
            *d == 1
                || match p {
                    Periodo::Dia => true,
                    Periodo::Semana => segunda(*d),
                    Periodo::Quinzena => *d == 16,
                    Periodo::Mes => false,
                }
        })
        .collect()
}

fn agrupar(e: &Estimativa, competencia: &str, movs: &[Movimento], p: Periodo) -> Vec<Faixa> {
    let serie = e.serie();
    let total = e.total();
    let vendas_mes: i64 = e.vendas.iter().sum();
    let ultimo = serie.len() as u32;
    let com_lancamento: BTreeSet<u32> = movs.iter().map(|m| m.dia).collect();
    let inicios = inicios(competencia, ultimo, p);
    let mut acumulado = 0;
    inicios
        .iter()
        .enumerate()
        .map(|(i, ini)| {
            let fim = inicios.get(i + 1).map_or(ultimo, |x| x - 1);
            let mut v = Valores::default();
            for d in &serie[*ini as usize - 1..fim as usize] {
                v.somar(d);
            }
            let anterior = acumulado;
            acumulado += v.resultado;
            let previstos = fim.saturating_sub(e.corte.max(ini - 1));
            let com_dado = (*ini..=fim).filter(|d| *d <= e.corte && com_lancamento.contains(d)).count() as u32;
            let estado = match (previstos, com_dado) {
                (0, 0) => "sem_lancamento",
                (0, _) => "com_dado",
                (n, _) if n == fim - ini + 1 => "previsto",
                _ => "parcial",
            };
            let vendas: i64 = e.vendas[*ini as usize - 1..fim as usize].iter().sum();
            let andam = |nome: &str, valor: i64, do_mes: i64| {
                if vendas_mes > 0 {
                    format!("{nome}: {} do mês × {} ÷ {} de vendas = {}.", rs(do_mes), rs(vendas), rs(vendas_mes), rs(valor))
                } else {
                    format!("{nome}: {} do mês, sem vendas para repartir: por igual entre os dias = {}.", rs(do_mes), rs(valor))
                }
            };
            let mut passos = vec![
                match estado {
                    "previsto" => format!("Receita prevista: {}.", rs(v.receita)),
                    "sem_lancamento" => "Nenhum lançamento: não dá para dizer se foi zero ou se falta dado.".to_string(),
                    "parcial" => format!("Receita lançada até {:02} e prevista depois: {}.", e.corte, rs(v.receita)),
                    _ => format!("Receita lançada: {}.", rs(v.receita)),
                },
                andam("Custo variável", v.custo_variavel, total.custo_variavel),
                andam("Imposto", v.imposto, total.imposto),
                format!("Custo fixo: {} do mês ÷ {ultimo} dias × {} = {}.", rs(total.custo_fixo), fim - ini + 1, rs(v.custo_fixo)),
            ];
            if v.fora_do_padrao != 0 {
                passos.push(format!("Fora do padrão, inteiro no dia em que chegou: {}.", rs(v.fora_do_padrao)));
            }
            passos.push(format!("Resultado: {}. Acumulado: {} + {} = {}.", rs(v.resultado), rs(anterior), rs(v.resultado), rs(acumulado)));
            Faixa {
                inicio: format!("{competencia}-{ini:02}"),
                fim: format!("{competencia}-{fim:02}"),
                estado,
                dias_com_dado: com_dado,
                dias_previstos: previstos,
                valores: v,
                acumulado,
                passos,
            }
        })
        .collect()
}

fn mudanca(e: &Entrada, hist: &[&Mes], agora: &Estimativa) -> Option<Mudanca> {
    if agora.corte < 2 {
        return None;
    }
    let comp = &e.atual.competencia;
    let sem_o_dia: Vec<Movimento> = e.atual.movimentos.iter().filter(|m| m.dia != agora.corte).cloned().collect();
    let ontem = estimar(comp, &sem_o_dia, hist, agora.corte - 1, false);
    let (a, o) = (agora.total(), ontem.total());
    let causas = [
        ("Receita prevista do mês", a.receita - o.receita),
        ("Custo variável", o.custo_variavel - a.custo_variavel),
        ("Imposto", o.imposto - a.imposto),
        ("Custo fixo", o.custo_fixo - a.custo_fixo),
        ("Fora do padrão", o.fora_do_padrao - a.fora_do_padrao),
    ];
    Some(Mudanca {
        data: format!("{comp}-{:02}", agora.corte),
        data_anterior: format!("{comp}-{:02}", agora.corte - 1),
        acumulado_anterior: ontem.acumulado_ate_corte(),
        acumulado: agora.acumulado_ate_corte(),
        projecao_anterior: o.resultado,
        projecao: a.resultado,
        variacao: a.resultado - o.resultado,
        causas: causas.into_iter().filter(|c| c.1 != 0).map(|(rotulo, efeito)| Causa { rotulo, efeito }).collect(),
        lancamentos: e
            .do_dia
            .iter()
            .map(|l| LancamentoSaida {
                descricao: l.descricao.clone(),
                conta: l.conta.clone(),
                tipo: if l.receita { "receita" } else { "despesa" },
                valor: l.centavos,
            })
            .collect(),
    })
}

fn contas(e: &Estimativa, hist: usize, projecao: Option<&Projecao>) -> Vec<Conta> {
    let t = e.total();
    let projeta = projecao.is_some();
    let conta = |chave, titulo, valor, passos, premissas| Conta { chave, titulo, valor, passos, premissas };
    let outras: i64 = e.outras.iter().sum();
    let mut receita = vec![format!("Vendas lançadas até o dia {}: {}.", e.corte, rs(e.vendas_ate))];
    if projeta {
        receita.push(format!(
            "Falta entrar: {} (média do que entrou depois do dia {} nos {hist} meses anteriores) × {} (ritmo deste mês) = {}.",
            rs(e.resto_habitual),
            e.corte,
            format!("{:.4}", e.ritmo as f64 / 10_000.0).replace('.', ","),
            rs(e.vendas_resto)
        ));
    }
    if outras != 0 {
        receita.push(format!("Outras receitas lançadas: {}.", rs(outras)));
    }
    receita.push(format!("Receita do mês: {}.", rs(t.receita)));
    if e.estornos != 0 {
        receita.push(format!("Estornos de gasto: {}. Aqui eles abatem o gasto; nas outras telas, a \"Receita do mês\" soma os dois: {}.", rs(e.estornos), rs(t.receita + e.estornos)));
    }
    let que_anda = |historico: i64, lancado: i64, total: i64, nome: &str| {
        if !projeta {
            return vec![format!("{nome} no mês: {}.", rs(total))];
        }
        let vendas: i64 = e.vendas.iter().sum();
        vec![
            format!("Nos {hist} meses anteriores: {} ÷ {} de vendas = {}.", rs(historico), rs(e.hist_vendas), pct(historico, e.hist_vendas)),
            format!("Sobre {} de vendas do mês: {}.", rs(vendas), rs(proporcao(historico, vendas, e.hist_vendas))),
            format!("Já lançado: {}. Usado no mês: {}.", rs(lancado), rs(total)),
        ]
    };
    let mut fixo: Vec<String> = e
        .fixas
        .iter()
        .map(|f| match f.estado {
            "previsto" => format!("{}: {} previsto, ainda não chegou.", f.conta, rs(f.usado)),
            "parcial" => format!("{}: {} ({} lançado, o resto previsto).", f.conta, rs(f.usado), rs(f.lancado)),
            "nao_chegou" => format!("{}: não foi lançado neste mês.", f.conta),
            _ => format!("{}: {} lançado.", f.conta, rs(f.usado)),
        })
        .collect();
    fixo.push(format!("Total: {} ÷ {} dias.", rs(t.custo_fixo), e.vendas.len()));
    let mut fora: Vec<String> = e.fora.iter().map(|(_, f)| format!("{}, {}: {}. {}", data_br(&f.data), f.conta, rs(f.valor), f.motivo)).collect();
    fora.push(format!("Total: {}.", rs(t.fora_do_padrao)));
    let mut resultado = vec![format!(
        "{} de receita − {} de custo variável − {} de imposto − {} de custo fixo − {} fora do padrão = {}.",
        rs(t.receita),
        rs(t.custo_variavel),
        rs(t.imposto),
        rs(t.custo_fixo),
        rs(t.fora_do_padrao),
        rs(t.resultado)
    )];
    let mut premissas = vec![];
    if let Some(p) = projecao {
        resultado.extend(p.testes.iter().map(|x| {
            format!("Teste em {}, dia {}: projetou {}, deu {} (erro de {}).", crate::fpa::mes_curto(&x.competencia), x.dia, rs(x.projetado), rs(x.realizado), rs(x.erro))
        }));
        premissas.push(match (&p.sem_faixa, p.minimo, p.maximo) {
            (None, Some(a), Some(b)) => format!("Faixa: a projeção mais o pior erro para baixo e para cima dos meses testados = {} a {}.", rs(a), rs(b)),
            _ => p.sem_faixa.clone().unwrap_or_default(),
        });
        premissas.push("Os testes usam a data de competência: lançamento que chegou atrasado conta como se fosse conhecido no dia.".into());
    }
    let a = e.ate_corte();
    let acumulado = vec![
        format!(
            "{} de receita − {} de custo variável − {} de imposto − {} de custo fixo − {} fora do padrão = {}.",
            rs(a.receita),
            rs(a.custo_variavel),
            rs(a.imposto),
            rs(a.custo_fixo),
            rs(a.fora_do_padrao),
            rs(a.resultado)
        ),
        format!("Custo fixo: {} do mês, repartido por igual em {} dias; aqui, a parte de {}.", rs(t.custo_fixo), e.vendas.len(), qtd(e.corte as i64, "dia", "dias")),
    ];
    vec![
        conta(
            "acumulado",
            if e.completo { "Resultado do mês" } else { "Resultado até o último dia com dado" },
            a.resultado,
            acumulado,
            vec!["Custo variável e imposto acompanham as vendas de cada dia; não é a soma do que foi pago até aqui.".into()],
        ),
        conta("receita", "Receita do mês", t.receita, receita, vec!["Ritmo = vendas até aqui contra a média dos meses anteriores (entre metade e o dobro), com peso de vendas ÷ (vendas + 100): poucas vendas dizem pouco.".into()]),
        conta(
            "custo_variavel",
            "Custo variável",
            t.custo_variavel,
            que_anda(e.hist_variavel, e.variavel_lancado, t.custo_variavel, "Custos lançados"),
            vec!["Variável é o grupo Custos da DRE, menos folha. Se o lançado passar da conta, vale o lançado.".into()],
        ),
        conta(
            "imposto",
            "Imposto",
            t.imposto,
            que_anda(e.hist_imposto, e.imposto_lancado, t.imposto, "Impostos lançados"),
            vec!["Imposto é o grupo Deduções mais IRPJ e CSLL. É estimativa, não apuração.".into()],
        ),
        conta(
            "custo_fixo",
            "Custo fixo",
            t.custo_fixo,
            fixo,
            vec!["Fixa é a despesa que apareceu em todos os meses da janela. O previsto é a mediana desses meses.".into()],
        ),
        conta(
            "fora_do_padrao",
            "Fora do padrão",
            t.fora_do_padrao,
            fora,
            vec!["Conta que não é de todo mês, ou o que passou do habitual em mais de 20% e pelo menos R$ 1.000,00.".into()],
        ),
        conta("resultado", if projeta { "Resultado projetado" } else { "Resultado" }, t.resultado, resultado, premissas),
    ]
}

/// Resultado do mês por período. `None` se a competência é inválida, ainda não começou ou não há
/// nenhum lançamento no mês nem nos anteriores.
pub fn montar(e: &Entrada, periodo: Periodo) -> Option<Resultado> {
    let comp = &e.atual.competencia;
    let fim = fim_do_mes(comp)?;
    if *comp > competencia_de(e.hoje) || (e.atual.movimentos.is_empty() && e.anteriores.iter().all(|m| m.movimentos.is_empty())) {
        return None;
    }
    let completo = completo(e);
    let (dia, mut avisos) = if completo { (fim.day(), vec![]) } else { ultimo_dia(e) };
    let hist = janela(&e.anteriores, e.anteriores.len());
    let est = estimar(comp, &e.atual.movimentos, &hist, dia, completo);
    let total = est.total();
    let com_historico = hist.len() >= MINIMO_HISTORICO;
    let projecao = (!completo && com_historico).then(|| projetar(total.resultado, &e.anteriores, dia));
    let sem_projecao = (!completo && !com_historico).then(|| {
        format!(
            "Só há {} com lançamentos antes deste. São precisos {MINIMO_HISTORICO} para saber o que se repete; até lá mostramos só o que já foi lançado.",
            qtd(hist.len() as i64, "mês", "meses")
        )
    });
    if dia == 0 && !completo {
        avisos.push("Este mês ainda não tem lançamentos: tudo o que aparece é previsão pelos meses anteriores.".into());
    }
    if projecao.is_some() {
        let (q, v) = e.atual.movimentos.iter().filter(|m| m.receita && m.dia > dia).fold((0, 0), |a, m| (a.0 + m.qtd, a.1 + m.centavos));
        if q > 0 {
            avisos.push(format!("{} com data depois do dia {dia} ({}) ainda não entram na conta.", qtd(q, "receita lançada", "receitas lançadas"), rs(v)));
        }
    }
    for (c, v) in &est.faltando {
        avisos.push(format!("{c} costuma vir todo mês (cerca de {}) e não está lançado neste.", rs(*v)));
    }
    if hist.is_empty() || !com_historico {
        avisos.push("Sem meses anteriores suficientes, nenhum gasto é apontado como fora do padrão.".into());
    }
    let previa = !(completo && e.aprovado == Some(total.resultado) && !e.dre_mudou);
    if let Some(a) = e.aprovado.filter(|a| *a != total.resultado) {
        avisos.push(format!("O fechamento aprovado tem resultado de {} e a base hoje dá {}: os dados mudaram depois da aprovação.", rs(a), rs(total.resultado)));
    }
    if e.dre_mudou && e.aprovado == Some(total.resultado) {
        avisos.push(format!("O resultado ainda é o do fechamento aprovado ({}), mas algum valor mudou de linha na DRE depois da aprovação.", rs(total.resultado)));
    }
    let ultima = e.atual.movimentos.iter().map(|m| m.dia).max().filter(|_| completo).unwrap_or(dia);
    Some(Resultado {
        competencia: comp.clone(),
        periodo: periodo.nome(),
        previa,
        situacao: if completo { "completo" } else if fim < e.hoje { "faltam_dados" } else { "em_curso" },
        dado_ate: (ultima > 0).then(|| format!("{comp}-{ultima:02}")),
        fontes: e
            .fontes
            .iter()
            .map(|f| FonteSaida {
                nome: f.nome.clone(),
                tipo: f.tipo.clone(),
                alimenta: f.alimenta,
                ate: f.ultima.map(iso),
                dias_atras: f.ultima.map(|u| (e.hoje.min(fim) - u).num_days()),
            })
            .collect(),
        total,
        acumulado_ate_o_dado: est.acumulado_ate_corte(),
        periodos: agrupar(&est, comp, &e.atual.movimentos, periodo),
        equilibrio: equilibrio(&est, comp, completo || com_historico),
        mudanca: projecao.is_some().then(|| mudanca(e, &hist, &est)).flatten(),
        contas: contas(&est, hist.len(), projecao.as_ref()),
        projecao,
        sem_projecao,
        custos_fixos: est.fixas.clone(),
        fora_do_padrao: est.fora.iter().map(|f| f.1.clone()).collect(),
        avisos,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn mov(dia: u32, reais: i64, conta: &str, grupo: &str) -> Movimento {
        Movimento { dia, receita: grupo == "receita_bruta", centavos: reais * 100, qtd: 1, conta: conta.into(), grupo: grupo.into() }
    }

    /// 5 vendas de R$ 1.000 (dias 5 a 25), insumos 1.500, DAS 500, aluguel 900 e salários 1.500:
    /// 5.000 − 1.500 − 500 − 2.400 = 600.
    fn mes(competencia: &str) -> Mes {
        let mut m: Vec<Movimento> = [5, 10, 15, 20, 25].iter().map(|d| mov(*d, 1000, "Vendas", "receita_bruta")).collect();
        m.push(mov(10, 1500, "Insumos", "custos"));
        m.push(mov(28, 500, "DAS", "deducoes"));
        m.push(mov(5, 900, "Aluguel", "despesas_operacionais"));
        m.push(mov(6, 1500, "Salários", "despesas_operacionais"));
        Mes { competencia: competencia.into(), movimentos: m }
    }

    fn data(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// Entrada com os meses anteriores iguais e o dado indo até o último lançamento.
    fn entrada(atual: Mes, anteriores: usize, hoje: &str) -> Entrada {
        let antes = |k: usize| crate::util::somar_meses(&atual.competencia, -(k as i32)).unwrap();
        let dia = |so_receita: bool| {
            let d = atual.movimentos.iter().filter(|m| !so_receita || m.receita).map(|m| m.dia).max()?;
            Some(data(&format!("{}-{d:02}", atual.competencia)))
        };
        Entrada {
            hoje: data(hoje),
            anteriores: (1..=MESES_ANTERIORES)
                .rev()
                .map(|k| if k <= anteriores { mes(&antes(k)) } else { Mes { competencia: antes(k), movimentos: vec![] } })
                .collect(),
            fontes: vec![Fonte { nome: "Planilha".into(), tipo: "planilha".into(), alimenta: "resultado", ultima: dia(false), ultima_receita: dia(true) }],
            dado_depois: false,
            aprovado: None,
            dre_mudou: false,
            do_dia: vec![],
            atual,
        }
    }

    fn ate(mut m: Mes, dia: u32) -> Mes {
        m.movimentos.retain(|x| x.dia <= dia);
        m
    }

    fn completa(comp: &str) -> Entrada {
        Entrada { dado_depois: true, ..entrada(mes(comp), 3, "2027-12-31") }
    }

    #[test]
    fn repartir_nao_perde_centavo() {
        assert_eq!(repartir(100, &[1, 1, 1]), vec![33, 34, 33]);
        assert_eq!(repartir(-100, &[1, 1, 1]).iter().sum::<i64>(), -100);
        assert_eq!(repartir(1000, &[3, 0, 1]), vec![750, 0, 250]);
        assert_eq!(repartir(10, &[0, 0]), vec![5, 5], "sem pesos, por igual");
        assert!(repartir(10, &[]).is_empty());
    }

    #[test]
    fn mes_completo_fecha_com_a_dre_em_28_30_e_31_dias() {
        for (comp, dias, semanas) in [("2026-02", 28, 5), ("2026-11", 30, 6), ("2026-10", 31, 5)] {
            let e = completa(comp);
            let dia = montar(&e, Periodo::Dia).unwrap();
            assert_eq!((dia.situacao, dia.periodos.len(), dia.previa), ("completo", dias, true));
            assert_eq!(dia.total, Valores { receita: 500_000, custo_variavel: 150_000, custo_fixo: 240_000, fora_do_padrao: 0, imposto: 50_000, resultado: 60_000 });
            for (p, n) in [(Periodo::Dia, dias), (Periodo::Semana, semanas), (Periodo::Quinzena, 2), (Periodo::Mes, 1)] {
                let r = montar(&e, p).unwrap();
                assert_eq!(r.periodos.len(), n, "{comp} {p:?}");
                let mut soma = Valores::default();
                r.periodos.iter().for_each(|x| soma.somar(&x.valores));
                assert_eq!(soma, r.total, "{comp} {p:?}");
                assert_eq!(r.periodos.last().unwrap().acumulado, resultado_lancado(&e.atual.movimentos), "igual à DRE");
            }
            assert!(dia.projecao.is_none() && dia.mudanca.is_none() && dia.avisos.is_empty(), "{:?}", dia.avisos);
        }
    }

    #[test]
    fn dia_a_dia_conferido_a_mao() {
        let r = montar(&completa("2026-11"), Periodo::Dia).unwrap();
        // fixo 2.400 ÷ 30 = 80 por dia; cada venda de 1.000 leva 300 de insumo e 100 de DAS
        assert_eq!(r.periodos[0].valores, Valores { custo_fixo: 8_000, resultado: -8_000, ..Default::default() });
        assert_eq!(r.periodos[0].estado, "sem_lancamento");
        assert_eq!(r.periodos[4].valores, Valores { receita: 100_000, custo_variavel: 30_000, custo_fixo: 8_000, fora_do_padrao: 0, imposto: 10_000, resultado: 52_000 });
        assert_eq!(r.periodos[4].acumulado, 20_000, "−80 × 4 + 520");
        // sobram 600 por venda: a 4ª (dia 20) cobre os 2.400
        assert_eq!((r.equilibrio.estado, r.equilibrio.data.as_deref(), r.equilibrio.falta_vender), ("ja_se_pagou", Some("2026-11-20"), Some(0)));
        // quinzenas: 3 vendas × 600 − 1.200 e 2 × 600 − 1.200
        let q = montar(&completa("2026-11"), Periodo::Quinzena).unwrap();
        assert_eq!(q.periodos.iter().map(|p| p.valores.resultado).collect::<Vec<_>>(), vec![60_000, 0]);
        // novembro de 2026 começa num domingo: a primeira semana tem um dia só
        let s = montar(&completa("2026-11"), Periodo::Semana).unwrap();
        assert_eq!((s.periodos[0].fim.as_str(), s.periodos[1].inicio.as_str(), s.periodos[1].fim.as_str()), ("2026-11-01", "2026-11-02", "2026-11-08"));
    }

    #[test]
    fn mes_com_prejuizo_nao_se_pagou() {
        // a venda de um bem no dia 2 cobre o aluguel, mas o insumo custa mais do que as vendas:
        // 1.500 + 1.000 − 2.000 − 900 = −400
        let mut e = completa("2026-11");
        e.atual.movimentos = vec![
            mov(2, 1500, "Venda de ativo", "outras_receitas"),
            mov(20, 1000, "Vendas", "receita_bruta"),
            mov(20, 2000, "Insumos", "custos"),
            mov(5, 900, "Aluguel", "despesas_operacionais"),
        ];
        for m in &mut e.atual.movimentos {
            m.receita = matches!(m.grupo.as_str(), "receita_bruta" | "outras_receitas");
        }
        let r = montar(&e, Periodo::Dia).unwrap();
        assert_eq!(r.total.resultado, -40_000);
        assert_eq!((r.equilibrio.estado, r.equilibrio.data), ("nao_se_paga", None), "{}", r.equilibrio.texto);
    }

    #[test]
    fn mes_em_curso_projeta_e_mostra_a_faixa_medida() {
        let e = entrada(ate(mes("2026-11"), 15), 9, "2026-11-16");
        let r = montar(&e, Periodo::Dia).unwrap();
        assert_eq!((r.situacao, r.dado_ate.as_deref(), r.previa), ("em_curso", Some("2026-11-15"), true));
        // falta entrar: 2.000 × 3 em 16 + 15 + 16 = 47 dias → × 15 = 1.914,89; ritmo 1
        // insumos: 30% daria 1.474,47, mas 1.500 já foram lançados; DAS: 10% = 491,49
        // 4.914,89 − 1.500 − 491,49 − 2.400 = 523,40
        assert_eq!(r.total, Valores { receita: 491_489, custo_variavel: 150_000, custo_fixo: 240_000, fora_do_padrao: 0, imposto: 49_149, resultado: 52_340 });
        assert_eq!(r.periodos.len(), 30);
        assert_eq!(r.periodos.last().unwrap().acumulado, 52_340);
        assert_eq!(r.acumulado_ate_o_dado, r.periodos[14].acumulado);
        assert_eq!((r.periodos[14].estado, r.periodos[15].estado), ("com_dado", "previsto"));
        let p = r.projecao.unwrap();
        assert_eq!(p.testes.len(), MESES_TESTE);
        // meses iguais: cada teste erra só pelo número de dias. Maio: 6.000 ÷ 44 × 16 = 2.181,82 a entrar
        // → 5.181,82 − 1.554,55 − 518,18 − 2.400 = 709,09 contra 600
        assert_eq!(p.testes[0], Teste { competencia: "2026-05".into(), dia: 15, projetado: 70_909, realizado: 60_000, erro: -10_909 });
        assert_eq!(p.testes.iter().map(|t| t.erro).collect::<Vec<_>>(), vec![-10_909, 7_660, -5_217, -2_552, 7_660, -2_552]);
        assert_eq!((p.minimo, p.maximo, p.erro_mediano), (Some(52_340 - 10_909), Some(52_340 + 7_660), Some(6_438)));
        // sobram 2.923,40 de 4.914,89 (59,48%); até o dia 15, 3.000 − 915,59 − 300 = 1.784,41
        // faltam 615,59 ÷ 0,5948 = 1.034,94 de venda
        assert_eq!((r.equilibrio.estado, r.equilibrio.falta_vender.map(|v| v / 100)), ("previsto", Some(1_034)));
        assert_eq!(r.equilibrio.passos[2], "Falta cobrir: R$ 2.400,00 − R$ 1.784,41 = R$ 615,59.");
        assert!(r.equilibrio.passos[3].ends_with(&format!("= {}.", rs(r.equilibrio.falta_vender.unwrap()))), "{:?}", r.equilibrio.passos);
        // até o dia 15: 1.784,41 − 2.400 ÷ 30 × 15 = 584,41
        assert_eq!((r.contas[0].chave, r.contas[0].valor, r.acumulado_ate_o_dado), ("acumulado", 58_441, 58_441));
        assert!(r.contas[0].passos[0].ends_with("− R$ 1.200,00 de custo fixo − R$ 0,00 fora do padrão = R$ 584,41."), "{:?}", r.contas[0].passos);
        let m = r.mudanca.unwrap();
        assert_eq!(m.causas.iter().map(|c| c.efeito).sum::<i64>(), m.variacao);
        assert_eq!((m.projecao, m.projecao - m.projecao_anterior), (52_340, m.variacao));
    }

    #[test]
    fn fixo_previsto_vira_real_quando_chega() {
        let mut atual = ate(mes("2026-11"), 5);
        let r = montar(&entrada(atual.clone(), 3, "2026-11-05"), Periodo::Mes).unwrap();
        let salario = |r: &Resultado| r.custos_fixos.iter().find(|c| c.conta == "Salários").cloned().unwrap();
        assert_eq!((salario(&r).estado, salario(&r).usado, r.total.custo_fixo), ("previsto", 150_000, 240_000));
        atual.movimentos.push(mov(6, 1600, "Salários", "despesas_operacionais"));
        let r = montar(&entrada(atual, 3, "2026-11-06"), Periodo::Mes).unwrap();
        assert_eq!((salario(&r).estado, salario(&r).usado, r.total.custo_fixo), ("chegou", 160_000, 250_000));
        assert_eq!(r.projecao.unwrap().sem_faixa.unwrap(), "Ainda não dá para medir o erro: a projeção foi refeita em 1 mês anterior e são precisos pelo menos 3.");
    }

    #[test]
    fn conta_frequente_soma_o_que_falta() {
        let mut e = entrada(ate(mes("2026-11"), 15), 3, "2026-11-15");
        // 10 fretes de R$ 30 por mês; neste, 5 até o dia 15
        for m in &mut e.anteriores {
            if !m.movimentos.is_empty() {
                (1..=10).for_each(|k| m.movimentos.push(mov(k * 2, 30, "Fretes", "despesas_operacionais")));
            }
        }
        (1..=5).for_each(|k| e.atual.movimentos.push(mov(k * 3, 30, "Fretes", "despesas_operacionais")));
        let r = montar(&e, Periodo::Mes).unwrap();
        // 150 lançados + 300 × 15 ÷ 30 = 300
        let f = r.custos_fixos.iter().find(|c| c.conta == "Fretes").unwrap();
        assert_eq!((f.estado, f.lancado, f.usado), ("parcial", 15_000, 30_000));
    }

    #[test]
    fn gasto_fora_do_padrao_entra_inteiro_no_dia() {
        let mut e = completa("2026-11");
        for m in e.anteriores.iter_mut().filter(|m| !m.movimentos.is_empty()) {
            m.movimentos.push(mov(22, 1500, "Manutenção", "despesas_operacionais"));
        }
        e.atual.movimentos.push(mov(22, 7370, "Manutenção", "despesas_operacionais"));
        e.atual.movimentos.push(mov(9, 1850, "Sem categoria: Carlos", "nao_classificado"));
        let r = montar(&e, Periodo::Dia).unwrap();
        // 1.500 de costume no fixo; 5.870 a mais no dia 22; a conta nova inteira no dia 9
        assert_eq!((r.total.custo_fixo, r.total.fora_do_padrao), (390_000, 587_000 + 185_000));
        assert_eq!((r.periodos[21].valores.fora_do_padrao, r.periodos[8].valores.fora_do_padrao), (587_000, 185_000));
        assert_eq!(r.fora_do_padrao.iter().map(|f| (f.data.as_str(), f.valor)).collect::<Vec<_>>(), vec![("2026-11-22", 587_000), ("2026-11-09", 185_000)]);
        assert!(r.fora_do_padrao[0].motivo.contains("R$ 7.370,00 no mês contra R$ 1.500,00"), "{}", r.fora_do_padrao[0].motivo);
        assert_eq!(r.total.resultado, 60_000 - 737_000 - 185_000);
        assert_eq!(r.total.resultado, resultado_lancado(&e.atual.movimentos));
        // 20% acima, mas menos de R$ 1.000: é variação normal do fixo
        e.atual.movimentos.retain(|m| m.conta != "Manutenção");
        e.atual.movimentos.push(mov(22, 2400, "Manutenção", "despesas_operacionais"));
        let r = montar(&e, Periodo::Dia).unwrap();
        assert_eq!((r.total.custo_fixo, r.total.fora_do_padrao), (480_000, 185_000));
    }

    #[test]
    fn sem_historico_mostra_so_o_lancado() {
        let r = montar(&entrada(ate(mes("2026-11"), 15), 0, "2026-11-16"), Periodo::Dia).unwrap();
        assert!(r.projecao.is_none() && r.sem_projecao.is_some() && r.mudanca.is_none());
        // 3.000 − 1.500 − 2.400 = −900, só até o dia 15
        assert_eq!((r.total.resultado, r.periodos.len(), r.periodos[14].acumulado), (-90_000, 15, -90_000));
        assert_eq!((r.equilibrio.estado, r.fora_do_padrao.len()), ("sem_base", 0));
        // completo e sem histórico: fecha com a DRE do mesmo jeito
        let r = montar(&Entrada { dado_depois: true, ..entrada(mes("2026-11"), 0, "2026-12-20") }, Periodo::Dia).unwrap();
        assert_eq!((r.situacao, r.periodos[29].acumulado), ("completo", 60_000));
        // nada em lugar nenhum
        assert!(montar(&entrada(ate(mes("2026-11"), 0), 0, "2026-11-16"), Periodo::Dia).is_none());
        // mês que ainda não começou
        assert!(montar(&entrada(mes("2026-11"), 3, "2026-10-16"), Periodo::Dia).is_none());
    }

    #[test]
    fn mes_sem_receita() {
        let mut e = completa("2026-11");
        e.atual.movimentos.retain(|m| !m.receita);
        let r = montar(&e, Periodo::Dia).unwrap();
        assert_eq!((r.total.receita, r.total.resultado, r.periodos[29].acumulado), (0, -440_000, -440_000));
        assert_eq!((r.equilibrio.estado, r.equilibrio.falta_vender), ("nao_se_paga", None));
        // empresa que nunca vendeu: projeta só o custo fixo
        let mut e = entrada(ate(mes("2026-11"), 10), 3, "2026-11-10");
        e.anteriores.iter_mut().chain([&mut e.atual]).for_each(|m| m.movimentos.retain(|x| natureza(x) == Natureza::Fixo));
        let r = montar(&e, Periodo::Dia).unwrap();
        assert_eq!(r.total, Valores { custo_fixo: 240_000, resultado: -240_000, ..Default::default() });
    }

    #[test]
    fn dia_sem_dado_nao_e_venda_zero() {
        // vendas a cada 5 dias; as despesas vão até o dia 28, a última venda é do dia 10
        let mut atual = mes("2026-11");
        atual.movimentos.retain(|m| !m.receita || m.dia <= 10);
        let e = entrada(atual, 3, "2026-11-28");
        let r = montar(&e, Periodo::Dia).unwrap();
        assert_eq!(corte(&e), 10);
        assert_eq!(r.dado_ate.as_deref(), Some("2026-11-10"));
        assert!(r.avisos[0].contains("última venda é de 10/11"), "{:?}", r.avisos);
        assert_eq!(r.periodos[10].estado, "previsto");
        // o DAS já lançado com data à frente é gasto conhecido
        assert!(r.total.imposto >= 50_000);
        // duas fontes de venda: vale a mais atrasada
        let mut e = entrada(ate(mes("2026-11"), 25), 3, "2026-11-26");
        e.fontes.push(Fonte { nome: "Loja 2".into(), ultima: Some(data("2026-11-24")), ultima_receita: Some(data("2026-11-20")), ..e.fontes[0].clone() });
        assert_eq!(corte(&e), 24);
        // o mês acabou, mas o dado parou no dia 15
        let r = montar(&entrada(ate(mes("2026-11"), 15), 3, "2026-12-20"), Periodo::Dia).unwrap();
        assert_eq!((r.situacao, r.projecao.is_some(), r.previa), ("faltam_dados", true, true));
    }

    #[test]
    fn o_teste_do_erro_nao_ve_o_futuro() {
        let meses: Vec<Mes> = (4..=10).map(|m| mes(&format!("2026-{m:02}"))).collect();
        let base = medir_erro(&meses, 12);
        let mut mudado = meses.clone();
        for m in &mut mudado {
            // tudo o que vem depois do dia 12 só no último mês
            if m.competencia == "2026-10" {
                m.movimentos.push(mov(13, 99_000, "Reforma", "despesas_operacionais"));
                m.movimentos.push(mov(30, 50_000, "Vendas", "receita_bruta"));
            }
        }
        let novo = medir_erro(&mudado, 12);
        assert_eq!(base.len(), 5, "abril e maio não têm dois meses antes");
        assert_eq!(base[..4], novo[..4], "mês seguinte não muda o teste dos anteriores");
        assert_eq!(base[4].projetado, novo[4].projetado, "o que veio depois do dia 12 não entra na projeção");
        assert_eq!(novo[4].realizado, 60_000 + 5_000_000 - 9_900_000);
    }

    #[test]
    fn previa_ate_o_contador_aprovar() {
        let mut e = completa("2026-11");
        e.aprovado = Some(60_000);
        assert!(!montar(&e, Periodo::Mes).unwrap().previa);
        // a base mudou depois da aprovação: volta a ser prévia, com aviso
        e.aprovado = Some(61_000);
        let r = montar(&e, Periodo::Mes).unwrap();
        assert!(r.previa && r.avisos[0].contains("R$ 610,00"), "{:?}", r.avisos);
    }

    #[test]
    fn json_em_reais() {
        let v = serde_json::to_value(montar(&completa("2026-11"), Periodo::Mes).unwrap()).unwrap();
        assert_eq!((v["total"]["resultado"].as_f64(), v["periodos"][0]["custo_fixo"].as_f64()), (Some(600.0), Some(2400.0)));
    }

    /// Média 6 da P8: receita lançada em conta de gasto é estorno. Abate o gasto; não é venda.
    #[test]
    fn estorno_abate_o_gasto_e_nao_mexe_no_ritmo() {
        let estorno = |dia, reais, conta: &str, grupo: &str| Movimento { receita: true, ..mov(dia, reais, conta, grupo) };
        let mut e = completa("2026-11");
        e.atual.movimentos.push(estorno(12, 50, "Insumos", "custos"));
        e.atual.movimentos.push(estorno(12, 100, "Aluguel", "despesas_operacionais"));
        e.atual.movimentos.push(estorno(12, 30, "DAS", "deducoes"));
        let r = montar(&e, Periodo::Dia).unwrap();
        assert_eq!(r.total, Valores { receita: 500_000, custo_variavel: 145_000, custo_fixo: 230_000, fora_do_padrao: 0, imposto: 47_000, resultado: 78_000 });
        assert_eq!(r.total.resultado, resultado_lancado(&e.atual.movimentos), "igual à DRE");
        let conta = r.contas.iter().find(|c| c.chave == "receita").unwrap();
        assert!(conta.passos.iter().any(|p| p.contains("R$ 180,00") && p.contains("R$ 5.180,00")), "{:?}", conta.passos);

        // no meio do mês: o estorno não acelera o ritmo das vendas
        let meio = |extra: Vec<Movimento>| {
            let mut m = ate(mes("2026-11"), 15);
            m.movimentos.extend(extra);
            montar(&entrada(m, 3, "2026-11-16"), Periodo::Dia).unwrap()
        };
        let (sem, com) = (meio(vec![]), meio(vec![estorno(12, 900, "Insumos", "custos")]));
        assert_eq!(com.total.receita, sem.total.receita, "estorno de compra não é venda");
    }

    /// Conta que passou do habitual com um estorno no meio: o que está fora do padrão é o líquido.
    #[test]
    fn estorno_no_meio_do_excesso_fecha() {
        let mut e = completa("2026-11");
        e.atual.movimentos.push(mov(8, 3000, "Aluguel", "despesas_operacionais"));
        e.atual.movimentos.push(Movimento { receita: true, ..mov(9, 500, "Aluguel", "despesas_operacionais") });
        e.atual.movimentos.push(mov(10, 200, "Aluguel", "despesas_operacionais"));
        let r = montar(&e, Periodo::Dia).unwrap();
        assert_eq!(r.total.resultado, resultado_lancado(&e.atual.movimentos));
        assert_eq!((r.total.fora_do_padrao, r.total.custo_fixo), (270_000, 240_000));
        assert_eq!(r.fora_do_padrao.iter().map(|f| f.valor).sum::<i64>(), 270_000);
    }
}
