//! Instrumentação do piloto: os números que decidem continuar, ajustar ou parar.
//!
//! Tudo é contado em código a partir do que o sistema já registra (fechamentos,
//! edições, propostas, chamadas da IA) mais três entradas manuais: o "mês zero"
//! (tempo de um fechamento sem a Ledvia), os minutos que o revisor declara ao
//! revisar e as ocorrências de qualidade. Nenhuma métrica é estimada pela IA.
//!
//! Honestidade das medidas:
//! - "horas até a revisão" é tempo corrido entre gerar e revisar, não esforço;
//! - a queda de tempo só é calculada com o mês zero E minutos declarados;
//! - sem dados suficientes, o critério fica "sem_dados", nunca "atingiu";
//! - o custo da IA é critério interno (problema nosso): aparece, mas não entra no veredito;
//! - "fechamentos a mais" é capacidade (o que cabe no mesmo tempo), não receita garantida;
//! - o preço por cliente fechado tem um teto calculado (o valor do tempo poupado no cenário
//!   conservador e o que o escritório já paga às plataformas); o valor do preço é decisão nossa.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::{Duration, Local, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::AppEstado;
use crate::acesso::{self, Usuario};
use crate::api::ErroApi;

/// Mínimo de amostras para um critério sair de "sem_dados".
pub const MINIMO_AMOSTRAS: usize = 5;

/// Tipos de evento aceitos em `POST /api/piloto/eventos`.
pub const TIPOS_EVENTO: [&str; 4] = ["alerta_gerou_acao", "alerta_sem_acao", "resposta_util", "resposta_nao_util"];
pub const TIPOS_OCORRENCIA: [&str; 3] = ["numero_errado_ao_cliente", "erro_pego_na_revisao", "outro"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Configuracao {
    pub inicio: Option<String>,
    /// Preço da Ledvia por cliente fechado no mês, em centavos (o nome ficou da versão por CNPJ).
    pub mensalidade_centavos: Option<i64>,
    pub cotacao_dolar: f64,
    pub meta_queda_tempo: f64,
    pub meta_sem_edicao: f64,
    pub meta_aprovacao: f64,
    pub meta_custo: f64,
    /// Fechamentos que a equipe faz por mês hoje, na carteira inteira (para a capacidade).
    #[serde(default)]
    pub fechamentos_mes: Option<i64>,
    /// Honorário mensal médio que o escritório cobra por cliente, em centavos.
    #[serde(default)]
    pub honorario_centavos: Option<i64>,
    /// Custo da hora da equipe, dito pelo escritório, em centavos (para o valor do tempo poupado).
    #[serde(default)]
    pub custo_hora_centavos: Option<i64>,
    /// O que o escritório já paga por cliente às plataformas, em centavos (referência do teto do preço).
    #[serde(default)]
    pub adicional_plataforma_centavos: Option<i64>,
}

impl Default for Configuracao {
    fn default() -> Self {
        Self {
            inicio: None,
            mensalidade_centavos: None,
            cotacao_dolar: 5.5,
            meta_queda_tempo: 0.40,
            meta_sem_edicao: 0.60,
            meta_aprovacao: 0.50,
            meta_custo: 0.10,
            fechamentos_mes: None,
            honorario_centavos: None,
            custo_hora_centavos: None,
            adicional_plataforma_centavos: None,
        }
    }
}

pub async fn configuracao(pool: &SqlitePool, escritorio: i64) -> Result<Configuracao, sqlx::Error> {
    let linha: Option<LinhaConfig> = sqlx::query_as(
        "SELECT inicio, mensalidade_centavos, cotacao_dolar, meta_queda_tempo, meta_sem_edicao, meta_aprovacao, meta_custo,
                fechamentos_mes, honorario_centavos, custo_hora_centavos, adicional_plataforma_centavos
         FROM piloto_configuracao WHERE escritorio_id = ?",
    )
    .bind(escritorio)
    .fetch_optional(pool)
    .await?;
    Ok(match linha {
        Some((
            inicio,
            mensalidade_centavos,
            cotacao_dolar,
            meta_queda_tempo,
            meta_sem_edicao,
            meta_aprovacao,
            meta_custo,
            fechamentos_mes,
            honorario_centavos,
            custo_hora_centavos,
            adicional_plataforma_centavos,
        )) => Configuracao {
            inicio,
            mensalidade_centavos,
            cotacao_dolar,
            meta_queda_tempo,
            meta_sem_edicao,
            meta_aprovacao,
            meta_custo,
            fechamentos_mes,
            honorario_centavos,
            custo_hora_centavos,
            adicional_plataforma_centavos,
        },
        None => Configuracao::default(),
    })
}

fn validar_configuracao(c: &Configuracao) -> Result<(), ErroApi> {
    if let Some(i) = &c.inicio {
        NaiveDate::parse_from_str(i, "%Y-%m-%d").map_err(|_| ErroApi::requisicao("início do piloto deve ser AAAA-MM-DD"))?;
    }
    if c.mensalidade_centavos.is_some_and(|m| m <= 0) {
        return Err(ErroApi::requisicao("o preço por cliente fechado deve ser maior que zero"));
    }
    if c.custo_hora_centavos.is_some_and(|h| h <= 0) {
        return Err(ErroApi::requisicao("o custo da hora da equipe deve ser maior que zero"));
    }
    if c.adicional_plataforma_centavos.is_some_and(|a| a <= 0) {
        return Err(ErroApi::requisicao("o adicional por cliente das plataformas deve ser maior que zero"));
    }
    if c.fechamentos_mes.is_some_and(|f| !(1..=100_000).contains(&f)) {
        return Err(ErroApi::requisicao("fechamentos por mês entre 1 e 100.000"));
    }
    if c.honorario_centavos.is_some_and(|h| h <= 0) {
        return Err(ErroApi::requisicao("o honorário médio deve ser maior que zero"));
    }
    if !(0.5..=50.0).contains(&c.cotacao_dolar) {
        return Err(ErroApi::requisicao("cotação do dólar fora do intervalo esperado"));
    }
    for (nome, v) in [("queda de tempo", c.meta_queda_tempo), ("sem edição", c.meta_sem_edicao), ("aprovação", c.meta_aprovacao), ("custo", c.meta_custo)] {
        if !(0.0..=1.0).contains(&v) {
            return Err(ErroApi::requisicao(format!("a meta de {nome} deve estar entre 0 e 1")));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- estatística

/// Mediana (média dos dois do meio em lista par). `None` para lista vazia.
pub fn mediana(valores: &[f64]) -> Option<f64> {
    percentil(valores, 0.5)
}

/// Percentil por interpolação linear entre os vizinhos.
pub fn percentil(valores: &[f64], p: f64) -> Option<f64> {
    if valores.is_empty() {
        return None;
    }
    let mut v = valores.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let pos = (v.len() as f64 - 1.0) * p.clamp(0.0, 1.0);
    let (baixo, alto) = (pos.floor() as usize, pos.ceil() as usize);
    Some(v[baixo] + (v[alto] - v[baixo]) * (pos - baixo as f64))
}

/// "R$ 1.234,56" (formato brasileiro).
pub fn reais(v: f64) -> String {
    let centavos = (v.abs() * 100.0).round() as i64;
    let inteiro = (centavos / 100).to_string();
    let mut milhar = String::new();
    for (i, ch) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i).is_multiple_of(3) {
            milhar.push('.');
        }
        milhar.push(ch);
    }
    format!("{}R$ {milhar},{:02}", if v < 0.0 && centavos > 0 { "-" } else { "" }, centavos % 100)
}

fn razao(num: i64, den: i64) -> Option<f64> {
    (den > 0).then(|| num as f64 / den as f64)
}

fn arred(v: f64, casas: i32) -> f64 {
    let f = 10f64.powi(casas);
    (v * f).round() / f
}

/// Número no formato brasileiro, com até `casas` decimais e sem ",0" sobrando: 1.234,5.
pub fn numero_br(v: f64, casas: usize) -> String {
    let t = format!("{:.*}", casas, v.abs());
    let (int, dec) = t.split_once('.').unwrap_or((&t, ""));
    let dec = dec.trim_end_matches('0');
    let mut milhar = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            milhar.push('.');
        }
        milhar.push(ch);
    }
    let sinal = if v < 0.0 && t.chars().any(|c| c.is_ascii_digit() && c != '0') { "-" } else { "" };
    if dec.is_empty() { format!("{sinal}{milhar}") } else { format!("{sinal}{milhar},{dec}") }
}

// ---------------------------------------------------------------- critérios

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Criterio {
    pub id: &'static str,
    pub nome: &'static str,
    pub meta: String,
    pub valor: Option<f64>,
    /// "atingiu" | "nao_atingiu" | "sem_dados" | "parar"
    pub situacao: &'static str,
    pub detalhe: String,
    /// Critério nosso (custo da IA): aparece na página, mas fica fora do veredito do escritório.
    pub interno: bool,
}

/// Entradas já contadas, das quais saem os critérios (função pura, testável).
#[derive(Debug, Clone, Default)]
pub struct Contagens {
    pub base_minutos: Option<f64>,
    pub minutos_declarados: Vec<f64>,
    pub revisados: i64,
    pub sem_edicao: i64,
    pub aprovadas: i64,
    pub recusadas: i64,
    pub custo_cnpj_mes_reais: Option<f64>,
    pub chamadas_ia: i64,
    pub numeros_errados: i64,
}

pub fn criterios(c: &Contagens, cfg: &Configuracao) -> Vec<Criterio> {
    let pct = |v: f64| format!("{:.0}%", v * 100.0);
    let situacao = |ok: bool| if ok { "atingiu" } else { "nao_atingiu" };
    let mut out = Vec::new();

    // 1. tempo de revisão vs. mês zero
    let mediana_decl = mediana(&c.minutos_declarados);
    let (valor, sit, detalhe) = match (c.base_minutos, mediana_decl) {
        (None, _) => (None, "sem_dados", "registre o mês zero (minutos por fechamento sem a Ledvia)".to_string()),
        (Some(_), _) if c.minutos_declarados.len() < MINIMO_AMOSTRAS => (
            None,
            "sem_dados",
            format!("{} de {MINIMO_AMOSTRAS} revisões com minutos declarados", c.minutos_declarados.len()),
        ),
        (Some(b), Some(m)) => {
            let queda = 1.0 - m / b;
            (Some(queda), situacao(queda >= cfg.meta_queda_tempo), format!("mediana de {m:.0} min por revisão contra {b:.0} min no mês zero"))
        }
        (Some(_), None) => (None, "sem_dados", String::new()),
    };
    out.push(Criterio {
        id: "queda_tempo",
        nome: "Queda no tempo de revisão",
        meta: format!("≥ {}", pct(cfg.meta_queda_tempo)),
        valor,
        situacao: sit,
        detalhe,
        interno: false,
    });

    // 2. revisados sem edição
    let (valor, sit) = if (c.revisados as usize) < MINIMO_AMOSTRAS {
        (razao(c.sem_edicao, c.revisados), "sem_dados")
    } else {
        let v = c.sem_edicao as f64 / c.revisados as f64;
        (Some(v), situacao(v >= cfg.meta_sem_edicao))
    };
    out.push(Criterio {
        id: "sem_edicao",
        nome: "Fechamentos revisados sem editar o texto",
        meta: format!("≥ {}", pct(cfg.meta_sem_edicao)),
        valor,
        situacao: sit,
        detalhe: format!("{} de {} revisados", c.sem_edicao, c.revisados),
        interno: false,
    });

    // 3. propostas aprovadas
    let decididas = c.aprovadas + c.recusadas;
    let (valor, sit) = if (decididas as usize) < MINIMO_AMOSTRAS {
        (razao(c.aprovadas, decididas), "sem_dados")
    } else {
        let v = c.aprovadas as f64 / decididas as f64;
        (Some(v), situacao(v >= cfg.meta_aprovacao))
    };
    out.push(Criterio {
        id: "aprovacao",
        nome: "Propostas aprovadas pelo contador",
        meta: format!("≥ {}", pct(cfg.meta_aprovacao)),
        valor,
        situacao: sit,
        detalhe: format!("{} aprovadas de {decididas} decididas", c.aprovadas),
        interno: false,
    });

    // 4. custo da IA por CNPJ frente à mensalidade
    let (valor, sit, detalhe) = match (c.custo_cnpj_mes_reais, cfg.mensalidade_centavos) {
        (_, None) => (None, "sem_dados", "informe o preço da Ledvia por cliente fechado".to_string()),
        _ if c.chamadas_ia == 0 => (None, "sem_dados", "nenhuma chamada à IA no período".to_string()),
        (None, _) => (None, "sem_dados", "custo da IA indisponível para algum modelo usado".to_string()),
        (Some(custo), Some(m)) => {
            let mensalidade = m as f64 / 100.0;
            let v = custo / mensalidade;
            (Some(v), situacao(v < cfg.meta_custo), format!("{} por CNPJ/mês contra o preço de {} por cliente fechado", reais(custo), reais(mensalidade)))
        }
    };
    out.push(Criterio {
        id: "custo",
        nome: "Custo da IA por CNPJ",
        meta: format!("< {} do preço da Ledvia", pct(cfg.meta_custo)),
        valor,
        situacao: sit,
        detalhe,
        interno: true,
    });

    // 5. critério de parada
    out.push(Criterio {
        id: "numero_errado",
        nome: "Número errado chegou ao cliente",
        meta: "nenhum".into(),
        valor: Some(c.numeros_errados as f64),
        situacao: if c.numeros_errados > 0 { "parar" } else { "atingiu" },
        detalhe: if c.numeros_errados > 0 { "pare o piloto e investigue antes de seguir".into() } else { "nenhuma ocorrência registrada".into() },
        interno: false,
    });
    out
}

/// "parar" | "continuar" | "ajustar" | "medindo". Só os critérios do escritório contam.
pub fn veredito(cs: &[Criterio]) -> &'static str {
    let cs: Vec<&Criterio> = cs.iter().filter(|c| !c.interno).collect();
    if cs.iter().any(|c| c.situacao == "parar") {
        "parar"
    } else if cs.iter().any(|c| c.situacao == "sem_dados") {
        "medindo"
    } else if cs.iter().all(|c| c.situacao == "atingiu") {
        "continuar"
    } else {
        "ajustar"
    }
}

// ---------------------------------------------------------------- capacidade

/// Quantos fechamentos a mais cabem por mês com a mesma equipe, e quanto isso vale.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Capacidade {
    /// "calculada" | "sem_dados" | "sem_ganho"
    pub situacao: &'static str,
    pub detalhe: String,
    pub fechamentos_mes: i64,
    /// "carteira" (informado nos parâmetros) | "piloto" (clientes na Ledvia)
    pub origem_fechamentos: &'static str,
    pub minutos_mes_zero: Option<f64>,
    pub minutos_com_ledvia: Option<f64>,
    pub minutos_conservador: Option<f64>,
    pub horas_equipe_mes: Option<f64>,
    pub horas_livres_mes: Option<f64>,
    pub a_mais: Option<i64>,
    pub a_mais_conservador: Option<i64>,
    pub honorario: Option<f64>,
    pub receita_mes: Option<f64>,
    pub receita_mes_conservadora: Option<f64>,
    pub passos: Vec<String>,
}

/// As horas que a equipe gasta hoje (fechamentos × minutos do mês zero), divididas
/// pelo tempo de um fechamento com a Ledvia: o que passa de hoje é o que cabe a mais.
/// Usa a mediana dos minutos declarados e, para o cenário conservador, o p75. Mesma
/// régua do critério de tempo: sem mês zero e 5 revisões com minutos, não calcula.
pub fn capacidade(c: &Contagens, fechamentos_mes: i64, origem: &'static str, honorario: Option<f64>) -> Capacidade {
    let mut cap = Capacidade {
        situacao: "sem_dados",
        detalhe: String::new(),
        fechamentos_mes,
        origem_fechamentos: origem,
        minutos_mes_zero: c.base_minutos,
        minutos_com_ledvia: mediana(&c.minutos_declarados).map(|m| arred(m, 1)),
        minutos_conservador: percentil(&c.minutos_declarados, 0.75).map(|m| arred(m, 1)),
        horas_equipe_mes: None,
        horas_livres_mes: None,
        a_mais: None,
        a_mais_conservador: None,
        honorario,
        receita_mes: None,
        receita_mes_conservadora: None,
        passos: Vec::new(),
    };
    let n = c.minutos_declarados.len();
    let (Some(base), Some(m), Some(p75)) = (c.base_minutos, cap.minutos_com_ledvia, cap.minutos_conservador) else {
        cap.detalhe = if c.base_minutos.is_none() {
            "registre o mês zero (minutos por fechamento sem a Ledvia)".into()
        } else {
            format!("{n} de {MINIMO_AMOSTRAS} revisões com minutos declarados")
        };
        return cap;
    };
    if n < MINIMO_AMOSTRAS {
        cap.detalhe = format!("{n} de {MINIMO_AMOSTRAS} revisões com minutos declarados");
        return cap;
    }
    if fechamentos_mes <= 0 {
        cap.detalhe = "nenhum cliente na Ledvia: informe nos parâmetros quantos fechamentos a equipe faz por mês".into();
        return cap;
    }
    let f = fechamentos_mes as f64;
    let minutos_hoje = f * base;
    let horas = arred(minutos_hoje / 60.0, 1);
    cap.horas_equipe_mes = Some(horas);
    let m_txt = numero_br(m, 1);
    let b_txt = numero_br(base, 1);
    cap.passos.push(format!(
        "Hoje: {} fechamentos por mês × {b_txt} min (mês zero) = {} min, ou {} h de equipe por mês.",
        numero_br(f, 0),
        numero_br(minutos_hoje, 0),
        numero_br(horas, 1)
    ));
    cap.passos.push(format!("Com a Ledvia: {m_txt} min por fechamento (mediana de {n} revisões com minutos declarados)."));
    if m >= base {
        cap.situacao = "sem_ganho";
        cap.a_mais = Some(0);
        cap.a_mais_conservador = Some(0);
        cap.horas_livres_mes = Some(0.0);
        cap.detalhe = format!("a revisão com a Ledvia ({m_txt} min) não está mais rápida que o mês zero ({b_txt} min)");
        cap.passos.push("Não cabe nenhum fechamento a mais: o tempo por fechamento não caiu.".into());
        return cap;
    }
    // folga mínima para a divisão exata não perder uma unidade no arredondamento para baixo
    let cabem = |minutos: f64| (minutos_hoje / minutos + 1e-9).floor() as i64;
    let (cabem_m, cabem_p) = (cabem(m), cabem(p75));
    let a_mais = (cabem_m - fechamentos_mes).max(0);
    let a_mais_p = (cabem_p - fechamentos_mes).max(0);
    cap.situacao = "calculada";
    cap.a_mais = Some(a_mais);
    cap.a_mais_conservador = Some(a_mais_p);
    cap.horas_livres_mes = Some(arred(f * (base - m) / 60.0, 1));
    cap.passos.push(format!(
        "No mesmo tempo cabem {} min ÷ {m_txt} min = {} fechamentos (arredondado para baixo): {} a mais por mês.",
        numero_br(minutos_hoje, 0),
        numero_br(cabem_m as f64, 0),
        numero_br(a_mais as f64, 0)
    ));
    cap.passos.push(format!(
        "Conservador, com o p75 dos minutos ({} min: 3 em cada 4 revisões levaram até isso): {} fechamentos, {} a mais.",
        numero_br(p75, 1),
        numero_br(cabem_p as f64, 0),
        numero_br(a_mais_p as f64, 0)
    ));
    if let Some(h) = honorario {
        let (r, rp) = (arred(a_mais as f64 * h, 2), arred(a_mais_p as f64 * h, 2));
        cap.receita_mes = Some(r);
        cap.receita_mes_conservadora = Some(rp);
        cap.passos.push(format!(
            "Com honorário médio de {} por cliente: {} × {} = {} por mês em honorários que cabem na mesma equipe (conservador: {}).",
            reais(h),
            numero_br(a_mais as f64, 0),
            reais(h),
            reais(r),
            reais(rp)
        ));
    }
    cap.passos.push(if origem == "carteira" {
        format!(
            "Projeção para a carteira inteira ({} fechamentos por mês, informado nos parâmetros), supondo que o ganho medido nos clientes do piloto se repete nos demais.",
            numero_br(f, 0)
        )
    } else {
        format!(
            "Base: os {} clientes que estão na Ledvia. Informe nos parâmetros quantos fechamentos a equipe faz por mês para ver a carteira inteira.",
            numero_br(f, 0)
        )
    });
    cap
}

// ---------------------------------------------------------------- preço por cliente fechado

/// A conta do preço para a conversa do dia 30: quanto vale o tempo que a Ledvia poupa em cada
/// cliente fechado, o teto do preço (o valor no cenário conservador e o que o escritório já paga
/// por cliente às plataformas) e, com o preço combinado, o que fica com o escritório.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Preco {
    /// "calculado" | "sem_dados" | "sem_ganho"
    pub situacao: &'static str,
    pub detalhe: String,
    /// Horas poupadas por cliente fechado (mediana) e no cenário conservador (p75).
    pub horas_poupadas: Option<f64>,
    pub horas_poupadas_conservador: Option<f64>,
    pub custo_hora: Option<f64>,
    /// R$ que o tempo poupado vale por cliente fechado no mês.
    pub valor_cliente: Option<f64>,
    pub valor_conservador: Option<f64>,
    pub adicional_plataforma: Option<f64>,
    /// O menor entre o valor conservador e o adicional das plataformas.
    pub teto: Option<f64>,
    /// O preço combinado por cliente fechado (Parâmetros).
    pub preco: Option<f64>,
    /// "dentro" | "acima_do_conservador" | "acima_da_plataforma" | "acima_do_valor"
    pub avaliacao: Option<&'static str>,
    /// Valor − preço, por cliente fechado.
    pub sobra_cliente: Option<f64>,
    /// Preço ÷ valor: a parte do valor poupado que vira preço.
    pub parcela: Option<f64>,
    /// Clientes fechados (fechamentos revisados) no período, e o total com o preço combinado.
    pub fechados: i64,
    pub total_periodo: Option<f64>,
    pub valor_periodo: Option<f64>,
    pub passos: Vec<String>,
}

pub fn preco(c: &Contagens, cfg: &Configuracao) -> Preco {
    let custo_hora = cfg.custo_hora_centavos.map(|h| h as f64 / 100.0);
    let adicional = cfg.adicional_plataforma_centavos.map(|a| a as f64 / 100.0);
    let preco_combinado = cfg.mensalidade_centavos.map(|m| m as f64 / 100.0);
    let mut p = Preco {
        situacao: "sem_dados",
        detalhe: String::new(),
        horas_poupadas: None,
        horas_poupadas_conservador: None,
        custo_hora,
        valor_cliente: None,
        valor_conservador: None,
        adicional_plataforma: adicional,
        teto: None,
        preco: preco_combinado,
        avaliacao: None,
        sobra_cliente: None,
        parcela: None,
        fechados: c.revisados,
        total_periodo: preco_combinado.map(|v| arred(v * c.revisados as f64, 2)),
        valor_periodo: None,
        passos: Vec::new(),
    };
    let n = c.minutos_declarados.len();
    let (Some(base), Some(m), Some(p75)) = (c.base_minutos, mediana(&c.minutos_declarados), percentil(&c.minutos_declarados, 0.75)) else {
        p.detalhe = if c.base_minutos.is_none() {
            "registre o mês zero (minutos por fechamento sem a Ledvia)".into()
        } else {
            format!("{n} de {MINIMO_AMOSTRAS} revisões com minutos declarados")
        };
        return p;
    };
    if n < MINIMO_AMOSTRAS {
        p.detalhe = format!("{n} de {MINIMO_AMOSTRAS} revisões com minutos declarados");
        return p;
    }
    let (m, p75) = (arred(m, 1), arred(p75, 1));
    let (b_txt, m_txt, p_txt) = (numero_br(base, 1), numero_br(m, 1), numero_br(p75, 1));
    if m >= base {
        p.situacao = "sem_ganho";
        p.horas_poupadas = Some(0.0);
        p.horas_poupadas_conservador = Some(0.0);
        p.detalhe = format!("a revisão com a Ledvia ({m_txt} min) não está mais rápida que o mês zero ({b_txt} min): não há tempo poupado a cobrar");
        return p;
    }
    let (poupados, poupados_c) = (base - m, (base - p75).max(0.0));
    p.horas_poupadas = Some(arred(poupados / 60.0, 2));
    p.horas_poupadas_conservador = Some(arred(poupados_c / 60.0, 2));
    p.passos.push(format!(
        "Tempo poupado por cliente fechado: {b_txt} min (mês zero) − {m_txt} min (mediana de {n} revisões) = {} min.",
        numero_br(poupados, 1)
    ));
    let Some(h) = custo_hora else {
        p.detalhe = "informe nos parâmetros o custo da hora da equipe para converter o tempo poupado em R$".into();
        return p;
    };
    // dos minutos direto, sem arredondar as horas antes
    let valor = arred(poupados / 60.0 * h, 2);
    let valor_c = arred(poupados_c / 60.0 * h, 2);
    p.situacao = "calculado";
    p.valor_cliente = Some(valor);
    p.valor_conservador = Some(valor_c);
    p.valor_periodo = Some(arred(valor * c.revisados as f64, 2));
    p.passos.push(format!(
        "Valor desse tempo: {} min ÷ 60 × {} (custo da hora da equipe, dito pelo escritório) = {} por cliente fechado no mês.",
        numero_br(poupados, 1),
        reais(h),
        reais(valor)
    ));
    p.passos.push(format!(
        "Conservador, com o p75 dos minutos ({p_txt} min: 3 em cada 4 revisões levaram até isso): {b_txt} − {p_txt} = {} min ÷ 60 × {} = {}.",
        numero_br(poupados_c, 1),
        reais(h),
        reais(valor_c)
    ));
    let teto = match adicional {
        Some(a) => {
            let t = valor_c.min(a);
            p.passos.push(format!(
                "Teto do preço: o menor entre o valor conservador ({}) e o que o escritório já paga por cliente às plataformas ({}) = {}.",
                reais(valor_c),
                reais(a),
                reais(t)
            ));
            t
        }
        None => {
            p.passos.push(format!(
                "Teto do preço: o valor conservador, {}. Informe nos parâmetros o que o escritório já paga por cliente às plataformas para comparar.",
                reais(valor_c)
            ));
            valor_c
        }
    };
    p.teto = Some(teto);
    let Some(preco) = preco_combinado else {
        p.detalhe = "informe nos parâmetros o preço por cliente fechado para ver o que fica com o escritório".into();
        return p;
    };
    let sobra = arred(valor - preco, 2);
    p.sobra_cliente = Some(sobra);
    p.parcela = Some(preco / valor);
    p.avaliacao = Some(if preco > valor {
        "acima_do_valor"
    } else if adicional.is_some_and(|a| preco > a) {
        "acima_da_plataforma"
    } else if preco > valor_c {
        "acima_do_conservador"
    } else {
        "dentro"
    });
    p.passos.push(if sobra >= 0.0 {
        format!(
            "Com o preço de {} por cliente fechado: {} − {} = {} ficam com o escritório por cliente ({} do valor poupado vira preço).",
            reais(preco),
            reais(valor),
            reais(preco),
            reais(sobra),
            pct_br(preco / valor)
        )
    } else {
        format!("O preço de {} passa do valor poupado ({}): o escritório pagaria {} a mais do que poupa por cliente.", reais(preco), reais(valor), reais(-sobra))
    });
    p.passos.push(format!(
        "No período: {} clientes fechados × {} = {} de preço, contra {} de tempo poupado.",
        numero_br(c.revisados as f64, 0),
        reais(preco),
        reais(p.total_periodo.unwrap_or(0.0)),
        reais(p.valor_periodo.unwrap_or(0.0))
    ));
    p
}

fn pct_br(v: f64) -> String {
    format!("{}%", numero_br(v * 100.0, 1))
}

// ---------------------------------------------------------------- painel

#[derive(Deserialize, Default)]
pub struct Periodo {
    pub de: Option<String>,
    pub ate: Option<String>,
}

fn periodo(p: &Periodo, cfg: &Configuracao) -> Result<(NaiveDate, NaiveDate), ErroApi> {
    let data = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| ErroApi::requisicao("datas no formato AAAA-MM-DD"));
    let hoje = Local::now().date_naive();
    let ate = match &p.ate {
        Some(s) => data(s)?,
        None => hoje,
    };
    let de = match (&p.de, &cfg.inicio) {
        (Some(s), _) => data(s)?,
        (None, Some(i)) => data(i)?,
        (None, None) => ate - Duration::days(29),
    };
    if de > ate {
        return Err(ErroApi::requisicao("o início do período é depois do fim"));
    }
    Ok((de, ate))
}

fn horas_entre(a: &str, b: &str) -> Option<f64> {
    let f = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok();
    Some((f(b)? - f(a)?).num_seconds() as f64 / 3600.0).filter(|h| *h >= 0.0)
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LinhaCliente {
    pub cliente_id: i64,
    pub cliente: String,
    pub gerados: i64,
    pub revisados: i64,
    pub sem_edicao: i64,
    pub minutos_mediana: Option<f64>,
    pub base_minutos: Option<f64>,
    pub propostas_aprovadas: i64,
    pub propostas_recusadas: i64,
    pub chamadas_ia: i64,
    pub custo_ia_reais: Option<f64>,
}

type LinhaConfig = (Option<String>, Option<i64>, f64, f64, f64, f64, f64, Option<i64>, Option<i64>, Option<i64>, Option<i64>);
type LinhaBase = (i64, Option<i64>, Option<String>, i64, Option<String>, Option<String>, String);
type LinhaOcorrencia = (i64, Option<i64>, Option<String>, Option<String>, String, String, Option<String>, String);
type LinhaFechamento = (i64, String, String, Option<String>, Option<i64>, i64);
type LinhaUso = (Option<i64>, String, String, i64, i64, i64, i64, i64, i64);

/// Calcula o painel do piloto para os clientes visíveis no período.
pub async fn painel(pool: &SqlitePool, escritorio: i64, ids: &[i64], de: NaiveDate, ate: NaiveDate) -> Result<(Value, Vec<LinhaCliente>), sqlx::Error> {
    let cfg = configuracao(pool, escritorio).await?;
    let lista = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    let (de_s, ate_s) = (de.to_string(), ate.to_string());
    let dias = (ate - de).num_days() + 1;
    let meses = dias as f64 / 30.0;

    let nomes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE id IN (SELECT value FROM json_each(?)) ORDER BY nome")
        .bind(&lista)
        .fetch_all(pool)
        .await?;
    let mut por_cliente: std::collections::BTreeMap<i64, LinhaCliente> =
        nomes.into_iter().map(|(id, nome)| (id, LinhaCliente { cliente_id: id, cliente: nome, ..Default::default() })).collect();

    // fechamentos gerados ou revisados no período
    let fechamentos: Vec<LinhaFechamento> = sqlx::query_as(
        "SELECT f.cliente_id, f.status, f.gerado_em, f.revisado_em, f.minutos_revisao,
                EXISTS (SELECT 1 FROM fechamento_edicoes e WHERE e.fechamento_id = f.id)
         FROM fechamentos f
         WHERE f.cliente_id IN (SELECT value FROM json_each(?))
           AND (date(f.gerado_em) BETWEEN ? AND ? OR date(f.revisado_em) BETWEEN ? AND ?)",
    )
    .bind(&lista)
    .bind(&de_s)
    .bind(&ate_s)
    .bind(&de_s)
    .bind(&ate_s)
    .fetch_all(pool)
    .await?;
    let no_periodo = |d: &str| d.get(..10).is_some_and(|d| d >= de_s.as_str() && d <= ate_s.as_str());
    let (mut gerados, mut revisados, mut sem_edicao) = (0, 0, 0);
    let mut horas = Vec::new();
    let mut minutos: Vec<f64> = Vec::new();
    let mut minutos_cli: std::collections::BTreeMap<i64, Vec<f64>> = Default::default();
    for (cli, status, gerado_em, revisado_em, min, editado) in &fechamentos {
        let linha = por_cliente.get_mut(cli);
        if no_periodo(gerado_em) {
            gerados += 1;
            if let Some(l) = linha {
                l.gerados += 1;
            }
        }
        let Some(rev) = revisado_em.as_deref().filter(|r| status == "revisado" && no_periodo(r)) else { continue };
        revisados += 1;
        if *editado == 0 {
            sem_edicao += 1;
        }
        if let Some(h) = horas_entre(gerado_em, rev) {
            horas.push(h);
        }
        if let Some(m) = min {
            minutos.push(*m as f64);
            minutos_cli.entry(*cli).or_default().push(*m as f64);
        }
        if let Some(l) = por_cliente.get_mut(cli) {
            l.revisados += 1;
            l.sem_edicao += i64::from(*editado == 0);
        }
    }
    for (cli, v) in &minutos_cli {
        if let Some(l) = por_cliente.get_mut(cli) {
            l.minutos_mediana = mediana(v);
        }
    }

    // mês zero: mediana dos registros do escritório (gerais e por cliente)
    let base: Vec<LinhaBase> = sqlx::query_as(
        "SELECT b.id, b.cliente_id, c.nome, b.minutos_por_fechamento, b.competencia, b.observacao, b.registrada_em
         FROM piloto_linha_de_base b LEFT JOIN clientes c ON c.id = b.cliente_id
         WHERE b.escritorio_id = ? ORDER BY b.id DESC",
    )
    .bind(escritorio)
    .fetch_all(pool)
    .await?;
    let base_minutos = mediana(&base.iter().map(|b| b.3 as f64).collect::<Vec<_>>());
    let mut base_cli: std::collections::BTreeMap<i64, Vec<f64>> = Default::default();
    for b in &base {
        if let Some(c) = b.1 {
            base_cli.entry(c).or_default().push(b.3 as f64);
        }
    }
    for (cli, v) in &base_cli {
        if let Some(l) = por_cliente.get_mut(cli) {
            l.base_minutos = mediana(v);
        }
    }

    // propostas criadas no período
    let propostas: Vec<(i64, String, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT cliente_id, tipo, origem, estado, criada_em, decidida_em FROM acoes_propostas
         WHERE escritorio_id = ? AND cliente_id IN (SELECT value FROM json_each(?)) AND date(criada_em) BETWEEN ? AND ?",
    )
    .bind(escritorio)
    .bind(&lista)
    .bind(&de_s)
    .bind(&ate_s)
    .fetch_all(pool)
    .await?;
    let mut est: std::collections::BTreeMap<&str, i64> = Default::default();
    let mut por_tipo: std::collections::BTreeMap<String, [i64; 3]> = Default::default();
    let mut por_origem: std::collections::BTreeMap<String, [i64; 3]> = Default::default();
    let mut horas_decisao = Vec::new();
    for (cli, tipo, origem, estado, criada, decidida) in &propostas {
        *est.entry(estado.as_str()).or_default() += 1;
        let i = match estado.as_str() {
            "aprovada" => Some(1),
            "recusada" => Some(2),
            _ => None,
        };
        for (mapa, chave) in [(&mut por_tipo, tipo), (&mut por_origem, origem)] {
            let e = mapa.entry(chave.clone()).or_default();
            e[0] += 1;
            if let Some(i) = i {
                e[i] += 1;
            }
        }
        if let (Some(d), Some(_)) = (decidida, i)
            && let Some(h) = horas_entre(criada, d)
        {
            horas_decisao.push(h);
        }
        if let Some(l) = por_cliente.get_mut(cli) {
            match i {
                Some(1) => l.propostas_aprovadas += 1,
                Some(2) => l.propostas_recusadas += 1,
                _ => {}
            }
        }
    }
    let (aprovadas, recusadas) = (est.get("aprovada").copied().unwrap_or(0), est.get("recusada").copied().unwrap_or(0));
    let tabela = |m: &std::collections::BTreeMap<String, [i64; 3]>| {
        m.iter()
            .map(|(k, [t, a, r])| json!({"nome": k, "total": t, "aprovadas": a, "recusadas": r, "taxa_aprovacao": razao(*a, a + r)}))
            .collect::<Vec<_>>()
    };

    // IA: chamadas, erros e custo do escritório no período
    let uso: Vec<LinhaUso> = sqlx::query_as(
        "SELECT cliente_id, origem, modelo, COUNT(*), SUM(erro IS NOT NULL AND erro NOT LIKE 'regra_ia:%'),
                SUM(tokens_entrada), SUM(tokens_saida), SUM(tokens_cache_lido), SUM(tokens_cache_gravado)
         FROM uso_ia WHERE escritorio_id = ? AND date(criado_em) BETWEEN ? AND ?
         GROUP BY cliente_id, origem, modelo",
    )
    .bind(escritorio)
    .bind(&de_s)
    .bind(&ate_s)
    .fetch_all(pool)
    .await?;
    let mut custo_usd = Some(0.0);
    let (mut chamadas, mut erros) = (0, 0);
    let mut por_origem_ia: std::collections::BTreeMap<String, (i64, Option<f64>)> = Default::default();
    let mut custo_cli: std::collections::BTreeMap<i64, Option<f64>> = Default::default();
    for (cli, origem, modelo, n, err, ent, sai, lido, grav) in &uso {
        chamadas += n;
        erros += err;
        let c = crate::ia::registro::custo(modelo, *ent, *sai, *lido, *grav);
        custo_usd = custo_usd.zip(c).map(|(a, b)| a + b);
        let o = por_origem_ia.entry(origem.clone()).or_insert((0, Some(0.0)));
        o.0 += n;
        o.1 = o.1.zip(c).map(|(a, b)| a + b);
        if let Some(cli) = cli {
            let e = custo_cli.entry(*cli).or_insert(Some(0.0));
            *e = e.zip(c).map(|(a, b)| a + b);
            if let Some(l) = por_cliente.get_mut(cli) {
                l.chamadas_ia += n;
            }
        }
    }
    for (cli, c) in &custo_cli {
        if let Some(l) = por_cliente.get_mut(cli) {
            l.custo_ia_reais = c.map(|c| arred(c * cfg.cotacao_dolar, 2));
        }
    }
    let correcoes = por_origem_ia.get("fechamento_correcao").map(|o| o.0).unwrap_or(0);
    let cnpjs = ids.len().max(1) as f64;
    let custo_reais = custo_usd.map(|c| c * cfg.cotacao_dolar);
    let custo_cnpj_mes = custo_reais.map(|c| c / cnpjs / meses.max(1.0 / 30.0));

    // leitura de planilhas
    let leitura: Vec<(String, i64)> = sqlx::query_as(
        "SELECT estado, COUNT(*) FROM importacoes WHERE escritorio_id = ? AND date(criada_em) BETWEEN ? AND ? GROUP BY estado",
    )
    .bind(escritorio)
    .bind(&de_s)
    .bind(&ate_s)
    .fetch_all(pool)
    .await?;

    // eventos e ocorrências
    let eventos: Vec<(String, i64)> = sqlx::query_as(
        "SELECT tipo, COUNT(*) FROM piloto_eventos WHERE escritorio_id = ? AND date(criado_em) BETWEEN ? AND ? GROUP BY tipo",
    )
    .bind(escritorio)
    .bind(&de_s)
    .bind(&ate_s)
    .fetch_all(pool)
    .await?;
    let ocorrencias: Vec<LinhaOcorrencia> = sqlx::query_as(
        "SELECT o.id, o.cliente_id, c.nome, o.competencia, o.tipo, o.descricao, o.registrada_por, o.registrada_em
         FROM piloto_ocorrencias o LEFT JOIN clientes c ON c.id = o.cliente_id
         WHERE o.escritorio_id = ? AND date(o.registrada_em) BETWEEN ? AND ? ORDER BY o.id DESC",
    )
    .bind(escritorio)
    .bind(&de_s)
    .bind(&ate_s)
    .fetch_all(pool)
    .await?;
    let numeros_errados = ocorrencias.iter().filter(|o| o.4 == "numero_errado_ao_cliente").count() as i64;

    // oportunidades decididas no período: R$ que o escritório levou ao cliente
    let decididas: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT decisao, natureza, valor_centavos FROM oportunidades_decisoes
         WHERE cliente_id IN (SELECT value FROM json_each(?)) AND date(decidida_em) BETWEEN ? AND ?",
    )
    .bind(&lista)
    .bind(&de_s)
    .bind(&ate_s)
    .fetch_all(pool)
    .await?;
    let soma_aceitas = |naturezas: &[&str]| -> f64 {
        decididas.iter().filter(|d| d.0 == "aceita" && naturezas.contains(&d.1.as_str())).map(|d| d.2).sum::<i64>() as f64 / 100.0
    };
    let oportunidades = json!({
        "aceitas": decididas.iter().filter(|d| d.0 == "aceita").count(),
        "descartadas": decididas.iter().filter(|d| d.0 == "descartada").count(),
        "economia_anual_reais": soma_aceitas(&["economia_anual", "economia_potencial"]),
        "pontual_reais": soma_aceitas(&["gasto_pontual"]),
        "imposto_reais": soma_aceitas(&["imposto_a_recuperar"]),
        "caixa_reais": soma_aceitas(&["caixa_a_recuperar"]),
        "risco_reais": soma_aceitas(&["risco"]),
    });

    let contagens = Contagens {
        base_minutos,
        minutos_declarados: minutos.clone(),
        revisados,
        sem_edicao,
        aprovadas,
        recusadas,
        custo_cnpj_mes_reais: custo_cnpj_mes,
        chamadas_ia: chamadas,
        numeros_errados,
    };
    let cs = criterios(&contagens, &cfg);
    let ver = veredito(&cs);
    let (fechamentos_mes, origem_fechamentos) = match cfg.fechamentos_mes {
        Some(f) => (f, "carteira"),
        None => (ids.len() as i64, "piloto"),
    };
    let cap = capacidade(&contagens, fechamentos_mes, origem_fechamentos, cfg.honorario_centavos.map(|h| h as f64 / 100.0));
    let preco_cliente = preco(&contagens, &cfg);
    let extrato = extrato(pool, ids, &de_s, &ate_s, cfg.mensalidade_centavos).await?;
    let arr2 = |v: Option<f64>| v.map(|v| arred(v, 2));
    let mapa = |v: Vec<(String, i64)>| v.into_iter().collect::<std::collections::BTreeMap<_, _>>();

    let corpo = json!({
        "periodo": {"de": de_s, "ate": ate_s, "dias": dias},
        "configuracao": cfg,
        "veredito": ver,
        "criterios": cs,
        "capacidade": cap,
        "preco": preco_cliente,
        "extrato": extrato,
        "minimo_amostras": MINIMO_AMOSTRAS,
        "fechamentos": {
            "gerados": gerados,
            "revisados": revisados,
            "sem_edicao": sem_edicao,
            "pct_sem_edicao": razao(sem_edicao, revisados),
            "minutos_declarados": {"n": minutos.len(), "mediana": arr2(mediana(&minutos)), "p75": arr2(percentil(&minutos, 0.75))},
            "horas_ate_revisao": {"n": horas.len(), "mediana": arr2(mediana(&horas)), "p75": arr2(percentil(&horas, 0.75)),
                                   "nota": "tempo corrido entre gerar e revisar, não esforço"},
        },
        "linha_de_base": {
            "minutos_por_fechamento": arr2(base_minutos),
            "registros": base.iter().map(|b| json!({"id": b.0, "cliente_id": b.1, "cliente": b.2, "minutos_por_fechamento": b.3,
                "competencia": b.4, "observacao": b.5, "registrada_em": b.6})).collect::<Vec<_>>(),
        },
        "propostas": {
            "total": propostas.len(),
            "aprovadas": aprovadas,
            "recusadas": recusadas,
            "falharam": est.get("falhou").copied().unwrap_or(0),
            "pendentes": est.get("pendente").copied().unwrap_or(0) + est.get("executando").copied().unwrap_or(0),
            "taxa_aprovacao": razao(aprovadas, aprovadas + recusadas),
            "horas_ate_decisao_mediana": arr2(mediana(&horas_decisao)),
            "por_tipo": tabela(&por_tipo),
            "por_origem": tabela(&por_origem),
        },
        "ia": {
            "chamadas": chamadas,
            "erros": erros,
            "correcoes_do_verificador": correcoes,
            "custo_usd": arr2(custo_usd),
            "custo_reais": arr2(custo_reais),
            "custo_por_cnpj_mes_reais": arr2(custo_cnpj_mes),
            "cnpjs": ids.len(),
            "por_origem": por_origem_ia.iter().map(|(k, (n, c))| json!({"origem": k, "chamadas": n, "custo_usd": arr2(*c)})).collect::<Vec<_>>(),
        },
        "oportunidades": oportunidades,
        "leitura": mapa(leitura),
        "eventos": mapa(eventos),
        "ocorrencias": ocorrencias.iter().map(|o| json!({"id": o.0, "cliente_id": o.1, "cliente": o.2, "competencia": o.3, "tipo": o.4,
            "descricao": o.5, "registrada_por": o.6, "registrada_em": o.7})).collect::<Vec<_>>(),
        "clientes": por_cliente.values().collect::<Vec<_>>(),
    });
    let linhas = por_cliente.into_values().collect();
    Ok((corpo, linhas))
}

/// Os clientes que entram na cobrança por cliente fechado: por competência, os fechamentos
/// revisados no período (o número oficial), e os clientes que ficam de fora, com o motivo.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CompetenciaExtrato {
    pub competencia: String,
    pub fechados: Vec<Value>,
    pub fora: Vec<Value>,
    /// Fechados × preço por cliente fechado, quando há preço nos parâmetros.
    pub total: Option<f64>,
}

pub async fn extrato(pool: &SqlitePool, ids: &[i64], de: &str, ate: &str, preco_centavos: Option<i64>) -> Result<Vec<CompetenciaExtrato>, sqlx::Error> {
    let lista = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    let revisados: Vec<(String, i64, String, Option<String>, String)> = sqlx::query_as(
        "SELECT f.competencia, f.cliente_id, c.nome, f.revisado_por, f.revisado_em FROM fechamentos f JOIN clientes c ON c.id = f.cliente_id
         WHERE f.cliente_id IN (SELECT value FROM json_each(?)) AND f.status = 'revisado' AND date(f.revisado_em) BETWEEN ? AND ?
         ORDER BY f.competencia DESC, c.nome",
    )
    .bind(&lista)
    .bind(de)
    .bind(ate)
    .fetch_all(pool)
    .await?;
    let competencias: Vec<String> = {
        let mut v: Vec<String> = revisados.iter().map(|r| r.0.clone()).collect();
        v.dedup();
        v
    };
    if competencias.is_empty() {
        return Ok(vec![]);
    }
    let nomes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE id IN (SELECT value FROM json_each(?)) ORDER BY nome")
        .bind(&lista)
        .fetch_all(pool)
        .await?;
    // situação dos fechamentos de cada cliente nessas competências, para dizer por que ficou de fora
    let todos: Vec<(String, i64, String)> = sqlx::query_as(
        "SELECT competencia, cliente_id, status FROM fechamentos
         WHERE cliente_id IN (SELECT value FROM json_each(?)) AND competencia IN (SELECT value FROM json_each(?))",
    )
    .bind(&lista)
    .bind(serde_json::to_string(&competencias).unwrap_or_else(|_| "[]".into()))
    .fetch_all(pool)
    .await?;
    Ok(competencias
        .into_iter()
        .map(|comp| {
            let fechados: Vec<Value> = revisados
                .iter()
                .filter(|r| r.0 == comp)
                .map(|r| json!({"cliente_id": r.1, "cliente": r.2, "revisado_por": r.3, "revisado_em": r.4}))
                .collect();
            let dentro: Vec<i64> = revisados.iter().filter(|r| r.0 == comp).map(|r| r.1).collect();
            let fora = nomes
                .iter()
                .filter(|(id, _)| !dentro.contains(id))
                .map(|(id, nome)| {
                    let motivo = match todos.iter().find(|t| t.0 == comp && t.1 == *id).map(|t| t.2.as_str()) {
                        Some("revisado") => "revisado fora do período",
                        Some(_) => "fechamento gerado, sem revisão",
                        None => "sem fechamento da competência",
                    };
                    json!({"cliente_id": id, "cliente": nome, "motivo": motivo})
                })
                .collect();
            let total = preco_centavos.map(|p| (p * fechados.len() as i64) as f64 / 100.0);
            CompetenciaExtrato { competencia: comp, fechados, fora, total }
        })
        .collect())
}

// ---------------------------------------------------------------- rotas

pub async fn rota_painel(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(p): Query<Periodo>) -> Result<Json<Value>, ErroApi> {
    let cfg = configuracao(&e.pool, u.escritorio_id).await?;
    let (de, ate) = periodo(&p, &cfg)?;
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    Ok(Json(painel(&e.pool, u.escritorio_id, &ids, de, ate).await?.0))
}

pub async fn rota_configurar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(c): Json<Configuracao>) -> Result<Json<Configuracao>, ErroApi> {
    validar_configuracao(&c)?;
    sqlx::query(
        "INSERT INTO piloto_configuracao (escritorio_id, inicio, mensalidade_centavos, cotacao_dolar, meta_queda_tempo, meta_sem_edicao, meta_aprovacao, meta_custo,
                                          fechamentos_mes, honorario_centavos, custo_hora_centavos, adicional_plataforma_centavos)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (escritorio_id) DO UPDATE SET inicio = excluded.inicio, mensalidade_centavos = excluded.mensalidade_centavos,
           cotacao_dolar = excluded.cotacao_dolar, meta_queda_tempo = excluded.meta_queda_tempo, meta_sem_edicao = excluded.meta_sem_edicao,
           meta_aprovacao = excluded.meta_aprovacao, meta_custo = excluded.meta_custo, fechamentos_mes = excluded.fechamentos_mes,
           honorario_centavos = excluded.honorario_centavos, custo_hora_centavos = excluded.custo_hora_centavos,
           adicional_plataforma_centavos = excluded.adicional_plataforma_centavos, atualizado_em = datetime('now')",
    )
    .bind(u.escritorio_id)
    .bind(&c.inicio)
    .bind(c.mensalidade_centavos)
    .bind(c.cotacao_dolar)
    .bind(c.meta_queda_tempo)
    .bind(c.meta_sem_edicao)
    .bind(c.meta_aprovacao)
    .bind(c.meta_custo)
    .bind(c.fechamentos_mes)
    .bind(c.honorario_centavos)
    .bind(c.custo_hora_centavos)
    .bind(c.adicional_plataforma_centavos)
    .execute(&e.pool)
    .await?;
    Ok(Json(configuracao(&e.pool, u.escritorio_id).await?))
}

async fn exigir_visivel(e: &AppEstado, u: &Usuario, cliente: Option<i64>) -> Result<(), ErroApi> {
    if let Some(c) = cliente
        && !acesso::clientes_visiveis(&e.pool, u).await?.contains(&c)
    {
        return Err(ErroApi::nao_encontrado("cliente não encontrado"));
    }
    Ok(())
}

fn competencia_valida(c: &Option<String>) -> Result<Option<String>, ErroApi> {
    match c.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        None => Ok(None),
        Some(c) if NaiveDate::parse_from_str(&format!("{c}-01"), "%Y-%m-%d").is_ok() && c.len() == 7 => Ok(Some(c.to_string())),
        Some(_) => Err(ErroApi::requisicao("competência no formato AAAA-MM")),
    }
}

fn texto(t: &Option<String>, limite: usize) -> Option<String> {
    t.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(|t| t.chars().take(limite).collect())
}

#[derive(Deserialize)]
pub struct NovaBase {
    pub cliente_id: Option<i64>,
    pub competencia: Option<String>,
    pub minutos_por_fechamento: i64,
    pub observacao: Option<String>,
}

pub async fn rota_base(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(b): Json<NovaBase>) -> Result<(StatusCode, Json<Value>), ErroApi> {
    if !(1..=6000).contains(&b.minutos_por_fechamento) {
        return Err(ErroApi::requisicao("minutos por fechamento entre 1 e 6000"));
    }
    exigir_visivel(&e, &u, b.cliente_id).await?;
    let competencia = competencia_valida(&b.competencia)?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO piloto_linha_de_base (escritorio_id, cliente_id, competencia, minutos_por_fechamento, observacao, registrada_por)
         VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(u.escritorio_id)
    .bind(b.cliente_id)
    .bind(competencia)
    .bind(b.minutos_por_fechamento)
    .bind(texto(&b.observacao, 500))
    .bind(&u.nome)
    .fetch_one(&e.pool)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id}))))
}

pub async fn rota_apagar_base(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<StatusCode, ErroApi> {
    let r = sqlx::query("DELETE FROM piloto_linha_de_base WHERE id = ? AND escritorio_id = ?").bind(id).bind(u.escritorio_id).execute(&e.pool).await?;
    if r.rows_affected() == 0 {
        return Err(ErroApi::nao_encontrado("registro não encontrado"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct NovaOcorrencia {
    pub cliente_id: Option<i64>,
    pub competencia: Option<String>,
    pub tipo: String,
    pub descricao: String,
}

/// Qualquer pessoa do escritório registra uma ocorrência: quem viu o erro avisa.
pub async fn rota_ocorrencia(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(o): Json<NovaOcorrencia>) -> Result<(StatusCode, Json<Value>), ErroApi> {
    if !TIPOS_OCORRENCIA.contains(&o.tipo.as_str()) {
        return Err(ErroApi::requisicao("tipo de ocorrência desconhecido"));
    }
    let Some(descricao) = texto(&Some(o.descricao), 2000) else {
        return Err(ErroApi::requisicao("descreva o que aconteceu"));
    };
    exigir_visivel(&e, &u, o.cliente_id).await?;
    let competencia = competencia_valida(&o.competencia)?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO piloto_ocorrencias (escritorio_id, cliente_id, competencia, tipo, descricao, registrada_por) VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(u.escritorio_id)
    .bind(o.cliente_id)
    .bind(competencia)
    .bind(&o.tipo)
    .bind(descricao)
    .bind(&u.nome)
    .fetch_one(&e.pool)
    .await?;
    if o.tipo == "numero_errado_ao_cliente" {
        tracing::warn!("piloto: número errado chegou ao cliente (escritório {}, ocorrência {id})", u.escritorio_id);
    }
    Ok((StatusCode::CREATED, Json(json!({"id": id}))))
}

#[derive(Deserialize)]
pub struct NovoEvento {
    pub tipo: String,
    pub cliente_id: Option<i64>,
    pub referencia: Option<String>,
}

pub async fn rota_evento(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(ev): Json<NovoEvento>) -> Result<StatusCode, ErroApi> {
    if !TIPOS_EVENTO.contains(&ev.tipo.as_str()) {
        return Err(ErroApi::requisicao("tipo de evento desconhecido"));
    }
    exigir_visivel(&e, &u, ev.cliente_id).await?;
    sqlx::query("INSERT INTO piloto_eventos (escritorio_id, cliente_id, usuario, tipo, referencia) VALUES (?, ?, ?, ?, ?)")
        .bind(u.escritorio_id)
        .bind(ev.cliente_id)
        .bind(&u.nome)
        .bind(&ev.tipo)
        .bind(texto(&ev.referencia, 200))
        .execute(&e.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn celula(v: &str) -> String {
    // planilhas executam células que começam com = + - @: neutraliza
    let v = if v.starts_with(['=', '+', '-', '@']) { format!("'{v}") } else { v.to_string() };
    if v.contains([';', '"', '\n']) { format!("\"{}\"", v.replace('"', "\"\"")) } else { v }
}

fn num(v: Option<f64>) -> String {
    v.map(|v| format!("{v:.2}").replace('.', ",")).unwrap_or_default()
}

/// Uma linha por cliente, em CSV (separador ";", vírgula decimal, para o Excel em português).
pub fn csv(linhas: &[LinhaCliente]) -> String {
    let mut s = String::from("\u{feff}cliente;fechamentos gerados;revisados;sem edição;minutos de revisão (mediana);mês zero (min);propostas aprovadas;propostas recusadas;chamadas da IA;custo da IA (R$)\n");
    for l in linhas {
        s.push_str(&[
            celula(&l.cliente),
            l.gerados.to_string(),
            l.revisados.to_string(),
            l.sem_edicao.to_string(),
            num(l.minutos_mediana),
            num(l.base_minutos),
            l.propostas_aprovadas.to_string(),
            l.propostas_recusadas.to_string(),
            l.chamadas_ia.to_string(),
            num(l.custo_ia_reais),
        ]
        .join(";"));
        s.push('\n');
    }
    s
}

pub async fn rota_exportar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(p): Query<Periodo>) -> Result<Response, ErroApi> {
    let cfg = configuracao(&e.pool, u.escritorio_id).await?;
    let (de, ate) = periodo(&p, &cfg)?;
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    let (_, linhas) = painel(&e.pool, u.escritorio_id, &ids, de, ate).await?;
    let nome = format!("attachment; filename=\"piloto-{de}-a-{ate}.csv\"");
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, nome)], csv(&linhas)).into_response())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mediana_e_percentil() {
        assert_eq!(mediana(&[]), None);
        assert_eq!(mediana(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(mediana(&[4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(percentil(&[10.0, 20.0, 30.0, 40.0, 50.0], 0.75), Some(40.0));
    }

    fn cheio() -> Contagens {
        Contagens {
            base_minutos: Some(100.0),
            minutos_declarados: vec![50.0, 55.0, 60.0, 40.0, 45.0],
            revisados: 10,
            sem_edicao: 7,
            aprovadas: 6,
            recusadas: 4,
            custo_cnpj_mes_reais: Some(20.0),
            chamadas_ia: 40,
            numeros_errados: 0,
        }
    }

    #[test]
    fn criterios_atingidos_dao_continuar() {
        let cfg = Configuracao { mensalidade_centavos: Some(50_000), ..Default::default() };
        let cs = criterios(&cheio(), &cfg);
        assert!(cs.iter().all(|c| c.situacao == "atingiu"), "{cs:#?}");
        assert_eq!(cs[0].valor, Some(0.5)); // mediana 50 min contra 100 no mês zero
        assert_eq!(veredito(&cs), "continuar");
    }

    #[test]
    fn sem_dados_nunca_vira_atingiu() {
        let cfg = Configuracao { mensalidade_centavos: Some(50_000), ..Default::default() };
        let c = Contagens { base_minutos: None, revisados: 3, sem_edicao: 3, ..cheio() };
        let cs = criterios(&c, &cfg);
        assert_eq!(cs[0].situacao, "sem_dados");
        assert_eq!(cs[1].situacao, "sem_dados");
        assert_eq!(veredito(&cs), "medindo");
        // sem mensalidade informada, custo fica sem dados
        assert_eq!(criterios(&cheio(), &Configuracao::default())[3].situacao, "sem_dados");
        // sem nenhuma chamada à IA, custo zero não conta como meta atingida
        assert_eq!(criterios(&Contagens { chamadas_ia: 0, ..cheio() }, &cfg)[3].situacao, "sem_dados");
    }

    #[test]
    fn numero_errado_para_o_piloto() {
        let cfg = Configuracao { mensalidade_centavos: Some(50_000), ..Default::default() };
        let cs = criterios(&Contagens { numeros_errados: 1, ..cheio() }, &cfg);
        assert_eq!(veredito(&cs), "parar");
    }

    #[test]
    fn abaixo_da_meta_pede_ajuste() {
        let cfg = Configuracao { mensalidade_centavos: Some(50_000), ..Default::default() };
        // 4 de 10 revisados sem edição (meta 60%)
        let cs = criterios(&Contagens { sem_edicao: 4, ..cheio() }, &cfg);
        assert_eq!(cs[1].situacao, "nao_atingiu");
        assert_eq!(veredito(&cs), "ajustar");
    }

    #[test]
    fn custo_da_ia_e_interno_e_nao_muda_o_veredito() {
        let cfg = Configuracao { mensalidade_centavos: Some(10_000), ..Default::default() };
        // custo R$ 20 contra mensalidade R$ 100 = 20% (meta < 10%): aparece, mas o escritório segue
        let cs = criterios(&cheio(), &cfg);
        assert_eq!(cs[3].id, "custo");
        assert!(cs[3].interno);
        assert_eq!(cs[3].situacao, "nao_atingiu");
        assert_eq!(cs.iter().filter(|c| c.interno).count(), 1);
        assert_eq!(veredito(&cs), "continuar");
        // sem mensalidade informada o custo fica sem dados e também não segura o veredito
        assert_eq!(veredito(&criterios(&cheio(), &Configuracao::default())), "continuar");
    }

    #[test]
    fn capacidade_converte_minutos_em_fechamentos_e_honorarios() {
        // mês zero 100 min; declarados 40, 45, 50, 55, 60 → mediana 50, p75 55
        let cap = capacidade(&cheio(), 40, "carteira", Some(800.0));
        assert_eq!(cap.situacao, "calculada", "{cap:#?}");
        assert_eq!(cap.minutos_com_ledvia, Some(50.0));
        assert_eq!(cap.minutos_conservador, Some(55.0));
        assert_eq!(cap.horas_equipe_mes, Some(66.7)); // 40 × 100 min = 4.000 min
        assert_eq!(cap.a_mais, Some(40)); // 4.000 ÷ 50 = 80 → 40 a mais
        assert_eq!(cap.a_mais_conservador, Some(32)); // 4.000 ÷ 55 = 72,7 → 72 → 32 a mais
        assert_eq!(cap.horas_livres_mes, Some(33.3)); // 40 × 50 min
        assert_eq!(cap.receita_mes, Some(32_000.0));
        assert_eq!(cap.receita_mes_conservadora, Some(25_600.0));
        assert!(cap.passos[2].contains("4.000 min ÷ 50 min = 80 fechamentos"), "{:?}", cap.passos);
        assert!(cap.passos[4].contains("40 × R$ 800,00 = R$ 32.000,00"), "{:?}", cap.passos);
        assert!(cap.passos.last().unwrap().contains("carteira inteira"));
        // sem honorário: fechamentos e horas, sem R$
        let sem_h = capacidade(&cheio(), 8, "piloto", None);
        assert_eq!((sem_h.a_mais, sem_h.receita_mes), (Some(8), None));
        assert!(sem_h.passos.last().unwrap().contains("os 8 clientes que estão na Ledvia"));
    }

    #[test]
    fn capacidade_sem_amostra_ou_sem_ganho_nao_inventa() {
        let sem_base = capacidade(&Contagens { base_minutos: None, ..cheio() }, 40, "carteira", Some(800.0));
        assert_eq!((sem_base.situacao, sem_base.a_mais, sem_base.receita_mes), ("sem_dados", None, None));
        let poucas = capacidade(&Contagens { minutos_declarados: vec![50.0, 50.0], ..cheio() }, 40, "carteira", None);
        assert_eq!(poucas.situacao, "sem_dados");
        assert_eq!(poucas.detalhe, "2 de 5 revisões com minutos declarados");
        let lenta = capacidade(&Contagens { base_minutos: Some(45.0), ..cheio() }, 40, "carteira", Some(800.0));
        assert_eq!((lenta.situacao, lenta.a_mais, lenta.receita_mes), ("sem_ganho", Some(0), None));
        let vazio = capacidade(&cheio(), 0, "piloto", None);
        assert_eq!(vazio.situacao, "sem_dados");
    }

    #[test]
    fn preco_pelo_tempo_poupado_com_teto_e_sobra() {
        // mês zero de 120 min; com a Ledvia, mediana de 60 e p75 de 70
        let c = Contagens { base_minutos: Some(120.0), minutos_declarados: vec![50.0, 55.0, 60.0, 70.0, 75.0], ..cheio() };
        let p75 = percentil(&c.minutos_declarados, 0.75).unwrap();
        assert_eq!(p75, 70.0);
        let cfg = |custo: Option<i64>, adicional: Option<i64>, preco: Option<i64>| Configuracao {
            custo_hora_centavos: custo,
            adicional_plataforma_centavos: adicional,
            mensalidade_centavos: preco,
            ..Configuracao::default()
        };
        // sem custo da hora: só as horas
        let p = preco(&c, &cfg(None, None, None));
        assert_eq!((p.situacao, p.horas_poupadas, p.valor_cliente), ("sem_dados", Some(1.0), None));
        assert!(p.detalhe.contains("custo da hora"));
        // 1 h poupada × R$ 90 = R$ 90 por cliente fechado
        let p = preco(&c, &cfg(Some(9000), None, None));
        assert_eq!((p.situacao, p.valor_cliente), ("calculado", Some(90.0)));
        // conservador: (120 − 70) min = 50 min ÷ 60 × R$ 90 = R$ 75
        assert_eq!((p.valor_conservador, p.teto), (Some(75.0), Some(75.0)), "{p:?}");
        assert!(p.passos.iter().any(|t| t.contains("120 − 70 = 50 min ÷ 60 × R$ 90,00 = R$ 75,00")), "{:?}", p.passos);
        // a plataforma cobra menos que o conservador: o teto é ela
        let p = preco(&c, &cfg(Some(9000), Some(2500), Some(2000)));
        assert_eq!(p.teto, Some(25.0));
        assert_eq!((p.avaliacao, p.sobra_cliente), (Some("dentro"), Some(70.0)));
        assert!(p.passos.iter().any(|t| t.contains("R$ 90,00 − R$ 20,00 = R$ 70,00 ficam com o escritório")), "{:?}", p.passos);
        assert_eq!(p.fechados, c.revisados);
        assert_eq!(p.total_periodo, Some(20.0 * c.revisados as f64));
        // acima de cada referência, na ordem do mais grave
        assert_eq!(preco(&c, &cfg(Some(9000), Some(2500), Some(3000))).avaliacao, Some("acima_da_plataforma"));
        assert_eq!(preco(&c, &cfg(Some(9000), None, Some(8900))).avaliacao, Some("acima_do_conservador"));
        let caro = preco(&c, &cfg(Some(9000), Some(20000), Some(10000)));
        assert_eq!((caro.avaliacao, caro.sobra_cliente), (Some("acima_do_valor"), Some(-10.0)));
        assert!(caro.passos.iter().any(|t| t.contains("passa do valor poupado")));
    }

    #[test]
    fn preco_sem_amostra_ou_sem_ganho_nao_inventa() {
        let cfg = Configuracao { custo_hora_centavos: Some(9000), mensalidade_centavos: Some(2000), ..Configuracao::default() };
        let sem_base = preco(&Contagens { base_minutos: None, ..cheio() }, &cfg);
        assert_eq!((sem_base.situacao, sem_base.valor_cliente), ("sem_dados", None));
        let poucas = preco(&Contagens { minutos_declarados: vec![50.0, 50.0], ..cheio() }, &cfg);
        assert_eq!(poucas.situacao, "sem_dados");
        let lenta = preco(&Contagens { base_minutos: Some(45.0), ..cheio() }, &cfg);
        assert_eq!((lenta.situacao, lenta.teto, lenta.sobra_cliente), ("sem_ganho", None, None));
        assert!(lenta.detalhe.contains("não há tempo poupado"));
    }

    #[test]
    fn numero_br_sem_zeros_sobrando() {
        assert_eq!(numero_br(4000.0, 0), "4.000");
        assert_eq!(numero_br(66.666, 1), "66,7");
        assert_eq!(numero_br(50.0, 1), "50");
        assert_eq!(numero_br(1234567.25, 2), "1.234.567,25");
        assert_eq!(numero_br(-0.01, 1), "0");
    }

    #[test]
    fn reais_no_formato_brasileiro() {
        assert_eq!(reais(0.0), "R$ 0,00");
        assert_eq!(reais(1234.5), "R$ 1.234,50");
        assert_eq!(reais(-1_000_000.0), "-R$ 1.000.000,00");
    }

    #[test]
    fn csv_neutraliza_formulas() {
        let l = LinhaCliente { cliente: "=HYPERLINK(\"x\")".into(), custo_ia_reais: Some(1.5), ..Default::default() };
        let s = csv(&[l]);
        assert!(s.contains("\"'=HYPERLINK(\"\"x\"\")\""), "{s}");
        assert!(s.contains(";1,50"));
    }
}
