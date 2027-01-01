//! Kit do contador (demanda E2): a planilha com as regras que o código aplica, para o contador do
//! escritório marcar OK, Diferente ou Não sei, e o PDF de uma página que explica o pedido.
//!
//! Tudo sai de `docs/regras/regras.json` e de `docs/piloto/regras-para-validar.md`, embutidos na
//! compilação: mudou o documento, o kit muda junto. Os exemplos em R$ saem das funções do `motor`
//! (a IA não faz conta). A leitura de volta ([`ler_respostas`]) lista o que o contador marcou como
//! Diferente ou Não sei, com o texto dele, para virar teste e correção.

use std::collections::BTreeMap;
use std::io::Cursor;

use motor::presumido::{Linha, Parte};
use motor::simples::{Aliquota, Fracao, brl};
use rust_xlsxwriter::{
    Color, DataValidation, DocProperties, Format, FormatAlign, FormatBorder, Formula, ProtectionOptions, Url, Workbook, XlsxError,
};
use serde::Deserialize;

const REGRAS_JSON: &str = include_str!("../../docs/regras/regras.json");
const REGRAS_MD: &str = include_str!("../../docs/piloto/regras-para-validar.md");

/// As respostas da lista suspensa.
pub const RESPOSTAS: [&str; 3] = ["OK", "Diferente", "Não sei"];
pub const ABA_COMO_USAR: &str = "Como usar";
pub const ABA_TOPO: &str = "Comece por aqui";
pub const ABA_REGRAS: &str = "Regras";
const COL_CONFERE: &str = "Confere?";
const COL_COMO: &str = "Como o escritório faz";

/// Os temas, na ordem da planilha.
pub const TEMAS: [&str; 7] = ["Simples", "Presumido", "MEI", "Reforma 2027", "Prazos e guias", "Contábil", "Extrato"];

/// Minutos estimados: pergunta de topo, regra com ponto em aberto e regra que é só olhar (em segundos).
const SEG_PERGUNTA: u32 = 120;
const SEG_ABERTA: u32 = 45;
const SEG_OLHAR: u32 = 20;

fn tema(n: u32) -> &'static str {
    match n {
        19 | 20 | 21 | 31 | 32 | 33 | 44 | 47 | 49 | 58 | 59 | 72..=75 | 78 => "Simples",
        40 | 41 | 42 | 43 | 48 | 54 | 55 | 56 | 57 => "Presumido",
        60..=62 => "MEI",
        22 | 23 | 24 | 25 | 27 | 29 => "Reforma 2027",
        16 | 17 | 50 | 63..=71 | 77 => "Prazos e guias",
        8..=12 | 14 | 45 | 52 | 53 => "Extrato",
        _ => "Contábil",
    }
}

#[derive(Deserialize)]
struct Arquivo {
    regras: Vec<RegraJson>,
}

#[derive(Deserialize)]
struct RegraJson {
    numero: u32,
    titulo: String,
    tipo: String,
    #[serde(default)]
    onde: Vec<String>,
    #[serde(default)]
    fontes: Vec<Fonte>,
}

#[derive(Deserialize)]
struct Fonte {
    nome: String,
    url: String,
    tipo: String,
}

/// Uma linha da aba Regras.
#[derive(Debug, Clone)]
pub struct Regra {
    pub numero: u32,
    pub tema: &'static str,
    pub assunto: String,
    pub hoje: String,
    pub completa: String,
    pub exemplo: String,
    pub base_legal: String,
    pub link: Option<String>,
    pub veredito: &'static str,
    pub veredito_detalhe: String,
    pub aberta: bool,
    pub onde: String,
}

/// Uma pergunta da aba "Comece por aqui": duas leituras e o efeito em R$ de cada uma.
#[derive(Debug, Clone)]
pub struct Pergunta {
    pub id: String,
    pub regra: u32,
    pub pergunta: String,
    pub caso: String,
    pub leitura_hoje: String,
    pub valor_hoje: Option<f64>,
    pub leitura_outra: String,
    pub valor_outra: Option<f64>,
    /// O que o valor mede ("DAS do mês", "INSS por mês"...) ou, sem valor, o efeito em palavras.
    pub medida: String,
}

/// Uma resposta já marcada (para gerar de novo sem perder o que o contador escreveu, e nos testes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resposta {
    pub aba: String,
    /// "P1".. na aba de topo; o número da regra na aba Regras.
    pub id: String,
    pub assunto: String,
    pub marcou: String,
    pub texto: String,
}

pub struct Kit {
    pub regras: Vec<Regra>,
    pub perguntas: Vec<Pergunta>,
    /// "30/12/2026 14:05".
    pub gerado_em: String,
}

// ---------------------------------------------------------------- leitura dos documentos

/// Tira o markdown: negrito, código entre crases, `<links>`.
fn limpar(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    let mut resto = t;
    // "(`motor/src/x.rs`)": caminho do código, que fica na coluna "Onde no código"
    while let Some(i) = resto.find("(`") {
        match resto[i..].find("`)") {
            Some(j) => {
                s.push_str(&resto[..i]);
                resto = &resto[i + j + 2..];
            }
            None => break,
        }
    }
    s.push_str(resto);
    let s = s.replace("**", "").replace('`', "").replace(['<', '>'], "");
    // "(motor/src/x.rs; Lei ...)" → "(Lei ...)"; "(L4; motor/src/mei.rs)" → "(L4)"
    let s: String = {
        let mut out = Vec::new();
        for w in s.split(' ') {
            let nucleo = w.trim_matches(|c: char| "();,".contains(c));
            if nucleo.contains("/src/") || nucleo.ends_with(".rs") || nucleo.ends_with(".py") || nucleo.ends_with(".js") {
                let abre = w.starts_with('(');
                let fecha = w.rfind(')');
                match (abre, fecha) {
                    (true, None) => out.push("(".to_string()),
                    (false, Some(i)) => {
                        if let Some(u) = out.last_mut() {
                            *u = format!("{}{}", u.trim_end_matches([';', ',']), &w[i..]);
                        }
                    }
                    _ => {}
                }
                continue;
            }
            out.push(w.to_string());
        }
        out.join(" ").replace("( ", "(").replace(" ()", "").replace("()", "")
    };
    s.split_whitespace().collect::<Vec<_>>().join(" ").replace(" .", ".").replace(" ,", ",")
}

/// As duas primeiras frases, até ~320 caracteres: o "o que a Ledvia faz hoje" em linguagem simples.
fn resumo(t: &str) -> String {
    const ABREV: [&str; 9] = ["Ex", "ex", "art", "arts", "n", "inc", "Res", "p", "Obs"];
    let cs: Vec<char> = t.chars().collect();
    let mut frases = Vec::new();
    let mut ini = 0;
    for i in 0..cs.len() {
        if !matches!(cs[i], '.' | '?') || i + 2 >= cs.len() || cs[i + 1] != ' ' {
            continue;
        }
        let prox = cs[i + 2];
        if !(prox.is_uppercase() || prox.is_ascii_digit()) {
            continue;
        }
        let palavra: String = cs[ini..i].iter().rev().take_while(|c| c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
        if ABREV.contains(&palavra.as_str()) || palavra.chars().all(|c| c.is_ascii_digit()) && !palavra.is_empty() && cs[i].eq(&'.') && prox.is_ascii_digit() {
            continue;
        }
        frases.push(cs[ini..=i].iter().collect::<String>().trim().to_string());
        ini = i + 2;
    }
    if ini < cs.len() {
        frases.push(cs[ini..].iter().collect::<String>().trim().to_string());
    }
    let mut r = String::new();
    for (k, f) in frases.iter().enumerate() {
        if k >= 2 || (!r.is_empty() && r.chars().count() + f.chars().count() > 320) {
            break;
        }
        if !r.is_empty() {
            r.push(' ');
        }
        r.push_str(f);
    }
    if r.chars().count() > 340 {
        let mut curto: String = r.chars().take(320).collect();
        if let Some(i) = curto.rfind(' ') {
            curto.truncate(i);
        }
        r = format!("{curto}…");
    } else if frases.len() > 2 || r.len() < t.len() {
        r.push_str(" (segue na regra completa)");
    }
    r
}

/// Células de uma linha de tabela markdown ("| a | b | c |").
fn celulas(l: &str) -> Vec<String> {
    let l = l.trim();
    if !l.starts_with('|') {
        return Vec::new();
    }
    l.trim_matches('|').split('|').map(|c| c.trim().to_string()).collect()
}

/// Números de regra numa célula: "**24, 25, 28, 29**" → [24, 25, 28, 29].
fn numeros(c: &str) -> Vec<u32> {
    let c = c.replace("**", "");
    let c = c.split('(').next().unwrap_or("");
    c.split(',').filter_map(|x| x.trim().parse().ok()).collect()
}

struct Md {
    texto: BTreeMap<u32, String>,
    v7: BTreeMap<u32, (String, String)>,
    v8: BTreeMap<u32, Vec<String>>,
}

fn ler_md(md: &str) -> Md {
    let (mut texto, mut v7, mut v8) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::<u32, Vec<String>>::new());
    // 0: regras; 1: conferência V7; 2: correções V8; 3: depois
    let mut parte = 0;
    for l in md.lines() {
        if l.starts_with("## Conferido no texto oficial") {
            parte = 1;
        } else if l.starts_with("### Corrigido em 30/12/2026") {
            parte = 2;
        } else if l.starts_with("## Depois da conferência") {
            parte = 3;
        }
        let c = celulas(l);
        if c.len() < 3 {
            continue;
        }
        match parte {
            0 => {
                if let Ok(n) = c[0].parse::<u32>() {
                    texto.insert(n, c[1].clone());
                }
            }
            1 => {
                for n in numeros(&c[0]) {
                    v7.insert(n, (limpar(&c[1]), limpar(&c[2])));
                }
            }
            2 => {
                let ns = numeros(&c[0]);
                let letra = c[0].split_once(')').and_then(|_| c[0].split('(').nth(1)).map(|x| format!("({}) ", x.trim_end_matches(')'))).unwrap_or_default();
                for n in ns {
                    v8.entry(n).or_default().push(format!("{letra}{} Exemplo: {}", limpar(&c[1]), limpar(&c[2])));
                }
            }
            _ => {}
        }
    }
    Md { texto, v7, v8 }
}

fn categoria(v: &str) -> &'static str {
    let l = v.to_lowercase();
    if l.contains("diferente") && l.contains("corrigid") {
        "Diferente, corrigido"
    } else if l.starts_with("não aberto") || l.starts_with("sem texto") {
        "Não aberto"
    } else if l.starts_with("interpreta") || l.contains("a decidir") {
        "Interpretação"
    } else if l.contains("diferente por escolha") {
        "Diferente por escolha (conservador)"
    } else if l.starts_with("igual") && l.contains("interpreta") {
        "Igual, com ponto de interpretação"
    } else if l.starts_with("igual") {
        "Igual"
    } else {
        "Interpretação"
    }
}

/// As regras (hoje 79), na ordem da planilha: por tema e, dentro dele, as que têm ponto em aberto primeiro.
pub fn regras() -> Vec<Regra> {
    let arq: Arquivo = serde_json::from_str(REGRAS_JSON).expect("docs/regras/regras.json válido");
    let md = ler_md(REGRAS_MD);
    let mut v: Vec<Regra> = arq
        .regras
        .into_iter()
        .map(|r| {
            let completa = md.texto.get(&r.numero).map(|t| limpar(t)).unwrap_or_else(|| r.titulo.clone());
            let (veredito, mut detalhe, dispositivo) = match md.v7.get(&r.numero) {
                Some((disp, ver)) => (categoria(ver), ver.clone(), Some(disp.clone())),
                None => match r.tipo.as_str() {
                    "metodo" => ("Sem texto oficial: método nosso", "Regra de método da Ledvia: não há lei a conferir; vale o costume do escritório.".to_string(), None),
                    "contabil" => ("Sem norma: prática contábil", "Prática contábil sem norma escrita a conferir.".to_string(), None),
                    _ => ("Não aberto", "O texto oficial não foi aberto nesta conferência.".to_string(), None),
                },
            };
            if let Some(c) = md.v8.get(&r.numero) {
                detalhe.push_str(&format!(" Corrigido em 30/12/2026: {}", c.join(" ")));
            }
            let oficiais: Vec<&Fonte> = r.fontes.iter().filter(|f| f.tipo == "oficial").collect();
            let base_legal = match (&dispositivo, oficiais.is_empty()) {
                (Some(d), _) => d.clone(),
                (None, false) => oficiais.iter().map(|f| f.nome.as_str()).collect::<Vec<_>>().join("; "),
                (None, true) if !r.fontes.is_empty() => format!("Só fonte secundária: {}", r.fontes.iter().take(2).map(|f| f.nome.as_str()).collect::<Vec<_>>().join("; ")),
                _ => "Sem norma: método ou prática".to_string(),
            };
            let l = completa.to_lowercase();
            let aberta = matches!(veredito, "Interpretação" | "Não aberto" | "Igual, com ponto de interpretação" | "Diferente por escolha (conservador)")
                || ["confirmar", "pergunta", "a decidir", "conferir"].iter().any(|p| l.contains(p));
            Regra {
                numero: r.numero,
                tema: tema(r.numero),
                assunto: r.titulo,
                hoje: resumo(&completa),
                completa,
                exemplo: exemplo(r.numero).unwrap_or_else(|| {
                    if r.tipo == "metodo" { "Sem conta em R$: regra de método.".into() } else { "Sem exemplo em R$ nesta versão: veja a regra completa.".into() }
                }),
                base_legal,
                link: oficiais.first().map(|f| f.url.clone()),
                veredito,
                veredito_detalhe: detalhe,
                aberta,
                onde: r.onde.join(", "),
            }
        })
        .collect();
    let pos = |t: &str| TEMAS.iter().position(|x| *x == t).unwrap_or(TEMAS.len());
    v.sort_by_key(|r| (pos(r.tema), !r.aberta, r.numero));
    v
}

// ---------------------------------------------------------------- exemplos pelo motor

fn r(c: i64) -> String {
    brl(c as f64 / 100.0)
}

/// DAS do mês pela tabela da competência: (DAS em centavos, alíquota).
fn das(anexo: &str, rbt12_reais: i64, competencia: &str, venda_reais: i64) -> (i64, Aliquota) {
    let a = Aliquota::na_competencia(anexo, Fracao::inteira(rbt12_reais * 100), competencia).expect("RBT12 dentro do limite");
    (a.sobre(venda_reais * 100), a)
}

fn ef(a: &Aliquota) -> String {
    motor::simples::pct(a.valor(), 2)
}

fn data(d: chrono::NaiveDate) -> String {
    d.format("%d/%m/%Y").to_string()
}

fn linha(mes: &str, reais: i64) -> Linha {
    Linha { mes: mes.into(), tipo: "receita".into(), grupo: "receita_bruta".into(), categoria: "Vendas".into(), centavos: reais * 100 }
}

fn presumido(competencia: &str, meses: &[(&str, i64)]) -> Option<motor::presumido::Estimativa> {
    let linhas: Vec<Linha> = meses.iter().map(|(m, v)| linha(m, *v)).collect();
    let partes = [Parte { atividade: "servicos".into(), parte_pontos: 10_000 }];
    let primeiro = format!("{}-01", &competencia[..4]);
    motor::presumido::calcular(&motor::presumido::Insumos {
        competencia,
        regime: Some("lucro_presumido"),
        atividades: &partes,
        linhas: &linhas,
        primeiro_mes: Some(&primeiro),
        hoje: "2028-01-05",
        parametros: Default::default(),
        iss_pontos: None,
    })
    .ok()
}

fn mei_servicos(competencia: &str, meses: &[(&str, i64)]) -> Option<motor::mei::Estimativa> {
    let linhas: Vec<Linha> = meses.iter().map(|(m, v)| linha(m, *v)).collect();
    motor::mei::calcular(&motor::mei::Insumos { competencia, atividade: "servicos", abertura: None, linhas: &linhas }).ok()
}

/// Vencimento de uma guia pelo calendário do motor, no mês `mes` (AAAA-MM).
fn vencimento(mes: &str, regime: &str, folha: bool, parcelamento: bool, chave: &str) -> Option<String> {
    let p = motor::obrigacoes::Perfil { regime: Some(regime), tem_folha: folha, tem_parcelamento: parcelamento };
    let c = motor::obrigacoes::do_mes(mes, &p)?;
    let o = c.obrigacoes.into_iter().find(|o| o.chave == chave)?;
    let legal = if o.data_legal != o.vencimento { format!(" (data da lei: {})", data(o.data_legal)) } else { String::new() };
    Some(format!("{} da competência {}: vence em {}{legal}.", o.nome, o.competencia, data(o.vencimento)))
}

/// O exemplo da regra, calculado pelo motor. `None`: sem conta em R$ que ajude.
pub fn exemplo(n: u32) -> Option<String> {
    use motor::calendario::{pascoa, prazo_dia_util};
    Some(match n {
        16 => {
            let p = pascoa(2027);
            let sexta = p - chrono::Duration::days(2);
            let carnaval = p - chrono::Duration::days(47);
            format!(
                "Sexta-feira Santa {} não conta como dia útil; terça de Carnaval {} conta. O 5º dia útil de fevereiro de 2027 é {}.",
                data(sexta),
                data(carnaval),
                data(prazo_dia_util("2027-01", 5)?)
            )
        }
        17 => format!("Fechamento de novembro de 2026: fontes em dia até {} (1º dia útil) e fechamento revisado até {} (5º dia útil).", data(prazo_dia_util("2026-11", 1)?), data(prazo_dia_util("2026-11", 5)?)),
        19 => {
            let (iii, a) = das("III", 360_000, "2026-11", 30_000);
            let (v, b) = das("V", 360_000, "2026-11", 30_000);
            format!(
                "RBT12 de R$ 360.000,00 e venda de R$ 30.000,00 em 11/2026. Anexo III (fator R de 28% ou mais): faixa {}, efetiva {}, DAS {}. Anexo V (fator abaixo de 28%): efetiva {}, DAS {}.",
                a.faixa,
                ef(&a),
                r(iii),
                ef(&b),
                r(v)
            )
        }
        20 => {
            let (iii, _) = das("III", 360_000, "2026-11", 30_000);
            let (v, _) = das("V", 360_000, "2026-11", 30_000);
            // folha de R$ 72.000,00 em 12 meses (20%): falta chegar a 28% do RBT12, arredondado para cima
            let falta_ano = (28 * 36_000_000_i64 - 100 * 7_200_000 + 99) / 100;
            let falta_mes = (falta_ano + 11) / 12;
            let inss = (falta_mes as f64 * motor::oportunidades::INSS_PRO_LABORE).round() as i64;
            format!(
                "RBT12 de R$ 360.000,00, folha de R$ 72.000,00 em 12 meses (fator 20%), venda de R$ 30.000,00: falta {} de pró-labore por mês. O DAS cai de {} para {} ({} a menos); o INSS de 11% custa {}; sobram {} por mês, antes do imposto de renda do sócio.",
                r(falta_mes),
                r(v),
                r(iii),
                r(v - iii),
                r(inss),
                r(v - iii - inss)
            )
        }
        22 => {
            let (d, a) = das("I", 600_000, "2027-03", 50_000);
            let fatia = motor::reforma::fatia_cbs_ibs_no_ano("I", a.faixa, 2027)?;
            format!(
                "Anexo I, RBT12 de R$ 600.000,00, venda de R$ 50.000,00 em 03/2027: DAS de {}; a fatia de CBS + IBS dentro dele é {} do DAS, {}.",
                r(d),
                motor::simples::pct(fatia, 2),
                r((d as f64 * fatia).round() as i64)
            )
        }
        32 => {
            let (d, a) = das("III", 3_000_000, "2026-11", 250_000);
            let iss = a.tributo_sobre("III", motor::simples::ISS, 25_000_000)?;
            format!("Anexo III, RBT12 de R$ 3.000.000,00 (faixa {}), venda de R$ 250.000,00: DAS de {}, com ISS de {} (teto de 5% da receita); a sobra vai, em proporção, para os outros tributos.", a.faixa, r(d), r(iss))
        }
        40 => {
            let e = presumido("2026-06", &[("2026-04", 100_000), ("2026-05", 100_000), ("2026-06", 100_000)])?;
            format!("Serviços com R$ 300.000,00 no 2º trimestre de 2026: IRPJ (com adicional) de {} e CSLL de {}.", r(e.irpj.total_centavos), r(e.csll.total_centavos))
        }
        41 => {
            let e = presumido("2026-06", &[("2026-04", 500_000), ("2026-05", 500_000), ("2026-06", 500_000)])?;
            format!("Serviços com R$ 1.500.000,00 no 2º trimestre de 2026 (R$ 250.000,00 acima de R$ 1,25 milhão): IRPJ de {} e CSLL de {}.", r(e.irpj.total_centavos), r(e.csll.total_centavos))
        }
        42 => {
            let a = presumido("2026-11", &[("2026-10", 100_000), ("2026-11", 100_000)])?;
            let b = presumido("2027-03", &[("2027-01", 100_000), ("2027-02", 100_000), ("2027-03", 100_000)])?;
            let pis = a.meses.iter().find(|m| m.competencia == "2026-11")?.centavos?;
            let cbs = b.meses.iter().find(|m| m.competencia == "2027-03")?;
            format!("Receita de R$ 100.000,00 no mês, sem compras com crédito: PIS/Cofins de {} em 11/2026; {} de {} em 03/2027.", r(pis), cbs.tributo, r(cbs.centavos?))
        }
        44 => {
            let (cheio, _) = das("I", 1_000_000, "2026-11", 50_000);
            let (menos, _) = das("I", 1_000_000, "2026-11", 45_000);
            format!("Venda de R$ 50.000,00 e devolução de R$ 5.000,00 lançada em Vendas, Anexo I, RBT12 de R$ 1.000.000,00: hoje o DAS é {}; se abatesse, seria {}.", r(cheio), r(menos))
        }
        60 => {
            let a = motor::mei::atividade("servicos")?;
            let (inss, icms, iss) = motor::mei::das(a, 2026);
            let antes = inss + icms + iss;
            format!("MEI de serviços: DAS-MEI de {} em 2026; de 01/2027 em diante soma a CBS + IBS de {}: {} (com o salário mínimo de 2026).", r(antes), r(motor::mei::cbs_ibs("2027-01")), r(antes + motor::mei::cbs_ibs("2027-01")))
        }
        61 => {
            let meses: Vec<(String, i64)> = (1..=12).map(|m| (format!("2026-{m:02}"), 7_500)).collect();
            let m: Vec<(&str, i64)> = meses.iter().map(|(a, b)| (a.as_str(), *b)).collect();
            let e = mei_servicos("2026-12", &m)?;
            format!(
                "MEI de serviços com {} no ano (limite {}): passou {}, até 20%; DAS estimado sobre o excesso: {}.",
                r(e.receita_ano_centavos),
                r(e.limite_centavos),
                r(e.excesso_centavos),
                e.das_excesso_centavos.map(r).unwrap_or_else(|| "—".into())
            )
        }
        62 => {
            let meses: Vec<(String, i64)> = (1..=12).map(|m| (format!("2026-{m:02}"), 5_000)).collect();
            let m: Vec<(&str, i64)> = meses.iter().map(|(a, b)| (a.as_str(), *b)).collect();
            let e = mei_servicos("2026-12", &m)?;
            format!("DASN-SIMEI de {}: prazo {}; entregue até um mês depois, multa de {} (2% do DAS-MEI do ano de {}, mínimo R$ 50,00).", e.dasn.ano, chrono::NaiveDate::parse_from_str(&e.dasn.prazo, "%Y-%m-%d").map(data).unwrap_or(e.dasn.prazo.clone()), r(e.dasn.multa_um_mes_centavos), r(e.dasn.das_do_ano_centavos))
        }
        63 => vencimento("2027-02", "simples_nacional", false, false, "das")?,
        64 => {
            let (sm, _) = motor::mei::salario_minimo(2026);
            format!("{} FGTS do MEI com empregado: 8% de um salário mínimo de 2026, {} por mês.", vencimento("2027-02", "mei", true, false, "das_mei")?, r((sm * 8 + 50) / 100))
        }
        65 => vencimento("2027-02", "simples_nacional", true, false, "dctfweb")?,
        66 => vencimento("2027-02", "simples_nacional", true, false, "fgts")?,
        67 => vencimento("2027-03", "simples_nacional", false, false, "defis")?,
        68 => vencimento("2027-04", "lucro_presumido", false, false, "pis_cofins")?,
        69 => vencimento("2027-04", "lucro_presumido", false, false, "irpj_csll")?,
        70 => vencimento("2027-04", "simples_nacional", false, true, "parcelamento")?,
        72..=74 => folha(n)?,
        _ => return None,
    })
}

/// Exemplo da folha importada (L7): um resumo fictício de 11/2026 passado pelo motor.
fn folha(n: u32) -> Option<String> {
    use motor::resumo_folha::{Campo, Leitura, brl_c, conferir, titulos};
    let mut l = Leitura::default();
    for (c, v) in [(Campo::Proventos, 550_000), (Campo::InssEmpregado, 47_500), (Campo::Irrf, 4_520), (Campo::Descontos, 82_020), (Campo::Liquido, 467_980), (Campo::InssEmpresa, 110_000), (Campo::Fgts, 44_000), (Campo::ProvisaoFerias, 45_833)] {
        l.totais.insert(c, v);
    }
    let t = conferir(&l).1?;
    let ts = titulos("2026-11", &t).ok()?;
    let valor = |chave: &str| ts.iter().find(|x| x.chave == chave).map(|x| x.centavos).unwrap_or(0);
    let venc = |chave: &str| ts.iter().find(|x| x.chave == chave).and_then(|x| x.vencimento.as_deref()).and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).map(data).unwrap_or_default();
    Some(match n {
        72 => format!(
            "Folha de 11/2026 com proventos de {}: líquido {} + INSS descontado {} + IRRF {} + outros descontos {} a débito de Salários e ordenados; INSS da empresa {} e FGTS {} como encargos.",
            brl_c(t.proventos),
            brl_c(valor("liquido")),
            brl_c(valor("inss_retido")),
            brl_c(valor("irrf_retido")),
            brl_c(valor("outros_descontos")),
            brl_c(valor("inss_empresa")),
            brl_c(valor("fgts"))
        ),
        73 => format!("Folha de 11/2026: salário em {}, DCTFWeb (INSS e IRRF) em {}, FGTS em {}.", venc("liquido"), venc("inss_empresa"), venc("fgts")),
        _ => format!(
            "Folha de 11/2026: proventos {} + INSS da empresa {} + FGTS {} = {} na folha do fator R; a provisão de férias de {} fica fora.",
            brl_c(t.proventos),
            brl_c(t.inss_empresa),
            brl_c(t.fgts),
            brl_c(t.folha_fator_r),
            brl_c(t.provisao_ferias.unwrap_or(0))
        ),
    })
}

// ---------------------------------------------------------------- perguntas de topo

fn reais(c: i64) -> Option<f64> {
    Some(c as f64 / 100.0)
}

/// As perguntas que mais mudam o R$, com o efeito de cada leitura calculado pelo motor.
pub fn perguntas() -> Vec<Pergunta> {
    let mut v = Vec::new();
    let mut p = |regra: u32, pergunta: &str, caso: String, hoje: &str, vh: Option<f64>, outra: &str, vo: Option<f64>, medida: &str| {
        v.push(Pergunta {
            id: format!("P{}", v.len() + 1),
            regra,
            pergunta: pergunta.into(),
            caso,
            leitura_hoje: hoje.into(),
            valor_hoje: vh,
            leitura_outra: outra.into(),
            valor_outra: vo,
            medida: medida.into(),
        });
    };

    // 1. devolução lançada na conta de Vendas
    let (cheio, _) = das("I", 1_000_000, "2026-11", 50_000);
    let (menos, _) = das("I", 1_000_000, "2026-11", 45_000);
    p(
        44,
        "Devolução lançada direto na conta de Vendas (e não numa conta de dedução) deve abater a base do DAS?",
        "Venda de R$ 50.000,00 e devolução de R$ 5.000,00 lançada em Vendas; Anexo I, RBT12 de R$ 1.000.000,00, 11/2026.".into(),
        "Não abate: só a devolução em conta de dedução reduz a base.",
        reais(cheio),
        "Abate: a base do DAS fica em R$ 45.000,00.",
        reais(menos),
        "DAS do mês",
    );

    // 2. devolução em 2027 de venda de 2026
    let (mar, a) = das("I", 1_000_000, "2027-03", 5_000);
    let (out, _) = das("I", 1_000_000, "2026-10", 5_000);
    p(
        19,
        "Devolução feita em 2027 de venda de 2026: abate no mês da devolução ou retifica o PGDAS-D do mês da venda?",
        format!("Devolução de R$ 5.000,00 em 03/2027 de venda de 10/2026; Anexo I, RBT12 de R$ 1.000.000,00 (efetiva {}).", ef(&a)),
        "Abate no mês da devolução (o DAS de março cai) e mostra \"Olhe aqui\".",
        reais(-mar),
        "Retifica 10/2026: o DAS de março não muda e o crédito sai da retificação.",
        reais(-out),
        "Quanto o DAS diminui (março ou outubro)",
    );

    // 3. fator R cortado em duas casas
    let (v5, _) = das("V", 360_000, "2026-11", 30_000);
    let (v3, _) = das("III", 360_000, "2026-11", 30_000);
    p(
        19,
        "Fator R de 27,99%: cortar em duas casas (27,99%, Anexo V) ou arredondar (28%, Anexo III)?",
        "Folha de R$ 100.764,00 em 12 meses, RBT12 de R$ 360.000,00 (fator 27,99%), venda de R$ 30.000,00 em 11/2026.".into(),
        "Corta sem arredondar: abaixo de 28%, Anexo V.",
        reais(v5),
        "Arredonda para 28%: Anexo III.",
        reais(v3),
        "DAS do mês",
    );

    // 4. mês da abertura no 1º ano
    let rbt_inteiro = (2_000 + 20_000 * 3) / 4 * 12;
    let rbt_sem = 20_000 * 12;
    let (d1, a1) = das("III", rbt_inteiro, "2026-11", 20_000);
    let (d2, a2) = das("III", rbt_sem, "2026-11", 20_000);
    p(
        19,
        "No 1º ano, o mês da abertura conta como mês inteiro na média do RBT12, mesmo aberta no fim do mês?",
        format!(
            "Aberta em 25/07/2026, receita de R$ 2.000,00 em julho e R$ 20.000,00 em agosto, setembro e outubro; DAS de 11/2026 com venda de R$ 20.000,00, Anexo III. RBT12 {} (efetiva {}) ou {} (efetiva {}).",
            brl(rbt_inteiro as f64),
            ef(&a1),
            brl(rbt_sem as f64),
            ef(&a2)
        ),
        "Conta julho inteiro: média de 4 meses × 12.",
        reais(d1),
        "Deixa julho de fora: média de 3 meses × 12.",
        reais(d2),
        "DAS do mês",
    );

    // 5. teto do INSS no pró-labore extra
    let extra = 1_500_000_i64;
    let teto = 815_741_i64; // teto de 2025, de memória: não lido no texto oficial (V7)
    let inss = |c: i64| (c as f64 * motor::oportunidades::INSS_PRO_LABORE).round() as i64;
    p(
        20,
        "Na oportunidade de fator R, o INSS de 11% do pró-labore extra respeita o teto do salário de contribuição?",
        "Pró-labore extra de R$ 15.000,00 por mês; teto de R$ 8.157,41 (2025, de memória, não lido no texto oficial).".into(),
        "Sem teto (conservador): a economia aparece menor.",
        reais(inss(extra)),
        "Com o teto, como manda a lei.",
        reais(inss(extra.min(teto))),
        "INSS do pró-labore por mês",
    );

    // 6. fim do PIS/Cofins e início da CBS no Presumido
    if let Some(e) = presumido("2027-03", &[("2027-01", 100_000), ("2027-02", 100_000), ("2027-03", 100_000)]) {
        let pis: i64 = e.meses.iter().filter(|m| m.competencia.as_str() < "2027-03").filter_map(|m| m.centavos).sum();
        let cbs = e.meses.iter().find(|m| m.competencia == "2027-03").and_then(|m| m.centavos).unwrap_or(0);
        p(
            42,
            "Lucro Presumido: PIS/Cofins vai até fevereiro de 2027 e a CBS começa em março (acordo no STF), ou a CBS começa em janeiro (LC 214)?",
            "Serviços, receita de R$ 100.000,00 por mês, sem compras com crédito; soma de janeiro e fevereiro de 2027.".into(),
            "PIS/Cofins de 3,65% em janeiro e fevereiro; CBS desde março.",
            reais(pis),
            "CBS de 10,4% já em janeiro e fevereiro.",
            reais(2 * cbs),
            "Imposto de janeiro + fevereiro",
        );
    }

    // 7. CBS e IBS do DAS-MEI
    let jan_fev = motor::mei::cbs_ibs("2027-01") + motor::mei::cbs_ibs("2027-02");
    p(
        60,
        "DAS-MEI: os R$ 1,00 de CBS + IBS entram desde janeiro de 2027 ou só em março, junto com as outras empresas?",
        "Qualquer MEI, soma de janeiro e fevereiro de 2027.".into(),
        "Desde janeiro de 2027.",
        reais(jan_fev),
        "Só a partir de março de 2027.",
        Some(0.0),
        "CBS + IBS de janeiro + fevereiro, por MEI",
    );

    // 8. imposto retido na nota
    p(
        2,
        "Imposto retido pelo cliente na nota (ISS, IR, PIS/Cofins/CSLL): fica em Descontos concedidos ou vira despesa de imposto?",
        "Nota de R$ 10.000,00 com R$ 500,00 retidos; o banco recebe R$ 9.500,00.".into(),
        "A diferença vai para Descontos concedidos.",
        Some(500.0),
        "Vai para uma conta de imposto retido (despesa ou a compensar).",
        Some(500.0),
        "Não muda o resultado; muda a linha da DRE (R$ 500,00 em cada leitura)",
    );

    // 9. Carnaval como dia útil
    let fev = motor::calendario::prazo_dia_util("2027-01", 5).map(data).unwrap_or_default();
    p(
        16,
        "Carnaval conta como dia útil nos prazos do fechamento? E a Sexta-feira Santa, que não é feriado em lei federal?",
        format!("Prazo do fechamento revisado de janeiro de 2027: 5º dia útil de fevereiro ({fev} contando o Carnaval como dia útil)."),
        "Carnaval é dia útil; Sexta-feira Santa não é.",
        None,
        "Carnaval não é dia útil: o prazo anda 2 dias.",
        None,
        "Muda o prazo, não o valor",
    );
    v
}

// ---------------------------------------------------------------- estimativa de tempo

/// (minutos das perguntas de topo, das regras com ponto em aberto, do resto, total).
pub fn minutos(k: &Kit) -> (u32, u32, u32, u32) {
    let abertas = k.regras.iter().filter(|r| r.aberta).count() as u32;
    let resto = k.regras.len() as u32 - abertas;
    let (a, b, c) = ((k.perguntas.len() as u32 * SEG_PERGUNTA).div_ceil(60), (abertas * SEG_ABERTA).div_ceil(60), (resto * SEG_OLHAR).div_ceil(60));
    (a, b, c, a + b + c)
}

impl Kit {
    pub fn novo(gerado_em: &str) -> Kit {
        Kit { regras: regras(), perguntas: perguntas(), gerado_em: gerado_em.into() }
    }

    // ------------------------------------------------------------ planilha

    /// A planilha. `respostas` vem preenchida (para gerar de novo sem perder o que o contador já marcou).
    pub fn xlsx(&self, respostas: &[Resposta]) -> Result<Vec<u8>, XlsxError> {
        let resp = |aba: &str, id: &str| respostas.iter().find(|x| x.aba == aba && x.id == id);
        let mut wb = Workbook::new();
        wb.set_properties(&DocProperties::new().set_title("Kit do contador · regras da Ledvia").set_author("Ledvia").set_comment(format!("Gerado em {}", self.gerado_em)));

        let borda = Format::new().set_border(FormatBorder::Thin).set_border_color(Color::RGB(0xE7E4DE));
        let base = borda.clone().set_text_wrap().set_align(FormatAlign::Top).set_font_size(10);
        let cab = Format::new().set_bold().set_font_color(Color::RGB(0x0C0A08)).set_background_color(Color::RGB(0xB8F26A)).set_text_wrap().set_align(FormatAlign::Top).set_border(FormatBorder::Thin);
        let cab_contador = cab.clone().set_background_color(Color::RGB(0xFDF3DC));
        let editavel = base.clone().set_unlocked().set_background_color(Color::RGB(0xFFFBEA));
        let moeda = base.clone().set_num_format("R$ #,##0.00;[Red]-R$ #,##0.00");
        let tema_f = Format::new().set_bold().set_font_size(12).set_background_color(Color::RGB(0xF4F2EE)).set_border(FormatBorder::Thin);
        let titulo = Format::new().set_bold().set_font_size(16);
        let sub = Format::new().set_font_color(Color::RGB(0x47423B)).set_text_wrap().set_align(FormatAlign::Top);
        let forte = Format::new().set_bold().set_text_wrap().set_align(FormatAlign::Top);
        let link_f = base.clone().set_font_color(Color::RGB(0x2F6A12)).set_underline(rust_xlsxwriter::FormatUnderline::Single);
        let aberta_f = base.clone().set_bold().set_font_color(Color::RGB(0x8A5A00));
        let lista = DataValidation::new()
            .allow_list_strings(&RESPOSTAS)?
            .set_input_title("Confere?")?
            .set_input_message("OK: o escritório faz igual. Diferente: escreva ao lado como faz. Não sei: a gente conversa.")?;
        let protecao = ProtectionOptions { select_locked_cells: true, select_unlocked_cells: true, format_columns: true, format_rows: true, use_autofilter: true, ..ProtectionOptions::new() };
        let (m_topo, m_abertas, m_resto, m_total) = minutos(self);

        // ---- Como usar
        let a = wb.add_worksheet().set_name(ABA_COMO_USAR)?;
        a.set_column_width(0, 4)?;
        a.set_column_width(1, 30)?;
        a.set_column_width(2, 14)?;
        a.set_column_width(3, 14)?;
        a.set_column_width(4, 14)?;
        a.set_column_width(5, 14)?;
        a.set_column_width(6, 14)?;
        a.write_string_with_format(0, 1, "Kit do contador · regras da Ledvia", &titulo)?;
        a.merge_range(1, 1, 1, 6, &format!("Gerado em {} a partir das regras que o código aplica hoje. Nenhum dado de cliente.", self.gerado_em), &sub)?;
        a.set_print_fit_to_pages(1, 1);
        let passos = [
            format!("1. Comece pela aba \"{ABA_TOPO}\": {} perguntas que mais mudam o R$, cada uma com o valor das duas leituras (cerca de {m_topo} min).", self.perguntas.len()),
            format!("2. Depois a aba \"{ABA_REGRAS}\": em cada tema, as regras com ponto em aberto vêm primeiro, em marrom (cerca de {m_abertas} min); o resto é só olhar (cerca de {m_resto} min)."),
            format!("3. Em \"{COL_CONFERE}\" escolha OK, Diferente ou Não sei. Se for Diferente, escreva em \"{COL_COMO}\" como o escritório faz."),
            "4. Só as colunas amarelas aceitam digitação; o resto está protegido (sem senha) para nada mudar sem querer.".to_string(),
            "5. Salve o arquivo e mande de volta. Cada Diferente vira um teste automático e uma correção antes de qualquer número ir a um cliente.".to_string(),
            format!("Tempo estimado: cerca de {m_total} minutos no total. Se só der para fazer a primeira aba, já ajuda muito."),
        ];
        for (i, t) in passos.iter().enumerate() {
            a.merge_range(3 + i as u32, 1, 3 + i as u32, 6, t, &sub)?;
            a.set_row_height(3 + i as u32, 32)?;
        }
        // progresso por tema, com fórmulas
        let l0 = 11;
        let mut totais = [0usize; 5];
        for (c, t) in ["Tema", "Regras", "OK", "Diferente", "Não sei", "Em branco"].iter().enumerate() {
            a.write_string_with_format(l0, 1 + c as u16, *t, &cab)?;
        }
        let ultima = 2 + self.regras.len() as u32 + TEMAS.len() as u32 + 1;
        let faixa = |col: &str| format!("'{ABA_REGRAS}'!${col}$3:${col}${ultima}");
        for (i, t) in TEMAS.iter().enumerate() {
            let l = l0 + 1 + i as u32;
            let excel = l + 1;
            let do_tema: Vec<&Regra> = self.regras.iter().filter(|r| r.tema == *t).collect();
            let conta = |m: &str| do_tema.iter().filter(|r| resp(ABA_REGRAS, &r.numero.to_string()).map(|x| x.marcou.as_str()) == Some(m)).count();
            a.write_string_with_format(l, 1, *t, &borda)?;
            a.write_formula_with_format(l, 2, Formula::new(format!("=COUNTIFS({},\"{t}\",{},\"<>\")", faixa("B"), faixa("A"))).set_result(do_tema.len().to_string()), &borda)?;
            for (k, m) in RESPOSTAS.iter().enumerate() {
                a.write_formula_with_format(l, 3 + k as u16, Formula::new(format!("=COUNTIFS({},\"{t}\",{},\"{m}\")", faixa("B"), faixa("K"))).set_result(conta(m).to_string()), &borda)?;
            }
            let branco = do_tema.len() - RESPOSTAS.iter().map(|m| conta(m)).sum::<usize>();
            for (k, v) in [do_tema.len(), conta(RESPOSTAS[0]), conta(RESPOSTAS[1]), conta(RESPOSTAS[2]), branco].into_iter().enumerate() {
                totais[k] += v;
            }
            a.write_formula_with_format(l, 6, Formula::new(format!("=C{excel}-D{excel}-E{excel}-F{excel}")).set_result(branco.to_string()), &borda)?;
        }
        let lt = l0 + 1 + TEMAS.len() as u32;
        a.write_string_with_format(lt, 1, "Total", &forte)?;
        for c in 2..=6u16 {
            let col = (b'A' + c as u8) as char;
            a.write_formula_with_format(lt, c, Formula::new(format!("=SUM({col}{}:{col}{})", l0 + 2, lt)).set_result(totais[c as usize - 2].to_string()), &forte)?;
        }
        let lv = lt + 2;
        a.write_string_with_format(lv, 1, "O que quer dizer a coluna \"Conferência no texto oficial\"", &forte)?;
        let legenda = [
            ("Igual", "o código faz o que o texto oficial diz."),
            ("Diferente, corrigido", "o texto era claro, o código fazia outra coisa e já foi corrigido (o detalhe diz o antes e o depois)."),
            ("Interpretação", "o texto não decide, ou o trecho que decide não abriu: é aqui que a opinião do escritório mais vale."),
            ("Não aberto", "o texto oficial não foi lido nesta conferência."),
            ("Sem texto oficial", "regra de método da Ledvia ou prática contábil: vale o costume do escritório."),
        ];
        for (i, (k, t)) in legenda.iter().enumerate() {
            a.write_string_with_format(lv + 1 + i as u32, 1, *k, &forte)?;
            a.merge_range(lv + 1 + i as u32, 2, lv + 1 + i as u32, 6, t, &sub)?;
            a.set_row_height(lv + 1 + i as u32, 28)?;
        }
        a.protect_with_options(&protecao);

        // ---- Comece por aqui
        let a = wb.add_worksheet().set_name(ABA_TOPO)?;
        a.set_tab_color(Color::RGB(0xB8F26A));
        let cols: [(&str, f64); 12] = [
            ("Nº", 5.0),
            ("Regra", 7.0),
            ("Pergunta", 38.0),
            ("Caso do exemplo", 36.0),
            ("Leitura A: o que a Ledvia faz hoje", 28.0),
            ("Efeito A (R$)", 14.0),
            ("Leitura B: a outra leitura", 28.0),
            ("Efeito B (R$)", 14.0),
            ("Diferença B − A (R$)", 14.0),
            ("O que o valor mede", 22.0),
            (COL_CONFERE, 12.0),
            (COL_COMO, 40.0),
        ];
        a.merge_range(0, 0, 0, 11, &format!("Comece por aqui: as {} perguntas que mais mudam o R$ · OK = o escritório concorda com a Leitura A · gerado em {}", self.perguntas.len(), self.gerado_em), &forte)?;
        for (c, (t, w)) in cols.iter().enumerate() {
            a.set_column_width(c as u16, *w)?;
            a.write_string_with_format(1, c as u16, *t, if c >= 10 { &cab_contador } else { &cab })?;
        }
        for (i, p) in self.perguntas.iter().enumerate() {
            let l = 2 + i as u32;
            let excel = l + 1;
            a.write_string_with_format(l, 0, &p.id, &base)?;
            a.write_number_with_format(l, 1, p.regra, &base)?;
            a.write_string_with_format(l, 2, &p.pergunta, &base)?;
            a.write_string_with_format(l, 3, &p.caso, &base)?;
            a.write_string_with_format(l, 4, &p.leitura_hoje, &base)?;
            match p.valor_hoje {
                Some(v) => a.write_number_with_format(l, 5, v, &moeda)?,
                None => a.write_string_with_format(l, 5, "—", &base)?,
            };
            a.write_string_with_format(l, 6, &p.leitura_outra, &base)?;
            match p.valor_outra {
                Some(v) => a.write_number_with_format(l, 7, v, &moeda)?,
                None => a.write_string_with_format(l, 7, "—", &base)?,
            };
            match (p.valor_hoje, p.valor_outra) {
                (Some(x), Some(y)) => a.write_formula_with_format(l, 8, Formula::new(format!("=H{excel}-F{excel}")).set_result(format!("{}", ((y - x) * 100.0).round() / 100.0)), &moeda)?,
                _ => a.write_string_with_format(l, 8, "—", &base)?,
            };
            a.write_string_with_format(l, 9, &p.medida, &base)?;
            let r = resp(ABA_TOPO, &p.id);
            a.write_string_with_format(l, 10, r.map(|x| x.marcou.as_str()).unwrap_or(""), &editavel)?;
            a.write_string_with_format(l, 11, r.map(|x| x.texto.as_str()).unwrap_or(""), &editavel)?;
            a.set_row_height(l, 96)?;
        }
        let fim = 1 + self.perguntas.len() as u32;
        a.add_data_validation(2, 10, fim, 10, &lista)?;
        a.set_freeze_panes(2, 3)?;
        a.set_landscape();
        a.set_print_fit_to_pages(1, 0);
        a.protect_with_options(&protecao);

        // ---- Regras
        let a = wb.add_worksheet().set_name(ABA_REGRAS)?;
        let cols: [(&str, f64); 14] = [
            ("Nº", 5.0),
            ("Tema", 11.0),
            ("Assunto", 26.0),
            ("O que a Ledvia faz hoje", 50.0),
            ("Exemplo (calculado pelo motor)", 42.0),
            ("Base legal", 32.0),
            ("Link oficial", 14.0),
            ("Conferência no texto oficial", 18.0),
            ("Detalhe da conferência", 48.0),
            ("Ponto em aberto?", 10.0),
            (COL_CONFERE, 12.0),
            (COL_COMO, 40.0),
            ("Regra completa (do documento)", 70.0),
            ("Onde no código", 24.0),
        ];
        a.merge_range(0, 0, 0, 13, &format!("Regras que o código aplica hoje: {} regras, por tema; em cada tema, as que têm ponto em aberto primeiro · gerado em {}", self.regras.len(), self.gerado_em), &forte)?;
        for (c, (t, w)) in cols.iter().enumerate() {
            a.set_column_width(c as u16, *w)?;
            a.write_string_with_format(1, c as u16, *t, if matches!(c, 10 | 11) { &cab_contador } else { &cab })?;
        }
        let mut l = 2u32;
        let mut atual = "";
        for reg in &self.regras {
            if reg.tema != atual {
                atual = reg.tema;
                let n = self.regras.iter().filter(|x| x.tema == atual).count();
                let ab = self.regras.iter().filter(|x| x.tema == atual && x.aberta).count();
                a.merge_range(l, 0, l, 13, &format!("{atual} · {n} regras, {ab} com ponto em aberto"), &tema_f)?;
                l += 1;
            }
            a.write_number_with_format(l, 0, reg.numero, &base)?;
            a.write_string_with_format(l, 1, reg.tema, &base)?;
            a.write_string_with_format(l, 2, &reg.assunto, if reg.aberta { &aberta_f } else { &base })?;
            a.write_string_with_format(l, 3, &reg.hoje, &base)?;
            a.write_string_with_format(l, 4, &reg.exemplo, &base)?;
            a.write_string_with_format(l, 5, &reg.base_legal, &base)?;
            match &reg.link {
                Some(u) => a.write_url_with_format(l, 6, Url::new(u).set_text("abrir texto"), &link_f)?,
                None => a.write_string_with_format(l, 6, "—", &base)?,
            };
            a.write_string_with_format(l, 7, reg.veredito, &base)?;
            a.write_string_with_format(l, 8, &reg.veredito_detalhe, &base)?;
            a.write_string_with_format(l, 9, if reg.aberta { "Sim" } else { "" }, &base)?;
            let r = resp(ABA_REGRAS, &reg.numero.to_string());
            a.write_string_with_format(l, 10, r.map(|x| x.marcou.as_str()).unwrap_or(""), &editavel)?;
            a.write_string_with_format(l, 11, r.map(|x| x.texto.as_str()).unwrap_or(""), &editavel)?;
            a.write_string_with_format(l, 12, &reg.completa, &base)?;
            a.write_string_with_format(l, 13, &reg.onde, &base)?;
            a.add_data_validation(l, 10, l, 10, &lista)?;
            let maior = [reg.hoje.chars().count() / 48, reg.exemplo.chars().count() / 40, reg.base_legal.chars().count() / 30].into_iter().max().unwrap_or(1);
            a.set_row_height(l, (15.0 * (maior as f64 + 1.0)).clamp(30.0, 160.0))?;
            l += 1;
        }
        a.autofilter(1, 0, l - 1, 13)?;
        a.set_freeze_panes(2, 3)?;
        a.set_landscape();
        a.set_print_fit_to_pages(1, 0);
        a.protect_with_options(&protecao);

        wb.save_to_buffer()
    }

    // ------------------------------------------------------------ PDF

    /// O PDF de uma ou duas páginas que vai junto da planilha.
    pub fn pdf(&self) -> Vec<u8> {
        use crate::relatorio::guia::*;
        let mut d = Doc::novo();
        let util = LARG - 2.0 * MARGEM;
        let (m_topo, m_abertas, m_resto, m_total) = minutos(self);
        let abertas = self.regras.iter().filter(|r| r.aberta).count();
        d.y = TOPO - 6.0;
        let y = d.y;
        d.escrever(MARGEM, y, 10.0, false, TEXTO_2, &format!("Gerado em {}", self.gerado_em));
        d.y -= 34.0;
        let y = d.y;
        d.caixa(MARGEM, y - 4.0, 4.0, 26.0, LIMA);
        d.escrever(MARGEM + 12.0, y, 22.0, true, TEXTO, "Kit do contador");
        d.y -= 6.0;
        d.paragrafo(MARGEM, util, 12.0, false, TEXTO_2, "Um pedido de revisão das regras de cálculo, antes de qualquer número ir a um cliente.");

        d.titulo("O que é a Ledvia");
        d.paragrafo(MARGEM, util, 10.5, false, TEXTO, "Um software para escritórios de contabilidade que prepara o fechamento do mês: lê o ERP, o extrato e as notas, monta a DRE, a conciliação e as estimativas de impostos.");
        d.paragrafo(MARGEM, util, 10.5, false, TEXTO, "Todas as contas são feitas por código; a IA só escreve o texto. A equipe do escritório revisa e aprova cada mês.");
        d.paragrafo(MARGEM, util, 10.5, false, TEXTO, "Mês não aprovado pelo contador sai marcado como prévia, em toda tela e em todo arquivo.");

        d.titulo("Por que pedimos isto");
        d.paragrafo(MARGEM, util, 10.5, false, TEXTO, &format!("O código aplica hoje {} regras, escritas a partir de um escritório típico e conferidas, quando havia, no texto oficial. Algumas a lei não decide; outras são costume de cada escritório. Queremos que as contas sigam o jeito do seu escritório, e só o contador pode dizer qual é.", self.regras.len()));

        d.titulo("Quanto tempo leva");
        d.paragrafo(MARGEM, util, 10.5, false, TEXTO, &format!("Cerca de {m_total} minutos, em três partes (estimativa pelo número de regras):"));
        for (t, m) in [
            (format!("{} perguntas de topo, na aba \"{ABA_TOPO}\": as que mais mudam o R$, cada uma com o valor das duas leituras.", self.perguntas.len()), m_topo),
            (format!("{abertas} regras com ponto em aberto, que vêm primeiro em cada tema da aba \"{ABA_REGRAS}\"."), m_abertas),
            (format!("{} regras para só olhar e marcar OK.", self.regras.len() - abertas), m_resto),
        ] {
            d.caber(20.0);
            d.y -= 4.0;
            let y = d.y - 10.5 * 1.45;
            d.direita(LARG - MARGEM, y, 10.5, true, TEXTO, &format!("~{m} min"));
            d.paragrafo(MARGEM + 12.0, util - 80.0, 10.5, false, TEXTO, &format!("• {t}"));
        }
        d.paragrafo(MARGEM, util, 10.0, false, TEXTO_2, "Se só der tempo para a primeira aba, ela já resolve o que mais pesa no valor das guias.");

        d.titulo("Como preencher e devolver");
        for t in [
            format!("Em cada linha, escolha em \"{COL_CONFERE}\": OK, Diferente ou Não sei."),
            format!("Se for Diferente, escreva em \"{COL_COMO}\" como o escritório faz, do seu jeito; um exemplo ajuda."),
            "Salve a planilha com o mesmo nome e mande de volta para quem enviou.".to_string(),
            "Só as colunas amarelas aceitam digitação; o resto está protegido, sem senha.".to_string(),
        ] {
            d.paragrafo(MARGEM + 12.0, util - 12.0, 10.5, false, TEXTO, &format!("• {t}"));
        }

        d.titulo("O que acontece depois");
        d.paragrafo(MARGEM, util, 10.5, false, TEXTO, "Cada Diferente vira um teste automático com o exemplo do escritório e só então o código muda. Cada Não sei vira uma conversa curta.");
        d.y -= 6.0;
        let linhas = quebrar(&d.fontes[1], "Nada vai a cliente antes desta revisão. Até lá, todo número sai como prévia.", 11.0, util - 24.0);
        let h = 18.0 + linhas.len() as f32 * 15.0;
        d.caber(h + 4.0);
        let topo = d.y;
        d.caixa(MARGEM, topo - h, util, h, ATENCAO_FUNDO);
        for (i, l) in linhas.iter().enumerate() {
            d.escrever(MARGEM + 12.0, topo - 20.0 - i as f32 * 15.0, 11.0, true, ATENCAO, l);
        }
        d.y = topo - h;
        d.paragrafo(MARGEM, util, 8.5, false, TEXTO_2, "Os exemplos em R$ da planilha são calculados pelo próprio código da Ledvia, com valores fictícios. Nenhum dado de cliente está no kit.");
        d.terminar("Kit do contador · Ledvia", "Ledvia", false)
    }
}

// ---------------------------------------------------------------- leitura de volta

/// Lê a planilha devolvida: todas as respostas marcadas ou escritas, das duas abas.
pub fn ler_respostas(bytes: &[u8]) -> Result<Vec<Resposta>, String> {
    use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
    motor::planilha::conferir_tamanho(bytes)?;
    let mut wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes.to_vec())).map_err(|e| format!("não é uma planilha .xlsx: {e}"))?;
    let mut v = Vec::new();
    for (aba, col_assunto) in [(ABA_TOPO, "Pergunta"), (ABA_REGRAS, "Assunto")] {
        let r = wb.worksheet_range(aba).map_err(|e| format!("aba \"{aba}\" não encontrada: {e}"))?;
        let txt = |c: &Data| match c {
            Data::Empty => String::new(),
            Data::Float(f) if f.fract() == 0.0 => format!("{}", *f as i64),
            outro => outro.to_string().trim().to_string(),
        };
        let linhas: Vec<Vec<String>> = r.rows().map(|l| l.iter().map(txt).collect()).collect();
        let Some(ic) = linhas.iter().position(|l| l.iter().any(|c| c == COL_CONFERE)) else { return Err(format!("aba \"{aba}\" sem a coluna {COL_CONFERE}")) };
        let cab = &linhas[ic];
        let col = |n: &str| cab.iter().position(|c| c == n).ok_or_else(|| format!("aba \"{aba}\" sem a coluna {n}"));
        let (c_id, c_assunto, c_conf, c_como) = (col("Nº")?, col(col_assunto)?, col(COL_CONFERE)?, col(COL_COMO)?);
        for l in &linhas[ic + 1..] {
            let get = |c: usize| l.get(c).cloned().unwrap_or_default();
            let id = get(c_id);
            if id.is_empty() || get(c_assunto).is_empty() {
                continue;
            }
            let (marcou, texto) = (get(c_conf), get(c_como));
            if marcou.is_empty() && texto.is_empty() {
                continue;
            }
            v.push(Resposta { aba: aba.into(), id, assunto: get(c_assunto), marcou, texto });
        }
    }
    Ok(v)
}

/// O que precisa de ação: Diferente, Não sei ou qualquer marca com texto.
pub fn para_corrigir(respostas: &[Resposta]) -> Vec<&Resposta> {
    respostas.iter().filter(|r| r.marcou != "OK" || !r.texto.is_empty()).collect()
}

/// Relatório em texto da leitura de volta, para o terminal ou para colar no acompanhamento.
pub fn relatorio(respostas: &[Resposta]) -> String {
    let conta = |m: &str| respostas.iter().filter(|r| r.marcou == m).count();
    let mut s = format!("Respostas: {} OK, {} Diferente, {} Não sei.\n", conta("OK"), conta("Diferente"), conta("Não sei"));
    let lista = para_corrigir(respostas);
    if lista.is_empty() {
        s.push_str("Nada a corrigir.\n");
    }
    for r in lista {
        let onde = if r.aba == ABA_TOPO { r.id.clone() } else { format!("Regra {}", r.id) };
        let marca = if r.marcou.is_empty() { "(sem marca)" } else { r.marcou.as_str() };
        s.push_str(&format!("- {onde} · {marca} · {}\n  {}\n", r.assunto, if r.texto.is_empty() { "(sem texto do contador)" } else { r.texto.as_str() }));
    }
    s
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn todas_as_regras_do_documento_entram() {
        let r = regras();
        assert_eq!(r.len(), 79);
        let mut ns: Vec<u32> = r.iter().map(|x| x.numero).collect();
        ns.sort();
        assert_eq!(ns, (1..=79).collect::<Vec<_>>());
        for x in &r {
            assert!(!x.hoje.is_empty() && !x.hoje.contains("**") && !x.hoje.contains('`'), "regra {}", x.numero);
            assert!(TEMAS.contains(&x.tema));
        }
        let por = |n: u32| r.iter().find(|x| x.numero == n).unwrap();
        assert_eq!(por(19).veredito, "Diferente, corrigido");
        assert!(por(19).veredito_detalhe.contains("Corrigido em 30/12/2026"));
        assert_eq!(por(7).veredito, "Interpretação");
        assert_eq!(por(63).veredito, "Igual");
        assert_eq!(por(24).veredito, "Não aberto");
        assert_eq!(por(8).veredito, "Sem texto oficial: método nosso");
        assert!(por(19).link.as_deref().unwrap().starts_with("https://"));
        // dentro de cada tema, as abertas vêm antes
        for t in TEMAS {
            let a: Vec<bool> = r.iter().filter(|x| x.tema == t).map(|x| x.aberta).collect();
            assert!(a.windows(2).all(|w| w[0] || !w[1]), "{t}");
        }
    }

    #[test]
    fn exemplos_saem_do_motor() {
        for n in [16, 17, 19, 20, 22, 32, 40, 41, 42, 44, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 72, 73, 74] {
            let e = exemplo(n).unwrap_or_else(|| panic!("regra {n} sem exemplo"));
            assert!(!e.is_empty());
        }
        // folha importada (L7): a conta do fator R e as datas saem do motor
        assert!(exemplo(74).unwrap().contains("R$ 5.500,00 + INSS da empresa R$ 1.100,00 + FGTS R$ 440,00 = R$ 7.040,00"), "{:?}", exemplo(74));
        assert!(exemplo(73).unwrap().contains("salário em 05/12/2026"), "{:?}", exemplo(73));
        // o caso da V8 (regra 19, 6ª faixa) bate com o que o motor calcula
        let (d, _) = das("III", 360_000, "2026-11", 30_000);
        assert!(exemplo(19).unwrap().contains(&r(d)));
        let p = perguntas();
        assert!(p.len() >= 9);
        assert!(p.iter().all(|x| x.valor_hoje.is_some() == x.valor_outra.is_some()));
        // a devolução em Vendas muda o DAS
        assert!(p[0].valor_hoje.unwrap() > p[0].valor_outra.unwrap());
    }

    #[test]
    fn gera_preenche_le_de_volta() {
        let k = Kit::novo("30/12/2026 10:00");
        let preenchidas = vec![
            Resposta { aba: ABA_TOPO.into(), id: "P1".into(), assunto: String::new(), marcou: "Diferente".into(), texto: "Aqui a devolução abate sempre.".into() },
            Resposta { aba: ABA_TOPO.into(), id: "P3".into(), assunto: String::new(), marcou: "OK".into(), texto: String::new() },
            Resposta { aba: ABA_REGRAS.into(), id: "19".into(), assunto: String::new(), marcou: "Não sei".into(), texto: String::new() },
            Resposta { aba: ABA_REGRAS.into(), id: "5".into(), assunto: String::new(), marcou: "Diferente".into(), texto: "Usamos a conta Capital social a integralizar.".into() },
            Resposta { aba: ABA_REGRAS.into(), id: "63".into(), assunto: String::new(), marcou: "OK".into(), texto: String::new() },
        ];
        let x = k.xlsx(&preenchidas).unwrap();
        let lidas = ler_respostas(&x).unwrap();
        assert_eq!(lidas.len(), 5);
        let corrigir = para_corrigir(&lidas);
        let ids: Vec<(&str, &str)> = corrigir.iter().map(|r| (r.id.as_str(), r.marcou.as_str())).collect();
        assert_eq!(ids, [("P1", "Diferente"), ("19", "Não sei"), ("5", "Diferente")]);
        let rel = relatorio(&lidas);
        assert!(rel.contains("Usamos a conta Capital social a integralizar."));
        assert!(rel.contains("Aqui a devolução abate sempre."));
        assert!(rel.contains("Respostas: 2 OK, 2 Diferente, 1 Não sei."));
        assert!(lidas.iter().any(|r| r.id == "19" && r.assunto == "DAS estimado e fator R"));

        // em branco: nada lido; planilha protegida, com a lista suspensa e as fórmulas
        assert!(ler_respostas(&k.xlsx(&[]).unwrap()).unwrap().is_empty());
        let mut z = zip::ZipArchive::new(Cursor::new(x)).unwrap();
        let mut ler = |n: &str| {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut z.by_name(n).unwrap(), &mut s).unwrap();
            s
        };
        for n in 1..=3 {
            assert!(ler(&format!("xl/worksheets/sheet{n}.xml")).contains("<sheetProtection"), "aba {n}");
        }
        let regras_xml = ler("xl/worksheets/sheet3.xml");
        assert!(regras_xml.contains("<dataValidation") && regras_xml.contains("Não sei"));
        assert!(ler("xl/worksheets/sheet1.xml").contains("COUNTIFS"));
    }

    #[test]
    fn pdf_curto_e_valido() {
        let k = Kit::novo("30/12/2026 10:00");
        let p = k.pdf();
        assert!(p.starts_with(b"%PDF"));
        let (_, _, _, total) = minutos(&k);
        assert!(total <= 65, "meta: cerca de 1 hora (79 regras); estimado {total} min");
    }
}
