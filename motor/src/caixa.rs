//! Caixa das próximas 13 semanas: semana a semana, quanto entra, quanto sai e
//! o saldo previsto, com a regra de cada valor. "Vai faltar R$ X na semana de
//! dd/mm" sai daqui, calculado em código.
//!
//! De onde vem cada valor:
//! - **Saldo de partida**: extrato bancário até a data base (o último dia com
//!   extrato).
//! - **Títulos em aberto**: a pagar no vencimento. A receber no vencimento
//!   mais o atraso típico daquele cliente (mediana do histórico). A receber
//!   vencido há mais de 30 dias não entra: fica à parte como duvidoso.
//! - **Contas mensais** (aparecem em cada um dos últimos 3 períodos de 30 dias,
//!   no máximo 2 vezes em cada): repetem no dia típico do mês, pela mediana
//!   dos 3 períodos, quando ainda não há título lançado perto dessa data.
//! - **Contas frequentes** (mais de 2 vezes por período, como vendas e
//!   compras de insumo): média semanal dos últimos 90 dias, a partir de hoje
//!   mais o prazo típico entre a competência e o pagamento (antes disso, quem
//!   entra ou sai são os títulos já lançados).
//! - **Receita lançada somada** (1 ou 2 lançamentos por período, sem cliente em
//!   nenhum, ou 2 em todos os períodos, como "vendas da 1ª quinzena"): a data do
//!   lançamento não é a data em que o dinheiro entra. Sem data diária confiável, o
//!   valor típico do período é espalhado pelos dias, por igual (valor ÷ 30 por dia),
//!   e não cai inteiro num dia só, o que criaria uma falta de caixa que não existe.
//!   A hipótese aparece na tela (`hipoteses`).
//! - Contas que não aparecem nos 3 períodos ficam de fora (irregulares).
//! - **Transferência entre contas da empresa** (os dois lados, pagos e em
//!   aberto) fica de fora: o dinheiro só muda de conta, o caixa total não muda.
//!
//! A IA explica e sugere a partir daqui; não refaz a conta.

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::simples::brl;
use crate::util::{iso, qtd};

pub const SEMANAS: i64 = 13;
/// Recebível vencido há mais que isso fica fora da previsão (duvidoso).
pub const DIAS_DUVIDOSO: i64 = 30;
/// Janela do histórico usado para achar o que se repete.
pub const DIAS_HISTORICO: i64 = 90;
/// Título lançado a até tantos dias da data típica cobre a conta mensal daquele mês.
const DIAS_COBERTURA: i64 = 10;
/// Itens listados por semana (os maiores); o resto vai somado em `outros_*`. Os totais usam todos.
pub const ITENS_POR_SEMANA: usize = 40;

/// Título em aberto (contas a receber ou a pagar).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TituloAberto {
    /// receita | despesa
    pub tipo: String,
    /// Valor positivo, em centavos.
    pub centavos: i64,
    /// AAAA-MM-DD
    pub vencimento: String,
    pub contraparte: Option<String>,
    pub categoria: String,
    pub descricao: Option<String>,
    /// Transferência entre contas da própria empresa: fica fora da previsão.
    #[serde(default)]
    pub transferencia: bool,
}

/// Título já quitado: o histórico de onde saem atrasos e recorrências.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TituloPago {
    pub tipo: String,
    pub centavos: i64,
    pub competencia: String,
    pub vencimento: Option<String>,
    pub pagamento: String,
    pub contraparte: Option<String>,
    pub categoria: String,
    /// Transferência entre contas da própria empresa: fica fora da previsão.
    #[serde(default)]
    pub transferencia: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EntradaCaixa {
    /// Último dia conhecido (normalmente o último dia do extrato).
    pub data_base: String,
    /// Saldo bancário na data base; None sem extrato.
    pub saldo_centavos: Option<i64>,
    pub abertos: Vec<TituloAberto>,
    /// Quitados nos últimos 90 dias até a data base.
    pub pagos: Vec<TituloPago>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ItemCaixa {
    pub data: String,
    /// entrada | saida
    pub sentido: String,
    /// titulo | mensal | frequente | espalhada
    pub origem: String,
    pub descricao: String,
    pub valor: f64,
    /// Por que entra nesta data, com o número.
    pub regra: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SemanaCaixa {
    pub semana: i64,
    pub inicio: String,
    pub fim: String,
    pub saldo_inicial: f64,
    pub entradas: f64,
    pub saidas: f64,
    pub saldo_final: f64,
    /// Os maiores itens da semana (até `ITENS_POR_SEMANA`), em ordem de data.
    pub itens: Vec<ItemCaixa>,
    /// Itens menores que ficaram fora da lista (já somados em entradas e saídas).
    #[serde(default)]
    pub outros_qtd: usize,
    #[serde(default)]
    pub outros_entradas: f64,
    #[serde(default)]
    pub outros_saidas: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PrevisaoCaixa {
    pub data_base: String,
    /// false = sem extrato: o "saldo" é só o acumulado do fluxo, partindo de zero.
    pub tem_saldo: bool,
    pub saldo_atual: f64,
    pub semanas: Vec<SemanaCaixa>,
    pub menor_saldo: f64,
    /// Semana (1..13) do menor saldo.
    pub semana_menor: i64,
    /// Primeira semana com saldo final negativo.
    pub primeira_negativa: Option<i64>,
    /// Quanto falta no pior momento (0 se o caixa cobre ou se não há extrato para saber).
    pub falta: f64,
    /// Recebíveis vencidos há mais de 30 dias (fora da previsão): os maiores, até `ITENS_POR_SEMANA`.
    pub duvidosos: Vec<ItemCaixa>,
    /// Quantos são ao todo (o total em reais está em `total_duvidoso`).
    #[serde(default)]
    pub duvidosos_qtd: usize,
    pub total_duvidoso: f64,
    pub resumo: String,
    /// O que dá para fazer, com o valor.
    pub alavancas: Vec<String>,
    /// As regras usadas, com os números.
    pub premissas: Vec<String>,
    /// Hipóteses que mudam a previsão e que a tela mostra em destaque (receita lançada somada, espalhada pelos dias).
    #[serde(default)]
    pub hipoteses: Vec<String>,
}

fn r(c: i64) -> f64 {
    c as f64 / 100.0
}

fn data(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

fn dm(d: NaiveDate) -> String {
    format!("{:02}/{:02}", d.day(), d.month())
}

fn mediana(v: &mut [i64]) -> Option<i64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]).div_euclid(2) })
}

fn sentido(tipo: &str) -> &'static str {
    if tipo == "receita" { "entrada" } else { "saida" }
}

/// Dia `dia` do mês de `d` (limitado ao último dia do mês).
fn no_dia(ano: i32, mes: u32, dia: u32) -> Option<NaiveDate> {
    (1..=dia.min(31)).rev().find_map(|d| NaiveDate::from_ymd_opt(ano, mes, d))
}

/// Imposto e folha não se negociam com o fornecedor: ficam fora das sugestões de prazo.
fn negociavel(descricao: &str) -> bool {
    let t = format!(" {} ", crate::util::normalizar_texto(descricao));
    let fixos = [
        "imposto", "irpj", "csll", " iss", "icms", " pis", "cofins", " das ", "simples nacional", "inss", "fgts", "receita federal",
        "sefaz", "prefeitura", "tribut",
    ];
    !fixos.iter().any(|k| t.contains(k)) && !crate::simples::e_folha(descricao)
}

/// Previsão das próximas 13 semanas a partir da data base.
pub fn prever(e: &EntradaCaixa) -> Option<PrevisaoCaixa> {
    let base = data(&e.data_base)?;
    // transferência entre contas da empresa não entra nem sai do caixa total
    let qtd_transf = e.abertos.iter().filter(|t| t.transferencia).count() + e.pagos.iter().filter(|p| p.transferencia).count();
    let sem_transf;
    let e = if qtd_transf == 0 {
        e
    } else {
        sem_transf = EntradaCaixa {
            data_base: e.data_base.clone(),
            saldo_centavos: e.saldo_centavos,
            abertos: e.abertos.iter().filter(|t| !t.transferencia).cloned().collect(),
            pagos: e.pagos.iter().filter(|p| !p.transferencia).cloned().collect(),
        };
        &sem_transf
    };
    let inicio = base + Duration::days(1);
    let fim_horizonte = base + Duration::days(7 * SEMANAS);
    let semana_de = |d: NaiveDate| -> Option<i64> {
        let k = (d - inicio).num_days();
        (0..7 * SEMANAS).contains(&k).then_some(k / 7)
    };
    let mut itens: Vec<(i64, NaiveDate, ItemCaixa, i64)> = Vec::new(); // (semana, data, item, centavos com sinal)
    let mut premissas = Vec::new();
    let mut duvidosos = Vec::new();
    let mut total_duvidoso = 0i64;
    let mut fora_do_horizonte = 0usize;

    // ---- atraso típico de cada cliente (recebimentos)
    let mut atrasos: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut todos_atrasos = Vec::new();
    for p in e.pagos.iter().filter(|p| p.tipo == "receita") {
        let (Some(v), Some(pg)) = (p.vencimento.as_deref().and_then(data), data(&p.pagamento)) else { continue };
        let dias = (pg - v).num_days().max(0);
        todos_atrasos.push(dias);
        if let Some(c) = &p.contraparte {
            atrasos.entry(c.clone()).or_default().push(dias);
        }
    }
    let atraso_geral = mediana(&mut todos_atrasos).unwrap_or(0);
    let mut atraso_de: BTreeMap<String, i64> = BTreeMap::new();
    for (c, mut v) in atrasos {
        if v.len() >= 2 {
            atraso_de.insert(c, mediana(&mut v).unwrap_or(0));
        }
    }
    let atraso = |c: &Option<String>| c.as_ref().and_then(|c| atraso_de.get(c).copied()).unwrap_or(atraso_geral);
    if atraso_geral > 0 || atraso_de.values().any(|d| *d > 0) {
        let mut atrasados: Vec<(&String, &i64)> = atraso_de.iter().filter(|(_, d)| **d > 0).collect();
        atrasados.sort_by_key(|(c, d)| (-**d, (*c).clone()));
        let lista: Vec<String> = atrasados.iter().take(3).map(|(c, d)| format!("{c} ({})", qtd(**d, "dia", "dias"))).collect();
        premissas.push(format!(
            "A receber: vencimento + atraso típico do cliente (mediana do histórico; geral: {}){}.",
            qtd(atraso_geral, "dia", "dias"),
            if lista.is_empty() { String::new() } else { format!(". Quem mais atrasa: {}", lista.join(", ")) }
        ));
    } else {
        premissas.push("A receber: no vencimento (os clientes pagaram em dia nos últimos 90 dias).".into());
    }
    if qtd_transf > 0 {
        premissas.push(format!(
            "Transferência entre contas da empresa fica de fora ({}): o dinheiro só muda de conta, o caixa total não muda.",
            qtd(qtd_transf as i64, "lançamento", "lançamentos")
        ));
    }

    // ---- títulos em aberto
    let mut abertos_por_conta: BTreeMap<(String, String), Vec<NaiveDate>> = BTreeMap::new();
    for t in &e.abertos {
        let Some(venc) = data(&t.vencimento) else { continue };
        // data em que o título deve entrar ou sair: cobre a conta mensal daquele mês
        let esperado = if t.tipo == "receita" { venc + Duration::days(atraso(&t.contraparte)) } else { venc };
        abertos_por_conta.entry((t.tipo.clone(), t.categoria.clone())).or_default().push(esperado);
        let quem = t.contraparte.clone().or_else(|| t.descricao.clone()).unwrap_or_else(|| t.categoria.clone());
        let descricao = format!("{quem} · {}", t.categoria);
        let (quando, regra) = if t.tipo == "receita" {
            let a = atraso(&t.contraparte);
            let previsto = venc + Duration::days(a);
            if previsto > base {
                let regra = if a > 0 {
                    format!("Vence {}; {} costuma pagar {} depois.", dm(venc), quem, qtd(a, "dia", "dias"))
                } else {
                    format!("Vence {}.", dm(venc))
                };
                (previsto, regra)
            } else {
                let vencido = (base - venc).num_days();
                if vencido > DIAS_DUVIDOSO {
                    total_duvidoso += t.centavos;
                    duvidosos.push(ItemCaixa {
                        data: iso(venc),
                        sentido: "entrada".into(),
                        origem: "titulo".into(),
                        descricao,
                        valor: r(t.centavos),
                        regra: format!("Vencido há {vencido} dias: fica fora da previsão até ser cobrado."),
                    });
                    continue;
                }
                (inicio, format!("Vencido há {}: previsto para a primeira semana.", qtd(vencido, "dia", "dias")))
            }
        } else if venc > base {
            (venc, format!("Vence {}.", dm(venc)))
        } else {
            (inicio, format!("Venceu {} e segue em aberto: previsto para a primeira semana.", dm(venc)))
        };
        let Some(s) = semana_de(quando) else {
            fora_do_horizonte += 1;
            continue;
        };
        let sinal = if t.tipo == "receita" { 1 } else { -1 };
        itens.push((
            s,
            quando,
            ItemCaixa { data: iso(quando), sentido: sentido(&t.tipo).into(), origem: "titulo".into(), descricao, valor: r(t.centavos), regra },
            sinal * t.centavos,
        ));
    }

    // ---- o que se repete (últimos 90 dias, em 3 períodos de 30)
    struct Conta {
        periodos: [i64; 3],
        qtd: i64,
        dias: Vec<i64>,
        prazos: Vec<i64>,
        /// Lançamentos em cada período.
        quantos: [i64; 3],
        com_contraparte: bool,
    }
    let mut contas: BTreeMap<(String, String), Conta> = BTreeMap::new();
    for p in &e.pagos {
        let Some(pg) = data(&p.pagamento) else { continue };
        let atras = (base - pg).num_days();
        if !(0..DIAS_HISTORICO).contains(&atras) {
            continue;
        }
        let periodo = (2 - atras / 30) as usize; // 0 = mais antigo
        let c = contas
            .entry((p.tipo.clone(), p.categoria.clone()))
            .or_insert_with(|| Conta { periodos: [0; 3], qtd: 0, dias: vec![], prazos: vec![], quantos: [0; 3], com_contraparte: false });
        c.periodos[periodo] += p.centavos;
        c.quantos[periodo] += 1;
        c.com_contraparte |= p.contraparte.is_some();
        c.qtd += 1;
        c.dias.push(pg.day() as i64);
        if let Some(comp) = data(&p.competencia) {
            c.prazos.push((pg - comp).num_days().max(0));
        }
    }
    let mut irregulares = (0usize, 0i64);
    let mut hipoteses = Vec::new();
    for ((tipo, categoria), mut c) in contas {
        if c.periodos.contains(&0) {
            irregulares = (irregulares.0 + 1, irregulares.1 + c.periodos.iter().sum::<i64>());
            continue;
        }
        let sinal = if tipo == "receita" { 1 } else { -1 };
        let somada = tipo == "receita" && c.qtd <= 6 && (!c.com_contraparte || c.quantos.iter().all(|q| *q == 2));
        if somada {
            // receita lançada somada: o valor típico do período, espalhado pelos dias
            let mut ps = c.periodos.to_vec();
            let valor = mediana(&mut ps).unwrap_or(0);
            let vezes = (c.qtd + 1) / 3;
            let por_dia = (valor + 15) / 30;
            let texto = format!(
                "{categoria}: lançada {} por mês, somada, sem a data de cada venda. Hipótese da previsão: entra por igual todo dia, {} por mês (mediana dos últimos 3 meses) ÷ 30 = {} por dia. Se o dinheiro entra em datas certas (repasse, cartão), lance cada entrada com a data dela.",
                if vezes <= 1 { "uma vez".to_string() } else { format!("{vezes} vezes") },
                brl(r(valor)),
                brl(r(por_dia)),
            );
            premissas.push(texto.clone());
            hipoteses.push(texto);
            // acumulado arredondado: a soma das semanas fecha com valor × dias ÷ 30, ao centavo
            let ate = |dias: i64| (valor * dias + 15) / 30;
            for s in 0..SEMANAS {
                let v = ate(7 * (s + 1)) - ate(7 * s);
                if v == 0 {
                    continue;
                }
                let ini = inicio + Duration::days(7 * s);
                itens.push((
                    s,
                    ini,
                    ItemCaixa {
                        data: iso(ini),
                        sentido: sentido(&tipo).into(),
                        origem: "espalhada".into(),
                        descricao: format!("{categoria} (estimado)"),
                        valor: r(v),
                        regra: format!("7 dias × {} por mês ÷ 30 (lançada somada, sem data de cada venda).", brl(r(valor))),
                    },
                    sinal * v,
                ));
            }
        } else if c.qtd <= 6 {
            // mensal: valor típico no dia típico
            let mut ps = c.periodos.to_vec();
            let valor = mediana(&mut ps).unwrap_or(0);
            let dia = mediana(&mut c.dias).unwrap_or(1).clamp(1, 31) as u32;
            let mut mes = NaiveDate::from_ymd_opt(base.year(), base.month(), 1)?;
            while mes <= fim_horizonte {
                if let Some(d) = no_dia(mes.year(), mes.month(), dia)
                    && d > base
                    && d <= fim_horizonte
                {
                    let coberto = abertos_por_conta
                        .get(&(tipo.clone(), categoria.clone()))
                        .is_some_and(|v| v.iter().any(|x| (*x - d).num_days().abs() <= DIAS_COBERTURA));
                    if !coberto && let Some(s) = semana_de(d) {
                        itens.push((
                            s,
                            d,
                            ItemCaixa {
                                data: iso(d),
                                sentido: sentido(&tipo).into(),
                                origem: "mensal".into(),
                                descricao: categoria.clone(),
                                valor: r(valor),
                                regra: format!(
                                    "Todo mês por volta do dia {dia}; valor típico {} (mediana dos últimos 3 meses).",
                                    brl(r(valor))
                                ),
                            },
                            sinal * valor,
                        ));
                    }
                }
                mes = mes.checked_add_months(chrono::Months::new(1))?;
            }
        } else {
            // frequente: média semanal, a partir do prazo típico
            let total: i64 = c.periodos.iter().sum();
            let semanal = (total * 7 + DIAS_HISTORICO / 2) / DIAS_HISTORICO;
            let prazo = mediana(&mut c.prazos).unwrap_or(0);
            let comeca = inicio + Duration::days(prazo);
            premissas.push(format!(
                "{categoria}: {} por semana (média dos últimos 90 dias: {} ÷ 90 × 7), a partir de {} (prazo típico de {prazo} dias entre a {} e o {}).",
                brl(r(semanal)),
                brl(r(total)),
                dm(comeca),
                if tipo == "receita" { "venda" } else { "compra" },
                if tipo == "receita" { "recebimento" } else { "pagamento" },
            ));
            for s in 0..SEMANAS {
                let ini = inicio + Duration::days(7 * s);
                let dias_validos = (ini + Duration::days(7) - comeca.max(ini)).num_days().clamp(0, 7);
                if dias_validos == 0 {
                    continue;
                }
                let valor = (semanal * dias_validos + 3) / 7;
                let regra = if dias_validos == 7 {
                    format!("Média semanal dos últimos 90 dias ({}).", brl(r(semanal)))
                } else {
                    format!("{dias_validos} de 7 dias a partir de {} × {} por semana.", dm(comeca), brl(r(semanal)))
                };
                itens.push((
                    s,
                    comeca.max(ini),
                    ItemCaixa {
                        data: iso(comeca.max(ini)),
                        sentido: sentido(&tipo).into(),
                        origem: "frequente".into(),
                        descricao: format!("{categoria} (estimado)"),
                        valor: r(valor),
                        regra,
                    },
                    sinal * valor,
                ));
            }
        }
    }
    if irregulares.0 > 0 {
        premissas.push(format!(
            "{} {} sem repetição nos últimos 3 meses {} de fora ({} no período).",
            irregulares.0,
            if irregulares.0 == 1 { "conta" } else { "contas" },
            if irregulares.0 == 1 { "fica" } else { "ficam" },
            brl(r(irregulares.1.abs()))
        ));
    }
    if fora_do_horizonte > 0 {
        premissas.push(format!("{} depois das 13 semanas e não {}.", qtd(fora_do_horizonte, "título vence", "títulos vencem"), if fora_do_horizonte == 1 { "entra" } else { "entram" }));
    }

    // ---- semana a semana
    itens.sort_by(|a, b| (a.0, a.1, b.3.abs()).cmp(&(b.0, b.1, a.3.abs())));
    let tem_saldo = e.saldo_centavos.is_some();
    let saldo0 = e.saldo_centavos.unwrap_or(0);
    premissas.insert(
        0,
        if tem_saldo {
            format!("Saldo de partida: {} no extrato em {}.", brl(r(saldo0)), dm(base))
        } else {
            "Sem extrato bancário: o saldo parte de zero e mostra só o acumulado do fluxo.".into()
        },
    );
    let mut saldo = saldo0;
    let mut semanas = Vec::new();
    let (mut menor, mut semana_menor, mut primeira_negativa) = (i64::MAX, 1, None);
    for s in 0..SEMANAS {
        let ini = inicio + Duration::days(7 * s);
        let da_semana: Vec<&(i64, NaiveDate, ItemCaixa, i64)> = itens.iter().filter(|x| x.0 == s).collect();
        let ent: i64 = da_semana.iter().filter(|x| x.3 > 0).map(|x| x.3).sum();
        let sai: i64 = -da_semana.iter().filter(|x| x.3 < 0).map(|x| x.3).sum::<i64>();
        // lista só os maiores (por valor), de volta em ordem de data
        let mut por_valor = da_semana.clone();
        por_valor.sort_by_key(|x| std::cmp::Reverse(x.3.abs()));
        let outros = por_valor.split_off(por_valor.len().min(ITENS_POR_SEMANA));
        let mut listados = por_valor;
        listados.sort_by(|a, b| (a.1, b.3.abs()).cmp(&(b.1, a.3.abs())));
        let saldo_ini = saldo;
        saldo += ent - sai;
        if saldo < menor {
            menor = saldo;
            semana_menor = s + 1;
        }
        if tem_saldo && saldo < 0 && primeira_negativa.is_none() {
            primeira_negativa = Some(s + 1);
        }
        semanas.push(SemanaCaixa {
            semana: s + 1,
            inicio: iso(ini),
            fim: iso(ini + Duration::days(6)),
            saldo_inicial: r(saldo_ini),
            entradas: r(ent),
            saidas: r(sai),
            saldo_final: r(saldo),
            itens: listados.iter().map(|x| x.2.clone()).collect(),
            outros_qtd: outros.len(),
            outros_entradas: r(outros.iter().filter(|x| x.3 > 0).map(|x| x.3).sum()),
            outros_saidas: r(-outros.iter().filter(|x| x.3 < 0).map(|x| x.3).sum::<i64>()),
        });
    }
    // sem extrato não há saldo de partida: o acumulado negativo não quer dizer que falta caixa
    let falta = if tem_saldo { (-menor).max(0) } else { 0 };
    let ini_menor = data(&semanas[(semana_menor - 1) as usize].inicio)?;

    // ---- resumo e alavancas
    let resumo = if !tem_saldo {
        let liquido = saldo - saldo0;
        format!(
            "Sem extrato bancário, não dá para dizer se falta caixa. Nas próximas 13 semanas entram {} e saem {} (líquido {}).",
            brl(r(itens.iter().filter(|x| x.3 > 0).map(|x| x.3).sum())),
            brl(r(-itens.iter().filter(|x| x.3 < 0).map(|x| x.3).sum::<i64>())),
            brl(r(liquido))
        )
    } else if falta > 0 {
        let primeira = primeira_negativa.unwrap_or(semana_menor);
        let ini_neg = data(&semanas[(primeira - 1) as usize].inicio)?;
        let quando = if primeira == semana_menor {
            String::new()
        } else {
            format!(" O saldo fica negativo a partir da semana de {}.", dm(ini_neg))
        };
        format!("Vai faltar {} na semana de {} (saldo previsto de {}).{quando}", brl(r(falta)), dm(ini_menor), brl(r(menor)))
    } else {
        format!(
            "O caixa cobre as próximas 13 semanas. O menor saldo previsto é {} na semana de {}.",
            brl(r(menor)),
            dm(ini_menor)
        )
    };
    let mut alavancas = Vec::new();
    if tem_saldo && falta > 0 && total_duvidoso > 0 {
        let cobre = if total_duvidoso >= falta {
            "cobre a falta inteira".to_string()
        } else {
            format!("cobre {}% da falta", total_duvidoso * 100 / falta)
        };
        alavancas.push(format!(
            "Cobrar os recebíveis vencidos há mais de {DIAS_DUVIDOSO} dias ({}) {cobre}.",
            brl(r(total_duvidoso))
        ));
    }
    if tem_saldo && falta > 0 {
        // saídas negociáveis nas semanas que levam ao aperto (imposto e folha não entram)
        let desde = primeira_negativa.unwrap_or(semana_menor) - 3;
        let mut saidas: Vec<&(i64, NaiveDate, ItemCaixa, i64)> = itens
            .iter()
            .filter(|x| x.3 < 0 && x.0 >= desde && x.0 < semana_menor && x.2.origem != "frequente" && negociavel(&x.2.descricao))
            .collect();
        saidas.sort_by_key(|x| x.3);
        let maiores: Vec<String> = saidas.iter().take(3).map(|x| format!("{} em {} ({})", x.2.descricao, dm(x.1), brl(x.2.valor))).collect();
        if !maiores.is_empty() {
            alavancas.push(format!("Negociar prazo das maiores saídas até lá: {}.", maiores.join("; ")));
        }
    }
    if !tem_saldo {
        alavancas.push("Informe o saldo bancário (extrato OFX ou saldo inicial) para a previsão partir do saldo real.".into());
    }

    let duvidosos_qtd = duvidosos.len();
    duvidosos.sort_by(|a, b| b.valor.total_cmp(&a.valor).then_with(|| a.data.cmp(&b.data)));
    duvidosos.truncate(ITENS_POR_SEMANA);
    Some(PrevisaoCaixa {
        data_base: iso(base),
        tem_saldo,
        saldo_atual: r(saldo0),
        semanas,
        menor_saldo: r(menor),
        semana_menor,
        primeira_negativa,
        falta: r(falta),
        duvidosos,
        duvidosos_qtd,
        total_duvidoso: r(total_duvidoso),
        resumo,
        alavancas,
        premissas,
        hipoteses,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pago(tipo: &str, reais: i64, comp: &str, venc: &str, pag: &str, quem: Option<&str>, cat: &str) -> TituloPago {
        TituloPago {
            tipo: tipo.into(),
            centavos: reais * 100,
            competencia: comp.into(),
            vencimento: Some(venc.into()),
            pagamento: pag.into(),
            contraparte: quem.map(String::from),
            categoria: cat.into(),
            transferencia: false,
        }
    }

    fn aberto(tipo: &str, reais: i64, venc: &str, quem: Option<&str>, cat: &str) -> TituloAberto {
        TituloAberto { tipo: tipo.into(), centavos: reais * 100, vencimento: venc.into(), contraparte: quem.map(String::from), categoria: cat.into(), descricao: None, transferencia: false }
    }

    fn entrada() -> EntradaCaixa {
        let mut pagos = vec![];
        // aluguel dia 10, três meses
        for m in ["2026-09-10", "2026-10-10", "2026-11-10"] {
            pagos.push(pago("despesa", 5000, m, m, m, Some("Imobiliária"), "Aluguel"));
        }
        // Hotel paga 10 dias depois do vencimento
        for (v, p) in [("2026-09-20", "2026-09-30"), ("2026-10-20", "2026-10-30"), ("2026-11-20", "2026-11-30")] {
            pagos.push(pago("receita", 3000, v, v, p, Some("Hotel"), "Serviços"));
        }
        // consultoria esporádica (só um período): irregular
        pagos.push(pago("receita", 9000, "2026-11-01", "2026-11-01", "2026-11-01", Some("X"), "Consultoria"));
        EntradaCaixa {
            data_base: "2026-12-01".into(),
            saldo_centavos: Some(6000 * 100),
            abertos: vec![
                aberto("receita", 2000, "2026-12-05", Some("Hotel"), "Serviços"),
                aberto("receita", 700, "2026-10-01", Some("Velho"), "Serviços"),
                aberto("despesa", 5000, "2026-12-09", Some("Imobiliária"), "Aluguel"),
            ],
            pagos,
        }
    }

    #[test]
    fn previsao_fecha_semana_a_semana_e_acha_a_falta() {
        let p = prever(&entrada()).unwrap();
        assert_eq!(p.semanas.len(), 13);
        assert_eq!(p.semanas[0].inicio, "2026-12-02");
        // saldos encadeados
        let mut s = p.saldo_atual;
        for w in &p.semanas {
            assert!((w.saldo_inicial - s).abs() < 1e-9);
            s = w.saldo_inicial + w.entradas - w.saidas;
            assert!((w.saldo_final - s).abs() < 1e-6, "{w:?}");
        }
        // Hotel: vence 05/12 + 10 dias de atraso → 15/12 (semana 3, 16/12..? 02/12+14 = 16/12 → 15/12 é semana 2)
        let hotel = p.semanas.iter().flat_map(|w| &w.itens).find(|i| i.descricao.starts_with("Hotel")).unwrap();
        assert_eq!(hotel.data, "2026-12-15");
        // aluguel de dezembro já lançado (09/12) cobre o mensal do dia 10; janeiro e fevereiro entram como mensal
        let alugueis: Vec<&ItemCaixa> = p.semanas.iter().flat_map(|w| &w.itens).filter(|i| i.descricao.contains("Aluguel")).collect();
        assert_eq!(alugueis.iter().map(|i| i.data.as_str()).collect::<Vec<_>>(), vec!["2026-12-09", "2027-01-10", "2027-02-10"]);
        assert_eq!(alugueis[1].origem, "mensal");
        // recebível vencido há 61 dias é duvidoso
        assert_eq!(p.total_duvidoso, 700.0);
        // 6.000 − 5.000 (09/12) + 2.000 (15/12) + 3.000 (Hotel, dia 30) − 5.000 (10/01) + 3.000 (30/01) − 5.000 (10/02) = −1.000
        assert_eq!(p.menor_saldo, -1000.0);
        assert_eq!(p.falta, 1000.0);
        assert!(p.resumo.starts_with("Vai faltar R$ 1.000,00 na semana de 10/02"), "{}", p.resumo);
        assert!(p.alavancas.iter().any(|a| a.contains("cobre 70% da falta")), "{:?}", p.alavancas);
        assert!(p.premissas.iter().any(|x| x.contains("Hotel (10 dias)")), "{:?}", p.premissas);
        assert!(p.premissas.iter().any(|x| x.contains("1 conta sem repetição nos últimos 3 meses fica de fora")), "{:?}", p.premissas);
    }

    #[test]
    fn frequente_entra_depois_do_prazo_e_sem_extrato_nao_afirma_falta() {
        let mut e = entrada();
        e.saldo_centavos = None;
        // vendas toda semana, recebidas 14 dias depois da venda
        let mut d = data("2026-09-03").unwrap();
        while d <= data("2026-12-01").unwrap() {
            let comp = d - Duration::days(14);
            e.pagos.push(pago("receita", 700, &iso(comp), &iso(d), &iso(d), None, "Vendas"));
            d += Duration::days(7);
        }
        let p = prever(&e).unwrap();
        assert!(!p.tem_saldo && p.resumo.starts_with("Sem extrato"), "{}", p.resumo);
        // sem saldo de partida, acumulado negativo não é falta de caixa
        assert_eq!((p.falta, p.primeira_negativa), (0.0, None));
        let vendas: Vec<&SemanaCaixa> = p.semanas.iter().filter(|w| w.itens.iter().any(|i| i.descricao.starts_with("Vendas"))).collect();
        // começa em 16/12 (02/12 + 14): semana 3 inteira
        assert_eq!(vendas[0].semana, 3);
        assert!(p.alavancas.iter().any(|a| a.contains("saldo bancário")));
    }

    /// Visto à mão na jornada: vendas lançadas por quinzena caíam inteiras no dia típico
    /// e o caixa previa uma falta que só vinha disso (e ia parar no Diagnóstico do cliente).
    #[test]
    fn receita_lancada_por_quinzena_espalha_pelos_dias_e_nao_inventa_falta() {
        let mut pagos = vec![];
        for m in ["2026-09", "2026-10", "2026-11"] {
            for dia in ["15", "28"] {
                let d = format!("{m}-{dia}");
                pagos.push(pago("receita", 10_000, &d, &d, &d, None, "Vendas balcão"));
            }
            let (f, a) = (format!("{m}-05"), format!("{m}-10"));
            pagos.push(pago("despesa", 12_000, &f, &f, &f, Some("Equipe"), "Salários"));
            pagos.push(pago("despesa", 6_000, &a, &a, &a, Some("Imobiliária"), "Aluguel"));
        }
        let e = EntradaCaixa { data_base: "2026-11-30".into(), saldo_centavos: Some(15_000 * 100), abertos: vec![], pagos };
        let p = prever(&e).unwrap();
        // antes: R$ 20.000,00 no dia 21, depois de R$ 18.000,00 de saídas → faltavam R$ 3.000,00 na semana de 08/12
        assert_eq!((p.falta, p.primeira_negativa), (0.0, None), "{}", p.resumo);
        assert!(p.resumo.starts_with("O caixa cobre as próximas 13 semanas"), "{}", p.resumo);
        let vendas: Vec<&ItemCaixa> = p.semanas.iter().flat_map(|w| &w.itens).filter(|i| i.descricao.starts_with("Vendas balcão")).collect();
        assert_eq!(vendas.len(), 13, "uma parte em cada semana");
        assert!(vendas.iter().all(|i| i.origem == "espalhada"));
        // R$ 20.000,00 por mês ÷ 30 × 7 dias = R$ 4.666,67 (acumulado arredondado: fecha ao centavo)
        assert_eq!(vendas[0].valor, 4666.67);
        let soma: i64 = vendas.iter().map(|i| (i.valor * 100.0).round() as i64).sum();
        assert_eq!(soma, (2_000_000 * 91 + 15) / 30);
        assert_eq!(p.hipoteses.len(), 1);
        assert!(p.hipoteses[0].starts_with("Vendas balcão: lançada 2 vezes por mês, somada, sem a data de cada venda."), "{:?}", p.hipoteses);
        assert!(p.hipoteses[0].contains("R$ 20.000,00 por mês (mediana dos últimos 3 meses) ÷ 30 = R$ 666,67 por dia"), "{:?}", p.hipoteses);
        assert!(p.premissas.contains(&p.hipoteses[0]));
        // a receita de contrato, de um cliente só, uma vez por mês, continua no dia em que costuma entrar
        let p = prever(&entrada()).unwrap();
        assert!(p.hipoteses.is_empty() && p.semanas.iter().flat_map(|w| &w.itens).all(|i| i.origem != "espalhada"));
    }

    #[test]
    fn transferencia_entre_contas_nao_muda_o_caixa() {
        let sem = prever(&entrada()).unwrap();
        let mut e = entrada();
        for m in ["2026-09-17", "2026-10-17", "2026-11-17"] {
            for tipo in ["despesa", "receita"] {
                let mut t = pago(tipo, 5000, m, m, m, None, "Transferência entre contas");
                t.transferencia = true;
                e.pagos.push(t);
            }
        }
        for tipo in ["despesa", "receita"] {
            let mut t = aberto(tipo, 5000, "2026-12-17", None, "Transferência entre contas");
            t.transferencia = true;
            e.abertos.push(t);
        }
        let p = prever(&e).unwrap();
        // sem a separação: saída mensal de R$ 5.000,00 no dia 17 e entrada "somada" espalhada por dia
        assert_eq!(p.semanas, sem.semanas);
        assert_eq!((p.falta, p.primeira_negativa, p.hipoteses.clone()), (sem.falta, sem.primeira_negativa, sem.hipoteses.clone()));
        assert!(p.premissas.iter().any(|x| x.starts_with("Transferência entre contas da empresa fica de fora (8 lançamentos)")), "{:?}", p.premissas);
    }

    #[test]
    fn data_invalida_nao_preve() {
        let mut e = entrada();
        e.data_base = "x".into();
        assert!(prever(&e).is_none());
    }

    #[test]
    fn semana_cheia_lista_os_maiores_e_soma_o_resto() {
        let mut e = entrada();
        let antes = prever(&e).unwrap();
        // 100 títulos a pagar na mesma data, de R$ 1 a R$ 100
        let venc = antes.semanas[1].inicio.clone();
        for v in 1..=100 {
            e.abertos.push(aberto("despesa", v, &venc, Some("Fornecedor"), "Compras"));
        }
        let p = prever(&e).unwrap();
        let w = &p.semanas[1];
        assert_eq!(w.itens.len(), ITENS_POR_SEMANA);
        assert!(w.outros_qtd >= 100 - ITENS_POR_SEMANA);
        // os listados mais os outros fecham com as saídas da semana
        let listados: f64 = w.itens.iter().filter(|i| i.sentido == "saida").map(|i| i.valor).sum();
        assert!((listados + w.outros_saidas - w.saidas).abs() < 0.01, "{} + {} != {}", listados, w.outros_saidas, w.saidas);
        assert!((w.saidas - antes.semanas[1].saidas - 5050.0).abs() < 0.01);
        // o maior dos 100 está na lista, o menor não
        assert!(w.itens.iter().any(|i| i.valor == 100.0) && !w.itens.iter().any(|i| i.valor == 1.0));
    }
}
