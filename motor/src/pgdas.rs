//! Memória do PGDAS-D do mês e rascunho da DEFIS do ano (demanda L6).
//!
//! Nenhuma conta nova de imposto: a receita de cada atividade e o que sai do DAS vêm da separação
//! ([`crate::segregacao`]); o RBT12, a faixa, a alíquota e o fator R vêm do DAS ([`crate::simples`]).
//! Aqui a conta é arrumada como se preenche no PGDAS-D: a receita de cada atividade com as marcações
//! (substituição tributária, tributação monofásica, exportação, ISS retido), as receitas e a folha
//! dos meses anteriores e o valor de cada tributo, arredondado tributo a tributo. O escritório
//! confere e transmite; o valor oficial é o do PGDAS-D.
//!
//! Os nomes das atividades e dos quadros seguem o PGDAS-D e a DEFIS como os conhecemos, sem o manual
//! aberto: estão em `docs/piloto/regras-para-validar.md` (demanda L6) para o contador confirmar.

use serde::{Deserialize, Serialize};

use crate::segregacao::Separacao;
use crate::simples::{EstimativaDas, FatorR, TRIBUTOS, brl, mes_br, partilha, pct};
use crate::transicao::ULTIMA_COMPETENCIA;

/// Um tributo de uma atividade (ou do mês inteiro).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tributo {
    pub tributo: String,
    pub centavos: i64,
    /// Já recolhido antes (ST, monofásico, ISS retido, exportação): o PGDAS-D não cobra.
    pub fora: bool,
}

/// Uma linha de atividade do PGDAS-D.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Atividade {
    /// Como a atividade aparece no PGDAS-D (texto a confirmar no aplicativo).
    pub descricao: String,
    /// O que se marca dentro dela.
    pub marcacoes: Vec<String>,
    pub anexo: String,
    /// O nome da separação na Ledvia (tela Impostos, "DAS com as receitas separadas").
    pub separacao: String,
    pub receita_centavos: i64,
    /// Venda para o exterior (mercado externo).
    pub externo: bool,
    pub faixa: usize,
    pub aliquota_efetiva: f64,
    pub tributos: Vec<Tributo>,
    pub das_centavos: i64,
    pub conta: String,
}

/// Um mês da janela do RBT12.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mes {
    pub mes: String,
    pub vendas_centavos: i64,
    pub devolucoes_centavos: i64,
    /// Vendas − devoluções: o que entra no RBT12.
    pub receita_centavos: i64,
    /// Só quando a atividade tem fator R.
    pub folha_centavos: Option<i64>,
}

/// Um campo, como se preenche, com a conta que o forma.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Campo {
    pub grupo: String,
    pub campo: String,
    pub centavos: Option<i64>,
    /// Quando o campo não é um valor em R$ (fator R, anexo, marcação).
    pub texto: Option<String>,
    pub conta: String,
    pub origem: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Memoria {
    pub competencia: String,
    pub anexo: String,
    /// A receita veio separada das notas item a item (senão, tudo numa atividade).
    pub separada: bool,
    pub receita_interna_centavos: i64,
    pub receita_externa_centavos: i64,
    pub rbt12_centavos: i64,
    /// Meses usados no RBT12 (menos de 12 = início de atividade).
    pub meses_base: i64,
    /// Receita do ano antes deste mês. `None` sem os meses anteriores.
    pub rba_centavos: Option<i64>,
    pub meses: Vec<Mes>,
    pub folha_12m_centavos: Option<i64>,
    pub fator_r: Option<FatorR>,
    pub atividades: Vec<Atividade>,
    pub por_tributo: Vec<Tributo>,
    /// Soma dos tributos de todas as atividades: o total como o PGDAS-D soma.
    pub das_centavos: i64,
    /// O DAS da tela Impostos (tudo num anexo, um arredondamento só).
    pub das_estimado_centavos: i64,
    /// O DAS com as receitas separadas da tela Impostos (um arredondamento por atividade).
    pub das_separado_centavos: Option<i64>,
    /// `das_centavos` − a conta da tela (separada, se houver): só arredondamento.
    pub arredondamento_centavos: i64,
    pub campos: Vec<Campo>,
    /// O que a nota sugere e não prova: fica no DAS, para o escritório olhar.
    pub a_conferir: Vec<String>,
    /// O que o motor ainda não separa: o escritório preenche à mão.
    pub nao_separa: Vec<String>,
    pub avisos: Vec<String>,
}

pub struct Insumos<'a> {
    pub estimativa: &'a EstimativaDas,
    /// A separação do mês pelas notas; `None` = o mês não tem nota com itens.
    pub separacao: Option<&'a Separacao>,
    /// (mês, vendas, devoluções) da janela do RBT12, em centavos.
    pub meses_rbt12: &'a [(String, i64, i64)],
    /// (mês, folha) da janela, quando a atividade tem fator R.
    pub folha_meses: &'a [(String, i64)],
    /// (mês, vendas, devoluções) do mesmo ano, antes da competência.
    pub meses_do_ano: &'a [(String, i64, i64)],
}

fn real(c: i64) -> String {
    brl(c as f64 / 100.0)
}

/// Onde a separação da Ledvia cai no PGDAS-D: (atividade, marcações).
fn atividade_do_pgdas(rotulo: &str, anexo: &str, fator_r: bool) -> (String, Vec<String>) {
    const SEM_ST: &str = "Sem substituição tributária, tributação monofásica ou antecipação com encerramento de tributação";
    let com_st = |tributos: &str| format!("Com substituição tributária, tributação monofásica ou antecipação com encerramento de tributação: {tributos}");
    let servico = |retido: bool| {
        let mut m = vec![if retido { "Com retenção ou substituição tributária de ISS" } else { "Sem retenção ou substituição tributária de ISS" }.to_string()];
        if fator_r {
            m.push("Atividade sujeita ao fator R".into());
        }
        (format!("Prestação de serviços do Anexo {anexo}"), m)
    };
    let revenda = "Revenda de mercadorias, exceto para o exterior".to_string();
    let industria = "Venda de mercadorias industrializadas pelo contribuinte, exceto para o exterior".to_string();
    match rotulo {
        "Revenda com ICMS-ST e PIS/Cofins já recolhidos" => (revenda, vec![com_st("ICMS, PIS/Pasep e Cofins")]),
        "Revenda com PIS/Cofins já recolhidos na indústria" => (revenda, vec![com_st("PIS/Pasep e Cofins")]),
        "Revenda com ICMS-ST já recolhido" => (revenda, vec![com_st("ICMS")]),
        "Exportação" if anexo == "II" => ("Venda de mercadorias industrializadas pelo contribuinte para o exterior".into(), vec![]),
        "Exportação" => ("Revenda de mercadorias para o exterior".into(), vec![]),
        "Produção própria" if anexo == "II" => (industria, vec![SEM_ST.into()]),
        "Serviços com ISS retido pelo cliente" => servico(true),
        "Serviços" => servico(false),
        _ => match anexo {
            "II" => (industria, vec![SEM_ST.into()]),
            "III" | "IV" | "V" => servico(false),
            _ => (revenda, vec![SEM_ST.into()]),
        },
    }
}

/// Uma atividade: os tributos que o anexo e a faixa têm, cada um arredondado sozinho; os que saem
/// (já recolhidos antes) ficam com zero e marcados.
fn atividade(est: &EstimativaDas, rotulo: &str, anexo: &str, receita: i64, fora: &[String], fator_r: bool) -> Option<Atividade> {
    let aliquota = est.aliquota(anexo)?;
    let fatias = partilha(anexo, aliquota.faixa, aliquota.valor())?;
    let mut tributos = Vec::new();
    let mut partes = Vec::new();
    for (t, nome) in TRIBUTOS.iter().enumerate().filter(|(t, _)| fatias[*t] > 0.0) {
        let sai = fora.iter().any(|f| f == nome);
        let centavos = if sai { 0 } else { aliquota.tributo_sobre(anexo, t, receita).unwrap_or(0) };
        partes.push(if sai { format!("{nome} {}: já recolhido antes, não entra", pct(fatias[t], 2)) } else { format!("{nome} {} = {}", pct(fatias[t], 2), real(centavos)) });
        tributos.push(Tributo { tributo: nome.to_string(), centavos, fora: sai });
    }
    let das: i64 = tributos.iter().map(|t| t.centavos).sum();
    let (descricao, marcacoes) = atividade_do_pgdas(rotulo, anexo, fator_r);
    let ef = crate::simples::arred(aliquota.valor(), 6);
    let conta = format!(
        "{} × alíquota efetiva {} (Anexo {anexo}, faixa {}), repartida pela tabela do anexo e arredondada tributo a tributo: {}. Soma = {}.",
        real(receita),
        pct(ef, 4),
        aliquota.faixa,
        partes.join("; "),
        real(das)
    );
    Some(Atividade {
        descricao,
        marcacoes,
        anexo: anexo.to_string(),
        separacao: rotulo.to_string(),
        receita_centavos: receita,
        externo: rotulo == "Exportação",
        faixa: aliquota.faixa,
        aliquota_efetiva: ef,
        tributos,
        das_centavos: das,
        conta,
    })
}

fn campo(grupo: &str, campo: &str, centavos: Option<i64>, texto: Option<String>, conta: String, origem: &str) -> Campo {
    Campo { grupo: grupo.into(), campo: campo.into(), centavos, texto, conta, origem: origem.into() }
}

const G_MES: &str = "1. Receita do mês (período de apuração)";
const G_ANTES: &str = "2. Receitas brutas anteriores";
const G_FOLHA: &str = "3. Folha de salários (fator R)";
const G_DAS: &str = "4. Valores que o PGDAS-D calcula (confira)";

/// A memória do PGDAS-D do mês, a partir do DAS e da separação do motor.
pub fn memoria(i: &Insumos) -> Memoria {
    let est = i.estimativa;
    let comp = est.competencia.as_str();
    let fator_r = est.fator_r.is_some();
    let receita_mes = (est.receita_mes * 100.0).round() as i64;
    let classes: Vec<(String, String, i64, Vec<String>)> = match i.separacao.filter(|s| !s.classes.is_empty()) {
        Some(s) => s.classes.iter().map(|c| (c.rotulo.clone(), c.anexo.clone(), c.receita_centavos, c.fora.iter().map(|f| f.tributo.clone()).collect())).collect(),
        None => vec![("Receita sem nota com itens".into(), est.anexo_aplicado.clone(), receita_mes, vec![])],
    };
    let separada = i.separacao.is_some_and(|s| !s.classes.is_empty());
    let atividades: Vec<Atividade> = classes.iter().filter_map(|(r, a, c, f)| atividade(est, r, a, *c, f, fator_r)).collect();

    let mut por_tributo: Vec<Tributo> = Vec::new();
    for t in atividades.iter().flat_map(|a| &a.tributos) {
        match por_tributo.iter_mut().find(|p| p.tributo == t.tributo) {
            Some(p) => {
                p.centavos += t.centavos;
                p.fora &= t.fora;
            }
            None => por_tributo.push(t.clone()),
        }
    }
    por_tributo.sort_by_key(|t| TRIBUTOS.iter().position(|n| *n == t.tributo));
    let das: i64 = atividades.iter().map(|a| a.das_centavos).sum();
    let das_estimado = (est.das_estimado * 100.0).round() as i64;
    let das_separado = i.separacao.filter(|_| separada).map(|s| s.separado_centavos);
    let arredondamento = das - das_separado.unwrap_or(das_estimado);
    let externa: i64 = atividades.iter().filter(|a| a.externo).map(|a| a.receita_centavos).sum();
    let interna: i64 = atividades.iter().filter(|a| !a.externo).map(|a| a.receita_centavos).sum();
    let rbt12 = (est.rbt12 * 100.0).round() as i64;
    let folha_de = |m: &str| i.folha_meses.iter().find(|(x, _)| x == m).map(|(_, c)| *c);
    let meses: Vec<Mes> = i
        .meses_rbt12
        .iter()
        .map(|(m, v, d)| Mes { mes: m.clone(), vendas_centavos: *v, devolucoes_centavos: *d, receita_centavos: v - d, folha_centavos: fator_r.then(|| folha_de(m).unwrap_or(0)) })
        .collect();
    let janeiro = comp.get(5..7) == Some("01");
    let rba = (janeiro || !i.meses_do_ano.is_empty()).then(|| i.meses_do_ano.iter().filter(|(m, ..)| m.get(..4) == comp.get(..4) && m.as_str() < comp).map(|(_, v, d)| v - d).sum::<i64>());
    let folha_12m = est.fator_r.as_ref().map(|f| (f.folha_12m * 100.0).round() as i64);

    let mut campos = Vec::new();
    let origem_receita = if separada { "Notas fiscais do mês, item a item (tela Notas fiscais)" } else { "Receita bruta lançada no mês (DRE)" };
    campos.push(campo(
        G_MES,
        "Receita bruta do mês, mercado interno",
        Some(interna),
        None,
        format!("Soma das atividades vendidas no Brasil: {}.", atividades.iter().filter(|a| !a.externo).map(|a| real(a.receita_centavos)).collect::<Vec<_>>().join(" + ")),
        origem_receita,
    ));
    campos.push(campo(G_MES, "Receita bruta do mês, mercado externo", Some(externa), None, "Notas de exportação do mês (CFOP 7.xxx e fim específico de exportação).".into(), origem_receita));
    for a in &atividades {
        let rotulo = if a.marcacoes.is_empty() { a.descricao.clone() } else { format!("{} · {}", a.descricao, a.marcacoes.join(" · ")) };
        campos.push(campo(G_MES, &rotulo, Some(a.receita_centavos), None, format!("Na Ledvia: \"{}\", Anexo {}. {}", a.separacao, a.anexo, a.conta), origem_receita));
    }
    let passos_rbt12: Vec<&str> = est.passos.iter().filter(|p| p.contains("RBT12") || p.contains("12 meses")).map(String::as_str).collect();
    campos.push(campo(G_ANTES, "RBT12: receita bruta dos 12 meses anteriores", Some(rbt12), None, passos_rbt12.join(" "), "Receita bruta lançada mês a mês (DRE)"));
    if let Some(r) = rba {
        campos.push(campo(G_ANTES, "Receita do ano antes deste mês (RBA)", Some(r), None, format!("Vendas − devoluções de janeiro até o mês anterior a {}.", mes_br(comp)), "Receita bruta lançada mês a mês (DRE)"));
    }
    for m in &meses {
        let conta = if m.devolucoes_centavos > 0 { format!("Vendas {} − devoluções {}.", real(m.vendas_centavos), real(m.devolucoes_centavos)) } else { "Receita bruta lançada no mês.".into() };
        campos.push(campo(G_ANTES, &format!("Receita de {}", mes_br(&m.mes)), Some(m.receita_centavos), None, conta, "Receita bruta lançada mês a mês (DRE)"));
    }
    if let Some(f) = &est.fator_r {
        let texto_fator: Vec<&str> = est.passos.iter().filter(|p| p.starts_with("Fator R")).map(String::as_str).collect();
        let origem = if f.informada { "Folha de 12 meses digitada na tela Impostos" } else { "Despesas de folha lançadas (salários, pró-labore, encargos)" };
        campos.push(campo(G_FOLHA, "Folha de salários dos 12 meses (FS12)", folha_12m, None, format!("Categorias somadas: {}.", if f.categorias_folha.is_empty() { "nenhuma".into() } else { f.categorias_folha.join(", ") }), origem));
        for m in &meses {
            campos.push(campo(G_FOLHA, &format!("Folha de {}", mes_br(&m.mes)), m.folha_centavos, None, "Despesas de folha lançadas no mês.".into(), origem));
        }
        campos.push(campo(G_FOLHA, "Fator R", None, Some(format!("{}% → Anexo {}", f.centesimos, est.anexo_aplicado)), texto_fator.join(" "), "Calculado pelo motor da Ledvia"));
    }
    for t in &por_tributo {
        let partes: Vec<String> = atividades
            .iter()
            .filter_map(|a| a.tributos.iter().find(|x| x.tributo == t.tributo).filter(|x| !x.fora).map(|x| real(x.centavos)))
            .collect();
        let conta = if partes.is_empty() { "Já recolhido antes em todas as atividades: não entra no DAS.".into() } else { format!("Soma das atividades: {} = {}.", partes.join(" + "), real(t.centavos)) };
        campos.push(campo(G_DAS, &t.tributo, Some(t.centavos), None, conta, "Calculado pelo motor da Ledvia"));
    }
    let mut conta_total = format!("Soma dos tributos: {}.", real(das));
    if arredondamento != 0 {
        conta_total.push_str(&format!(
            " A tela Impostos mostra {}: a diferença de {} é só arredondamento (lá um arredondamento por atividade; aqui um por tributo, como o PGDAS-D).",
            real(das - arredondamento),
            real(arredondamento.abs())
        ));
    }
    campos.push(campo(G_DAS, "Total do DAS", Some(das), None, conta_total, "Calculado pelo motor da Ledvia"));

    let mut a_conferir: Vec<String> = Vec::new();
    let mut avisos: Vec<String> = est.avisos.clone();
    if let Some(s) = i.separacao {
        a_conferir.extend(s.conferir.iter().map(|c| format!("{}: {} de receita; se for o caso, sairiam {} do DAS.", c.motivo, real(c.receita_centavos), real(c.centavos))));
        avisos.extend(s.avisos.iter().cloned());
    }
    avisos.dedup();
    let mut nao_separa = vec![
        "Filial: a Ledvia lança tudo no CNPJ da matriz. Com filial, divida a receita por estabelecimento no PGDAS-D.".to_string(),
        "ISS devido a outro município (local da prestação), isenção ou redução de ICMS e ISS, ISS fixo e imunidade (livros, jornais): não tratados.".into(),
        "Antecipação de ICMS com encerramento de tributação sem o código de ST na nota, e locação de bens móveis (sem ISS): não reconhecidas.".into(),
        "Duas atividades de serviço em anexos diferentes: vão todas para o anexo do cadastro.".into(),
        "Regime de caixa: a Ledvia usa a data da venda (competência).".into(),
    ];
    if !separada {
        nao_separa.insert(0, "Sem nota com itens no mês: toda a receita foi numa atividade só, sem separar ST, monofásico, exportação e ISS retido.".into());
    } else if let Some(s) = i.separacao.filter(|s| s.receita_centavos > s.com_itens_centavos) {
        nao_separa.insert(0, format!("{} da receita não têm nota com itens e foram para o Anexo {} sem separar.", real(s.receita_centavos - s.com_itens_centavos), est.anexo_aplicado));
    }
    if externa > 0 {
        nao_separa.push("Exportação: o PGDAS-D tem um RBT12 próprio para o mercado externo; aqui a conta usa o mesmo RBT12.".into());
    }
    if rbt12 > 360_000_000 {
        nao_separa.push("Sublimite estadual de ICMS e ISS (R$ 3,6 milhões): passou do sublimite e a conta não trata. Confira no PGDAS-D.".into());
    }
    if comp > ULTIMA_COMPETENCIA {
        nao_separa.push("PIS e Cofins monofásicos: a CBS os substitui, e a separação dela ainda não está aqui; só ICMS e ISS saem.".into());
    }
    Memoria {
        competencia: comp.to_string(),
        anexo: est.anexo_aplicado.clone(),
        separada,
        receita_interna_centavos: interna,
        receita_externa_centavos: externa,
        rbt12_centavos: rbt12,
        meses_base: est.meses_base,
        rba_centavos: rba,
        meses,
        folha_12m_centavos: folha_12m,
        fator_r: est.fator_r.clone(),
        atividades,
        por_tributo,
        das_centavos: das,
        das_estimado_centavos: das_estimado,
        das_separado_centavos: das_separado,
        arredondamento_centavos: arredondamento,
        campos,
        a_conferir,
        nao_separa,
        avisos,
    }
}

// ---------- DEFIS ----------

/// Presunção do lucro para o limite do lucro isento, por anexo, em centésimos de ponto (Lei
/// 9.249/1995, art. 15: 8% no comércio e na indústria, 32% nos serviços em geral).
pub fn presuncao_pontos(anexo: &str) -> i64 {
    if matches!(anexo, "I" | "II") { 800 } else { 3_200 }
}

/// Um mês do ano na DEFIS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MesDefis {
    pub mes: String,
    pub receita_centavos: i64,
    pub devolucoes_centavos: i64,
    pub folha_centavos: i64,
    /// O DAS da memória do mês; `None` = a conta não fecha (sem anexo, acima do limite).
    pub das_centavos: Option<i64>,
    pub irpj_centavos: i64,
    /// Receita × presunção do anexo de cada atividade.
    pub presumido_centavos: i64,
    pub exportacao_centavos: i64,
    pub aprovado: bool,
}

impl MesDefis {
    /// O mês a partir da memória do PGDAS-D (ou sem ela, quando a conta não fecha).
    pub fn de(mes: &str, vendas: i64, devolucoes: i64, folha: i64, m: Option<&Memoria>, aprovado: bool) -> MesDefis {
        let irpj = m.map_or(0, |m| m.por_tributo.iter().filter(|t| t.tributo == "IRPJ").map(|t| t.centavos).sum());
        let presumido = m.map_or(0, |m| m.atividades.iter().map(|a| (a.receita_centavos as i128 * presuncao_pontos(&a.anexo) as i128 / 10_000) as i64).sum());
        MesDefis {
            mes: mes.into(),
            receita_centavos: vendas - devolucoes,
            devolucoes_centavos: devolucoes,
            folha_centavos: folha,
            das_centavos: m.map(|m| m.das_centavos),
            irpj_centavos: irpj,
            presumido_centavos: presumido,
            exportacao_centavos: m.map_or(0, |m| m.receita_externa_centavos),
            aprovado,
        }
    }
}

/// Uma linha de um quadro da DEFIS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinhaDefis {
    pub campo: String,
    pub centavos: Option<i64>,
    pub texto: Option<String>,
    /// "ledvia" (a Ledvia tem o dado) ou "escritorio" (preencher no escritório).
    pub quem: String,
    pub conta: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quadro {
    pub titulo: String,
    pub linhas: Vec<LinhaDefis>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Defis {
    pub ano: i32,
    /// AAAA-MM-DD.
    pub prazo: String,
    pub prazo_regra: String,
    pub meses_aprovados: usize,
    pub meses: Vec<MesDefis>,
    pub quadros: Vec<Quadro>,
    pub avisos: Vec<String>,
}

pub struct InsumosDefis<'a> {
    pub ano: i32,
    pub meses: &'a [MesDefis],
    /// Resultado do ano na DRE (receitas − despesas), em centavos.
    pub resultado_centavos: i64,
    pub despesas_centavos: i64,
    /// Distribuição de lucros lançada no ano. `None` = nenhuma categoria de distribuição.
    pub distribuido_centavos: Option<i64>,
    pub tem_folha: bool,
}

fn ledvia(campo: &str, centavos: i64, conta: String) -> LinhaDefis {
    LinhaDefis { campo: campo.into(), centavos: Some(centavos), texto: None, quem: "ledvia".into(), conta }
}

fn escritorio(campo: &str, porque: &str) -> LinhaDefis {
    LinhaDefis { campo: campo.into(), centavos: None, texto: None, quem: "escritorio".into(), conta: porque.into() }
}

/// O rascunho da DEFIS do ano: o que dá para preencher com o que a Ledvia tem, o resto marcado.
pub fn defis(i: &InsumosDefis) -> Defis {
    let soma = |f: fn(&MesDefis) -> i64| -> i64 { i.meses.iter().map(f).sum() };
    let receita = soma(|m| m.receita_centavos);
    let (devolucoes, folha, irpj, presumido, exportacao) =
        (soma(|m| m.devolucoes_centavos), soma(|m| m.folha_centavos), soma(|m| m.irpj_centavos), soma(|m| m.presumido_centavos), soma(|m| m.exportacao_centavos));
    let das: i64 = i.meses.iter().filter_map(|m| m.das_centavos).sum();
    let aprovados = i.meses.iter().filter(|m| m.aprovado).count();
    let limite = (presumido - irpj).max(0);
    let mut avisos = Vec::new();
    if aprovados < 12 {
        avisos.push(format!("Só {aprovados} dos 12 meses de {} estão aprovados: os números ainda podem mudar.", i.ano));
    }
    if i.meses.iter().any(|m| m.das_centavos.is_none() && m.receita_centavos > 0) {
        avisos.push("Há mês com receita em que a conta do DAS não fecha (anexo não informado ou acima do limite): o IRPJ desse mês ficou fora do limite isento.".into());
    }
    let sem_receita = receita == 0 && i.despesas_centavos == 0;
    let quadros = vec![
        Quadro {
            titulo: "Situação da empresa no ano".into(),
            linhas: vec![
                if sem_receita {
                    escritorio("Empresa inativa no ano inteiro", "Sem receita nem despesa lançada: confirme se não houve mutação patrimonial (Res. CGSN 140/2018, art. 72, §§ 7º e 8º).")
                } else {
                    LinhaDefis { campo: "Empresa inativa no ano inteiro".into(), centavos: None, texto: Some("Não".into()), quem: "ledvia".into(), conta: format!("Há receita ou despesa lançada em {}.", i.ano) }
                },
                ledvia("Receita bruta do ano (soma dos PGDAS-D)", receita, format!("Vendas − devoluções dos 12 meses de {}: confira com os PGDAS-D transmitidos.", i.ano)),
                ledvia("DAS do ano (memória do PGDAS-D)", das, "Soma do DAS de cada mês, tributo a tributo.".into()),
            ],
        },
        Quadro {
            titulo: "Informações econômicas e fiscais".into(),
            linhas: vec![
                escritorio("Ganho de capital", "A Ledvia não apura ganho de capital (venda de bem do ativo)."),
                escritorio("Empregados no início do ano", if i.tem_folha { "Cadastro diz que tem folha; a Ledvia não conta empregados." } else { "A Ledvia não conta empregados." }),
                escritorio("Empregados no fim do ano", "A Ledvia não conta empregados."),
                ledvia("Receita de exportação", exportacao, "Notas de exportação do ano, item a item (memória de cada mês).".into()),
                ledvia("Devoluções de vendas", devolucoes, "Devoluções de venda lançadas no ano.".into()),
                ledvia("Total de despesas", i.despesas_centavos, "Despesas do ano na DRE, sem as não operacionais (transferências, empréstimos, distribuição de lucros).".into()),
                ledvia("Folha de salários do ano", folha, "Despesas de folha lançadas (salários, pró-labore, encargos).".into()),
            ],
        },
        Quadro {
            titulo: "Lucro e rendimentos dos sócios".into(),
            linhas: vec![
                ledvia(
                    "Lucro contábil do ano",
                    i.resultado_centavos,
                    "Resultado da DRE dos 12 meses (receitas − custos e despesas). Vale como lucro contábil se a empresa mantém escrituração.".into(),
                ),
                ledvia(
                    "Limite do lucro isento sem escrituração",
                    limite,
                    format!(
                        "Receita de cada atividade × presunção (8% comércio e indústria, 32% serviços) = {} − IRPJ do DAS no ano {} = {} (Res. CGSN 140/2018, art. 145, § 1º). Com escrituração e lucro contábil maior, vale o lucro contábil (§ 2º).",
                        real(presumido),
                        real(irpj),
                        real(limite)
                    ),
                ),
                match i.distribuido_centavos {
                    Some(c) => ledvia("Lucro distribuído lançado no ano", c, "Lançamentos com a categoria de distribuição de lucros.".into()),
                    None => escritorio("Lucro distribuído no ano", "Nenhum lançamento de distribuição de lucros: informe o que foi pago aos sócios."),
                },
                escritorio("Por sócio: CPF, participação no capital, rendimento isento e tributável", "A Ledvia não tem o quadro societário. Use o limite acima para dividir o isento."),
            ],
        },
        Quadro {
            titulo: "Por estabelecimento".into(),
            linhas: vec![
                escritorio("Estoque inicial e estoque final", "A Ledvia não controla estoque."),
                escritorio("Saldo de caixa e bancos no início e no fim do ano", "Confira com os extratos de 31/12; a Ledvia ainda não monta o saldo da DEFIS."),
                escritorio("Aquisições de mercadorias (mercado interno e importação)", "Ainda não separadas das demais compras."),
                escritorio("Entradas e saídas por transferência, devoluções de compras e total de entradas", "Ainda não separadas na Ledvia."),
            ],
        },
    ];
    Defis {
        ano: i.ano,
        prazo: format!("{}-03-31", i.ano + 1),
        prazo_regra: "Até 31 de março do ano seguinte, pelo módulo DEFIS do PGDAS-D (Res. CGSN 140/2018, art. 72, § 1º). Empresa incorporada, cindida, extinta ou fundida entrega até o último dia do mês seguinte ao evento (junho, se for no 1º quadrimestre), pelo § 2º.".into(),
        meses_aprovados: aprovados,
        meses: i.meses.to_vec(),
        quadros,
        avisos,
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::segregacao::{Insumos as Sep, VendaItem, separar};
    use crate::simples::{FolhaDas, InsumosDas, calcular};

    fn estimativa(anexo: &str, receita_mes: i64, fator_r: Option<FolhaDas>) -> EstimativaDas {
        let meses: Vec<(String, i64)> = (1..=12).map(|m| (format!("2025-{m:02}"), 10_000_000)).collect();
        calcular(&InsumosDas {
            competencia: "2026-01",
            anexo: Some(anexo),
            regime: Some("simples_nacional"),
            receitas_12m_c: &meses,
            receita_mes_c: receita_mes,
            devolucoes_12m_c: &[],
            devolucao_mes_c: 0,
            meses_anteriores_c: &[],
            primeira_receita: Some("2020-01"),
            abertura: None,
            folha: fator_r,
        })
        .unwrap()
    }

    fn item(cfop: &str, icms: &str, pis: &str, ncm: &str, centavos: i64) -> VendaItem {
        VendaItem { cfop: cfop.into(), ncm: ncm.into(), icms: icms.into(), pis: pis.into(), servico: false, iss_retido: false, centavos }
    }

    #[test]
    fn sem_notas_tudo_numa_atividade_e_os_tributos_somam_o_das() {
        let est = estimativa("I", 10_000_000, None);
        let meses: Vec<(String, i64, i64)> = (1..=12).map(|m| (format!("2025-{m:02}"), 10_000_000, 0)).collect();
        let m = memoria(&Insumos { estimativa: &est, separacao: None, meses_rbt12: &meses, folha_meses: &[], meses_do_ano: &[] });
        assert!(!m.separada);
        assert_eq!(m.atividades.len(), 1);
        assert_eq!(m.atividades[0].descricao, "Revenda de mercadorias, exceto para o exterior");
        assert_eq!(m.rbt12_centavos, 120_000_000);
        // RBT12 de R$ 1,2 milhão no Anexo I: 4ª faixa, (1,2 mi × 10,7% − 22.500) ÷ 1,2 mi = 8,825%
        assert_eq!(m.atividades[0].faixa, 4);
        assert_eq!(m.das_estimado_centavos, 882_500);
        let soma: i64 = m.por_tributo.iter().map(|t| t.centavos).sum();
        assert_eq!(soma, m.das_centavos);
        assert!((m.das_centavos - 882_500).abs() <= 8, "só arredondamento: {}", m.das_centavos);
        assert_eq!(m.arredondamento_centavos, m.das_centavos - 882_500);
        assert_eq!(m.rba_centavos, Some(0), "janeiro: nada antes no ano");
        assert_eq!(m.meses.len(), 12);
        assert!(m.nao_separa[0].starts_with("Sem nota com itens"));
        assert!(m.campos.iter().any(|c| c.campo == "Total do DAS" && c.centavos == Some(m.das_centavos)));
    }

    #[test]
    fn revenda_com_st_e_monofasico_zera_os_tributos_ja_recolhidos() {
        let est = estimativa("I", 10_000_000, None);
        let itens = vec![
            item("5405", "500", "04", "22021000", 4_000_000), // ST e monofásico
            item("5102", "102", "01", "", 6_000_000),         // demais
        ];
        let sep = separar(&Sep { estimativa: &est, itens: &itens, cnae: None, das_lancado_centavos: None, das_sem_mes_centavos: None });
        let m = memoria(&Insumos { estimativa: &est, separacao: Some(&sep), meses_rbt12: &[], folha_meses: &[], meses_do_ano: &[] });
        assert!(m.separada);
        let st = m.atividades.iter().find(|a| a.receita_centavos == 4_000_000).unwrap();
        assert_eq!(st.descricao, "Revenda de mercadorias, exceto para o exterior");
        assert!(st.marcacoes[0].ends_with("ICMS, PIS/Pasep e Cofins"));
        for t in ["ICMS", "PIS/Pasep", "Cofins"] {
            let x = st.tributos.iter().find(|x| x.tributo == t).unwrap();
            assert!(x.fora && x.centavos == 0, "{t}");
        }
        assert!(st.tributos.iter().any(|x| x.tributo == "IRPJ" && x.centavos > 0 && !x.fora));
        // a memória soma tributo a tributo; a tela, uma vez por atividade: só arredondamento
        assert!(m.arredondamento_centavos.abs() <= 8);
        assert_eq!(m.das_separado_centavos, Some(sep.separado_centavos));
        assert_eq!(m.receita_interna_centavos, 10_000_000);
    }

    #[test]
    fn exportacao_vai_para_o_mercado_externo() {
        let est = estimativa("I", 10_000_000, None);
        let itens = vec![item("7102", "", "", "", 3_000_000), item("5102", "102", "01", "", 7_000_000)];
        let sep = separar(&Sep { estimativa: &est, itens: &itens, cnae: None, das_lancado_centavos: None, das_sem_mes_centavos: None });
        let m = memoria(&Insumos { estimativa: &est, separacao: Some(&sep), meses_rbt12: &[], folha_meses: &[], meses_do_ano: &[] });
        assert_eq!((m.receita_interna_centavos, m.receita_externa_centavos), (7_000_000, 3_000_000));
        assert!(m.atividades.iter().any(|a| a.descricao == "Revenda de mercadorias para o exterior"));
        assert!(m.nao_separa.iter().any(|n| n.contains("RBT12 próprio")));
    }

    #[test]
    fn fator_r_traz_a_folha_mes_a_mes() {
        let folha = FolhaDas { janela_c: 36_000_000, mes_c: 0, categorias: vec!["Salários".into()], informada: false };
        let est = estimativa("V", 10_000_000, Some(folha));
        let meses: Vec<(String, i64, i64)> = (1..=12).map(|m| (format!("2025-{m:02}"), 10_000_000, 0)).collect();
        let folhas: Vec<(String, i64)> = (1..=12).map(|m| (format!("2025-{m:02}"), 3_000_000)).collect();
        let m = memoria(&Insumos { estimativa: &est, separacao: None, meses_rbt12: &meses, folha_meses: &folhas, meses_do_ano: &[] });
        assert_eq!(m.anexo, "III", "folha de 30% leva ao Anexo III");
        assert_eq!(m.folha_12m_centavos, Some(36_000_000));
        assert!(m.meses.iter().all(|x| x.folha_centavos == Some(3_000_000)));
        assert!(m.atividades[0].marcacoes.iter().any(|x| x == "Atividade sujeita ao fator R"));
        assert!(m.campos.iter().any(|c| c.campo == "Fator R" && c.texto.as_deref() == Some("30% → Anexo III")));
    }

    #[test]
    fn defis_soma_o_ano_e_marca_o_que_falta() {
        let est = estimativa("I", 10_000_000, None);
        let m = memoria(&Insumos { estimativa: &est, separacao: None, meses_rbt12: &[], folha_meses: &[], meses_do_ano: &[] });
        let meses: Vec<MesDefis> = (1..=12).map(|k| MesDefis::de(&format!("2026-{k:02}"), 10_000_000, 0, 0, Some(&m), k <= 11)).collect();
        let d = defis(&InsumosDefis { ano: 2026, meses: &meses, resultado_centavos: 25_000_000, despesas_centavos: 95_000_000, distribuido_centavos: None, tem_folha: false });
        assert_eq!(d.prazo, "2027-03-31");
        assert_eq!(d.meses_aprovados, 11);
        let linha = |c: &str| d.quadros.iter().flat_map(|q| &q.linhas).find(|l| l.campo == c).unwrap().clone();
        assert_eq!(linha("Receita bruta do ano (soma dos PGDAS-D)").centavos, Some(120_000_000));
        // 8% de R$ 1,2 milhão = R$ 96 mil, menos o IRPJ dos 12 DAS
        let irpj: i64 = 12 * m.por_tributo.iter().find(|t| t.tributo == "IRPJ").unwrap().centavos;
        assert_eq!(linha("Limite do lucro isento sem escrituração").centavos, Some(9_600_000 - irpj));
        assert_eq!(linha("Ganho de capital").quem, "escritorio");
        assert_eq!(linha("Lucro distribuído no ano").quem, "escritorio");
        assert!(d.avisos[0].contains("11 dos 12"));
    }
}
