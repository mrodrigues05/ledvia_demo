//! Diagnóstico do cliente: a página que o escritório leva ao cliente, com a decisão da
//! próxima janela do Simples (IBS/CBS no DAS ou por fora) e as oportunidades em R$.
//! Junta o que o motor já calculou (`motor::reforma`, `motor::oportunidades`); daqui
//! saem os destaques, os textos para o cliente e a versão para copiar, prontos. O
//! navegador só mostra e imprime.
//!
//! Regras:
//! - oportunidade descartada pelo escritório não entra; aberta e levada ao cliente entram;
//! - valores de unidades diferentes (por ano, no semestre) nunca são somados num número só;
//! - os avisos ao escritório (o que conferir antes de entregar) não vão para o cliente.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;

use crate::AppEstado;
use crate::acesso::{self, Usuario};
use crate::api::ErroApi;
use dados::oportunidades::{self as op, OportunidadeCliente, Totais};
use dados::reforma::{Janela, LinhaDecisao, Parametros};
use dados::simples::{brl, pct};
use motor::oportunidades::{Barra, Comparacao, Oportunidade};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Destaque {
    pub rotulo: String,
    pub valor_centavos: i64,
    pub legenda: String,
}

/// A decisão da janela do Simples, escrita para o cliente.
#[derive(Debug, Clone, Serialize)]
pub struct ReformaCliente {
    pub janela: Janela,
    pub titulo: String,
    /// optar_por_fora | avaliar_com_clientes | ficar_no_das | confirmar_vendas
    pub indicacao: String,
    pub recomendacao: String,
    pub valor_centavos: i64,
    pub legenda: String,
    pub texto: String,
    pub proximo_passo: String,
    pub vendas_a_empresas: String,
    pub comparacao: Option<Comparacao>,
    pub passos: Vec<String>,
    pub premissas: Vec<String>,
}

/// O número da capa: o que o diagnóstico encontrou, numa frase.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Manchete {
    pub rotulo: String,
    pub valor_centavos: Option<i64>,
    /// Vai logo depois do valor ("de economia no semestre"); vazio se não precisar.
    pub legenda: String,
    pub texto: String,
}

/// Um ponto do diagnóstico (a decisão da janela ou uma oportunidade), já na ordem do
/// plano de ação: o que é urgente primeiro, depois o maior valor.
#[derive(Debug, Clone, Serialize)]
pub struct Ponto {
    pub numero: usize,
    /// reforma | economia_anual | economia_potencial | gasto_pontual | imposto_a_recuperar | caixa_a_recuperar | risco
    pub natureza: String,
    pub rotulo_natureza: String,
    pub titulo: String,
    pub valor_centavos: i64,
    pub legenda: String,
    pub resumo: String,
    /// Só na decisão da janela.
    pub recomendacao: Option<String>,
    pub detalhe: Option<String>,
    /// O passo em poucas palavras, para o plano de ação.
    pub acao: String,
    pub proximo_passo: String,
    pub quando: String,
    pub comparacao: Option<Comparacao>,
    pub passos: Vec<String>,
    pub premissas: Vec<String>,
    /// A oportunidade de origem (para marcar como levada ao cliente); a decisão da janela não tem.
    pub chave: Option<String>,
    pub competencia: Option<String>,
    pub em_aberto: bool,
    #[serde(skip)]
    urgencia: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnostico {
    pub escritorio: String,
    pub preparado_por: String,
    pub contato: Option<String>,
    pub cliente_id: i64,
    pub cliente: String,
    pub cnpj: Option<String>,
    /// AAAA-MM-DD (data local do servidor)
    pub gerado_em: String,
    /// Último mês fechado: a base das contas.
    pub competencia: String,
    pub manchete: Manchete,
    pub destaques: Vec<Destaque>,
    /// A janela do Simples, quando a decisão entrou.
    pub janela: Option<Janela>,
    pub pontos: Vec<Ponto>,
    /// Cliente do Simples sem dados para simular a janela: por quê.
    pub reforma_motivo: Option<String>,
    pub totais: Totais,
    pub descartadas: usize,
    /// Para o escritório, antes de entregar; não aparecem para o cliente.
    pub avisos: Vec<String>,
    /// O diagnóstico inteiro em texto simples, para e-mail ou mensagem.
    pub texto: String,
}

/// O que o diagnóstico precisa, já lido da base.
pub struct Entrada {
    pub escritorio: String,
    pub preparado_por: String,
    pub contato: Option<String>,
    pub cliente_id: i64,
    pub cliente: String,
    pub cnpj: Option<String>,
    pub hoje: chrono::NaiveDate,
    pub competencia: String,
    /// Só para clientes do Simples: a janela, os parâmetros e a linha do cliente.
    pub reforma: Option<(Janela, Parametros, LinhaDecisao)>,
    pub itens: Vec<OportunidadeCliente>,
}

const MESES: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];

/// "2027-03-01" ou "2027-03" → "março de 2027".
pub fn mes_extenso(d: &str) -> String {
    let mut p = d.split('-');
    match (p.next().and_then(|a| a.parse::<i32>().ok()), p.next().and_then(|m| m.parse::<usize>().ok())) {
        (Some(a), Some(m)) if (1..=12).contains(&m) => format!("{} de {a}", MESES[m - 1]),
        _ => d.to_string(),
    }
}

/// "2027-03-01" → "01/03/2027".
pub fn data_br(d: &str) -> String {
    match d.split('-').collect::<Vec<_>>().as_slice() {
        [a, m, dia] => format!("{dia}/{m}/{a}"),
        _ => d.to_string(),
    }
}

pub use motor::util::formatar_documento as documento;

fn centavos(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

/// Só a primeira letra em minúscula: "Recolher o IBS" → "recolher o IBS".
fn minuscula(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|p| p.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A decisão da janela em palavras para o cliente: a recomendação, o valor em destaque,
/// o texto, o próximo passo, o gráfico (custo no DAS e por fora) e a conta do motor.
pub fn reforma_cliente(janela: &Janela, parametros: &Parametros, linha: &LinhaDecisao) -> Option<ReformaCliente> {
    let d = linha.decisao.as_ref()?;
    let (abre, fecha) = (data_br(&janela.abre), data_br(&janela.fecha));
    let economia = d.economia_semestre;
    // com comprador a confirmar, o crédito é uma faixa: promete-se só o mínimo
    let faixa = d.b2b_minima < d.b2b_maxima;
    let (credito, credito_max) = if faixa { (d.credito_minimo_semestre, d.credito_maximo_semestre) } else { (d.credito_extra_semestre, d.credito_extra_semestre) };
    let (valor, legenda) = if d.indicacao == "avaliar_com_clientes" {
        (credito, if faixa { "de crédito, no mínimo, aos clientes empresa no semestre" } else { "de crédito aos clientes empresa no semestre" })
    } else if d.indicacao == "ficar_no_das" {
        // o que a recomendação evita: optar custaria isso a mais
        (economia.abs(), "evitados no semestre, ficando no DAS")
    } else if economia >= 0.0 {
        (economia, "de economia no semestre")
    } else {
        (-economia, "a mais no semestre, se optar")
    };
    let (recomendacao, texto, proximo) = match d.indicacao.as_str() {
        "optar_por_fora" => (
            "Recolher o IBS e a CBS por fora do DAS".to_string(),
            format!(
                "Por fora, a empresa paga {} a menos no semestre ({}) e os clientes que são empresas ganham {} de crédito, o que torna a sua venda mais atraente para eles.",
                brl(economia),
                janela.descricao,
                if faixa { format!("de {} a {}", brl(credito), brl(credito_max)) } else { brl(credito) }
            ),
            format!("Autorizar o escritório a fazer a opção no Portal do Simples Nacional entre {abre} e {fecha}."),
        ),
        "avaliar_com_clientes" => (
            "Conversar com os clientes empresa antes de decidir".to_string(),
            format!(
                "Por fora, a empresa paga {} a mais no semestre ({}), mas os clientes que são empresas ganham {}{} de crédito. Se eles aceitarem dividir parte desse ganho no preço, optar pode compensar.",
                brl(-economia),
                janela.descricao,
                if faixa { "pelo menos " } else { "" },
                brl(credito)
            ),
            format!("Conversar com os principais clientes empresa e decidir com o escritório até {fecha}."),
        ),
        "ficar_no_das" => (
            "Continuar recolhendo tudo no DAS".to_string(),
            format!(
                "Por fora, a empresa pagaria {} a mais no semestre ({}), e o crédito a mais dos clientes empresa ({}{}) não compensa.",
                brl(-economia),
                janela.descricao,
                if faixa { "no máximo " } else { "" },
                brl(credito_max)
            ),
            "Nada a fazer nesta janela; o escritório refaz a conta antes da próxima.".to_string(),
        ),
        _ => (
            "Confirmar quais compradores estão no Simples".to_string(),
            format!(
                "Por fora, a empresa paga {} a mais no semestre ({}). O ganho seria o crédito dos compradores, e quem está no Simples não aproveita o crédito cheio: entre {} e {} das vendas foram para empresas que aproveitam, e a recomendação muda dentro dessa faixa.",
                brl(-economia),
                janela.descricao,
                pct(d.b2b_minima, 0),
                pct(d.b2b_maxima, 0)
            ),
            format!("Informar ao escritório, antes de {fecha}, quais dos principais compradores estão no Simples."),
        ),
    };
    let vendas_a_empresas = if d.b2b_minima == d.b2b_maxima {
        format!("Vendas a empresas que aproveitam o crédito: {} (nenhum comprador a confirmar).", pct(d.b2b_estimada, 1))
    } else {
        format!(
            "Vendas a empresas que aproveitam o crédito: entre {} e {}, conforme o regime dos compradores a confirmar.",
            pct(d.b2b_minima, 1),
            pct(d.b2b_maxima, 1)
        )
    };
    // custo da empresa no semestre, nas duas opções; a mais barata em destaque
    let comparacao = (d.custo_das_ano > 0.0 && d.custo_por_fora_ano > 0.0).then(|| {
        let (das, fora) = ((d.custo_das_ano / 2.0 * 100.0).round() / 100.0, (d.custo_por_fora_ano / 2.0 * 100.0).round() / 100.0);
        Comparacao {
            unidade: "brl".into(),
            sufixo: "no semestre".into(),
            barras: vec![Barra::nova("Tudo no DAS", das, das <= fora), Barra::nova("IBS e CBS por fora", fora, fora < das)],
            referencia: None,
        }
    });
    let premissas = vec![
        format!(
            "CBS de {} e IBS de {} em {}, conforme a LC 214/2025.",
            pct(parametros.cbs, 2),
            pct(parametros.ibs, 2),
            parametros.ano
        ),
        format!(
            "Base: o último mês fechado ({}); receita e compras dos próximos 12 meses iguais às dos últimos 12; o semestre é metade do ano.",
            mes_extenso(&linha.competencia)
        ),
        dados::reforma::PREMISSA_COMPRADORES.into(),
        "Se a empresa já optou na janela anterior, o escritório confere no Portal do Simples se a opção continua valendo.".into(),
    ];
    Some(ReformaCliente {
        janela: janela.clone(),
        titulo: format!("IBS e CBS no DAS ou por fora: a decisão de {}", mes_extenso(&janela.abre)),
        indicacao: d.indicacao.clone(),
        recomendacao,
        valor_centavos: centavos(valor),
        legenda: legenda.into(),
        texto,
        proximo_passo: proximo,
        vendas_a_empresas,
        comparacao,
        passos: d.passos.clone(),
        premissas,
    })
}

/// Os números do topo, um por unidade: economia por ano, imposto e caixa a recuperar, a decisão da janela
/// (no semestre), gastos a conferir e risco. Zero não aparece.
pub fn destaques(t: &Totais, reforma: Option<&ReformaCliente>) -> Vec<Destaque> {
    let mut out = Vec::new();
    let mut por = |rotulo: String, v: i64, legenda: &str| {
        if v > 0 {
            out.push(Destaque { rotulo, valor_centavos: v, legenda: legenda.into() });
        }
    };
    let economia = t.economia_anual_centavos + t.economia_potencial_centavos;
    por("Economia por ano".into(), economia, &format!("impostos e despesas acima do padrão{}", ressalva_irpf(t)));
    por("Imposto a recuperar".into(), t.imposto_centavos, "DAS possivelmente pago a mais");
    por("Caixa a recuperar".into(), t.caixa_centavos, "títulos vencidos a receber");
    if let Some(r) = reforma {
        por(format!("Decisão de {}", mes_extenso(&r.janela.abre)), r.valor_centavos, &r.legenda);
    }
    por("Gastos a conferir".into(), t.pontual_centavos, "meses fora do padrão");
    por("Risco a evitar".into(), t.risco_centavos, "se nada for feito");
    out
}

/// O que a soma da economia ainda não desconta: ", R$ X antes do imposto de renda do sócio".
fn ressalva_irpf(t: &Totais) -> String {
    match t.antes_do_irpf_centavos {
        0 => String::new(),
        v if v == t.economia_anual_centavos + t.economia_potencial_centavos => format!(", {}", op::ANTES_DO_IRPF),
        v => format!(", {} {}", reais(v), op::ANTES_DO_IRPF),
    }
}

fn legenda_natureza(natureza: &str) -> &'static str {
    match natureza {
        "economia_anual" => "por ano",
        "economia_potencial" => "por ano, se voltar ao padrão",
        "gasto_pontual" => "fora do padrão no mês",
        "imposto_a_recuperar" => "a confirmar na declaração",
        "caixa_a_recuperar" => "vencido a receber",
        _ => "por ano, se acontecer",
    }
}

fn rotulo_natureza(natureza: &str) -> &'static str {
    match natureza {
        "reforma" => "Decisão do Simples",
        "economia_anual" => "Economia",
        "economia_potencial" => "Economia possível",
        "gasto_pontual" => "A conferir",
        "imposto_a_recuperar" => "Imposto a recuperar",
        "caixa_a_recuperar" => "Caixa a recuperar",
        _ => "Risco",
    }
}

fn reais(c: i64) -> String {
    brl(c as f64 / 100.0)
}

fn ponto_reforma(r: &ReformaCliente) -> Ponto {
    let (abre, fecha) = (data_br(&r.janela.abre), data_br(&r.janela.fecha));
    Ponto {
        numero: 0,
        natureza: "reforma".into(),
        rotulo_natureza: rotulo_natureza("reforma").into(),
        titulo: r.titulo.clone(),
        valor_centavos: r.valor_centavos,
        legenda: r.legenda.clone(),
        resumo: r.texto.clone(),
        recomendacao: Some(r.recomendacao.clone()),
        detalhe: Some(r.vendas_a_empresas.clone()),
        acao: r.recomendacao.clone(),
        proximo_passo: r.proximo_passo.clone(),
        quando: if r.janela.situacao == "aberta" { format!("Até {fecha}") } else { format!("De {abre} a {fecha}") },
        comparacao: r.comparacao.clone(),
        passos: r.passos.clone(),
        premissas: r.premissas.clone(),
        chave: None,
        competencia: None,
        em_aberto: false,
        // ficar no DAS não pede nada: vai para o fim do plano
        urgencia: if r.indicacao == "ficar_no_das" { 5 } else { 1 },
    }
}

/// O passo de cada oportunidade na voz do escritório para o cliente: em poucas palavras
/// (plano de ação), por extenso, quando, e a urgência (0 = agora).
fn passo_oportunidade(op: &Oportunidade) -> (String, String, &'static str, u8) {
    let mut partes = op.chave.split(':');
    let _ = partes.next();
    let categoria = partes.next().unwrap_or("a despesa").to_lowercase();
    let mes = partes.next().map(mes_extenso).unwrap_or_default();
    match (op.tipo.as_str(), op.natureza.as_str()) {
        ("recebiveis_vencidos", _) => (
            "Cobrar os títulos vencidos".into(),
            "Cobrar os títulos vencidos, começando pelos maiores devedores; o escritório prepara a lista.".into(),
            "Agora",
            0,
        ),
        ("das_a_mais", _) => (
            "Conferir o DAS declarado".into(),
            "O escritório confere as declarações do Simples e, se as receitas não foram separadas, retifica os meses e pede a devolução.".into(),
            "Neste mês",
            1,
        ),
        ("falta_de_caixa", _) => (
            "Planejar o caixa das próximas semanas".into(),
            "Planejar com o escritório as próximas semanas: cobrar atrasados, negociar prazos com fornecedores ou buscar capital de giro antes da semana crítica.".into(),
            "Agora",
            0,
        ),
        ("fator_r", "risco") => (
            "Manter o fator R acima de 28%".into(),
            "Falar com o escritório antes de reduzir pró-labore ou folha: abaixo de 28%, o DAS sobe.".into(),
            "Antes de mudar a folha",
            4,
        ),
        ("fator_r", _) => (
            "Rever o pró-labore".into(),
            "Rever o pró-labore com o escritório, considerando o IRPF de cada sócio, e ajustar a folha.".into(),
            "A partir do próximo mês",
            2,
        ),
        ("despesa_acima", _) => (
            format!("Revisar {categoria}"),
            format!("Revisar {categoria} com o escritório: se é preço, volume ou lançamento na categoria errada, e renegociar se for preço."),
            "Neste mês",
            2,
        ),
        ("despesa_pico", _) => (
            format!("Conferir {categoria} de {mes}"),
            format!("Conferir o gasto de {categoria} em {mes}: pontual, antecipação, erro de lançamento ou cobrança indevida."),
            "Neste mês",
            3,
        ),
        _ => (op.titulo.clone(), op.acao.clone(), "Neste mês", 3),
    }
}

fn ponto_oportunidade(o: &OportunidadeCliente) -> Ponto {
    let op = &o.oportunidade;
    let (acao, proximo, quando, urgencia) = passo_oportunidade(op);
    Ponto {
        numero: 0,
        natureza: op.natureza.clone(),
        rotulo_natureza: rotulo_natureza(&op.natureza).into(),
        titulo: op.titulo.clone(),
        valor_centavos: op.valor_centavos,
        // a falta de caixa é das próximas semanas, não um valor por ano
        legenda: match &op.ressalva {
            _ if op.tipo == "falta_de_caixa" => "a faltar no caixa nas próximas semanas".into(),
            Some(r) => format!("{}, {r}", legenda_natureza(&op.natureza)),
            None => legenda_natureza(&op.natureza).into(),
        },
        resumo: op.resumo.clone(),
        recomendacao: None,
        detalhe: None,
        acao,
        proximo_passo: proximo,
        quando: quando.into(),
        comparacao: op.comparacao.clone(),
        passos: op.passos.clone(),
        premissas: op.premissas.clone(),
        chave: Some(op.chave.clone()),
        competencia: Some(o.competencia.clone()),
        em_aberto: o.decisao.is_none(),
        urgencia,
    }
}

/// "a", "a e b", "a, b e c".
fn enumerar(p: &[String]) -> String {
    match p {
        [] => String::new(),
        [um] => um.clone(),
        [inicio @ .., ultimo] => format!("{} e {ultimo}", inicio.join(", ")),
    }
}

/// A capa: quanto foi encontrado (economia por ano + imposto e caixa a recuperar); sem isso, a decisão da
/// janela; sem nada, diz que não há ponto de atenção.
pub fn manchete(t: &Totais, reforma: Option<&ReformaCliente>, pontos: usize, competencia: &str) -> Manchete {
    let economia = t.economia_anual_centavos + t.economia_potencial_centavos;
    if t.encontrado_centavos > 0 {
        let mut partes: Vec<String> = [(economia, "de economia por ano"), (t.imposto_centavos, "de imposto a recuperar"), (t.caixa_centavos, "de caixa a recuperar")]
            .iter()
            .filter(|(v, _)| *v > 0)
            .map(|(v, l)| format!("{} {l}", reais(*v)))
            .collect();
        match t.antes_do_irpf_centavos {
            0 => {}
            v if v == economia => partes[0].push_str(&format!(" ({})", op::ANTES_DO_IRPF)),
            v => partes[0].push_str(&format!(" ({} {})", reais(v), op::ANTES_DO_IRPF)),
        }
        return Manchete { rotulo: "Encontramos".into(), valor_centavos: Some(t.encontrado_centavos), legenda: String::new(), texto: format!("{}.", enumerar(&partes)) };
    }
    if let Some(r) = reforma {
        return Manchete {
            rotulo: format!("Decisão do Simples de {}", mes_extenso(&r.janela.abre)),
            valor_centavos: Some(r.valor_centavos),
            legenda: r.legenda.clone(),
            texto: format!("Recomendação: {}.", minuscula(&r.recomendacao)),
        };
    }
    if pontos > 0 {
        let n = if pontos == 1 { "1 ponto".to_string() } else { format!("{pontos} pontos") };
        return Manchete { rotulo: "Pontos de atenção".into(), valor_centavos: None, legenda: String::new(), texto: format!("{n} para conferir com o escritório.") };
    }
    Manchete {
        rotulo: "Nenhum ponto de atenção".into(),
        valor_centavos: None,
        legenda: String::new(),
        texto: format!("Com os dados até {}, a conta não encontrou economia, caixa a recuperar nem risco.", mes_extenso(competencia)),
    }
}

/// Monta o diagnóstico a partir do que já foi lido: sem banco, para testar.
pub fn montar(e: Entrada) -> Diagnostico {
    let descartada = |o: &OportunidadeCliente| o.decisao.as_ref().is_some_and(|d| d.decisao == "descartada");
    let descartadas = e.itens.iter().filter(|o| descartada(o)).count();
    let totais = op::totais(&e.itens);
    let (reforma, reforma_motivo) = match &e.reforma {
        Some((janela, parametros, linha)) => match reforma_cliente(janela, parametros, linha) {
            Some(r) => (Some(r), None),
            None => (None, Some(linha.motivo.clone().unwrap_or_else(|| "sem dados para simular".into()))),
        },
        None => (None, None),
    };
    let mut pontos: Vec<Ponto> = reforma.iter().map(ponto_reforma).chain(e.itens.iter().filter(|o| !descartada(o)).map(ponto_oportunidade)).collect();
    pontos.sort_by(|a, b| a.urgencia.cmp(&b.urgencia).then(b.valor_centavos.cmp(&a.valor_centavos)).then(a.titulo.cmp(&b.titulo)));
    for (i, p) in pontos.iter_mut().enumerate() {
        p.numero = i + 1;
    }
    let destaques = destaques(&totais, reforma.as_ref());
    let manchete = manchete(&totais, reforma.as_ref(), pontos.len(), &e.competencia);
    let mut avisos = Vec::new();
    if reforma.is_some() {
        avisos.push("Confira no Portal do Simples as datas da janela e, com um especialista, as alíquotas do IBS e da CBS antes de entregar.".into());
    }
    if totais.imposto_centavos > 0 {
        avisos.push("O DAS possivelmente pago a mais sai das notas e do DAS lançado: confira o PGDAS-D de cada mês antes de entregar.".into());
    }
    if let Some(m) = &reforma_motivo {
        avisos.push(format!("A decisão da janela do Simples ficou de fora: {m}."));
    }
    if totais.abertas > 0 {
        avisos.push(format!(
            "{} ainda sem decisão {}: descarte em Oportunidades o que não quiser levar.",
            if totais.abertas == 1 { "1 oportunidade".to_string() } else { format!("{} oportunidades", totais.abertas) },
            if totais.abertas == 1 { "entra" } else { "entram" }
        ));
    }
    if descartadas > 0 {
        avisos.push(format!("{descartadas} descartada{} pelo escritório não aparece{}.", if descartadas == 1 { "" } else { "s" }, if descartadas == 1 { "" } else { "m" }));
    }
    if pontos.is_empty() {
        avisos.push(format!("Nada encontrado para este cliente com os dados até {}.", mes_extenso(&e.competencia)));
    }
    let mut d = Diagnostico {
        escritorio: e.escritorio,
        preparado_por: e.preparado_por,
        contato: e.contato,
        cliente_id: e.cliente_id,
        cliente: e.cliente,
        cnpj: e.cnpj.as_deref().map(documento),
        gerado_em: e.hoje.to_string(),
        competencia: e.competencia,
        manchete,
        destaques,
        janela: reforma.map(|r| r.janela),
        pontos,
        reforma_motivo,
        totais,
        descartadas,
        avisos,
        texto: String::new(),
    };
    d.texto = texto(&d);
    d
}

/// O diagnóstico em texto simples, na ordem da página: capa, plano de ação e cada ponto com a conta.
pub fn texto(d: &Diagnostico) -> String {
    let mut s = format!("Diagnóstico de {}", d.cliente);
    if let Some(c) = &d.cnpj {
        s.push_str(&format!(" (CNPJ {c})"));
    }
    s.push_str(&format!(
        "\nPreparado por {}, {}, em {}. Base: dados até {}.\n\n",
        d.preparado_por,
        d.escritorio,
        data_br(&d.gerado_em),
        mes_extenso(&d.competencia)
    ));
    let m = &d.manchete;
    match m.valor_centavos {
        Some(v) if m.legenda.is_empty() => s.push_str(&format!("{} {}: {}\n", m.rotulo, reais(v), m.texto)),
        Some(v) => s.push_str(&format!("{}: {} {}. {}\n", m.rotulo, reais(v), m.legenda, m.texto)),
        None => s.push_str(&format!("{}. {}\n", m.rotulo, m.texto)),
    }
    if !d.pontos.is_empty() {
        s.push_str("\nPlano de ação\n");
        for p in &d.pontos {
            s.push_str(&format!("{}. {} ({}): {} {}\n", p.numero, p.acao, minuscula(&p.quando), reais(p.valor_centavos), p.legenda));
        }
        s.push_str("\nEm detalhe\n");
    }
    for p in &d.pontos {
        s.push_str(&format!("\n{}. {}\nValor: {} {}.\n", p.numero, p.titulo, reais(p.valor_centavos), p.legenda));
        if let Some(r) = &p.recomendacao {
            s.push_str(&format!("Recomendação: {r}.\n"));
        }
        s.push_str(&format!("{}\n", p.resumo));
        if let Some(x) = &p.detalhe {
            s.push_str(&format!("{x}\n"));
        }
        s.push_str(&format!("Próximo passo ({}): {}\n", minuscula(&p.quando), p.proximo_passo));
        s.push_str("A conta:\n");
        for x in &p.passos {
            s.push_str(&format!("  - {x}\n"));
        }
        if !p.premissas.is_empty() {
            s.push_str("Premissas:\n");
            for x in &p.premissas {
                s.push_str(&format!("  - {x}\n"));
            }
        }
    }
    s.push_str(&format!(
        "\nCada valor foi calculado em código a partir dos dados da empresa, com a conta ao lado. É uma estimativa para decidir com o escritório, não uma garantia de resultado. Fale com {}, {}{}.\n",
        d.preparado_por,
        d.escritorio,
        d.contato.as_deref().map(|c| format!(": {c}")).unwrap_or_default()
    ));
    s
}

async fn carregar(e: &AppEstado, u: &Usuario, id: i64) -> Result<Diagnostico, ErroApi> {
    if !acesso::clientes_visiveis(&e.pool, u).await?.contains(&id) {
        return Err(ErroApi::nao_encontrado(format!("cliente {id} não encontrado")));
    }
    let (nome, cnpj, regime): (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT nome, cnpj, regime_tributario FROM clientes WHERE id = ?").bind(id).fetch_one(&e.pool).await?;
    let hoje = chrono::Local::now().date_naive();
    let competencia = dados::metricas::competencia_padrao(&e.pool, id).await?;
    let itens = op::do_cliente(&e.pool, id, None).await?;
    let reforma = if regime.as_deref() == Some("simples_nacional") {
        let d = dados::reforma::decisao_carteira(&e.pool, &[id], hoje).await?;
        d.itens.into_iter().next().map(|l| (d.janela, d.parametros, l))
    } else {
        None
    };
    Ok(montar(Entrada {
        escritorio: u.escritorio.clone(),
        preparado_por: u.nome.clone(),
        contato: Some(u.email.clone()),
        cliente_id: id,
        cliente: nome,
        cnpj,
        hoje,
        competencia,
        reforma,
        itens,
    }))
}

/// GET /api/clientes/{id}/diagnostico — o diagnóstico de um cliente, pronto para levar.
pub async fn rota_cliente(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<Json<Diagnostico>, ErroApi> {
    Ok(Json(carregar(&e, &u, id).await?))
}

/// Uma linha da carteira: o que o diagnóstico de cada cliente traria.
#[derive(Debug, Clone, Serialize)]
pub struct LinhaCarteira {
    pub cliente_id: i64,
    pub cliente: String,
    pub destaques: Vec<Destaque>,
    pub reforma_indicacao: Option<String>,
    pub oportunidades: usize,
    pub encontrado_centavos: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Carteira {
    pub janela: Janela,
    pub itens: Vec<LinhaCarteira>,
}

/// As linhas da carteira, maior valor encontrado primeiro; depois, quem tem a decisão da janela.
pub fn linhas_carteira(clientes: &[(i64, String)], itens: &[OportunidadeCliente], decisao: &dados::reforma::DecisaoCarteira) -> Vec<LinhaCarteira> {
    let mut out: Vec<LinhaCarteira> = clientes
        .iter()
        .map(|(id, nome)| {
            let deles: Vec<OportunidadeCliente> = itens.iter().filter(|o| o.cliente_id == *id).cloned().collect();
            let t = op::totais(&deles);
            let linha = decisao.itens.iter().find(|l| l.cliente_id == *id);
            let reforma = linha.and_then(|l| reforma_cliente(&decisao.janela, &decisao.parametros, l));
            LinhaCarteira {
                cliente_id: *id,
                cliente: nome.clone(),
                destaques: destaques(&t, reforma.as_ref()),
                reforma_indicacao: reforma.map(|r| r.indicacao),
                oportunidades: t.abertas + t.aceitas,
                encontrado_centavos: t.encontrado_centavos,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.encontrado_centavos
            .cmp(&a.encontrado_centavos)
            .then(b.reforma_indicacao.is_some().cmp(&a.reforma_indicacao.is_some()))
            .then(a.cliente.cmp(&b.cliente))
    });
    out
}

/// GET /api/diagnosticos — a carteira: o que cada diagnóstico traria, para escolher o cliente.
pub async fn rota_carteira(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Carteira>, ErroApi> {
    use futures::{StreamExt, TryStreamExt};
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    let clientes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE id IN (SELECT value FROM json_each(?)) ORDER BY nome")
        .bind(serde_json::to_string(&ids).unwrap_or_default())
        .fetch_all(&e.pool)
        .await?;
    let por_cliente: Vec<Vec<_>> = futures::stream::iter(ids.clone().into_iter().map(|id| op::do_cliente(&e.pool, id, None))).buffered(4).try_collect().await?;
    let itens: Vec<OportunidadeCliente> = por_cliente.into_iter().flatten().collect();
    let decisao = dados::reforma::decisao_carteira(&e.pool, &ids, chrono::Local::now().date_naive()).await?;
    let itens = linhas_carteira(&clientes, &itens, &decisao);
    Ok(Json(Carteira { janela: decisao.janela, itens }))
}

#[cfg(test)]
mod testes {
    use super::*;
    use dados::reforma::Decisao;

    fn janela() -> Janela {
        Janela {
            abre: "2027-03-01".into(),
            fecha: "2027-03-31".into(),
            efeito_de: "2027-07-01".into(),
            efeito_ate: "2027-12-31".into(),
            descricao: "julho a dezembro de 2027".into(),
            situacao: "antes".into(),
            dias: 66,
        }
    }

    fn linha(indicacao: &str, economia: f64, credito: f64) -> LinhaDecisao {
        LinhaDecisao {
            cliente_id: 1,
            cliente: "Distribuidora Exemplo Ltda".into(),
            competencia: "2026-11".into(),
            anexo: Some("I".into()),
            rbt12: Some(2_400_000.0),
            vendas: None,
            decisao: Some(Decisao {
                indicacao: indicacao.into(),
                economia_semestre: economia,
                credito_extra_semestre: credito,
                b2b_minima: 0.6,
                b2b_estimada: 0.7,
                b2b_maxima: 0.8,
                resumo: String::new(),
                passos: vec!["passo 1".into(), "passo 2".into()],
                custo_das_ano: 120_000.0,
                custo_por_fora_ano: 120_000.0 - economia * 2.0,
                credito_minimo_semestre: credito * 0.75,
                credito_maximo_semestre: credito * 1.25,
            }),
            motivo: None,
        }
    }

    fn oportunidade(chave: &str, natureza: &str, valor_centavos: i64, decisao: Option<&str>) -> OportunidadeCliente {
        OportunidadeCliente {
            cliente_id: 1,
            cliente: "Distribuidora Exemplo Ltda".into(),
            competencia: "2026-11".into(),
            oportunidade: Oportunidade {
                tipo: chave.split(':').next().unwrap_or_default().into(),
                chave: chave.into(),
                titulo: format!("Título {chave}"),
                natureza: natureza.into(),
                valor_centavos,
                ressalva: None,
                resumo: format!("Resumo {chave}."),
                passos: vec![format!("conta {chave}")],
                premissas: vec![],
                acao: "interno".into(),
                mensagem_cliente: "Olá!".into(),
                comparacao: None,
            },
            decisao: decisao.map(|d| op::Decisao {
                decisao: d.into(),
                competencia: "2026-11".into(),
                valor_centavos,
                decidida_por: Some("Sofia".into()),
                decidida_em: "2026-12-20".into(),
            }),
        }
    }

    fn entrada(reforma: Option<LinhaDecisao>, itens: Vec<OportunidadeCliente>) -> Entrada {
        Entrada {
            escritorio: "Contabilidade Exemplo".into(),
            preparado_por: "Sofia Martins".into(),
            contato: Some("sofia@exemplo.com.br".into()),
            cliente_id: 1,
            cliente: "Distribuidora Exemplo Ltda".into(),
            cnpj: Some("12345678000190".into()),
            hoje: chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
            competencia: "2026-11".into(),
            reforma: reforma.map(|l| (janela(), Parametros::default(), l)),
            itens,
        }
    }

    #[test]
    fn formatos_brasileiros() {
        assert_eq!(mes_extenso("2027-03-01"), "março de 2027");
        assert_eq!(mes_extenso("2026-11"), "novembro de 2026");
        assert_eq!(mes_extenso("x"), "x");
        assert_eq!(data_br("2027-03-31"), "31/03/2027");
        assert_eq!(documento("12345678000190"), "12.345.678/0001-90");
        assert_eq!(documento("12345678901"), "123.456.789-01");
        assert_eq!(documento("123"), "123");
    }

    #[test]
    fn decisao_da_janela_para_o_cliente() {
        let r = reforma_cliente(&janela(), &Parametros::default(), &linha("optar_por_fora", 9332.25, 15000.0)).unwrap();
        assert_eq!(r.titulo, "IBS e CBS no DAS ou por fora: a decisão de março de 2027");
        assert_eq!((r.valor_centavos, r.legenda.as_str()), (933_225, "de economia no semestre"));
        assert!(r.texto.contains("R$ 9.332,25 a menos no semestre (julho a dezembro de 2027)"), "{}", r.texto);
        assert!(r.proximo_passo.contains("entre 01/03/2027 e 31/03/2027"));
        assert!(r.vendas_a_empresas.contains("entre 60,0% e 80,0%"), "{}", r.vendas_a_empresas);
        assert_eq!(r.passos.len(), 2);
        // o gráfico: custo no semestre nas duas opções, a mais barata em destaque
        let c = r.comparacao.as_ref().unwrap();
        assert_eq!(c.barras.iter().map(|b| (b.rotulo.as_str(), b.valor, b.destaque)).collect::<Vec<_>>(), vec![("Tudo no DAS", 60_000.0, false), ("IBS e CBS por fora", 50_667.75, true)]);
        assert_eq!(c.sufixo, "no semestre");
        // ficar no DAS: o valor em destaque é o que optar custaria a mais, e a recomendação evita
        let r = reforma_cliente(&janela(), &Parametros::default(), &linha("ficar_no_das", -1200.0, 300.0)).unwrap();
        assert_eq!((r.valor_centavos, r.legenda.as_str()), (120_000, "evitados no semestre, ficando no DAS"));
        // confirmar com economia negativa: sem presumir a decisão
        let r = reforma_cliente(&janela(), &Parametros::default(), &linha("confirmar_vendas", -800.0, 300.0)).unwrap();
        assert_eq!((r.valor_centavos, r.legenda.as_str()), (80_000, "a mais no semestre, se optar"));
        // avaliar com os clientes: com comprador a confirmar, só o crédito mínimo; sem, o crédito
        let mut l = linha("avaliar_com_clientes", -500.0, 4000.0);
        let r = reforma_cliente(&janela(), &Parametros::default(), &l).unwrap();
        assert_eq!((r.valor_centavos, r.legenda.as_str()), (300_000, "de crédito, no mínimo, aos clientes empresa no semestre"));
        assert!(r.texto.contains("ganham pelo menos R$ 3.000,00"), "{}", r.texto);
        let d = l.decisao.as_mut().unwrap();
        (d.b2b_minima, d.b2b_maxima) = (0.7, 0.7);
        let r = reforma_cliente(&janela(), &Parametros::default(), &l).unwrap();
        assert_eq!((r.valor_centavos, r.legenda.as_str()), (400_000, "de crédito aos clientes empresa no semestre"));
        // confirmar: pede a informação que falta, com a faixa
        let r = reforma_cliente(&janela(), &Parametros::default(), &linha("confirmar_vendas", -100.0, 900.0)).unwrap();
        assert!(r.texto.contains("entre 60% e 80%"), "{}", r.texto);
        assert!(r.proximo_passo.contains("antes de 31/03/2027"));
        // sem simulação, não há o que levar
        let sem = LinhaDecisao { decisao: None, motivo: Some("sem receita".into()), ..linha("optar_por_fora", 0.0, 0.0) };
        assert!(reforma_cliente(&janela(), &Parametros::default(), &sem).is_none());
    }

    #[test]
    fn descartada_fica_de_fora_e_unidades_nao_se_misturam() {
        let d = montar(entrada(
            Some(linha("optar_por_fora", 9332.25, 15000.0)),
            vec![
                oportunidade("fator_r", "economia_anual", 1_200_000, Some("aceita")),
                oportunidade("despesa_acima:Energia", "economia_potencial", 300_000, None),
                oportunidade("recebiveis_vencidos", "caixa_a_recuperar", 450_000, None),
                oportunidade("despesa_pico:Frete:2026-09", "gasto_pontual", 80_000, Some("descartada")),
            ],
        ));
        assert_eq!(d.pontos.len(), 4);
        assert_eq!(d.descartadas, 1);
        assert_eq!(d.cnpj.as_deref(), Some("12.345.678/0001-90"));
        assert_eq!(d.janela.as_ref().map(|j| j.abre.as_str()), Some("2027-03-01"));
        let rotulos: Vec<(&str, i64)> = d.destaques.iter().map(|x| (x.rotulo.as_str(), x.valor_centavos)).collect();
        // economia por ano (anual + potencial), caixa e a decisão no semestre, cada uma no seu número; o descartado não aparece
        assert_eq!(rotulos, vec![("Economia por ano", 1_500_000), ("Caixa a recuperar", 450_000), ("Decisão de março de 2027", 933_225)]);
        // a capa soma só o que é da mesma natureza do "encontrado": economia por ano e caixa
        assert_eq!(d.manchete.valor_centavos, Some(d.totais.encontrado_centavos));
        assert_eq!(d.manchete.texto, "R$ 15.000,00 de economia por ano e R$ 4.500,00 de caixa a recuperar.");
        // plano de ação: cobrar primeiro (agora), depois a janela, depois o maior valor
        let plano: Vec<(usize, &str, &str)> = d.pontos.iter().map(|p| (p.numero, p.acao.as_str(), p.quando.as_str())).collect();
        assert_eq!(
            plano,
            vec![
                (1, "Cobrar os títulos vencidos", "Agora"),
                (2, "Recolher o IBS e a CBS por fora do DAS", "De 01/03/2027 a 31/03/2027"),
                (3, "Rever o pró-labore", "A partir do próximo mês"),
                (4, "Revisar energia", "Neste mês"),
            ]
        );
        assert_eq!(d.pontos[0].chave.as_deref(), Some("recebiveis_vencidos"));
        assert!(d.pontos[0].em_aberto && !d.pontos[2].em_aberto);
        assert!(d.pontos[1].chave.is_none() && d.pontos[1].comparacao.is_some());
        assert!(d.avisos.iter().any(|a| a.contains("2 oportunidades ainda sem decisão entram")), "{:?}", d.avisos);
        assert!(d.avisos.iter().any(|a| a.contains("1 descartada pelo escritório não aparece")), "{:?}", d.avisos);
        assert!(d.avisos.iter().any(|a| a.contains("Portal do Simples")));
        // o texto segue a ordem da página e não leva os avisos internos nem a ação do escritório
        let t = &d.texto;
        assert!(t.starts_with("Diagnóstico de Distribuidora Exemplo Ltda (CNPJ 12.345.678/0001-90)"), "{t}");
        assert!(t.contains("Preparado por Sofia Martins, Contabilidade Exemplo, em 25/12/2026. Base: dados até novembro de 2026."));
        assert!(t.contains("Encontramos R$ 19.500,00: R$ 15.000,00 de economia por ano e R$ 4.500,00 de caixa a recuperar.\n"), "{t}");
        assert!(t.contains("Plano de ação\n1. Cobrar os títulos vencidos (agora): R$ 4.500,00 vencido a receber\n2. Recolher"), "{t}");
        assert!(t.contains("3. Título fator_r\nValor: R$ 12.000,00 por ano.\nResumo fator_r.\nPróximo passo (a partir do próximo mês): Rever o pró-labore"), "{t}");
        assert!(t.contains("2. IBS e CBS no DAS ou por fora: a decisão de março de 2027\nValor: R$ 9.332,25 de economia no semestre.\nRecomendação: Recolher o IBS e a CBS por fora do DAS."), "{t}");
        assert!(!t.contains("Título despesa_pico"));
        assert!(!t.contains("interno") && !t.contains("Portal do Simples as datas"), "{t}");
        assert!(t.contains("Fale com Sofia Martins, Contabilidade Exemplo: sofia@exemplo.com.br."), "{t}");
    }

    #[test]
    fn ficar_no_das_vai_para_o_fim_e_capa_sem_encontrado() {
        // só a decisão da janela: a capa é a decisão
        let d = montar(entrada(Some(linha("optar_por_fora", 9332.25, 15000.0)), vec![]));
        assert_eq!(d.manchete.rotulo, "Decisão do Simples de março de 2027");
        assert_eq!((d.manchete.valor_centavos, d.manchete.legenda.as_str()), (Some(933_225), "de economia no semestre"));
        assert_eq!(d.manchete.texto, "Recomendação: recolher o IBS e a CBS por fora do DAS.");
        // ficar no DAS não pede nada na janela: vai depois das outras ações
        let d = montar(entrada(
            Some(linha("ficar_no_das", -1200.0, 300.0)),
            vec![oportunidade("despesa_pico:Frete:2026-09", "gasto_pontual", 80_000, None), oportunidade("fator_r", "risco", 500_000, None)],
        ));
        let ordem: Vec<&str> = d.pontos.iter().map(|p| p.acao.as_str()).collect();
        assert_eq!(ordem, vec!["Conferir frete de setembro de 2026", "Manter o fator R acima de 28%", "Continuar recolhendo tudo no DAS"]);
        // sem economia por ano nem caixa, a capa é a decisão da janela; sem ela, a contagem de pontos
        assert_eq!(d.manchete.rotulo, "Decisão do Simples de março de 2027");
        let d = montar(entrada(None, vec![oportunidade("despesa_pico:Frete:2026-09", "gasto_pontual", 80_000, None)]));
        assert_eq!((d.manchete.rotulo.as_str(), d.manchete.texto.as_str()), ("Pontos de atenção", "1 ponto para conferir com o escritório."));
    }

    #[test]
    fn sem_simples_e_sem_nada_encontrado() {
        let d = montar(entrada(None, vec![]));
        assert!(d.janela.is_none() && d.reforma_motivo.is_none() && d.pontos.is_empty());
        assert!(d.destaques.is_empty());
        assert_eq!(d.manchete.rotulo, "Nenhum ponto de atenção");
        assert!(d.avisos.iter().any(|a| a.contains("Nada encontrado")), "{:?}", d.avisos);
        assert!(d.texto.contains("Nenhum ponto de atenção. Com os dados até novembro de 2026"), "{}", d.texto);
        assert!(!d.texto.contains("Plano de ação"));
        // do Simples, mas sem dados para simular: o motivo vai para o escritório
        let sem = LinhaDecisao { decisao: None, motivo: Some("sem receita nos últimos 12 meses".into()), ..linha("optar_por_fora", 0.0, 0.0) };
        let d = montar(entrada(Some(sem), vec![]));
        assert_eq!(d.reforma_motivo.as_deref(), Some("sem receita nos últimos 12 meses"));
        assert!(d.avisos.iter().any(|a| a.contains("ficou de fora: sem receita")));
    }

    #[test]
    fn das_a_mais_entra_na_capa_e_pede_conferencia() {
        let d = montar(entrada(
            None,
            vec![
                oportunidade("fator_r", "economia_anual", 100_000, None),
                oportunidade("das_a_mais", "imposto_a_recuperar", 645_334, None),
                oportunidade("recebiveis_vencidos", "caixa_a_recuperar", 50_000, None),
            ],
        ));
        assert_eq!(d.manchete.valor_centavos, Some(795_334));
        assert_eq!(d.manchete.texto, "R$ 1.000,00 de economia por ano, R$ 6.453,34 de imposto a recuperar e R$ 500,00 de caixa a recuperar.");
        assert!(d.destaques.iter().any(|x| x.rotulo == "Imposto a recuperar" && x.valor_centavos == 645_334));
        let ordem: Vec<&str> = d.pontos.iter().map(|p| p.acao.as_str()).collect();
        assert_eq!(ordem, vec!["Cobrar os títulos vencidos", "Conferir o DAS declarado", "Rever o pró-labore"]);
        // o cuidado é do escritório: não vai no texto do cliente
        assert!(d.avisos.iter().any(|a| a.contains("confira o PGDAS-D")) && !d.texto.contains("confira o PGDAS-D"), "{:?}", d.avisos);
    }

    #[test]
    fn economia_do_pro_labore_diz_que_e_antes_do_irpf() {
        let mut o = oportunidade("fator_r", "economia_anual", 1_200_000, None);
        o.oportunidade.ressalva = Some(op::ANTES_DO_IRPF.into());
        let d = montar(entrada(None, vec![o.clone()]));
        assert_eq!(d.pontos[0].legenda, "por ano, antes do imposto de renda do sócio");
        assert_eq!(d.manchete.texto, "R$ 12.000,00 de economia por ano (antes do imposto de renda do sócio).");
        assert_eq!(d.destaques[0].legenda, "impostos e despesas acima do padrão, antes do imposto de renda do sócio");
        assert!(d.texto.contains("Valor: R$ 12.000,00 por ano, antes do imposto de renda do sócio."), "{}", d.texto);
        let d = montar(entrada(None, vec![o, oportunidade("despesa_acima:Energia", "economia_potencial", 300_000, None)]));
        assert_eq!(d.manchete.texto, "R$ 15.000,00 de economia por ano (R$ 12.000,00 antes do imposto de renda do sócio).");
    }

    #[test]
    fn carteira_por_valor_encontrado() {
        let mut d2 = oportunidade("fator_r", "economia_anual", 50_000, None);
        d2.cliente_id = 2;
        let decisao = dados::reforma::DecisaoCarteira {
            janela: janela(),
            parametros: Parametros::default(),
            itens: vec![LinhaDecisao { cliente_id: 3, ..linha("optar_por_fora", 1000.0, 100.0) }],
            totais: Default::default(),
            premissas: vec![],
        };
        let clientes = vec![(1, "Alfa".to_string()), (2, "Beta".to_string()), (3, "Gama".to_string()), (4, "Delta".to_string())];
        let itens = vec![oportunidade("recebiveis_vencidos", "caixa_a_recuperar", 900_000, None), d2, oportunidade("x", "risco", 70_000, Some("descartada"))];
        let l = linhas_carteira(&clientes, &itens, &decisao);
        let ordem: Vec<&str> = l.iter().map(|x| x.cliente.as_str()).collect();
        assert_eq!(ordem, vec!["Alfa", "Beta", "Gama", "Delta"]);
        assert_eq!((l[0].encontrado_centavos, l[0].oportunidades), (900_000, 1));
        assert_eq!(l[2].reforma_indicacao.as_deref(), Some("optar_por_fora"));
        assert_eq!(l[2].destaques[0].rotulo, "Decisão de março de 2027");
        assert!(l[3].destaques.is_empty());
    }
}
