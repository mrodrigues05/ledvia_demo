//! Por que o resultado mudou: a variação do mês decomposta em causas que o
//! dono da empresa entende, em reais, com a conta. A soma das causas é igual à
//! variação do resultado, ao centavo.
//!
//! Causas, nesta ordem de decomposição:
//! - **Receita bruta** = efeito do número de vendas (vendas a mais ou a menos
//!   ao valor médio do mês anterior) + efeito do valor médio por venda.
//!   Também diz quais clientes mais pesaram (informação, não soma de novo).
//!   A devolução não é venda: tem causa própria e não entra na contagem nem no valor médio.
//!   Só se fala em "vendas" e "valor médio por venda" quando os lançamentos de receita
//!   parecem vendas uma a uma (pelo menos `VENDAS_MINIMAS` no mês, nos dois meses). Receita
//!   lançada por quinzena ou por semana (2 a 5 lançamentos) não diz nada sobre o valor de
//!   cada venda: aí a causa é só "Receita bruta maior/menor".
//! - **Custos e deduções** = o que acompanhou a receita (mesma proporção da
//!   receita do mês anterior) + o que saiu da proporção (eficiência ou preço
//!   de compra).
//! - **Demais contas** (despesas, outras receitas, financeiras), conta a conta;
//!   as menores ficam juntas em "outras contas".
//!
//! O motor calcula; a IA, se houver, explica e sugere a partir daqui.

use serde::{Deserialize, Serialize};

use crate::simples::{brl, pct};
use crate::util::{parse_competencia, qtd};

/// Lançamentos de um mês agregados por linha da DRE, categoria, contraparte e tipo.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Movimento {
    /// Linha da DRE (receita_bruta, custos, ..., nao_classificado_despesa).
    pub linha: String,
    pub categoria: String,
    pub contraparte: Option<String>,
    /// Contribuição para o resultado, em centavos (receita +, despesa −).
    pub centavos: i64,
    /// Quantidade de lançamentos.
    pub qtd: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Causa {
    /// volume | valor_medio | receita | devolucao | proporcional | fora_da_proporcao | conta | outras
    pub tipo: String,
    pub titulo: String,
    /// Quanto mudou o resultado, em reais (+ ajudou, − atrapalhou).
    pub efeito: f64,
    pub detalhe: String,
    /// A conta, em português, com os números.
    pub passos: Vec<String>,
    /// Nome da conta (só nas causas do tipo `conta`): é a ela que o escritório anota.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conta: Option<String>,
}

/// O resultado do mês sem as contas que o escritório anotou como "não se repete".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SemNaoRecorrentes {
    pub contas: Vec<String>,
    /// Soma dos efeitos retirados (o que o evento fez no resultado).
    pub retirado: f64,
    pub resultado_atual: f64,
    /// Resultado como se essas contas tivessem ficado no nível do mês anterior.
    pub resultado_recorrente: f64,
    /// Variação contra o mês anterior, sem o que não se repete.
    pub variacao_recorrente: f64,
    pub passos: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PorQueMudou {
    pub competencia: String,
    pub competencia_anterior: String,
    pub resultado_anterior: f64,
    pub resultado_atual: f64,
    pub variacao: f64,
    /// Da maior para a menor, em módulo.
    pub causas: Vec<Causa>,
    /// Σ causas = variação, ao centavo.
    pub confere: bool,
    pub resumo: String,
    pub mensagem_cliente: String,
}

/// Contas mostradas uma a uma; as demais vão para "outras contas".
const CONTAS_VISIVEIS: usize = 5;
/// Lançamentos de receita no mês a partir dos quais cada um é tratado como uma venda.
/// Menos que isso costuma ser receita somada por semana, quinzena ou mês, e "valor médio
/// por venda" enganaria o cliente.
pub const VENDAS_MINIMAS: i64 = 10;
const PROPORCIONAIS: [(&str, &str); 2] = [("custos", "Custos"), ("deducoes", "Deduções da receita")];

const MESES: [&str; 12] =
    ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];

fn mes(c: &str) -> String {
    parse_competencia(c).map(|(a, m)| format!("{}/{a}", MESES[m as usize - 1])).unwrap_or_else(|| c.into())
}

fn r(c: i64) -> f64 {
    c as f64 / 100.0
}

/// Efeito com sinal: "+R$ 1.000,00" ou "−R$ 1.000,00".
fn sinal(c: i64) -> String {
    if c >= 0 { format!("+{}", brl(r(c))) } else { brl(r(c)) }
}

fn soma<'a>(m: impl Iterator<Item = &'a Movimento>) -> (i64, i64) {
    m.fold((0, 0), |(c, q), x| (c + x.centavos, q + x.qtd))
}

fn venda(x: &Movimento) -> bool {
    x.linha == "receita_bruta" && x.centavos >= 0
}

fn devolucao(x: &Movimento) -> bool {
    x.linha == "receita_bruta" && x.centavos < 0
}

/// a ÷ b arredondado para o inteiro mais próximo (meio centavo para longe do zero).
fn div_arred(a: i128, b: i128) -> i64 {
    let (a, b) = if b < 0 { (-a, -b) } else { (a, b) };
    (if a >= 0 { (2 * a + b) / (2 * b) } else { -((-2 * a + b) / (2 * b)) }) as i64
}

fn causa(tipo: &str, titulo: String, efeito_c: i64, detalhe: String, passos: Vec<String>) -> (Causa, i64) {
    (Causa { tipo: tipo.into(), titulo, efeito: r(efeito_c), detalhe, passos, conta: None }, efeito_c)
}

/// Decompõe a variação do resultado de `anterior` para `atual`.
pub fn explicar(competencia: &str, competencia_anterior: &str, atual: &[Movimento], anterior: &[Movimento]) -> PorQueMudou {
    let (m0, m1) = (mes(competencia_anterior), mes(competencia));
    let res0: i64 = anterior.iter().map(|x| x.centavos).sum();
    let res1: i64 = atual.iter().map(|x| x.centavos).sum();
    let delta = res1 - res0;
    let mut causas: Vec<(Causa, i64)> = Vec::new();

    // ---- receita bruta: número de vendas × valor médio
    let (rec0, n0) = soma(anterior.iter().filter(|x| venda(x)));
    let (rec1, n1) = soma(atual.iter().filter(|x| venda(x)));
    let d_rec = rec1 - rec0;
    let quem = clientes_que_pesaram(atual, anterior);
    if d_rec != 0 {
        if n0 >= VENDAS_MINIMAS && n1 >= VENDAS_MINIMAS {
            let volume = div_arred((n1 - n0) as i128 * rec0 as i128, n0 as i128);
            let preco = d_rec - volume;
            let (t0, t1) = (rec0 as f64 / n0 as f64 / 100.0, rec1 as f64 / n1 as f64 / 100.0);
            if volume != 0 {
                causas.push(causa(
                    "volume",
                    format!("{} vendas", if n1 > n0 { "Mais" } else { "Menos" }),
                    volume,
                    format!("{} em {m0} → {n1} em {m1}.{quem}", qtd(n0, "venda", "vendas")),
                    vec![
                        format!("Valor médio por venda em {m0} = {} ÷ {n0} = {}.", brl(r(rec0)), brl(t0)),
                        format!("Efeito do número de vendas = ({n1} − {n0}) × {} = {}.", brl(t0), sinal(volume)),
                    ],
                ));
            }
            if preco != 0 {
                causas.push(causa(
                    "valor_medio",
                    format!("Valor médio por venda {}", if preco > 0 { "maior" } else { "menor" }),
                    preco,
                    format!("{} por venda em {m0} → {} em {m1}.", brl(t0), brl(t1)),
                    vec![
                        format!("Valor médio em {m1} = {} ÷ {n1} = {}.", brl(r(rec1)), brl(t1)),
                        format!("Efeito do valor médio = variação da receita {} − efeito do número de vendas {} = {}.", sinal(d_rec), sinal(volume), sinal(preco)),
                    ],
                ));
            }
        } else {
            causas.push(causa(
                "receita",
                format!("Receita bruta {}", if d_rec > 0 { "maior" } else { "menor" }),
                d_rec,
                format!("{} em {m0} → {} em {m1}.{quem}", brl(r(rec0)), brl(r(rec1))),
                {
                    let mut p = vec![format!("Variação da receita bruta = {} − {} = {}.", brl(r(rec1)), brl(r(rec0)), sinal(d_rec))];
                    if n0 > 0 && n1 > 0 {
                        p.push(format!(
                            "A receita veio em {} em {m0} e {} em {m1}: com menos de {VENDAS_MINIMAS} por mês, cada lançamento junta várias vendas e não dá para saber quantas foram nem o valor de cada uma.",
                            qtd(n0, "lançamento", "lançamentos"),
                            qtd(n1, "lançamento", "lançamentos"),
                        ));
                    }
                    p
                },
            ));
        }
    }

    // ---- devoluções lançadas na conta de receita
    let (dev0, nd0) = soma(anterior.iter().filter(|x| devolucao(x)));
    let (dev1, nd1) = soma(atual.iter().filter(|x| devolucao(x)));
    if dev0 != dev1 {
        let quantas = if nd0 == 0 { "Nenhuma devolução".to_string() } else { qtd(nd0, "devolução", "devoluções") };
        let somando = |c: i64| if c == 0 { String::new() } else { format!(", somando {}", brl(r(-c))) };
        let depois = if nd1 == 0 { "nenhuma".to_string() } else { qtd(nd1, "devolução", "devoluções") };
        causas.push(causa(
            "devolucao",
            format!("{} devoluções", if dev1 < dev0 { "Mais" } else { "Menos" }),
            dev1 - dev0,
            format!("{quantas} em {m0}{} → {depois} em {m1}{}.", somando(dev0), somando(dev1)),
            vec![format!("Devoluções: {} → {} = efeito {} no resultado.", brl(r(-dev0)), brl(r(-dev1)), sinal(dev1 - dev0))],
        ));
    }
    // custos e deduções acompanham a receita já sem as devoluções
    let (rec0, rec1) = (rec0 + dev0, rec1 + dev1);

    // ---- custos e deduções: o que acompanhou a receita e o que saiu da proporção
    let mut fora: Vec<&str> = Vec::new();
    for (linha, rotulo) in PROPORCIONAIS {
        let (c0, _) = soma(anterior.iter().filter(|x| x.linha == linha));
        let (c1, _) = soma(atual.iter().filter(|x| x.linha == linha));
        if c0 == c1 && c0 == 0 {
            continue;
        }
        if rec0 <= 0 || c0 == 0 {
            continue; // sem base de proporção: entra conta a conta abaixo
        }
        fora.push(linha);
        let esperado = div_arred(c0 as i128 * rec1 as i128, rec0 as i128);
        let acompanhou = esperado - c0;
        let eficiencia = c1 - esperado;
        let (p0, p1) = (-c0 as f64 / rec0 as f64, if rec1 > 0 { -c1 as f64 / rec1 as f64 } else { 0.0 });
        let base = vec![
            format!("{rotulo} em {m0} = {} ({} da receita).", brl(r(-c0)), pct(p0, 1)),
            format!("Na mesma proporção, {m1} teria {} × {} = {}.", brl(r(rec1)), pct(p0, 1), brl(r(-esperado))),
            format!("{rotulo} em {m1} = {} ({} da receita).", brl(r(-c1)), pct(p1, 1)),
        ];
        if acompanhou != 0 {
            causas.push(causa(
                "proporcional",
                format!("{rotulo} acompanharam a receita"),
                acompanhou,
                format!("{} → {} na mesma proporção de {}.", brl(r(-c0)), brl(r(-esperado)), pct(p0, 1)),
                base.clone(),
            ));
        }
        if eficiencia != 0 {
            causas.push(causa(
                "fora_da_proporcao",
                format!("{rotulo} {} da receita", if eficiencia < 0 { "subiram em proporção" } else { "caíram em proporção" }),
                eficiencia,
                format!("{} da receita em {m0} → {} em {m1}.", pct(p0, 1), pct(p1, 1)),
                [base, vec![format!("Fora da proporção = {} − {} = {}.", brl(r(-c1)), brl(r(-esperado)), sinal(eficiencia))]].concat(),
            ));
        }
    }

    // ---- demais contas, conta a conta
    let mut contas: Vec<(String, i64, i64)> = Vec::new(); // (categoria, antes, depois)
    for (lista, depois) in [(anterior, false), (atual, true)] {
        for x in lista.iter().filter(|x| x.linha != "receita_bruta" && !fora.contains(&x.linha.as_str())) {
            let i = match contas.iter().position(|(c, _, _)| *c == x.categoria) {
                Some(i) => i,
                None => {
                    contas.push((x.categoria.clone(), 0, 0));
                    contas.len() - 1
                }
            };
            if depois { contas[i].2 += x.centavos } else { contas[i].1 += x.centavos }
        }
    }
    contas.retain(|(_, a, b)| a != b);
    contas.sort_by_key(|(c, a, b)| (-(b - a).abs(), c.clone()));
    let mut resto = (0usize, 0i64);
    for (i, (cat, a, b)) in contas.into_iter().enumerate() {
        let efeito = b - a;
        if i < CONTAS_VISIVEIS {
            // contribuição negativa = despesa: mostra o gasto em positivo
            let despesa = a <= 0 && b <= 0;
            let (va, vb) = if despesa { (-a, -b) } else { (a, b) };
            let verbo = match (despesa, vb > va) {
                (true, true) => "gasto subiu",
                (true, false) => "gasto caiu",
                (false, true) => "entrou mais",
                (false, false) => "entrou menos",
            };
            let mut c = causa(
                "conta",
                format!("{cat}: {verbo}"),
                efeito,
                format!("{} em {m0} → {} em {m1}.", brl(r(va)), brl(r(vb))),
                vec![format!("{cat}: {} → {} = efeito {} no resultado.", brl(r(va)), brl(r(vb)), sinal(efeito))],
            );
            c.0.conta = Some(cat);
            causas.push(c);
        } else {
            resto = (resto.0 + 1, resto.1 + efeito);
        }
    }
    if resto.0 > 0 && resto.1 != 0 {
        causas.push(causa(
            "outras",
            if resto.0 == 1 { "Outra conta".into() } else { format!("Outras {} contas", resto.0) },
            resto.1,
            if resto.0 == 1 { "Mexeu pouco." } else { "Somadas, porque cada uma mexeu pouco." }.into(),
            vec![format!("Soma das demais variações = {}.", sinal(resto.1))],
        ));
    } else if resto.0 > 0 {
        // as pequenas se anularam: nada a mostrar, mas a conta continua fechando
    }

    causas.sort_by_key(|(_, e)| -e.abs());
    let soma_causas: i64 = causas.iter().map(|(_, e)| e).sum();
    let confere = soma_causas == delta;
    let causas: Vec<Causa> = causas.into_iter().map(|(c, _)| c).collect();

    let verbo = if delta > 0 { "subiu" } else if delta < 0 { "caiu" } else { "ficou igual" };
    let principais: Vec<String> = causas.iter().take(3).map(|c| format!("{} ({})", c.titulo.to_lowercase(), sinal((c.efeito * 100.0).round() as i64))).collect();
    let resumo = if delta == 0 {
        format!("O resultado ficou igual de {m0} para {m1}: {}.", brl(r(res1)))
    } else {
        format!(
            "O resultado {verbo} {} de {m0} para {m1} ({} → {}). O que mais pesou: {}.",
            brl(r(delta.abs())),
            brl(r(res0)),
            brl(r(res1)),
            principais.join("; ")
        )
    };
    let mensagem_cliente = if delta == 0 || causas.is_empty() {
        resumo.clone()
    } else {
        let itens: Vec<String> = causas.iter().take(3).map(|c| format!("- {}: {} no resultado. {}", c.titulo, sinal((c.efeito * 100.0).round() as i64), c.detalhe)).collect();
        format!(
            "Olá! O resultado da empresa {verbo} {} de {m0} para {m1}, de {} para {}. Os principais motivos:\n{}\nFicamos à disposição para conversar sobre isso.",
            brl(r(delta.abs())),
            brl(r(res0)),
            brl(r(res1)),
            itens.join("\n")
        )
    };

    PorQueMudou {
        competencia: competencia.into(),
        competencia_anterior: competencia_anterior.into(),
        resultado_anterior: r(res0),
        resultado_atual: r(res1),
        variacao: r(delta),
        causas,
        confere,
        resumo,
        mensagem_cliente,
    }
}

/// Tira do resultado o efeito das contas que o escritório anotou como "não se
/// repete": é como se elas tivessem ficado no nível do mês anterior. `None` se
/// nenhuma dessas contas está entre as causas do mês.
pub fn sem_nao_recorrentes(p: &PorQueMudou, contas: &[String]) -> Option<SemNaoRecorrentes> {
    let centavos = |v: f64| (v * 100.0).round() as i64;
    let mut retirado = 0i64;
    let mut usadas = Vec::new();
    let mut passos = Vec::new();
    for c in &p.causas {
        let Some(conta) = &c.conta else { continue };
        if !contas.iter().any(|x| x == conta) || usadas.contains(conta) {
            continue;
        }
        retirado += centavos(c.efeito);
        usadas.push(conta.clone());
        passos.push(format!(
            "{conta}: efeito de {} no mês, anotado como não recorrente (a conta volta ao nível de {}).",
            sinal(centavos(c.efeito)),
            mes(&p.competencia_anterior)
        ));
    }
    if usadas.is_empty() {
        return None;
    }
    let atual = centavos(p.resultado_atual);
    let recorrente = atual - retirado;
    let variacao = recorrente - centavos(p.resultado_anterior);
    passos.push(format!(
        "Resultado de {} sem o que não se repete = {} − ({}) = {}.",
        mes(&p.competencia),
        brl(r(atual)),
        sinal(retirado),
        brl(r(recorrente))
    ));
    passos.push(format!(
        "Contra {} em {}: variação de {}.",
        brl(p.resultado_anterior),
        mes(&p.competencia_anterior),
        sinal(variacao)
    ));
    Some(SemNaoRecorrentes {
        contas: usadas,
        retirado: r(retirado),
        resultado_atual: r(atual),
        resultado_recorrente: r(recorrente),
        variacao_recorrente: r(variacao),
        passos,
    })
}

/// " Quem mais pesou: A (−R$ x), B (+R$ y)." — clientes com maior variação nas vendas.
fn clientes_que_pesaram(atual: &[Movimento], anterior: &[Movimento]) -> String {
    let mut v: Vec<(String, i64)> = Vec::new();
    for (lista, s) in [(anterior, -1i64), (atual, 1)] {
        for x in lista.iter().filter(|x| venda(x)) {
            let nome = x.contraparte.clone().unwrap_or_else(|| "Sem cliente identificado".into());
            match v.iter_mut().find(|(n, _)| *n == nome) {
                Some(e) => e.1 += s * x.centavos,
                None => v.push((nome, s * x.centavos)),
            }
        }
    }
    v.retain(|(_, d)| *d != 0);
    v.sort_by_key(|(n, d)| (-d.abs(), n.clone()));
    if v.is_empty() {
        return String::new();
    }
    let top: Vec<String> = v.iter().take(3).map(|(n, d)| format!("{n} ({})", sinal(*d))).collect();
    format!(" Quem mais pesou: {}.", top.join(", "))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn m(linha: &str, cat: &str, cli: Option<&str>, reais: f64, qtd: i64) -> Movimento {
        Movimento { linha: linha.into(), categoria: cat.into(), contraparte: cli.map(String::from), centavos: (reais * 100.0).round() as i64, qtd }
    }

    fn cenario() -> (Vec<Movimento>, Vec<Movimento>) {
        let ant = vec![
            m("receita_bruta", "Vendas", Some("Hotel"), 6000.0, 12),
            m("receita_bruta", "Vendas", Some("Café"), 4000.0, 8),
            m("custos", "Insumos", None, -3000.0, 4),
            m("despesas_operacionais", "Aluguel", None, -2000.0, 1),
            m("despesas_operacionais", "Manutenção", None, -500.0, 1),
            m("despesas_operacionais", "Energia", None, -700.0, 1),
        ];
        let atu = vec![
            m("receita_bruta", "Vendas", Some("Hotel"), 3300.0, 6),
            m("receita_bruta", "Vendas", Some("Café"), 5500.0, 10),
            m("custos", "Insumos", None, -3080.0, 4),
            m("despesas_operacionais", "Aluguel", None, -2000.0, 1),
            m("despesas_operacionais", "Manutenção", None, -2500.0, 2),
            m("despesas_operacionais", "Energia", None, -650.0, 1),
        ];
        (atu, ant)
    }

    #[test]
    fn sem_nao_recorrentes_tira_o_evento_do_resultado() {
        let (atu, ant) = cenario();
        let p = explicar("2026-11", "2026-10", &atu, &ant);
        assert!(sem_nao_recorrentes(&p, &["Aluguel".into()]).is_none(), "aluguel não mudou: não é causa");
        let s = sem_nao_recorrentes(&p, &["Manutenção".into(), "Inexistente".into()]).unwrap();
        assert_eq!(s.contas, vec!["Manutenção".to_string()]);
        assert_eq!(s.retirado, -2000.0);
        assert_eq!(s.resultado_recorrente, p.resultado_atual + 2000.0);
        assert_eq!(s.variacao_recorrente, s.resultado_recorrente - p.resultado_anterior);
        assert!(s.passos.iter().any(|x| x.contains("sem o que não se repete")), "{:?}", s.passos);
    }

    #[test]
    fn soma_das_causas_fecha_com_a_variacao() {
        let (atu, ant) = cenario();
        let p = explicar("2026-11", "2026-10", &atu, &ant);
        assert!(p.confere, "{p:#?}");
        assert!((p.resultado_anterior - 3800.0).abs() < 1e-9);
        assert!((p.resultado_atual - 570.0).abs() < 1e-9);
        let soma: f64 = p.causas.iter().map(|c| c.efeito).sum();
        assert!((soma - p.variacao).abs() < 0.005);
        // a maior causa vem primeiro
        assert!(p.causas.windows(2).all(|w| w[0].efeito.abs() >= w[1].efeito.abs()));
    }

    /// Baixa da P8: seis contas mudaram, a sexta sobrava como "Outras 1 contas".
    #[test]
    fn uma_conta_so_de_resto_fica_no_singular() {
        let atu: Vec<Movimento> = (1..=6).map(|i| m("despesas_operacionais", &format!("Conta {i}"), None, -10.0 * i as f64, 1)).collect();
        let p = explicar("2026-11", "2026-10", &atu, &[]);
        assert!(p.confere && p.causas.iter().any(|c| c.titulo == "Outra conta"), "{:?}", p.causas);
    }

    #[test]
    fn receita_em_volume_e_valor_medio() {
        let (atu, ant) = cenario();
        let p = explicar("2026-11", "2026-10", &atu, &ant);
        // 20 vendas de R$ 500 → 16 vendas de R$ 550: volume −2.000, valor médio +800
        let vol = p.causas.iter().find(|c| c.tipo == "volume").unwrap();
        assert!((vol.efeito + 2000.0).abs() < 1e-9 && vol.titulo == "Menos vendas", "{vol:?}");
        assert!(vol.detalhe.contains("Hotel (−R$ 2.700,00)"), "{}", vol.detalhe);
        let preco = p.causas.iter().find(|c| c.tipo == "valor_medio").unwrap();
        assert!((preco.efeito - 800.0).abs() < 1e-9);
    }

    #[test]
    fn custo_separa_proporcao_e_eficiencia() {
        let (atu, ant) = cenario();
        let p = explicar("2026-11", "2026-10", &atu, &ant);
        // 30% de 10.000; na mesma proporção, 30% de 8.800 = 2.640: acompanhou +360, fora −440
        let acomp = p.causas.iter().find(|c| c.tipo == "proporcional").unwrap();
        assert!((acomp.efeito - 360.0).abs() < 1e-9, "{acomp:?}");
        let fora = p.causas.iter().find(|c| c.tipo == "fora_da_proporcao").unwrap();
        assert!((fora.efeito + 440.0).abs() < 1e-9, "{fora:?}");
        assert!(fora.detalhe.contains("30,0%") && fora.detalhe.contains("35,0%"));
        let manut = p.causas.iter().find(|c| c.titulo == "Manutenção: gasto subiu").unwrap();
        assert!((manut.efeito + 2000.0).abs() < 1e-9 && manut.detalhe.contains("R$ 500,00 em outubro/2026 → R$ 2.500,00"));
        assert!(!p.causas.iter().any(|c| c.titulo.starts_with("Aluguel")), "conta sem mudança não aparece");
        assert!(p.resumo.starts_with("O resultado caiu R$ 3.230,00 de outubro/2026 para novembro/2026"), "{}", p.resumo);
        assert!(p.mensagem_cliente.contains("Os principais motivos"));
    }

    #[test]
    fn muitas_contas_viram_outras_e_ainda_fecha() {
        let ant: Vec<Movimento> = (0..9).map(|i| m("despesas_operacionais", &format!("Conta {i}"), None, -100.0, 1)).collect();
        let atu: Vec<Movimento> = (0..9).map(|i| m("despesas_operacionais", &format!("Conta {i}"), None, -100.0 - 10.0 * (i as f64 + 1.0), 1)).collect();
        let p = explicar("2026-11", "2026-10", &atu, &ant);
        assert!(p.confere);
        assert_eq!(p.causas.iter().filter(|c| c.tipo == "conta").count(), CONTAS_VISIVEIS);
        assert!(p.causas.iter().any(|c| c.titulo == "Outras 4 contas"));
    }

    #[test]
    fn arredondamento_em_centavos_fecha() {
        let ant = vec![m("receita_bruta", "V", None, 100.0, 3), m("custos", "C", None, -33.33, 1)];
        let atu = vec![m("receita_bruta", "V", None, 101.01, 7), m("custos", "C", None, -50.0, 1)];
        let p = explicar("2026-11", "2026-10", &atu, &ant);
        assert!(p.confere, "{p:#?}");
        assert_eq!(div_arred(5, 2), 3);
        assert_eq!(div_arred(-5, 2), -3);
        assert_eq!(div_arred(7, 3), 2);
        assert_eq!(div_arred(-7, 3), -2);
    }

    /// Média 7 da P8: devolução não é venda. Antes, uma devolução aparecia como "Mais vendas".
    #[test]
    fn devolucao_nao_conta_como_venda() {
        let ant = vec![m("receita_bruta", "Vendas", None, 10_000.0, 10), m("custos", "Insumos", None, -3000.0, 1)];
        let mut atu = ant.clone();
        atu.push(m("receita_bruta", "Vendas", None, -100.0, 1));
        let p = explicar("2026-11", "2026-10", &atu, &ant);
        assert!(p.confere, "{p:#?}");
        assert!(!p.causas.iter().any(|c| c.tipo == "volume" || c.tipo == "valor_medio"), "nada mudou nas vendas: {:#?}", p.causas);
        let d = p.causas.iter().find(|c| c.titulo == "Mais devoluções").expect("a devolução é a causa");
        assert_eq!(d.efeito, -100.0);
        assert_eq!(d.detalhe, "Nenhuma devolução em outubro/2026 → 1 devolução em novembro/2026, somando R$ 100,00.");
        // o mês seguinte sem devolução melhora por isso, e não por vender menos
        let p = explicar("2026-12", "2026-11", &ant, &atu);
        assert!(p.confere && p.causas.iter().any(|c| c.titulo == "Menos devoluções" && c.efeito == 100.0), "{p:#?}");
        // um lançamento só: não é "1 venda", é a receita somada
        let p = explicar("2026-11", "2026-10", &ant, &[m("receita_bruta", "Vendas", None, 900.0, 1)]);
        let rec = p.causas.iter().find(|c| c.tipo == "receita").expect("receita bruta como causa");
        assert!(rec.passos.iter().any(|x| x.starts_with("A receita veio em 1 lançamento em outubro/2026 e 10 lançamentos")), "{rec:#?}");
    }

    /// Defeito 11 da jornada: receita lançada por quinzena (2 lançamentos no mês) virava
    /// "R$ 11.329,13 por venda" no PDF do cliente. Lançamento não é venda.
    #[test]
    fn receita_por_quinzena_nao_vira_valor_medio_por_venda() {
        let ant = vec![m("receita_bruta", "Vendas balcão", None, 45_067.55, 2), m("custos", "Insumos", None, -10_000.0, 3)];
        let atu = vec![m("receita_bruta", "Vendas balcão", None, 47_061.05, 2), m("custos", "Insumos", None, -10_400.0, 3)];
        let p = explicar("2026-11", "2026-10", &atu, &ant);
        assert!(p.confere, "{p:#?}");
        assert!(!p.causas.iter().any(|c| c.tipo == "volume" || c.tipo == "valor_medio"), "{:#?}", p.causas);
        let tudo = format!("{p:?}");
        assert!(!tudo.contains("por venda") && !tudo.contains("Mais vendas") && !tudo.contains("Menos vendas"), "{tudo}");
        let rec = p.causas.iter().find(|c| c.tipo == "receita").unwrap();
        assert_eq!(rec.titulo, "Receita bruta maior");
        assert!((rec.efeito - 1993.50).abs() < 1e-9, "{rec:?}");
        assert!(rec.detalhe.starts_with("R$ 45.067,55 em outubro/2026 → R$ 47.061,05 em novembro/2026."), "{}", rec.detalhe);
        assert!(rec.passos[1].contains("2 lançamentos em outubro/2026 e 2 lançamentos em novembro/2026"), "{:?}", rec.passos);
        // a partir de VENDAS_MINIMAS lançamentos nos dois meses, cada um conta como venda
        let ant = vec![m("receita_bruta", "Vendas", None, 10_000.0, VENDAS_MINIMAS)];
        let atu = vec![m("receita_bruta", "Vendas", None, 13_200.0, VENDAS_MINIMAS + 1)];
        let p = explicar("2026-11", "2026-10", &atu, &ant);
        assert!(p.causas.iter().any(|c| c.tipo == "volume") && p.causas.iter().any(|c| c.tipo == "valor_medio"), "{:#?}", p.causas);
        // num mês com muitas vendas e outro com poucos lançamentos, não compara valor médio
        let p = explicar("2026-11", "2026-10", &[m("receita_bruta", "Vendas", None, 13_200.0, 2)], &ant);
        assert!(!p.causas.iter().any(|c| c.tipo == "valor_medio"), "{:#?}", p.causas);
    }
}
