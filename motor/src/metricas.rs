//! Tipos e fórmulas do painel e do fechamento mensal (formato do contrato da API).
//! A IA nunca calcula números: ela só explica o que sai daqui.
//!
//! Convenção: `margem`, `variacao_pct` e `participacao` são FRAÇÕES
//! (0.12 = 12%). `variacao_pct` é `null` quando o valor anterior é zero.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::classificar::{GRUPOS_DRE, rotulo_grupo, sinal_da_linha};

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

/// Os números do mês na base de hoje, em centavos, para comparar com os do mês aprovado.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BaseDoMes {
    /// Linha da DRE → (líquido, bruto). Líquido é o de hoje: o estorno abate a linha. Bruto é como
    /// era antes desta regra: o estorno somava.
    pub linhas: BTreeMap<String, (i64, i64)>,
    pub entradas: i64,
    pub saidas: i64,
    /// Transferência entre contas da empresa, já fora de entradas e saídas (antes desta regra, dentro).
    pub entre_contas: i64,
}

impl BaseDoMes {
    pub fn somar(&mut self, linha: &str, receita: bool, centavos: i64) {
        let contribuicao = if receita { centavos } else { -centavos };
        let e = self.linhas.entry(linha.to_string()).or_default();
        *e = (e.0 + sinal_da_linha(linha) * contribuicao, e.1 + centavos);
    }

    /// Alguma linha da DRE ou o resultado aprovado não é mais o da base? Mês aprovado antes de o
    /// estorno abater a linha guarda o valor bruto: vale um dos dois, para não avisar à toa.
    pub fn dre_mudou(&self, resultado: f64, dre: &[(&str, f64)]) -> bool {
        let centavos = |v: f64| (v * 100.0).round() as i64;
        let hoje: i64 = self.linhas.iter().map(|(g, (v, _))| sinal_da_linha(g) * v).sum();
        let gravada = |g: &str| dre.iter().find(|(x, _)| *x == g).map_or(0, |(_, v)| centavos(*v));
        hoje != centavos(resultado)
            || linhas_dre().iter().any(|(g, _)| {
                let (liquido, bruto) = self.linhas.get(*g).copied().unwrap_or_default();
                let v = gravada(g);
                v != liquido && v != bruto
            })
    }

    /// O que mudou na base depois da aprovação, dado o que ficou gravado (`metricas` do fechamento).
    pub fn mudou_depois(&self, gravadas: &serde_json::Value) -> MudouDepois {
        let v = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0);
        let dre: Vec<(&str, f64)> = gravadas["dre"].as_array().into_iter().flatten().map(|l| (l["grupo"].as_str().unwrap_or_default(), v(&l["valor"]))).collect();
        let caixa = |k: &str| (v(&gravadas["caixa"][k]) * 100.0).round() as i64;
        let (gravado, hoje) = ((caixa("entradas"), caixa("saidas")), (self.entradas, self.saidas));
        MudouDepois {
            dre: self.dre_mudou(v(&gravadas["resultado"]), &dre),
            caixa: gravado != hoje && gravado != (hoje.0 + self.entre_contas, hoje.1 + self.entre_contas),
        }
    }
}

/// Mês aprovado: a base mudou depois?
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct MudouDepois {
    /// O resultado ou alguma linha da DRE.
    pub dre: bool,
    /// Entradas ou saídas de caixa.
    pub caixa: bool,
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


#[cfg(test)]
mod testes_mudou {
    use super::*;
    use serde_json::json;

    #[test]
    fn mudou_depois_olha_as_linhas_e_tolera_a_regra_antiga() {
        let mut b = BaseDoMes { entradas: 90_000, saidas: 10_000, entre_contas: 5_000, ..Default::default() };
        b.somar("receita_bruta", true, 100_000);
        b.somar("receita_bruta", false, 10_000);
        b.somar("custos", false, 30_000);
        let m = |receita: f64, custos: f64, despesas: f64, resultado: f64, e: f64, s: f64| {
            json!({"resultado": resultado, "caixa": {"entradas": e, "saidas": s},
                   "dre": [{"grupo": "receita_bruta", "valor": receita}, {"grupo": "custos", "valor": custos}, {"grupo": "despesas_operacionais", "valor": despesas}]})
        };
        let nada = MudouDepois { dre: false, caixa: false };
        assert_eq!(b.mudou_depois(&m(900.0, 300.0, 0.0, 600.0, 900.0, 100.0)), nada);
        assert_eq!(b.mudou_depois(&m(1100.0, 300.0, 0.0, 600.0, 950.0, 150.0)), nada, "aprovado pelas regras antigas");
        assert_eq!(b.mudou_depois(&m(900.0, 100.0, 200.0, 600.0, 900.0, 100.0)), MudouDepois { dre: true, caixa: false }, "conta trocou de linha");
        assert_eq!(b.mudou_depois(&m(900.0, 300.0, 0.0, 500.0, 900.0, 120.0)), MudouDepois { dre: true, caixa: true });
    }
}
