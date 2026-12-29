//! Regras fiscais puras sobre notas: o que cada CFOP representa e a comparação das notas com
//! a receita lançada. Tudo em centavos; nada aqui lê arquivo nem banco.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

/// O que o CFOP diz da operação, do ponto de vista de quem emitiu a nota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operacao {
    /// Saída que é receita: mercadoria, produção, substituição tributária, combustível, serviço.
    Venda,
    /// Entrada de mercadoria (na nota da própria empresa: importação, produtor rural).
    Compra,
    /// Devolução: abate a venda (ou a compra) que desfaz.
    Devolucao,
    /// Remessa, transferência, bonificação, uso e consumo: não é receita.
    Outra,
}

/// (operação, a nota é de saída). CFOP fora do formato = `Outra`.
///
/// Além do grupo x.1xx: substituição tributária (x.40x), combustíveis (x.65x), venda com fim
/// específico de exportação (x.50x) e serviço na nota conjugada (x.933). Transferência entre
/// estabelecimentos (x.151 a x.156) está no grupo x.1xx, mas não é venda nem compra.
pub fn operacao(cfop: &str) -> (Operacao, bool) {
    let b = cfop.as_bytes();
    if b.len() != 4 || !b.iter().all(u8::is_ascii_digit) {
        return (Operacao::Outra, false);
    }
    let n: u16 = cfop[1..].parse().unwrap_or(0);
    let saida = matches!(b[0], b'5'..=b'7');
    if !saida && !matches!(b[0], b'1'..=b'3') {
        return (Operacao::Outra, false);
    }
    let op = match n {
        151..=156 => Operacao::Outra,
        200..=299 | 410 | 411 | 503 | 660..=662 => Operacao::Devolucao,
        412 | 413 if saida => Operacao::Devolucao,
        504 if !saida => Operacao::Devolucao,
        100..=199 | 401 | 403 | 501 => if saida { Operacao::Venda } else { Operacao::Compra },
        402 | 405 | 502 | 651..=656 | 667 | 933 if saida => Operacao::Venda,
        406 | 407 | 651..=653 if !saida => Operacao::Compra,
        _ => Operacao::Outra,
    };
    (op, saida)
}

/// CFOP de venda do que a própria empresa produziu (tributação do Anexo II no Simples).
pub fn producao(cfop: &str) -> bool {
    operacao(cfop).0 == Operacao::Venda
        && matches!(cfop[1..].parse::<u16>(), Ok(101 | 103 | 105 | 107 | 109 | 111 | 113 | 116 | 118 | 122 | 401 | 402 | 501 | 651..=653))
}

// ---------- notas × receita ----------

/// Nota de venda da empresa (homologação, remessa e nota de terceiros já ficaram de fora).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotaVenda {
    pub id: i64,
    pub numero: Option<String>,
    /// nfe | nfce | nfse
    pub modelo: Option<String>,
    pub data: NaiveDate,
    /// Venda da nota; negativo quando a nota é uma devolução.
    pub centavos: i64,
    pub documento: Option<String>,
    pub nome: Option<String>,
}

/// Receita bruta lançada (não cancelada).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceitaLancada {
    pub id: i64,
    pub data: NaiveDate,
    pub centavos: i64,
    /// Campo "documento" do lançamento ("NF 1021", "RPS 12").
    pub documento: Option<String>,
    pub descricao: Option<String>,
    pub contraparte_documento: Option<String>,
    pub contraparte: Option<String>,
}

/// Dias entre a emissão da nota e a data da receita para casar só pelo valor.
pub const DIAS_NOTA_RECEITA: i64 = 5;
/// Dias antes e depois do mês em que se procura a outra ponta (parcelas em 30, 60 e 90 dias).
pub const DIAS_JANELA: i64 = 100;

/// Notas e lançamentos que são a mesma venda. Quase sempre uma nota e um lançamento; várias
/// parcelas de uma nota, ou os cupons de um dia num lançamento só.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ligacao {
    pub notas: Vec<i64>,
    pub lancamentos: Vec<i64>,
    pub notas_centavos: i64,
    pub receita_centavos: i64,
}

/// Linha da conta que explica a diferença.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Parcela {
    pub rotulo: &'static str,
    pub centavos: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Comparacao {
    /// Notas de venda do mês e quanto somam (devoluções à parte).
    pub notas: usize,
    pub notas_centavos: i64,
    pub devolucoes_centavos: i64,
    pub receitas: usize,
    pub receita_centavos: i64,
    /// notas − receita
    pub diferenca_centavos: i64,
    /// Notas do mês com receita encontrada.
    pub casadas: usize,
    /// Notas sem receita lançada, da maior para a menor.
    pub sem_lancamento: Vec<i64>,
    pub sem_lancamento_centavos: i64,
    /// Receita lançada sem nota, da maior para a menor.
    pub sem_nota: Vec<i64>,
    pub sem_nota_centavos: i64,
    /// Ligadas, mas com valor diferente.
    pub valor_diferente: Vec<Ligacao>,
    pub valor_diferente_centavos: i64,
    /// Nota cancelada cuja receita continua lançada.
    pub canceladas_lancadas: Vec<Ligacao>,
    pub canceladas_lancadas_centavos: i64,
    /// O que explica a diferença; a soma é a própria diferença.
    pub conta: Vec<Parcela>,
}

/// Números escritos no documento ou na descrição, sem zeros à esquerda: "NF 001021/1" → 1021, 1.
fn numeros(t: Option<&str>) -> impl Iterator<Item = &str> {
    t.unwrap_or("").split(|c: char| !c.is_ascii_digit()).map(|n| n.trim_start_matches('0')).filter(|n| !n.is_empty())
}

fn cita_nota(t: &str) -> bool {
    crate::util::normalizar_texto(t).split(' ').any(|p| matches!(p, "nf" | "nfe" | "nfse" | "nfce" | "nfs" | "nota" | "danfe" | "rps"))
}

/// Quem é a outra parte, pronto para comparar: raiz do CNPJ (ou CPF) e nome sem acento.
struct Pessoa {
    doc: String,
    nome: String,
}

fn pessoa(doc: Option<&str>, nome: Option<&str>) -> Pessoa {
    let mut d = crate::util::doc_fiscal(doc.unwrap_or(""));
    if crate::util::e_cnpj(&d) {
        d.truncate(8);
    }
    // "Consumidor final" na nota não identifica ninguém: não pode contradizer o nome do lançamento
    let nome = nome.map(crate::util::normalizar_texto).filter(|n| !(d.is_empty() && n.starts_with("consumidor"))).unwrap_or_default();
    Pessoa { doc: d, nome }
}

impl Pessoa {
    /// Pelo CPF/CNPJ (matriz e filial contam como a mesma) ou, sem ele, pelo nome. `None` = não dá para saber.
    fn mesma(&self, o: &Pessoa) -> Option<bool> {
        if !self.doc.is_empty() && !o.doc.is_empty() {
            return Some(self.doc == o.doc);
        }
        if self.nome.is_empty() || o.nome.is_empty() {
            return None;
        }
        let inicio = |t: &str| t.splitn(3, ' ').take(2).map(str::to_string).collect::<Vec<_>>();
        Some(self.nome.starts_with(&o.nome) || o.nome.starts_with(&self.nome) || inicio(&self.nome) == inicio(&o.nome))
    }
}

/// Liga cada nota de venda à receita lançada. Na ordem:
/// 1. o número da nota escrito no lançamento, somando as parcelas;
/// 2. mesmo valor ao centavo e data a até [`DIAS_NOTA_RECEITA`] dias, primeiro com o mesmo comprador;
/// 3. cupons (NFC-e e notas sem comprador) somados no dia, contra um lançamento daquele dia;
/// 4. os cupons que sobraram somados no mês, contra um lançamento daquele mês.
///
/// `so_certas` (para nota cancelada) não soma cupons e, sem saber quem é o comprador, só liga pelo
/// número com o mesmo valor ou por valor e data quando há uma receita só que serve.
pub fn ligar(notas: &[NotaVenda], receitas: &[ReceitaLancada], so_certas: bool) -> Vec<Ligacao> {
    let quem_n: Vec<Pessoa> = notas.iter().map(|n| pessoa(n.documento.as_deref(), n.nome.as_deref())).collect();
    let quem_r: Vec<Pessoa> = receitas.iter().map(|r| pessoa(r.contraparte_documento.as_deref(), r.contraparte.as_deref())).collect();
    let mut nota_ok: Vec<bool> = notas.iter().map(|n| n.centavos <= 0).collect();
    let mut rec_ok = vec![false; receitas.len()];
    let mut ligacoes = Vec::new();
    let mut ligar = |ns: &[usize], rs: &[usize], nota_ok: &mut [bool], rec_ok: &mut [bool]| {
        ns.iter().for_each(|&n| nota_ok[n] = true);
        rs.iter().for_each(|&r| rec_ok[r] = true);
        ligacoes.push(Ligacao {
            notas: ns.iter().map(|&n| notas[n].id).collect(),
            lancamentos: rs.iter().map(|&r| receitas[r].id).collect(),
            notas_centavos: ns.iter().map(|&n| notas[n].centavos).sum(),
            receita_centavos: rs.iter().map(|&r| receitas[r].centavos).sum(),
        });
    };

    // 1. número da nota: no campo documento qualquer número vale; na descrição, só se ela cita nota
    let mut por_numero: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, r) in receitas.iter().enumerate() {
        let desc = r.descricao.as_deref().filter(|d| cita_nota(d));
        for n in numeros(r.documento.as_deref()).chain(numeros(desc)) {
            let v = por_numero.entry(n).or_default();
            if v.last() != Some(&i) {
                v.push(i);
            }
        }
    }
    for (i, n) in notas.iter().enumerate() {
        if nota_ok[i] {
            continue;
        }
        let Some(num) = n.numero.as_deref().map(|x| x.trim_start_matches('0')).filter(|x| !x.is_empty()) else { continue };
        let livres: Vec<usize> =
            por_numero.get(num).into_iter().flatten().copied().filter(|&r| !rec_ok[r] && quem_n[i].mesma(&quem_r[r]) != Some(false)).collect();
        if livres.is_empty() {
            continue;
        }
        let soma: i64 = livres.iter().map(|&r| receitas[r].centavos).sum();
        if so_certas && livres.iter().any(|&r| quem_n[i].mesma(&quem_r[r]).is_none()) {
            if let Some(&r) = livres.iter().find(|&&r| receitas[r].centavos == n.centavos) {
                ligar(&[i], &[r], &mut nota_ok, &mut rec_ok);
            }
        } else if soma == n.centavos {
            ligar(&[i], &livres, &mut nota_ok, &mut rec_ok);
        } else if let Some(&r) = livres.iter().find(|&&r| receitas[r].centavos == n.centavos) {
            ligar(&[i], &[r], &mut nota_ok, &mut rec_ok);
        } else if livres.iter().all(|&r| quem_n[i].mesma(&quem_r[r]) == Some(true)) {
            // o número pode ser coincidência ("12" de "12/2026"): sem o valor bater, só com o mesmo comprador
            ligar(&[i], &livres, &mut nota_ok, &mut rec_ok);
        }
    }

    // 2. valor e data: primeiro com o mesmo comprador, depois sem saber quem é. Cada receita usada
    // sai do conjunto, então mil vendas iguais no mesmo dia não se comparam todas com todas
    for conhecido in [true, false] {
        let anonima = |p: &Pessoa| p.doc.is_empty() && p.nome.is_empty();
        let mut livres: HashMap<i64, BTreeSet<(NaiveDate, usize)>> = HashMap::new();
        for (i, r) in receitas.iter().enumerate().filter(|(i, _)| !rec_ok[*i] && !(conhecido && anonima(&quem_r[*i]))) {
            livres.entry(r.centavos).or_default().insert((r.data, i));
        }
        for (i, n) in notas.iter().enumerate() {
            if nota_ok[i] || (conhecido && anonima(&quem_n[i])) {
                continue;
            }
            let Some(v) = livres.get_mut(&n.centavos) else { continue };
            let serve = |r: usize| quem_n[i].mesma(&quem_r[r]) == conhecido.then_some(true);
            let achado = if so_certas && !conhecido {
                // nota cancelada sem saber quem comprou: só com uma receita só daquele valor na janela
                let (de, ate) = (n.data - Duration::days(DIAS_NOTA_RECEITA), n.data + Duration::days(DIAS_NOTA_RECEITA));
                let mut todas = v.range((de, 0)..=(ate, usize::MAX)).map(|&(_, r)| r).filter(|&r| serve(r));
                match (todas.next(), todas.next()) {
                    (Some(r), None) => Some(r),
                    _ => None,
                }
            } else {
                (0..=DIAS_NOTA_RECEITA).flat_map(|k| [k, -k]).find_map(|k| {
                    let dia = n.data + Duration::days(k);
                    v.range((dia, 0)..=(dia, usize::MAX)).map(|&(_, r)| r).find(|&r| serve(r))
                })
            };
            if let Some(r) = achado {
                v.remove(&(receitas[r].data, r));
                ligar(&[i], &[r], &mut nota_ok, &mut rec_ok);
            }
        }
    }

    // 3 e 4. cupons: a soma do dia, depois a do mês, contra um lançamento só
    let cupom = |i: usize| notas[i].modelo.as_deref() == Some("nfce") || quem_n[i].doc.is_empty();
    for por_dia in [true, false] {
        if so_certas {
            break;
        }
        let chave = |d: NaiveDate| if por_dia { d } else { d.with_day(1).unwrap_or(d) };
        let mut grupos: BTreeMap<NaiveDate, Vec<usize>> = BTreeMap::new();
        for i in (0..notas.len()).filter(|&i| !nota_ok[i] && cupom(i)) {
            grupos.entry(chave(notas[i].data)).or_default().push(i);
        }
        let mut livres: HashMap<(NaiveDate, i64), usize> = HashMap::new();
        for r in (0..receitas.len()).rev().filter(|&r| !rec_ok[r]) {
            livres.insert((chave(receitas[r].data), receitas[r].centavos), r);
        }
        for (dia, ns) in grupos {
            let soma: i64 = ns.iter().map(|&n| notas[n].centavos).sum();
            if let Some(&r) = livres.get(&(dia, soma)) {
                ligar(&ns, &[r], &mut nota_ok, &mut rec_ok);
            }
        }
    }
    ligacoes
}

/// Compara as notas de `de` a `ate` (inclusive) com a receita lançada no mesmo período. `notas`,
/// `canceladas` e `receitas` podem trazer dias a mais dos dois lados ([`DIAS_JANELA`]): é lá que
/// aparece a venda do dia 30 lançada no mês seguinte.
pub fn comparar(notas: &[NotaVenda], canceladas: &[NotaVenda], receitas: &[ReceitaLancada], de: NaiveDate, ate: NaiveDate) -> Comparacao {
    let no_mes = |d: NaiveDate| d >= de && d <= ate;
    let nota: HashMap<i64, &NotaVenda> = notas.iter().map(|n| (n.id, n)).collect();
    let receita: HashMap<i64, &ReceitaLancada> = receitas.iter().map(|r| (r.id, r)).collect();
    let ligacoes = ligar(notas, receitas, false);
    let com_nota: HashSet<i64> = ligacoes.iter().flat_map(|l| l.lancamentos.iter().copied()).collect();
    let com_receita: HashSet<i64> = ligacoes.iter().flat_map(|l| l.notas.iter().copied()).collect();

    // receita que sobrou e é de uma nota cancelada
    let sobras: Vec<ReceitaLancada> = receitas.iter().filter(|r| no_mes(r.data) && !com_nota.contains(&r.id)).cloned().collect();
    let mut canceladas_lancadas = ligar(canceladas, &sobras, true);
    canceladas_lancadas.sort_by_key(|l| -l.receita_centavos);
    let de_cancelada: HashSet<i64> = canceladas_lancadas.iter().flat_map(|l| l.lancamentos.iter().copied()).collect();

    let vendas: Vec<&NotaVenda> = notas.iter().filter(|n| n.centavos > 0 && no_mes(n.data)).collect();
    let mut sem_lancamento: Vec<&&NotaVenda> = vendas.iter().filter(|n| !com_receita.contains(&n.id)).collect();
    sem_lancamento.sort_by_key(|n| (-n.centavos, n.data, n.id));
    let mut sem_nota: Vec<&ReceitaLancada> = sobras.iter().filter(|r| !de_cancelada.contains(&r.id)).collect();
    sem_nota.sort_by_key(|r| (-r.centavos, r.data, r.id));

    // ligação que atravessa o mês: a parte lançada fora dele explica diferença, não é erro de valor
    let (mut em_outro_mes, mut de_outro_mes, mut valor_diferente) = (0i64, 0i64, Vec::new());
    for l in &ligacoes {
        let fora: i64 = l.lancamentos.iter().map(|r| receita[r]).filter(|r| !no_mes(r.data)).map(|r| r.centavos).sum();
        if l.notas.iter().any(|n| no_mes(nota[n].data)) {
            em_outro_mes += fora;
            if l.notas_centavos != l.receita_centavos {
                valor_diferente.push(l.clone());
            }
        } else {
            de_outro_mes += l.receita_centavos - fora;
        }
    }
    valor_diferente.sort_by_key(|l| (-(l.notas_centavos - l.receita_centavos).abs(), l.notas[0]));

    let notas_centavos: i64 = vendas.iter().map(|n| n.centavos).sum();
    let do_mes: Vec<&ReceitaLancada> = receitas.iter().filter(|r| no_mes(r.data)).collect();
    let receita_centavos: i64 = do_mes.iter().map(|r| r.centavos).sum();
    let mut c = Comparacao {
        notas: vendas.len(),
        notas_centavos,
        devolucoes_centavos: -notas.iter().filter(|n| no_mes(n.data)).map(|n| n.centavos.min(0)).sum::<i64>(),
        receitas: do_mes.len(),
        receita_centavos,
        diferenca_centavos: notas_centavos - receita_centavos,
        casadas: vendas.len() - sem_lancamento.len(),
        sem_lancamento_centavos: sem_lancamento.iter().map(|n| n.centavos).sum(),
        sem_lancamento: sem_lancamento.iter().map(|n| n.id).collect(),
        sem_nota_centavos: sem_nota.iter().map(|r| r.centavos).sum(),
        sem_nota: sem_nota.iter().map(|r| r.id).collect(),
        valor_diferente_centavos: valor_diferente.iter().map(|l| l.notas_centavos - l.receita_centavos).sum(),
        valor_diferente,
        canceladas_lancadas_centavos: canceladas_lancadas.iter().map(|l| l.receita_centavos).sum(),
        canceladas_lancadas,
        conta: vec![],
    };
    c.conta = [
        ("Notas sem receita lançada", c.sem_lancamento_centavos),
        ("Notas lançadas com outro valor", c.valor_diferente_centavos),
        ("Notas deste mês lançadas em outro mês", em_outro_mes),
        ("Receita sem nota", -c.sem_nota_centavos),
        ("Receita de nota cancelada", -c.canceladas_lancadas_centavos),
        ("Receita deste mês de notas de outro mês", -de_outro_mes),
    ]
    .into_iter()
    .filter(|(_, v)| *v != 0)
    .map(|(rotulo, centavos)| Parcela { rotulo, centavos })
    .collect();
    debug_assert_eq!(c.conta.iter().map(|p| p.centavos).sum::<i64>(), c.diferenca_centavos);
    c
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(t: &str) -> NaiveDate {
        NaiveDate::parse_from_str(t, "%Y-%m-%d").unwrap()
    }
    fn nota(id: i64, numero: &str, data: &str, centavos: i64, doc: &str) -> NotaVenda {
        NotaVenda { id, numero: (!numero.is_empty()).then(|| numero.into()), modelo: Some("nfe".into()), data: d(data), centavos, documento: (!doc.is_empty()).then(|| doc.into()), nome: None }
    }
    fn rec(id: i64, data: &str, centavos: i64, documento: &str, doc: &str) -> ReceitaLancada {
        ReceitaLancada {
            id,
            data: d(data),
            centavos,
            documento: (!documento.is_empty()).then(|| documento.into()),
            descricao: None,
            contraparte_documento: (!doc.is_empty()).then(|| doc.into()),
            contraparte: None,
        }
    }
    /// Novembro inteiro. A conta que explica a diferença sempre soma a diferença.
    fn nov(notas: &[NotaVenda], canceladas: &[NotaVenda], recs: &[ReceitaLancada]) -> Comparacao {
        let c = comparar(notas, canceladas, recs, d("2026-11-01"), d("2026-11-30"));
        assert_eq!(c.conta.iter().map(|p| p.centavos).sum::<i64>(), c.diferenca_centavos, "{c:?}");
        c
    }
    const A: &str = "90000001000138";
    const B: &str = "90000002000182";

    #[test]
    fn cfop_por_operacao() {
        for (c, op, saida) in [
            ("5102", Operacao::Venda, true), ("6108", Operacao::Venda, true), ("7102", Operacao::Venda, true), ("5405", Operacao::Venda, true),
            ("5933", Operacao::Venda, true), ("5202", Operacao::Devolucao, true), ("5411", Operacao::Devolucao, true),
            ("5910", Operacao::Outra, true), ("5152", Operacao::Outra, true), ("1151", Operacao::Outra, false),
            ("5656", Operacao::Venda, true), ("5661", Operacao::Devolucao, true), ("1652", Operacao::Compra, false), ("6502", Operacao::Venda, true),
            ("1504", Operacao::Devolucao, false), ("5551", Operacao::Outra, true), ("5124", Operacao::Venda, true), ("5929", Operacao::Outra, true),
            ("1102", Operacao::Compra, false), ("3102", Operacao::Compra, false), ("1403", Operacao::Compra, false),
            ("1202", Operacao::Devolucao, false), ("2411", Operacao::Devolucao, false), ("1556", Operacao::Outra, false),
            ("", Operacao::Outra, false), ("51", Operacao::Outra, false), ("é10", Operacao::Outra, false),
        ] {
            assert_eq!(operacao(c), (op, saida), "{c}");
        }
    }

    #[test]
    fn producao_propria() {
        assert!(producao("5101") && producao("6107") && producao("5401") && producao("7101"));
        assert!(!producao("5102") && !producao("6108") && !producao("5405") && !producao("1101") && !producao("5151") && !producao(""));
    }

    #[test]
    fn casa_pelo_numero_com_parcelas_e_mostra_o_valor_diferente() {
        let notas = [nota(1, "1021", "2026-11-03", 90_000, A), nota(2, "1022", "2026-11-04", 50_000, B), nota(3, "1023", "2026-11-05", 70_000, A)];
        let recs = [
            // três parcelas da 1021, duas delas fora do mês
            rec(10, "2026-11-03", 30_000, "NF 001021", A), rec(11, "2026-12-03", 30_000, "NF 1021-2", A), rec(12, "2027-01-03", 30_000, "NF 1021/3", A),
            // a 1022 lançada com outro valor
            rec(13, "2026-11-04", 45_000, "NF 1022", B),
        ];
        let c = nov(&notas, &[], &recs);
        assert_eq!((c.notas, c.casadas), (3, 2));
        assert_eq!((c.sem_lancamento.clone(), c.sem_lancamento_centavos), (vec![3], 70_000));
        assert_eq!(c.valor_diferente, vec![Ligacao { notas: vec![2], lancamentos: vec![13], notas_centavos: 50_000, receita_centavos: 45_000 }]);
        assert!(c.sem_nota.is_empty());
        assert_eq!(c.diferenca_centavos, 210_000 - 75_000);
        assert!(c.conta.contains(&Parcela { rotulo: "Notas deste mês lançadas em outro mês", centavos: 60_000 }));
    }

    #[test]
    fn numero_por_coincidencia_nao_casa_com_outro_comprador() {
        let c = nov(&[nota(1, "12", "2026-11-03", 90_000, A)], &[], &[rec(10, "2026-11-03", 80_000, "Pedido 12", B)]);
        assert_eq!((c.casadas, c.sem_lancamento.len(), c.sem_nota.len()), (0, 1, 1));
        // sem saber quem é o comprador e com outro valor, também não
        let c = nov(&[nota(1, "12", "2026-11-03", 90_000, A)], &[], &[rec(10, "2026-11-03", 80_000, "12", "")]);
        assert_eq!(c.casadas, 0);
    }

    #[test]
    fn casa_por_valor_e_data_preferindo_o_mesmo_comprador() {
        let notas = [nota(1, "", "2026-11-03", 10_000, A), nota(2, "", "2026-11-03", 10_000, B)];
        let recs = [rec(10, "2026-11-04", 10_000, "", ""), rec(11, "2026-11-05", 10_000, "", A)];
        let c = nov(&notas, &[], &recs);
        assert_eq!((c.casadas, c.sem_lancamento.len(), c.sem_nota.len()), (2, 0, 0));
        // longe demais, ou de outro comprador, fica pendente dos dois lados
        let c = nov(&notas[..1], &[], &[rec(10, "2026-11-20", 10_000, "", ""), rec(11, "2026-11-03", 10_000, "", B)]);
        assert_eq!((c.casadas, c.sem_lancamento_centavos, c.sem_nota_centavos), (0, 10_000, 20_000));
        // filial do mesmo comprador é o mesmo comprador
        let c = nov(&notas[..1], &[], &[rec(10, "2026-11-03", 10_000, "", "90000001000219")]);
        assert_eq!(c.casadas, 1);
    }

    #[test]
    fn venda_na_virada_do_mes_nao_vira_pendencia() {
        let notas = [nota(1, "7", "2026-11-30", 10_000, A), nota(2, "6", "2026-10-31", 4_000, A)];
        let recs = [rec(10, "2026-12-01", 10_000, "NF 7", A), rec(11, "2026-11-02", 4_000, "NF 6", A)];
        let c = nov(&notas, &[], &recs);
        assert!(c.sem_lancamento.is_empty() && c.sem_nota.is_empty() && c.valor_diferente.is_empty());
        assert_eq!((c.notas, c.receitas, c.diferenca_centavos), (1, 1, 6_000));
        assert_eq!(c.conta.len(), 2);
    }

    #[test]
    fn nota_cancelada_com_receita_lancada() {
        let recs = [rec(10, "2026-11-03", 10_000, "NF 7", A), rec(11, "2026-11-03", 10_000, "", "")];
        let c = nov(&[], &[nota(1, "7", "2026-11-03", 10_000, A)], &recs);
        assert_eq!((c.canceladas_lancadas_centavos, c.sem_nota.clone()), (10_000, vec![11]));
        // cancelada e emitida de novo: a receita é da nota que vale
        let c = nov(&[nota(2, "8", "2026-11-03", 10_000, A)], &[nota(1, "7", "2026-11-03", 10_000, A)], &recs[..1]);
        assert_eq!((c.casadas, c.canceladas_lancadas.len(), c.diferenca_centavos), (1, 0, 0));
    }

    #[test]
    fn nota_cancelada_liga_a_venda_sem_comprador_pelo_numero_ou_valor_e_data() {
        // a planilha não diz quem comprou, mas o histórico cita a nota
        let mut r = rec(10, "2026-11-12", 361_000, "", "");
        r.descricao = Some("Bolos e salgados por encomenda NF 1207".into());
        let c = nov(&[], &[nota(1, "1207", "2026-11-12", 361_000, A)], &[r, rec(11, "2026-11-12", 50_000, "", "")]);
        assert_eq!((c.canceladas_lancadas_centavos, c.sem_nota.clone()), (361_000, vec![11]));
        // sem número: valor e data, se só uma receita serve
        let c = nov(&[], &[nota(1, "1207", "2026-11-12", 361_000, A)], &[rec(10, "2026-11-14", 361_000, "", "")]);
        assert_eq!(c.canceladas_lancadas_centavos, 361_000);
        // duas receitas iguais na janela: não dá para saber qual, não liga
        let duas = [rec(10, "2026-11-11", 361_000, "", ""), rec(11, "2026-11-13", 361_000, "", "")];
        assert_eq!(nov(&[], &[nota(1, "1207", "2026-11-12", 361_000, A)], &duas).canceladas_lancadas_centavos, 0);
        // de outro comprador, nem pelo número
        let c = nov(&[], &[nota(1, "1207", "2026-11-12", 361_000, A)], &[rec(10, "2026-11-12", 361_000, "NF 1207", B)]);
        assert_eq!(c.canceladas_lancadas_centavos, 0);
    }

    #[test]
    fn cupons_somados_por_dia_e_por_mes() {
        let mut n: Vec<NotaVenda> = (0..4).map(|i| nota(i, "", if i < 3 { "2026-11-03" } else { "2026-11-10" }, 1_000 + i, "")).collect();
        n.iter_mut().for_each(|x| x.modelo = Some("nfce".into()));
        let c = nov(&n, &[], &[rec(10, "2026-11-03", 3_003, "", ""), rec(11, "2026-11-30", 1_003, "", "")]);
        assert_eq!((c.casadas, c.sem_lancamento.len(), c.sem_nota.len()), (4, 0, 0), "{c:?}");
    }

    #[test]
    fn devolucao_fica_a_parte_e_nao_pede_lancamento() {
        let c = nov(&[nota(1, "1", "2026-11-03", 10_000, A), nota(2, "2", "2026-11-08", -4_000, A)], &[], &[rec(10, "2026-11-03", 10_000, "NF 1", A)]);
        assert_eq!((c.notas, c.notas_centavos, c.devolucoes_centavos, c.diferenca_centavos), (1, 10_000, 4_000, 0));
        assert!(c.sem_lancamento.is_empty() && c.sem_nota.is_empty());
        assert_eq!(nov(&[], &[], &[]), Comparacao::default());
    }

    #[test]
    fn muitas_vendas_iguais_nao_travam() {
        let n: Vec<NotaVenda> = (0..20_000).map(|i| nota(i, "", &format!("2026-11-{:02}", 1 + i % 28), 500, "")).collect();
        let r: Vec<ReceitaLancada> = (0..20_000).map(|i| rec(i, &format!("2026-11-{:02}", 1 + i % 28), 500, "", "")).collect();
        let t = std::time::Instant::now();
        assert_eq!(nov(&n, &[], &r).casadas, 20_000);
        assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
    }
}
