//! Explicação do fechamento: tipos, narrativa por regras (sem IA) e conferência
//! dos números citados. Puro, roda no servidor e no navegador.

use serde::{Deserialize, Serialize};

use crate::metricas::MetricasFechamento;
use crate::util::{formatar_reais, qtd};

#[derive(Debug, Clone, Serialize, Deserialize, )]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Severidade {
    Alta,
    Media,
    Baixa,
}

#[derive(Debug, Clone, Serialize, Deserialize, )]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct Destaque {
    pub titulo: String,
    pub explicacao: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, )]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct Alerta {
    pub severidade: Severidade,
    pub titulo: String,
    pub detalhe: String,
    pub acao_sugerida: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, )]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct Explicacao {
    /// Dois a quatro parágrafos curtos para o contador.
    pub resumo_executivo: String,
    pub destaques: Vec<Destaque>,
    pub alertas: Vec<Alerta>,
    pub perguntas_para_o_cliente: Vec<String>,
    pub pendencias: Vec<String>,
}

/// Todo o texto da explicação, para a conferência de números.
pub fn texto_da_explicacao(e: &Explicacao) -> String {
    let mut t = vec![e.resumo_executivo.clone()];
    t.extend(e.destaques.iter().flat_map(|d| [d.titulo.clone(), d.explicacao.clone()]));
    t.extend(e.alertas.iter().flat_map(|a| [a.titulo.clone(), a.detalhe.clone(), a.acao_sugerida.clone()]));
    t.extend(e.perguntas_para_o_cliente.iter().cloned());
    t.extend(e.pendencias.iter().cloned());
    t.join("\n")
}

/// Confere a explicação contra as métricas (os únicos números que ela pode citar).
pub fn conferir_explicacao(e: &Explicacao, m: &MetricasFechamento) -> crate::verificador::Conferencia {
    let mut refs = crate::verificador::Referencias::default();
    refs.adicionar_json(&serde_json::to_string(m).unwrap_or_default());
    crate::verificador::conferir(&texto_da_explicacao(e), &refs)
}

pub fn pct(f: f64) -> String {
    format!("{:.1}%", f * 100.0).replace('.', ",")
}

/// "2026-11" → "novembro de 2026".
pub fn competencia_por_extenso(c: &str) -> String {
    const MESES: [&str; 12] = [
        "janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro",
        "dezembro",
    ];
    match c.split_once('-').and_then(|(a, m)| Some((a, m.parse::<usize>().ok()?))) {
        Some((ano, mes)) if (1..=12).contains(&mes) => format!("{} de {ano}", MESES[mes - 1]),
        _ => c.to_string(),
    }
}

/// O que o fechamento do mês anterior já disse: base da memória entre meses.
/// Só títulos e perguntas (sem os números do mês passado, que não estão nas
/// métricas de agora e não poderiam ser citados).
#[derive(Debug, Clone, Default)]
pub struct Memoria {
    pub competencia: String,
    pub alertas: Vec<String>,
    pub perguntas: Vec<String>,
}

impl Memoria {
    pub fn mes(&self) -> String {
        competencia_por_extenso(&self.competencia)
    }
}

/// Modo regras: marca o que é recorrente em vez de repetir igual ao mês passado.
pub fn aplicar_memoria(e: &mut Explicacao, mem: &Memoria) {
    let mes = mem.mes();
    for a in &mut e.alertas {
        if mem.alertas.iter().any(|t| t == &a.titulo) {
            a.detalhe.push_str(&format!(" Ponto recorrente: já apontado no fechamento de {mes}."));
        }
    }
    for p in &mut e.perguntas_para_o_cliente {
        if mem.perguntas.iter().any(|q| q == p) {
            *p = format!("Retomando a pergunta de {mes}: {p}");
        }
    }
}

const SEM_PENDENCIA: &str = "Nenhuma pendência de qualidade de dados identificada.";

/// Valor da linha sem grupo da DRE, em módulo; 0 quando não há (ou é menos de meio centavo).
fn sem_grupo(m: &MetricasFechamento, grupo: &str) -> f64 {
    m.dre.iter().find(|l| l.grupo == grupo).map(|l| l.valor.abs()).filter(|v| *v >= 0.005).unwrap_or(0.0)
}

/// Receita ou despesa em conta sem grupo (ou lançamento sem categoria): está no resultado,
/// mas fora da receita bruta, dos custos e das despesas. O valor é o da própria linha da DRE.
pub fn pendencias_sem_grupo(m: &MetricasFechamento) -> Vec<String> {
    [
        ("nao_classificado_receita", "receita", "não está na receita bruta"),
        ("nao_classificado_despesa", "despesa", "não está em custos nem em despesas"),
    ]
    .into_iter()
    .filter_map(|(grupo, tipo, falta)| {
        let v = sem_grupo(m, grupo);
        (v > 0.0).then(|| format!("Escolher o grupo da DRE de {} de {tipo} sem grupo: o valor {falta}.", formatar_reais(v)))
    })
    .collect()
}

/// Põe as pendências de conta sem grupo no começo da lista, também quando a IA escreveu o texto.
pub fn garantir_sem_grupo(e: &mut Explicacao, m: &MetricasFechamento) {
    let faltam: Vec<String> = pendencias_sem_grupo(m).into_iter().filter(|p| !e.pendencias.contains(p)).collect();
    if !faltam.is_empty() {
        e.pendencias.retain(|p| p != SEM_PENDENCIA);
        e.pendencias.splice(0..0, faltam);
    }
}

/// Mês gerado com a confirmação de que não houve movimento.
pub fn marcar_sem_movimento(e: &mut Explicacao) {
    e.pendencias.retain(|p| p != SEM_PENDENCIA);
    e.pendencias.insert(0, "Nenhum lançamento no mês: gerado como mês sem movimento. Confirmar com o cliente antes de aprovar.".into());
}

/// Narrativa determinística a partir das métricas (modo offline).
pub fn explicacao_por_regras(nome_cliente: &str, m: &MetricasFechamento) -> Explicacao {
    let mut destaques = Vec::new();
    let mut alertas = Vec::new();
    let mut perguntas = Vec::new();
    let mut pendencias = pendencias_sem_grupo(m);

    let receita_bruta = m.dre.iter().find(|l| l.grupo == "receita_bruta");
    let var_receita = receita_bruta.and_then(|l| l.variacao_pct);
    let mut resumo = format!(
        "Em {}, {} teve receita de {} e despesas de {}, com {} de {} (margem de {}).",
        competencia_por_extenso(&m.competencia),
        nome_cliente,
        formatar_reais(m.receita),
        formatar_reais(m.despesa),
        if m.resultado >= 0.0 { "lucro" } else { "prejuízo" },
        formatar_reais(m.resultado.abs()),
        pct(m.margem)
    );
    // o total inclui o que ainda não tem grupo: sem dizer isso, o texto contradiz a DRE
    for (grupo, de, falta) in [("nao_classificado_receita", "Da receita", "na receita bruta"), ("nao_classificado_despesa", "Das despesas", "em custos nem em despesas")] {
        let v = sem_grupo(m, grupo);
        if v > 0.0 {
            resumo.push_str(&format!(" {de}, {} estão sem grupo da DRE e não aparecem {falta}.", formatar_reais(v)));
        }
    }
    if let Some(v) = var_receita {
        resumo.push_str(&format!(
            " A receita bruta {} {} em relação ao mês anterior.",
            if v >= 0.0 { "cresceu" } else { "caiu" },
            pct(v.abs())
        ));
    }
    resumo.push_str(&format!(
        " No caixa, entraram {} e saíram {} (saldo de {}).",
        formatar_reais(m.caixa.entradas),
        formatar_reais(m.caixa.saidas),
        formatar_reais(m.caixa.saldo)
    ));

    destaques.push(Destaque {
        titulo: "Resultado do mês".into(),
        explicacao: format!("Resultado de {} com margem de {}.", formatar_reais(m.resultado), pct(m.margem)),
    });
    if m.resultado < 0.0 {
        alertas.push(Alerta {
            severidade: Severidade::Alta,
            titulo: "Prejuízo no mês".into(),
            detalhe: format!("As despesas superaram a receita em {}.", formatar_reais(-m.resultado)),
            acao_sugerida: "Revisar com o cliente as maiores despesas e a política de preços.".into(),
        });
    }
    for d in &m.maiores_despesas {
        if let Some(v) = d.variacao_pct
            && v >= 0.5 && d.valor - d.anterior >= 1000.0 {
                alertas.push(Alerta {
                    severidade: if v >= 1.0 { Severidade::Alta } else { Severidade::Media },
                    titulo: format!("Aumento em {}", d.categoria),
                    detalhe: format!(
                        "{} passou de {} para {} (+{}).",
                        d.categoria,
                        formatar_reais(d.anterior),
                        formatar_reais(d.valor),
                        pct(v)
                    ),
                    acao_sugerida: "Confirmar se é gasto pontual, reclassificação ou erro de lançamento.".into(),
                });
                perguntas.push(format!(
                    "O que explica o aumento de {} em {} neste mês?",
                    pct(v),
                    d.categoria
                ));
            }
    }
    // concentração relevante só para clientes identificados (não "consumidor final")
    let identificado = |c: &str| !crate::util::normalizar_texto(c).starts_with("consumidor") && !c.starts_with("Sem cliente");
    if let Some(top) = m.concentracao_receita.iter().find(|c| identificado(&c.contraparte)) {
        if top.participacao >= 0.4 {
            alertas.push(Alerta {
                severidade: Severidade::Media,
                titulo: "Receita concentrada".into(),
                detalhe: format!("{} respondeu por {} da receita do mês.", top.contraparte, pct(top.participacao)),
                acao_sugerida: "Avaliar o risco de dependência e as condições comerciais com esse cliente.".into(),
            });
        }
        destaques.push(Destaque {
            titulo: "Principal cliente".into(),
            explicacao: format!("{}: {} ({} da receita).", top.contraparte, formatar_reais(top.valor), pct(top.participacao)),
        });
    }
    if m.a_receber_vencido.qtd > 0 {
        alertas.push(Alerta {
            severidade: if m.a_receber_vencido.valor > m.receita * 0.1 { Severidade::Alta } else { Severidade::Media },
            titulo: "Recebíveis vencidos".into(),
            detalhe: format!(
                "{} no fim do mês, somando {}.",
                qtd(m.a_receber_vencido.qtd, "título a receber vencido", "títulos a receber vencidos"),
                formatar_reais(m.a_receber_vencido.valor)
            ),
            acao_sugerida: "Acionar a cobrança e avaliar provisão para perdas.".into(),
        });
        perguntas.push("Os recebíveis vencidos já foram cobrados? Há previsão de recebimento?".into());
    }
    if m.a_pagar_vencido.qtd > 0 {
        alertas.push(Alerta {
            severidade: Severidade::Media,
            titulo: "Contas a pagar vencidas".into(),
            detalhe: format!(
                "{} ({}).",
                qtd(m.a_pagar_vencido.qtd, "título a pagar vencido", "títulos a pagar vencidos"),
                formatar_reais(m.a_pagar_vencido.valor)
            ),
            acao_sugerida: "Confirmar se foram pagos e não baixados, ou renegociar para evitar multa e juros.".into(),
        });
    }
    let nvr = &m.notas_vs_receita;
    if nvr.notas_saida > 0.0 && nvr.diferenca.abs() >= 100.0 {
        alertas.push(Alerta {
            severidade: Severidade::Alta,
            titulo: "NF de saída diferente da receita lançada".into(),
            detalhe: format!(
                "Notas emitidas somam {} e a receita bruta lançada, {} (diferença de {}).",
                formatar_reais(nvr.notas_saida),
                formatar_reais(nvr.receita_lancada),
                formatar_reais(nvr.diferenca)
            ),
            acao_sugerida: "Conferir notas sem lançamento financeiro (ou receitas sem nota) antes da apuração dos impostos.".into(),
        });
        perguntas.push("Há notas fiscais emitidas neste mês que ainda não foram lançadas no financeiro?".into());
    }
    let q = &m.qualidade;
    if q.sem_categoria > 0 {
        pendencias.push(format!("Classificar {} sem categoria.", qtd(q.sem_categoria, "lançamento", "lançamentos")));
    }
    if q.movimentos_nao_conciliados > 0 {
        pendencias.push(format!("Conciliar {} sem lançamento.", qtd(q.movimentos_nao_conciliados, "movimento bancário", "movimentos bancários")));
        perguntas.push("Pode enviar os comprovantes dos movimentos bancários não identificados?".into());
    }
    if q.duplicidades_suspeitas > 0 {
        pendencias.push(if q.duplicidades_suspeitas == 1 {
            "Verificar 1 possível lançamento duplicado.".to_string()
        } else {
            format!("Verificar {} possíveis lançamentos duplicados.", q.duplicidades_suspeitas)
        });
    }
    if pendencias.is_empty() {
        pendencias.push(SEM_PENDENCIA.into());
    }
    Explicacao { resumo_executivo: resumo, destaques, alertas, perguntas_para_o_cliente: perguntas, pendencias }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::metricas::{Caixa, LinhaDre, NotasVsReceita, Qualidade, Vencido};

    fn metricas(sem_grupo_receita: f64, sem_grupo_despesa: f64) -> MetricasFechamento {
        let linha = |g: &str, valor: f64| LinhaDre { grupo: g.into(), rotulo: g.into(), valor, anterior: 0.0, variacao_pct: None };
        MetricasFechamento {
            competencia: "2026-11".into(),
            receita: sem_grupo_receita,
            despesa: sem_grupo_despesa,
            dre: vec![linha("receita_bruta", 0.0), linha("nao_classificado_receita", sem_grupo_receita), linha("nao_classificado_despesa", sem_grupo_despesa)],
            resultado: sem_grupo_receita - sem_grupo_despesa,
            margem: 0.0,
            caixa: Caixa { entradas: 0.0, saidas: 0.0, saldo: 0.0 },
            a_receber_vencido: Vencido { valor: 0.0, qtd: 0 },
            a_pagar_vencido: Vencido { valor: 0.0, qtd: 0 },
            maiores_despesas: vec![],
            concentracao_receita: vec![],
            notas_vs_receita: NotasVsReceita { notas_saida: 0.0, receita_lancada: 0.0, diferenca: 0.0 },
            qualidade: Qualidade { sem_categoria: 0, movimentos_nao_conciliados: 0, duplicidades_suspeitas: 0 },
        }
    }

    #[test]
    fn conta_sem_grupo_vira_pendencia_com_o_valor() {
        let m = metricas(60_296.32, 1_250.0);
        let e = explicacao_por_regras("Studio Lume", &m);
        assert_eq!(e.pendencias, [
            "Escolher o grupo da DRE de R$ 60.296,32 de receita sem grupo: o valor não está na receita bruta.",
            "Escolher o grupo da DRE de R$ 1.250,00 de despesa sem grupo: o valor não está em custos nem em despesas.",
        ]);
        // o valor citado sai das métricas: a conferência de números passa
        assert!(conferir_explicacao(&e, &m).ok());
        // tudo com grupo: segue sem pendência
        assert_eq!(explicacao_por_regras("Studio Lume", &metricas(0.0, 0.0)).pendencias, [SEM_PENDENCIA]);
    }

    #[test]
    fn um_so_fica_no_singular() {
        let mut m = metricas(0.0, 0.0);
        (m.a_receber_vencido, m.a_pagar_vencido) = (Vencido { valor: 10.0, qtd: 1 }, Vencido { valor: 20.0, qtd: 1 });
        m.qualidade = Qualidade { sem_categoria: 1, movimentos_nao_conciliados: 1, duplicidades_suspeitas: 0 };
        let e = explicacao_por_regras("Studio Lume", &m);
        let alertas: Vec<&str> = e.alertas.iter().map(|a| a.detalhe.as_str()).collect();
        assert!(alertas.contains(&"1 título a receber vencido no fim do mês, somando R$ 10,00."), "{alertas:?}");
        assert!(alertas.contains(&"1 título a pagar vencido (R$ 20,00)."), "{alertas:?}");
        assert_eq!(e.pendencias, ["Classificar 1 lançamento sem categoria.", "Conciliar 1 movimento bancário sem lançamento."]);
    }

    #[test]
    fn resumo_diz_a_parte_sem_grupo() {
        let frase = "Da receita, R$ 60.296,32 estão sem grupo da DRE e não aparecem na receita bruta.";
        let m = metricas(60_296.32, 0.0);
        let e = explicacao_por_regras("Studio Lume", &m);
        assert!(e.resumo_executivo.contains(frase) && !e.resumo_executivo.contains("Das despesas"), "{}", e.resumo_executivo);
        assert!(conferir_explicacao(&e, &m).ok());
        // só uma parte sem grupo: o valor é o da parte, não o total
        let mut m = metricas(60_296.32, 1_250.0);
        m.receita = 100_000.0;
        let e = explicacao_por_regras("Studio Lume", &m);
        assert!(e.resumo_executivo.contains("receita de R$ 100.000,00") && e.resumo_executivo.contains(frase), "{}", e.resumo_executivo);
        assert!(e.resumo_executivo.contains("Das despesas, R$ 1.250,00 estão sem grupo da DRE e não aparecem em custos nem em despesas."));
        assert!(conferir_explicacao(&e, &m).ok());
        // tudo com grupo: o texto de antes
        assert!(!explicacao_por_regras("Studio Lume", &metricas(0.0, 0.0)).resumo_executivo.contains("sem grupo"));
    }

    #[test]
    fn texto_da_ia_tambem_recebe_a_pendencia() {
        let m = metricas(60_296.32, 0.0);
        let mut e = explicacao_por_regras("Studio Lume", &metricas(0.0, 0.0));
        e.pendencias.push("Pedir o contrato novo.".into());
        garantir_sem_grupo(&mut e, &m);
        garantir_sem_grupo(&mut e, &m);
        assert_eq!(e.pendencias.len(), 2, "não repete e tira o \"nenhuma pendência\": {:?}", e.pendencias);
        assert!(e.pendencias[0].contains("R$ 60.296,32"));
    }
}
