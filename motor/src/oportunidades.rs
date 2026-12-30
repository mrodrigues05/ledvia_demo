//! Oportunidades da carteira, em reais, com a conta passo a passo.
//!
//! O código encontra e calcula; a IA não entra aqui. Cada oportunidade diz o
//! valor, a natureza do valor (economia por ano, caixa a recuperar, risco a
//! evitar), as premissas e o texto para o cliente — tudo montado com os números
//! calculados abaixo.
//!
//! Tipos:
//! - **fator_r**: empresa do Simples sujeita ao fator R com folha abaixo de 28%
//!   da receita (Anexo V): quanto o DAS cai no Anexo III, menos o INSS do
//!   pró-labore extra. Com folga pequena acima de 28%, vira **risco**.
//! - **despesa_acima**: despesa alta em 2 ou 3 dos últimos 3 meses contra o
//!   padrão (mediana dos 9 meses anteriores); o valor é o excesso anualizado.
//! - **despesa_pico**: um mês só fora do padrão; o valor é o excesso daquele
//!   mês, sem anualizar (a conferir).
//! - **recebiveis_vencidos**: títulos a receber vencidos; o valor é o caixa a
//!   recuperar.
//! - **das_a_mais**: DAS lançado acima da conta com as receitas separadas
//!   (`crate::segregacao`); o valor é o que pode ser pedido de volta.
//! - **falta_de_caixa**: a previsão de 13 semanas (`crate::caixa`) fica no
//!   vermelho; o valor é a falta no pior momento (risco a evitar).

use serde::{Deserialize, Serialize};

use crate::simples::{EstimativaDas, FATOR_R_MINIMO, FATOR_R_MINIMO_CENTESIMOS, arred, brl, folha_minima_c, mes_br, pct};
use crate::util::somar_meses;

/// Contribuição do sócio sobre o pró-labore (contribuinte individual).
pub const INSS_PRO_LABORE: f64 = 0.11;
/// Ressalva da economia que passa pelo pró-labore: o sócio paga imposto de renda sobre o aumento,
/// e ele pode comer o ganho inteiro. A conta do IRPF é do contador.
pub const ANTES_DO_IRPF: &str = "antes do imposto de renda do sócio";
/// Lei 15.270/2025: só texto. A conta do fator R não distribui lucros, então não calcula a retenção.
pub const LUCROS_ACIMA_DE_50_MIL: &str = "Também fica de fora a retenção de 10% sobre os lucros distribuídos: desde 2026, o sócio que recebe mais de R$ 50 mil de lucros da mesma empresa num mês tem 10% retidos na fonte (Lei 15.270/2025). Isso muda a troca entre lucro e pró-labore: o pró-labore paga INSS e IRPF, mas o lucro desse sócio pode pagar os 10%. Confira quanto cada sócio recebe de lucros antes de propor.";
/// Menor economia ou risco anual que vale levar ao contador.
pub const MINIMO_ANUAL: f64 = 1_000.0;
/// Folga do fator R abaixo da qual o risco aparece (28% → 30%).
pub const FOLGA_FATOR_R: f64 = 0.02;
/// Alta mínima da despesa sobre o padrão (20%) e excesso anual mínimo.
pub const ALTA_MINIMA_DESPESA: f64 = 0.20;
pub const EXCESSO_MINIMO_DESPESA: f64 = 2_000.0;
/// Excesso mínimo de um mês isolado para virar "gasto pontual".
pub const PICO_MINIMO: f64 = 1_000.0;
/// Caixa vencido mínimo para virar oportunidade.
pub const VENCIDO_MINIMO: f64 = 500.0;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Oportunidade {
    /// fator_r | das_a_mais | despesa_acima | despesa_pico | recebiveis_vencidos | falta_de_caixa
    pub tipo: String,
    /// Identifica a oportunidade entre meses (tipo, ou tipo:categoria).
    pub chave: String,
    pub titulo: String,
    /// economia_anual | economia_potencial | gasto_pontual | imposto_a_recuperar | caixa_a_recuperar | risco
    pub natureza: String,
    pub valor_centavos: i64,
    /// O que falta descontar do valor; aparece sempre ao lado dele ([`ANTES_DO_IRPF`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ressalva: Option<String>,
    pub resumo: String,
    pub passos: Vec<String>,
    pub premissas: Vec<String>,
    pub acao: String,
    pub mensagem_cliente: String,
    /// Os números do gráfico do diagnóstico, quando há um que ajude a ver a oportunidade.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparacao: Option<Comparacao>,
}

/// Um gráfico simples: barras na mesma unidade e, se houver, a linha da meta ou do limite.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Comparacao {
    /// "brl" (reais) | "pct" (fração: 0,28 = 28%)
    pub unidade: String,
    /// Vai depois de cada valor: "por mês", "no semestre"; vazio se não precisar.
    pub sufixo: String,
    pub barras: Vec<Barra>,
    pub referencia: Option<Barra>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Barra {
    pub rotulo: String,
    pub valor: f64,
    /// A barra que a oportunidade aponta (o valor de hoje, o mês fora do padrão).
    pub destaque: bool,
}

impl Barra {
    pub fn nova(rotulo: impl Into<String>, valor: f64, destaque: bool) -> Self {
        Barra { rotulo: rotulo.into(), valor, destaque }
    }
}

/// O fator R contra o limite de 28%.
fn comparacao_fator_r(razao: f64) -> Option<Comparacao> {
    Some(Comparacao {
        unidade: "pct".into(),
        sufixo: String::new(),
        barras: vec![Barra::nova("Folha ÷ receita (fator R)", razao, true)],
        referencia: Some(Barra::nova("28%: Anexo III", FATOR_R_MINIMO, false)),
    })
}

fn centavos(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

/// Fator R a partir da estimativa do DAS do mês, que já traz a receita e a folha de 12 meses.
pub fn fator_r(empresa: &str, e: &EstimativaDas) -> Option<Oportunidade> {
    let (rbt12, f) = (e.rbt12, e.fator_r.as_ref()?);
    let (rbt12_c, folha_12m, razao) = (centavos(rbt12), f.folha_12m, f.razao);
    if rbt12_c <= 0 {
        return None;
    }
    let (a_v, a_iii) = (e.aliquota("V")?, e.aliquota("III")?);
    let (ef_v, ef_iii) = (a_v.valor(), a_iii.valor());
    let das_v = a_v.sobre(rbt12_c) as f64 / 100.0;
    let das_iii = a_iii.sobre(rbt12_c) as f64 / 100.0;
    let diferenca = arred(das_v - das_iii, 2);
    let (ini, fim) = crate::simples::janela_12m(&e.competencia)?;
    let base = vec![
        format!("Receita bruta de {} a {} (RBT12) = {}.", mes_br(&ini), mes_br(&fim), brl(rbt12)),
        format!("Folha dos 12 meses (salários, pró-labore, encargos) = {}.", brl(folha_12m)),
        format!("Fator R = {} ÷ {} = {}. A regra corta em duas casas, sem arredondar: {}%.", brl(folha_12m), brl(rbt12), pct(razao, 2), f.centesimos),
        format!("DAS de 12 meses no Anexo V = {} × {} = {}.", brl(rbt12), pct(ef_v, 4), brl(das_v)),
        format!("DAS de 12 meses no Anexo III = {} × {} = {}.", brl(rbt12), pct(ef_iii, 4), brl(das_iii)),
    ];
    let mut premissas = vec![
        "Receita dos próximos 12 meses igual à dos últimos 12.".to_string(),
        "Estimativa pelas tabelas da LC 123/2006 (redação da LC 155/2016); o valor oficial é o do PGDAS-D.".to_string(),
    ];
    if f.centesimos < FATOR_R_MINIMO_CENTESIMOS {
        // tudo para cima: um centavo a menos deixa a razão em 27,99%, que ainda é Anexo V
        let folha_alvo_c = folha_minima_c(rbt12_c);
        let folha_alvo = folha_alvo_c as f64 / 100.0;
        let aumento_c = (folha_alvo_c - centavos(folha_12m)).max(1);
        let aumento = aumento_c as f64 / 100.0;
        let por_mes = ((aumento_c + 11) / 12) as f64 / 100.0;
        let inss = arred(aumento * INSS_PRO_LABORE, 2);
        let liquida = arred(diferenca - inss, 2);
        if liquida < MINIMO_ANUAL {
            return None;
        }
        let mut passos = base;
        passos.push(format!("Folha necessária para 28% = {} × 28% = {}, com o centavo para cima: abaixo disso o fator é cortado em 27%.", brl(rbt12), brl(folha_alvo)));
        passos.push(format!("Aumento de folha (pró-labore) = {} − {} = {} no ano ({} por mês).", brl(folha_alvo), brl(folha_12m), brl(aumento), brl(por_mes)));
        passos.push(format!("INSS do sócio sobre o aumento = {} × 11% = {}.", brl(aumento), brl(inss)));
        passos.push(format!("Economia líquida do INSS = ({} − {}) − {} = {} por ano, antes do imposto de renda do sócio.", brl(das_v), brl(das_iii), brl(inss), brl(liquida)));
        premissas.push("O INSS de 11% foi calculado sem o teto da contribuição (conservador).".into());
        premissas.push("Não inclui o IRPF do sócio sobre o pró-labore extra: conforme a faixa de cada um, ele pode consumir o ganho inteiro. Confira antes de propor.".into());
        premissas.push(LUCROS_ACIMA_DE_50_MIL.into());
        premissas.push("O fator R é apurado mês a mês sobre a folha e a receita de 12 meses (de 2027 em diante, sem contar o mês anterior): a economia cheia aparece quando a folha acumulada chegar a 28%.".into());
        return Some(Oportunidade {
            tipo: "fator_r".into(),
            chave: "fator_r".into(),
            titulo: "Fator R abaixo de 28%: a empresa paga o Simples no Anexo V".into(),
            natureza: "economia_anual".into(),
            valor_centavos: centavos(liquida),
            ressalva: Some(ANTES_DO_IRPF.into()),
            resumo: format!(
                "Com a folha em {} da receita, o DAS sai pelo Anexo V. Subindo o pró-labore em {} por mês, a empresa passa ao Anexo III e economiza {} por ano, já descontado o INSS e antes do imposto de renda do sócio.",
                pct(razao, 2),
                brl(por_mes),
                brl(liquida)
            ),
            passos,
            premissas,
            acao: "Simular com os sócios o aumento do pró-labore (com o IRPF de cada um e os 10% sobre lucros acima de R$ 50 mil por mês) e ajustar a folha a partir do próximo mês.".into(),
            mensagem_cliente: format!(
                "Olá! Revisando os impostos da {empresa}, vimos que a folha (salários e pró-labore) está em {} do faturamento, abaixo dos 28% que levam o Simples para uma tabela mais barata. Se o pró-labore subir {} por mês, estimamos uma economia de {} por ano no DAS, já descontado o INSS e antes do imposto de renda do sócio, que pode reduzir esse ganho. Podemos conversar sobre isso?",
                pct(razao, 2),
                brl(por_mes),
                brl(liquida)
            ),
            comparacao: comparacao_fator_r(razao),
        });
    }
    if razao < FATOR_R_MINIMO + FOLGA_FATOR_R && diferenca >= MINIMO_ANUAL {
        let folha_minima = folha_minima_c(rbt12_c) as f64 / 100.0;
        let folga = arred(folha_12m - folha_minima, 2);
        let mut passos = base;
        passos.push(format!("Folha mínima para ficar no Anexo III = {} × 28% = {}; a folga é de {}.", brl(rbt12), brl(folha_minima), brl(folga)));
        passos.push(format!("Se o fator R cair abaixo de 28%, o DAS sobe {} − {} = {} por ano.", brl(das_v), brl(das_iii), brl(diferenca)));
        return Some(Oportunidade {
            tipo: "fator_r".into(),
            chave: "fator_r".into(),
            titulo: "Fator R com folga pequena: risco de ir para o Anexo V".into(),
            natureza: "risco".into(),
            valor_centavos: centavos(diferenca),
            ressalva: None,
            resumo: format!(
                "O fator R está em {}, só {} acima dos 28%. Se a folha cair {} em 12 meses (ou a receita subir), o DAS passa ao Anexo V e custa {} a mais por ano.",
                pct(razao, 2),
                pct(razao - FATOR_R_MINIMO, 2),
                brl(folga),
                brl(diferenca)
            ),
            passos,
            premissas,
            acao: "Acompanhar o fator R todo mês e avisar o cliente antes de reduzir pró-labore ou folha.".into(),
            mensagem_cliente: format!(
                "Olá! Um alerta sobre os impostos da {empresa}: a folha está em {} do faturamento, pouco acima dos 28% que mantêm o Simples na tabela mais barata. Antes de reduzir pró-labore ou quadro, fale com a gente: abaixo desse limite o DAS sobe cerca de {} por ano.",
                pct(razao, 2),
                brl(diferenca)
            ),
            comparacao: comparacao_fator_r(razao),
        });
    }
    None
}

fn mediana(v: &mut [i64]) -> f64 {
    v.sort_unstable();
    let n = v.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 { v[n / 2] as f64 } else { (v[n / 2 - 1] + v[n / 2]) as f64 / 2.0 }
}

/// Despesas acima do padrão (mediana dos 9 meses anteriores aos 3 últimos).
/// - **Tendência**: 2 ou 3 dos últimos 3 meses acima do padrão → excesso médio × 12
///   (natureza `economia_potencial`).
/// - **Pico**: 1 só mês acima → o excesso daquele mês, sem anualizar
///   (natureza `gasto_pontual`, a conferir).
///
/// `series`: (categoria, [(competência, centavos)]) com os 12 meses até a competência.
pub fn despesas_acima(empresa: &str, competencia: &str, series: &[(String, Vec<(String, i64)>)]) -> Vec<Oportunidade> {
    let meses: Vec<String> = (0..12).rev().filter_map(|i| somar_meses(competencia, -i)).collect();
    if meses.len() != 12 {
        return vec![];
    }
    let (base_meses, recentes) = meses.split_at(9);
    let mut saida = Vec::new();
    for (categoria, serie) in series {
        let valor = |m: &String| serie.iter().find(|(c, _)| c == m).map(|(_, v)| *v).unwrap_or(0);
        let mut base: Vec<i64> = base_meses.iter().map(valor).collect();
        if base.iter().filter(|v| **v > 0).count() < 6 {
            continue; // pouco histórico para dizer o que é normal
        }
        let padrao_c = mediana(&mut base);
        if padrao_c <= 0.0 {
            continue;
        }
        let limite_c = padrao_c * (1.0 + ALTA_MINIMA_DESPESA);
        let altos: Vec<&String> = recentes.iter().filter(|m| valor(m) as f64 >= limite_c).collect();
        let padrao = arred(padrao_c / 100.0, 2);
        let passo_padrao = format!(
            "Padrão = mediana de {} a {} = {} por mês (alto = acima de {}).",
            mes_br(&base_meses[0]),
            mes_br(&base_meses[8]),
            brl(padrao),
            brl(arred(limite_c / 100.0, 2))
        );
        let detalhe: Vec<String> = recentes.iter().map(|m| format!("{} {}", mes_br(m), brl(valor(m) as f64 / 100.0))).collect();
        let recente_c = recentes.iter().map(valor).sum::<i64>() as f64 / 3.0;

        if altos.len() >= 2 && recente_c >= limite_c {
            let recente = arred(recente_c / 100.0, 2);
            let excesso_mes = arred(recente - padrao, 2);
            let excesso_ano = arred(excesso_mes * 12.0, 2);
            if excesso_ano < EXCESSO_MINIMO_DESPESA {
                continue;
            }
            let alta = (recente - padrao) / padrao;
            saida.push(Oportunidade {
                tipo: "despesa_acima".into(),
                chave: format!("despesa_acima:{categoria}"),
                titulo: format!("{categoria} {} acima do padrão", pct(alta, 0)),
                natureza: "economia_potencial".into(),
                valor_centavos: centavos(excesso_ano),
                ressalva: None,
                resumo: format!(
                    "{categoria} ficou alta em {} dos últimos 3 meses: média de {} por mês, contra um padrão de {}. Se voltar ao padrão, são {} por ano.",
                    altos.len(),
                    brl(recente),
                    brl(padrao),
                    brl(excesso_ano)
                ),
                passos: vec![
                    passo_padrao,
                    format!("Últimos 3 meses: {} → média {}.", detalhe.join(", "), brl(recente)),
                    format!("Excesso = {} − {} = {} por mês ({} acima do padrão).", brl(recente), brl(padrao), brl(excesso_mes), pct(alta, 1)),
                    format!("Por ano = {} × 12 = {}.", brl(excesso_mes), brl(excesso_ano)),
                ],
                premissas: vec![
                    "O valor é potencial: vale se a despesa voltar ao padrão dos meses anteriores.".into(),
                    "Pode ser aumento de preço, de volume ou lançamento na categoria errada; a primeira conferência é no recibo dos lançamentos.".into(),
                ],
                acao: "Abrir os lançamentos da categoria, separar preço, volume e erro de lançamento e, se for preço, levar ao cliente para renegociar.".into(),
                mensagem_cliente: format!(
                    "Olá! Nos últimos 3 meses, a despesa com {} da {empresa} ficou em média {} por mês, {} acima do padrão de {}. Mantido esse nível, são {} a mais por ano. Vale revisarmos juntos se é preço ou volume?",
                    categoria.to_lowercase(),
                    brl(recente),
                    pct(alta, 0),
                    brl(padrao),
                    brl(excesso_ano)
                ),
                comparacao: Some(Comparacao {
                    unidade: "brl".into(),
                    sufixo: "por mês".into(),
                    barras: vec![Barra::nova("Padrão (mediana dos 9 meses antes)", padrao, false), Barra::nova("Média dos últimos 3 meses", recente, true)],
                    referencia: None,
                }),
            });
        } else if let [mes] = altos.as_slice() {
            let no_mes = valor(mes) as f64 / 100.0;
            let excesso = arred(no_mes - padrao, 2);
            if excesso < PICO_MINIMO {
                continue;
            }
            saida.push(Oportunidade {
                tipo: "despesa_pico".into(),
                chave: format!("despesa_pico:{categoria}:{mes}"),
                titulo: format!("{categoria}: gasto fora do padrão em {}", mes_br(mes)),
                natureza: "gasto_pontual".into(),
                valor_centavos: centavos(excesso),
                ressalva: None,
                resumo: format!(
                    "Em {}, {} somou {}, {} acima do padrão de {}. Nos outros meses ficou normal: vale conferir se foi pontual, antecipado ou lançado na categoria errada.",
                    mes_br(mes),
                    categoria.to_lowercase(),
                    brl(no_mes),
                    brl(excesso),
                    brl(padrao)
                ),
                passos: vec![
                    passo_padrao,
                    format!("Últimos 3 meses: {} → só {} ficou alto.", detalhe.join(", "), mes_br(mes)),
                    format!("Excesso em {} = {} − {} = {}.", mes_br(mes), brl(no_mes), brl(padrao), brl(excesso)),
                ],
                premissas: vec![
                    "Um mês só não é tendência: o valor não foi anualizado.".into(),
                    "Pode ser gasto legítimo e pontual; a primeira conferência é no recibo dos lançamentos do mês.".into(),
                ],
                acao: "Abrir os lançamentos do mês na categoria e confirmar com o cliente: pontual, antecipação, erro de lançamento ou cobrança indevida.".into(),
                mensagem_cliente: format!(
                    "Olá! Em {}, a despesa com {} da {empresa} foi de {}, {} acima do normal (cerca de {} por mês). Foi algo pontual? Se puder, nos envie os comprovantes para conferirmos.",
                    mes_br(mes),
                    categoria.to_lowercase(),
                    brl(no_mes),
                    brl(excesso),
                    brl(padrao)
                ),
                comparacao: Some(Comparacao {
                    unidade: "brl".into(),
                    sufixo: String::new(),
                    barras: vec![Barra::nova("Padrão por mês", padrao, false), Barra::nova(format!("Em {}", mes_br(mes)), no_mes, true)],
                    referencia: None,
                }),
            });
        }
    }
    saida
}

/// Rótulo do devedor quando o título não tem contraparte.
pub const SEM_DEVEDOR: &str = "Sem devedor identificado";

/// Um título a receber vencido na data de referência.
#[derive(Debug, Clone)]
pub struct TituloVencido {
    pub devedor: String,
    pub centavos: i64,
    pub dias_atraso: i64,
}

/// Risco: o caixa das próximas 13 semanas fica negativo.
pub fn falta_de_caixa(empresa: &str, p: &crate::caixa::PrevisaoCaixa) -> Option<Oportunidade> {
    if !p.tem_saldo || p.falta <= 0.0 {
        return None;
    }
    let semana = &p.semanas[(p.semana_menor - 1) as usize];
    let quando = crate::util::parse_data(&semana.inicio).map(|d| d.format("%d/%m").to_string()).unwrap_or_default();
    let mut passos = vec![format!("Saldo em {}: {}.", crate::util::parse_data(&p.data_base).map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_default(), brl(p.saldo_atual))];
    passos.push(format!("Pior semana: {quando}, com saldo previsto de {}.", brl(p.menor_saldo)));
    passos.extend(p.alavancas.iter().cloned());
    Some(Oportunidade {
        tipo: "falta_de_caixa".into(),
        chave: "falta_de_caixa".into(),
        titulo: "Caixa no vermelho nas próximas semanas".into(),
        natureza: "risco".into(),
        valor_centavos: centavos(p.falta),
        ressalva: None,
        resumo: p.resumo.clone(),
        passos,
        premissas: p.premissas.clone(),
        acao: "Abrir o caixa de 13 semanas com o cliente: cobrar vencidos, negociar prazos ou contratar capital de giro antes da semana crítica.".into(),
        mensagem_cliente: format!(
            "Olá! Fizemos a previsão de caixa da {empresa} para as próximas 13 semanas e, mantido o ritmo atual, vai faltar {} na semana de {quando}. Dá tempo de agir: podemos conversar sobre cobrança dos atrasados e prazos com fornecedores?",
            brl(p.falta)
        ),
        comparacao: None,
    })
}

/// Caixa a recuperar com os títulos a receber vencidos.
pub fn recebiveis_vencidos(empresa: &str, referencia: &str, titulos: &[TituloVencido]) -> Option<Oportunidade> {
    let total_c: i64 = titulos.iter().map(|t| t.centavos).sum();
    let total = total_c as f64 / 100.0;
    if total < VENCIDO_MINIMO {
        return None;
    }
    let antigos_c: i64 = titulos.iter().filter(|t| t.dias_atraso > 90).map(|t| t.centavos).sum();
    let mut por_devedor: Vec<(String, i64, i64, usize)> = Vec::new();
    for t in titulos {
        match por_devedor.iter_mut().find(|(d, ..)| *d == t.devedor) {
            Some(d) => {
                d.1 += t.centavos;
                d.2 = d.2.max(t.dias_atraso);
                d.3 += 1;
            }
            None => por_devedor.push((t.devedor.clone(), t.centavos, t.dias_atraso, 1)),
        }
    }
    por_devedor.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut passos = vec![format!(
        "Títulos a receber vencidos em {referencia}: {} somando {}.",
        crate::util::qtd(titulos.len(), "título", "títulos"),
        brl(total)
    )];
    for (d, c, dias, n) in por_devedor.iter().take(3) {
        passos.push(format!("{d}: {} em {} (o mais antigo com {dias} dias de atraso).", brl(*c as f64 / 100.0), crate::util::qtd(*n, "título", "títulos")));
    }
    if por_devedor.len() > 3 {
        let resto: i64 = por_devedor[3..].iter().map(|d| d.1).sum();
        passos.push(format!("Outros {} devedores: {}.", por_devedor.len() - 3, brl(resto as f64 / 100.0)));
    }
    if antigos_c > 0 {
        passos.push(format!("Com mais de 90 dias: {} (avaliar provisão para perdas).", brl(antigos_c as f64 / 100.0)));
    }
    let principal = &por_devedor[0].0;
    let sem_devedor = principal == SEM_DEVEDOR;
    let mut barras: Vec<Barra> = por_devedor.iter().take(3).enumerate().map(|(i, (d, c, ..))| Barra::nova(d.clone(), *c as f64 / 100.0, i == 0)).collect();
    if por_devedor.len() > 3 {
        let resto: i64 = por_devedor[3..].iter().map(|d| d.1).sum();
        barras.push(Barra::nova(format!("Outros {} devedores", por_devedor.len() - 3), resto as f64 / 100.0, false));
    }
    Some(Oportunidade {
        tipo: "recebiveis_vencidos".into(),
        chave: "recebiveis_vencidos".into(),
        titulo: "Títulos vencidos a receber".into(),
        natureza: "caixa_a_recuperar".into(),
        valor_centavos: total_c,
        ressalva: None,
        resumo: if sem_devedor {
            format!(
                "{} vencidos; {} deles sem devedor identificado no cadastro.",
                crate::util::qtd(titulos.len(), "título", "títulos"),
                brl(por_devedor[0].1 as f64 / 100.0)
            )
        } else {
            format!(
                "{} vencidos, {} só de {principal}.",
                crate::util::qtd(titulos.len(), "título", "títulos"),
                brl(por_devedor[0].1 as f64 / 100.0)
            )
        },
        passos,
        premissas: vec!["Considera títulos com vencimento anterior à data de referência e ainda em aberto nela.".into()],
        acao: "Montar a régua de cobrança com o cliente, começando pelos maiores devedores.".into(),
        mensagem_cliente: if sem_devedor {
            format!(
                "Olá! A {empresa} tem {} a receber em títulos vencidos, a maior parte sem o devedor no cadastro. Quer que a gente prepare a lista para a cobrança?",
                brl(total)
            )
        } else {
            format!(
                "Olá! A {empresa} tem {} a receber em títulos vencidos, a maior parte de {principal}. Quer que a gente prepare a lista para a cobrança?",
                brl(total)
            )
        },
        // um devedor só não tem com o que comparar: sem gráfico
        comparacao: (barras.len() >= 2).then(|| Comparacao { unidade: "brl".into(), sufixo: String::new(), barras, referencia: None }),
    })
}

/// Ordem de trabalho: maior valor primeiro; riscos e economias à frente de caixa no empate.
pub fn ordenar(v: &mut [Oportunidade]) {
    v.sort_by(|a, b| b.valor_centavos.cmp(&a.valor_centavos).then(a.chave.cmp(&b.chave)));
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::simples::{FolhaDas, InsumosDas, aliquota_efetiva, calcular};

    /// Estimativa com a receita e a folha de 12 meses dadas em centavos.
    fn est(receita_c: i64, folha_c: i64) -> EstimativaDas {
        let meses: Vec<(String, i64)> = (1..=12).map(|k| (somar_meses("2026-11", -k).unwrap(), receita_c / 12 + if k == 1 { receita_c % 12 } else { 0 })).collect();
        calcular(&InsumosDas {
            competencia: "2026-11",
            anexo: Some("V"),
            regime: None,
            receitas_12m_c: &meses,
            receita_mes_c: 0,
            devolucoes_12m_c: &[],
            devolucao_mes_c: 0,
            meses_anteriores_c: &[],
            primeira_receita: None,
            abertura: None,
            folha: Some(FolhaDas { janela_c: folha_c, ..Default::default() }),
        })
        .unwrap()
    }

    #[test]
    fn fator_r_abaixo_de_28_calcula_economia_liquida() {
        // RBT12 R$ 1,2 mi, folha 15% → Anexo V; alvo 28%
        let o = fator_r("Studio X", &est(120_000_000, 18_000_000)).unwrap();
        // o valor nunca aparece sem dizer o que falta descontar
        assert_eq!(o.ressalva.as_deref(), Some(ANTES_DO_IRPF));
        for t in [&o.resumo, &o.mensagem_cliente, o.passos.last().unwrap()] {
            assert!(t.contains("antes do imposto de renda do sócio"), "{t}");
        }
        assert_eq!(o.natureza, "economia_anual");
        assert!(o.premissas.iter().any(|p| p.contains("Lei 15.270/2025") && p.contains("R$ 50 mil")), "{:?}", o.premissas);
        assert!(o.acao.contains("10% sobre lucros"));
        let (_, _, _, v) = aliquota_efetiva("V", 1_200_000.0).unwrap();
        let (_, _, _, iii) = aliquota_efetiva("III", 1_200_000.0).unwrap();
        let aumento = 1_200_000.0 * 0.28 - 180_000.0;
        let esperado = arred(arred(1_200_000.0 * v, 2) - arred(1_200_000.0 * iii, 2) - arred(aumento * 0.11, 2), 2);
        assert_eq!(o.valor_centavos, centavos(esperado));
        assert!(o.valor_centavos > 0);
        assert!(o.passos.last().unwrap().starts_with("Economia líquida"));
        assert!(o.mensagem_cliente.contains(&brl(esperado)));
        // o gráfico: o fator R de hoje contra a linha dos 28%
        let c = o.comparacao.unwrap();
        assert_eq!((c.unidade.as_str(), c.barras[0].valor, c.referencia.unwrap().valor), ("pct", 0.15, 0.28));
    }

    #[test]
    fn fator_r_com_folga_pequena_e_risco_e_com_folga_grande_nada() {
        let r = fator_r("X", &est(120_000_000, 34_800_000)).unwrap();
        assert_eq!(r.natureza, "risco");
        assert!(fator_r("X", &est(120_000_000, 42_000_000)).is_none());
        assert!(fator_r("X", &est(0, 1_000)).is_none());
    }

    #[test]
    fn pro_labore_sugerido_chega_mesmo_aos_28_por_cento() {
        // receita de R$ 1.000.000,01: 28% são R$ 280.000,0028, e R$ 280.000,00 ainda dariam 27,99%
        let o = fator_r("X", &est(100_000_001, 27_999_900)).unwrap();
        assert!(o.resumo.contains("Com a folha em 27,99% da receita"), "{}", o.resumo);
        assert!(o.passos.iter().any(|p| p.contains("28% = R$ 280.000,01, com o centavo para cima")), "{:?}", o.passos);
        // falta R$ 1,01 no ano: R$ 0,09 por mês (0,084 arredondado para cima)
        assert!(o.resumo.contains("Subindo o pró-labore em R$ 0,09 por mês"), "{}", o.resumo);
        assert_eq!(est(100_000_001, 28_000_000).anexo_aplicado, "V");
        assert_eq!(est(100_000_001, 28_000_001).anexo_aplicado, "III");
        // seja qual for a receita, a folha sugerida × 12 passa do corte
        for receita in [12_345_678, 48_000_001, 99_999_999, 123_456_789, 359_999_993] {
            let folha = receita / 5;
            let alvo = folha_minima_c(receita);
            assert_eq!((est(receita, alvo).anexo_aplicado.as_str(), est(receita, alvo - 1).anexo_aplicado.as_str()), ("III", "V"), "{receita}");
            let por_mes = (alvo - folha + 11) / 12;
            assert_eq!(est(receita, folha + por_mes * 12).anexo_aplicado, "III", "{receita}");
        }
    }

    fn serie(base: i64, recentes: [i64; 3]) -> Vec<(String, i64)> {
        let mut v: Vec<(String, i64)> = (3..12).map(|i| (somar_meses("2026-11", -i).unwrap(), base)).collect();
        for (i, r) in recentes.iter().enumerate() {
            v.push((somar_meses("2026-11", i as i32 - 2).unwrap(), *r));
        }
        v
    }

    #[test]
    fn despesa_acima_do_padrao_anualiza_so_a_tendencia() {
        let s = vec![
            ("Energia".to_string(), serie(800_000, [1_200_000, 1_300_000, 1_100_000])),
            ("Fretes".to_string(), serie(800_000, [800_000, 820_000, 2_900_000])),
            ("Aluguel".to_string(), serie(500_000, [500_000, 500_000, 500_000])),
        ];
        let o = despesas_acima("Y", "2026-11", &s);
        assert_eq!(o.len(), 2);
        // tendência: média 12.000 contra 8.000 → 4.000/mês → 48.000/ano
        let t = o.iter().find(|x| x.tipo == "despesa_acima").unwrap();
        assert_eq!((t.chave.as_str(), t.valor_centavos, t.natureza.as_str()), ("despesa_acima:Energia", 4_800_000, "economia_potencial"));
        let c = t.comparacao.as_ref().unwrap();
        assert_eq!(c.barras.iter().map(|b| (b.valor, b.destaque)).collect::<Vec<_>>(), vec![(8_000.0, false), (12_000.0, true)]);
        // pico: só novembro, 29.000 − 8.000 = 21.000, sem anualizar
        let p = o.iter().find(|x| x.tipo == "despesa_pico").unwrap();
        assert_eq!((p.chave.as_str(), p.valor_centavos, p.natureza.as_str()), ("despesa_pico:Fretes:2026-11", 2_100_000, "gasto_pontual"));
        // pouco histórico: nada
        let curto = vec![("Nova".to_string(), vec![("2026-11".to_string(), 9_000_000)])];
        assert!(despesas_acima("Y", "2026-11", &curto).is_empty());
    }

    #[test]
    fn recebiveis_somam_por_devedor() {
        let t = vec![
            TituloVencido { devedor: "A".into(), centavos: 100_000, dias_atraso: 120 },
            TituloVencido { devedor: "B".into(), centavos: 300_000, dias_atraso: 10 },
            TituloVencido { devedor: "A".into(), centavos: 50_000, dias_atraso: 40 },
        ];
        let o = recebiveis_vencidos("Z", "30/11/2026", &t).unwrap();
        assert_eq!(o.valor_centavos, 450_000);
        assert!(o.resumo.contains("B"));
        assert!(o.passos.iter().any(|p| p.starts_with("A: R$ 1.500,00 em 2 títulos")));
        assert!(o.passos.iter().any(|p| p.contains("mais de 90 dias: R$ 1.000,00")));
        // um devedor por barra, o maior primeiro e em destaque
        let b = &o.comparacao.as_ref().unwrap().barras;
        assert_eq!(b.iter().map(|x| (x.rotulo.as_str(), x.valor, x.destaque)).collect::<Vec<_>>(), vec![("B", 3_000.0, true), ("A", 1_500.0, false)]);
        assert!(recebiveis_vencidos("Z", "x", &t[..0]).is_none());
        let um = recebiveis_vencidos("Z", "x", &t[1..2]).unwrap();
        assert!(um.comparacao.is_none());
    }
}
