//! Sinais da carteira: regras fixas sobre números do motor (nada de IA).

use serde::Serialize;

use crate::util::formatar_reais;

/// Margem abaixo da qual o mês pede atenção (fração).
pub const MARGEM_BAIXA: f64 = 0.05;
/// Vencidos a receber acima desta fração da receita do mês: atenção; acima de `VENCIDO_CRITICO`, crítico.
pub const VENCIDO_ATENCAO: f64 = 0.10;
pub const VENCIDO_CRITICO: f64 = 0.30;

#[derive(Debug, Clone, Serialize)]
pub struct Sinal {
    /// "critico" | "atencao"
    pub tom: &'static str,
    pub texto: String,
}

/// Regras da carteira, sem I/O (testáveis).
#[allow(clippy::too_many_arguments)]
pub fn sinais(
    competencia: &str,
    receita: f64,
    resultado: f64,
    margem: f64,
    vencido: f64,
    fechamento: Option<&str>,
    fontes: &[(&str, String)],
    pendencias: i64,
) -> Vec<Sinal> {
    let mut v = Vec::new();
    let mes = crate::util::parse_competencia(competencia).map(|(a, m)| format!("{m:02}/{a}")).unwrap_or_default();
    if resultado < 0.0 {
        v.push(Sinal { tom: "critico", texto: format!("Prejuízo de {} em {mes}", formatar_reais(-resultado)) });
    } else if receita > 0.0 && margem < MARGEM_BAIXA {
        v.push(Sinal { tom: "atencao", texto: format!("Margem de {:.1}% em {mes}", margem * 100.0).replace('.', ",") });
    }
    if receita > 0.0 && vencido / receita > VENCIDO_ATENCAO {
        let tom = if vencido / receita > VENCIDO_CRITICO { "critico" } else { "atencao" };
        v.push(Sinal { tom, texto: format!("{} a receber vencido", formatar_reais(vencido)) });
    }
    for (estado, nome) in fontes {
        match *estado {
            "com_erro" => v.push(Sinal { tom: "critico", texto: format!("Fonte com erro: {nome}") }),
            "desatualizada" => v.push(Sinal { tom: "atencao", texto: format!("Fonte desatualizada: {nome}") }),
            _ => {}
        }
    }
    match fechamento {
        None => v.push(Sinal { tom: "atencao", texto: format!("Fechamento de {mes} não gerado") }),
        Some("rascunho") => v.push(Sinal { tom: "atencao", texto: format!("Fechamento de {mes} aguardando revisão") }),
        _ => {}
    }
    if pendencias > 0 {
        let texto = if pendencias == 1 { "1 pendência de dados (sem categoria ou não conciliada)".to_string() } else { format!("{pendencias} pendências de dados (sem categoria ou não conciliadas)") };
        v.push(Sinal { tom: "atencao", texto });
    }
    v.sort_by_key(|s| if s.tom == "critico" { 0 } else { 1 });
    v
}

