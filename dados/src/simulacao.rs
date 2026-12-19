//! Simulação "e se": parte da DRE real do mês e aplica ajustes (receita
//! +10%, custos −5%, despesa nova de R$ 3.000...). Quem calcula é o motor; a
//! IA só pode pedir a simulação e explicar o resultado.

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::metricas::linhas_dre;

/// Grupos que acompanham a receita (custos variáveis) quando
/// `custos_acompanham_receita` está ligado.
const VARIAVEIS: &[&str] = &["deducoes", "custos"];

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AjusteGrupo {
    pub grupo: String,
    /// Variação percentual (0.10 = +10%).
    #[serde(default)]
    pub pct: Option<f64>,
    /// Valor somado ao grupo, em reais (positivo aumenta o grupo).
    #[serde(default)]
    pub valor: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Cenario {
    /// Variação da receita bruta (0.10 = +10%).
    #[serde(default)]
    pub receita_pct: Option<f64>,
    /// Com variação de receita, deduções e custos acompanham na mesma proporção (padrão: sim).
    #[serde(default)]
    pub custos_acompanham_receita: Option<bool>,
    #[serde(default)]
    pub ajustes: Vec<AjusteGrupo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinhaSimulada {
    pub grupo: String,
    pub rotulo: String,
    pub tipo: String,
    pub base: f64,
    pub simulado: f64,
    pub diferenca: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Simulacao {
    pub competencia: String,
    pub linhas: Vec<LinhaSimulada>,
    pub resultado_base: f64,
    pub resultado_simulado: f64,
    pub margem_base: Option<f64>,
    pub margem_simulada: Option<f64>,
    /// Receita bruta que zera o resultado do cenário simulado (custos variáveis proporcionais).
    pub ponto_equilibrio: Option<f64>,
    pub das_base: Option<f64>,
    pub das_simulado: Option<f64>,
    pub premissas: Vec<String>,
}

fn c(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

/// Número com vírgula decimal (o ponto final da frase fica intacto).
fn num_br(v: f64, casas: usize, sinal: bool) -> String {
    let s = if sinal { format!("{v:+.casas$}") } else { format!("{v:.casas$}") };
    s.replace('.', ",")
}

fn r(c: i64) -> f64 {
    c as f64 / 100.0
}

pub async fn simular(pool: &SqlitePool, cliente_id: i64, competencia: &str, cenario: &Cenario) -> Result<Simulacao, String> {
    if crate::util::parse_competencia(competencia).is_none() {
        return Err("competência inválida; use AAAA-MM".into());
    }
    let validos: Vec<&str> = linhas_dre().iter().map(|(g, _)| *g).collect();
    for a in &cenario.ajustes {
        if !validos.contains(&a.grupo.as_str()) {
            return Err(format!("grupo desconhecido: {}", a.grupo));
        }
        if a.pct.is_some_and(|p| !(-1.0..=10.0).contains(&p)) {
            return Err(format!("variação de {} fora do razoável (−100% a +1000%)", a.grupo));
        }
    }
    if cenario.receita_pct.is_some_and(|p| !(-1.0..=10.0).contains(&p)) {
        return Err("variação da receita fora do razoável (−100% a +1000%)".into());
    }
    // contribuição de cada grupo ao resultado (receita +, despesa −), em centavos
    let contrib = crate::recibo::contribuicoes(pool, cliente_id, competencia).await.map_err(|e| e.to_string())?;
    let acompanha = cenario.custos_acompanham_receita.unwrap_or(true);
    let mut premissas = vec!["Base: DRE do mês calculada pelo motor (competência, sem cancelados e sem não operacionais).".to_string()];
    if let Some(p) = cenario.receita_pct {
        premissas.push(format!("Receita bruta {}%.", num_br(p * 100.0, 1, true)));
        if acompanha {
            premissas.push("Deduções e custos acompanham a receita na mesma proporção (custos variáveis); as demais despesas ficam iguais.".into());
        }
    }
    let mut linhas = Vec::new();
    let (mut base_total, mut sim_total) = (0i64, 0i64);
    for (g, rot) in linhas_dre() {
        let contrib_c = contrib.iter().find(|(x, _)| x == g).map(|(_, v)| *v).unwrap_or(0);
        let ajuste = cenario.ajustes.iter().find(|a| a.grupo == g);
        if contrib_c == 0 && ajuste.is_none() {
            continue;
        }
        // tipo pelo sinal da contribuição (ou pelo nome do grupo, se zerado)
        let receita = if contrib_c != 0 { contrib_c > 0 } else { g.contains("receita") };
        let base = contrib_c.abs();
        let mut sim = base as f64;
        if (g == "receita_bruta" || (acompanha && VARIAVEIS.contains(&g)))
            && let Some(p) = cenario.receita_pct
        {
            sim *= 1.0 + p;
        }
        if let Some(a) = ajuste {
            if let Some(p) = a.pct {
                sim *= 1.0 + p;
                premissas.push(format!("{rot} {}%.", num_br(p * 100.0, 1, true)));
            }
            if let Some(v) = a.valor {
                sim += v * 100.0;
                premissas.push(format!("{rot} {} R$ {}.", if v >= 0.0 { "+" } else { "−" }, num_br(v.abs(), 2, false)));
            }
        }
        let sim = (sim.round() as i64).max(0);
        let sinal = if receita { 1 } else { -1 };
        base_total += sinal * base;
        sim_total += sinal * sim;
        linhas.push(LinhaSimulada { grupo: g.into(), rotulo: rot.into(), tipo: if receita { "receita" } else { "despesa" }.into(), base: r(base), simulado: r(sim), diferenca: r(sim - base) });
    }
    let val = |g: &str, simulado: bool| linhas.iter().find(|l| l.grupo == g).map(|l| if simulado { l.simulado } else { l.base }).unwrap_or(0.0);
    let receita_total = |simulado: bool| linhas.iter().filter(|l| l.tipo == "receita").map(|l| if simulado { l.simulado } else { l.base }).sum::<f64>();
    let margem = |res: i64, rec: f64| (rec.abs() >= 0.005).then(|| ((r(res) / rec) * 10000.0).round() / 10000.0);
    // ponto de equilíbrio do cenário: R* = (fixas − outras receitas) ÷ margem de contribuição
    let rb = val("receita_bruta", true);
    let variaveis: f64 = VARIAVEIS.iter().map(|g| val(g, true)).sum();
    let fixas: f64 = linhas.iter().filter(|l| l.tipo == "despesa" && !VARIAVEIS.contains(&l.grupo.as_str())).map(|l| l.simulado).sum();
    let outras_receitas: f64 = linhas.iter().filter(|l| l.tipo == "receita" && l.grupo != "receita_bruta").map(|l| l.simulado).sum();
    let mc = if rb > 0.0 { (rb - variaveis) / rb } else { 0.0 };
    let ponto_equilibrio = (mc > 0.0).then(|| r(c((fixas - outras_receitas).max(0.0) / mc)));
    premissas.push("Ponto de equilíbrio = (despesas fixas − outras receitas) ÷ margem de contribuição, com deduções e custos como variáveis.".into());

    // DAS do Simples, se configurado: mesma alíquota efetiva (o RBT12 não muda no mês)
    let (das_base, das_simulado) = match crate::simples::estimar(pool, cliente_id, competencia, None).await {
        Ok(e) => {
            premissas.push(format!("DAS: mesma alíquota efetiva do mês ({}%), aplicada à receita bruta simulada.", num_br(e.aliquota_efetiva * 100.0, 4, false)));
            (Some(e.das_estimado), Some(r(c(rb * e.aliquota_efetiva))))
        }
        Err(_) => (None, None),
    };
    Ok(Simulacao {
        competencia: competencia.to_string(),
        resultado_base: r(base_total),
        resultado_simulado: r(sim_total),
        margem_base: margem(base_total, receita_total(false)),
        margem_simulada: margem(sim_total, receita_total(true)),
        ponto_equilibrio,
        das_base,
        das_simulado,
        premissas,
        linhas,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn cenarios_sobre_a_demo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let cl = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let comp = crate::metricas::resumo(&pool, cl, None).await.unwrap().competencia;
        let resumo = crate::metricas::resumo(&pool, cl, Some(comp.clone())).await.unwrap();

        // cenário vazio = DRE real
        let s = simular(&pool, cl, &comp, &Cenario::default()).await.unwrap();
        assert!((s.resultado_base - resumo.resultado).abs() < 0.005);
        assert_eq!(s.resultado_base, s.resultado_simulado);

        // +10% de receita, custos acompanhando: resultado sobe 10% da margem de contribuição
        let s = simular(&pool, cl, &comp, &Cenario { receita_pct: Some(0.10), ..Default::default() }).await.unwrap();
        let v = |g: &str| s.linhas.iter().find(|l| l.grupo == g).map(|l| l.base).unwrap_or(0.0);
        let esperado = s.resultado_base + 0.10 * (v("receita_bruta") - v("deducoes") - v("custos"));
        assert!((s.resultado_simulado - esperado).abs() < 0.03, "{} × {esperado}", s.resultado_simulado);

        // despesa nova de R$ 3.000 tira exatamente R$ 3.000
        let s = simular(&pool, cl, &comp, &Cenario { ajustes: vec![AjusteGrupo { grupo: "despesas_operacionais".into(), pct: None, valor: Some(3000.0) }], ..Default::default() }).await.unwrap();
        assert!((s.resultado_base - s.resultado_simulado - 3000.0).abs() < 0.005);

        // no ponto de equilíbrio o resultado é zero
        let base = simular(&pool, cl, &comp, &Cenario::default()).await.unwrap();
        let pe = base.ponto_equilibrio.expect("margem de contribuição positiva na demo");
        let rb = base.linhas.iter().find(|l| l.grupo == "receita_bruta").unwrap().base;
        let s = simular(&pool, cl, &comp, &Cenario { receita_pct: Some(pe / rb - 1.0), ..Default::default() }).await.unwrap();
        assert!(s.resultado_simulado.abs() < 1.0, "resultado no equilíbrio: {}", s.resultado_simulado);

        assert!(simular(&pool, cl, &comp, &Cenario { ajustes: vec![AjusteGrupo { grupo: "x".into(), ..Default::default() }], ..Default::default() }).await.is_err());
    }
}
