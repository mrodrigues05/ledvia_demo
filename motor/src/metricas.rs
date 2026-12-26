//! Tipos e fórmulas do painel e do fechamento mensal (formato do contrato da API).
//! A IA nunca calcula números: ela só explica o que sai daqui.
//!
//! Convenção: `margem`, `variacao_pct` e `participacao` são FRAÇÕES
//! (0.12 = 12%). `variacao_pct` é `null` quando o valor anterior é zero.

use serde::{Deserialize, Serialize};

use crate::classificar::{GRUPOS_DRE, rotulo_grupo};

/// Grupos que entram no resultado com sinal positivo (os demais, negativo).
/// O resultado é calculado por tipo (receita − despesa), o que também cobre
/// categorias não classificadas.
/// Linhas da DRE no fechamento: os grupos do plano, com "não classificado"
/// separado em receitas e despesas (para não somar sinais opostos).
pub fn linhas_dre() -> Vec<(&'static str, &'static str)> {
    GRUPOS_DRE
        .iter()
        .filter(|(g, _)| *g != "nao_classificado")
        .map(|(g, _)| (*g, rotulo_grupo(g)))
        .chain([
            ("nao_classificado_receita", "Receitas não classificadas"),
            ("nao_classificado_despesa", "Despesas não classificadas"),
        ])
        .collect()
}

/// Seis casas: a tela mostra uma casa de porcentagem, e quatro casas aqui
/// arredondariam duas vezes (0,03546 → 0,0355 → "3,6%" em vez de "3,5%").
pub fn arred6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

pub fn fracao(parte: f64, total: f64) -> f64 {
    if total.abs() < 0.005 { 0.0 } else { arred6(parte / total) }
}

pub fn variacao(atual: f64, anterior: f64) -> Option<f64> {
    if anterior.abs() < 0.005 { None } else { Some(arred6((atual - anterior) / anterior.abs())) }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PontoSerie {
    pub competencia: String,
    pub receita: f64,
    pub despesa: f64,
    pub resultado: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualidadeResumo {
    pub sem_categoria: i64,
    pub movimentos_nao_conciliados: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resumo {
    pub competencia: String,
    pub receita: f64,
    pub despesa: f64,
    pub resultado: f64,
    pub margem: f64,
    pub caixa_entradas: f64,
    pub caixa_saidas: f64,
    pub a_receber_vencido: f64,
    pub a_pagar_vencido: f64,
    pub serie: Vec<PontoSerie>,
    pub qualidade: QualidadeResumo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinhaDre {
    pub grupo: String,
    pub rotulo: String,
    pub valor: f64,
    pub anterior: f64,
    pub variacao_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Caixa {
    pub entradas: f64,
    pub saidas: f64,
    pub saldo: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vencido {
    pub valor: f64,
    pub qtd: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DespesaCategoria {
    pub categoria: String,
    pub valor: f64,
    pub anterior: f64,
    pub variacao_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Concentracao {
    pub contraparte: String,
    pub valor: f64,
    pub participacao: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotasVsReceita {
    pub notas_saida: f64,
    pub receita_lancada: f64,
    pub diferenca: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Qualidade {
    pub sem_categoria: i64,
    pub movimentos_nao_conciliados: i64,
    pub duplicidades_suspeitas: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricasFechamento {
    pub competencia: String,
    pub receita: f64,
    pub despesa: f64,
    pub dre: Vec<LinhaDre>,
    pub resultado: f64,
    pub margem: f64,
    pub caixa: Caixa,
    pub a_receber_vencido: Vencido,
    pub a_pagar_vencido: Vencido,
    pub maiores_despesas: Vec<DespesaCategoria>,
    pub concentracao_receita: Vec<Concentracao>,
    pub notas_vs_receita: NotasVsReceita,
    pub qualidade: Qualidade,
}

