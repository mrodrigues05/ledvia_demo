//! Livro em memória: os lançamentos de UMA empresa (lidos de uma planilha,
//! por exemplo) e todas as contas do produto sobre eles, com as MESMAS regras
//! do servidor (que faz as somas em SQL sobre o agregado mensal):
//!
//! - DRE por competência (data de competência), sem cancelados e sem o grupo
//!   não operacional; categoria sem grupo vira "não classificado" separado em
//!   receita e despesa;
//! - caixa pelo pagamento (quitados, na data de pagamento);
//! - vencidos e em aberto pela data de vencimento/pagamento;
//! - somas em centavos inteiros.
//!
//! O teste de paridade em `dados` carrega a demo no banco, monta o livro com
//! os mesmos lançamentos e confere que cada número sai igual nos dois lados.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::classificar::{classificar, sinal_da_linha};
use crate::fpa::{self, InsumosFpa, LeituraFpa};
use crate::metricas::{
    Caixa, Concentracao, DespesaCategoria, LinhaDre, MetricasFechamento, NotasVsReceita, PontoSerie, Qualidade, QualidadeResumo, Resumo, fracao,
    linhas_dre, variacao,
};
use crate::ponte::Ponte;
use crate::simples::{EstimativaDas, FolhaDas, InsumosDas, e_devolucao_de_venda, janela_12m};
use crate::simulacao::{Cenario, Simulacao};
use crate::util::{arred2, competencia_anterior, fim_do_mes, parse_competencia, somar_meses};

fn status_padrao() -> String {
    "quitado".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Lancamento {
    pub id: i64,
    /// "receita" ou "despesa".
    pub tipo: String,
    /// AAAA-MM-DD.
    pub data_competencia: String,
    #[serde(default)]
    pub data_vencimento: Option<String>,
    #[serde(default)]
    pub data_pagamento: Option<String>,
    /// Valor em centavos, sempre positivo (o tipo dá o sinal).
    pub centavos: i64,
    #[serde(default)]
    pub centavos_pagos: Option<i64>,
    /// "quitado", "aberto" ou "cancelado".
    #[serde(default = "status_padrao")]
    pub status: String,
    #[serde(default)]
    pub descricao: Option<String>,
    #[serde(default)]
    pub categoria: Option<String>,
    #[serde(default)]
    pub contraparte: Option<String>,
    /// Nome da fonte (o arquivo, por exemplo).
    #[serde(default)]
    pub fonte: String,
    /// Onde estava na fonte ("Aba Caixa · linha 12").
    #[serde(default)]
    pub local: Option<String>,
    /// O registro exatamente como veio da fonte (cabeçalho → célula).
    #[serde(default)]
    pub bruto: Option<serde_json::Value>,
    /// Conta bancária do pagamento (nome), para a contabilidade.
    #[serde(default)]
    pub conta_bancaria: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Empresa {
    pub nome: String,
    #[serde(default)]
    pub regime_tributario: Option<String>,
    #[serde(default)]
    pub anexo_simples: Option<String>,
    #[serde(default)]
    pub fator_r: bool,
    /// Atividades no Lucro Presumido e a parte da receita de cada uma.
    #[serde(default)]
    pub atividades_presumido: Vec<crate::presumido::Parte>,
    /// O que o escritório informou para comparar o Simples com o Lucro Presumido.
    #[serde(default)]
    pub comparacao_regimes: crate::comparar::Informado,
    /// Só para a comparação perguntar pela desoneração da folha; nunca a deduz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cnae: Option<String>,
    /// Data de abertura (AAAA-MM-DD), para o RBT12 do 1º ano de atividade.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_abertura: Option<String>,
    /// Atividade do MEI (DAS fixo).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atividade_mei: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Livro {
    pub empresa: Empresa,
    pub lancamentos: Vec<Lancamento>,
    /// Grupo da DRE de cada categoria (classificação confirmada ou corrigida).
    /// Categoria ausente daqui é classificada pelas regras de palavras-chave.
    #[serde(default)]
    pub grupos: HashMap<String, String>,
    /// O mesmo, separado por tipo ("receita" | "despesa"): "Juros" recebidos e pagos são contas
    /// diferentes. Vale antes de `grupos`; o servidor preenche do plano de contas.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub grupos_do_tipo: HashMap<String, HashMap<String, String>>,
    /// Saldo de caixa no início do primeiro mês, em centavos (habilita caixa e fôlego).
    #[serde(default)]
    pub saldo_inicial: Option<i64>,
    /// Orçamento manual por competência e grupo.
    #[serde(default)]
    pub orcamentos: HashMap<String, HashMap<String, f64>>,
    /// DRE congelada dos fechamentos revisados, por competência.
    #[serde(default)]
    pub revisados: HashMap<String, HashMap<String, f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinhaRecibo {
    pub id: i64,
    pub data_competencia: String,
    pub descricao: Option<String>,
    pub contraparte: Option<String>,
    pub categoria: Option<String>,
    pub tipo: String,
    pub valor: f64,
    pub status: String,
    pub fonte: String,
    pub fonte_tipo: String,
    pub bruto_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recibo {
    pub competencia: String,
    pub grupo: String,
    pub rotulo: String,
    pub formula: String,
    pub total: f64,
    pub qtd: i64,
    pub confere: bool,
    pub lancamentos: Vec<LinhaRecibo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Origem {
    pub lancamento: LinhaRecibo,
    pub entidade: Option<String>,
    pub id_externo: Option<String>,
    pub payload: Option<serde_json::Value>,
    pub recebido_em: Option<String>,
    pub ingestao_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContaPlano {
    pub categoria: String,
    pub tipo: String,
    pub grupo: String,
    /// "manual" (confirmada/corrigida) ou "regra" (palavras-chave).
    pub origem: String,
    pub qtd: i64,
    pub total: f64,
}

/// Uma linha de consulta agregada (para o assistente).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agregado {
    pub chave: String,
    pub qtd: i64,
    pub total: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Filtro {
    /// Competência inicial e final (AAAA-MM), inclusive.
    #[serde(default)]
    pub de: Option<String>,
    #[serde(default)]
    pub ate: Option<String>,
    #[serde(default)]
    pub tipo: Option<String>,
    #[serde(default)]
    pub grupo: Option<String>,
    /// Trecho procurado na descrição, categoria ou contraparte (sem acento, sem caixa).
    #[serde(default)]
    pub texto: Option<String>,
}

fn competencia(data: &str) -> &str {
    data.get(..7).unwrap_or(data)
}

fn reais(c: i64) -> f64 {
    c as f64 / 100.0
}

/// A conta do recibo dita para quem lê a tela (a fórmula técnica fica em `formulas`).
pub fn conta_do_recibo(grupo: &str) -> &'static str {
    match grupo {
        "receita" | "despesa" => "Soma dos lançamentos do mês, pela data de competência. Cancelados e transferências ficam de fora.",
        _ => "Soma dos lançamentos desta linha no mês, pela data de competência. O estorno abate; cancelados ficam de fora.",
    }
}

impl Livro {
    fn ativos(&self) -> impl Iterator<Item = &Lancamento> {
        self.lancamentos.iter().filter(|l| l.status != "cancelado")
    }

    /// Grupo da DRE da categoria (None = sem categoria).
    pub fn grupo_da_categoria(&self, categoria: Option<&str>, tipo: &str) -> String {
        match categoria {
            None => "nao_classificado".into(),
            Some(c) => self
                .grupos_do_tipo
                .get(tipo)
                .and_then(|g| g.get(c))
                .or_else(|| self.grupos.get(c))
                // estorno: o lançamento tem o tipo contrário ao da conta em que foi lançado
                .or_else(|| self.grupos_do_tipo.get(if tipo == "receita" { "despesa" } else { "receita" }).and_then(|g| g.get(c)))
                .cloned()
                .unwrap_or_else(|| classificar(c, tipo).to_string()),
        }
    }

    /// Linha da DRE do lançamento ("nao_classificado_receita|despesa" para sem grupo).
    fn linha(&self, l: &Lancamento) -> String {
        let g = self.grupo_da_categoria(l.categoria.as_deref(), &l.tipo);
        if g == "nao_classificado" { format!("nao_classificado_{}", l.tipo) } else { g }
    }

    fn operacional(&self, l: &Lancamento) -> bool {
        self.grupo_da_categoria(l.categoria.as_deref(), &l.tipo) != "nao_operacional"
    }

    fn do_mes<'a>(&'a self, comp: &'a str) -> impl Iterator<Item = &'a Lancamento> + 'a {
        self.ativos().filter(move |l| competencia(&l.data_competencia) == comp)
    }

    /// Competências com lançamentos, em ordem.
    pub fn competencias(&self) -> Vec<String> {
        self.ativos().map(|l| competencia(&l.data_competencia).to_string()).collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// Último mês FECHADO com dados (anterior ao mês de `hoje`); sem isso, o último com dados.
    pub fn competencia_padrao(&self, hoje: &str) -> String {
        let atual = competencia(hoje);
        let comps = self.competencias();
        comps
            .iter()
            .rev()
            .find(|c| c.as_str() < atual)
            .or(comps.last())
            .cloned()
            .unwrap_or_else(|| atual.to_string())
    }

    /// Contribuição de cada linha da DRE ao resultado (centavos; receita +, despesa −).
    pub fn contribuicoes(&self, comp: &str) -> Vec<(String, i64)> {
        let mut m: BTreeMap<String, i64> = BTreeMap::new();
        for l in self.do_mes(comp).filter(|l| self.operacional(l)) {
            *m.entry(self.linha(l)).or_default() += if l.tipo == "receita" { l.centavos } else { -l.centavos };
        }
        m.into_iter().collect()
    }

    /// DRE do mês por linha, em reais. O estorno abate a linha (mesma regra do servidor).
    pub fn dre_mes(&self, comp: &str) -> Vec<(String, f64)> {
        self.contribuicoes(comp)
            .into_iter()
            .map(|(g, c)| {
                let v = sinal_da_linha(&g) * c;
                (g, reais(v))
            })
            .collect()
    }

    fn receita_despesa_c(&self, comp: &str) -> (i64, i64) {
        let (mut r, mut d) = (0, 0);
        for l in self.do_mes(comp).filter(|l| self.operacional(l)) {
            if l.tipo == "receita" { r += l.centavos } else { d += l.centavos }
        }
        (r, d)
    }

    /// Os números do mês na base de hoje, para comparar com os do mês aprovado.
    pub fn base_do_mes(&self, comp: &str) -> crate::metricas::BaseDoMes {
        let (entradas, saidas, entre_contas) = self.caixa_c(comp);
        let mut b = crate::metricas::BaseDoMes { entradas, saidas, entre_contas, ..Default::default() };
        for l in self.do_mes(comp).filter(|l| self.operacional(l)) {
            b.somar(&self.linha(l), l.tipo == "receita", l.centavos);
        }
        b
    }

    /// Transferência entre contas da empresa: conta fora do resultado com "transferência" no nome.
    fn transferencia(&self, l: &Lancamento) -> bool {
        !self.operacional(l) && l.categoria.as_deref().is_some_and(|c| crate::util::normalizar_texto(c).contains("transfer"))
    }

    /// (entradas, saídas, transferido entre contas): entradas e saídas do mês, sem a transferência entre contas da empresa. Desconta dos dois lados
    /// só o que aparece nos dois (a menor das pontas): o saldo não muda e ponta sem par continua contando.
    fn caixa_c(&self, comp: &str) -> (i64, i64, i64) {
        let (mut e, mut s) = (0, 0);
        let (mut te, mut ts) = (0, 0);
        for l in self.lancamentos.iter().filter(|l| l.status == "quitado") {
            let Some(p) = l.data_pagamento.as_deref() else { continue };
            if competencia(p) != comp {
                continue;
            }
            let v = l.centavos_pagos.unwrap_or(l.centavos);
            let transferencia = self.transferencia(l);
            if l.tipo == "receita" {
                e += v;
                te += if transferencia { v } else { 0 };
            } else {
                s += v;
                ts += if transferencia { v } else { 0 };
            }
        }
        let entre_contas = te.min(ts);
        (e - entre_contas, s - entre_contas, entre_contas)
    }

    /// Vencidos na referência (fim do mês, ou hoje se o mês está em curso).
    fn vencidos(&self, comp: &str, tipo: &str, hoje: &str) -> (f64, i64) {
        let fim = fim_do_mes(comp).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
        let fim = if hoje < fim.as_str() { hoje.to_string() } else { fim };
        let (mut v, mut q) = (0i64, 0i64);
        for l in self.ativos().filter(|l| l.tipo == tipo) {
            let Some(venc) = l.data_vencimento.as_deref() else { continue };
            let aberto = match l.data_pagamento.as_deref() {
                None => true,
                Some(p) => p > fim.as_str(),
            };
            if venc < fim.as_str() && aberto {
                v += l.centavos;
                q += 1;
            }
        }
        (reais(v), q)
    }

    fn sem_categoria(&self, comp: &str) -> i64 {
        self.do_mes(comp).filter(|l| l.categoria.is_none()).count() as i64
    }

    fn duplicidades(&self, comp: &str) -> i64 {
        let mut m: HashMap<(&str, i64, &str, &str, &str), i64> = HashMap::new();
        for l in self.do_mes(comp) {
            *m.entry((&l.tipo, l.centavos, &l.data_competencia, l.contraparte.as_deref().unwrap_or(""), l.descricao.as_deref().unwrap_or("")))
                .or_default() += 1;
        }
        m.values().filter(|n| **n > 1).map(|n| n - 1).sum()
    }

    /// (competência, receita, despesa) dos meses com dados de `ate − meses + 1` a `ate`.
    pub fn serie_mensal(&self, ate: &str, meses: usize) -> Vec<(String, f64, f64)> {
        let inicio = somar_meses(ate, 1 - meses as i32).unwrap_or_default();
        let mut m: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for l in self.ativos().filter(|l| self.operacional(l)) {
            let c = competencia(&l.data_competencia);
            if c < inicio.as_str() || c > ate {
                continue;
            }
            let e = m.entry(c.to_string()).or_default();
            if l.tipo == "receita" { e.0 += l.centavos } else { e.1 += l.centavos }
        }
        m.into_iter().map(|(c, (r, d))| (c, reais(r), reais(d))).collect()
    }

    pub fn resumo(&self, comp: Option<&str>, hoje: &str) -> Resumo {
        let comp = comp.map(str::to_string).unwrap_or_else(|| self.competencia_padrao(hoje));
        let (r, d) = self.receita_despesa_c(&comp);
        let (receita, despesa) = (reais(r), reais(d));
        let resultado = arred2(receita - despesa);
        let (e, s, _) = self.caixa_c(&comp);
        let serie = self.serie_mensal(&comp, 12);
        Resumo {
            receita,
            despesa,
            resultado,
            margem: fracao(resultado, receita),
            caixa_entradas: reais(e),
            caixa_saidas: reais(s),
            a_receber_vencido: self.vencidos(&comp, "receita", hoje).0,
            a_pagar_vencido: self.vencidos(&comp, "despesa", hoje).0,
            serie: serie.into_iter().map(|(c, r, d)| PontoSerie { competencia: c, receita: r, despesa: d, resultado: arred2(r - d) }).collect(),
            qualidade: QualidadeResumo { sem_categoria: self.sem_categoria(&comp), movimentos_nao_conciliados: 0 },
            competencia: comp,
        }
    }

    fn despesas_por_categoria(&self, comp: &str) -> Vec<(String, f64)> {
        let mut m: HashMap<String, i64> = HashMap::new();
        for l in self.do_mes(comp).filter(|l| l.tipo == "despesa" && self.operacional(l)) {
            *m.entry(l.categoria.clone().unwrap_or_else(|| "Sem categoria".into())).or_default() += l.centavos;
        }
        let mut v: Vec<(String, i64)> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.into_iter().map(|(c, x)| (c, reais(x))).collect()
    }

    pub fn fechamento(&self, comp: &str, hoje: &str) -> MetricasFechamento {
        let anterior_c = competencia_anterior(comp).unwrap_or_default();
        let atual = self.dre_mes(comp);
        let anterior = self.dre_mes(&anterior_c);
        let valor_de = |v: &[(String, f64)], g: &str| v.iter().find(|(x, _)| x == g).map(|(_, v)| *v).unwrap_or(0.0);
        let dre = linhas_dre()
            .into_iter()
            .filter_map(|(g, rotulo)| {
                let (a, b) = (valor_de(&atual, g), valor_de(&anterior, g));
                (a != 0.0 || b != 0.0 || g == "receita_bruta").then(|| LinhaDre {
                    grupo: g.to_string(),
                    rotulo: rotulo.to_string(),
                    valor: arred2(a),
                    anterior: arred2(b),
                    variacao_pct: variacao(a, b),
                })
            })
            .collect();
        let (r, d) = self.receita_despesa_c(comp);
        let (receita, despesa) = (reais(r), reais(d));
        let resultado = arred2(receita - despesa);
        let (e, s, _) = self.caixa_c(comp);
        let (rv, rq) = self.vencidos(comp, "receita", hoje);
        let (pv, pq) = self.vencidos(comp, "despesa", hoje);
        let desp_atual = self.despesas_por_categoria(comp);
        let desp_ant = self.despesas_por_categoria(&anterior_c);
        let maiores_despesas = desp_atual
            .iter()
            .take(5)
            .map(|(c, v)| {
                let a = valor_de(&desp_ant, c);
                DespesaCategoria { categoria: c.clone(), valor: *v, anterior: arred2(a), variacao_pct: variacao(*v, a) }
            })
            .collect();
        let mut conc: HashMap<String, i64> = HashMap::new();
        for l in self.do_mes(comp).filter(|l| l.tipo == "receita" && self.operacional(l)) {
            *conc.entry(l.contraparte.clone().unwrap_or_else(|| "Sem cliente identificado".into())).or_default() += l.centavos;
        }
        let mut conc: Vec<(String, i64)> = conc.into_iter().collect();
        conc.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let concentracao_receita =
            conc.into_iter().take(5).map(|(c, v)| Concentracao { contraparte: c, valor: reais(v), participacao: fracao(reais(v), receita) }).collect();
        let receita_bruta = arred2(valor_de(&atual, "receita_bruta"));
        MetricasFechamento {
            competencia: comp.to_string(),
            receita,
            despesa,
            dre,
            resultado,
            margem: fracao(resultado, receita),
            caixa: Caixa { entradas: reais(e), saidas: reais(s), saldo: reais(e - s) },
            a_receber_vencido: crate::metricas::Vencido { valor: rv, qtd: rq },
            a_pagar_vencido: crate::metricas::Vencido { valor: pv, qtd: pq },
            maiores_despesas,
            concentracao_receita,
            // planilha não traz notas fiscais: sem comparação
            notas_vs_receita: NotasVsReceita { notas_saida: 0.0, receita_lancada: receita_bruta, diferenca: arred2(-receita_bruta) },
            qualidade: Qualidade {
                sem_categoria: self.sem_categoria(comp),
                movimentos_nao_conciliados: 0,
                duplicidades_suspeitas: self.duplicidades(comp),
            },
        }
    }

    /// DRE somada numa janela de meses que TERMINA em `ate`, e quantos meses tinham dados.
    fn dre_janela(&self, ate: &str, meses: usize) -> (HashMap<String, f64>, usize) {
        let mut soma: HashMap<String, f64> = HashMap::new();
        let mut com_dados = 0;
        for k in 0..meses as i32 {
            let Some(c) = somar_meses(ate, -k) else { continue };
            let linhas = self.dre_mes(&c);
            if !linhas.is_empty() {
                com_dados += 1;
            }
            for (g, v) in linhas {
                *soma.entry(g).or_default() += v;
            }
        }
        (soma, com_dados)
    }

    fn em_aberto(&self, tipo: &str, data: &str) -> f64 {
        reais(
            self.ativos()
                .filter(|l| l.tipo == tipo && l.data_competencia.as_str() <= data)
                .filter(|l| match l.data_pagamento.as_deref() {
                    None => true,
                    Some(p) => p > data,
                })
                .map(|l| l.centavos)
                .sum(),
        )
    }

    /// Saldo de caixa no fim de cada mês (precisa do saldo inicial).
    fn saldos_fim_de_mes(&self, meses: &[String]) -> Vec<Option<f64>> {
        let Some(inicial) = self.saldo_inicial else { return vec![None; meses.len()] };
        meses
            .iter()
            .map(|m| {
                let fim = somar_meses(m, 1).map(|p| format!("{p}-01")).unwrap_or_default();
                let mut s = inicial;
                for l in self.lancamentos.iter().filter(|l| l.status == "quitado") {
                    if let Some(p) = l.data_pagamento.as_deref()
                        && p < fim.as_str()
                    {
                        let v = l.centavos_pagos.unwrap_or(l.centavos);
                        s += if l.tipo == "receita" { v } else { -v };
                    }
                }
                Some(reais(s))
            })
            .collect()
    }

    pub fn fpa(&self, comp: &str) -> LeituraFpa {
        let fim = fim_do_mes(comp).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
        let (realizado, realizado_origem) = match self.revisados.get(comp) {
            Some(r) => (r.clone(), "fechamento_revisado"),
            None => (self.dre_mes(comp).into_iter().collect::<HashMap<_, _>>(), "base"),
        };
        let (orcado, orcamento_origem) = match self.orcamentos.get(comp).filter(|o| !o.is_empty()) {
            Some(o) => (o.clone(), "manual"),
            None => {
                let anterior = competencia_anterior(comp).unwrap_or_default();
                let (soma, meses) = self.dre_janela(&anterior, fpa::JANELA);
                (fpa::referencia_automatica(&soma, meses), "referencia_automatica")
            }
        };
        let serie_longa = self.serie_mensal(comp, 36);
        let saldos = self.saldos_fim_de_mes(&fpa::meses_caixa(&serie_longa, comp));
        let (janela, meses_janela) = self.dre_janela(comp, fpa::JANELA);
        fpa::montar(&InsumosFpa {
            competencia: comp.to_string(),
            realizado,
            realizado_origem,
            orcado,
            orcamento_origem,
            serie_longa,
            saldos,
            janela,
            meses_janela,
            a_receber: self.em_aberto("receita", &fim),
            a_pagar: self.em_aberto("despesa", &fim),
        })
    }

    fn receita_bruta_meses(&self, de: &str, ate: &str) -> Vec<(String, i64)> {
        let mut m: BTreeMap<String, i64> = BTreeMap::new();
        for l in self.ativos().filter(|l| l.tipo == "receita") {
            let c = competencia(&l.data_competencia);
            if c < de || c > ate || l.categoria.is_none() {
                continue;
            }
            if self.grupo_da_categoria(l.categoria.as_deref(), &l.tipo) == "receita_bruta" {
                *m.entry(c.to_string()).or_default() += l.centavos;
            }
        }
        m.into_iter().collect()
    }

    /// Devoluções de venda por mês (despesas do grupo "deduções"), em centavos.
    fn devolucoes_meses(&self, de: &str, ate: &str) -> Vec<(String, i64)> {
        let mut m: BTreeMap<String, i64> = BTreeMap::new();
        for l in self.ativos().filter(|l| l.tipo == "despesa") {
            let c = competencia(&l.data_competencia);
            if let Some(cat) = l.categoria.as_deref()
                && c >= de
                && c <= ate
                && e_devolucao_de_venda(cat)
                && self.grupo_da_categoria(Some(cat), "despesa") == "deducoes"
            {
                *m.entry(c.to_string()).or_default() += l.centavos;
            }
        }
        m.into_iter().collect()
    }

    pub fn simples(&self, comp: &str, folha_informada: Option<f64>) -> Result<EstimativaDas, String> {
        let Some((ini12, fim12)) = janela_12m(comp) else { return Err("competência inválida; use AAAA-MM".into()) };
        let meses = self.receita_bruta_meses(&ini12, &fim12);
        let receita_mes_c = self.receita_bruta_meses(comp, comp).first().map(|(_, c)| *c).unwrap_or(0);
        let devolucoes = self.devolucoes_meses(&ini12, &fim12);
        let devolucao_mes_c = self.devolucoes_meses(comp, comp).first().map(|(_, c)| *c).unwrap_or(0);
        let folha = self.empresa.fator_r.then(|| match folha_informada {
            Some(f) => FolhaDas::informada(f),
            None => FolhaDas::somar(
                comp,
                self.ativos().filter(|l| l.tipo == "despesa").filter_map(|l| Some((competencia(&l.data_competencia), l.categoria.as_deref()?, l.centavos))),
            ),
        });
        let primeira = self.receita_bruta_meses("", comp).first().map(|(m, _)| m.clone());
        // os meses lidos antes da competência, como no servidor: da janela até o mês anterior
        let anteriores = {
            let antes = crate::util::somar_meses(comp, -1).unwrap_or_default();
            let mut m: BTreeMap<String, (i64, i64)> = BTreeMap::new();
            for (mes, c) in self.receita_bruta_meses(&ini12, &antes) {
                m.entry(mes).or_default().0 = c;
            }
            for (mes, c) in self.devolucoes_meses(&ini12, &antes) {
                m.entry(mes).or_default().1 = c;
            }
            m.into_iter().map(|(mes, (v, d))| (mes, v, d)).collect::<Vec<_>>()
        };
        crate::simples::calcular(&InsumosDas {
            competencia: comp,
            anexo: self.empresa.anexo_simples.as_deref(),
            regime: self.empresa.regime_tributario.as_deref(),
            receitas_12m_c: &meses,
            receita_mes_c,
            devolucoes_12m_c: &devolucoes,
            devolucao_mes_c,
            meses_anteriores_c: &anteriores,
            primeira_receita: primeira.as_deref(),
            abertura: self.empresa.data_abertura.as_deref(),
            folha,
        })
    }

    /// Total de cada categoria por mês, de `de` a `ate`, para as contas de imposto.
    fn linhas_por_categoria(&self, de: &str, ate: &str) -> Vec<crate::presumido::Linha> {
        let mut soma: BTreeMap<(String, String, String), i64> = BTreeMap::new();
        for l in self.ativos() {
            let mes = competencia(&l.data_competencia);
            if mes >= de && mes <= ate {
                *soma.entry((mes.to_string(), l.tipo.clone(), l.categoria.clone().unwrap_or_else(|| "Sem categoria".into()))).or_default() += l.centavos;
            }
        }
        soma.into_iter()
            .map(|((mes, tipo, categoria), centavos)| {
                let grupo = self.grupo_da_categoria((categoria != "Sem categoria").then_some(categoria.as_str()), &tipo);
                crate::presumido::Linha { mes, tipo, grupo, categoria, centavos }
            })
            .collect()
    }

    fn primeiro_mes(&self) -> Option<&str> {
        self.ativos().map(|l| competencia(&l.data_competencia)).min()
    }

    /// Estimativa do Lucro Presumido no trimestre da competência.
    pub fn presumido(&self, comp: &str, hoje: &str) -> Result<crate::presumido::Painel, String> {
        crate::presumido::painel(&crate::presumido::Insumos {
            competencia: comp,
            regime: self.empresa.regime_tributario.as_deref(),
            atividades: &self.empresa.atividades_presumido,
            linhas: &self.linhas_por_categoria(&format!("{}-01", comp.get(..4).unwrap_or_default()), comp),
            primeiro_mes: self.primeiro_mes(),
            hoje,
            parametros: Default::default(),
            iss_pontos: self.empresa.comparacao_regimes.iss_pontos,
        })
    }

    /// DAS-MEI do mês, limite do ano e DASN-SIMEI.
    pub fn mei(&self, comp: &str) -> Result<crate::mei::Painel, String> {
        crate::mei::painel(&crate::mei::Insumos {
            competencia: comp,
            atividade: self.empresa.atividade_mei.as_deref().unwrap_or_default(),
            abertura: self.empresa.data_abertura.as_deref(),
            linhas: &self.linhas_por_categoria(&format!("{}-01", comp.get(..4).unwrap_or_default()), comp),
        })
    }

    /// Simples Nacional e Lucro Presumido nos últimos 12 meses fechados. O livro não tem notas:
    /// nada sai do DAS por já ter sido recolhido antes.
    pub fn comparar(&self, comp: &str, hoje: &str) -> Result<crate::comparar::Painel, String> {
        let de = crate::comparar::primeiro_mes_lido(comp)?;
        crate::comparar::painel(&crate::comparar::Insumos {
            competencia: comp,
            hoje,
            regime: self.empresa.regime_tributario.as_deref(),
            anexo: self.empresa.anexo_simples.as_deref(),
            fator_r: self.empresa.fator_r,
            cnae: self.empresa.cnae.as_deref(),
            atividades: &self.empresa.atividades_presumido,
            informado: &self.empresa.comparacao_regimes,
            linhas: &self.linhas_por_categoria(&de, comp),
            itens: &BTreeMap::new(),
            primeiro_mes: self.primeiro_mes(),
            abertura: self.empresa.data_abertura.as_deref(),
            parametros: Default::default(),
        })
    }

    pub fn simular(&self, comp: &str, cenario: &Cenario) -> Result<Simulacao, String> {
        if parse_competencia(comp).is_none() {
            return Err("competência inválida; use AAAA-MM".into());
        }
        let das = self.simples(comp, None).ok().map(|e| (e.das_estimado, e.aliquota_cheia()));
        crate::simulacao::simular(comp, &self.contribuicoes(comp), cenario, das)
    }

    /// Lançamentos do mês agregados por linha da DRE, categoria, contraparte e tipo (para `causas`).
    pub fn movimentos(&self, comp: &str) -> Vec<crate::causas::Movimento> {
        // (linha, categoria, contraparte, tipo)
        type Chave = (String, String, Option<String>, String);
        let mut m: BTreeMap<Chave, (i64, i64)> = BTreeMap::new();
        for l in self.do_mes(comp).filter(|l| self.operacional(l)) {
            let cat = l.categoria.clone().unwrap_or_else(|| "Sem categoria".into());
            let e = m.entry((self.linha(l), cat, l.contraparte.clone(), l.tipo.clone())).or_default();
            e.0 += if l.tipo == "receita" { l.centavos } else { -l.centavos };
            e.1 += 1;
        }
        m.into_iter()
            .map(|((linha, categoria, contraparte, _), (centavos, qtd))| crate::causas::Movimento { linha, categoria, contraparte, centavos, qtd })
            .collect()
    }

    /// Entrada da previsão de caixa: a data base é o último pagamento lançado;
    /// o saldo só existe com saldo inicial informado.
    pub fn entrada_caixa(&self) -> Option<crate::caixa::EntradaCaixa> {
        let quitados = || self.lancamentos.iter().filter(|l| l.status == "quitado");
        let base: String = quitados().filter_map(|l| l.data_pagamento.as_deref()).max()?.chars().take(10).collect();
        let base_d = crate::util::parse_data(&base)?;
        let desde = crate::util::iso(base_d - chrono::Duration::days(crate::caixa::DIAS_HISTORICO));
        let cat = |l: &Lancamento| l.categoria.clone().unwrap_or_else(|| "Sem categoria".into());
        let saldo_centavos = self.saldo_inicial.map(|ini| {
            ini + quitados()
                .filter(|l| l.data_pagamento.as_deref().is_some_and(|p| p.get(..10).unwrap_or(p) <= base.as_str()))
                .map(|l| {
                    let v = l.centavos_pagos.unwrap_or(l.centavos);
                    if l.tipo == "receita" { v } else { -v }
                })
                .sum::<i64>()
        });
        Some(crate::caixa::EntradaCaixa {
            data_base: base.clone(),
            saldo_centavos,
            abertos: self
                .lancamentos
                .iter()
                .filter(|l| l.status == "aberto")
                .map(|l| crate::caixa::TituloAberto {
                    tipo: l.tipo.clone(),
                    centavos: l.centavos,
                    vencimento: l.data_vencimento.clone().unwrap_or_else(|| l.data_competencia.clone()),
                    contraparte: l.contraparte.clone(),
                    categoria: cat(l),
                    descricao: l.descricao.clone(),
                    transferencia: self.transferencia(l),
                })
                .collect(),
            pagos: quitados()
                .filter_map(|l| {
                    let p = l.data_pagamento.clone()?;
                    (p.as_str() > desde.as_str() && p.get(..10).unwrap_or(&p) <= base.as_str()).then(|| crate::caixa::TituloPago {
                        tipo: l.tipo.clone(),
                        centavos: l.centavos_pagos.unwrap_or(l.centavos),
                        competencia: l.data_competencia.clone(),
                        vencimento: l.data_vencimento.clone(),
                        pagamento: p,
                        contraparte: l.contraparte.clone(),
                        categoria: cat(l),
                        transferencia: self.transferencia(l),
                    })
                })
                .collect(),
        })
    }

    /// Caixa das próximas 13 semanas.
    pub fn caixa_13_semanas(&self) -> Option<crate::caixa::PrevisaoCaixa> {
        crate::caixa::prever(&self.entrada_caixa()?)
    }

    /// Por que o resultado mudou do mês anterior para `comp`.
    pub fn por_que_mudou(&self, comp: &str) -> Option<crate::causas::PorQueMudou> {
        let anterior = somar_meses(comp, -1)?;
        Some(crate::causas::explicar(comp, &anterior, &self.movimentos(comp), &self.movimentos(&anterior)))
    }

    pub fn ponte(&self, comp: &str) -> Option<Ponte> {
        let anterior = somar_meses(comp, -1)?;
        Some(crate::ponte::montar(comp, &anterior, &self.contribuicoes(comp), &self.contribuicoes(&anterior)))
    }

    fn linha_recibo(&self, l: &Lancamento) -> LinhaRecibo {
        LinhaRecibo {
            id: l.id,
            data_competencia: l.data_competencia.clone(),
            descricao: l.descricao.clone(),
            contraparte: l.contraparte.clone(),
            categoria: l.categoria.clone(),
            tipo: l.tipo.clone(),
            valor: reais(l.centavos),
            status: l.status.clone(),
            fonte: l.fonte.clone(),
            fonte_tipo: "planilha".into(),
            bruto_id: l.bruto.as_ref().map(|_| l.id),
        }
    }

    /// Lançamentos que compõem um número da DRE do mês (mesmos grupos do servidor).
    pub fn recibo(&self, comp: &str, grupo: &str, limite: usize) -> Option<Recibo> {
        let rotulo = match grupo {
            "receita" => "Receita do mês".to_string(),
            "despesa" => "Despesa do mês".to_string(),
            g => linhas_dre().into_iter().find(|(x, _)| *x == g)?.1.to_string(),
        };
        let mut itens: Vec<&Lancamento> = self
            .do_mes(comp)
            .filter(|l| match grupo {
                "receita" | "despesa" => l.tipo == grupo && self.operacional(l),
                g => self.operacional(l) && self.linha(l) == g,
            })
            .collect();
        // tipo natural da linha: o lançamento do outro tipo é estorno e entra negativo
        let natural = if grupo == "receita" || sinal_da_linha(grupo) == 1 { "receita" } else { "despesa" };
        let com_sinal = |l: &Lancamento| if l.tipo == natural { l.centavos } else { -l.centavos };
        let total: i64 = itens.iter().map(|l| com_sinal(l)).sum();
        let qtd = itens.len() as i64;
        // o número da tela, pelo mesmo caminho da DRE
        let mostrado: i64 = match grupo {
            "receita" => self.receita_despesa_c(comp).0,
            "despesa" => self.receita_despesa_c(comp).1,
            g => self.contribuicoes(comp).into_iter().find(|(x, _)| x == g).map(|(_, c)| sinal_da_linha(g) * c).unwrap_or(0),
        };
        itens.sort_by(|a, b| com_sinal(b).cmp(&com_sinal(a)).then(a.id.cmp(&b.id)));
        Some(Recibo {
            competencia: comp.to_string(),
            grupo: grupo.to_string(),
            rotulo,
            formula: conta_do_recibo(grupo).into(),
            total: reais(total),
            qtd,
            confere: mostrado == total,
            lancamentos: itens.into_iter().take(limite).map(|l| LinhaRecibo { valor: reais(com_sinal(l)), ..self.linha_recibo(l) }).collect(),
        })
    }

    pub fn origem(&self, id: i64) -> Option<Origem> {
        let l = self.lancamentos.iter().find(|l| l.id == id)?;
        Some(Origem {
            lancamento: self.linha_recibo(l),
            entidade: Some("linha da planilha".into()),
            id_externo: l.local.clone(),
            payload: l.bruto.clone(),
            recebido_em: None,
            ingestao_id: None,
        })
    }

    /// Plano de contas: cada categoria com o grupo da DRE e de onde veio a classificação.
    pub fn plano_contas(&self) -> Vec<ContaPlano> {
        let mut m: BTreeMap<(String, String), (i64, i64)> = BTreeMap::new();
        for l in self.ativos() {
            if let Some(c) = &l.categoria {
                let e = m.entry((c.clone(), l.tipo.clone())).or_default();
                e.0 += 1;
                e.1 += l.centavos;
            }
        }
        m.into_iter()
            .map(|((categoria, tipo), (qtd, c))| ContaPlano {
                grupo: self.grupo_da_categoria(Some(&categoria), &tipo),
                origem: if self.grupos.contains_key(&categoria) || self.grupos_do_tipo.get(&tipo).is_some_and(|g| g.contains_key(&categoria)) { "manual" } else { "regra" }.into(),
                categoria,
                tipo,
                qtd,
                total: reais(c),
            })
            .collect()
    }

    fn passa(&self, l: &Lancamento, f: &Filtro) -> bool {
        let c = competencia(&l.data_competencia);
        if f.de.as_deref().is_some_and(|d| c < d) || f.ate.as_deref().is_some_and(|a| c > a) {
            return false;
        }
        if f.tipo.as_deref().is_some_and(|t| t != l.tipo) {
            return false;
        }
        if let Some(g) = f.grupo.as_deref() {
            let lg = self.linha(l);
            let base = self.grupo_da_categoria(l.categoria.as_deref(), &l.tipo);
            if g != lg && g != base {
                return false;
            }
        }
        if let Some(t) = f.texto.as_deref() {
            let t = crate::util::normalizar_texto(t);
            let alvo = crate::util::normalizar_texto(&format!(
                "{} {} {}",
                l.descricao.as_deref().unwrap_or(""),
                l.categoria.as_deref().unwrap_or(""),
                l.contraparte.as_deref().unwrap_or("")
            ));
            if !alvo.contains(&t) {
                return false;
            }
        }
        true
    }

    /// Totais agrupados por "categoria", "contraparte", "mes", "grupo" ou "descricao" (para o assistente).
    pub fn agrupar(&self, por: &str, f: &Filtro, limite: usize) -> Result<Vec<Agregado>, String> {
        let mut m: HashMap<String, (i64, i64)> = HashMap::new();
        for l in self.ativos().filter(|l| self.passa(l, f)) {
            let chave = match por {
                "categoria" => l.categoria.clone().unwrap_or_else(|| "Sem categoria".into()),
                "contraparte" => l.contraparte.clone().unwrap_or_else(|| "Sem contraparte".into()),
                "mes" => competencia(&l.data_competencia).to_string(),
                "grupo" => self.linha(l),
                "descricao" => l.descricao.clone().unwrap_or_default(),
                "tipo" => l.tipo.clone(),
                _ => return Err("agrupar por: categoria, contraparte, mes, grupo, descricao ou tipo".into()),
            };
            let e = m.entry(chave).or_default();
            e.0 += 1;
            e.1 += l.centavos;
        }
        let mut v: Vec<Agregado> = m.into_iter().map(|(chave, (qtd, c))| Agregado { chave, qtd, total: reais(c) }).collect();
        if por == "mes" {
            v.sort_by(|a, b| a.chave.cmp(&b.chave));
        } else {
            v.sort_by(|a, b| b.total.total_cmp(&a.total).then(a.chave.cmp(&b.chave)));
        }
        v.truncate(limite);
        Ok(v)
    }

    /// Lançamentos que passam no filtro, maiores primeiro (para o assistente).
    pub fn listar(&self, f: &Filtro, limite: usize) -> (Vec<LinhaRecibo>, i64, f64) {
        let mut v: Vec<&Lancamento> = self.ativos().filter(|l| self.passa(l, f)).collect();
        let total: i64 = v.iter().map(|l| l.centavos).sum();
        let qtd = v.len() as i64;
        v.sort_by(|a, b| b.centavos.cmp(&a.centavos).then(a.id.cmp(&b.id)));
        (v.into_iter().take(limite).map(|l| self.linha_recibo(l)).collect(), qtd, reais(total))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn l(id: i64, tipo: &str, data: &str, reais_: f64, cat: Option<&str>) -> Lancamento {
        Lancamento {
            id,
            tipo: tipo.into(),
            data_competencia: data.into(),
            data_vencimento: None,
            data_pagamento: Some(data.into()),
            centavos: (reais_ * 100.0).round() as i64,
            centavos_pagos: None,
            status: "quitado".into(),
            descricao: None,
            categoria: cat.map(str::to_string),
            contraparte: None,
            fonte: "teste".into(),
            local: None,
            bruto: None,
            conta_bancaria: None,
        }
    }

    #[test]
    fn caixa_13_semanas_no_navegador() {
        let mut lancs = vec![];
        for (k, d) in ["2026-09-05", "2026-10-05", "2026-11-05"].iter().enumerate() {
            lancs.push(l(k as i64 + 1, "despesa", d, 3000.0, Some("Aluguel")));
        }
        lancs.push(l(10, "receita", "2026-11-20", 9000.0, Some("Vendas")));
        let mut aberto = l(11, "receita", "2026-11-25", 1500.0, Some("Vendas"));
        aberto.status = "aberto".into();
        aberto.data_pagamento = None;
        aberto.data_vencimento = Some("2026-12-10".into());
        lancs.push(aberto);
        let mut livro = Livro { lancamentos: lancs, ..Default::default() };
        let p = livro.caixa_13_semanas().unwrap();
        assert_eq!(p.data_base, "2026-11-20");
        assert!(!p.tem_saldo);
        livro.saldo_inicial = Some(100_000);
        let p = livro.caixa_13_semanas().unwrap();
        // 1.000 + 9.000 − 9.000 de aluguel = 1.000 em 20/11
        assert_eq!(p.saldo_atual, 1000.0);
        assert!(p.semanas.iter().flat_map(|w| &w.itens).any(|i| i.origem == "mensal" && i.descricao == "Aluguel"));
        assert!(p.semanas.iter().flat_map(|w| &w.itens).any(|i| i.origem == "titulo" && i.valor == 1500.0));
    }

    /// Devolução lançada na conta de vendas e estorno na conta de despesa abatem a própria linha.
    #[test]
    fn estorno_abate_a_linha_da_dre() {
        let livro = Livro {
            lancamentos: vec![
                l(1, "receita", "2026-11-05", 1000.0, Some("Vendas")),
                l(2, "despesa", "2026-11-06", 100.0, Some("Vendas")),
                l(3, "despesa", "2026-11-07", 300.0, Some("Aluguel")),
                l(4, "receita", "2026-11-08", 50.0, Some("Aluguel")),
            ],
            grupos: [("Vendas".to_string(), "receita_bruta".to_string()), ("Aluguel".to_string(), "despesas_operacionais".to_string())].into(),
            ..Default::default()
        };
        let f = livro.fechamento("2026-11", "2026-12-19");
        let linha = |g: &str| f.dre.iter().find(|d| d.grupo == g).unwrap().valor;
        assert_eq!((linha("receita_bruta"), linha("despesas_operacionais"), f.resultado), (900.0, 250.0, 650.0));
        let r = livro.recibo("2026-11", "receita_bruta", 10).unwrap();
        assert!(r.confere);
        assert_eq!((r.total, r.lancamentos.iter().map(|l| l.valor).collect::<Vec<_>>()), (900.0, vec![1000.0, -100.0]));
    }

    #[test]
    fn dre_resumo_ponte_e_recibo() {
        let livro = Livro {
            empresa: Empresa { nome: "Teste".into(), regime_tributario: Some("simples_nacional".into()), anexo_simples: Some("I".into()), fator_r: false, ..Default::default() },
            lancamentos: vec![
                l(1, "receita", "2026-10-05", 1000.0, Some("Vendas")),
                l(2, "despesa", "2026-10-06", 300.0, Some("Aluguel")),
                l(3, "receita", "2026-11-05", 1500.10, Some("Vendas")),
                l(4, "despesa", "2026-11-06", 300.0, Some("Aluguel")),
                l(5, "despesa", "2026-11-07", 200.0, Some("Compra de mercadorias")),
                l(6, "despesa", "2026-11-08", 50.0, None),
                l(7, "despesa", "2026-11-09", 999.0, Some("Transferência entre contas")),
            ],
            ..Default::default()
        };
        let r = livro.resumo(None, "2026-12-19");
        assert_eq!(r.competencia, "2026-11");
        assert_eq!(r.receita, 1500.10);
        assert_eq!(r.despesa, 550.0, "transferência é não operacional");
        assert_eq!(r.resultado, 950.10);
        assert_eq!(r.qualidade.sem_categoria, 1);
        let f = livro.fechamento("2026-11", "2026-12-19");
        assert!(f.dre.iter().any(|d| d.grupo == "custos" && d.valor == 200.0));
        assert!(f.dre.iter().any(|d| d.grupo == "nao_classificado_despesa" && d.valor == 50.0));
        let p = livro.ponte("2026-11").unwrap();
        assert!(p.confere);
        assert_eq!(p.resultado_anterior, 700.0);
        let rec = livro.recibo("2026-11", "custos", 10).unwrap();
        assert!(rec.confere && rec.qtd == 1);
        let das = livro.simples("2026-11", None).unwrap();
        assert_eq!(das.anexo_aplicado, "I");
        let s = livro.simular("2026-11", &Cenario { receita_pct: Some(0.1), ..Default::default() }).unwrap();
        assert!(s.resultado_simulado > s.resultado_base);
        // correção manual do grupo muda a DRE
        let mut l2 = livro.clone();
        l2.grupos.insert("Aluguel".into(), "custos".into());
        assert!(l2.fechamento("2026-11", "2026-12-19").dre.iter().any(|d| d.grupo == "custos" && d.valor == 500.0));
        let ag = livro.agrupar("mes", &Filtro::default(), 10).unwrap();
        assert_eq!(ag.len(), 2);
    }
}
