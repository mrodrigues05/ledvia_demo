//! Contabilidade em partidas dobradas, gerada em código a partir dos títulos.
//!
//! O livro gerencial (`livro`) tem os títulos a receber e a pagar com
//! competência, vencimento e pagamento. Daqui sai o diário contábil, sem IA:
//!
//! | Evento | Receita | Despesa |
//! |---|---|---|
//! | Competência | D Clientes / C conta de resultado | D conta de resultado / C Fornecedores |
//! | Pagamento | D Banco / C Clientes | D Fornecedores / C Banco |
//! | Pago a mais | C Juros e acréscimos recebidos | D Juros e multas pagos |
//! | Pago a menos | D Descontos concedidos | C Descontos obtidos |
//!
//! - A conta de resultado vem do grupo da DRE da categoria (o mesmo de-para do
//!   plano gerencial): cada categoria vira uma conta analítica do grupo.
//! - Sem categoria: "Receitas a classificar" ou "Despesas a classificar".
//! - Categoria fora da DRE (transferência, aporte, empréstimo): conta
//!   transitória do passivo, até o contador dizer qual é a conta certa.
//! - Saldo inicial de cada conta bancária: D Banco / C Saldos de abertura.
//! - Contas de resultado zeram a cada exercício (ano civil): o resultado dos
//!   anos anteriores aparece em "Lucros ou prejuízos acumulados".
//!
//! Tudo em centavos inteiros. As regras acima são as de um escritório típico
//! e têm de ser conferidas pelo contador responsável antes de valer como
//! escrituração oficial.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::livro::{Lancamento, Livro};
use crate::util::{parse_competencia, somar_meses};

// ---------- plano de contas ----------

pub const CAIXA_SEM_CONTA: &str = "1.1.1.01.999";
pub const CLIENTES: &str = "1.1.2.01";
pub const FORNECEDORES: &str = "2.1.1.01";
pub const TRANSITORIA: &str = "2.1.9.01";
pub const ABERTURA: &str = "2.3.1.01";
pub const ACUMULADOS: &str = "2.3.2.01";
pub const JUROS_RECEBIDOS: &str = "3.3.900";
pub const DESCONTOS_OBTIDOS: &str = "3.3.901";
pub const DESCONTOS_CONCEDIDOS: &str = "4.3.900";
pub const JUROS_PAGOS: &str = "4.3.901";

/// Contas sintéticas fixas e as analíticas que não dependem dos dados.
const FIXAS: &[(&str, &str)] = &[
    ("1", "Ativo"),
    ("1.1", "Ativo circulante"),
    ("1.1.1", "Disponível"),
    ("1.1.1.01", "Caixa e bancos"),
    ("1.1.2", "Créditos"),
    (CLIENTES, "Clientes (contas a receber)"),
    ("2", "Passivo e patrimônio líquido"),
    ("2.1", "Passivo circulante"),
    ("2.1.1", "Obrigações"),
    (FORNECEDORES, "Fornecedores e contas a pagar"),
    ("2.1.9", "Transitórias"),
    (TRANSITORIA, "Movimentos fora do resultado a classificar"),
    ("2.3", "Patrimônio líquido"),
    ("2.3.1", "Ajustes de abertura"),
    (ABERTURA, "Saldos de abertura (a conferir)"),
    ("2.3.2", "Resultados"),
    (ACUMULADOS, "Lucros ou prejuízos acumulados"),
    ("3", "Receitas"),
    ("4", "Custos e despesas"),
];

/// Conta sintética de resultado de cada grupo da DRE.
const GRUPOS: &[(&str, &str, &str)] = &[
    ("receita_bruta", "3.1", "Receita bruta"),
    ("deducoes", "3.2", "(−) Deduções da receita"),
    ("receitas_financeiras", "3.3", "Receitas financeiras"),
    ("outras_receitas", "3.4", "Outras receitas"),
    ("nao_classificado_receita", "3.9", "Receitas a classificar"),
    ("custos", "4.1", "Custos (CMV/CSP)"),
    ("despesas_operacionais", "4.2", "Despesas operacionais"),
    ("despesas_financeiras", "4.3", "Despesas financeiras"),
    ("impostos_sobre_lucro", "4.4", "IRPJ e CSLL"),
    ("outras_despesas", "4.5", "Outras despesas"),
    ("nao_classificado_despesa", "4.9", "Despesas a classificar"),
];

const FINANCEIRAS: &[(&str, &str)] = &[
    (JUROS_RECEBIDOS, "Juros e acréscimos recebidos"),
    (DESCONTOS_OBTIDOS, "Descontos obtidos"),
    (DESCONTOS_CONCEDIDOS, "Descontos concedidos"),
    (JUROS_PAGOS, "Juros e multas pagos"),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Conta {
    pub codigo: String,
    pub nome: String,
    /// "ativo" | "passivo" | "pl" | "receita" | "despesa"
    pub classe: String,
    /// 'D' devedora ou 'C' credora: o lado em que o saldo é normal.
    pub natureza: char,
    pub sintetica: bool,
    pub nivel: usize,
}

fn classe_de(codigo: &str) -> &'static str {
    match codigo.split('.').next() {
        Some("1") => "ativo",
        Some("2") if codigo == "2" || codigo.starts_with("2.1") => "passivo",
        Some("2") => "pl",
        Some("3") => "receita",
        _ => "despesa",
    }
}

fn natureza_de(codigo: &str) -> char {
    // deduções da receita são redutoras: devedoras dentro do grupo de receitas
    if codigo == "3.2" || codigo.starts_with("3.2.") {
        return 'D';
    }
    match classe_de(codigo) {
        "ativo" | "despesa" => 'D',
        _ => 'C',
    }
}

fn conta(codigo: &str, nome: &str, sintetica: bool) -> Conta {
    Conta {
        codigo: codigo.into(),
        nome: nome.into(),
        classe: classe_de(codigo).into(),
        natureza: natureza_de(codigo),
        sintetica,
        nivel: codigo.split('.').count(),
    }
}

fn eh_resultado(codigo: &str) -> bool {
    codigo.starts_with('3') || codigo.starts_with('4')
}

/// Prefixos de uma conta, da mais geral à própria: "4.2.003" → ["4", "4.2", "4.2.003"].
fn ancestrais(codigo: &str) -> Vec<String> {
    let partes: Vec<&str> = codigo.split('.').collect();
    (1..=partes.len()).map(|n| partes[..n].join(".")).collect()
}

// ---------- entradas ----------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ContaBancaria {
    pub nome: String,
    /// Saldo inicial em centavos (pode ser negativo: conta no limite).
    #[serde(default)]
    pub saldo_inicial: i64,
    /// AAAA-MM-DD; sem data, o saldo entra no primeiro dia com movimento.
    #[serde(default)]
    pub data_saldo_inicial: Option<String>,
}

/// O que a contabilidade precisa além do livro gerencial.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Contexto {
    /// Ordem estável das categorias (no servidor: o menor id). Dá o código da
    /// conta analítica; categoria ausente vai para o fim, em ordem alfabética.
    #[serde(default)]
    pub ordem_categorias: HashMap<String, i64>,
    #[serde(default)]
    pub contas_bancarias: Vec<ContaBancaria>,
    /// Todas as categorias do cliente (nome, tipo), mesmo as sem título no
    /// recorte: assim o código de cada conta não muda quando o razão ou o
    /// diário carregam só os títulos de um período. Vazio: as dos títulos.
    #[serde(default)]
    pub categorias: Vec<(String, String)>,
}

// ---------- diário ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Partida {
    pub conta: String,
    pub debito: i64,
    pub credito: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LancamentoContabil {
    pub numero: usize,
    pub data: String,
    /// "abertura" | "competencia" | "pagamento"
    pub evento: String,
    pub historico: String,
    /// Título gerencial de origem (para o recibo e a linhagem até a fonte).
    pub origem: Option<i64>,
    pub partidas: Vec<Partida>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contabilidade {
    pub plano: Vec<Conta>,
    pub diario: Vec<LancamentoContabil>,
    /// Pagamentos de títulos quitados sem data de pagamento (lançados na competência).
    pub pagos_sem_data: i64,
    #[serde(skip)]
    indice: HashMap<String, usize>,
}

fn historico(l: &Lancamento, evento: &str) -> String {
    let base = l.descricao.as_deref().filter(|d| !d.trim().is_empty()).or(l.categoria.as_deref()).unwrap_or(if l.tipo == "receita" { "Receita" } else { "Despesa" });
    let quem = l.contraparte.as_deref().map(|c| format!(" · {c}")).unwrap_or_default();
    let verbo = match (evento, l.tipo.as_str()) {
        ("pagamento", "receita") => "Recebimento: ",
        ("pagamento", _) => "Pagamento: ",
        _ => "",
    };
    format!("{verbo}{base}{quem}")
}

fn d(conta: &str, c: i64) -> Partida {
    Partida { conta: conta.into(), debito: c, credito: 0 }
}
fn c(conta: &str, v: i64) -> Partida {
    Partida { conta: conta.into(), debito: 0, credito: v }
}

impl Contabilidade {
    pub fn gerar(livro: &Livro, ctx: &Contexto) -> Contabilidade {
        let mut plano: Vec<Conta> = FIXAS.iter().map(|(cod, nome)| conta(cod, nome, true)).collect();
        // analíticas fixas (as sintéticas acima que não têm filhas são analíticas)
        for cod in [CLIENTES, FORNECEDORES, TRANSITORIA, ABERTURA, ACUMULADOS] {
            if let Some(c) = plano.iter_mut().find(|c| c.codigo == cod) {
                c.sintetica = false;
            }
        }
        for (_, cod, nome) in GRUPOS {
            plano.push(conta(cod, nome, true));
        }
        for (cod, nome) in FINANCEIRAS {
            plano.push(conta(cod, nome, false));
        }

        // contas bancárias: 1.1.1.01.001, .002, ... na ordem recebida
        let mut banco: HashMap<String, String> = HashMap::new();
        for (i, b) in ctx.contas_bancarias.iter().enumerate() {
            if banco.contains_key(&b.nome) {
                continue;
            }
            let cod = format!("1.1.1.01.{:03}", i + 1);
            plano.push(conta(&cod, &b.nome, false));
            banco.insert(b.nome.clone(), cod);
        }
        let mut usa_sem_conta = false;

        // contas de resultado: uma por categoria dentro do grupo
        let mut por_grupo: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
        let mut vistas: HashMap<(String, String), ()> = HashMap::new();
        let dos_titulos = livro.lancamentos.iter().filter(|l| l.status != "cancelado").filter_map(|l| l.categoria.as_ref().map(|c| (c, &l.tipo)));
        for (cat, tipo) in ctx.categorias.iter().map(|(c, t)| (c, t)).chain(dos_titulos) {
            let g = livro.grupo_da_categoria(Some(cat), tipo);
            let linha = if g == "nao_classificado" { format!("nao_classificado_{tipo}") } else { g };
            if linha == "nao_operacional" || vistas.insert((linha.clone(), cat.clone()), ()).is_some() {
                continue;
            }
            let ordem = ctx.ordem_categorias.get(cat).copied().unwrap_or(i64::MAX);
            por_grupo.entry(linha).or_default().push((ordem, cat.clone()));
        }
        let mut conta_cat: HashMap<(String, String), String> = HashMap::new();
        for (linha, mut cats) in por_grupo {
            let Some((_, pai, _)) = GRUPOS.iter().find(|(g, _, _)| *g == linha) else { continue };
            cats.sort();
            for (i, (_, cat)) in cats.into_iter().enumerate() {
                let cod = format!("{pai}.{:03}", i + 1);
                plano.push(conta(&cod, &cat, false));
                conta_cat.insert((linha.clone(), cat), cod);
            }
        }
        // a classificar sem categoria
        let a_classificar = |tipo: &str| if tipo == "receita" { "3.9.000" } else { "4.9.000" };
        let mut usa_a_classificar = [false, false];

        let conta_resultado = |l: &Lancamento| -> String {
            let g = livro.grupo_da_categoria(l.categoria.as_deref(), &l.tipo);
            if g == "nao_operacional" {
                return TRANSITORIA.into();
            }
            let linha = if g == "nao_classificado" { format!("nao_classificado_{}", l.tipo) } else { g };
            match &l.categoria {
                Some(cat) => conta_cat.get(&(linha, cat.clone())).cloned().unwrap_or_else(|| a_classificar(&l.tipo).into()),
                None => a_classificar(&l.tipo).into(),
            }
        };

        let primeira_data = livro.lancamentos.iter().filter(|l| l.status != "cancelado").map(|l| l.data_competencia.as_str()).min().unwrap_or("").to_string();
        let mut diario: Vec<LancamentoContabil> = Vec::with_capacity(livro.lancamentos.len() * 2 + ctx.contas_bancarias.len());

        for b in &ctx.contas_bancarias {
            if b.saldo_inicial == 0 {
                continue;
            }
            let data = b.data_saldo_inicial.clone().unwrap_or_else(|| primeira_data.clone());
            if data.is_empty() {
                continue;
            }
            let cod = &banco[&b.nome];
            let v = b.saldo_inicial.abs();
            let partidas = if b.saldo_inicial > 0 { vec![d(cod, v), c(ABERTURA, v)] } else { vec![d(ABERTURA, v), c(cod, v)] };
            diario.push(LancamentoContabil { numero: 0, data, evento: "abertura".into(), historico: format!("Saldo inicial · {}", b.nome), origem: None, partidas });
        }
        // planilha sem contas bancárias: saldo inicial do caixa
        if ctx.contas_bancarias.is_empty()
            && let Some(s) = livro.saldo_inicial.filter(|s| *s != 0)
            && !primeira_data.is_empty()
        {
            usa_sem_conta = true;
            let v = s.abs();
            let partidas = if s > 0 { vec![d(CAIXA_SEM_CONTA, v), c(ABERTURA, v)] } else { vec![d(ABERTURA, v), c(CAIXA_SEM_CONTA, v)] };
            diario.push(LancamentoContabil { numero: 0, data: primeira_data.clone(), evento: "abertura".into(), historico: "Saldo inicial do caixa".into(), origem: None, partidas });
        }

        let mut pagos_sem_data = 0;
        for l in livro.lancamentos.iter().filter(|l| l.status != "cancelado") {
            let res = conta_resultado(l);
            if res == "3.9.000" {
                usa_a_classificar[0] = true;
            } else if res == "4.9.000" {
                usa_a_classificar[1] = true;
            }
            let receita = l.tipo == "receita";
            let v = l.centavos;
            let partidas = if receita { vec![d(CLIENTES, v), c(&res, v)] } else { vec![d(&res, v), c(FORNECEDORES, v)] };
            diario.push(LancamentoContabil {
                numero: 0,
                data: l.data_competencia.clone(),
                evento: "competencia".into(),
                historico: historico(l, "competencia"),
                origem: Some(l.id),
                partidas,
            });
            if l.status != "quitado" {
                continue;
            }
            let data = match &l.data_pagamento {
                Some(p) => p.clone(),
                None => {
                    pagos_sem_data += 1;
                    l.data_competencia.clone()
                }
            };
            let disp = match l.conta_bancaria.as_ref().and_then(|n| banco.get(n)) {
                Some(cod) => cod.clone(),
                None => {
                    usa_sem_conta = true;
                    CAIXA_SEM_CONTA.into()
                }
            };
            let pago = l.centavos_pagos.unwrap_or(v);
            let dif = pago - v;
            let mut partidas = if receita { vec![d(&disp, pago), c(CLIENTES, v)] } else { vec![d(FORNECEDORES, v), c(&disp, pago)] };
            match (receita, dif.signum()) {
                (true, 1) => partidas.push(c(JUROS_RECEBIDOS, dif)),
                (true, -1) => partidas.push(d(DESCONTOS_CONCEDIDOS, -dif)),
                (false, 1) => partidas.push(d(JUROS_PAGOS, dif)),
                (false, -1) => partidas.push(c(DESCONTOS_OBTIDOS, -dif)),
                _ => {}
            }
            diario.push(LancamentoContabil { numero: 0, data, evento: "pagamento".into(), historico: historico(l, "pagamento"), origem: Some(l.id), partidas });
        }

        if usa_sem_conta {
            plano.push(conta(CAIXA_SEM_CONTA, "Disponível sem conta bancária identificada", false));
        }
        if usa_a_classificar[0] {
            plano.push(conta("3.9.000", "Receitas sem categoria", false));
        }
        if usa_a_classificar[1] {
            plano.push(conta("4.9.000", "Despesas sem categoria", false));
        }

        // diário em ordem de data; dentro do dia, abertura → competência → pagamento
        let ordem_evento = |e: &str| match e {
            "abertura" => 0,
            "competencia" => 1,
            _ => 2,
        };
        diario.sort_by(|a, b| a.data.cmp(&b.data).then(ordem_evento(&a.evento).cmp(&ordem_evento(&b.evento))).then(a.origem.cmp(&b.origem)));
        for (i, l) in diario.iter_mut().enumerate() {
            l.numero = i + 1;
        }
        plano.sort_by_key(|c| chave_ordem(&c.codigo));
        let indice = plano.iter().enumerate().map(|(i, c)| (c.codigo.clone(), i)).collect();
        Contabilidade { plano, diario, pagos_sem_data, indice }
    }

    pub fn conta(&self, codigo: &str) -> Option<&Conta> {
        self.indice.get(codigo).map(|i| &self.plano[*i])
    }

    fn nome(&self, codigo: &str) -> String {
        self.conta(codigo).map(|c| c.nome.clone()).unwrap_or_else(|| codigo.to_string())
    }
}

/// Ordena "1.1.1.01.002" numericamente parte a parte.
fn chave_ordem(codigo: &str) -> Vec<u32> {
    codigo.split('.').map(|p| p.parse().unwrap_or(u32::MAX)).collect()
}

// ---------- balancete ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinhaBalancete {
    pub codigo: String,
    pub nome: String,
    pub classe: String,
    pub natureza: char,
    pub sintetica: bool,
    pub nivel: usize,
    /// Saldos com sinal pela natureza da conta (positivo = saldo normal), em reais.
    pub saldo_anterior: f64,
    pub debitos: f64,
    pub creditos: f64,
    pub saldo_final: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Conferencia {
    pub nome: String,
    pub ok: bool,
    /// A conta, com os valores, para o contador refazer.
    pub detalhe: String,
    /// R$ em jogo (diferença ou valor pendente); 0 quando fecha.
    pub valor: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Balancete {
    pub de: String,
    pub ate: String,
    pub linhas: Vec<LinhaBalancete>,
    pub total_debitos: f64,
    pub total_creditos: f64,
    /// Receitas − custos e despesas no período (movimento das contas de resultado).
    pub resultado: f64,
    pub ativo: f64,
    pub passivo: f64,
    pub patrimonio_liquido: f64,
    /// Resultado do exercício até `ate` (ainda não transferido ao PL).
    pub resultado_exercicio: f64,
    pub conferencias: Vec<Conferencia>,
}

fn reais(c: i64) -> f64 {
    c as f64 / 100.0
}

fn fmt(c: i64) -> String {
    crate::util::formatar_reais(reais(c))
}

/// (início do período, início do mês seguinte ao fim, início do exercício de `de`).
fn limites(de: &str, ate: &str) -> Result<(String, String, String), String> {
    let (a, _) = parse_competencia(de).ok_or("período inválido: use AAAA-MM")?;
    parse_competencia(ate).ok_or("período inválido: use AAAA-MM")?;
    if ate < de {
        return Err("o fim do período vem antes do início".into());
    }
    Ok((format!("{de}-01"), format!("{}-01", somar_meses(ate, 1).ok_or("período inválido")?), format!("{a}-01-01")))
}

impl Contabilidade {
    /// Débito − crédito por conta analítica, separando o que é anterior ao
    /// período (`antes`) e o movimento dentro dele. Resultado de exercícios
    /// anteriores vai para Lucros ou prejuízos acumulados.
    fn saldos(&self, ini: &str, fim: &str, exercicio: &str) -> (HashMap<String, i64>, HashMap<String, (i64, i64)>) {
        let mut antes: HashMap<String, i64> = HashMap::new();
        let mut mov: HashMap<String, (i64, i64)> = HashMap::new();
        for l in &self.diario {
            if l.data.as_str() >= fim {
                break;
            }
            for p in &l.partidas {
                if l.data.as_str() < ini {
                    let conta = if eh_resultado(&p.conta) && l.data.as_str() < exercicio { ACUMULADOS } else { p.conta.as_str() };
                    *antes.entry(conta.to_string()).or_default() += p.debito - p.credito;
                } else {
                    let e = mov.entry(p.conta.clone()).or_default();
                    e.0 += p.debito;
                    e.1 += p.credito;
                }
            }
        }
        (antes, mov)
    }

    /// Balancete de verificação de `de` a `ate` (competências AAAA-MM, inclusive).
    pub fn balancete(&self, de: &str, ate: &str, livro: &Livro) -> Result<Balancete, String> {
        let (ini, fim, exercicio) = limites(de, ate)?;
        let (antes, mov) = self.saldos(&ini, &fim, &exercicio);
        // acumula nas sintéticas: (antes, débitos, créditos), em D − C
        let mut acum: HashMap<String, (i64, i64, i64)> = HashMap::new();
        let analiticas: std::collections::BTreeSet<&String> = antes.keys().chain(mov.keys()).collect();
        for cod in analiticas {
            let a = antes.get(cod).copied().unwrap_or(0);
            let (db, cr) = mov.get(cod).copied().unwrap_or((0, 0));
            for anc in ancestrais(cod) {
                let e = acum.entry(anc).or_default();
                e.0 += a;
                e.1 += db;
                e.2 += cr;
            }
        }
        let sinal = |nat: char| if nat == 'D' { 1 } else { -1 };
        let mut linhas = Vec::new();
        for conta in &self.plano {
            let Some(&(a, db, cr)) = acum.get(&conta.codigo) else { continue };
            if a == 0 && db == 0 && cr == 0 {
                continue;
            }
            let s = sinal(conta.natureza);
            linhas.push(LinhaBalancete {
                codigo: conta.codigo.clone(),
                nome: conta.nome.clone(),
                classe: conta.classe.clone(),
                natureza: conta.natureza,
                sintetica: conta.sintetica,
                nivel: conta.nivel,
                saldo_anterior: reais(s * a),
                debitos: reais(db),
                creditos: reais(cr),
                saldo_final: reais(s * (a + db - cr)),
            });
        }
        let total = |cod: &str| acum.get(cod).copied().unwrap_or((0, 0, 0));
        let (tdb, tcr) = mov.values().fold((0, 0), |(x, y), (a, b)| (x + a, y + b));
        let final_de = |cod: &str| {
            let (a, db, cr) = total(cod);
            a + db - cr
        };
        // receita (credora) − despesa (devedora), no período e no exercício
        let res_periodo = {
            let (_, d3, c3) = total("3");
            let (_, d4, c4) = total("4");
            (c3 - d3) - (d4 - c4)
        };
        let res_exercicio = -(final_de("3") + final_de("4"));
        let ativo = final_de("1");
        let pl = -final_de("2.3");
        let passivo = -final_de("2.1");

        let mut conferencias = vec![Conferencia {
            nome: "Partidas dobradas".into(),
            ok: tdb == tcr && self.diario.iter().all(|l| l.partidas.iter().map(|p| p.debito - p.credito).sum::<i64>() == 0),
            detalhe: format!("débitos {} = créditos {} no período; cada lançamento fecha em zero", fmt(tdb), fmt(tcr)),
            valor: reais((tdb - tcr).abs()),
        }];
        conferencias.push(Conferencia {
            nome: "Ativo = passivo + patrimônio líquido + resultado".into(),
            ok: ativo == passivo + pl + res_exercicio,
            detalhe: format!("ativo {} = passivo {} + PL {} + resultado do exercício {}", fmt(ativo), fmt(passivo), fmt(pl), fmt(res_exercicio)),
            valor: reais((ativo - passivo - pl - res_exercicio).abs()),
        });

        // resultado contábil × DRE gerencial (o livro soma pelo valor do título;
        // a contabilidade soma também juros e descontos na liquidação)
        let mut dre = 0i64;
        let mut comp = de.to_string();
        while comp.as_str() <= ate {
            dre += livro.contribuicoes(&comp).iter().map(|(_, v)| v).sum::<i64>();
            comp = match somar_meses(&comp, 1) {
                Some(c) => c,
                None => break,
            };
        }
        let liquidacao: i64 = [JUROS_RECEBIDOS, DESCONTOS_OBTIDOS, DESCONTOS_CONCEDIDOS, JUROS_PAGOS]
            .iter()
            .map(|cod| {
                let (db, cr) = mov.get(*cod).copied().unwrap_or((0, 0));
                cr - db
            })
            .sum();
        conferencias.push(Conferencia {
            nome: "Resultado bate com a DRE".into(),
            ok: res_periodo == dre + liquidacao,
            detalhe: format!(
                "resultado contábil {} = DRE gerencial {} + juros e descontos na liquidação {}",
                fmt(res_periodo),
                fmt(dre),
                fmt(liquidacao)
            ),
            valor: reais((res_periodo - dre - liquidacao).abs()),
        });

        // Clientes e Fornecedores × títulos em aberto no fim do período
        let (rec, pag) = (titulos_em_aberto(livro, "receita", &fim), titulos_em_aberto(livro, "despesa", &fim));
        let clientes = final_de(CLIENTES);
        let fornecedores = -final_de(FORNECEDORES);
        conferencias.push(Conferencia {
            nome: "Clientes = títulos a receber em aberto".into(),
            ok: clientes == rec,
            detalhe: format!("saldo de Clientes {} = soma dos títulos a receber em aberto em {} ({})", fmt(clientes), ate, fmt(rec)),
            valor: reais((clientes - rec).abs()),
        });
        conferencias.push(Conferencia {
            nome: "Fornecedores = títulos a pagar em aberto".into(),
            ok: fornecedores == pag,
            detalhe: format!("saldo de Fornecedores {} = soma dos títulos a pagar em aberto em {} ({})", fmt(fornecedores), ate, fmt(pag)),
            valor: reais((fornecedores - pag).abs()),
        });

        // pendências para o contador (não são erro de conta, são decisões)
        let transitoria = -final_de(TRANSITORIA);
        if transitoria != 0 || mov.contains_key(TRANSITORIA) {
            let no_periodo = mov.get(TRANSITORIA).map_or(0, |(d, c)| d + c);
            conferencias.push(Conferencia {
                nome: "Movimentos fora do resultado classificados".into(),
                ok: false,
                detalhe: if no_periodo == 0 {
                    format!("transferências, aportes ou empréstimos de meses anteriores aguardam a conta certa (saldo da conta {TRANSITORIA}: {})", fmt(transitoria))
                } else {
                    format!("{} em transferências, aportes ou empréstimos aguardam a conta certa (saldo da conta {TRANSITORIA}: {})", fmt(no_periodo), fmt(transitoria))
                },
                valor: reais(transitoria.abs()),
            });
        }
        if mov.contains_key(CAIXA_SEM_CONTA) {
            let (db, cr) = mov[CAIXA_SEM_CONTA];
            conferencias.push(Conferencia {
                nome: "Pagamentos com conta bancária".into(),
                ok: false,
                detalhe: format!("{} em pagamentos e recebimentos sem conta bancária identificada (conta {CAIXA_SEM_CONTA})", fmt(db + cr)),
                valor: reais(db + cr),
            });
        }
        for l in linhas.iter().filter(|l| l.codigo.starts_with("1.1.1.01.") && l.codigo != CAIXA_SEM_CONTA && l.saldo_final < 0.0) {
            conferencias.push(Conferencia {
                nome: format!("Saldo de {}", l.nome),
                ok: false,
                detalhe: format!("saldo final credor de {}: conferir com o extrato (limite, lançamento faltando ou saldo inicial)", crate::util::formatar_reais(-l.saldo_final)),
                valor: -l.saldo_final,
            });
        }
        if self.pagos_sem_data > 0 {
            conferencias.push(Conferencia {
                nome: "Pagamentos com data".into(),
                ok: false,
                detalhe: format!(
                    "{} na data de competência",
                    crate::util::qtd(self.pagos_sem_data, "título quitado sem data de pagamento foi baixado", "títulos quitados sem data de pagamento foram baixados")
                ),
                valor: 0.0,
            });
        }

        Ok(Balancete {
            de: de.into(),
            ate: ate.into(),
            linhas,
            total_debitos: reais(tdb),
            total_creditos: reais(tcr),
            resultado: reais(res_periodo),
            ativo: reais(ativo),
            passivo: reais(passivo),
            patrimonio_liquido: reais(pl),
            resultado_exercicio: reais(res_exercicio),
            conferencias,
        })
    }
}

/// Soma dos títulos de `tipo` em aberto antes de `fim` (AAAA-MM-DD, exclusivo):
/// com competência antes do fim e não pagos até lá. É o saldo que Clientes
/// (receita) e Fornecedores (despesa) devem ter.
pub fn titulos_em_aberto(livro: &Livro, tipo: &str, fim: &str) -> i64 {
    livro
        .lancamentos
        .iter()
        .filter(|l| l.status != "cancelado" && l.tipo == tipo && l.data_competencia.as_str() < fim)
        .filter(|l| l.status != "quitado" || l.data_pagamento.as_deref().unwrap_or(&l.data_competencia) >= fim)
        .map(|l| l.centavos)
        .sum()
}

// ---------- razão ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinhaRazao {
    pub numero: usize,
    pub data: String,
    pub historico: String,
    /// Contas do outro lado do lançamento.
    pub contrapartida: String,
    pub debito: f64,
    pub credito: f64,
    /// Saldo corrente com sinal pela natureza da conta.
    pub saldo: f64,
    pub origem: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Razao {
    pub conta: Conta,
    pub de: String,
    pub ate: String,
    pub saldo_anterior: f64,
    pub debitos: f64,
    pub creditos: f64,
    pub saldo_final: f64,
    /// Linhas além do limite não vêm (os totais contam todas).
    pub linhas: Vec<LinhaRazao>,
    pub total_linhas: usize,
    /// false: a leitura parou ao encher a página e `total_linhas` é só o que foi lido.
    pub linhas_completas: bool,
}

impl Contabilidade {
    /// Razão de uma conta (analítica, ou sintética: soma das filhas).
    pub fn razao(&self, codigo: &str, de: &str, ate: &str, limite: usize) -> Result<Razao, String> {
        self.razao_interno(codigo, de, ate, limite, None).map(|(r, _)| r)
    }

    /// Títulos (origem) dos lançamentos com data no período que mexem na conta
    /// (ou numa filha, se sintética), e se há algum sem título (abertura). Serve
    /// para ler do banco só o que importa.
    pub fn origens_da_conta(&self, codigo: &str, de: &str, ate: &str) -> Result<(std::collections::BTreeSet<i64>, bool), String> {
        let (ini, fim, _) = limites(de, ate)?;
        let dentro = |c: &str| c == codigo || c.starts_with(&format!("{codigo}."));
        let mut origens = std::collections::BTreeSet::new();
        let mut sem_titulo = false;
        for l in self.diario.iter().filter(|l| l.data.as_str() >= ini.as_str() && l.data.as_str() < fim.as_str()) {
            if l.partidas.iter().any(|p| dentro(&p.conta)) {
                match l.origem {
                    Some(o) => {
                        origens.insert(o);
                    }
                    None => sem_titulo = true,
                }
            }
        }
        Ok((origens, sem_titulo))
    }

    /// Saldo da conta antes do período, em centavos (débito − crédito), com a
    /// regra do exercício: o que ele diria de saldo anterior no razão.
    pub fn saldo_antes(&self, codigo: &str, de: &str) -> Result<i64, String> {
        self.razao_interno(codigo, de, de, 0, None).map(|(_, a)| a)
    }

    /// Razão de um diário que tem só os títulos do período (recorte): o saldo
    /// anterior vem de fora (`saldo_antes` sobre a base inteira) e só os
    /// lançamentos com data dentro do período contam.
    pub fn razao_recorte(&self, codigo: &str, de: &str, ate: &str, limite: usize, anterior: i64) -> Result<Razao, String> {
        self.razao_interno(codigo, de, ate, limite, Some(anterior)).map(|(r, _)| r)
    }

    fn razao_interno(&self, codigo: &str, de: &str, ate: &str, limite: usize, anterior_dado: Option<i64>) -> Result<(Razao, i64), String> {
        let conta = self.conta(codigo).ok_or_else(|| format!("conta {codigo} não existe no plano"))?.clone();
        let (ini, fim, exercicio) = limites(de, ate)?;
        let dentro = |c: &str| c == codigo || c.starts_with(&format!("{codigo}."));
        let s = if conta.natureza == 'D' { 1 } else { -1 };
        let mut anterior = anterior_dado.unwrap_or(0);
        let (mut tdb, mut tcr) = (0i64, 0i64);
        let mut linhas = Vec::new();
        let mut total_linhas = 0;
        let resultado = eh_resultado(codigo);
        let acumulados = dentro(ACUMULADOS);
        for l in &self.diario {
            if l.data.as_str() >= fim.as_str() {
                break;
            }
            let (mut db, mut cr) = (0i64, 0i64);
            for p in l.partidas.iter().filter(|p| dentro(&p.conta)) {
                db += p.debito;
                cr += p.credito;
            }
            if l.data.as_str() < ini.as_str() {
                if anterior_dado.is_some() {
                    continue;
                }
                // resultado de exercícios anteriores: sai da conta de resultado e entra em acumulados
                let anterior_ao_exercicio = l.data.as_str() < exercicio.as_str();
                if resultado && anterior_ao_exercicio {
                    continue;
                }
                anterior += db - cr;
                if acumulados && anterior_ao_exercicio {
                    anterior += l.partidas.iter().filter(|p| eh_resultado(&p.conta)).map(|p| p.debito - p.credito).sum::<i64>();
                }
                continue;
            }
            if db == 0 && cr == 0 {
                continue;
            }
            tdb += db;
            tcr += cr;
            total_linhas += 1;
            if linhas.len() < limite {
                let mut outras: Vec<String> = l.partidas.iter().filter(|p| !dentro(&p.conta)).map(|p| self.nome(&p.conta)).collect();
                outras.dedup();
                linhas.push(LinhaRazao {
                    numero: l.numero,
                    data: l.data.clone(),
                    historico: l.historico.clone(),
                    contrapartida: outras.join(" + "),
                    debito: reais(db),
                    credito: reais(cr),
                    saldo: reais(s * (anterior + tdb - tcr)),
                    origem: l.origem,
                });
            }
        }
        let r = Razao {
            conta,
            de: de.into(),
            ate: ate.into(),
            saldo_anterior: reais(s * anterior),
            debitos: reais(tdb),
            creditos: reais(tcr),
            saldo_final: reais(s * (anterior + tdb - tcr)),
            linhas,
            total_linhas,
            linhas_completas: true,
        };
        Ok((r, anterior))
    }

    /// Lançamentos do diário no período, a partir de `inicio` (paginação).
    pub fn diario_periodo(&self, de: &str, ate: &str, inicio: usize, limite: usize) -> Result<(Vec<LancamentoDiario>, usize), String> {
        let (ini, fim, _) = limites(de, ate)?;
        let doperiodo: Vec<&LancamentoContabil> = self.diario.iter().filter(|l| l.data.as_str() >= ini.as_str() && l.data.as_str() < fim.as_str()).collect();
        let total = doperiodo.len();
        let pagina = doperiodo
            .into_iter()
            .skip(inicio)
            .take(limite)
            .map(|l| LancamentoDiario {
                numero: l.numero,
                data: l.data.clone(),
                evento: l.evento.clone(),
                historico: l.historico.clone(),
                origem: l.origem,
                partidas: l
                    .partidas
                    .iter()
                    .map(|p| PartidaDiario { conta: p.conta.clone(), nome: self.nome(&p.conta), debito: reais(p.debito), credito: reais(p.credito) })
                    .collect(),
            })
            .collect();
        Ok((pagina, total))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PartidaDiario {
    pub conta: String,
    pub nome: String,
    pub debito: f64,
    pub credito: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LancamentoDiario {
    pub numero: usize,
    pub data: String,
    pub evento: String,
    pub historico: String,
    pub origem: Option<i64>,
    pub partidas: Vec<PartidaDiario>,
}

#[cfg(test)]
mod testes {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn lanc(id: i64, tipo: &str, comp: &str, pag: Option<&str>, centavos: i64, pago: Option<i64>, cat: Option<&str>, banco: Option<&str>) -> Lancamento {
        Lancamento {
            id,
            tipo: tipo.into(),
            data_competencia: comp.into(),
            data_vencimento: None,
            data_pagamento: pag.map(String::from),
            centavos,
            centavos_pagos: pago,
            status: if pag.is_some() { "quitado".into() } else { "aberto".into() },
            descricao: Some(format!("título {id}")),
            categoria: cat.map(String::from),
            contraparte: None,
            fonte: "teste".into(),
            local: None,
            bruto: None,
            conta_bancaria: banco.map(String::from),
        }
    }

    fn livro() -> (Livro, Contexto) {
        let mut grupos = HashMap::new();
        grupos.insert("Vendas".to_string(), "receita_bruta".to_string());
        grupos.insert("Aluguel".to_string(), "despesas_operacionais".to_string());
        grupos.insert("Aporte".to_string(), "nao_operacional".to_string());
        let lancamentos = vec![
            // vendido em jan, recebido em fev com juros de R$ 5
            lanc(1, "receita", "2026-01-10", Some("2026-02-05"), 100_000, Some(100_500), Some("Vendas"), Some("Banco A")),
            // vendido em fev, ainda em aberto
            lanc(2, "receita", "2026-02-15", None, 50_000, None, Some("Vendas"), None),
            // aluguel de fev pago em fev com desconto de R$ 10
            lanc(3, "despesa", "2026-02-01", Some("2026-02-03"), 30_000, Some(29_000), Some("Aluguel"), Some("Banco A")),
            // despesa sem categoria, em aberto
            lanc(4, "despesa", "2026-02-20", None, 7_000, None, None, None),
            // aporte do sócio, fora da DRE
            lanc(5, "receita", "2026-02-02", Some("2026-02-02"), 200_000, None, Some("Aporte"), Some("Banco A")),
            // venda de dez/2025 recebida em jan: resultado do exercício anterior
            lanc(6, "receita", "2025-12-20", Some("2026-01-05"), 40_000, None, Some("Vendas"), Some("Banco A")),
        ];
        let ctx = Contexto {
            ordem_categorias: [("Vendas".to_string(), 1), ("Aluguel".to_string(), 2)].into_iter().collect(),
            categorias: Vec::new(),
            contas_bancarias: vec![ContaBancaria { nome: "Banco A".into(), saldo_inicial: 10_000, data_saldo_inicial: Some("2025-12-01".into()) }],
        };
        (Livro { lancamentos, grupos, ..Default::default() }, ctx)
    }

    fn linha<'a>(b: &'a Balancete, cod: &str) -> &'a LinhaBalancete {
        b.linhas.iter().find(|l| l.codigo == cod).unwrap_or_else(|| panic!("sem linha {cod}"))
    }

    #[test]
    fn diario_fecha_e_segue_as_regras() {
        let (livro, ctx) = livro();
        let cont = Contabilidade::gerar(&livro, &ctx);
        assert!(cont.diario.iter().all(|l| l.partidas.iter().map(|p| p.debito - p.credito).sum::<i64>() == 0));
        // 1 abertura + 6 competências + 4 pagamentos
        assert_eq!(cont.diario.len(), 11);
        assert_eq!(cont.diario[0].evento, "abertura");
        let rec = cont.diario.iter().find(|l| l.origem == Some(1) && l.evento == "pagamento").unwrap();
        assert_eq!(rec.partidas, vec![d("1.1.1.01.001", 100_500), c(CLIENTES, 100_000), c(JUROS_RECEBIDOS, 500)]);
        let alu = cont.diario.iter().find(|l| l.origem == Some(3) && l.evento == "pagamento").unwrap();
        assert_eq!(alu.partidas, vec![d(FORNECEDORES, 30_000), c("1.1.1.01.001", 29_000), c(DESCONTOS_OBTIDOS, 1_000)]);
        let aporte = cont.diario.iter().find(|l| l.origem == Some(5) && l.evento == "competencia").unwrap();
        assert_eq!(aporte.partidas[1].conta, TRANSITORIA);
        assert_eq!(cont.conta("3.1.001").unwrap().nome, "Vendas");
        assert_eq!(cont.conta("4.2.001").unwrap().nome, "Aluguel");
        assert_eq!(cont.conta("4.9.000").unwrap().nome, "Despesas sem categoria");
        assert!(cont.conta(CAIXA_SEM_CONTA).is_none(), "todo pagamento tem banco");
    }

    #[test]
    fn balancete_confere_tudo() {
        let (livro, ctx) = livro();
        let cont = Contabilidade::gerar(&livro, &ctx);
        let b = cont.balancete("2026-02", "2026-02", &livro).unwrap();
        for cf in &b.conferencias {
            if cf.nome.starts_with("Movimentos fora") {
                assert!(!cf.ok, "aporte aguarda classificação");
            } else {
                assert!(cf.ok, "{}: {}", cf.nome, cf.detalhe);
            }
        }
        assert_eq!(b.total_debitos, b.total_creditos);
        // Banco A: 100 (abertura) + 400 (jan) + 1005 − 290 + 2000 = 3215
        let banco = linha(&b, "1.1.1.01.001");
        assert_eq!((banco.saldo_anterior, banco.saldo_final), (500.0, 3215.0));
        // Clientes: jan 1000 em aberto; fev recebe 1000 e vende 500 + aporte 2000 recebido
        assert_eq!(linha(&b, CLIENTES).saldo_final, 500.0);
        assert_eq!(linha(&b, FORNECEDORES).saldo_final, 70.0);
        // resultado de fevereiro: 500 vendas − 300 aluguel − 70 sem categoria + 5 juros + 10 desconto
        assert_eq!(b.resultado, 145.0);
        // a venda de dez/2025 já está em acumulados; a de jan/2026 fica no resultado do exercício
        assert_eq!(linha(&b, ACUMULADOS).saldo_anterior, 400.0);
        assert_eq!(linha(&b, "3.1.001").saldo_anterior, 1000.0);
        assert_eq!(b.resultado_exercicio, 1145.0);
    }

    /// Baixa da P8: num mês sem movimento, o aviso dizia "R$ 0,00 em transferências aguardam a conta certa".
    #[test]
    fn fora_do_resultado_de_meses_anteriores_nao_diz_zero() {
        let (livro, ctx) = livro();
        let cont = Contabilidade::gerar(&livro, &ctx);
        let aviso = |comp: &str| cont.balancete(comp, comp, &livro).unwrap().conferencias.into_iter().find(|c| c.nome.starts_with("Movimentos fora")).unwrap().detalhe;
        assert!(aviso("2026-02").starts_with("R$ 2.000,00 em transferências"), "{}", aviso("2026-02"));
        let depois = aviso("2026-03");
        assert!(!depois.contains("R$ 0,00") && depois.contains("meses anteriores") && depois.contains("R$ 2.000,00"), "{depois}");
    }

    #[test]
    fn razao_com_saldo_corrente_e_contrapartida() {
        let (livro, ctx) = livro();
        let cont = Contabilidade::gerar(&livro, &ctx);
        let r = cont.razao("1.1.1.01.001", "2026-02", "2026-02", 100).unwrap();
        assert_eq!(r.saldo_anterior, 500.0);
        assert_eq!(r.linhas.len(), 3);
        assert_eq!(r.linhas.last().unwrap().saldo, r.saldo_final);
        assert_eq!(r.saldo_final, 3215.0);
        assert!(r.linhas.iter().any(|l| l.contrapartida.contains("Juros e acréscimos recebidos")));
        // conta sintética soma as filhas
        let receitas = cont.razao("3", "2026-01", "2026-02", 100).unwrap();
        assert_eq!(receitas.saldo_final, 1515.0);
        // o resultado de 2025 não aparece como saldo anterior das receitas de 2026
        assert_eq!(receitas.saldo_anterior, 0.0);
        let acum = cont.razao(ACUMULADOS, "2026-01", "2026-01", 10).unwrap();
        assert_eq!(acum.saldo_anterior, 400.0);
        assert!(cont.razao("9.9", "2026-01", "2026-01", 10).is_err());
    }

    #[test]
    fn razao_do_recorte_igual_ao_da_base_inteira() {
        let (livro, ctx) = livro();
        let cont = Contabilidade::gerar(&livro, &ctx);
        // recorte: só os títulos com competência ou pagamento em fevereiro
        let recorte = Livro {
            lancamentos: livro
                .lancamentos
                .iter()
                .filter(|l| l.data_competencia.starts_with("2026-02") || l.data_pagamento.as_deref().is_some_and(|p| p.starts_with("2026-02")))
                .cloned()
                .collect(),
            grupos: livro.grupos.clone(),
            ..Default::default()
        };
        let mut ctx2 = ctx.clone();
        ctx2.categorias = vec![("Vendas".into(), "receita".into()), ("Aluguel".into(), "despesa".into())];
        let parcial = Contabilidade::gerar(&recorte, &ctx2);
        for cod in ["1.1.1.01.001", CLIENTES, FORNECEDORES, "3.1.001", "4.2.001", "3"] {
            let cheio = cont.razao(cod, "2026-02", "2026-02", 100).unwrap();
            let r = parcial.razao_recorte(cod, "2026-02", "2026-02", 100, cont.saldo_antes(cod, "2026-02").unwrap()).unwrap();
            assert_eq!((r.saldo_anterior, r.debitos, r.creditos, r.saldo_final), (cheio.saldo_anterior, cheio.debitos, cheio.creditos, cheio.saldo_final), "{cod}");
            assert_eq!(r.linhas.len(), cheio.linhas.len(), "{cod}");
        }
    }

    #[test]
    fn periodo_invalido_e_paginacao_do_diario() {
        let (livro, ctx) = livro();
        let cont = Contabilidade::gerar(&livro, &ctx);
        assert!(cont.balancete("2026-03", "2026-02", &livro).is_err());
        assert!(cont.balancete("fev", "2026-02", &livro).is_err());
        let (pag, total) = cont.diario_periodo("2026-02", "2026-02", 0, 3).unwrap();
        assert_eq!((pag.len(), total), (3, 7));
        assert!(pag.windows(2).all(|w| w[0].data <= w[1].data));
    }

    #[test]
    fn sem_conta_bancaria_e_sem_data_viram_pendencia() {
        let mut l = lanc(1, "despesa", "2026-03-01", None, 1_000, None, Some("Aluguel"), None);
        l.status = "quitado".into();
        let livro = Livro { lancamentos: vec![l], ..Default::default() };
        let cont = Contabilidade::gerar(&livro, &Contexto::default());
        assert_eq!(cont.pagos_sem_data, 1);
        let b = cont.balancete("2026-03", "2026-03", &livro).unwrap();
        let nomes: Vec<&str> = b.conferencias.iter().filter(|c| !c.ok).map(|c| c.nome.as_str()).collect();
        assert!(nomes.contains(&"Pagamentos com conta bancária"), "{nomes:?}");
        assert!(nomes.contains(&"Pagamentos com data"), "{nomes:?}");
    }
}
