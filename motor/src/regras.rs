//! Fonte e validade das regras de cálculo (`docs/regras/regras.json`), dentro do binário.
//!
//! O mesmo arquivo vai para o servidor (`GET /api/regras`) e para o navegador (WebAssembly),
//! então os dois leem a mesma coisa. Aqui não se decide se a regra venceu: a tela compara
//! `vale_ate` com o `hoje` que vem junto, o mesmo relógio que o resto do sistema usa.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// O cadastro inteiro, como está em `docs/regras`.
pub const REGRAS_JSON: &str = include_str!("../../docs/regras/regras.json");

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Fonte {
    pub nome: String,
    pub url: String,
    /// `oficial`, `secundaria` ou `resumo_de_busca`.
    pub tipo: String,
}

/// O que a tela precisa de cada regra (o texto da regra fica no documento).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Regra {
    pub numero: u16,
    pub titulo: String,
    /// `lei`, `contabil`, `arquivo` ou `metodo`.
    pub tipo: String,
    /// `conferida`, `a_confirmar` ou `nao_se_aplica`.
    pub situacao: String,
    /// Último dia em que a regra serve sem revisão (AAAA-MM-DD).
    pub vale_ate: Option<String>,
    pub fontes: Vec<Fonte>,
}

#[derive(Deserialize)]
struct Cadastro {
    regras: Vec<Regra>,
}

/// As regras do cadastro, lidas uma vez.
pub fn regras() -> &'static [Regra] {
    static LIDAS: OnceLock<Vec<Regra>> = OnceLock::new();
    LIDAS.get_or_init(|| serde_json::from_str::<Cadastro>(REGRAS_JSON).map(|c| c.regras).unwrap_or_default())
}

/// Regras cuja validade pende de uma mudança que só alcança alguns casos, e quais. A tela só põe o
/// selo de regra vencida delas quando o resultado traz o número (`EstimativaDas::regras_afetadas`).
/// Quando o vigia renovar a regra, ou a dúvida passar a valer para todos, ela sai daqui.
pub const POR_RESULTADO: &[(u16, &str)] = &[
    (19, "a 6ª faixa (2027 e 2028) e a indústria (Anexo II) de 2027 em diante"),
    (44, "quem teve devolução de venda no mês ou nos 12 meses do RBT12"),
];

/// O que vai para a tela: o dia de hoje, as regras e quais regras cada fórmula usa.
#[derive(Debug, Clone, Serialize)]
pub struct Pacote {
    pub hoje: String,
    pub regras: &'static [Regra],
    pub formulas: BTreeMap<&'static str, &'static [u16]>,
    /// Regra → os casos que ela alcança (ver `POR_RESULTADO`).
    pub por_resultado: BTreeMap<u16, &'static str>,
}

pub fn pacote(hoje: &str) -> Pacote {
    let formulas = crate::formulas::FORMULAS.iter().filter(|f| !f.regras.is_empty()).map(|f| (f.id, f.regras)).collect();
    Pacote { hoje: hoje.to_string(), regras: regras(), formulas, por_resultado: POR_RESULTADO.iter().copied().collect() }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_o_cadastro_inteiro() {
        let total = serde_json::from_str::<serde_json::Value>(REGRAS_JSON).unwrap()["regras"].as_array().unwrap().len();
        assert!(total > 0);
        assert_eq!(regras().len(), total);
    }

    #[test]
    fn toda_regra_citada_numa_formula_existe() {
        for f in crate::formulas::FORMULAS {
            for n in f.regras {
                assert!(regras().iter().any(|r| r.numero == *n), "{}: regra {n} não está em docs/regras/regras.json", f.id);
            }
        }
    }

    #[test]
    fn pacote_leva_hoje_e_as_formulas_dos_impostos() {
        let p = pacote("2027-01-05");
        assert_eq!(p.hoje, "2027-01-05");
        for id in ["simples_das", "presumido_irpj_csll", "comparar_regimes", "inss_da_empresa", "reforma_das_ou_por_fora"] {
            assert!(p.formulas.get(id).is_some_and(|r| !r.is_empty()), "{id} sem regra");
        }
        assert!(!p.formulas.contains_key("receita"), "fórmula sem regra não vai no pacote");
        assert!(p.por_resultado[&19].contains("6ª faixa"));
        assert!(p.por_resultado[&44].contains("devolução"));
    }

    #[test]
    fn regra_por_resultado_existe_e_esta_no_das() {
        for (n, _) in POR_RESULTADO {
            assert!(regras().iter().any(|r| r.numero == *n), "regra {n} não está em docs/regras/regras.json");
            assert!(crate::formulas::FORMULAS.iter().any(|f| f.id == "simples_das" && f.regras.contains(n)), "regra {n} fora do DAS");
        }
    }
}
