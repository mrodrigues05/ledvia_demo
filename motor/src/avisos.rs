//! Avisos do mês em curso: o que hoje só apareceria no fechamento, com o valor e a conta.
//!
//! - **Conta que faltou**: despesa ou receita que vem todo mês (mesma conta e contraparte, valor
//!   parecido, em dia parecido) e não apareceu, embora o dado já tenha passado do dia.
//! - **Gasto fora do padrão**: a detecção é de [`crate::diario`]; aqui só o que vale um aviso.
//! - **Venda sem nota** e **nota sem venda**: a comparação é de [`crate::fiscal`]; aqui só o que
//!   já teve tempo de chegar, e só de quem costuma ter as duas pontas.
//!
//! Tudo é indício ("possível"): poucos alarmes falsos valem mais que pegar todos os casos. Quando não
//! dá para avaliar, a função diz por quê em vez de ficar calada. Os valores de avisos diferentes podem
//! falar do mesmo dinheiro: nunca se somam.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, Days, NaiveDate};
use serde::Serialize;

use crate::diario::{Entrada, ForaDoPadrao, MINIMO_HISTORICO};
use crate::fiscal::Comparacao;
use crate::oportunidades::{ALTA_MINIMA_DESPESA, PICO_MINIMO};
use crate::simples::{brl, mes_br};
use crate::util::{competencia_de, qtd, somar_meses};

/// Meses anteriores olhados para saber o que se repete.
pub const MESES_HISTORICO: i32 = 6;
/// A conta precisa ter vindo em cada um destes meses seguidos.
pub const MINIMO_MESES: usize = 4;
/// Receita exige mais meses: quatro vendas avulsas parecidas para o mesmo comprador acontecem ao acaso.
pub const MINIMO_MESES_RECEITA: usize = 6;
/// Dias além do mais tarde em que a conta já veio.
pub const FOLGA_DIAS: u32 = 3;
/// Se o dia muda mais que isso de um mês para outro, a conta não tem dia certo. Cinco dias cobrem o
/// vencimento que cai em fim de semana ou feriado; com dez, compra em dia ao acaso passava por conta fixa.
pub const DIAS_ESPALHADOS: u32 = 5;
/// "Valor parecido": até este tanto (%) da mediana, em pelo menos 3 de cada 4 meses.
pub const VARIACAO_DESPESA: i64 = 40;
/// Receita de contrato varia menos; venda avulsa para o mesmo comprador varia mais.
pub const VARIACAO_RECEITA: i64 = 20;
/// Lançamento do mês ainda sem conta pode ser a que falta: valor parecido e perto do dia, ou, em
/// qualquer dia, até este tanto (%) do valor.
pub const VARIACAO_SEM_CONTA: i64 = 10;
/// Com mais vezes que isso num mês, é conta frequente (compra, tarifa): não tem "a do mês".
pub const MAX_NO_MES: usize = 3;
/// Conta menor que isso não vira aviso (centavos).
pub const MINIMO_CONTA: i64 = 20_000;
/// Venda sem nota ou nota sem venda abaixo disso não vira aviso (centavos, no total do mês).
pub const MINIMO_NOTAS: i64 = 10_000;
/// Só avisa sobre notas quem, nos três meses anteriores, tinha as duas pontas em 90% do valor.
pub const COSTUME_NOTAS: i64 = 90;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Aviso {
    /// conta_faltou | receita_faltou | fora_do_padrao | venda_sem_nota | nota_sem_venda
    pub tipo: &'static str,
    pub titulo: String,
    pub detalhe: String,
    /// R$ do aviso, em centavos. Não some avisos: dois podem falar do mesmo dinheiro.
    pub centavos: i64,
    /// A conta, passo a passo.
    pub conta: Vec<String>,
    /// Tela onde se resolve.
    pub link: &'static str,
    /// O que fazer, no texto do link.
    pub acao: &'static str,
}

fn rs(c: i64) -> String {
    brl(c as f64 / 100.0)
}

fn mediana(v: &[i64]) -> i64 {
    let mut v = v.to_vec();
    v.sort_unstable();
    match v.len() {
        0 => 0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2,
    }
}

fn dm(d: NaiveDate) -> String {
    d.format("%d/%m").to_string()
}

/// Do maior valor para o menor; no empate, pelo título.
pub fn ordenar(avisos: &mut [Aviso]) {
    avisos.sort_by(|a, b| b.centavos.cmp(&a.centavos).then_with(|| a.titulo.cmp(&b.titulo)));
}

// ---------------------------------------------------------------- conta que faltou

/// Um lançamento, com o que diz se é "a mesma conta" de um mês para outro.
#[derive(Debug, Clone, PartialEq)]
pub struct Lancado {
    pub receita: bool,
    /// Nome da categoria; `None` = sem categoria.
    pub conta: Option<String>,
    pub contraparte: Option<String>,
    pub fonte: i64,
    pub data: NaiveDate,
    pub centavos: i64,
    /// Cancelado não é histórico, mas no mês em curso mostra que a conta foi vista.
    pub cancelado: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Repetidas {
    pub competencia: String,
    /// O mês em curso e os [`MESES_HISTORICO`] anteriores.
    pub lancados: Vec<Lancado>,
    /// Meses anteriores com algum lançamento, em qualquer ordem.
    pub meses_com_dado: BTreeSet<String>,
    /// Até que dia do mês cada fonte já trouxe lançamento daquele tipo: (fonte, receita) → data.
    pub ate: HashMap<(i64, bool), NaiveDate>,
}

type Chave<'a> = (bool, Option<&'a str>, Option<&'a str>);

fn parecido(valor: i64, referencia: i64, pct: i64) -> bool {
    (valor - referencia).abs() * 100 <= referencia * pct
}

/// A conta do mês: a 1ª (ou 2ª) vez que ela vem em cada mês, com o dia e o valor.
struct Vez {
    dias: Vec<u32>,
    valores: Vec<i64>,
}

impl Vez {
    fn valor(&self) -> i64 {
        mediana(&self.valores)
    }
    fn dia(&self) -> i64 {
        mediana(&self.dias.iter().map(|d| *d as i64).collect::<Vec<_>>())
    }
    fn ultimo_dia(&self) -> u32 {
        self.dias.iter().copied().max().unwrap_or(31)
    }
    fn regular(&self, pct: i64) -> bool {
        let primeiro = self.dias.iter().copied().min().unwrap_or(1);
        let v = self.valor();
        let perto = self.valores.iter().filter(|x| parecido(**x, v, pct)).count();
        self.ultimo_dia() - primeiro <= DIAS_ESPALHADOS && perto * 4 >= self.valores.len() * 3
    }
}

/// Contas que vêm todo mês e não apareceram. Os textos do segundo item dizem o que não deu para avaliar.
pub fn contas_que_faltaram(e: &Repetidas) -> (Vec<Aviso>, Vec<String>) {
    let anteriores: Vec<String> = (1..=MESES_HISTORICO).filter_map(|k| somar_meses(&e.competencia, -k)).collect();
    let seguidos = anteriores.iter().take_while(|m| e.meses_com_dado.contains(*m)).count();
    if seguidos < MINIMO_MESES {
        return (
            vec![],
            vec![format!(
                "Contas que faltaram: {} de lançamentos antes deste. São precisos {MINIMO_MESES} meses seguidos para saber o que se repete.",
                if seguidos == 0 { "não há mês seguido".into() } else { format!("só há {}", qtd(seguidos as i64, "mês seguido", "meses seguidos")) }
            )],
        );
    }
    // série → mês → lançamentos em ordem de data
    let mut series: BTreeMap<Chave, BTreeMap<String, Vec<&Lancado>>> = BTreeMap::new();
    for l in &e.lancados {
        let k = (l.receita, l.conta.as_deref(), l.contraparte.as_deref());
        series.entry(k).or_default().entry(competencia_de(l.data)).or_default().push(l);
    }
    for meses in series.values_mut() {
        meses.values_mut().for_each(|v| v.sort_by_key(|l| (l.data, l.centavos)));
    }
    let vivos = |v: &Vec<&Lancado>| v.iter().filter(|l| !l.cancelado).count();
    // o que há de novo no mês: série sem nenhum mês de histórico (fornecedor trocado, nome escrito de outro jeito)
    let novos: Vec<&Lancado> = series.values().filter(|m| m.keys().all(|c| *c >= e.competencia)).flat_map(|m| m.values().flatten().copied()).collect();

    let (mut avisos, mut esperadas) = (Vec::new(), 0usize);
    for ((receita, conta, contraparte), meses) in &series {
        // sem conta não dá para dizer o que é; receita sem comprador é venda avulsa
        let Some(conta) = conta else { continue };
        if *receita && contraparte.is_none() {
            continue;
        }
        let hist: Vec<(&String, Vec<&Lancado>)> = anteriores
            .iter()
            .map_while(|m| meses.get(m).filter(|v| vivos(v) > 0).map(|v| (m, v.iter().copied().filter(|l| !l.cancelado).collect())))
            .collect();
        let minimo = if *receita { MINIMO_MESES_RECEITA } else { MINIMO_MESES };
        if hist.len() < minimo || hist.iter().any(|(_, v)| v.len() > MAX_NO_MES) {
            continue;
        }
        let vezes = hist.iter().map(|(_, v)| v.len()).min().unwrap_or(0);
        let pct = if *receita { VARIACAO_RECEITA } else { VARIACAO_DESPESA };
        let esperado: Vec<Vez> =
            (0..vezes).map(|k| Vez { dias: hist.iter().map(|(_, v)| v[k].data.day()).collect(), valores: hist.iter().map(|(_, v)| v[k].centavos).collect() }).collect();
        if esperado.iter().any(|v| !v.regular(pct)) {
            continue;
        }
        let Some(ate) = e.ate.get(&(hist[0].1[0].fonte, *receita)).copied() else { continue };
        let venceu = |v: &Vez| ate.day() >= v.ultimo_dia() + FOLGA_DIAS;
        if !esperado.iter().any(venceu) {
            continue;
        }
        esperadas += 1;
        // cada lançamento do mês ocupa a vez de dia mais próximo
        let mut livres: Vec<usize> = (0..vezes).collect();
        for l in meses.get(&e.competencia).into_iter().flatten() {
            if let Some(p) = (0..livres.len()).min_by_key(|p| (esperado[livres[*p]].dia() - l.data.day() as i64).abs()) {
                livres.remove(p);
            }
        }
        // a deste mês lançada nos últimos dias do anterior (que ficou com uma a mais)
        if hist[0].1.len() > vezes && hist[0].1.last().is_some_and(|l| l.data.checked_add_days(Days::new(7)).is_some_and(|d| competencia_de(d) >= e.competencia)) && !livres.is_empty() {
            livres.remove(0);
        }
        let faltam: Vec<&Vez> = livres.iter().map(|k| &esperado[*k]).filter(|v| venceu(v)).collect();
        let valor: i64 = faltam.iter().map(|v| v.valor()).sum();
        if faltam.is_empty() || valor < MINIMO_CONTA {
            continue;
        }
        // o mesmo fornecedor em outra conta, outro fornecedor na mesma conta, ou um lançamento ainda sem conta
        let trocada = novos.iter().any(|n| {
            n.receita == *receita
                && ((contraparte.is_some() && n.contraparte.as_deref() == *contraparte)
                    || match n.conta.as_deref() {
                        Some(c) => c == *conta && parecido(n.centavos, valor, VARIACAO_DESPESA),
                        None => {
                            let perto = faltam.iter().any(|v| (v.dia() - n.data.day() as i64).abs() <= DIAS_ESPALHADOS as i64);
                            parecido(n.centavos, valor, if perto { VARIACAO_DESPESA } else { VARIACAO_SEM_CONTA })
                        }
                    })
        });
        if trocada {
            continue;
        }
        let nome = contraparte.map(|c| format!("{conta}, {c}")).unwrap_or_else(|| conta.to_string());
        let ultimo = faltam.iter().map(|v| v.ultimo_dia()).max().unwrap_or(0);
        let mut passos: Vec<String> = hist
            .iter()
            .rev()
            .map(|(m, v)| format!("{}: {}", mes_br(m), v.iter().map(|l| format!("{} em {}", rs(l.centavos), dm(l.data))).collect::<Vec<_>>().join(" e ")))
            .collect();
        passos.push(format!("Valor esperado: a mediana destes {} meses, {}.", hist.len(), rs(valor)));
        passos.push(format!("Já veio até o dia {ultimo}. Com {FOLGA_DIAS} dias de folga, era para estar lançada no dia {}. O dado desta fonte já vai até {}.", ultimo + FOLGA_DIAS, dm(ate)));
        avisos.push(Aviso {
            tipo: if *receita { "receita_faltou" } else { "conta_faltou" },
            titulo: format!("Possível {} que faltou: {nome}", if *receita { "receita" } else { "conta" }),
            detalhe: format!("Veio nos últimos {} meses, até o dia {ultimo}, e não está lançada em {}.", hist.len(), mes_br(&e.competencia)),
            centavos: valor,
            conta: passos,
            link: "/fontes",
            acao: "Conferir com o cliente e enviar o lançamento",
        });
    }
    // muitas de uma vez: é dado que não chegou, não conta esquecida
    if avisos.len() >= 3 && avisos.len() * 2 > esperadas {
        let motivo = format!("Contas que faltaram: {} de {esperadas} contas de todo mês ainda não apareceram. Parece dado que não chegou, não conta esquecida.", avisos.len());
        return (vec![], vec![motivo]);
    }
    (avisos, vec![])
}

// ---------------------------------------------------------------- gasto fora do padrão

/// Do que [`crate::diario::fora_do_padrao`] achou, o que vale um aviso: R$ 1.000 ou mais na conta e,
/// se ela já veio em meses anteriores, 20% acima do maior deles.
pub fn gastos_fora_do_padrao(e: &Entrada, achados: Option<Vec<ForaDoPadrao>>) -> (Vec<Aviso>, Vec<String>) {
    let Some(achados) = achados else {
        return (vec![], vec![format!("Gastos fora do padrão: são precisos {MINIMO_HISTORICO} meses com lançamentos antes deste.")]);
    };
    let mut por_conta: BTreeMap<String, Vec<ForaDoPadrao>> = BTreeMap::new();
    for f in achados {
        por_conta.entry(f.conta.clone()).or_default().push(f);
    }
    let minimo = (PICO_MINIMO * 100.0) as i64;
    let mut avisos = Vec::new();
    for (conta, itens) in por_conta {
        let valor: i64 = itens.iter().map(|f| f.valor).sum();
        let do_mes = |movs: &[crate::diario::Movimento]| movs.iter().filter(|m| m.conta == conta).filter_map(crate::diario::gasto).sum::<i64>();
        let maior = e.anteriores.iter().map(|m| (do_mes(&m.movimentos), &m.competencia)).max().filter(|(v, _)| *v > 0);
        let total = do_mes(&e.atual.movimentos);
        if valor < minimo || maior.is_some_and(|(m, _)| total as f64 <= m as f64 * (1.0 + ALTA_MINIMA_DESPESA)) {
            continue;
        }
        let mut passos: Vec<String> = itens.iter().take(5).map(|f| format!("{}: {}. {}", f.data.get(8..).map(|d| format!("Dia {d}")).unwrap_or_default(), rs(f.valor), f.motivo)).collect();
        if itens.len() > 5 {
            passos.push(format!("Mais {}.", qtd(itens.len() as i64 - 5, "lançamento", "lançamentos")));
        }
        passos.push(format!("Total da conta em {}: {}. Fora do padrão: {}.", mes_br(&e.atual.competencia), rs(total), rs(valor)));
        if let Some((m, c)) = maior {
            passos.push(format!("Maior mês dos {} anteriores: {} em {}.", e.anteriores.iter().filter(|m| !m.movimentos.is_empty()).count(), rs(m), mes_br(c)));
        }
        let sem_categoria = conta.starts_with("Sem categoria");
        avisos.push(Aviso {
            tipo: "fora_do_padrao",
            titulo: format!("Possível gasto fora do padrão: {conta}"),
            detalhe: itens[0].motivo.clone(),
            centavos: valor,
            conta: passos,
            link: if sem_categoria { "/pendencias" } else { "/contabilidade" },
            acao: if sem_categoria { "Classificar o lançamento" } else { "Ver os lançamentos do mês" },
        });
    }
    (avisos, vec![])
}

// ---------------------------------------------------------------- venda sem nota, nota sem venda

/// Uma venda lançada ou uma nota sem a outra ponta.
#[derive(Debug, Clone, PartialEq)]
pub struct SemPar {
    pub centavos: i64,
    /// "Nota 1021 de 03/12, Fulano: R$ 100,00".
    pub linha: String,
}

/// `costume` = os três meses anteriores. As listas vão do dia 1 até `ate`, já com a folga para a outra
/// ponta chegar, da maior para a menor. Venda e nota de mesmo valor, uma em cada lista, são quase sempre
/// a mesma venda em dias distantes: saem das duas.
pub fn vendas_e_notas(costume: &Comparacao, vendas: Vec<SemPar>, notas: Vec<SemPar>, ate: NaiveDate) -> (Vec<Aviso>, Vec<String>) {
    let mut sobras: HashMap<i64, i64> = HashMap::new();
    notas.iter().for_each(|n| *sobras.entry(n.centavos).or_default() += 1);
    let mut casadas: HashMap<i64, i64> = HashMap::new();
    let vendas: Vec<SemPar> = vendas
        .into_iter()
        .filter(|v| match sobras.get_mut(&v.centavos).filter(|q| **q > 0) {
            Some(q) => {
                *q -= 1;
                *casadas.entry(v.centavos).or_default() += 1;
                false
            }
            None => true,
        })
        .collect();
    let notas: Vec<SemPar> = notas
        .into_iter()
        .filter(|n| match casadas.get_mut(&n.centavos).filter(|q| **q > 0) {
            Some(q) => {
                *q -= 1;
                false
            }
            None => true,
        })
        .collect();

    let (mut avisos, mut motivos) = (Vec::new(), Vec::new());
    let tem = |total: i64, sem: i64| if total > 0 { (total - sem) * 100 / total } else { 0 };
    let mut avaliar = |tipo, titulo: &str, detalhe: &str, costuma: i64, o_que: &str, itens: &[SemPar]| {
        let centavos: i64 = itens.iter().map(|i| i.centavos).sum();
        if centavos < MINIMO_NOTAS {
            return;
        }
        if costuma < COSTUME_NOTAS {
            motivos.push(format!("{titulo}: nos três meses anteriores só {costuma}% {o_que}. Com menos de {COSTUME_NOTAS}%, não dá para dizer que falta."));
            return;
        }
        let mut conta: Vec<String> = itens.iter().take(5).map(|i| i.linha.clone()).collect();
        if itens.len() > 5 {
            conta.push(format!("Mais {}.", qtd(itens.len() as i64 - 5, "caso", "casos")));
        }
        conta.push(format!("Total até {}: {}. Os dias mais novos ficam fora, para dar tempo de a outra ponta chegar.", dm(ate), rs(centavos)));
        conta.push(format!("Costume: nos três meses anteriores, {costuma}% {o_que}."));
        let titulo = format!("{titulo}: {}", qtd(itens.len() as i64, "caso", "casos"));
        avisos.push(Aviso { tipo, titulo, detalhe: detalhe.into(), centavos, conta, link: "/notas", acao: "Conferir em Notas fiscais" });
    };
    avaliar(
        "venda_sem_nota",
        "Possível venda sem nota",
        "Venda lançada sem nota correspondente na base. A nota pode existir e não ter sido enviada.",
        tem(costume.receita_centavos, costume.sem_nota_centavos),
        "do valor das vendas tinha nota",
        &vendas,
    );
    avaliar(
        "nota_sem_venda",
        "Possível nota sem venda lançada",
        "Nota emitida sem receita correspondente. O resultado do mês pode estar menor que o real.",
        tem(costume.notas_centavos, costume.sem_lancamento_centavos),
        "do valor das notas tinha receita lançada",
        &notas,
    );
    (avisos, motivos)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::diario::{Fonte, Mes, Movimento, fora_do_padrao};
    use chrono::Weekday;

    fn d(t: &str) -> NaiveDate {
        NaiveDate::parse_from_str(t, "%Y-%m-%d").unwrap()
    }
    fn l(data: NaiveDate, conta: &str, quem: &str, centavos: i64) -> Lancado {
        Lancado { receita: false, conta: (!conta.is_empty()).then(|| conta.into()), contraparte: (!quem.is_empty()).then(|| quem.into()), fonte: 1, data, centavos, cancelado: false }
    }
    fn montar(competencia: &str, lancados: Vec<Lancado>) -> Repetidas {
        let meses_com_dado = lancados.iter().map(|l| competencia_de(l.data)).filter(|c| c.as_str() < competencia).collect();
        let mut ate = HashMap::new();
        for x in lancados.iter().filter(|x| competencia_de(x.data) == competencia && !x.cancelado) {
            let e = ate.entry((x.fonte, x.receita)).or_insert(x.data);
            *e = x.data.max(*e);
        }
        Repetidas { competencia: competencia.into(), lancados, meses_com_dado, ate }
    }
    /// Aluguel no dia 5 de junho a novembro, luz no dia 16 de junho a dezembro.
    fn base() -> Vec<Lancado> {
        let mut v = Vec::new();
        for (i, m) in (6..=11).enumerate() {
            v.push(l(d(&format!("2026-{m:02}-05")), "Aluguel", "Imobiliária", 420_000 + i as i64 * 1_000));
        }
        for m in 6..=12 {
            v.push(l(d(&format!("2026-{m:02}-16")), "Energia elétrica", "Distribuidora", 90_000));
        }
        v
    }
    fn faltam(v: Vec<Lancado>) -> Vec<(String, i64)> {
        contas_que_faltaram(&montar("2026-12", v)).0.into_iter().map(|a| (a.titulo, a.centavos)).collect()
    }

    #[test]
    fn conta_que_faltou_com_a_mediana_e_a_conta() {
        let (a, m) = contas_que_faltaram(&montar("2026-12", base()));
        assert!(m.is_empty());
        assert_eq!(a.len(), 1);
        // mediana de 4.200, 4.210, 4.220, 4.230, 4.240 e 4.250 = 4.225
        assert_eq!((a[0].titulo.as_str(), a[0].centavos, a[0].tipo), ("Possível conta que faltou: Aluguel, Imobiliária", 422_500, "conta_faltou"));
        assert_eq!(a[0].conta.len(), 8);
        assert_eq!(a[0].conta[0], "06/2026: R$ 4.200,00 em 05/06");
        assert!(a[0].conta[7].contains("no dia 8") && a[0].conta[7].contains("até 16/12"), "{:?}", a[0].conta);
    }

    #[test]
    fn nao_avisa_quando_ha_explicacao() {
        let com = |x: Lancado| {
            let mut v = base();
            v.push(x);
            faltam(v)
        };
        let dez = |dia: u32| d(&format!("2026-12-{dia:02}"));
        assert!(com(l(dez(20), "Aluguel", "Imobiliária", 100)).is_empty(), "chegou, mesmo com outro valor e dia");
        assert!(com(Lancado { cancelado: true, ..l(dez(5), "Aluguel", "Imobiliária", 420_000) }).is_empty(), "alguém cancelou de propósito");
        assert!(com(l(dez(5), "Aluguel", "IMOBILIARIA LTDA", 430_000)).is_empty(), "outro nome na mesma conta");
        assert!(com(l(dez(5), "Despesas gerais", "Imobiliária", 10_000)).is_empty(), "o mesmo fornecedor em outra conta");
        assert!(com(l(dez(6), "", "", 425_000)).is_empty(), "sem conta, com o valor esperado");
        assert!(com(l(d("2026-11-28"), "Aluguel", "Imobiliária", 425_000)).is_empty(), "lançada no fim do mês anterior");
        assert_eq!(com(l(dez(6), "", "", 200_000)).len(), 1, "sem conta, com outro valor");
        assert_eq!(com(l(dez(14), "", "", 350_000)).len(), 1, "sem conta, valor só parecido e longe do dia");
        assert_eq!(com(l(dez(6), "Marketing", "Agência", 422_500)).len(), 1, "outra conta de outro fornecedor não explica");
    }

    #[test]
    fn espera_o_dia_o_dado_e_o_historico() {
        // o dado da fonte só vai até o dia 7: o limite é 5 + 3
        let mut v = base();
        v.retain(|x| competencia_de(x.data) != "2026-12");
        v.push(l(d("2026-12-07"), "Outra", "Alguém", 5_000));
        assert!(faltam(v.clone()).is_empty());
        v.push(l(d("2026-12-08"), "Outra", "Alguém", 5_000));
        assert_eq!(faltam(v).len(), 1);
        // três meses de histórico: diz por quê
        let curto: Vec<Lancado> = base().into_iter().filter(|x| x.data >= d("2026-09-01")).collect();
        let (a, m) = contas_que_faltaram(&montar("2026-12", curto));
        assert!(a.is_empty() && m[0].contains("3 meses seguidos") && m[0].contains("4 meses"), "{m:?}");
        let (a, m) = contas_que_faltaram(&montar("2026-12", vec![l(d("2026-12-20"), "Outra", "Alguém", 1)]));
        assert!(a.is_empty() && m[0].contains("não há mês seguido"), "{m:?}");
    }

    #[test]
    fn duas_vezes_no_mes_aponta_a_que_falta() {
        let mut v = Vec::new();
        for m in 7..=11 {
            v.push(l(d(&format!("2026-{m:02}-05")), "Salários", "Funcionários", 600_000));
            v.push(l(d(&format!("2026-{m:02}-20")), "Salários", "Funcionários", 400_000));
        }
        v.push(l(d("2026-12-20"), "Salários", "Funcionários", 400_000));
        assert_eq!(faltam(v.clone()), vec![("Possível conta que faltou: Salários, Funcionários".into(), 600_000)]);
        // veio a do dia 5; a do dia 20 ainda está na folga
        v.last_mut().unwrap().data = d("2026-12-05");
        v.push(l(d("2026-12-21"), "Outra", "Alguém", 5_000));
        assert!(faltam(v).is_empty());
    }

    #[test]
    fn muitas_de_uma_vez_e_dado_que_nao_chegou() {
        let mut v = Vec::new();
        for (i, c) in ["Aluguel", "Internet", "Honorários", "Seguro"].iter().enumerate() {
            for m in 7..=11 {
                v.push(l(d(&format!("2026-{m:02}-{:02}", 4 + i)), c, "Fornecedor", 100_000));
            }
        }
        v.push(l(d("2026-12-22"), "Tarifa", "Banco", 5_000));
        let (a, m) = contas_que_faltaram(&montar("2026-12", v));
        assert!(a.is_empty() && m[0].contains("4 de 4") && m[0].contains("não chegou"), "{m:?}");
    }

    fn mes(c: &str, movs: &[(u32, &str, i64)]) -> Mes {
        let movimentos = movs
            .iter()
            .map(|(dia, conta, centavos)| Movimento { dia: *dia, receita: *conta == "Vendas", centavos: *centavos, qtd: 1, conta: conta.to_string(), grupo: if *conta == "Vendas" { "receita_bruta" } else { "despesas_operacionais" }.into() })
            .collect();
        Mes { competencia: c.into(), movimentos }
    }

    #[test]
    fn gasto_fora_do_padrao_vem_do_dia_a_dia_com_filtro() {
        let normal = [(2, "Vendas", 5_000_000), (5, "Aluguel", 300_000)];
        let mut anteriores: Vec<Mes> = ["2026-08", "2026-09", "2026-10", "2026-11"].iter().map(|c| mes(c, &normal)).collect();
        // manutenção que não vem todo mês, mas já veio neste tamanho
        anteriores[0].movimentos.push(Movimento { dia: 9, receita: false, centavos: 250_000, qtd: 1, conta: "Manutenção".into(), grupo: "despesas_operacionais".into() });
        let e = Entrada {
            hoje: d("2026-12-15"),
            atual: mes("2026-12", &[(2, "Vendas", 2_000_000), (5, "Aluguel", 500_000), (9, "Manutenção", 260_000), (10, "Sem categoria: João", 180_000), (11, "Brindes", 90_000)]),
            anteriores,
            fontes: vec![Fonte { nome: "p".into(), tipo: "planilha".into(), alimenta: "resultado", ultima: Some(d("2026-12-11")), ultima_receita: Some(d("2026-12-02")) }],
            dado_depois: false,
            aprovado: None, dre_mudou: false,
            do_dia: vec![],
        };
        let achados = fora_do_padrao(&e);
        assert_eq!(achados.as_ref().unwrap().len(), 4, "o dia a dia mostra os quatro");
        let (mut a, m) = gastos_fora_do_padrao(&e, achados);
        ordenar(&mut a);
        assert!(m.is_empty());
        // aluguel: 5.000 − 3.000 de mediana; manutenção já veio parecida; brindes é pouco
        assert_eq!(a.iter().map(|a| (a.titulo.as_str(), a.centavos, a.link)).collect::<Vec<_>>(), vec![
            ("Possível gasto fora do padrão: Aluguel", 200_000, "/contabilidade"),
            ("Possível gasto fora do padrão: Sem categoria: João", 180_000, "/pendencias"),
        ]);
        // "anteriores" são só os meses com lançamento (dois vazios no começo não contam)
        let mut vazios = e.clone();
        vazios.anteriores = [mes("2026-06", &[]), mes("2026-07", &[])].into_iter().chain(e.anteriores.clone()).collect();
        let (a, _) = gastos_fora_do_padrao(&vazios, fora_do_padrao(&vazios));
        let aluguel = a.iter().find(|a| a.titulo.ends_with("Aluguel")).unwrap();
        assert!(aluguel.conta.iter().any(|p| p.starts_with("Maior mês dos 4 anteriores")), "{:?}", aluguel.conta);
        let (a, m) = gastos_fora_do_padrao(&e, None);
        assert!(a.is_empty() && m[0].contains("2 meses"));
    }

    #[test]
    fn notas_so_de_quem_costuma_ter_as_duas_pontas() {
        let par = |c: i64, t: &str| SemPar { centavos: c, linha: t.into() };
        let costume = |sem_nota, sem_venda| Comparacao { receita_centavos: 1_000_000, notas_centavos: 1_000_000, sem_nota_centavos: sem_nota, sem_lancamento_centavos: sem_venda, ..Default::default() };
        let ate = d("2026-12-10");
        let vendas = || vec![par(80_000, "a"), par(50_000, "b"), par(30_000, "c")];
        // 50.000 aparece nas duas listas: é a mesma venda
        let (a, m) = vendas_e_notas(&costume(50_000, 0), vendas(), vec![par(50_000, "n")], ate);
        assert!(m.is_empty());
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].tipo, a[0].centavos, a[0].titulo.as_str()), ("venda_sem_nota", 110_000, "Possível venda sem nota: 2 casos"));
        assert_eq!(a[0].conta[..2], ["a".to_string(), "c".to_string()]);
        assert!(a[0].conta[3].contains("95%"));
        // quem vende muito sem nota: não avisa e diz por quê
        let (a, m) = vendas_e_notas(&costume(400_000, 0), vendas(), vec![], ate);
        assert!(a.is_empty() && m[0].contains("60%"), "{m:?}");
        assert_eq!(vendas_e_notas(&costume(0, 0), vec![], vec![par(200_000, "n")], ate).0[0].tipo, "nota_sem_venda");
        assert!(vendas_e_notas(&costume(0, 0), vec![par(9_000, "x")], vec![], ate).0.is_empty(), "abaixo de R$ 100");
    }

    // ------------------------------------------------------------ medição com séries fictícias

    struct Lcg(u64);
    impl Lcg {
        fn ate(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
        fn chance(&mut self, pct: u64) -> bool {
            self.ate(100) < pct
        }
    }

    #[derive(Default, Debug)]
    struct Placar {
        meses: usize,
        faltaram: usize,
        acertos: usize,
        perdidos: BTreeMap<&'static str, usize>,
        falsos: BTreeMap<&'static str, usize>,
    }

    /// Escritório fictício mais bagunçado que a demo: vencimento em fim de semana vai para segunda, valor
    /// varia, fornecedor muda de nome, contrato acaba, conta entra adiantada, lançamento atrasa, a planilha
    /// chega pela metade. `dia` = quando o contador olha.
    fn medir(semente: u64, empresas: usize, dia: u32) -> Placar {
        let mut r = Lcg(semente);
        let mut p = Placar::default();
        let meses = ["2026-05", "2026-06", "2026-07", "2026-08", "2026-09", "2026-10", "2026-11"];
        let atual = meses[meses.len() - 1];
        for _ in 0..empresas {
            p.meses += 1;
            let mut v: Vec<Lancado> = Vec::new();
            // nome da conta → por que ela não apareceu (ou o que confunde o motor)
            let mut destino: BTreeMap<String, (&'static str, bool)> = BTreeMap::new();
            let atraso = r.chance(10); // a planilha deste mês ainda não chegou inteira
            for k in 0..8 {
                let conta = format!("Conta {k}");
                let base_dia = 1 + r.ate(27) as u32;
                let base_valor = 15_000 + r.ate(800_000) as i64;
                let variacao = [2, 5, 15, 35][r.ate(4) as usize];
                let irregular = r.chance(15); // compra em dia sorteado
                let some = match r.ate(100) {
                    0..=9 => "esquecida",
                    10..=12 => "contrato acabou",
                    13..=16 => "mudou de nome",
                    17..=19 => "lançada sem conta",
                    20..=23 => "adiantada",
                    24..=27 => "atrasou",
                    _ => "normal",
                };
                for m in meses {
                    let dd = if irregular { 1 + r.ate(28) as u32 } else { base_dia };
                    let mut data = d(&format!("{m}-{dd:02}"));
                    while !irregular && matches!(data.weekday(), Weekday::Sat | Weekday::Sun) {
                        data = data.succ_opt().unwrap();
                    }
                    let valor = base_valor * (100 - variacao + r.ate(2 * variacao as u64 + 1) as i64) / 100;
                    let mut x = l(data, &conta, &format!("Fornecedor {k}"), valor);
                    if m == atual {
                        match some {
                            "esquecida" | "contrato acabou" => continue,
                            "mudou de nome" => x.contraparte = Some(format!("FORN. {k} LTDA")),
                            "lançada sem conta" => (x.conta, x.contraparte) = (None, None),
                            "adiantada" => x.data = d("2026-10-30"),
                            "atrasou" => x.data = x.data.checked_add_days(Days::new(8)).unwrap(),
                            _ => {}
                        }
                    }
                    v.push(x);
                }
                destino.insert(conta, (some, irregular));
            }
            // gasto avulso de todo dia: mostra até onde o dado chegou
            for m in meses {
                for dd in 1..=28 {
                    if r.chance(35) {
                        v.push(l(d(&format!("{m}-{dd:02}")), &format!("Avulsa {}", r.ate(12)), &format!("Loja {}", r.ate(30)), 2_000 + r.ate(60_000) as i64));
                    }
                }
            }
            let corte = d(&format!("{atual}-{:02}", if atraso { dia / 3 } else { dia }));
            v.retain(|x| x.data <= corte);
            let e = montar(atual, v);
            let (avisos, _) = contas_que_faltaram(&e);
            let avisada = |c: &str| avisos.iter().any(|a| a.titulo.contains(&format!("{c},")));
            for (conta, (some, irregular)) in &destino {
                match (*some == "esquecida", avisada(conta)) {
                    (true, a) => {
                        p.faltaram += 1;
                        if a {
                            p.acertos += 1;
                        } else {
                            *p.perdidos.entry(if atraso { "dado do mês não chegou" } else if *irregular { "sem dia certo" } else { "ainda na folga, valor ou dia variam" }).or_default() += 1;
                        }
                    }
                    (false, true) => *p.falsos.entry(if *irregular { "compra em dia sorteado" } else { some }).or_default() += 1,
                    _ => {}
                }
            }
            *p.falsos.entry("avulsa").or_default() += avisos.iter().filter(|a| a.titulo.contains("Avulsa")).count();
        }
        p.falsos.retain(|_, n| *n > 0);
        p
    }

    /// `cargo test -p motor medicao -- --nocapture` mostra o placar.
    #[test]
    fn medicao_com_series_ficticias() {
        for dia in [15, 20, 28] {
            // os critérios foram ajustados com outra semente; esta só mede
            let p = medir(90_210, 1_000, dia);
            println!("lido no dia {dia}: {p:?}");
            let falsos: usize = p.falsos.values().sum();
            // contrato que acabou é indistinguível de conta esquecida no primeiro mês: conta como falso, à parte
            let erro_da_regra = falsos - p.falsos.get("contrato acabou").copied().unwrap_or(0);
            assert!(p.acertos >= falsos * 2 && p.acertos >= erro_da_regra * 7, "{p:?}");
            if dia == 28 {
                assert!(p.acertos * 2 >= p.faltaram, "{p:?}");
            }
        }
    }
}
