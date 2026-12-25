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
    pub passos: Vec<String>,
    pub premissas: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnostico {
    pub escritorio: String,
    pub preparado_por: String,
    pub cliente_id: i64,
    pub cliente: String,
    pub cnpj: Option<String>,
    /// AAAA-MM-DD (data local do servidor)
    pub gerado_em: String,
    /// Último mês fechado: a base das contas.
    pub competencia: String,
    pub destaques: Vec<Destaque>,
    pub reforma: Option<ReformaCliente>,
    /// Cliente do Simples sem dados para simular a janela: por quê.
    pub reforma_motivo: Option<String>,
    pub oportunidades: Vec<OportunidadeCliente>,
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

/// Só dígitos, 14 → "12.345.678/0001-90"; 11 → CPF; outro tamanho fica como veio.
pub fn documento(d: &str) -> String {
    let n: String = d.chars().filter(|c| c.is_ascii_digit()).collect();
    match n.len() {
        14 => format!("{}.{}.{}/{}-{}", &n[0..2], &n[2..5], &n[5..8], &n[8..12], &n[12..14]),
        11 => format!("{}.{}.{}-{}", &n[0..3], &n[3..6], &n[6..9], &n[9..11]),
        _ => d.to_string(),
    }
}

fn centavos(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

/// A decisão da janela em palavras para o cliente: a recomendação, o valor em destaque,
/// o texto, o próximo passo e a conta do motor.
pub fn reforma_cliente(janela: &Janela, parametros: &Parametros, linha: &LinhaDecisao) -> Option<ReformaCliente> {
    let d = linha.decisao.as_ref()?;
    let (abre, fecha) = (data_br(&janela.abre), data_br(&janela.fecha));
    let economia = d.economia_semestre;
    let credito = d.credito_extra_semestre;
    let (valor, legenda) = if d.indicacao == "avaliar_com_clientes" {
        (credito, "de crédito aos clientes empresa no semestre")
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
                brl(credito)
            ),
            format!("Autorizar o escritório a fazer a opção no Portal do Simples Nacional entre {abre} e {fecha}."),
        ),
        "avaliar_com_clientes" => (
            "Conversar com os clientes empresa antes de decidir".to_string(),
            format!(
                "Por fora, a empresa paga {} a mais no semestre ({}), mas os clientes que são empresas ganham {} de crédito. Se eles aceitarem dividir parte desse ganho no preço, optar pode compensar.",
                brl(-economia),
                janela.descricao,
                brl(credito)
            ),
            format!("Conversar com os principais clientes empresa e decidir com o escritório até {fecha}."),
        ),
        "ficar_no_das" => (
            "Continuar recolhendo tudo no DAS".to_string(),
            format!(
                "Por fora, a empresa pagaria {} a mais no semestre ({}), e o crédito a mais dos clientes empresa ({}) não compensa.",
                brl(-economia),
                janela.descricao,
                brl(credito)
            ),
            "Nada a fazer nesta janela; o escritório refaz a conta antes da próxima.".to_string(),
        ),
        _ => (
            "Falta uma informação: quanto das vendas vai para empresas".to_string(),
            format!(
                "Pelas notas, entre {} e {} das vendas foram para empresas (com CNPJ), e a recomendação muda dentro dessa faixa.",
                pct(d.b2b_minima, 0),
                pct(d.b2b_maxima, 0)
            ),
            format!("Informar ao escritório quais compradores sem identificação são empresas, antes de {fecha}."),
        ),
    };
    let vendas_a_empresas = if d.b2b_minima == d.b2b_maxima {
        format!("Vendas a empresas: {} (todos os compradores identificados).", pct(d.b2b_estimada, 1))
    } else {
        format!(
            "Vendas a empresas: estimadas em {}, entre {} e {} conforme os compradores sem identificação.",
            pct(d.b2b_estimada, 1),
            pct(d.b2b_minima, 1),
            pct(d.b2b_maxima, 1)
        )
    };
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
        "Vendas a empresas: compradores com CNPJ; consumidor final, CPF e condomínio não tomam crédito.".into(),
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
        passos: d.passos.clone(),
        premissas,
    })
}

/// Os números do topo, um por unidade: economia por ano, caixa, a decisão da janela
/// (no semestre), gastos a conferir e risco. Zero não aparece.
pub fn destaques(t: &Totais, reforma: Option<&ReformaCliente>) -> Vec<Destaque> {
    let mut out = Vec::new();
    let mut por = |rotulo: String, v: i64, legenda: &str| {
        if v > 0 {
            out.push(Destaque { rotulo, valor_centavos: v, legenda: legenda.into() });
        }
    };
    por("Economia por ano".into(), t.economia_anual_centavos + t.economia_potencial_centavos, "impostos e despesas acima do padrão");
    por("Caixa a recuperar".into(), t.caixa_centavos, "títulos vencidos a receber");
    if let Some(r) = reforma {
        por(format!("Decisão de {}", mes_extenso(&r.janela.abre)), r.valor_centavos, &r.legenda);
    }
    por("Gastos a conferir".into(), t.pontual_centavos, "meses fora do padrão");
    por("Risco a evitar".into(), t.risco_centavos, "por ano, se acontecer");
    out
}

fn legenda_natureza(natureza: &str) -> &'static str {
    match natureza {
        "economia_anual" => "por ano",
        "economia_potencial" => "por ano, se voltar ao padrão",
        "gasto_pontual" => "fora do padrão no mês",
        "caixa_a_recuperar" => "vencido a receber",
        _ => "por ano, se acontecer",
    }
}

fn reais(c: i64) -> String {
    brl(c as f64 / 100.0)
}

/// Monta o diagnóstico a partir do que já foi lido: sem banco, para testar.
pub fn montar(e: Entrada) -> Diagnostico {
    let descartadas = e.itens.iter().filter(|o| o.decisao.as_ref().is_some_and(|d| d.decisao == "descartada")).count();
    let totais = op::totais(&e.itens);
    let oportunidades: Vec<OportunidadeCliente> =
        e.itens.into_iter().filter(|o| !o.decisao.as_ref().is_some_and(|d| d.decisao == "descartada")).collect();
    let (reforma, reforma_motivo) = match &e.reforma {
        Some((janela, parametros, linha)) => match reforma_cliente(janela, parametros, linha) {
            Some(r) => (Some(r), None),
            None => (None, Some(linha.motivo.clone().unwrap_or_else(|| "sem dados para simular".into()))),
        },
        None => (None, None),
    };
    let destaques = destaques(&totais, reforma.as_ref());
    let mut avisos = Vec::new();
    if reforma.is_some() {
        avisos.push("Confira no Portal do Simples as datas da janela e, com um especialista, as alíquotas do IBS e da CBS antes de entregar.".into());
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
    if reforma.is_none() && oportunidades.is_empty() {
        avisos.push(format!("Nada encontrado para este cliente com os dados até {}.", mes_extenso(&e.competencia)));
    }
    let mut d = Diagnostico {
        escritorio: e.escritorio,
        preparado_por: e.preparado_por,
        cliente_id: e.cliente_id,
        cliente: e.cliente,
        cnpj: e.cnpj.as_deref().map(documento),
        gerado_em: e.hoje.to_string(),
        competencia: e.competencia,
        destaques,
        reforma,
        reforma_motivo,
        oportunidades,
        totais,
        descartadas,
        avisos,
        texto: String::new(),
    };
    d.texto = texto(&d);
    d
}

/// O diagnóstico em texto simples, na ordem da página.
pub fn texto(d: &Diagnostico) -> String {
    let mut s = format!("Diagnóstico de {}", d.cliente);
    if let Some(c) = &d.cnpj {
        s.push_str(&format!(" (CNPJ {c})"));
    }
    s.push_str(&format!(
        "\nPreparado por {}, {}, em {}. Base: dados até {}.\n",
        d.preparado_por,
        d.escritorio,
        data_br(&d.gerado_em),
        mes_extenso(&d.competencia)
    ));
    if !d.destaques.is_empty() {
        s.push_str("\nEm resumo\n");
        for x in &d.destaques {
            s.push_str(&format!("- {}: {} ({})\n", x.rotulo, reais(x.valor_centavos), x.legenda));
        }
    }
    let mut n = 0;
    if let Some(r) = &d.reforma {
        n += 1;
        s.push_str(&format!("\n{n}. {}\n", r.titulo));
        s.push_str(&format!("Recomendação: {}.\nValor: {} {}.\n", r.recomendacao, reais(r.valor_centavos), r.legenda));
        s.push_str(&format!("{}\n{}\nPróximo passo: {}\n", r.texto, r.vendas_a_empresas, r.proximo_passo));
        s.push_str("A conta:\n");
        for p in &r.passos {
            s.push_str(&format!("  - {p}\n"));
        }
        s.push_str("Premissas:\n");
        for p in &r.premissas {
            s.push_str(&format!("  - {p}\n"));
        }
    }
    for o in &d.oportunidades {
        n += 1;
        let op = &o.oportunidade;
        s.push_str(&format!("\n{n}. {}\nValor: {} {}.\n{}\n", op.titulo, reais(op.valor_centavos), legenda_natureza(&op.natureza), op.resumo));
        s.push_str("A conta:\n");
        for p in &op.passos {
            s.push_str(&format!("  - {p}\n"));
        }
        if !op.premissas.is_empty() {
            s.push_str("Premissas:\n");
            for p in &op.premissas {
                s.push_str(&format!("  - {p}\n"));
            }
        }
    }
    if n == 0 {
        s.push_str(&format!("\nNada a apontar com os dados até {}.\n", mes_extenso(&d.competencia)));
    }
    s.push_str(&format!(
        "\nCada valor foi calculado em código a partir dos dados da empresa, com a conta ao lado. É uma estimativa para decidir com o escritório, não uma garantia de resultado. Dúvidas: {}.\n",
        d.escritorio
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
    use motor::oportunidades::Oportunidade;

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
                tipo: chave.into(),
                chave: chave.into(),
                titulo: format!("Título {chave}"),
                natureza: natureza.into(),
                valor_centavos,
                resumo: format!("Resumo {chave}."),
                passos: vec![format!("conta {chave}")],
                premissas: vec![],
                acao: "interno".into(),
                mensagem_cliente: "Olá!".into(),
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
        assert!(r.vendas_a_empresas.contains("estimadas em 70,0%, entre 60,0% e 80,0%"), "{}", r.vendas_a_empresas);
        assert_eq!(r.passos.len(), 2);
        // ficar no DAS: o valor em destaque é o que custaria a mais
        let r = reforma_cliente(&janela(), &Parametros::default(), &linha("ficar_no_das", -1200.0, 300.0)).unwrap();
        assert_eq!((r.valor_centavos, r.legenda.as_str()), (120_000, "a mais no semestre, se optar"));
        // avaliar com os clientes: o crédito dos clientes empresa
        let r = reforma_cliente(&janela(), &Parametros::default(), &linha("avaliar_com_clientes", -500.0, 4000.0)).unwrap();
        assert_eq!((r.valor_centavos, r.legenda.as_str()), (400_000, "de crédito aos clientes empresa no semestre"));
        // confirmar: pede a informação que falta, com a faixa
        let r = reforma_cliente(&janela(), &Parametros::default(), &linha("confirmar_vendas", 100.0, 900.0)).unwrap();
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
                oportunidade("despesa_pico:Frete", "gasto_pontual", 80_000, Some("descartada")),
            ],
        ));
        assert_eq!(d.oportunidades.len(), 3);
        assert_eq!(d.descartadas, 1);
        assert_eq!(d.cnpj.as_deref(), Some("12.345.678/0001-90"));
        let rotulos: Vec<(&str, i64)> = d.destaques.iter().map(|x| (x.rotulo.as_str(), x.valor_centavos)).collect();
        // economia por ano (anual + potencial), caixa e a decisão no semestre, cada uma no seu número; o descartado não aparece
        assert_eq!(rotulos, vec![("Economia por ano", 1_500_000), ("Caixa a recuperar", 450_000), ("Decisão de março de 2027", 933_225)]);
        assert!(d.avisos.iter().any(|a| a.contains("2 oportunidades ainda sem decisão entram")), "{:?}", d.avisos);
        assert!(d.avisos.iter().any(|a| a.contains("1 descartada pelo escritório não aparece")), "{:?}", d.avisos);
        assert!(d.avisos.iter().any(|a| a.contains("Portal do Simples")));
        // o texto segue a ordem da página e não leva os avisos internos nem a ação do escritório
        let t = &d.texto;
        assert!(t.starts_with("Diagnóstico de Distribuidora Exemplo Ltda (CNPJ 12.345.678/0001-90)"), "{t}");
        assert!(t.contains("Preparado por Sofia Martins, Contabilidade Exemplo, em 25/12/2026. Base: dados até novembro de 2026."));
        assert!(t.contains("- Economia por ano: R$ 15.000,00 (impostos e despesas acima do padrão)"), "{t}");
        assert!(t.contains("1. IBS e CBS no DAS ou por fora"));
        assert!(t.contains("2. Título fator_r\nValor: R$ 12.000,00 por ano.\nResumo fator_r."), "{t}");
        assert!(t.contains("Recomendação: Recolher o IBS e a CBS por fora do DAS.\nValor: R$ 9.332,25 de economia no semestre."), "{t}");
        assert!(t.contains("4. Título recebiveis_vencidos"));
        assert!(!t.contains("Título despesa_pico"));
        assert!(!t.contains("interno") && !t.contains("Portal do Simples as datas"), "{t}");
    }

    #[test]
    fn sem_simples_e_sem_nada_encontrado() {
        let d = montar(entrada(None, vec![]));
        assert!(d.reforma.is_none() && d.reforma_motivo.is_none());
        assert!(d.destaques.is_empty());
        assert!(d.avisos.iter().any(|a| a.contains("Nada encontrado")), "{:?}", d.avisos);
        assert!(d.texto.contains("Nada a apontar com os dados até novembro de 2026."));
        // do Simples, mas sem dados para simular: o motivo vai para o escritório
        let sem = LinhaDecisao { decisao: None, motivo: Some("sem receita nos últimos 12 meses".into()), ..linha("optar_por_fora", 0.0, 0.0) };
        let d = montar(entrada(Some(sem), vec![]));
        assert_eq!(d.reforma_motivo.as_deref(), Some("sem receita nos últimos 12 meses"));
        assert!(d.avisos.iter().any(|a| a.contains("ficou de fora: sem receita")));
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
