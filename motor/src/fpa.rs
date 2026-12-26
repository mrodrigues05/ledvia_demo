//! FP&A: orçado x realizado, projeção, indicadores e insights, em funções puras.
//! O servidor lê a base e o navegador lê o livro da planilha; os dois entregam
//! os mesmos insumos a `montar`, então a conta é uma só.
//!
//! Convenção: percentuais em FRAÇÃO (0,12 = 12%), como no resto do motor.

use std::collections::HashMap;

use serde::Serialize;

use crate::metricas::linhas_dre;
use crate::util::{arred2, formatar_reais, parse_competencia, somar_meses};

/// Grupos que somam receita (os demais são despesa).
pub const GRUPOS_RECEITA: &[&str] = &["receita_bruta", "receitas_financeiras", "outras_receitas", "nao_classificado_receita"];
/// Meses usados na referência automática de orçamento e nas médias.
pub const JANELA: usize = 3;
/// Horizonte padrão da projeção, em meses.
pub const HORIZONTE: usize = 3;

pub fn e_receita(grupo: &str) -> bool {
    GRUPOS_RECEITA.contains(&grupo)
}

/// Seis casas: a tela mostra uma casa de porcentagem, e quatro casas aqui
/// arredondariam duas vezes (0,03546 → 0,0355 → "3,6%" em vez de "3,5%").
pub fn arred6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

pub fn fracao(parte: f64, total: f64) -> Option<f64> {
    (total.abs() >= 0.005).then(|| arred6(parte / total))
}

/// "2026-12" -> "dez/2026".
pub fn mes_curto(c: &str) -> String {
    const M: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    match parse_competencia(c) {
        Some((a, m)) => format!("{}/{a}", M[(m - 1) as usize]),
        None => c.to_string(),
    }
}

pub fn pct(f: f64) -> String {
    format!("{:.1}%", f * 100.0).replace('.', ",")
}

#[derive(Debug, Clone, Serialize)]
pub struct LinhaOrcamento {
    pub grupo: String,
    pub rotulo: String,
    /// "receita" ou "despesa".
    pub natureza: &'static str,
    pub orcado: f64,
    pub realizado: f64,
    /// realizado − orçado.
    pub desvio: f64,
    pub desvio_pct: Option<f64>,
    /// "favoravel" | "desfavoravel" | "neutro" (|desvio| < 2% do orçado).
    pub efeito: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Totais {
    pub receita_orcada: f64,
    pub receita_realizada: f64,
    pub despesa_orcada: f64,
    pub despesa_realizada: f64,
    pub resultado_orcado: f64,
    pub resultado_realizado: f64,
    pub desvio_resultado: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PontoProjecao {
    pub competencia: String,
    /// false = realizado (histórico); true = projetado.
    pub projetado: bool,
    pub receita: f64,
    pub despesa: f64,
    pub resultado: f64,
    /// Faixa de incerteza do resultado (±), só nos meses projetados.
    pub faixa: f64,
    /// Saldo de caixa estimado ao fim do mês (quando há conta bancária).
    pub caixa: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Indicadores {
    pub margem_bruta: Option<f64>,
    pub margem_liquida: Option<f64>,
    /// Receita mensal necessária para resultado zero (média da janela).
    pub ponto_equilibrio: Option<f64>,
    /// Quanto a receita média está acima (+) ou abaixo (−) do ponto de equilíbrio.
    pub folga_equilibrio: Option<f64>,
    /// Prazo médio de recebimento, em dias.
    pub prazo_recebimento_dias: Option<f64>,
    /// Prazo médio de pagamento, em dias.
    pub prazo_pagamento_dias: Option<f64>,
    /// Receita dos últimos 3 meses contra os 3 anteriores.
    pub crescimento_receita_3m: Option<f64>,
    /// Saldo de caixa ao fim do mês (todas as contas).
    pub caixa: Option<f64>,
    /// Meses de caixa no ritmo de prejuízo médio da janela (só se houver prejuízo).
    pub runway_meses: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Insight {
    /// "critico" | "atencao" | "bom" | "neutro"
    pub tom: &'static str,
    pub titulo: String,
    pub texto: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LeituraFpa {
    pub competencia: String,
    /// "manual" (orçamento carregado) ou "referencia_automatica" (média dos 3 meses anteriores).
    pub orcamento_origem: &'static str,
    /// "fechamento_revisado" (DRE congelada pelo contador) ou "base" (dados atuais).
    pub realizado_origem: &'static str,
    pub orcado_vs_realizado: Vec<LinhaOrcamento>,
    pub totais: Totais,
    /// Até 6 meses de histórico seguidos do horizonte projetado.
    pub projecao: Vec<PontoProjecao>,
    pub metodo_projecao: String,
    /// true quando a projeção aplicou índices sazonais (24+ meses de histórico).
    pub sazonal: bool,
    pub indicadores: Indicadores,
    /// Leitura em um parágrafo (modo regras; a IA pode reescrever no chat).
    pub resumo: String,
    pub insights: Vec<Insight>,
    /// Tempo de cálculo no servidor, em milissegundos.
    pub calculado_em_ms: f64,
}

/// Projeção explicável de uma série mensal: média móvel ponderada dos 3
/// últimos meses (pesos 3-2-1) + metade da tendência linear dos últimos 6.
/// A faixa é o desvio-padrão dos resíduos da tendência, crescente no horizonte.
pub fn projetar(serie: &[f64], horizonte: usize) -> Vec<(f64, f64)> {
    let n = serie.len();
    if n == 0 {
        return vec![(0.0, 0.0); horizonte];
    }
    let ult: Vec<f64> = serie.iter().rev().take(3).copied().collect();
    let pesos = [3.0, 2.0, 1.0];
    let base = ult.iter().zip(pesos).map(|(v, p)| v * p).sum::<f64>() / pesos[..ult.len()].iter().sum::<f64>();

    let janela: Vec<f64> = serie.iter().rev().take(6).rev().copied().collect();
    let m = janela.len() as f64;
    let (inclinacao, sigma) = if janela.len() >= 3 {
        let xm = (m - 1.0) / 2.0;
        let ym = janela.iter().sum::<f64>() / m;
        let sxy: f64 = janela.iter().enumerate().map(|(i, y)| (i as f64 - xm) * (y - ym)).sum();
        let sxx: f64 = (0..janela.len()).map(|i| (i as f64 - xm).powi(2)).sum();
        let b = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        let res: f64 = janela.iter().enumerate().map(|(i, y)| (y - (ym + b * (i as f64 - xm))).powi(2)).sum();
        (b, (res / (m - 2.0).max(1.0)).sqrt())
    } else {
        (0.0, 0.0)
    };
    (1..=horizonte)
        .map(|k| {
            let v = (base + 0.5 * inclinacao * k as f64).max(0.0);
            (arred2(v), arred2(sigma * (1.0 + 0.25 * k as f64)))
        })
        .collect()
}

/// Índices sazonais por mês do calendário (1..=12): média do mês ÷ média geral.
/// Só com 24+ meses na série (cada mês visto ao menos duas vezes) e média positiva.
pub fn indices_sazonais(serie: &[(String, f64)]) -> Option<[f64; 12]> {
    if serie.len() < 24 {
        return None;
    }
    let media = serie.iter().map(|x| x.1).sum::<f64>() / serie.len() as f64;
    if media <= 0.0 {
        return None;
    }
    let mut soma = [0.0; 12];
    let mut n = [0usize; 12];
    for (c, v) in serie {
        let (_, m) = parse_competencia(c)?;
        soma[(m - 1) as usize] += v;
        n[(m - 1) as usize] += 1;
    }
    if n.iter().any(|k| *k < 2) {
        return None;
    }
    let mut idx = [1.0; 12];
    for i in 0..12 {
        let f = soma[i] / n[i] as f64 / media;
        idx[i] = if f > 0.05 { f } else { 1.0 };
    }
    Some(idx)
}

/// Projeção com sazonalidade quando há histórico (24+ meses): dessazonaliza,
/// projeta os últimos 12 com `projetar` e reaplica o índice do mês projetado.
/// Sem histórico suficiente, é a projeção simples. Devolve (pontos, usou_sazonalidade).
pub fn projetar_sazonal(serie: &[(String, f64)], competencia: &str, horizonte: usize) -> (Vec<(f64, f64)>, bool) {
    let ultimos: Vec<&(String, f64)> = serie.iter().rev().take(12).rev().collect();
    let Some(idx) = indices_sazonais(serie) else {
        return (projetar(&ultimos.iter().map(|x| x.1).collect::<Vec<_>>(), horizonte), false);
    };
    let mes = |c: &str| parse_competencia(c).map(|(_, m)| (m - 1) as usize).unwrap_or(0);
    let dessaz: Vec<f64> = ultimos.iter().map(|(c, v)| v / idx[mes(c)]).collect();
    let base = projetar(&dessaz, horizonte);
    let pontos = base
        .into_iter()
        .enumerate()
        .map(|(k, (v, f))| {
            let i = idx[mes(&somar_meses(competencia, k as i32 + 1).unwrap_or_default())];
            (arred2(v * i), arred2(f * i))
        })
        .collect();
    (pontos, true)
}

pub fn gerar_insights(linhas: &[LinhaOrcamento], t: &Totais, proj: &[PontoProjecao], ind: &Indicadores, origem: &str) -> Vec<Insight> {
    let mut v = Vec::new();
    let base = if origem == "manual" { "do orçado" } else { "da média dos 3 meses anteriores" };

    // resultado x orçado
    let d = t.desvio_resultado;
    v.push(Insight {
        tom: if d < -0.005 { if t.resultado_realizado < 0.0 { "critico" } else { "atencao" } } else { "bom" },
        titulo: "Resultado x orçado".into(),
        texto: format!(
            "O resultado do mês foi {}, {} {} {base} ({}).",
            formatar_reais(t.resultado_realizado),
            formatar_reais(d.abs()),
            if d >= 0.0 { "acima" } else { "abaixo" },
            formatar_reais(t.resultado_orcado)
        ),
    });

    // maior desvio desfavorável
    if let Some(l) = linhas
        .iter()
        .filter(|l| l.efeito == "desfavoravel")
        .max_by(|a, b| a.desvio.abs().total_cmp(&b.desvio.abs()))
    {
        let quanto = l.desvio_pct.map(|p| format!(" ({}{})", if p > 0.0 { "+" } else { "" }, pct(p))).unwrap_or_default();
        v.push(Insight {
            tom: "atencao",
            titulo: format!("Maior desvio: {}", l.rotulo),
            texto: format!(
                "{}: {} realizado contra {} esperado{quanto}. É o principal fator do desvio.",
                l.rotulo,
                formatar_reais(l.realizado),
                formatar_reais(l.orcado)
            ),
        });
    }

    // caixa / runway
    if let Some(c) = ind.caixa.filter(|c| *c < 0.0) {
        v.push(Insight {
            tom: "critico",
            titulo: "Saldo bancário negativo".into(),
            texto: format!(
                "O saldo bancário calculado no fim do mês é {}. Ou a empresa usa limite (cheque especial, conta garantida), \
                 ou faltam extratos ou o saldo inicial de alguma conta: confirme antes de confiar na projeção de caixa.",
                formatar_reais(c)
            ),
        });
    }
    if let Some(r) = ind.runway_meses {
        v.push(Insight {
            tom: if r < 6.0 { "critico" } else { "atencao" },
            titulo: "Fôlego de caixa".into(),
            texto: format!(
                "No ritmo de prejuízo dos últimos 3 meses, o caixa atual ({}) cobre cerca de {} meses.",
                formatar_reais(ind.caixa.unwrap_or(0.0)),
                format!("{r:.1}").replace('.', ",")
            ),
        });
    }

    // projeção
    let futuros: Vec<&PontoProjecao> = proj.iter().filter(|p| p.projetado).collect();
    if !futuros.is_empty() {
        let media = futuros.iter().map(|p| p.resultado).sum::<f64>() / futuros.len() as f64;
        let caixa_fim = futuros.last().and_then(|p| p.caixa);
        let caixa_txt = caixa_fim.map(|c| format!(" O caixa projetado ao fim do período é {}.", formatar_reais(c))).unwrap_or_default();
        v.push(Insight {
            tom: if media < 0.0 { "atencao" } else { "neutro" },
            titulo: format!("Projeção para os próximos {} meses", futuros.len()),
            texto: format!(
                "Mantido o ritmo recente, o resultado projetado é de {} por mês em média ({} a {}).{caixa_txt}",
                formatar_reais(arred2(media)),
                futuros.first().map(|p| mes_curto(&p.competencia)).unwrap_or_default(),
                futuros.last().map(|p| mes_curto(&p.competencia)).unwrap_or_default()
            ),
        });
    }

    // ponto de equilíbrio
    if let (Some(pe), Some(f)) = (ind.ponto_equilibrio, ind.folga_equilibrio) {
        v.push(Insight {
            tom: if f < 0.0 { "critico" } else if f < 0.10 { "atencao" } else { "bom" },
            titulo: "Ponto de equilíbrio".into(),
            texto: if f < 0.0 {
                format!("Na média dos últimos 3 meses, a receita está {} abaixo do ponto de equilíbrio ({} por mês).", pct(-f), formatar_reais(pe))
            } else {
                format!("Na média dos últimos 3 meses, a receita está {} acima do ponto de equilíbrio ({} por mês).", pct(f), formatar_reais(pe))
            },
        });
    }

    // prazos
    if let (Some(pmr), Some(pmp)) = (ind.prazo_recebimento_dias, ind.prazo_pagamento_dias)
        && pmr > pmp + 10.0
    {
        v.push(Insight {
            tom: "atencao",
            titulo: "Prazos".into(),
            texto: format!(
                "A empresa recebe em {pmr:.0} dias e paga em {pmp:.0}: financia os clientes por {:.0} dias, o que pressiona o caixa.",
                pmr - pmp
            ),
        });
    }

    // ordem: crítico, atenção, bom, neutro (estável dentro do tom)
    let peso = |t: &str| match t {
        "critico" => 0,
        "atencao" => 1,
        "bom" => 2,
        _ => 3,
    };
    v.sort_by_key(|i| peso(i.tom));
    v
}


// ---------------------------------------------------------------- montagem

/// O que a leitura de FP&A precisa, já lido da base (servidor) ou do livro (navegador).
#[derive(Debug, Clone, Default)]
pub struct InsumosFpa {
    pub competencia: String,
    /// DRE realizada do mês, por grupo (valores positivos).
    pub realizado: HashMap<String, f64>,
    /// "fechamento_revisado" ou "base".
    pub realizado_origem: &'static str,
    pub orcado: HashMap<String, f64>,
    /// "manual" ou "referencia_automatica".
    pub orcamento_origem: &'static str,
    /// (competência, receita, despesa) de até 36 meses terminando na competência, em ordem.
    pub serie_longa: Vec<(String, f64, f64)>,
    /// Saldo de caixa no fim de cada mês de `meses_caixa(...)`; vazio ou None sem conta bancária.
    pub saldos: Vec<Option<f64>>,
    /// DRE somada na janela de 3 meses terminando na competência, e quantos meses tinham dados.
    pub janela: HashMap<String, f64>,
    pub meses_janela: usize,
    /// Títulos em aberto no fim do mês.
    pub a_receber: f64,
    pub a_pagar: f64,
}

/// Orçamento de referência automática: média da DRE na janela anterior ao mês.
pub fn referencia_automatica(soma: &HashMap<String, f64>, meses: usize) -> HashMap<String, f64> {
    let div = meses.max(1) as f64;
    soma.iter().map(|(g, v)| (g.clone(), arred2(v / div))).collect()
}

/// Meses do histórico mostrado na projeção (até 6) + a competência: é para eles que se pede o saldo de caixa.
pub fn meses_caixa(serie_longa: &[(String, f64, f64)], competencia: &str) -> Vec<String> {
    let serie: Vec<&(String, f64, f64)> = serie_longa.iter().rev().take(12).rev().collect();
    let mut m: Vec<String> = serie.iter().rev().take(6).rev().map(|h| h.0.clone()).collect();
    if m.last().map(String::as_str) != Some(competencia) {
        m.push(competencia.to_string());
    }
    m
}

pub fn montar(i: &InsumosFpa) -> LeituraFpa {
    let competencia = i.competencia.as_str();
    // 1. orçado x realizado
    let mut linhas = Vec::new();
    for (g, rotulo) in linhas_dre() {
        let (o, r) = (i.orcado.get(g).copied().unwrap_or(0.0), i.realizado.get(g).copied().unwrap_or(0.0));
        if o == 0.0 && r == 0.0 {
            continue;
        }
        let desvio = arred2(r - o);
        let desvio_pct = fracao(desvio, o);
        let receita = e_receita(g);
        let efeito = match desvio_pct {
            Some(p) if p.abs() < 0.02 => "neutro",
            _ if desvio.abs() < 0.005 => "neutro",
            _ if (desvio > 0.0) == receita => "favoravel",
            _ => "desfavoravel",
        };
        linhas.push(LinhaOrcamento {
            grupo: g.to_string(),
            rotulo: rotulo.to_string(),
            natureza: if receita { "receita" } else { "despesa" },
            orcado: arred2(o),
            realizado: arred2(r),
            desvio,
            desvio_pct,
            efeito,
        });
    }
    let soma = |rec: bool, f: fn(&LinhaOrcamento) -> f64| arred2(linhas.iter().filter(|l| (l.natureza == "receita") == rec).map(f).sum());
    let (ro, rr) = (soma(true, |l| l.orcado), soma(true, |l| l.realizado));
    let (dor, dr) = (soma(false, |l| l.orcado), soma(false, |l| l.realizado));
    let totais = Totais {
        receita_orcada: ro,
        receita_realizada: rr,
        despesa_orcada: dor,
        despesa_realizada: dr,
        resultado_orcado: arred2(ro - dor),
        resultado_realizado: arred2(rr - dr),
        desvio_resultado: arred2((rr - dr) - (ro - dor)),
    };

    // 2. projeção
    let longa = &i.serie_longa;
    let serie: Vec<(String, f64, f64)> = longa.iter().rev().take(12).rev().cloned().collect();
    let receitas: Vec<f64> = serie.iter().map(|s| s.1).collect();
    let despesas: Vec<f64> = serie.iter().map(|s| s.2).collect();
    let rec_longa: Vec<(String, f64)> = longa.iter().map(|s| (s.0.clone(), s.1)).collect();
    let des_longa: Vec<(String, f64)> = longa.iter().map(|s| (s.0.clone(), s.2)).collect();
    let res_longa: Vec<(String, f64)> = longa.iter().map(|s| (s.0.clone(), s.1 - s.2)).collect();
    let (pr, sazonal) = projetar_sazonal(&rec_longa, competencia, HORIZONTE);
    let (pd, _) = projetar_sazonal(&des_longa, competencia, HORIZONTE);
    // A faixa vem da própria série do resultado: receita e despesa andam juntas,
    // e somar as incertezas das duas como independentes a exageraria.
    let pres = projetar(&res_longa.iter().rev().take(12).rev().map(|x| x.1).collect::<Vec<_>>(), HORIZONTE);
    let historico: Vec<&(String, f64, f64)> = serie.iter().rev().take(6).rev().collect();
    let n_caixa = meses_caixa(longa, competencia).len();
    let saldos: Vec<Option<f64>> = (0..n_caixa).map(|k| i.saldos.get(k).copied().flatten()).collect();
    let caixa_atual = saldos.last().copied().flatten();
    let mut projecao = Vec::new();
    for ((c, r, d), caixa) in historico.into_iter().zip(saldos.iter().copied()) {
        projecao.push(PontoProjecao { competencia: c.clone(), projetado: false, receita: *r, despesa: *d, resultado: arred2(r - d), faixa: 0.0, caixa });
    }
    let mut caixa_proj = caixa_atual;
    for k in 0..HORIZONTE {
        let (r, _) = pr[k];
        let (d, _) = pd[k];
        let resultado = arred2(r - d);
        caixa_proj = caixa_proj.map(|c| arred2(c + resultado));
        projecao.push(PontoProjecao {
            competencia: somar_meses(competencia, k as i32 + 1).unwrap_or_default(),
            projetado: true,
            receita: r,
            despesa: d,
            resultado,
            faixa: pres[k].1,
            caixa: caixa_proj,
        });
    }

    // 3. indicadores (janela de 3 meses terminando no mês analisado)
    let v = |g: &str| i.janela.get(g).copied().unwrap_or(0.0) / i.meses_janela.max(1) as f64;
    let (rb, ded, cus) = (v("receita_bruta"), v("deducoes"), v("custos"));
    let fixas = v("despesas_operacionais") + v("despesas_financeiras") + v("outras_despesas") + v("nao_classificado_despesa");
    let rl = rb - ded;
    let mc = fracao(rb - ded - cus, rb);
    let ponto_equilibrio = mc.filter(|m| *m > 0.0).map(|m| arred2(fixas / m));
    let receita_media = receitas.iter().rev().take(3).sum::<f64>() / receitas.len().clamp(1, 3) as f64;
    let despesa_media = despesas.iter().rev().take(3).sum::<f64>() / despesas.len().clamp(1, 3) as f64;
    let resultado_medio = receita_media - despesa_media;
    let crescimento = if receitas.len() >= 6 {
        let (u, a): (f64, f64) = (receitas[receitas.len() - 3..].iter().sum(), receitas[receitas.len() - 6..receitas.len() - 3].iter().sum());
        fracao(u - a, a)
    } else {
        None
    };
    let indicadores = Indicadores {
        margem_bruta: fracao(rl - cus, rl),
        margem_liquida: fracao(totais.resultado_realizado, totais.receita_realizada),
        ponto_equilibrio,
        folga_equilibrio: ponto_equilibrio.and_then(|pe| fracao(rb - pe, pe)),
        prazo_recebimento_dias: (receita_media > 0.0).then(|| (i.a_receber / (receita_media / 30.0)).round()),
        prazo_pagamento_dias: (despesa_media > 0.0).then(|| (i.a_pagar / (despesa_media / 30.0)).round()),
        crescimento_receita_3m: crescimento,
        caixa: caixa_atual,
        runway_meses: match caixa_atual {
            Some(c) if resultado_medio < 0.0 && c > 0.0 => Some((c / -resultado_medio * 10.0).round() / 10.0),
            _ => None,
        },
    };

    // 4. insights
    let insights = gerar_insights(&linhas, &totais, &projecao, &indicadores, i.orcamento_origem);
    let resumo = insights.iter().take(3).map(|x| x.texto.as_str()).collect::<Vec<_>>().join(" ");

    LeituraFpa {
        competencia: competencia.to_string(),
        orcamento_origem: i.orcamento_origem,
        realizado_origem: i.realizado_origem,
        orcado_vs_realizado: linhas,
        totais,
        projecao,
        metodo_projecao: format!(
            "Média móvel ponderada dos 3 últimos meses (pesos 3-2-1) somada a metade da tendência linear dos últimos 6; \
             faixa = desvio-padrão dos resíduos da série de resultado, crescente no horizonte. Caixa projetado = saldo atual + resultado projetado.{}",
            if sazonal {
                " Com 24+ meses de histórico, a série é dessazonalizada (índice de cada mês = média do mês ÷ média geral) \
                 antes da projeção e o índice do mês projetado é reaplicado."
            } else {
                ""
            }
        ),
        sazonal,
        indicadores,
        resumo,
        insights,
        calculado_em_ms: 0.0,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mes_por_extenso_curto() {
        assert_eq!(mes_curto("2026-12"), "dez/2026");
        assert_eq!(mes_curto("xx"), "xx");
    }

    #[test]
    fn somar_meses_cruza_ano() {
        assert_eq!(somar_meses("2026-11", 2).as_deref(), Some("2027-01"));
        assert_eq!(somar_meses("2026-01", -1).as_deref(), Some("2025-12"));
        assert_eq!(somar_meses("2026-05", 0).as_deref(), Some("2026-05"));
    }

    #[test]
    fn projecao_estavel_e_tendencia() {
        // série constante: projeção igual, faixa zero
        let p = projetar(&[100.0; 6], 3);
        assert!(p.iter().all(|(v, f)| (*v - 100.0).abs() < 1e-9 && f.abs() < 1e-9));
        // série crescente: projeção cresce
        let p = projetar(&[100.0, 110.0, 120.0, 130.0, 140.0, 150.0], 3);
        assert!(p[0].0 < p[1].0 && p[1].0 < p[2].0);
        // nunca negativa; sem histórico, zero
        assert!(projetar(&[10.0, 5.0, 0.0, 0.0, 0.0, 0.0], 3).iter().all(|(v, _)| *v >= 0.0));
        assert_eq!(projetar(&[], 2), vec![(0.0, 0.0), (0.0, 0.0)]);
    }

    #[test]
    fn sazonalidade_com_dois_anos() {
        // dezembro vale o dobro nos dois anos: a projeção de dezembro também
        let mut serie = Vec::new();
        for ano in [2024, 2025] {
            for m in 1..=12 {
                serie.push((format!("{ano}-{m:02}"), if m == 12 { 200.0 } else { 100.0 }));
            }
        }
        let (p, sazonal) = projetar_sazonal(&serie, "2025-11", 3);
        // a série termina em 2025-12, mas a projeção começa no mês seguinte à competência pedida
        assert!(sazonal);
        assert!(p[0].0 > p[1].0 * 1.5, "dezembro projetado acima de janeiro: {p:?}");
        // com menos de 24 meses, sem sazonalidade
        let (_, s2) = projetar_sazonal(&serie[..20], "2025-08", 3);
        assert!(!s2);
    }
}
