//! Respostas instantâneas: perguntas diretas sobre um número do mês
//! ("qual foi a receita de outubro?") são respondidas pelo motor, sem IA, em
//! milissegundos. O texto é montado aqui com os números do fechamento; a IA
//! não entra.
//!
//! A regra é conservadora: só responde quando a pergunta pede UM indicador de
//! UM mês. Pergunta de "por que", comparação, período, simulação, conselho ou
//! qualquer coisa ambígua segue para a IA, que tem as ferramentas.

use serde::{Deserialize, Serialize};

use crate::metricas::{variacao, MetricasFechamento};
use crate::simples::{brl, pct};
use crate::util::{normalizar_texto, parse_competencia, somar_meses};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Indicador {
    Receita,
    Despesa,
    Resultado,
    Margem,
    Caixa,
    ReceberVencido,
    PagarVencido,
    MaioresDespesas,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Pergunta {
    pub indicador: Indicador,
    pub competencia: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RespostaRapida {
    pub indicador: Indicador,
    pub competencia: String,
    /// Markdown pronto para mostrar.
    pub texto: String,
    /// Números derivados aqui (variação, valor absoluto do prejuízo), para o verificador.
    pub calculados: Vec<f64>,
}

const MESES: [&str; 12] = [
    "janeiro", "fevereiro", "marco", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro",
];

/// Palavras que pedem análise, comparação, período ou conselho: vão para a IA.
const PARA_A_IA: &[&str] = &[
    "por que", "porque", "pq", "expli", "compar", "e se", "simul", "proje", "previs", "prever", "deveria", "devo ", "como ",
    "analis", "sugest", "suger", "recomend", "melhor", "pior", "evolu", "tendenc", "ultimos", "trimestre", "semestre", "acumulad",
    "no ano", "do ano", "este ano", "media", " vs ", " x ", " versus ", "entre", "cada ", "por cliente", "por categoria",
    "por fornecedor", "detalh", "lista", "quem ", "motivo", "causa", "mudou", "caiu", "subiu", "aument", "diminu", "reduz",
    "cresc", "meta", "orcad", "orcamento", "previst", "imposto", "das ", "simples", "fator r", "reforma", "lancamento",
    "faltar", "falta ", "proxim", "semanas", "vai ",
];

fn indicadores(t: &str) -> Vec<Indicador> {
    let tem = |ks: &[&str]| ks.iter().any(|k| t.contains(k));
    let mut v = Vec::new();
    // vencidos primeiro: "a receber vencido" não é "receita"
    let receber = tem(&["a receber vencid", "vencido a receber", "vencidos a receber", "inadimpl", "me devem", "em atraso a receber", "recebiveis vencidos"]);
    let pagar = tem(&["a pagar vencid", "vencido a pagar", "vencidos a pagar", "contas atrasadas", "contas em atraso", "pagamentos atrasados"]);
    if receber {
        v.push(Indicador::ReceberVencido);
    }
    if pagar {
        v.push(Indicador::PagarVencido);
    }
    if tem(&["maiores despesas", "maior despesa", "maiores gastos", "maior gasto", "onde mais gast", "o que mais pesou"]) {
        v.push(Indicador::MaioresDespesas);
    } else if !pagar && tem(&["despesa", "gasto", "gastei", "gastamos", "custo total"]) {
        v.push(Indicador::Despesa);
    }
    if !receber && tem(&["receita", "faturamento", "faturei", "faturou", "faturamos", "vendas", "vendi", "vendeu", "vendemos"]) {
        v.push(Indicador::Receita);
    }
    if tem(&["margem"]) {
        v.push(Indicador::Margem);
    } else if tem(&["resultado", "lucro", "prejuizo", "lucrei", "lucrou", "lucramos"]) {
        v.push(Indicador::Resultado);
    }
    if tem(&["caixa", "saldo do mes", "entrou e saiu"]) {
        v.push(Indicador::Caixa);
    }
    v
}

/// O mês pedido: nome do mês (com ano opcional), AAAA-MM, MM/AAAA ou nada (= `padrao`).
fn competencia(t: &str, padrao: &str) -> Option<String> {
    let (ano_padrao, mes_padrao) = parse_competencia(padrao)?;
    let palavras: Vec<&str> = t.split(' ').collect();
    let ano_em = |i: usize| palavras.get(i).and_then(|p| p.parse::<i32>().ok()).filter(|a| (2000..=2100).contains(a));
    let mut achados = Vec::new();
    for (i, p) in palavras.iter().enumerate() {
        if let Some(m) = MESES.iter().position(|n| n == p) {
            let m = m as u32 + 1;
            let ano = ano_em(i + 1).or_else(|| ano_em(i + 2).filter(|_| palavras.get(i + 1) == Some(&"de")));
            let ano = ano.unwrap_or(if m <= mes_padrao { ano_padrao } else { ano_padrao - 1 });
            achados.push(format!("{ano:04}-{m:02}"));
        } else if let Ok(n) = p.parse::<u32>() {
            // 2026 10 (de 2026-10) ou 10 2026 (de 10/2026)
            let prox = palavras.get(i + 1).and_then(|q| q.parse::<u32>().ok());
            match prox {
                Some(m) if (2000..=2100).contains(&n) && (1..=12).contains(&m) => achados.push(format!("{n:04}-{m:02}")),
                Some(a) if (1..=12).contains(&n) && (2000..=2100).contains(&a) => achados.push(format!("{a:04}-{n:02}")),
                _ => {}
            }
        }
    }
    // "mês passado" é o mês padrão (o último fechado); "retrasado", o anterior a ele
    if t.contains("mes retrasado") {
        achados.push(somar_meses(padrao, -1)?);
    }
    achados.dedup();
    match achados.len() {
        0 => Some(padrao.to_string()),
        1 => achados.pop(),
        _ => None, // dois meses = comparação: IA
    }
}

/// Pergunta de "por que" sobre o resultado de um mês (resultado, lucro, receita,
/// despesa...): o mês, se o motor pode responder com `causas`. Usada quando não há
/// IA; com IA, a pergunta vai para ela, que chama a mesma decomposição.
pub fn entender_por_que(pergunta: &str, padrao: &str) -> Option<String> {
    let t = format!(" {} ", normalizar_texto(pergunta));
    let pede_causa = [" por que ", " porque ", " pq ", " o que aconteceu", " o que explica", " motivo", " causa"].iter().any(|k| t.contains(k));
    let sobre_o_mes = ["resultado", "lucro", "prejuizo", "margem", "receita", "faturamento", "vendas", "despesa", "gasto"].iter().any(|k| t.contains(k));
    let outra_coisa = ["e se", "simul", "compar", "proje", "previs", "imposto", "das ", "simples", "devo ", "deveria", "como "].iter().any(|k| t.contains(k));
    if !pede_causa || !sobre_o_mes || outra_coisa || t.split_whitespace().count() > 16 {
        return None;
    }
    competencia(t.trim(), padrao)
}

/// "Vai faltar caixa?", "previsão de caixa", "caixa das próximas semanas":
/// a previsão de 13 semanas do motor (`motor::caixa`).
pub fn entender_caixa(pergunta: &str) -> bool {
    let t = format!(" {} ", normalizar_texto(pergunta));
    let sobre_caixa = ["caixa", "saldo", "dinheiro"].iter().any(|k| t.contains(k));
    let futuro = ["previs", "prever", "proje", "faltar", "falta ", "proxim", "semanas", " vai ", "aperto", "fico no vermelho", "ficar no vermelho"]
        .iter()
        .any(|k| t.contains(k));
    let outra_coisa = ["e se", "simul", "compar", "por que", "porque", "imposto", "devo ", "deveria", "como "].iter().any(|k| t.contains(k));
    sobre_caixa && futuro && !outra_coisa && t.split_whitespace().count() <= 16
}

/// Texto da previsão de caixa e os números derivados (para o verificador).
pub fn responder_caixa(p: &crate::caixa::PrevisaoCaixa) -> (String, Vec<f64>) {
    let mut t = format!("**{}**\n\n", p.resumo);
    let mut calculados = vec![p.falta, p.menor_saldo, p.saldo_atual, p.total_duvidoso];
    t.push_str("| Semana | Entradas | Saídas | Saldo no fim |\n|---|---|---|---|\n");
    for w in &p.semanas {
        let ini = crate::util::parse_data(&w.inicio).map(|d| d.format("%d/%m").to_string()).unwrap_or_default();
        t.push_str(&format!("| {ini} | {} | {} | {} |\n", brl(w.entradas), brl(w.saidas), brl(w.saldo_final)));
        calculados.extend([w.entradas, w.saidas, w.saldo_final, w.saldo_inicial]);
    }
    if !p.alavancas.is_empty() {
        t.push_str("\n**O que dá para fazer**\n");
        for a in &p.alavancas {
            t.push_str(&format!("- {a}\n"));
        }
    }
    t.push_str("\n**Como foi calculado**\n");
    for x in &p.premissas {
        t.push_str(&format!("- {x}\n"));
    }
    t.push_str("\n_Resposta do motor de cálculo, sem IA. O detalhe de cada semana está em FP&A → Caixa das próximas 13 semanas._");
    (t, calculados)
}

/// Texto da resposta "por que mudou" e os números derivados (para o verificador).
pub fn responder_por_que(p: &crate::causas::PorQueMudou) -> (String, Vec<f64>) {
    let mut t = format!("**{}**\n\n", p.resumo);
    let mut calculados = vec![p.variacao, p.variacao.abs()];
    if !p.causas.is_empty() {
        t.push_str("| Causa | Efeito no resultado | Detalhe |\n|---|---|---|\n");
        for c in &p.causas {
            let efeito = if c.efeito >= 0.0 { format!("+{}", brl(c.efeito)) } else { brl(c.efeito) };
            t.push_str(&format!("| {} | {} | {} |\n", c.titulo.replace('|', "/"), efeito, c.detalhe.replace('|', "/")));
            calculados.push(c.efeito);
            calculados.push(c.efeito.abs());
        }
        t.push_str(&format!(
            "\nA soma das causas é igual à variação do resultado ({}), ao centavo.\n",
            if p.variacao >= 0.0 { format!("+{}", brl(p.variacao)) } else { brl(p.variacao) }
        ));
    }
    t.push_str("\n_Resposta do motor de cálculo, sem IA. A conta de cada causa está em Fechamento → Por que mudou._");
    (t, calculados)
}

/// Entende uma pergunta direta. `padrao` é o mês usado quando a pergunta não diz
/// qual (o último mês fechado, que é também o "mês passado").
pub fn entender(pergunta: &str, padrao: &str) -> Option<Pergunta> {
    let t = format!(" {} ", normalizar_texto(pergunta));
    if t.split_whitespace().count() > 14 || PARA_A_IA.iter().any(|k| t.contains(k)) {
        return None;
    }
    let ind = indicadores(&t);
    let [indicador] = ind.as_slice() else { return None };
    Some(Pergunta { indicador: *indicador, competencia: competencia(t.trim(), padrao)? })
}

fn mes_extenso(c: &str) -> String {
    parse_competencia(c).map(|(a, m)| format!("{}/{a}", MESES[m as usize - 1].replace("marco", "março"))).unwrap_or_else(|| c.into())
}

fn comparacao(atual: f64, anterior: Option<f64>, mes_ant: &str) -> String {
    match anterior {
        Some(a) => match variacao(atual, a) {
            Some(v) => format!(" Em {} foi {} ({}{}).", mes_extenso(mes_ant), brl(a), if v >= 0.0 { "+" } else { "" }, pct(v, 1)),
            None => format!(" Em {} foi {}.", mes_extenso(mes_ant), brl(a)),
        },
        None => String::new(),
    }
}

/// Monta a resposta com o fechamento do mês (e o do mês anterior, para comparar).
pub fn responder(p: &Pergunta, m: &MetricasFechamento, anterior: Option<&MetricasFechamento>) -> RespostaRapida {
    let mes = mes_extenso(&m.competencia);
    let mes_ant = anterior.map(|a| a.competencia.clone()).unwrap_or_default();
    let sem_dados = m.receita == 0.0 && m.despesa == 0.0;
    let mut calculados = vec![m.resultado.abs()];
    if let Some(a) = anterior {
        for (x, y) in [(m.receita, a.receita), (m.despesa, a.despesa), (m.resultado, a.resultado)] {
            calculados.extend(variacao(x, y));
        }
    }
    let corpo = if sem_dados {
        format!("Não há lançamentos de receita nem de despesa em {mes}.")
    } else {
        match p.indicador {
            Indicador::Receita => format!("**Receita de {mes}: {}.**{}", brl(m.receita), comparacao(m.receita, anterior.map(|a| a.receita), &mes_ant)),
            Indicador::Despesa => format!("**Despesa de {mes}: {}.**{}", brl(m.despesa), comparacao(m.despesa, anterior.map(|a| a.despesa), &mes_ant)),
            Indicador::Resultado => format!(
                "**{} de {mes}: {}** (receita {} − despesa {}).{}",
                if m.resultado < 0.0 { "Prejuízo" } else { "Lucro" },
                brl(m.resultado.abs()),
                brl(m.receita),
                brl(m.despesa),
                comparacao(m.resultado, anterior.map(|a| a.resultado), &mes_ant)
            ),
            Indicador::Margem => {
                let ant = anterior.map(|a| format!(" Em {} foi {}.", mes_extenso(&a.competencia), pct(a.margem, 1))).unwrap_or_default();
                format!("**Margem de {mes}: {}** (resultado {} ÷ receita {}).{ant}", pct(m.margem, 1), brl(m.resultado), brl(m.receita))
            }
            Indicador::Caixa => format!(
                "**Caixa de {mes}: {} de saldo** (entradas {} − saídas {}).",
                brl(m.caixa.saldo),
                brl(m.caixa.entradas),
                brl(m.caixa.saidas)
            ),
            Indicador::ReceberVencido => format!(
                "**Vencido a receber no fim de {mes}: {}** em {}.",
                brl(m.a_receber_vencido.valor),
                crate::util::qtd(m.a_receber_vencido.qtd as usize, "título", "títulos")
            ),
            Indicador::PagarVencido => format!(
                "**Vencido a pagar no fim de {mes}: {}** em {}.",
                brl(m.a_pagar_vencido.valor),
                crate::util::qtd(m.a_pagar_vencido.qtd as usize, "título", "títulos")
            ),
            Indicador::MaioresDespesas => {
                let linhas: Vec<String> =
                    m.maiores_despesas.iter().take(5).map(|d| format!("| {} | {} |", d.categoria.replace('|', "/"), brl(d.valor))).collect();
                if linhas.is_empty() {
                    format!("Não há despesas categorizadas em {mes}.")
                } else {
                    format!("**Maiores despesas de {mes}** (total {}):\n\n| Categoria | Valor |\n|---|---|\n{}", brl(m.despesa), linhas.join("\n"))
                }
            }
        }
    };
    RespostaRapida {
        indicador: p.indicador,
        competencia: m.competencia.clone(),
        texto: format!("{corpo}\n\n_Resposta direta do motor de cálculo, sem IA. Para entender a causa, pergunte \"por que\"._"),
        calculados,
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::metricas::{Caixa, DespesaCategoria, NotasVsReceita, Qualidade, Vencido};

    fn e(p: &str) -> Option<(Indicador, String)> {
        entender(p, "2026-11").map(|x| (x.indicador, x.competencia))
    }

    #[test]
    fn entende_perguntas_diretas() {
        assert_eq!(e("Qual foi a receita de outubro?"), Some((Indicador::Receita, "2026-10".into())));
        assert_eq!(e("quanto faturei em dezembro"), Some((Indicador::Receita, "2025-12".into())));
        assert_eq!(e("faturamento de março de 2026"), Some((Indicador::Receita, "2026-03".into())));
        assert_eq!(e("lucro 2026-09"), Some((Indicador::Resultado, "2026-09".into())));
        assert_eq!(e("margem 08/2026"), Some((Indicador::Margem, "2026-08".into())));
        assert_eq!(e("Qual a margem?"), Some((Indicador::Margem, "2026-11".into())));
        assert_eq!(e("quanto gastei no mês passado?"), Some((Indicador::Despesa, "2026-11".into())));
        assert_eq!(e("receita do mês retrasado"), Some((Indicador::Receita, "2026-10".into())));
        assert_eq!(e("quanto tenho vencido a receber?"), Some((Indicador::ReceberVencido, "2026-11".into())));
        assert_eq!(e("quais as maiores despesas de outubro"), Some((Indicador::MaioresDespesas, "2026-10".into())));
        assert_eq!(e("como ficou o caixa?"), None, "\"como\" pede análise");
        assert_eq!(e("saldo de caixa de novembro"), Some((Indicador::Caixa, "2026-11".into())));
    }

    #[test]
    fn entende_por_que() {
        assert_eq!(entender_por_que("Por que o lucro caiu em outubro?", "2026-11"), Some("2026-10".into()));
        assert_eq!(entender_por_que("pq o resultado mudou?", "2026-11"), Some("2026-11".into()));
        assert_eq!(entender_por_que("o que explica a queda da receita", "2026-11"), Some("2026-11".into()));
        assert_eq!(entender_por_que("por que o DAS subiu?", "2026-11"), None);
        assert_eq!(entender_por_que("qual foi o lucro?", "2026-11"), None);
        assert_eq!(entender_por_que("por que o lucro caiu entre setembro e outubro?", "2026-11"), None);
    }

    #[test]
    fn entende_caixa_futuro() {
        assert!(entender_caixa("Vai faltar caixa?"));
        assert!(entender_caixa("previsão de caixa das próximas semanas"));
        assert!(entender_caixa("vou ficar no vermelho? quanto de saldo nas próximas semanas"));
        assert!(!entender_caixa("qual o saldo de caixa de novembro?"));
        assert!(!entender_caixa("e se as vendas caírem 10%, vai faltar caixa?"));
        assert_eq!(entender("vai faltar caixa?", "2026-11"), None, "não é o caixa do mês");
    }

    #[test]
    fn manda_para_a_ia_o_que_pede_analise() {
        for p in [
            "Por que a receita caiu em outubro?",
            "compare a receita de setembro e outubro",
            "receita de setembro e outubro",
            "receita e despesa de outubro",
            "o que acontece se a receita subir 10%?",
            "qual a receita dos últimos 3 meses?",
            "quanto vou pagar de DAS?",
            "me explique o resultado",
            "oi",
        ] {
            assert_eq!(e(p), None, "{p}");
        }
    }

    fn metricas(comp: &str, receita: f64, despesa: f64) -> MetricasFechamento {
        MetricasFechamento {
            competencia: comp.into(),
            receita,
            despesa,
            dre: vec![],
            resultado: receita - despesa,
            margem: if receita > 0.0 { (receita - despesa) / receita } else { 0.0 },
            caixa: Caixa { entradas: 90.0, saidas: 40.0, saldo: 50.0 },
            a_receber_vencido: Vencido { valor: 1200.0, qtd: 2 },
            a_pagar_vencido: Vencido { valor: 0.0, qtd: 0 },
            maiores_despesas: vec![DespesaCategoria { categoria: "Aluguel".into(), valor: 300.0, anterior: 300.0, variacao_pct: None }],
            concentracao_receita: vec![],
            notas_vs_receita: NotasVsReceita { notas_saida: 0.0, receita_lancada: 0.0, diferenca: 0.0 },
            qualidade: Qualidade { sem_categoria: 0, movimentos_nao_conciliados: 0, duplicidades_suspeitas: 0 },
        }
    }

    #[test]
    fn responde_com_os_numeros_do_motor() {
        let out = metricas("2026-10", 1100.0, 800.0);
        let set = metricas("2026-09", 1000.0, 900.0);
        let r = responder(&entender("receita de outubro", "2026-11").unwrap(), &out, Some(&set));
        assert!(r.texto.contains("R$ 1.100,00") && r.texto.contains("R$ 1.000,00") && r.texto.contains("+10,0%"), "{}", r.texto);
        assert!(r.texto.contains("outubro/2026") && r.texto.contains("sem IA"));
        let r = responder(&entender("resultado de outubro", "2026-11").unwrap(), &out, None);
        assert!(r.texto.starts_with("**Lucro de outubro/2026: R$ 300,00**"), "{}", r.texto);
        let r = responder(&entender("vencido a receber", "2026-11").unwrap(), &out, None);
        assert!(r.texto.contains("2 títulos"));
        let r = responder(&entender("maiores despesas", "2026-11").unwrap(), &out, None);
        assert!(r.texto.contains("| Aluguel | R$ 300,00 |"));
        let vazio = metricas("2026-01", 0.0, 0.0);
        assert!(responder(&entender("receita de janeiro", "2026-11").unwrap(), &vazio, None).texto.starts_with("Não há lançamentos"));
    }
}
