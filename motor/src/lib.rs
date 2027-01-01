//! Motor de cálculo da Ledvia.
//!
//! Toda conta do produto mora aqui, em funções puras: DRE, fechamento,
//! FP&A, Simples Nacional, cenários, calculadora e o verificador que confere
//! cada número que a IA escreve. Sem banco e sem relógio, o mesmo código roda
//! no servidor (o crate `dados` lê a base e chama o motor) e no navegador
//! (compilado para WebAssembly, sobre o livro lido de uma planilha).
//!
//! A IA nunca calcula: ela lê, classifica e explica o que sai daqui.

pub mod avisos;
pub mod calculadora;
pub mod carteira;
pub mod benchmark;
pub mod caixa;
pub mod calendario;
pub mod causas;
pub mod classificar;
pub mod comparar;
pub mod contabil;
pub mod diario;
pub mod dominio;
pub mod explicacao;
pub mod fiscal;
pub mod afetados;
pub mod formulas;
pub mod fpa;
pub mod livro;
pub mod metricas;
pub mod obrigacoes;
pub mod planilha;
pub mod ponte;
pub mod mei;
pub mod presumido;
pub mod reforma;
pub mod regras;
pub mod regras_ia;
pub mod respostas;
pub mod resumo_folha;
pub mod segregacao;
pub mod simples;
pub mod oportunidades;
pub mod pgdas;
pub mod simulacao;
pub mod transicao;
pub mod util;
pub mod verificador;

#[cfg(all(target_arch = "wasm32", feature = "interface-wasm"))]
mod wasm;
