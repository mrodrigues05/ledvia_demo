//! Resumo mensal da folha (demanda L7): a planilha ou o CSV que o sistema de folha exporta, com
//! proventos, descontos, INSS, IRRF, FGTS e líquido, por funcionário ou só os totais.
//!
//! Divisão de trabalho, como na leitura de planilha (`planilha`):
//! 1. `planilha::ler` abre o arquivo; `sugerir` acha a linha do cabeçalho e a coluna de cada
//!    campo por palavras-chave (ou o escritório escolhe, e a estrutura fica lembrada);
//! 2. `aplicar` percorre TODAS as linhas, converte cada valor para centavos e separa a linha de
//!    total do arquivo; `conferir` diz, com a conta, se a folha fecha;
//! 3. `lancamentos` monta os títulos da folha (salários, encargos e, só se o arquivo trouxer,
//!    provisões), com a conta de débito e a de crédito que cada um vai gerar no diário.
//!
//! Sem IA e sem arredondamento escondido: tudo em centavos inteiros. As regras contábeis estão em
//! `docs/piloto/regras-para-validar.md` (Demanda L7), a confirmar pelo contador.

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::calendario::feriado_nacional;
use crate::planilha::{Arquivo, linha_do_cabecalho};
use crate::util::{normalizar_texto, parse_competencia, parse_valor, somar_meses};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Campo {
    Funcionario,
    Proventos,
    Descontos,
    InssEmpregado,
    Irrf,
    Liquido,
    InssEmpresa,
    Fgts,
    ProvisaoFerias,
    Provisao13,
}

impl Campo {
    pub const TODOS: [Campo; 10] = [
        Campo::Funcionario,
        Campo::Proventos,
        Campo::Descontos,
        Campo::InssEmpregado,
        Campo::Irrf,
        Campo::Liquido,
        Campo::InssEmpresa,
        Campo::Fgts,
        Campo::ProvisaoFerias,
        Campo::Provisao13,
    ];

    pub fn rotulo(self) -> &'static str {
        match self {
            Campo::Funcionario => "Funcionário",
            Campo::Proventos => "Proventos (salário bruto)",
            Campo::Descontos => "Total de descontos",
            Campo::InssEmpregado => "INSS descontado do funcionário",
            Campo::Irrf => "IRRF descontado",
            Campo::Liquido => "Líquido a pagar",
            Campo::InssEmpresa => "INSS da empresa (patronal)",
            Campo::Fgts => "FGTS",
            Campo::ProvisaoFerias => "Provisão de férias",
            Campo::Provisao13 => "Provisão de 13º",
        }
    }

    /// Desconto: no arquivo pode vir com sinal de menos; vale o valor sem sinal.
    fn e_desconto(self) -> bool {
        matches!(self, Campo::Descontos | Campo::InssEmpregado | Campo::Irrf)
    }
}

/// Campo de um cabeçalho (ou rótulo de linha) pelas palavras. Base de cálculo nunca é valor.
pub fn campo_do_texto(texto: &str) -> Option<Campo> {
    let n = format!(" {} ", normalizar_texto(texto).replace(|c: char| !c.is_alphanumeric(), " ").split_whitespace().collect::<Vec<_>>().join(" "));
    let tem = |chaves: &[&str]| chaves.iter().any(|k| n.contains(k));
    if n.trim().is_empty() || tem(&[" base ", " bc ", " aliquota", " percentual", " dependente", " qtd ", " quantidade", " horas ", " dias ", " cpf", " matricula", " codigo", " cargo", " admissao"]) {
        return None;
    }
    if tem(&[" provis"]) {
        return if tem(&[" ferias"]) {
            Some(Campo::ProvisaoFerias)
        } else if tem(&[" 13", " decimo"]) {
            Some(Campo::Provisao13)
        } else {
            None
        };
    }
    if tem(&[" fgts"]) {
        return Some(Campo::Fgts);
    }
    if tem(&[" inss", " cpp ", " previdencia"]) {
        return if tem(&[" empresa", " patronal", " empregador", " cpp "]) { Some(Campo::InssEmpresa) } else { Some(Campo::InssEmpregado) };
    }
    if tem(&[" irrf", " irf ", " ir retido", " imposto de renda"]) {
        return Some(Campo::Irrf);
    }
    if tem(&[" liquido"]) {
        return Some(Campo::Liquido);
    }
    if tem(&[" desconto"]) {
        return Some(Campo::Descontos);
    }
    if tem(&[" provento", " bruto", " vencimento", " remuneracao"]) {
        return Some(Campo::Proventos);
    }
    if tem(&[" funcionario", " colaborador", " empregado", " nome", " servidor", " trabalhador"]) {
        return Some(Campo::Funcionario);
    }
    None
}

/// Onde está cada campo no arquivo.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Mapeamento {
    pub aba: String,
    /// "colunas": uma linha por funcionário (ou uma linha só de totais), um campo por coluna.
    /// "rotulos": uma linha por total, com o rótulo numa coluna e o valor ao lado.
    pub formato: String,
    /// Linha do cabeçalho, a partir de 0 (formato "colunas").
    pub cabecalho: usize,
    /// Campo → coluna, a partir de 0 (formato "colunas").
    pub colunas: BTreeMap<Campo, usize>,
}

/// Proposta por regras: a aba e a linha de cabeçalho com mais campos reconhecidos. Sem cabeçalho
/// reconhecível, tenta o formato de rótulos ("Total de proventos | 10.000,00").
pub fn sugerir(a: &Arquivo) -> Option<Mapeamento> {
    let mut melhor: Option<(usize, Mapeamento)> = None;
    for aba in a.abas.iter().filter(|x| x.linhas.len() >= 2) {
        let Some(cab) = linha_do_cabecalho(aba) else { continue };
        let mut colunas = BTreeMap::new();
        for (j, c) in aba.linhas[cab].iter().enumerate() {
            if let Some(campo) = campo_do_texto(c) {
                colunas.entry(campo).or_insert(j);
            }
        }
        let valores = colunas.keys().filter(|c| **c != Campo::Funcionario).count();
        if valores >= 2 && melhor.as_ref().is_none_or(|(n, _)| valores > *n) {
            melhor = Some((valores, Mapeamento { aba: aba.nome.clone(), formato: "colunas".into(), cabecalho: cab, colunas }));
        }
    }
    if let Some((_, m)) = melhor {
        return Some(m);
    }
    a.abas
        .iter()
        .map(|aba| (aba, ler_rotulos(&aba.linhas).len()))
        .filter(|(_, n)| *n >= 2)
        .max_by_key(|(_, n)| *n)
        .map(|(aba, _)| Mapeamento { aba: aba.nome.clone(), formato: "rotulos".into(), ..Default::default() })
}

/// Formato de rótulos: (campo, centavos, linha). Vale a primeira linha de cada campo.
fn ler_rotulos(linhas: &[Vec<String>]) -> Vec<(Campo, i64, usize)> {
    let mut vistos = BTreeMap::new();
    for (i, l) in linhas.iter().enumerate() {
        let Some((j, campo)) = l.iter().enumerate().find_map(|(j, c)| campo_do_texto(c).filter(|c| *c != Campo::Funcionario).map(|c| (j, c))) else { continue };
        let Some(v) = l.iter().skip(j + 1).find_map(|c| parse_valor(c)) else { continue };
        vistos.entry(campo).or_insert((centavos(v, campo), i));
    }
    vistos.into_iter().map(|(c, (v, i))| (c, v, i)).collect()
}

fn centavos(v: f64, campo: Campo) -> i64 {
    let c = (v * 100.0).round() as i64;
    if campo.e_desconto() { c.abs() } else { c }
}

/// Uma linha lida: o nome (ou o rótulo do total) e os valores em centavos.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Linha {
    pub nome: String,
    /// "Aba Folha · linha 7"
    pub local: String,
    pub valores: BTreeMap<Campo, i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Leitura {
    pub funcionarios: Vec<Linha>,
    /// A linha de total que o próprio arquivo traz (para conferir a soma).
    pub total_do_arquivo: Option<Linha>,
    /// (local, motivo)
    pub descartes: Vec<(String, String)>,
    /// Soma das linhas lidas, por campo.
    pub totais: BTreeMap<Campo, i64>,
}

fn e_linha_de_total(l: &[String]) -> bool {
    l.iter().any(|c| {
        let n = normalizar_texto(c);
        n.starts_with("total") || n.starts_with("soma") || n == "totais"
    })
}

/// Aplica o mapeamento a todas as linhas.
pub fn aplicar(a: &Arquivo, m: &Mapeamento) -> Result<Leitura, String> {
    let aba = a.abas.iter().find(|x| x.nome == m.aba).or_else(|| (a.abas.len() == 1).then(|| &a.abas[0])).ok_or_else(|| format!("a aba \"{}\" não está no arquivo", m.aba))?;
    let mut leitura = Leitura::default();
    if m.formato == "rotulos" {
        let mut l = Linha { nome: "Totais do resumo".into(), local: format!("Aba {}", aba.nome), valores: BTreeMap::new() };
        for (campo, v, _) in ler_rotulos(&aba.linhas) {
            l.valores.insert(campo, v);
        }
        if l.valores.is_empty() {
            return Err("nenhum total reconhecido no resumo".into());
        }
        leitura.totais = l.valores.clone();
        leitura.funcionarios.push(l);
        return Ok(leitura);
    }
    if m.colunas.keys().all(|c| *c == Campo::Funcionario) {
        return Err("escolha ao menos uma coluna de valor".into());
    }
    for (i, linha) in aba.linhas.iter().enumerate().skip(m.cabecalho + 1) {
        let local = format!("Aba {} · linha {}", aba.nome, i + 1);
        let nome = m.colunas.get(&Campo::Funcionario).and_then(|j| linha.get(*j)).map(|s| s.trim().to_string()).unwrap_or_default();
        let mut valores = BTreeMap::new();
        let mut ilegivel = None;
        for (campo, j) in m.colunas.iter().filter(|(c, _)| **c != Campo::Funcionario) {
            let celula = linha.get(*j).map(|s| s.trim()).unwrap_or("");
            if celula.is_empty() || celula == "-" {
                continue;
            }
            match parse_valor(celula) {
                Some(v) => {
                    valores.insert(*campo, centavos(v, *campo));
                }
                None => ilegivel = Some(format!("valor ilegível em {}: \"{celula}\"", campo.rotulo())),
            }
        }
        if valores.is_empty() && ilegivel.is_none() {
            continue; // linha vazia, título ou separador
        }
        if e_linha_de_total(linha) {
            if leitura.total_do_arquivo.is_none() {
                leitura.total_do_arquivo = Some(Linha { nome: "Total do arquivo".into(), local, valores });
            }
            continue;
        }
        if let Some(motivo) = ilegivel {
            leitura.descartes.push((local, motivo));
            continue;
        }
        if let Some((campo, _)) = valores.iter().find(|(c, v)| **v < 0 && !c.e_desconto() && **c != Campo::Liquido) {
            leitura.descartes.push((local, format!("{} negativo", campo.rotulo())));
            continue;
        }
        for (c, v) in &valores {
            *leitura.totais.entry(*c).or_default() += v;
        }
        let nome = if nome.is_empty() { format!("Linha {}", i + 1) } else { nome };
        leitura.funcionarios.push(Linha { nome, local, valores });
    }
    if leitura.funcionarios.is_empty() {
        return Err("nenhuma linha de funcionário com valor".into());
    }
    Ok(leitura)
}

/// Uma conferência, com a conta escrita.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Conferencia {
    pub ok: bool,
    pub texto: String,
}

/// Os números da folha do mês, já conferidos, em centavos.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Totais {
    pub proventos: i64,
    pub inss_empregado: i64,
    pub irrf: i64,
    /// Descontos que não são INSS nem IRRF (adiantamento, vale-transporte, faltas, pensão…).
    pub outros_descontos: i64,
    pub liquido: i64,
    pub inss_empresa: i64,
    pub fgts: i64,
    pub provisao_ferias: Option<i64>,
    pub provisao_13: Option<i64>,
    /// Folha do mês para o fator R: proventos + INSS da empresa + FGTS (provisão não entra).
    pub folha_fator_r: i64,
}

pub fn brl_c(c: i64) -> String {
    crate::simples::brl(c as f64 / 100.0)
}

/// Confere a folha e devolve os totais (ou só as conferências, se não fecha).
pub fn conferir(l: &Leitura) -> (Vec<Conferencia>, Option<Totais>) {
    let mut c = Vec::new();
    let t = |campo: Campo| l.totais.get(&campo).copied();
    let mut fecha = true;
    // a soma das linhas = a linha de total do arquivo, campo a campo
    if let Some(total) = &l.total_do_arquivo {
        for (campo, v) in &total.valores {
            let soma = t(*campo).unwrap_or(0);
            let ok = soma == *v;
            fecha &= ok;
            c.push(Conferencia {
                ok,
                texto: if ok {
                    format!("{}: soma das linhas {} = total do arquivo", campo.rotulo(), brl_c(soma))
                } else {
                    format!("{}: soma das linhas {} ≠ total do arquivo {} (diferença {})", campo.rotulo(), brl_c(soma), brl_c(*v), brl_c(soma - v))
                },
            });
        }
    }
    // cada funcionário: proventos − descontos = líquido
    for f in &l.funcionarios {
        let (p, d, liq) = (f.valores.get(&Campo::Proventos), f.valores.get(&Campo::Descontos), f.valores.get(&Campo::Liquido));
        if let (Some(p), Some(d), Some(liq)) = (p, d, liq)
            && p - d != *liq
        {
            fecha = false;
            c.push(Conferencia { ok: false, texto: format!("{}: proventos {} − descontos {} = {}, mas o líquido é {}", f.nome, brl_c(*p), brl_c(*d), brl_c(p - d), brl_c(*liq)) });
        }
    }
    let Some(proventos) = t(Campo::Proventos).filter(|p| *p > 0) else {
        c.push(Conferencia { ok: false, texto: "Falta a coluna de proventos (salário bruto): sem ela não há despesa de salário a lançar".into() });
        return (c, None);
    };
    let (inss, irrf) = (t(Campo::InssEmpregado).unwrap_or(0), t(Campo::Irrf).unwrap_or(0));
    // descontos: o total do arquivo; sem ele, proventos − líquido; sem nenhum dos dois, INSS + IRRF
    let descontos = match (t(Campo::Descontos), t(Campo::Liquido)) {
        (Some(d), _) => d,
        (None, Some(liq)) => proventos - liq,
        (None, None) => inss + irrf,
    };
    let liquido = proventos - descontos;
    if let Some(liq) = t(Campo::Liquido) {
        let ok = liq == liquido;
        fecha &= ok;
        c.push(Conferencia {
            ok,
            texto: if ok {
                format!("Proventos {} − descontos {} = líquido {}", brl_c(proventos), brl_c(descontos), brl_c(liquido))
            } else {
                format!("Proventos {} − descontos {} = {}, mas o líquido do arquivo é {}", brl_c(proventos), brl_c(descontos), brl_c(liquido), brl_c(liq))
            },
        });
    }
    let outros = descontos - inss - irrf;
    if outros < 0 {
        fecha = false;
        c.push(Conferencia { ok: false, texto: format!("INSS {} + IRRF {} passam do total de descontos {}", brl_c(inss), brl_c(irrf), brl_c(descontos)) });
    }
    if liquido < 0 {
        fecha = false;
        c.push(Conferencia { ok: false, texto: format!("Descontos {} maiores que os proventos {}", brl_c(descontos), brl_c(proventos)) });
    }
    if !fecha {
        return (c, None);
    }
    let (inss_empresa, fgts) = (t(Campo::InssEmpresa).unwrap_or(0), t(Campo::Fgts).unwrap_or(0));
    let folha_fator_r = proventos + inss_empresa + fgts;
    c.push(Conferencia { ok: true, texto: format!("Folha do mês para o fator R: proventos {} + INSS da empresa {} + FGTS {} = {} (provisão não entra)", brl_c(proventos), brl_c(inss_empresa), brl_c(fgts), brl_c(folha_fator_r)) });
    let totais = Totais {
        proventos,
        inss_empregado: inss,
        irrf,
        outros_descontos: outros,
        liquido,
        inss_empresa,
        fgts,
        provisao_ferias: t(Campo::ProvisaoFerias).filter(|v| *v > 0),
        provisao_13: t(Campo::Provisao13).filter(|v| *v > 0),
        folha_fator_r,
    };
    (c, Some(totais))
}

// ---------- títulos da folha ----------

/// Conta de débito: grupo da DRE (as analíticas são criadas pelo plano, uma por categoria).
pub const DEBITO: &str = "4.2 Despesas operacionais";
/// Conta de crédito de todo título a pagar (ver `contabil::FORNECEDORES`).
pub const CREDITO: &str = "2.1.1.01 Fornecedores e contas a pagar";
pub const GRUPO: &str = "despesas_operacionais";

pub const CAT_SALARIOS: &str = "Salários e ordenados";
pub const CAT_INSS: &str = "INSS patronal sobre a folha";
pub const CAT_FGTS: &str = "FGTS sobre a folha";
pub const CAT_PROV_FERIAS: &str = "Provisão de férias";
pub const CAT_PROV_13: &str = "Provisão de 13º salário";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Titulo {
    /// liquido | inss_retido | irrf_retido | outros_descontos | inss_empresa | fgts | provisao_ferias | provisao_13
    pub chave: String,
    pub descricao: String,
    pub categoria: String,
    pub contraparte: String,
    pub centavos: i64,
    /// AAAA-MM-DD do último dia da competência
    pub data_competencia: String,
    pub vencimento: Option<String>,
    pub debito: String,
    pub credito: String,
    /// De onde sai o valor, com a conta.
    pub conta: String,
    /// A regra do vencimento, em uma frase.
    pub regra: String,
}

fn ultimo_dia(comp: &str) -> Option<NaiveDate> {
    let (a, m) = parse_competencia(&somar_meses(comp, 1)?)?;
    NaiveDate::from_ymd_opt(a, m, 1).map(|d| d - Duration::days(1))
}

/// 5º dia útil do mês seguinte contando o sábado (CLT, art. 459, § 1º; IN SIT 1/1989): domingo e
/// feriado nacional não contam.
pub fn vencimento_salario(comp: &str) -> Option<NaiveDate> {
    let mut d = ultimo_dia(comp)? + Duration::days(1);
    let mut n = 0;
    loop {
        if d.weekday() != Weekday::Sun && !feriado_nacional(d) {
            n += 1;
            if n == 5 {
                return Some(d);
            }
        }
        d += Duration::days(1);
    }
}

/// Vencimento da guia da folha (DCTFWeb ou FGTS Digital) no calendário de obrigações.
fn vencimento_guia(comp: &str, chave: &str) -> Option<NaiveDate> {
    let prox = somar_meses(comp, 1)?;
    let p = crate::obrigacoes::Perfil { regime: Some("lucro_real"), tem_folha: true, tem_parcelamento: false };
    crate::obrigacoes::do_mes(&prox, &p)?.obrigacoes.into_iter().find(|o| o.chave == chave).map(|o| o.vencimento)
}

/// Os títulos da folha do mês: o salário bruto vira despesa, repartida por quem recebe (os
/// funcionários, o INSS e o IRRF retidos, os outros descontos); os encargos e as provisões (só as
/// que o arquivo traz) vêm em seguida. Valor zero não vira título.
pub fn titulos(comp: &str, t: &Totais) -> Result<Vec<Titulo>, String> {
    let data = ultimo_dia(comp).ok_or("competência inválida; use AAAA-MM")?.to_string();
    let mes = crate::simples::mes_br(comp);
    let sal = vencimento_salario(comp).map(|d| d.to_string());
    let dctf = vencimento_guia(comp, "dctfweb").map(|d| d.to_string());
    let fgts = vencimento_guia(comp, "fgts").map(|d| d.to_string());
    let regra_sal = "5º dia útil do mês seguinte, contando o sábado (CLT, art. 459)";
    let regra_dctf = "dia 20 do mês seguinte, antecipa (DCTFWeb)";
    let mut v = Vec::new();
    let mut por = |chave: &str, descricao: String, categoria: &str, contraparte: &str, centavos: i64, vencimento: Option<String>, conta: String, regra: &str| {
        if centavos > 0 {
            v.push(Titulo {
                chave: chave.into(),
                descricao,
                categoria: categoria.into(),
                contraparte: contraparte.into(),
                centavos,
                data_competencia: data.clone(),
                vencimento,
                debito: format!("{DEBITO} › {categoria}"),
                credito: CREDITO.into(),
                conta,
                regra: regra.into(),
            });
        }
    };
    let bruto = format!("parte dos proventos de {}", brl_c(t.proventos));
    por(
        "liquido",
        format!("Folha {mes}: salários líquidos"),
        CAT_SALARIOS,
        "Funcionários (folha)",
        t.liquido,
        sal.clone(),
        format!("proventos {} − INSS {} − IRRF {} − outros descontos {} = {}", brl_c(t.proventos), brl_c(t.inss_empregado), brl_c(t.irrf), brl_c(t.outros_descontos), brl_c(t.liquido)),
        regra_sal,
    );
    por("inss_retido", format!("Folha {mes}: INSS descontado dos funcionários"), CAT_SALARIOS, "Receita Federal (DCTFWeb)", t.inss_empregado, dctf.clone(), bruto.clone(), regra_dctf);
    por("irrf_retido", format!("Folha {mes}: IRRF descontado dos funcionários"), CAT_SALARIOS, "Receita Federal (DCTFWeb)", t.irrf, dctf.clone(), bruto.clone(), regra_dctf);
    por(
        "outros_descontos",
        format!("Folha {mes}: outros descontos (conferir o destino)"),
        CAT_SALARIOS,
        "Outros descontos da folha",
        t.outros_descontos,
        sal,
        format!("descontos − INSS − IRRF = {}; adiantamento, vale-transporte, faltas ou pensão: o contador diz a conta", brl_c(t.outros_descontos)),
        regra_sal,
    );
    por("inss_empresa", format!("Folha {mes}: INSS da empresa"), CAT_INSS, "Receita Federal (DCTFWeb)", t.inss_empresa, dctf, "valor do arquivo".into(), regra_dctf);
    por("fgts", format!("Folha {mes}: FGTS"), CAT_FGTS, "FGTS Digital", t.fgts, fgts, "valor do arquivo".into(), "dia 20 do mês seguinte, antecipa (FGTS Digital)");
    por("provisao_ferias", format!("Folha {mes}: provisão de férias"), CAT_PROV_FERIAS, "Provisões trabalhistas", t.provisao_ferias.unwrap_or(0), None, "valor do arquivo (só porque o arquivo traz)".into(), "sem vencimento: é provisão");
    por("provisao_13", format!("Folha {mes}: provisão de 13º"), CAT_PROV_13, "Provisões trabalhistas", t.provisao_13.unwrap_or(0), None, "valor do arquivo (só porque o arquivo traz)".into(), "sem vencimento: é provisão");
    Ok(v)
}

/// A competência que o arquivo diz ser (texto "11/2026", "novembro de 2026" ou "Competência:
/// 11/2026" nas primeiras linhas), para avisar quando não bate com a escolhida.
pub fn competencia_no_arquivo(a: &Arquivo) -> Option<String> {
    for aba in &a.abas {
        for l in aba.linhas.iter().take(8) {
            for c in l {
                let n = normalizar_texto(c);
                for parte in c.split(|ch: char| !(ch.is_ascii_digit() || ch == '/')).filter(|p| !p.is_empty()) {
                    if let Some((m, y)) = parte.split_once('/')
                        && let (Ok(m), Ok(y)) = (m.parse::<u32>(), y.parse::<i32>())
                        && (1..=12).contains(&m)
                        && (2000..2100).contains(&y)
                        && !parte.contains("//")
                        && parte.matches('/').count() == 1
                    {
                        return Some(format!("{y:04}-{m:02}"));
                    }
                }
                if let Some(comp) = crate::planilha::competencia_de_rotulo(&n.replace(" de ", " ")) {
                    return Some(comp);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::planilha::Aba;

    fn arq(linhas: &[&[&str]]) -> Arquivo {
        Arquivo { nome: "folha.csv".into(), abas: vec![Aba { nome: "Planilha".into(), linhas: linhas.iter().map(|l| l.iter().map(|c| c.to_string()).collect()).collect() }] }
    }

    fn por_funcionario() -> Arquivo {
        arq(&[
            &["Resumo da folha - Competência 11/2026", "", "", "", "", "", "", "", "", ""],
            &["Funcionário", "Salário base", "Total de proventos", "INSS", "IRRF", "Total de descontos", "Líquido", "Base FGTS", "FGTS", "INSS empresa"],
            &["Ana Fictícia", "3.000,00", "3.500,00", "-315,00", "-45,20", "-660,20", "2.839,80", "3.500,00", "280,00", "700,00"],
            &["Bruno Fictício", "2.000,00", "2.000,00", "160,00", "0,00", "160,00", "1.840,00", "2.000,00", "160,00", "400,00"],
            &["", "", "", "", "", "", "", "", "", ""],
            &["TOTAL", "5.000,00", "5.500,00", "475,00", "45,20", "820,20", "4.679,80", "5.500,00", "440,00", "1.100,00"],
        ])
    }

    #[test]
    fn reconhece_os_campos_e_ignora_base_de_calculo() {
        assert_eq!(campo_do_texto("Total de proventos"), Some(Campo::Proventos));
        assert_eq!(campo_do_texto("INSS"), Some(Campo::InssEmpregado));
        assert_eq!(campo_do_texto("INSS Patronal (CPP)"), Some(Campo::InssEmpresa));
        assert_eq!(campo_do_texto("Base FGTS"), None);
        assert_eq!(campo_do_texto("Base de cálculo INSS"), None);
        assert_eq!(campo_do_texto("Provisão 13º salário"), Some(Campo::Provisao13));
        assert_eq!(campo_do_texto("Provisão de Férias + 1/3"), Some(Campo::ProvisaoFerias));
        assert_eq!(campo_do_texto("Valor líquido"), Some(Campo::Liquido));
        assert_eq!(campo_do_texto("IR retido na fonte"), Some(Campo::Irrf));
        assert_eq!(campo_do_texto("Salário base"), None);
        let m = sugerir(&por_funcionario()).unwrap();
        assert_eq!((m.formato.as_str(), m.cabecalho), ("colunas", 1));
        assert_eq!(m.colunas[&Campo::Proventos], 2);
        assert_eq!(m.colunas[&Campo::Fgts], 8);
        assert_eq!(m.colunas[&Campo::InssEmpresa], 9);
        assert_eq!(competencia_no_arquivo(&por_funcionario()).as_deref(), Some("2026-11"));
    }

    #[test]
    fn soma_confere_com_o_total_e_gera_os_titulos_com_as_contas() {
        let a = por_funcionario();
        let l = aplicar(&a, &sugerir(&a).unwrap()).unwrap();
        assert_eq!(l.funcionarios.len(), 2);
        assert_eq!(l.funcionarios[0].valores[&Campo::InssEmpregado], 31_500, "desconto com sinal de menos vale sem sinal");
        let (conf, t) = conferir(&l);
        assert!(conf.iter().all(|c| c.ok), "{conf:?}");
        let t = t.unwrap();
        assert_eq!((t.proventos, t.inss_empregado, t.irrf, t.outros_descontos, t.liquido), (550_000, 47_500, 4_520, 30_000, 467_980));
        assert_eq!(t.folha_fator_r, 550_000 + 110_000 + 44_000);
        let ts = titulos("2026-11", &t).unwrap();
        assert_eq!(ts.iter().map(|x| x.chave.as_str()).collect::<Vec<_>>(), ["liquido", "inss_retido", "irrf_retido", "outros_descontos", "inss_empresa", "fgts"]);
        // o salário bruto inteiro vira despesa de salário, repartida por quem recebe
        assert_eq!(ts.iter().filter(|x| x.categoria == CAT_SALARIOS).map(|x| x.centavos).sum::<i64>(), t.proventos);
        assert_eq!(ts[0].vencimento.as_deref(), Some("2026-12-05"), "5º dia útil contando sábado: 1, 2, 3, 4 e 5/12 (sábado)");
        assert_eq!(ts[1].vencimento.as_deref(), Some("2026-12-18"), "dia 20/12/2026 é domingo: antecipa");
        assert_eq!(ts[0].data_competencia, "2026-11-30");
        assert_eq!((ts[4].debito.as_str(), ts[4].credito.as_str()), ("4.2 Despesas operacionais › INSS patronal sobre a folha", CREDITO));
        assert!(ts.iter().all(|x| x.vencimento.is_some()), "sem provisão no arquivo, sem título de provisão");
    }

    #[test]
    fn total_que_nao_bate_e_liquido_errado_travam() {
        let mut a = por_funcionario();
        a.abas[0].linhas[5][2] = "5.600,00".into();
        let l = aplicar(&a, &sugerir(&a).unwrap()).unwrap();
        let (conf, t) = conferir(&l);
        assert!(t.is_none());
        assert!(conf.iter().any(|c| !c.ok && c.texto.contains("≠ total do arquivo R$ 5.600,00")), "{conf:?}");
        let mut a = por_funcionario();
        a.abas[0].linhas[3][6] = "1.800,00".into();
        a.abas[0].linhas.pop();
        let (conf, t) = conferir(&aplicar(&a, &sugerir(&a).unwrap()).unwrap());
        assert!(t.is_none());
        assert!(conf.iter().any(|c| c.texto.starts_with("Bruno Fictício: proventos")), "{conf:?}");
    }

    #[test]
    fn so_totais_em_rotulos_com_provisoes() {
        let a = arq(&[
            &["Resumo mensal", ""],
            &["Total de proventos", "10.000,00"],
            &["INSS segurados", "900,00"],
            &["IRRF", "300,00"],
            &["Líquido da folha", "8.800,00"],
            &["FGTS", "800,00"],
            &["Provisão de férias", "1.111,11"],
            &["Provisão 13º salário", "833,33"],
        ]);
        let m = sugerir(&a).unwrap();
        assert_eq!(m.formato, "rotulos");
        let (conf, t) = conferir(&aplicar(&a, &m).unwrap());
        let t = t.unwrap_or_else(|| panic!("{conf:?}"));
        assert_eq!((t.outros_descontos, t.liquido, t.provisao_ferias, t.provisao_13), (0, 880_000, Some(111_111), Some(83_333)));
        let ts = titulos("2026-11", &t).unwrap();
        assert_eq!(ts.iter().map(|x| x.chave.as_str()).collect::<Vec<_>>(), ["liquido", "inss_retido", "irrf_retido", "fgts", "provisao_ferias", "provisao_13"]);
        assert_eq!(ts[4].vencimento, None);
        assert_eq!(t.folha_fator_r, 1_080_000, "provisão fora do fator R");
    }

    #[test]
    fn sem_proventos_nao_lanca_e_linha_ilegivel_sai_com_motivo() {
        let a = arq(&[&["Nome", "Líquido", "FGTS"], &["Ana", "1.000,00", "80,00"], &["Bruno", "abc", "80,00"]]);
        let l = aplicar(&a, &sugerir(&a).unwrap()).unwrap();
        assert_eq!(l.descartes, [("Aba Planilha · linha 3".to_string(), "valor ilegível em Líquido a pagar: \"abc\"".to_string())]);
        let (conf, t) = conferir(&l);
        assert!(t.is_none() && conf.iter().any(|c| c.texto.starts_with("Falta a coluna de proventos")));
    }

    #[test]
    fn quinto_dia_util_pula_domingo_e_feriado() {
        // dezembro/2026 → janeiro/2027: 1/1 é feriado, 3/1 é domingo
        assert_eq!(vencimento_salario("2026-12").unwrap().to_string(), "2027-01-07");
    }
}
