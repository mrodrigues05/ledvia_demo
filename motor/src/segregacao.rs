//! DAS com as receitas separadas, a partir dos itens das notas.
//!
//! No Simples, a receita de cada tipo é informada à parte e perde, no cálculo, os tributos
//! que já foram recolhidos antes (LC 123/2006, art. 18, §§ 4º-A, 12 e 14; Resolução CGSN
//! 140/2018, art. 25). Quem declara tudo junto paga de novo. Aqui:
//!
//! - **ICMS** sai da revenda com substituição tributária já recolhida (CSOSN 500, CST 60 ou 61);
//! - **PIS e Cofins** saem da revenda com tributação concentrada na indústria (CST 04 ou 05) e das
//!   bebidas frias no varejo (CST 06; Lei 13.097/2015, art. 28, e SC Disit/SRRF07 7.010/2018);
//! - **ISS** sai do serviço com ISS retido pelo cliente;
//! - **PIS, Cofins, IPI e ICMS** saem da exportação;
//! - produção própria vai para o Anexo II e serviço para o III, IV ou V, cada um com a sua
//!   alíquota efetiva sobre a mesma RBT12.
//!
//! O que a própria nota prova entra no valor. O que só o NCM sugere (produto da lista do
//! monofásico com CST comum) fica à parte, como "a conferir".
//!
//! Aproximações: a exportação usa a mesma RBT12 do mercado interno; PIS e Cofins só são separados até
//! [`ULTIMA_COMPETENCIA`]; depois, só ICMS e ISS (as regras novas da Resolução CGSN 190/2026 não
//! estão aqui). A repartição de 2027 em diante ainda é a da LC 155/2016: a das tabelas novas (CBS e IBS
//! no lugar de PIS e Cofins, Res. CGSN 196/2026) não foi conferida no texto oficial. Tudo em centavos; toda regra precisa da validação de um contador.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::fiscal::{Operacao, operacao, producao};
use crate::oportunidades::{Barra, Comparacao, Oportunidade};
use crate::simples::{COFINS, EstimativaDas, ICMS, IPI, ISS, PIS, TRIBUTOS, arred, brl, mes_br, partilha, pct};
use crate::transicao::{INICIO_ORIGINAL_DA_CBS, ORIGEM_DA_DATA, ULTIMA_COMPETENCIA, mes_extenso};

/// Regra 33: no DAS de janeiro e fevereiro de 2027 o CGSN ainda pode chamar a fatia de PIS e Cofins
/// de CBS e IBS. Muda o nome do tributo (e onde se pede de volta), não o total da guia.
pub const DAS_JANEIRO_FEVEREIRO: &str = "No DAS de janeiro e fevereiro de 2027, a fatia de PIS e Cofins pode sair como CBS e IBS, conforme o Comitê Gestor do Simples Nacional (CGSN) decidir; o valor total do DAS é o mesmo.";

/// Prazo para pedir de volta: cinco anos.
pub const MESES_RECUPERAVEIS: i32 = 60;
/// DAS lançado até tanto acima da conta cheia ainda se compara (juros, multa, RBT12 aproximada).
/// Acima disso falta receita ou sobra guia no app: o mês fica fora do valor.
const ACIMA_DO_CHEIO: f64 = 0.10;
/// Menor valor que vale levar ao contador.
pub const MINIMO_A_MAIS_CENTAVOS: i64 = 20_000;

/// Venda somada por classificação fiscal no mês (devolução = negativo).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VendaItem {
    pub cfop: String,
    pub ncm: String,
    /// CSOSN (Simples) ou CST do ICMS
    pub icms: String,
    /// CST do PIS
    pub pis: String,
    /// Item de nota de serviço.
    pub servico: bool,
    pub iss_retido: bool,
    pub centavos: i64,
}

/// Grupo do NCM na tributação concentrada de PIS/Cofins (tabela 4.3.10 do SPED e Lei 13.097/2015).
/// Só posições inteiras ou quase inteiras: peças que também têm outro uso ficam fora.
pub fn grupo_concentrado(ncm: &str) -> Option<&'static str> {
    let e = |l: &[&str]| l.iter().any(|p| ncm.starts_with(p));
    if e(&["2201", "2202", "2203", "2106901"]) {
        Some("bebidas frias")
    } else if e(&["3001", "3003", "3004"]) {
        Some("medicamentos")
    } else if e(&["3303", "3304", "3305", "3307", "34011190", "34012010", "96032100"]) {
        Some("perfumaria e higiene")
    } else if e(&["4011", "4013"]) {
        Some("pneus e câmaras de ar")
    } else if e(&["8706", "8707", "8708"]) {
        Some("autopeças")
    } else if e(&["27101259", "27101921", "27111910"]) {
        Some("combustíveis")
    } else {
        None
    }
}

/// CNAE de quem prepara o alimento no local (padaria, restaurante, lanchonete, bufê): a venda ao
/// consumidor não é industrialização (Ripi, art. 5º) e segue no Anexo I mesmo com CFOP de produção.
pub fn prepara_no_local(cnae: &str) -> bool {
    cnae.starts_with("56") || matches!(cnae, "1091102" | "4721102")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TributoFora {
    pub tributo: String,
    pub centavos: i64,
    /// Quem devolve: "Receita Federal", "Estado" ou "Município".
    pub quem_devolve: String,
}

/// Receitas com o mesmo tratamento no DAS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Classe {
    pub rotulo: String,
    pub anexo: String,
    pub receita_centavos: i64,
    pub aliquota_efetiva: f64,
    /// Receita × alíquota efetiva, sem tirar nada.
    pub cheio_centavos: i64,
    /// Tributos já recolhidos antes, que saem desta receita.
    pub fora: Vec<TributoFora>,
    pub fora_centavos: i64,
    pub das_centavos: i64,
}

/// Receita que talvez saia do DAS, mas a nota não prova.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AConferir {
    pub motivo: String,
    pub receita_centavos: i64,
    pub centavos: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Separacao {
    pub competencia: String,
    /// Base do DAS: a receita lançada ou, se for maior, a soma das notas.
    pub receita_centavos: i64,
    /// Parte da base que veio de notas com itens.
    pub com_itens_centavos: i64,
    pub classes: Vec<Classe>,
    pub cheio_centavos: i64,
    pub fora_centavos: i64,
    pub separado_centavos: i64,
    pub fora: Vec<TributoFora>,
    pub conferir: Vec<AConferir>,
    pub conferir_centavos: i64,
    /// DAS lançado como despesa no mês.
    pub lancado_centavos: Option<i64>,
    /// nada_a_separar | sem_das_lancado | guia_sem_mes | ja_separado | pago_a_mais | das_nao_bate
    pub situacao: String,
    /// Quanto o DAS lançado passa do separado, limitado ao que saiu da conta.
    pub a_mais_centavos: i64,
    /// Meses de receita na RBT12; menos de 12 = alíquota proporcional.
    pub meses_base: usize,
    pub passos: Vec<String>,
    pub avisos: Vec<String>,
}

pub struct Insumos<'a> {
    /// Estimativa do mês: RBT12, anexo aplicado (já com o fator R) e avisos.
    pub estimativa: &'a EstimativaDas,
    pub itens: &'a [VendaItem],
    /// CNAE da empresa, para a produção própria (ver [`prepara_no_local`]).
    pub cnae: Option<&'a str>,
    /// DAS lançado com o mês de apuração na descrição.
    pub das_lancado_centavos: Option<i64>,
    /// DAS lançado neste mês sem dizer de que mês é: pode ser a guia do mês anterior. Nunca
    /// vira valor a recuperar.
    pub das_sem_mes_centavos: Option<i64>,
}

fn quem_devolve(t: usize) -> &'static str {
    match t {
        ICMS => "Estado",
        ISS => "Município",
        _ => "Receita Federal",
    }
}

/// Reparte `total` na proporção dos pesos, sem perder centavo (a sobra vai para o maior).
pub(crate) fn repartir(total: i64, pesos: &[f64]) -> Vec<i64> {
    let soma: f64 = pesos.iter().sum();
    if soma <= 0.0 {
        return vec![0; pesos.len()];
    }
    let mut v: Vec<i64> = pesos.iter().map(|p| (total as f64 * p / soma).round() as i64).collect();
    let maior = (0..pesos.len()).max_by(|&a, &b| pesos[a].total_cmp(&pesos[b])).unwrap_or(0);
    v[maior] += total - v.iter().sum::<i64>();
    v
}

/// O que sai do DAS neste item: (rótulo, vai para o Anexo II, tributos provados pela nota,
/// tributos que só o NCM ou o CFOP sugerem e o motivo).
type Tratamento = (&'static str, bool, Vec<usize>, Vec<(usize, String)>);

fn tratamento(i: &VendaItem, com_pis_cofins: bool) -> Tratamento {
    if i.servico {
        return if i.iss_retido { ("Serviços com ISS retido pelo cliente", false, vec![ISS], vec![]) } else { ("Serviços", false, vec![], vec![]) };
    }
    let n = i.cfop.get(1..).unwrap_or("");
    let devolucao = operacao(&i.cfop).0 == Operacao::Devolucao;
    let feito_aqui = producao(&i.cfop) || (devolucao && matches!(n, "201" | "203" | "208" | "410"));
    // 3.xxx só chega aqui como devolução de exportação
    if i.cfop.starts_with(['3', '7']) || matches!(n, "501" | "502" | "503" | "504") {
        let fora = if com_pis_cofins { vec![COFINS, PIS, IPI, ICMS] } else { vec![IPI, ICMS] };
        return ("Exportação", feito_aqui, fora, vec![]);
    }
    if feito_aqui {
        return ("Produção própria", true, vec![], vec![]);
    }
    let (mut fora, mut conferir) = (Vec::new(), Vec::new());
    let grupo = grupo_concentrado(&i.ncm);
    if com_pis_cofins {
        // a nota de devolução costuma vir com outro CST: basta o NCM, para o abatimento não faltar
        if matches!(i.pis.as_str(), "04" | "05") || (i.pis == "06" && grupo == Some("bebidas frias")) || (devolucao && grupo.is_some()) {
            fora.extend([COFINS, PIS]);
        } else if let Some(g) = grupo {
            let motivo = format!("NCM de {g} com CST de PIS/Cofins comum na nota");
            conferir.extend([(COFINS, motivo.clone()), (PIS, motivo)]);
        }
    }
    if matches!(i.icms.as_str(), "500" | "60" | "61") || (i.icms.is_empty() && n == "405") || (devolucao && n == "411") {
        fora.push(ICMS);
    } else if n == "405" {
        conferir.push((ICMS, "CFOP de revenda com ICMS-ST já recolhido (5405) e código de ICMS comum na nota".into()));
    }
    let rotulo = match (fora.contains(&PIS), fora.contains(&ICMS)) {
        (true, true) => "Revenda com ICMS-ST e PIS/Cofins já recolhidos",
        (true, false) => "Revenda com PIS/Cofins já recolhidos na indústria",
        (false, true) => "Revenda com ICMS-ST já recolhido",
        (false, false) => "Demais vendas",
    };
    (rotulo, false, fora, conferir)
}

/// Separa as receitas do mês e compara com o DAS lançado.
pub fn separar(i: &Insumos) -> Separacao {
    let est = i.estimativa;
    let com_pis_cofins = est.competencia.as_str() <= ULTIMA_COMPETENCIA;
    let principal = est.anexo_aplicado.as_str();
    let anexo_servico = if matches!(principal, "III" | "IV" | "V") { principal } else { "III" };
    let no_local = i.cnae.is_some_and(prepara_no_local);
    let mut avisos = Vec::new();

    // soma por tratamento: a chave é (anexo, rótulo), e os tributos que saem dependem só dela
    let mut grupos: BTreeMap<(String, &'static str), (i64, Vec<usize>)> = BTreeMap::new();
    let mut conferir: BTreeMap<(String, String, usize), i64> = BTreeMap::new();
    let (mut producao_c, mut fora_da_lista) = (0i64, 0i64);
    for it in i.itens {
        let (rotulo, feito_aqui, fora, duvidas) = tratamento(it, com_pis_cofins);
        if feito_aqui {
            producao_c += it.centavos;
        }
        if fora.contains(&PIS) && rotulo != "Exportação" && !it.ncm.is_empty() && grupo_concentrado(&it.ncm).is_none() {
            fora_da_lista += it.centavos;
        }
        let anexo = if it.servico { anexo_servico } else if feito_aqui && !no_local { "II" } else { "I" };
        let g = grupos.entry((anexo.into(), rotulo)).or_insert((0, fora));
        g.0 += it.centavos;
        for (t, motivo) in duvidas {
            *conferir.entry((anexo.into(), motivo, t)).or_default() += it.centavos;
        }
    }
    if grupos.values().any(|g| g.0 < 0) {
        avisos.push("As devoluções passaram das vendas de um tipo de receita: a sobra abate os meses seguintes e não entrou nesta conta.".into());
    }
    grupos.retain(|_, g| g.0 > 0);
    let com_itens: i64 = grupos.values().map(|g| g.0).sum();
    // a devolução que só está nas notas também abate: sem isso, voltaria como "receita sem nota"
    let devolvido_notas: i64 = -i.itens.iter().map(|it| it.centavos.min(0)).sum::<i64>();
    let devolvido_lancado = (est.devolucoes_mes * 100.0).round() as i64;
    let so_nas_notas = (devolvido_notas - devolvido_lancado).max(0);
    let lancada = ((est.receita_mes * 100.0).round() as i64 - so_nas_notas).max(0);
    let sem_itens = (lancada - com_itens).max(0);
    let receita = com_itens + sem_itens;

    // o RBT12 da estimativa já passou pelo limite do Simples: a alíquota sempre existe
    let taxa = |anexo: &str| est.aliquota(anexo).or_else(|| est.aliquota(principal));
    let mut passos = Vec::new();
    let abatido = if com_itens > lancada { devolvido_notas } else { devolvido_notas.max(devolvido_lancado) };
    if abatido > 0 {
        passos.push(format!("Devoluções de venda do mês, já abatidas da receita: {}.", brl(abatido as f64 / 100.0)));
    }
    if com_itens > lancada {
        passos.push(format!("As notas do mês somam {}, mais que a receita lançada ({}): a base é a das notas. Veja a diferença em Notas fiscais.", brl(com_itens as f64 / 100.0), brl(lancada as f64 / 100.0)));
        if devolvido_lancado > devolvido_notas {
            avisos.push("Há devolução lançada sem a nota de devolução: ela não abate a conta separada, que segue as notas.".into());
        }
    } else {
        passos.push(format!("Receita do mês: {}. Notas com itens classificam {}; o resto ({}) segue sem separar.", brl(lancada as f64 / 100.0), brl(com_itens as f64 / 100.0), brl(sem_itens as f64 / 100.0)));
    }
    if sem_itens > 0 {
        grupos.entry((principal.into(), "Receita sem nota com itens")).or_insert((0, vec![])).0 += sem_itens;
    }

    let mut por_tributo = [0i64; 8];
    let mut classes: Vec<Classe> = Vec::new();
    let mut anexos: Vec<&str> = Vec::new();
    for ((anexo, rotulo), (centavos, tributos)) in &grupos {
        let Some(aliquota) = taxa(anexo) else { continue };
        // a alíquota e as fatias aqui são para mostrar; os centavos saem da fração exata
        let (faixa, ef) = (aliquota.faixa, arred(aliquota.valor(), 6));
        let fatias = partilha(anexo, faixa, aliquota.valor()).unwrap_or([0.0; 8]);
        if !anexos.contains(&anexo.as_str()) {
            anexos.push(anexo);
            passos.push(format!("Anexo {anexo}, faixa {faixa}, RBT12 de {}: alíquota efetiva {}.", brl(est.rbt12), pct(ef, 4)));
        }
        let cheio = aliquota.sobre(*centavos);
        // tributo sem fatia no anexo ou na faixa (ICMS acima do sublimite) não tira nada
        let saem: Vec<usize> = tributos.iter().copied().filter(|&t| fatias[t] > 0.0).collect();
        // cada tributo é arredondado sozinho; o que sai é a soma deles
        let partes: Vec<i64> = saem.iter().map(|&t| aliquota.tributo_sobre(anexo, t, *centavos).unwrap_or(0)).collect();
        let fora_c: i64 = partes.iter().sum();
        saem.iter().zip(&partes).for_each(|(&t, &c)| por_tributo[t] += c);
        if fora_c > 0 {
            let soma: Vec<String> = saem.iter().zip(&partes).map(|(&t, &c)| format!("{} {} = {}", TRIBUTOS[t], pct(fatias[t], 2), brl(c as f64 / 100.0))).collect();
            passos.push(format!("{rotulo}: de {} × {}, saem {}. Soma: {} já recolhidos antes.", brl(*centavos as f64 / 100.0), pct(ef, 4), soma.join("; "), brl(fora_c as f64 / 100.0)));
        }
        classes.push(Classe {
            rotulo: rotulo.to_string(),
            anexo: anexo.clone(),
            receita_centavos: *centavos,
            aliquota_efetiva: ef,
            cheio_centavos: cheio,
            fora: saem.iter().zip(&partes).map(|(&t, &c)| TributoFora { tributo: TRIBUTOS[t].into(), centavos: c, quem_devolve: quem_devolve(t).into() }).collect(),
            fora_centavos: fora_c,
            das_centavos: cheio - fora_c,
        });
    }
    classes.sort_by(|a, b| b.receita_centavos.cmp(&a.receita_centavos).then_with(|| a.rotulo.cmp(&b.rotulo)));
    let cheio: i64 = classes.iter().map(|c| c.cheio_centavos).sum();
    let fora: i64 = classes.iter().map(|c| c.fora_centavos).sum();
    let separado = cheio - fora;
    passos.push(format!("DAS com as receitas separadas = {} − {} = {}.", brl(cheio as f64 / 100.0), brl(fora as f64 / 100.0), brl(separado as f64 / 100.0)));

    let mut a_conferir: BTreeMap<String, AConferir> = BTreeMap::new();
    for ((anexo, motivo, t), c) in conferir.into_iter().filter(|(_, c)| *c > 0) {
        let valor = taxa(&anexo).and_then(|a| a.tributo_sobre(&anexo, t, c)).unwrap_or(0);
        let e = a_conferir.entry(motivo.clone()).or_insert(AConferir { motivo, receita_centavos: 0, centavos: 0 });
        e.receita_centavos = e.receita_centavos.max(c);
        e.centavos += valor;
    }
    let conferir: Vec<AConferir> = a_conferir.into_values().filter(|c| c.centavos > 0).collect();

    // o DAS lançado diz se as receitas foram separadas: até 1% acima do separado é arredondamento
    // (nunca mais que metade do que sai, senão um valor pequeno pareceria já separado)
    let folga = (separado / 100).max(500).min(fora / 2);
    let limite = cheio + (cheio as f64 * ACIMA_DO_CHEIO).round() as i64;
    let (situacao, a_mais) = match i.das_lancado_centavos {
        _ if fora == 0 => ("nada_a_separar", 0),
        None if i.das_sem_mes_centavos.is_some() => ("guia_sem_mes", 0),
        None => ("sem_das_lancado", 0),
        Some(d) if d <= separado + folga => ("ja_separado", 0),
        Some(d) if d > limite => ("das_nao_bate", 0),
        Some(d) => ("pago_a_mais", (d - separado).min(fora)),
    };
    if let Some(d) = i.das_lancado_centavos.filter(|_| fora > 0) {
        passos.push(match situacao {
            "ja_separado" if d <= separado => format!("DAS lançado no mês: {}. Não passa da conta separada: nada a recuperar.", brl(d as f64 / 100.0)),
            "ja_separado" => format!("DAS lançado no mês: {}, a menos de 1% da conta separada: arredondamento, nada a recuperar.", brl(d as f64 / 100.0)),
            "das_nao_bate" => format!(
                "DAS lançado no mês: {}, {} acima até da conta cheia. Pode ser guia lançada em dobro, multa ou receita que falta no app: o mês fica fora do valor até conferir.",
                brl(d as f64 / 100.0),
                brl((d - cheio) as f64 / 100.0)
            ),
            _ if d - separado > fora + folga => format!(
                "DAS lançado no mês: {}, {} acima da conta separada. Só {} vêm das receitas separadas; o resto tem outra causa (juros, multa ou receita não lançada).",
                brl(d as f64 / 100.0),
                brl((d - separado) as f64 / 100.0),
                brl(a_mais as f64 / 100.0)
            ),
            _ if d - separado > fora => format!("DAS lançado no mês: {}, igual à conta cheia: {} possivelmente pagos a mais.", brl(d as f64 / 100.0), brl(a_mais as f64 / 100.0)),
            _ => format!("DAS lançado no mês: {} − {} = {} possivelmente pagos a mais.", brl(d as f64 / 100.0), brl(separado as f64 / 100.0), brl(a_mais as f64 / 100.0)),
        });
    }

    if let Some(d) = i.das_sem_mes_centavos.filter(|_| fora > 0) {
        let d = brl(d as f64 / 100.0);
        passos.push(if situacao == "guia_sem_mes" {
            format!("DAS lançado no mês: {d}, sem o mês de apuração na descrição. Pode ser a guia do mês anterior, paga neste mês: nada a recuperar até conferir.")
        } else {
            format!("Outra guia lançada no mês, {d}, não diz de que mês é e ficou fora da conta.")
        });
        avisos.push("Escreva o mês de apuração na descrição da guia (\"DAS 10/2026\") para comparar com o mês certo.".into());
    }
    if est.meses_base < 12 {
        avisos.push(format!("Há receita lançada em só {} dos 12 meses anteriores: a RBT12 é proporcional, e a alíquota pode mudar com o histórico completo.", est.meses_base));
    }
    if producao_c > 0 {
        avisos.push(if no_local {
            "Produção própria no Anexo I: preparo de alimentos vendidos ao consumidor. A venda da produção para revenda é do Anexo II; confirme.".into()
        } else {
            format!("{} com CFOP de produção própria foram para o Anexo II. Confirme se há industrialização.", brl(producao_c as f64 / 100.0))
        });
    }
    if classes.iter().any(|c| c.rotulo.starts_with("Serviços")) && !matches!(principal, "III" | "IV" | "V") {
        avisos.push("Serviços foram para o Anexo III, o mais comum. Confirme se a atividade não é do Anexo IV ou V.".into());
    }
    if classes.iter().any(|c| c.rotulo == "Exportação") {
        avisos.push("A exportação tem RBT12 própria no PGDAS-D; aqui ela usa a mesma do mercado interno.".into());
    }
    if fora_da_lista > 0 {
        avisos.push(format!("{} saem com PIS/Cofins já recolhidos na nota, mas o NCM não está entre os grupos mais comuns: confira o cadastro do produto.", brl(fora_da_lista as f64 / 100.0)));
    }
    if !com_pis_cofins {
        avisos.push("A CBS substitui PIS e Cofins: esta conta separa só ICMS e ISS.".into());
    } else if est.competencia.as_str() >= INICIO_ORIGINAL_DA_CBS {
        avisos.push(format!("PIS e Cofins ainda contam neste mês porque seguem até {}. {ORIGEM_DA_DATA} {DAS_JANEIRO_FEVEREIRO} Confirmar com o contador como fica o DAS.", mes_extenso(ULTIMA_COMPETENCIA)));
    }
    Separacao {
        competencia: est.competencia.clone(),
        receita_centavos: receita,
        com_itens_centavos: com_itens,
        classes,
        cheio_centavos: cheio,
        fora_centavos: fora,
        separado_centavos: separado,
        fora: listar(&por_tributo),
        conferir_centavos: conferir.iter().map(|c| c.centavos).sum(),
        conferir,
        lancado_centavos: i.das_lancado_centavos.or(i.das_sem_mes_centavos),
        situacao: situacao.into(),
        a_mais_centavos: a_mais,
        meses_base: est.meses_base as usize,
        passos,
        avisos,
    }
}

fn listar(por_tributo: &[i64; 8]) -> Vec<TributoFora> {
    (0..8).filter(|&t| por_tributo[t] > 0).map(|t| TributoFora { tributo: TRIBUTOS[t].into(), centavos: por_tributo[t], quem_devolve: quem_devolve(t).into() }).collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MesSeparado {
    pub competencia: String,
    pub receita_centavos: i64,
    pub cheio_centavos: i64,
    pub separado_centavos: i64,
    pub lancado_centavos: Option<i64>,
    pub situacao: String,
    pub a_mais_centavos: i64,
}

/// Os meses com nota, somados.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Historico {
    pub meses: Vec<MesSeparado>,
    /// Soma dos meses em que o DAS lançado passou do separado.
    pub a_mais_centavos: i64,
    pub meses_a_mais: usize,
    /// O valor acima, por tributo e por quem devolve.
    pub por_tributo: Vec<TributoFora>,
    /// Meses com receita a separar e sem DAS lançado: quanto sairia da conta.
    pub sem_das_centavos: i64,
    /// Meses com DAS lançado muito acima da conta cheia, fora do valor.
    pub meses_nao_bate: usize,
    /// Meses com guia que não diz o mês de apuração, fora do valor.
    #[serde(default)]
    pub meses_guia_sem_mes: usize,
    /// Meses do valor com RBT12 proporcional (menos de 12 meses de receita antes).
    pub meses_rbt12_parcial: usize,
    pub conferir_centavos: i64,
}

pub fn historico(meses: &[Separacao]) -> Historico {
    let mut por_tributo = [0i64; 8];
    for m in meses.iter().filter(|m| m.a_mais_centavos > 0) {
        let pesos: Vec<f64> = m.fora.iter().map(|f| f.centavos as f64).collect();
        for (f, c) in m.fora.iter().zip(repartir(m.a_mais_centavos, &pesos)) {
            if let Some(t) = TRIBUTOS.iter().position(|t| *t == f.tributo) {
                por_tributo[t] += c;
            }
        }
    }
    Historico {
        a_mais_centavos: meses.iter().map(|m| m.a_mais_centavos).sum(),
        meses_a_mais: meses.iter().filter(|m| m.a_mais_centavos > 0).count(),
        por_tributo: listar(&por_tributo),
        sem_das_centavos: meses.iter().filter(|m| m.situacao == "sem_das_lancado").map(|m| m.fora_centavos).sum(),
        meses_nao_bate: meses.iter().filter(|m| m.situacao == "das_nao_bate").count(),
        meses_guia_sem_mes: meses.iter().filter(|m| m.situacao == "guia_sem_mes").count(),
        meses_rbt12_parcial: meses.iter().filter(|m| m.a_mais_centavos > 0 && m.meses_base < 12).count(),
        conferir_centavos: meses.iter().map(|m| m.conferir_centavos).sum(),
        meses: meses
            .iter()
            .map(|m| MesSeparado {
                competencia: m.competencia.clone(),
                receita_centavos: m.receita_centavos,
                cheio_centavos: m.cheio_centavos,
                separado_centavos: m.separado_centavos,
                lancado_centavos: m.lancado_centavos,
                situacao: m.situacao.clone(),
                a_mais_centavos: m.a_mais_centavos,
            })
            .collect(),
    }
}

/// "R$ 10,00 de PIS e Cofins e R$ 20,00 de ICMS", por quem devolve.
fn por_quem(v: &[TributoFora]) -> String {
    let mut partes = Vec::new();
    for (quem, nome) in [("Receita Federal", "PIS e Cofins (Receita Federal)"), ("Estado", "ICMS (Estado)"), ("Município", "ISS (Município)")] {
        let c: i64 = v.iter().filter(|t| t.quem_devolve == quem).map(|t| t.centavos).sum();
        if c > 0 {
            partes.push(format!("{} de {nome}", brl(c as f64 / 100.0)));
        }
    }
    partes.join(" e ")
}

/// A oportunidade da carteira: quanto o DAS lançado cobrou de tributo já recolhido antes.
pub fn oportunidade(empresa: &str, h: &Historico) -> Option<Oportunidade> {
    if h.a_mais_centavos < MINIMO_A_MAIS_CENTAVOS {
        return None;
    }
    let com: Vec<&MesSeparado> = h.meses.iter().filter(|m| m.a_mais_centavos > 0).collect();
    let real = |c: i64| brl(c as f64 / 100.0);
    let valor = real(h.a_mais_centavos);
    let (primeiro, ultimo) = (mes_br(&com.first()?.competencia), mes_br(&com.last()?.competencia));
    let periodo = if com.len() == 1 { format!("em {primeiro}") } else { format!("em {} meses, de {primeiro} a {ultimo}", com.len()) };
    let (lancado, separado): (i64, i64) = (com.iter().filter_map(|m| m.lancado_centavos).sum(), com.iter().map(|m| m.separado_centavos).sum());
    let mut passos: Vec<String> = com
        .iter()
        .rev()
        .take(12)
        .rev()
        .map(|m| format!("{}: DAS lançado {}, com as receitas separadas {}. A mais: {}.", mes_br(&m.competencia), real(m.lancado_centavos.unwrap_or(0)), real(m.separado_centavos), real(m.a_mais_centavos)))
        .collect();
    if com.len() > 12 {
        let resto: i64 = com[..com.len() - 12].iter().map(|m| m.a_mais_centavos).sum();
        passos.insert(0, format!("Os {} meses anteriores somam {}.", com.len() - 12, real(resto)));
    }
    let resto = lancado - separado - h.a_mais_centavos;
    if resto > 0 {
        passos.push(format!("Diferença total: {} − {} = {}. Ficam fora {}, que não vêm das receitas separadas.", real(lancado), real(separado), real(lancado - separado), real(resto)));
    }
    passos.push(format!("Soma: {valor}, sendo {}.", por_quem(&h.por_tributo)));
    let mut premissas = vec![
        "Regra: LC 123/2006, art. 18, e Resolução CGSN 140/2018, art. 25. Validar com contador ou tributarista antes de retificar.".to_string(),
        "O mês de cada guia é o que está na descrição dela; guia sem o mês não entra no valor. Quem apura pelo regime de caixa paga sobre o recebido: confira mês a mês.".into(),
        "Só entra o que a nota prova: CSOSN 500 (ICMS-ST) e CST 04 ou 05 do PIS, mais o CST 06 nas bebidas frias do varejo.".into(),
        format!("PIS e Cofins entram na conta até {}. O prazo para pedir de volta é de cinco anos.", mes_extenso(ULTIMA_COMPETENCIA)),
        "Quem declara produto comum como monofásico é cobrado pela Receita: confira o NCM antes.".into(),
    ];
    if com.iter().any(|m| m.competencia.as_str() >= INICIO_ORIGINAL_DA_CBS && m.competencia.as_str() <= ULTIMA_COMPETENCIA) {
        premissas.push(DAS_JANEIRO_FEVEREIRO.into());
    }
    if h.meses_rbt12_parcial > 0 {
        premissas.push(format!("Em {} dos meses a RBT12 é proporcional, por falta de receita lançada antes: com o histórico completo, o valor pode mudar.", h.meses_rbt12_parcial));
    }
    if h.meses_nao_bate > 0 {
        premissas.push(format!("Fora do valor: {} com DAS lançado mais de 10% acima da conta cheia, a conferir.", if h.meses_nao_bate == 1 { "1 mês".into() } else { format!("{} meses", h.meses_nao_bate) }));
    }
    if h.meses_guia_sem_mes > 0 {
        premissas.push(format!("Fora do valor: {} com guia sem o mês de apuração na descrição, a conferir.", if h.meses_guia_sem_mes == 1 { "1 mês".into() } else { format!("{} meses", h.meses_guia_sem_mes) }));
    }
    if h.conferir_centavos > 0 {
        premissas.push(format!("Fora do valor: mais {} se confirmados os produtos com NCM da lista e CST comum na nota.", real(h.conferir_centavos)));
    }
    Some(Oportunidade {
        tipo: "das_a_mais".into(),
        chave: "das_a_mais".into(),
        titulo: "DAS possivelmente pago a mais".into(),
        natureza: "imposto_a_recuperar".into(),
        valor_centavos: h.a_mais_centavos,
        ressalva: None,
        resumo: format!("Pelas notas, o DAS pode ter cobrado de novo tributos já recolhidos antes: {valor} {periodo}."),
        passos,
        premissas,
        acao: "Conferir no PGDAS-D se essas receitas foram separadas. Se não foram, retificar os meses e pedir a restituição.".into(),
        mensagem_cliente: format!(
            "Olá! Conferindo as notas da {empresa}, vimos que parte do Simples pode ter sido paga a mais: cerca de {valor} {periodo}, por produtos que já chegam com imposto recolhido pela indústria. Vamos conferir as declarações e, se confirmar, pedir a devolução. Avisamos assim que tivermos o resultado."
        ),
        comparacao: Some(Comparacao {
            unidade: "brl".into(),
            sufixo: if com.len() == 1 { "no mês".into() } else { format!("em {} meses", com.len()) },
            barras: vec![Barra::nova("DAS lançado", lancado as f64 / 100.0, true), Barra::nova("Com as receitas separadas", separado as f64 / 100.0, false)],
            referencia: None,
        }),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::simples::{InsumosDas, calcular};

    /// RBT12 de R$ 1 milhão e receita do mês em centavos.
    fn est(anexo: &str, comp: &str, receita_mes_c: i64) -> EstimativaDas {
        let (a, m) = crate::util::parse_competencia(comp).unwrap();
        let meses: Vec<(String, i64)> = (1..=12).map(|k| (crate::util::somar_meses(&format!("{a:04}-{m:02}"), -k).unwrap(), if k == 1 { 8_333_337 } else { 8_333_333 })).collect();
        calcular(&InsumosDas { competencia: comp, anexo: Some(anexo), regime: Some("simples_nacional"), receitas_12m_c: &meses, receita_mes_c, devolucoes_12m_c: &[], devolucao_mes_c: 0, meses_anteriores_c: &[], primeira_receita: None, abertura: None, folha: None }).unwrap()
    }

    fn v(cfop: &str, ncm: &str, icms: &str, pis: &str, reais: i64) -> VendaItem {
        VendaItem { cfop: cfop.into(), ncm: ncm.into(), icms: icms.into(), pis: pis.into(), centavos: reais * 100, ..Default::default() }
    }

    fn sep(e: &EstimativaDas, itens: &[VendaItem], das: Option<i64>) -> Separacao {
        let s = separar(&Insumos { estimativa: e, itens, cnae: None, das_lancado_centavos: das, das_sem_mes_centavos: None });
        // as contas fecham ao centavo
        assert_eq!(s.classes.iter().map(|c| c.receita_centavos).sum::<i64>(), s.receita_centavos);
        assert_eq!(s.cheio_centavos - s.fora_centavos, s.separado_centavos);
        assert_eq!(s.fora.iter().map(|f| f.centavos).sum::<i64>(), s.fora_centavos);
        assert_eq!(s.classes.iter().map(|c| c.das_centavos).sum::<i64>(), s.separado_centavos);
        s
    }

    #[test]
    fn revenda_com_st_e_monofasico() {
        // conferido à mão: Anexo I, faixa 4, efetiva 8,45%; ICMS 33,50 + Cofins 12,74 + PIS 2,76 = 49%
        // 30.000 × 8,45% = 2.535,00; ICMS 849,225 → 849,23; Cofins 322,959 → 322,96; PIS 69,966 → 69,97. Soma 1.242,16
        // DAS cheio 8.450,00; separado 7.207,84
        let e = est("I", "2026-11", 10_000_000);
        let itens = [v("5405", "22021000", "500", "04", 30_000), v("5102", "19059090", "102", "49", 70_000)];
        let s = sep(&e, &itens, Some(845_000));
        assert_eq!((s.cheio_centavos, s.fora_centavos, s.separado_centavos), (845_000, 124_216, 720_784));
        assert_eq!((s.situacao.as_str(), s.a_mais_centavos), ("pago_a_mais", 124_216));
        let f: Vec<(&str, i64, &str)> = s.fora.iter().map(|f| (f.tributo.as_str(), f.centavos, f.quem_devolve.as_str())).collect();
        assert_eq!(f, [("Cofins", 32_296, "Receita Federal"), ("PIS/Pasep", 6_997, "Receita Federal"), ("ICMS", 84_923, "Estado")]);
        assert!(s.passos.iter().any(|p| p.contains("Soma: R$ 1.242,16 já recolhidos antes")), "{:?}", s.passos);
        // já separado (com 1% de folga), sem DAS lançado, e DAS com juros: só conta o que saiu
        assert_eq!(sep(&e, &itens, Some(722_000)).situacao, "ja_separado");
        assert_eq!(sep(&e, &itens, None).situacao, "sem_das_lancado");
        let juros = sep(&e, &itens, Some(900_000));
        assert_eq!(juros.a_mais_centavos, 124_216);
        assert!(juros.passos.last().unwrap().contains("outra causa"));
        assert_eq!(sep(&e, &itens, Some(760_000)).a_mais_centavos, 39_216);
        // guia em dobro ou receita faltando (mais de 10% acima da cheia): não vira valor
        assert_eq!(sep(&e, &itens, Some(929_500)).situacao, "pago_a_mais");
        let dobro = sep(&e, &itens, Some(1_441_570));
        assert_eq!((dobro.situacao.as_str(), dobro.a_mais_centavos), ("das_nao_bate", 0));
        assert!(dobro.passos.last().unwrap().contains("R$ 5.965,70 acima até da conta cheia"), "{:?}", dobro.passos.last());
        // pouca receita separada: o DAS cheio não passa por já separado
        let pouco = sep(&e, &[v("5405", "19059090", "500", "49", 1_000)], Some(845_000));
        assert_eq!((pouco.fora_centavos, pouco.situacao.as_str(), pouco.a_mais_centavos), (2_831, "pago_a_mais", 2_831));
    }

    #[test]
    fn o_que_a_nota_nao_prova_fica_a_conferir() {
        let e = est("I", "2026-11", 10_000_000);
        // refrigerante com CST comum; 5405 com CSOSN comum; cesta básica (CST 06) segue no DAS
        let s = sep(&e, &[v("5102", "22021000", "102", "49", 10_000), v("5405", "19059090", "102", "49", 10_000), v("5102", "10063021", "102", "06", 20_000)], Some(845_000));
        assert_eq!((s.fora_centavos, s.situacao.as_str()), (0, "nada_a_separar"));
        // 10.000 × 8,45% × 12,74% = 107,65; × 2,76% = 23,32 e 10.000 × 8,45% × 33,50% = 283,08
        assert_eq!(s.conferir_centavos, 10_765 + 2_332 + 28_308);
        assert!(s.conferir.iter().any(|c| c.motivo.contains("bebidas frias") && c.receita_centavos == 1_000_000));
        // bebida fria no varejo com alíquota zero (CST 06) é prova
        let s = sep(&e, &[v("5102", "22030000", "102", "06", 10_000)], None);
        assert_eq!(s.fora_centavos, 13_097);
        assert_eq!(s.com_itens_centavos, 1_000_000);
        assert!(s.classes.iter().any(|c| c.rotulo == "Receita sem nota com itens" && c.receita_centavos == 9_000_000));
    }

    #[test]
    fn mais_de_um_anexo_iss_retido_e_exportacao() {
        let e = est("I", "2026-11", 10_000_000);
        let servico = VendaItem { servico: true, iss_retido: true, centavos: 2_000_000, ..Default::default() };
        let s = sep(&e, &[v("5102", "", "102", "49", 50_000), v("5101", "", "101", "49", 20_000), v("7102", "", "300", "08", 10_000), servico.clone()], None);
        let c = |r: &str| s.classes.iter().find(|c| c.rotulo.starts_with(r)).unwrap();
        // Anexo II: (1 mi × 11,2% − 22.500) ÷ 1 mi = 8,95%; Anexo III: (1 mi × 16% − 35.640) ÷ 1 mi = 12,436%
        assert_eq!((c("Produção").anexo.as_str(), c("Produção").das_centavos), ("II", 179_000));
        assert_eq!((c("Serviços").anexo.as_str(), c("Serviços").cheio_centavos, c("Serviços").fora_centavos), ("III", 248_720, 80_834));
        // exportação: 10.000 × 8,45% × 49%
        assert_eq!((c("Exportação").anexo.as_str(), c("Exportação").fora_centavos), ("I", 41_405));
        assert_eq!(s.avisos.len(), 3, "{:?}", s.avisos);
        // padaria que vende o que faz: produção no Anexo I
        let p = separar(&Insumos { estimativa: &e, itens: &[v("5101", "", "102", "49", 20_000)], cnae: Some("1091102"), das_lancado_centavos: None, das_sem_mes_centavos: None });
        assert!(p.classes.iter().all(|c| c.anexo == "I"));
        // empresa de serviço no Anexo V: o serviço usa o anexo dela, a peça vendida vai para o I
        let v5 = sep(&est("V", "2026-11", 3_000_000), &[servico, v("5102", "87083090", "102", "04", 10_000)], None);
        assert_eq!(v5.classes.iter().map(|c| c.anexo.as_str()).collect::<Vec<_>>(), ["V", "I"]);
    }

    #[test]
    fn devolucao_abate_e_depois_do_pis_cofins_so_separa_icms() {
        let e = est("I", "2026-11", 10_000_000);
        let s = sep(&e, &[v("5405", "22021000", "500", "04", 30_000), v("1411", "22021000", "500", "04", -10_000)], None);
        assert_eq!(s.fora_centavos, 82_810);
        // devolução com outro CSOSN e CST abate o mesmo grupo; a de exportação abate a exportação
        let s = sep(&e, &[v("5405", "22021000", "500", "04", 30_000), v("5411", "22021000", "900", "99", -10_000)], None);
        assert_eq!(s.fora_centavos, 82_810);
        let s = sep(&e, &[v("7101", "", "300", "08", 10_000), v("3201", "", "900", "98", -10_000)], None);
        assert_eq!((s.fora_centavos, s.com_itens_centavos), (0, 0));
        let so_devolucao = sep(&e, &[v("1202", "19059090", "102", "49", -10_000)], None);
        assert_eq!((so_devolucao.com_itens_centavos, so_devolucao.avisos.len()), (0, 1));
        // janeiro e fevereiro de 2027: a CBS foi adiada, e o CST 04 ainda tira PIS e Cofins
        for mes in ["2027-01", "2027-02"] {
            let s = sep(&est("I", mes, 10_000_000), &[v("5405", "22021000", "500", "04", 30_000)], None);
            assert_eq!(s.fora_centavos, 124_216, "{mes}");
            assert!(s.fora.iter().any(|f| f.tributo == "PIS/Pasep") && s.fora.iter().any(|f| f.tributo == "Cofins"), "{:?}", s.fora);
            assert!(s.avisos.iter().any(|a| a.contains("até fevereiro de 2027") && a.contains("ainda pode mudar") && a.contains("pode sair como CBS e IBS")), "{:?}", s.avisos);
        }
        // de março em diante, só o ICMS: 30.000 × 8,45% × 33,5%
        let s = sep(&est("I", "2027-03", 10_000_000), &[v("5405", "22021000", "500", "04", 30_000)], None);
        assert_eq!((s.fora_centavos, s.fora.len(), s.fora[0].tributo.as_str()), (84_923, 1, "ICMS"));
        assert!(s.avisos.iter().any(|a| a.contains("A CBS substitui PIS e Cofins")), "{:?}", s.avisos);
        // notas acima da receita lançada: a base é a das notas
        assert_eq!(sep(&est("I", "2026-11", 1_000_000), &[v("5102", "", "102", "49", 30_000)], None).receita_centavos, 3_000_000);
    }

    #[test]
    fn devolucao_nao_volta_como_receita_sem_nota() {
        // venda de R$ 100.000 e devolução de R$ 5.000, as duas com nota: base de R$ 95.000
        let itens = [v("5102", "19059090", "102", "49", 100_000), v("1202", "19059090", "102", "49", -5_000)];
        let confere = |e: &EstimativaDas| {
            let s = sep(e, &itens, None);
            assert_eq!((s.receita_centavos, s.cheio_centavos), (9_500_000, 802_750), "{:?}", s.passos);
            assert!(s.classes.iter().all(|c| c.rotulo != "Receita sem nota com itens"));
        };
        // devolução só na nota
        confere(&est("I", "2026-11", 10_000_000));
        // na nota e no lançamento: abate uma vez só
        confere(&EstimativaDas { receita_mes: 95_000.0, devolucoes_mes: 5_000.0, ..est("I", "2026-11", 10_000_000) });
    }

    #[test]
    fn guia_sem_o_mes_nao_vira_valor() {
        let e = est("I", "2026-11", 10_000_000);
        let itens = [v("5405", "22021000", "500", "04", 30_000), v("5102", "19059090", "102", "49", 70_000)];
        let com = |das, sem_mes| separar(&Insumos { estimativa: &e, itens: &itens, cnae: None, das_lancado_centavos: das, das_sem_mes_centavos: sem_mes });
        let s = com(None, Some(864_942));
        assert_eq!((s.situacao.as_str(), s.a_mais_centavos, s.lancado_centavos), ("guia_sem_mes", 0, Some(864_942)));
        assert!(s.passos.last().unwrap().contains("nada a recuperar até conferir"), "{:?}", s.passos);
        assert!(oportunidade("X", &historico(&[s])).is_none());
        // com a guia do mês identificada, a solta não soma nem atrapalha
        let s = com(Some(845_000), Some(864_942));
        assert_eq!((s.situacao.as_str(), s.a_mais_centavos, s.lancado_centavos), ("pago_a_mais", 124_216, Some(845_000)));
    }

    #[test]
    fn historico_vira_oportunidade() {
        let itens = [v("5405", "22021000", "500", "04", 30_000), v("5102", "19059090", "102", "49", 70_000)];
        let meses: Vec<Separacao> = ["2026-09", "2026-10", "2026-11"]
            .iter()
            .zip([Some(845_000), None, Some(760_000)])
            .map(|(c, das)| sep(&est("I", c, 10_000_000), &itens, das))
            .collect();
        let h = historico(&meses);
        assert_eq!((h.a_mais_centavos, h.meses_a_mais, h.sem_das_centavos), (124_216 + 39_216, 2, 124_216));
        assert_eq!(h.por_tributo.iter().map(|t| t.centavos).sum::<i64>(), h.a_mais_centavos);
        let o = oportunidade("Mercado X", &h).unwrap();
        assert_eq!((o.valor_centavos, o.natureza.as_str()), (163_432, "imposto_a_recuperar"));
        assert!(o.resumo.contains("R$ 1.634,32 em 2 meses, de 09/2026 a 11/2026"), "{}", o.resumo);
        assert_eq!(o.passos.len(), 3);
        // DAS acima da cheia (juros): a diferença que não vem das receitas separadas é explicada
        let com_juros = historico(&[sep(&est("I", "2026-11", 10_000_000), &itens, Some(900_000))]);
        let o = oportunidade("Mercado X", &com_juros).unwrap();
        assert_eq!(o.valor_centavos, 124_216);
        assert!(o.passos.iter().any(|p| p == "Diferença total: R$ 9.000,00 − R$ 7.207,84 = R$ 1.792,16. Ficam fora R$ 550,00, que não vêm das receitas separadas."), "{:?}", o.passos);
        assert!(oportunidade("Mercado X", &historico(&meses[1..2])).is_none());
    }
}
