//! Explicação do fechamento: tipos, narrativa por regras (sem IA) e conferência
//! dos números citados. Puro, roda no servidor e no navegador.

use serde::{Deserialize, Serialize};

use crate::metricas::MetricasFechamento;
use crate::util::formatar_reais;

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

/// Narrativa determinística a partir das métricas (modo offline).
pub fn explicacao_por_regras(nome_cliente: &str, m: &MetricasFechamento) -> Explicacao {
    let mut destaques = Vec::new();
    let mut alertas = Vec::new();
    let mut perguntas = Vec::new();
    let mut pendencias = Vec::new();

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
                "{} títulos a receber vencidos no fim do mês, somando {}.",
                m.a_receber_vencido.qtd,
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
                "{} títulos a pagar vencidos ({}).",
                m.a_pagar_vencido.qtd,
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
        pendencias.push(format!("Classificar {} lançamentos sem categoria.", q.sem_categoria));
    }
    if q.movimentos_nao_conciliados > 0 {
        pendencias.push(format!("Conciliar {} movimentos bancários sem lançamento.", q.movimentos_nao_conciliados));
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
        pendencias.push("Nenhuma pendência de qualidade de dados identificada.".into());
    }
    Explicacao { resumo_executivo: resumo, destaques, alertas, perguntas_para_o_cliente: perguntas, pendencias }
}

