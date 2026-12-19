//! Ponte do resultado: do mês anterior ao atual, quanto cada grupo da DRE
//! somou ou tirou. Em centavos inteiros: anterior + Σ efeitos = atual, exato.

use serde::{Deserialize, Serialize};

use crate::metricas::linhas_dre;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassoPonte {
    pub grupo: String,
    pub rotulo: String,
    /// Contribuição do grupo para o resultado (receita +, despesa −) em cada mês.
    pub anterior: f64,
    pub atual: f64,
    /// Quanto o grupo mudou o resultado: atual − anterior.
    pub efeito: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ponte {
    pub competencia: String,
    pub competencia_anterior: String,
    pub resultado_anterior: f64,
    pub resultado_atual: f64,
    /// Grupos com efeito diferente de zero, do maior efeito (em módulo) ao menor.
    pub passos: Vec<PassoPonte>,
    /// resultado anterior + Σ efeitos = resultado atual, ao centavo.
    pub confere: bool,
}

/// Monta a ponte a partir da contribuição de cada grupo (centavos; receita +, despesa −).
pub fn montar(competencia: &str, competencia_anterior: &str, atual: &[(String, i64)], anterior: &[(String, i64)]) -> Ponte {
    let valor = |v: &[(String, i64)], g: &str| v.iter().find(|(x, _)| x == g).map(|(_, c)| *c).unwrap_or(0);
    let mut passos: Vec<(PassoPonte, i64)> = linhas_dre()
        .into_iter()
        .filter_map(|(g, rot)| {
            let (a, b) = (valor(anterior, g), valor(atual, g));
            (a != b).then(|| {
                (PassoPonte { grupo: g.into(), rotulo: rot.into(), anterior: a as f64 / 100.0, atual: b as f64 / 100.0, efeito: (b - a) as f64 / 100.0 }, b - a)
            })
        })
        .collect();
    passos.sort_by_key(|(_, e)| -e.abs());
    let r_ant: i64 = anterior.iter().map(|(_, c)| c).sum();
    let r_atu: i64 = atual.iter().map(|(_, c)| c).sum();
    let soma_efeitos: i64 = passos.iter().map(|(_, e)| e).sum();
    Ponte {
        competencia: competencia.to_string(),
        competencia_anterior: competencia_anterior.to_string(),
        resultado_anterior: r_ant as f64 / 100.0,
        resultado_atual: r_atu as f64 / 100.0,
        confere: r_ant + soma_efeitos == r_atu,
        passos: passos.into_iter().map(|(p, _)| p).collect(),
    }
}
