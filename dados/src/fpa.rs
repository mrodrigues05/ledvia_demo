//! FP&A agêntico: leitura rápida de planejamento financeiro de um cliente.
//!
//! Entrega, para uma competência:
//! - **orçado x realizado** por grupo da DRE, com desvio e efeito (favorável/desfavorável);
//! - **projeção** de receita, despesa, resultado e caixa para os próximos meses;
//! - **indicadores** de FP&A (margem bruta, ponto de equilíbrio, prazos médios, runway);
//! - **insights** em português, priorizados, prontos para o contador ou para a IA explicar.
//!
//! Tudo é determinístico (SQL + aritmética): a IA nunca calcula, só explica.
//! Convenção: percentuais em FRAÇÃO (0,12 = 12%), como no resto da camada de dados.

use std::collections::HashMap;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::metricas::{dre_mes, linhas_dre};
use crate::util::{arred2, competencia_anterior, fim_do_mes, formatar_reais, intervalo, iso, parse_competencia};

/// Grupos que somam receita (os demais são despesa).
const GRUPOS_RECEITA: &[&str] = &["receita_bruta", "receitas_financeiras", "outras_receitas", "nao_classificado_receita"];
/// Meses usados na referência automática de orçamento e nas médias.
const JANELA: usize = 3;
/// Horizonte padrão da projeção, em meses.
pub const HORIZONTE: usize = 3;

fn e_receita(grupo: &str) -> bool {
    GRUPOS_RECEITA.contains(&grupo)
}

fn arred4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

fn fracao(parte: f64, total: f64) -> Option<f64> {
    (total.abs() >= 0.005).then(|| arred4(parte / total))
}

/// "2026-12" -> "dez/2026".
fn mes_curto(c: &str) -> String {
    const M: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    match parse_competencia(c) {
        Some((a, m)) => format!("{}/{a}", M[(m - 1) as usize]),
        None => c.to_string(),
    }
}

fn pct(f: f64) -> String {
    format!("{:.1}%", f * 100.0).replace('.', ",")
}

pub use crate::util::somar_meses;

// ---------------------------------------------------------------- tipos

#[derive(Debug, Clone, Serialize)]
pub struct LinhaOrcamento {
    pub grupo: String,
    pub rotulo: String,
    /// "receita" ou "despesa".
    pub natureza: &'static str,
    pub orcado: f64,
    pub realizado: f64,
    /// realizado − orçado.
    pub desvio: f64,
    pub desvio_pct: Option<f64>,
    /// "favoravel" | "desfavoravel" | "neutro" (|desvio| < 2% do orçado).
    pub efeito: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Totais {
    pub receita_orcada: f64,
    pub receita_realizada: f64,
    pub despesa_orcada: f64,
    pub despesa_realizada: f64,
    pub resultado_orcado: f64,
    pub resultado_realizado: f64,
    pub desvio_resultado: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PontoProjecao {
    pub competencia: String,
    /// false = realizado (histórico); true = projetado.
    pub projetado: bool,
    pub receita: f64,
    pub despesa: f64,
    pub resultado: f64,
    /// Faixa de incerteza do resultado (±), só nos meses projetados.
    pub faixa: f64,
    /// Saldo de caixa estimado ao fim do mês (quando há conta bancária).
    pub caixa: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Indicadores {
    pub margem_bruta: Option<f64>,
    pub margem_liquida: Option<f64>,
    /// Receita mensal necessária para resultado zero (média da janela).
    pub ponto_equilibrio: Option<f64>,
    /// Quanto a receita média está acima (+) ou abaixo (−) do ponto de equilíbrio.
    pub folga_equilibrio: Option<f64>,
    /// Prazo médio de recebimento, em dias.
    pub prazo_recebimento_dias: Option<f64>,
    /// Prazo médio de pagamento, em dias.
    pub prazo_pagamento_dias: Option<f64>,
    /// Receita dos últimos 3 meses contra os 3 anteriores.
    pub crescimento_receita_3m: Option<f64>,
    /// Saldo de caixa ao fim do mês (todas as contas).
    pub caixa: Option<f64>,
    /// Meses de caixa no ritmo de prejuízo médio da janela (só se houver prejuízo).
    pub runway_meses: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Insight {
    /// "critico" | "atencao" | "bom" | "neutro"
    pub tom: &'static str,
    pub titulo: String,
    pub texto: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LeituraFpa {
    pub competencia: String,
    /// "manual" (orçamento carregado) ou "referencia_automatica" (média dos 3 meses anteriores).
    pub orcamento_origem: &'static str,
    /// "fechamento_revisado" (DRE congelada pelo contador) ou "base" (dados atuais).
    pub realizado_origem: &'static str,
    pub orcado_vs_realizado: Vec<LinhaOrcamento>,
    pub totais: Totais,
    /// Até 6 meses de histórico seguidos do horizonte projetado.
    pub projecao: Vec<PontoProjecao>,
    pub metodo_projecao: String,
    /// true quando a projeção aplicou índices sazonais (24+ meses de histórico).
    pub sazonal: bool,
    pub indicadores: Indicadores,
    /// Leitura em um parágrafo (modo regras; a IA pode reescrever no chat).
    pub resumo: String,
    pub insights: Vec<Insight>,
    /// Tempo de cálculo no servidor, em milissegundos.
    pub calculado_em_ms: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LinhaOrcamentoEntrada {
    pub grupo: String,
    pub valor: f64,
}

// ---------------------------------------------------------------- orçamento

/// Grava (substitui) o orçamento de um mês. Grupos válidos: os da DRE.
pub async fn salvar_orcamento(
    pool: &SqlitePool,
    cliente_id: i64,
    competencia: &str,
    linhas: &[LinhaOrcamentoEntrada],
) -> Result<usize, String> {
    if parse_competencia(competencia).is_none() {
        return Err("competência inválida; use AAAA-MM".into());
    }
    let validos: Vec<&str> = linhas_dre().iter().map(|(g, _)| *g).collect();
    for l in linhas {
        if !validos.contains(&l.grupo.as_str()) {
            return Err(format!("grupo '{}' inválido; use um de: {}", l.grupo, validos.join(", ")));
        }
        if !l.valor.is_finite() || l.valor < 0.0 {
            return Err(format!("valor inválido para '{}': use número positivo", l.grupo));
        }
    }
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM orcamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    for l in linhas {
        sqlx::query("INSERT INTO orcamentos (cliente_id, competencia, grupo_dre, valor) VALUES (?, ?, ?, ?)")
            .bind(cliente_id)
            .bind(competencia)
            .bind(&l.grupo)
            .bind(arred2(l.valor))
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(linhas.len())
}

async fn orcamento_manual(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<HashMap<String, f64>, sqlx::Error> {
    let linhas: Vec<(String, f64)> = sqlx::query_as("SELECT grupo_dre, valor FROM orcamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_all(pool)
        .await?;
    Ok(linhas.into_iter().collect())
}

/// DRE por grupo somada numa janela de meses que TERMINA em `ate` (inclusive).
async fn dre_janela(pool: &SqlitePool, cliente_id: i64, ate: &str, meses: usize) -> Result<(HashMap<String, f64>, usize), sqlx::Error> {
    let mut soma: HashMap<String, f64> = HashMap::new();
    let mut com_dados = 0;
    for k in 0..meses as i32 {
        let Some(c) = somar_meses(ate, -k) else { continue };
        let linhas = dre_mes(pool, cliente_id, &c).await?;
        if !linhas.is_empty() {
            com_dados += 1;
        }
        for (g, v) in linhas {
            *soma.entry(g).or_default() += v;
        }
    }
    Ok((soma, com_dados))
}

// ---------------------------------------------------------------- projeção

/// Projeção explicável de uma série mensal: média móvel ponderada dos 3
/// últimos meses (pesos 3-2-1) + metade da tendência linear dos últimos 6.
/// A faixa é o desvio-padrão dos resíduos da tendência, crescente no horizonte.
fn projetar(serie: &[f64], horizonte: usize) -> Vec<(f64, f64)> {
    let n = serie.len();
    if n == 0 {
        return vec![(0.0, 0.0); horizonte];
    }
    let ult: Vec<f64> = serie.iter().rev().take(3).copied().collect();
    let pesos = [3.0, 2.0, 1.0];
    let base = ult.iter().zip(pesos).map(|(v, p)| v * p).sum::<f64>() / pesos[..ult.len()].iter().sum::<f64>();

    let janela: Vec<f64> = serie.iter().rev().take(6).rev().copied().collect();
    let m = janela.len() as f64;
    let (inclinacao, sigma) = if janela.len() >= 3 {
        let xm = (m - 1.0) / 2.0;
        let ym = janela.iter().sum::<f64>() / m;
        let sxy: f64 = janela.iter().enumerate().map(|(i, y)| (i as f64 - xm) * (y - ym)).sum();
        let sxx: f64 = (0..janela.len()).map(|i| (i as f64 - xm).powi(2)).sum();
        let b = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        let res: f64 = janela.iter().enumerate().map(|(i, y)| (y - (ym + b * (i as f64 - xm))).powi(2)).sum();
        (b, (res / (m - 2.0).max(1.0)).sqrt())
    } else {
        (0.0, 0.0)
    };
    (1..=horizonte)
        .map(|k| {
            let v = (base + 0.5 * inclinacao * k as f64).max(0.0);
            (arred2(v), arred2(sigma * (1.0 + 0.25 * k as f64)))
        })
        .collect()
}

async fn serie_mensal(pool: &SqlitePool, cliente_id: i64, ate: &str, meses: usize) -> Result<Vec<(String, f64, f64)>, sqlx::Error> {
    let inicio = somar_meses(ate, 1 - meses as i32).unwrap_or_default();
    // lê o agregado mensal mantido por gatilhos (migração 0011), não os lançamentos
    sqlx::query_as(
        "SELECT a.competencia,
                ROUND(COALESCE(SUM(CASE WHEN a.tipo = 'receita' THEN a.centavos END), 0) / 100.0, 2),
                ROUND(COALESCE(SUM(CASE WHEN a.tipo = 'despesa' THEN a.centavos END), 0) / 100.0, 2)
         FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0
           AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'
         GROUP BY a.competencia ORDER BY a.competencia",
    )
    .bind(cliente_id)
    .bind(&inicio)
    .bind(ate)
    .fetch_all(pool)
    .await
}

/// Saldo de caixa (todas as contas) no fim de cada mês de `meses` (em ordem
/// crescente); None sem conta bancária. Lê o extrato UMA vez: saldo até o
/// primeiro mês + líquido de cada mês, acumulado.
async fn saldos_fim_de_mes(pool: &SqlitePool, cliente_id: i64, meses: &[String]) -> Result<Vec<Option<f64>>, sqlx::Error> {
    let contas: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contas_bancarias WHERE cliente_id = ?")
        .bind(cliente_id)
        .fetch_one(pool)
        .await?;
    let (Some(primeiro), Some(ultimo)) = (meses.first(), meses.last()) else { return Ok(vec![]) };
    if contas == 0 {
        return Ok(vec![None; meses.len()]);
    }
    let (inicio, fim) = intervalo(primeiro, ultimo).unwrap_or_default();
    let base: f64 = sqlx::query_scalar(
        "SELECT (SELECT COALESCE(SUM(CAST(ROUND(saldo_inicial * 100) AS INTEGER)), 0) / 100.0 FROM contas_bancarias WHERE cliente_id = ?1)
              + (SELECT COALESCE(SUM(CASE WHEN tipo = 'credito' THEN CAST(ROUND(valor * 100) AS INTEGER) ELSE -CAST(ROUND(valor * 100) AS INTEGER) END), 0) / 100.0
                 FROM movimentos_bancarios WHERE cliente_id = ?1 AND data < ?2)",
    )
    .bind(cliente_id)
    .bind(&inicio)
    .fetch_one(pool)
    .await?;
    let liquidos: HashMap<String, f64> = sqlx::query_as::<_, (String, f64)>(
        "SELECT substr(data, 1, 7), SUM(CASE WHEN tipo = 'credito' THEN CAST(ROUND(valor * 100) AS INTEGER) ELSE -CAST(ROUND(valor * 100) AS INTEGER) END) / 100.0
         FROM movimentos_bancarios WHERE cliente_id = ? AND data >= ? AND data < ? GROUP BY 1",
    )
    .bind(cliente_id)
    .bind(&inicio)
    .bind(&fim)
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();
    // acumula mês a mês, inclusive meses sem movimento entre o primeiro e o último
    // acumula em centavos inteiros: 36 meses de soma não acumulam erro
    let centavos = |v: f64| (v * 100.0).round() as i64;
    let mut saldo = centavos(base);
    let mut por_mes: HashMap<String, f64> = HashMap::new();
    let mut c = primeiro.clone();
    while c <= *ultimo {
        saldo += liquidos.get(&c).copied().map(centavos).unwrap_or(0);
        por_mes.insert(c.clone(), saldo as f64 / 100.0);
        match somar_meses(&c, 1) {
            Some(prox) => c = prox,
            None => break,
        }
    }
    Ok(meses.iter().map(|m| por_mes.get(m).copied()).collect())
}

/// Títulos em aberto na data (competência até a data, não pagos até ela).
/// Duas partes indexadas por (cliente, data_pagamento): não pagos + pagos depois.
async fn em_aberto(pool: &SqlitePool, cliente_id: i64, tipo: &str, data: &str) -> Result<f64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(CAST(ROUND(valor * 100) AS INTEGER)), 0) / 100.0 FROM (
            SELECT valor FROM lancamentos WHERE cliente_id = ?1 AND data_pagamento IS NULL
              AND tipo = ?2 AND status <> 'cancelado' AND data_competencia <= ?3
            UNION ALL
            SELECT valor FROM lancamentos WHERE cliente_id = ?1 AND data_pagamento > ?3
              AND tipo = ?2 AND status <> 'cancelado' AND data_competencia <= ?3)",
    )
    .bind(cliente_id)
    .bind(tipo)
    .bind(data)
    .fetch_one(pool)
    .await
}

/// Índices sazonais por mês do calendário (1..=12): média do mês ÷ média geral.
/// Só com 24+ meses na série (cada mês visto ao menos duas vezes) e média positiva.
fn indices_sazonais(serie: &[(String, f64)]) -> Option<[f64; 12]> {
    if serie.len() < 24 {
        return None;
    }
    let media = serie.iter().map(|x| x.1).sum::<f64>() / serie.len() as f64;
    if media <= 0.0 {
        return None;
    }
    let mut soma = [0.0; 12];
    let mut n = [0usize; 12];
    for (c, v) in serie {
        let (_, m) = parse_competencia(c)?;
        soma[(m - 1) as usize] += v;
        n[(m - 1) as usize] += 1;
    }
    if n.iter().any(|k| *k < 2) {
        return None;
    }
    let mut idx = [1.0; 12];
    for i in 0..12 {
        let f = soma[i] / n[i] as f64 / media;
        idx[i] = if f > 0.05 { f } else { 1.0 };
    }
    Some(idx)
}

/// Projeção com sazonalidade quando há histórico (24+ meses): dessazonaliza,
/// projeta os últimos 12 com `projetar` e reaplica o índice do mês projetado.
/// Sem histórico suficiente, é a projeção simples. Devolve (pontos, usou_sazonalidade).
fn projetar_sazonal(serie: &[(String, f64)], competencia: &str, horizonte: usize) -> (Vec<(f64, f64)>, bool) {
    let ultimos: Vec<&(String, f64)> = serie.iter().rev().take(12).rev().collect();
    let Some(idx) = indices_sazonais(serie) else {
        return (projetar(&ultimos.iter().map(|x| x.1).collect::<Vec<_>>(), horizonte), false);
    };
    let mes = |c: &str| parse_competencia(c).map(|(_, m)| (m - 1) as usize).unwrap_or(0);
    let dessaz: Vec<f64> = ultimos.iter().map(|(c, v)| v / idx[mes(c)]).collect();
    let base = projetar(&dessaz, horizonte);
    let pontos = base
        .into_iter()
        .enumerate()
        .map(|(k, (v, f))| {
            let i = idx[mes(&somar_meses(competencia, k as i32 + 1).unwrap_or_default())];
            (arred2(v * i), arred2(f * i))
        })
        .collect();
    (pontos, true)
}

/// DRE congelada do fechamento revisado do mês, se houver.
pub async fn realizado_revisado(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<HashMap<String, f64>>, sqlx::Error> {
    let metricas: Option<String> =
        sqlx::query_scalar("SELECT metricas FROM fechamentos WHERE cliente_id = ? AND competencia = ? AND status = 'revisado'")
            .bind(cliente_id)
            .bind(competencia)
            .fetch_optional(pool)
            .await?;
    let Some(m) = metricas.and_then(|m| serde_json::from_str::<serde_json::Value>(&m).ok()) else { return Ok(None) };
    let mapa: HashMap<String, f64> = m["dre"]
        .as_array()
        .map(|linhas| {
            linhas
                .iter()
                .filter_map(|l| Some((l["grupo"].as_str()?.to_string(), l["valor"].as_f64()?)))
                .filter(|(_, v)| *v != 0.0)
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(mapa))
}

// ---------------------------------------------------------------- orçamento por planilha

/// Uma linha de orçamento lida da planilha.
#[derive(Debug, Clone, Serialize)]
pub struct LinhaImportada {
    pub competencia: String,
    pub grupo: String,
    pub valor: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResultadoImportacao {
    pub meses: Vec<String>,
    pub linhas: usize,
}

/// "2027-01", "01/2027", "1/27", "jan/2027", "janeiro 2027", "2027-01-01" → "2027-01".
fn competencia_flexivel(s: &str) -> Option<String> {
    let bruto = s.trim();
    if bruto.len() >= 7 && bruto.is_char_boundary(7) && parse_competencia(&bruto[..7]).is_some() {
        return Some(bruto[..7].to_string());
    }
    const M: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    // normalizar_texto troca pontuação por espaço: "01/2027" → "01 2027"
    let t = crate::util::normalizar_texto(bruto);
    let partes: Vec<&str> = t.split(' ').filter(|p| !p.is_empty()).collect();
    let (m, a) = match partes[..] {
        [a, m, ..] if a.len() == 4 && a.chars().all(|c| c.is_ascii_digit()) => (m, a),
        [m, a] => (m, a),
        _ => return None,
    };
    let mes: u32 = match m.parse::<u32>() {
        Ok(n) => n,
        Err(_) => M.iter().position(|x| m.starts_with(x))? as u32 + 1,
    };
    let mut ano: i32 = a.parse().ok()?;
    if ano < 100 {
        ano += 2000;
    }
    let c = format!("{ano:04}-{mes:02}");
    parse_competencia(&c).map(|_| c)
}

/// Grupo da DRE pelo id ou pelo rótulo (sem acento, sem caixa), com sinônimos comuns.
fn grupo_flexivel(s: &str) -> Option<&'static str> {
    let t = crate::util::normalizar_texto(s).replace(['_', '-'], " ");
    let t = t.trim();
    for (g, r) in linhas_dre() {
        if t == g.replace('_', " ") || t == crate::util::normalizar_texto(r) {
            return Some(g);
        }
    }
    let sinonimos: &[(&str, &str)] = &[
        ("receita", "receita_bruta"),
        ("faturamento", "receita_bruta"),
        ("vendas", "receita_bruta"),
        ("deducoes", "deducoes"),
        ("impostos sobre vendas", "deducoes"),
        ("cmv", "custos"),
        ("csp", "custos"),
        ("custo", "custos"),
        ("despesas", "despesas_operacionais"),
        ("despesas administrativas", "despesas_operacionais"),
        ("irpj", "impostos_sobre_lucro"),
        ("irpj e csll", "impostos_sobre_lucro"),
    ];
    sinonimos.iter().find(|(k, _)| t == *k).map(|(_, g)| *g)
}

/// Lê o orçamento de uma planilha (linhas já separadas em células). Aceita dois formatos:
/// - longo: colunas competência, grupo, valor (em qualquer ordem, com cabeçalho);
/// - largo: primeira coluna o grupo, demais colunas um mês cada (cabeçalho com os meses).
pub fn ler_orcamento(linhas: &[Vec<String>]) -> Result<Vec<LinhaImportada>, String> {
    let mut it = linhas.iter().filter(|l| l.iter().any(|c| !c.trim().is_empty()));
    let cab = it.next().ok_or("planilha vazia")?;
    let cabn: Vec<String> = cab.iter().map(|c| crate::util::normalizar_texto(c)).collect();
    let achar = |nomes: &[&str]| cabn.iter().position(|c| nomes.iter().any(|n| c.starts_with(n)));
    let mut saida = Vec::new();
    let mut erros = Vec::new();
    let valor = |s: &str, onde: String, erros: &mut Vec<String>| -> Option<f64> {
        if s.trim().is_empty() {
            return None;
        }
        match crate::util::parse_valor(s) {
            Some(v) if v.is_finite() && v >= 0.0 => Some(v),
            _ => {
                erros.push(format!("{onde}: valor '{s}' inválido"));
                None
            }
        }
    };
    if let (Some(ic), Some(ig), Some(iv)) = (achar(&["competencia", "mes", "periodo"]), achar(&["grupo", "conta", "linha"]), achar(&["valor", "orcado", "orcamento"])) {
        for (n, l) in it.enumerate() {
            let cel = |i: usize| l.get(i).map(String::as_str).unwrap_or("");
            let onde = format!("linha {}", n + 2);
            let Some(c) = competencia_flexivel(cel(ic)) else {
                erros.push(format!("{onde}: competência '{}' inválida", cel(ic)));
                continue;
            };
            let Some(g) = grupo_flexivel(cel(ig)) else {
                erros.push(format!("{onde}: grupo '{}' não reconhecido", cel(ig)));
                continue;
            };
            if let Some(v) = valor(cel(iv), onde, &mut erros) {
                saida.push(LinhaImportada { competencia: c, grupo: g.to_string(), valor: v });
            }
        }
    } else {
        let meses: Vec<(usize, String)> = cab.iter().enumerate().skip(1).filter_map(|(i, c)| Some((i, competencia_flexivel(c)?))).collect();
        if meses.is_empty() {
            return Err("cabeçalho não reconhecido: use as colunas competência, grupo e valor, ou o grupo na primeira coluna e um mês por coluna (ex.: 2027-01)".into());
        }
        for (n, l) in it.enumerate() {
            let nome = l.first().map(String::as_str).unwrap_or("");
            let Some(g) = grupo_flexivel(nome) else {
                if !crate::util::normalizar_texto(nome).starts_with("total") && !nome.trim().is_empty() {
                    erros.push(format!("linha {}: grupo '{nome}' não reconhecido", n + 2));
                }
                continue;
            };
            for (i, c) in &meses {
                let onde = format!("linha {}, {c}", n + 2);
                if let Some(v) = valor(l.get(*i).map(String::as_str).unwrap_or(""), onde, &mut erros) {
                    saida.push(LinhaImportada { competencia: c.clone(), grupo: g.to_string(), valor: v });
                }
            }
        }
    }
    if !erros.is_empty() {
        let mais = if erros.len() > 5 { format!(" (e mais {})", erros.len() - 5) } else { String::new() };
        return Err(format!("{}{mais}", erros.into_iter().take(5).collect::<Vec<_>>().join("; ")));
    }
    if saida.is_empty() {
        return Err("nenhum valor de orçamento encontrado".into());
    }
    Ok(saida)
}

/// Grava o orçamento importado: cada mês presente na planilha é substituído;
/// grupos repetidos no mesmo mês são somados.
pub async fn importar_orcamento(pool: &SqlitePool, cliente_id: i64, linhas: &[LinhaImportada]) -> Result<ResultadoImportacao, String> {
    let mut por_mes: std::collections::BTreeMap<String, HashMap<String, f64>> = Default::default();
    for l in linhas {
        *por_mes.entry(l.competencia.clone()).or_default().entry(l.grupo.clone()).or_default() += l.valor;
    }
    let mut total = 0;
    for (c, grupos) in &por_mes {
        let entrada: Vec<LinhaOrcamentoEntrada> = grupos.iter().map(|(g, v)| LinhaOrcamentoEntrada { grupo: g.clone(), valor: *v }).collect();
        total += salvar_orcamento(pool, cliente_id, c, &entrada).await?;
    }
    Ok(ResultadoImportacao { meses: por_mes.into_keys().collect(), linhas: total })
}

// ---------------------------------------------------------------- leitura

/// Leitura completa de FP&A para o mês `competencia`.
pub async fn leitura(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<LeituraFpa, sqlx::Error> {
    let inicio = Instant::now();
    let fim = fim_do_mes(competencia).map(iso).unwrap_or_default();

    // 1. orçado x realizado
    let (realizado, realizado_origem) = match realizado_revisado(pool, cliente_id, competencia).await? {
        Some(r) => (r, "fechamento_revisado"),
        None => (dre_mes(pool, cliente_id, competencia).await?.into_iter().collect::<HashMap<_, _>>(), "base"),
    };
    let manual = orcamento_manual(pool, cliente_id, competencia).await?;
    let (orcado, origem) = if manual.is_empty() {
        let anterior = competencia_anterior(competencia).unwrap_or_default();
        let (soma, meses) = dre_janela(pool, cliente_id, &anterior, JANELA).await?;
        let div = meses.max(1) as f64;
        (soma.into_iter().map(|(g, v)| (g, arred2(v / div))).collect::<HashMap<_, _>>(), "referencia_automatica")
    } else {
        (manual, "manual")
    };
    let mut linhas = Vec::new();
    for (g, rotulo) in linhas_dre() {
        let (o, r) = (orcado.get(g).copied().unwrap_or(0.0), realizado.get(g).copied().unwrap_or(0.0));
        if o == 0.0 && r == 0.0 {
            continue;
        }
        let desvio = arred2(r - o);
        let desvio_pct = fracao(desvio, o);
        let receita = e_receita(g);
        let efeito = match desvio_pct {
            Some(p) if p.abs() < 0.02 => "neutro",
            _ if desvio.abs() < 0.005 => "neutro",
            _ if (desvio > 0.0) == receita => "favoravel",
            _ => "desfavoravel",
        };
        linhas.push(LinhaOrcamento {
            grupo: g.to_string(),
            rotulo: rotulo.to_string(),
            natureza: if receita { "receita" } else { "despesa" },
            orcado: arred2(o),
            realizado: arred2(r),
            desvio,
            desvio_pct,
            efeito,
        });
    }
    let soma = |rec: bool, f: fn(&LinhaOrcamento) -> f64| arred2(linhas.iter().filter(|l| (l.natureza == "receita") == rec).map(f).sum());
    let (ro, rr) = (soma(true, |l| l.orcado), soma(true, |l| l.realizado));
    let (dor, dr) = (soma(false, |l| l.orcado), soma(false, |l| l.realizado));
    let totais = Totais {
        receita_orcada: ro,
        receita_realizada: rr,
        despesa_orcada: dor,
        despesa_realizada: dr,
        resultado_orcado: arred2(ro - dor),
        resultado_realizado: arred2(rr - dr),
        desvio_resultado: arred2((rr - dr) - (ro - dor)),
    };

    // 2. projeção
    let longa = serie_mensal(pool, cliente_id, competencia, 36).await?;
    let serie: Vec<(String, f64, f64)> = longa.iter().rev().take(12).rev().cloned().collect();
    let receitas: Vec<f64> = serie.iter().map(|s| s.1).collect();
    let despesas: Vec<f64> = serie.iter().map(|s| s.2).collect();
    let rec_longa: Vec<(String, f64)> = longa.iter().map(|s| (s.0.clone(), s.1)).collect();
    let des_longa: Vec<(String, f64)> = longa.iter().map(|s| (s.0.clone(), s.2)).collect();
    let res_longa: Vec<(String, f64)> = longa.iter().map(|s| (s.0.clone(), s.1 - s.2)).collect();
    let (pr, sazonal) = projetar_sazonal(&rec_longa, competencia, HORIZONTE);
    let (pd, _) = projetar_sazonal(&des_longa, competencia, HORIZONTE);
    // A faixa vem da própria série do resultado: receita e despesa andam juntas,
    // e somar as incertezas das duas como independentes a exageraria.
    let pres = projetar(&res_longa.iter().rev().take(12).rev().map(|x| x.1).collect::<Vec<_>>(), HORIZONTE);
    let historico: Vec<&(String, f64, f64)> = serie.iter().rev().take(6).rev().collect();
    let mut meses_caixa: Vec<String> = historico.iter().map(|h| h.0.clone()).collect();
    if meses_caixa.last().map(String::as_str) != Some(competencia) {
        meses_caixa.push(competencia.to_string());
    }
    let saldos = saldos_fim_de_mes(pool, cliente_id, &meses_caixa).await?;
    let caixa_atual = saldos.last().copied().flatten();
    let mut projecao = Vec::new();
    for ((c, r, d), caixa) in historico.into_iter().zip(saldos.iter().copied()) {
        projecao.push(PontoProjecao { competencia: c.clone(), projetado: false, receita: *r, despesa: *d, resultado: arred2(r - d), faixa: 0.0, caixa });
    }
    let mut caixa_proj = caixa_atual;
    for k in 0..HORIZONTE {
        let (r, _) = pr[k];
        let (d, _) = pd[k];
        let resultado = arred2(r - d);
        caixa_proj = caixa_proj.map(|c| arred2(c + resultado));
        projecao.push(PontoProjecao {
            competencia: somar_meses(competencia, k as i32 + 1).unwrap_or_default(),
            projetado: true,
            receita: r,
            despesa: d,
            resultado,
            faixa: pres[k].1,
            caixa: caixa_proj,
        });
    }

    // 3. indicadores (janela de 3 meses terminando no mês analisado)
    let (jan, meses_jan) = dre_janela(pool, cliente_id, competencia, JANELA).await?;
    let v = |g: &str| jan.get(g).copied().unwrap_or(0.0) / meses_jan.max(1) as f64;
    let (rb, ded, cus) = (v("receita_bruta"), v("deducoes"), v("custos"));
    let fixas = v("despesas_operacionais") + v("despesas_financeiras") + v("outras_despesas") + v("nao_classificado_despesa");
    let rl = rb - ded;
    let mc = fracao(rb - ded - cus, rb);
    let ponto_equilibrio = mc.filter(|m| *m > 0.0).map(|m| arred2(fixas / m));
    let receita_media = receitas.iter().rev().take(3).sum::<f64>() / receitas.len().clamp(1, 3) as f64;
    let despesa_media = despesas.iter().rev().take(3).sum::<f64>() / despesas.len().clamp(1, 3) as f64;
    let resultado_medio = receita_media - despesa_media;
    let a_receber = em_aberto(pool, cliente_id, "receita", &fim).await?;
    let a_pagar = em_aberto(pool, cliente_id, "despesa", &fim).await?;
    let crescimento = if receitas.len() >= 6 {
        let (u, a): (f64, f64) = (receitas[receitas.len() - 3..].iter().sum(), receitas[receitas.len() - 6..receitas.len() - 3].iter().sum());
        fracao(u - a, a)
    } else {
        None
    };
    let indicadores = Indicadores {
        margem_bruta: fracao(rl - cus, rl),
        margem_liquida: fracao(totais.resultado_realizado, totais.receita_realizada),
        ponto_equilibrio,
        folga_equilibrio: ponto_equilibrio.and_then(|pe| fracao(rb - pe, pe)),
        prazo_recebimento_dias: (receita_media > 0.0).then(|| (a_receber / (receita_media / 30.0)).round()),
        prazo_pagamento_dias: (despesa_media > 0.0).then(|| (a_pagar / (despesa_media / 30.0)).round()),
        crescimento_receita_3m: crescimento,
        caixa: caixa_atual,
        runway_meses: match caixa_atual {
            Some(c) if resultado_medio < 0.0 && c > 0.0 => Some((c / -resultado_medio * 10.0).round() / 10.0),
            _ => None,
        },
    };

    // 4. insights
    let insights = gerar_insights(&linhas, &totais, &projecao, &indicadores, origem);
    let resumo = insights.iter().take(3).map(|i| i.texto.as_str()).collect::<Vec<_>>().join(" ");

    Ok(LeituraFpa {
        competencia: competencia.to_string(),
        orcamento_origem: origem,
        realizado_origem,
        orcado_vs_realizado: linhas,
        totais,
        projecao,
        metodo_projecao: format!(
            "Média móvel ponderada dos 3 últimos meses (pesos 3-2-1) somada a metade da tendência linear dos últimos 6; \
             faixa = desvio-padrão dos resíduos da série de resultado, crescente no horizonte. Caixa projetado = saldo atual + resultado projetado.{}",
            if sazonal {
                " Com 24+ meses de histórico, a série é dessazonalizada (índice de cada mês = média do mês ÷ média geral) \
                 antes da projeção e o índice do mês projetado é reaplicado."
            } else {
                ""
            }
        ),
        sazonal,
        indicadores,
        resumo,
        insights,
        calculado_em_ms: (inicio.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0,
    })
}

fn gerar_insights(linhas: &[LinhaOrcamento], t: &Totais, proj: &[PontoProjecao], ind: &Indicadores, origem: &str) -> Vec<Insight> {
    let mut v = Vec::new();
    let base = if origem == "manual" { "do orçado" } else { "da média dos 3 meses anteriores" };

    // resultado x orçado
    let d = t.desvio_resultado;
    v.push(Insight {
        tom: if d < -0.005 { if t.resultado_realizado < 0.0 { "critico" } else { "atencao" } } else { "bom" },
        titulo: "Resultado x orçado".into(),
        texto: format!(
            "O resultado do mês foi {}, {} {} {base} ({}).",
            formatar_reais(t.resultado_realizado),
            formatar_reais(d.abs()),
            if d >= 0.0 { "acima" } else { "abaixo" },
            formatar_reais(t.resultado_orcado)
        ),
    });

    // maior desvio desfavorável
    if let Some(l) = linhas
        .iter()
        .filter(|l| l.efeito == "desfavoravel")
        .max_by(|a, b| a.desvio.abs().total_cmp(&b.desvio.abs()))
    {
        let quanto = l.desvio_pct.map(|p| format!(" ({}{})", if p > 0.0 { "+" } else { "" }, pct(p))).unwrap_or_default();
        v.push(Insight {
            tom: "atencao",
            titulo: format!("Maior desvio: {}", l.rotulo),
            texto: format!(
                "{}: {} realizado contra {} esperado{quanto}. É o principal fator do desvio.",
                l.rotulo,
                formatar_reais(l.realizado),
                formatar_reais(l.orcado)
            ),
        });
    }

    // caixa / runway
    if let Some(c) = ind.caixa.filter(|c| *c < 0.0) {
        v.push(Insight {
            tom: "critico",
            titulo: "Saldo bancário negativo".into(),
            texto: format!(
                "O saldo bancário calculado no fim do mês é {}. Ou a empresa usa limite (cheque especial, conta garantida), \
                 ou faltam extratos ou o saldo inicial de alguma conta: confirme antes de confiar na projeção de caixa.",
                formatar_reais(c)
            ),
        });
    }
    if let Some(r) = ind.runway_meses {
        v.push(Insight {
            tom: if r < 6.0 { "critico" } else { "atencao" },
            titulo: "Fôlego de caixa".into(),
            texto: format!(
                "No ritmo de prejuízo dos últimos 3 meses, o caixa atual ({}) cobre cerca de {} meses.",
                formatar_reais(ind.caixa.unwrap_or(0.0)),
                format!("{r:.1}").replace('.', ",")
            ),
        });
    }

    // projeção
    let futuros: Vec<&PontoProjecao> = proj.iter().filter(|p| p.projetado).collect();
    if !futuros.is_empty() {
        let media = futuros.iter().map(|p| p.resultado).sum::<f64>() / futuros.len() as f64;
        let caixa_fim = futuros.last().and_then(|p| p.caixa);
        let caixa_txt = caixa_fim.map(|c| format!(" O caixa projetado ao fim do período é {}.", formatar_reais(c))).unwrap_or_default();
        v.push(Insight {
            tom: if media < 0.0 { "atencao" } else { "neutro" },
            titulo: format!("Projeção para os próximos {} meses", futuros.len()),
            texto: format!(
                "Mantido o ritmo recente, o resultado projetado é de {} por mês em média ({} a {}).{caixa_txt}",
                formatar_reais(arred2(media)),
                futuros.first().map(|p| mes_curto(&p.competencia)).unwrap_or_default(),
                futuros.last().map(|p| mes_curto(&p.competencia)).unwrap_or_default()
            ),
        });
    }

    // ponto de equilíbrio
    if let (Some(pe), Some(f)) = (ind.ponto_equilibrio, ind.folga_equilibrio) {
        v.push(Insight {
            tom: if f < 0.0 { "critico" } else if f < 0.10 { "atencao" } else { "bom" },
            titulo: "Ponto de equilíbrio".into(),
            texto: if f < 0.0 {
                format!("Na média dos últimos 3 meses, a receita está {} abaixo do ponto de equilíbrio ({} por mês).", pct(-f), formatar_reais(pe))
            } else {
                format!("Na média dos últimos 3 meses, a receita está {} acima do ponto de equilíbrio ({} por mês).", pct(f), formatar_reais(pe))
            },
        });
    }

    // prazos
    if let (Some(pmr), Some(pmp)) = (ind.prazo_recebimento_dias, ind.prazo_pagamento_dias)
        && pmr > pmp + 10.0
    {
        v.push(Insight {
            tom: "atencao",
            titulo: "Prazos".into(),
            texto: format!(
                "A empresa recebe em {pmr:.0} dias e paga em {pmp:.0}: financia os clientes por {:.0} dias, o que pressiona o caixa.",
                pmr - pmp
            ),
        });
    }

    // ordem: crítico, atenção, bom, neutro (estável dentro do tom)
    let peso = |t: &str| match t {
        "critico" => 0,
        "atencao" => 1,
        "bom" => 2,
        _ => 3,
    };
    v.sort_by_key(|i| peso(i.tom));
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mes_por_extenso_curto() {
        assert_eq!(mes_curto("2026-12"), "dez/2026");
        assert_eq!(mes_curto("xx"), "xx");
    }

    #[test]
    fn somar_meses_cruza_ano() {
        assert_eq!(somar_meses("2026-11", 2).as_deref(), Some("2027-01"));
        assert_eq!(somar_meses("2026-01", -1).as_deref(), Some("2025-12"));
        assert_eq!(somar_meses("2026-05", 0).as_deref(), Some("2026-05"));
    }

    #[test]
    fn projecao_estavel_e_tendencia() {
        // série constante: projeção igual, faixa zero
        let p = projetar(&[100.0; 6], 3);
        assert!(p.iter().all(|(v, f)| (*v - 100.0).abs() < 1e-9 && f.abs() < 1e-9));
        // série crescente: projeção cresce
        let p = projetar(&[100.0, 110.0, 120.0, 130.0, 140.0, 150.0], 3);
        assert!(p[0].0 < p[1].0 && p[1].0 < p[2].0);
        // nunca negativa; sem histórico, zero
        assert!(projetar(&[10.0, 5.0, 0.0, 0.0, 0.0, 0.0], 3).iter().all(|(v, _)| *v >= 0.0));
        assert_eq!(projetar(&[], 2), vec![(0.0, 0.0), (0.0, 0.0)]);
    }

    #[test]
    fn sazonalidade_com_dois_anos() {
        // dezembro vale o dobro nos dois anos: a projeção de dezembro também
        let mut serie = Vec::new();
        for ano in [2024, 2025] {
            for m in 1..=12 {
                serie.push((format!("{ano}-{m:02}"), if m == 12 { 200.0 } else { 100.0 }));
            }
        }
        let (p, sazonal) = projetar_sazonal(&serie, "2025-11", 3);
        // a série termina em 2025-12, mas a projeção começa no mês seguinte à competência pedida
        assert!(sazonal);
        assert!(p[0].0 > p[1].0 * 1.5, "dezembro projetado acima de janeiro: {p:?}");
        // com menos de 24 meses, sem sazonalidade
        let (_, s2) = projetar_sazonal(&serie[..20], "2025-08", 3);
        assert!(!s2);
    }

    #[test]
    fn orcamento_em_planilha_longa_e_larga() {
        let cel = |v: &[&[&str]]| v.iter().map(|l| l.iter().map(|c| c.to_string()).collect()).collect::<Vec<Vec<String>>>();
        let longa = ler_orcamento(&cel(&[
            &["Competência", "Grupo", "Valor"],
            &["01/2027", "Receita bruta", "100.000,00"],
            &["jan/27", "CMV", "40.000"],
            &["2027-02", "despesas_operacionais", "12.500,50"],
        ]))
        .unwrap();
        assert_eq!(longa.len(), 3);
        assert_eq!(longa[0].competencia, "2027-01");
        assert_eq!(longa[1].grupo, "custos");
        assert_eq!(longa[2].valor, 12500.5);

        let larga = ler_orcamento(&cel(&[
            &["Grupo", "jan/2027", "fev/2027"],
            &["Faturamento", "100.000", "110.000"],
            &["Despesas operacionais", "30.000", ""],
            &["Total", "130.000", "110.000"],
        ]))
        .unwrap();
        assert_eq!(larga.len(), 3);
        assert!(larga.iter().any(|l| l.competencia == "2027-02" && l.grupo == "receita_bruta" && l.valor == 110000.0));

        let erro = ler_orcamento(&cel(&[&["Competência", "Grupo", "Valor"], &["13/2027", "Receita", "1"], &["01/2027", "Xpto", "1"]])).unwrap_err();
        assert!(erro.contains("linha 2") && erro.contains("linha 3"), "{erro}");
    }

    #[tokio::test]
    async fn leitura_sobre_a_demo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let padaria = clientes[0].id;

        // sem orçamento: referência automática, com pico de manutenção como desvio desfavorável
        let l = leitura(&pool, padaria, "2026-11").await.unwrap();
        assert_eq!(l.orcamento_origem, "referencia_automatica");
        assert!(!l.orcado_vs_realizado.is_empty());
        assert!(l.orcado_vs_realizado.iter().any(|x| x.grupo == "despesas_operacionais" && x.efeito == "desfavoravel"));
        assert_eq!(l.projecao.iter().filter(|p| p.projetado).count(), HORIZONTE);
        assert_eq!(l.projecao.iter().find(|p| p.projetado).unwrap().competencia, "2026-12");
        assert!(l.indicadores.margem_bruta.unwrap().abs() <= 1.0, "fração");
        assert!(l.indicadores.caixa.is_some(), "a padaria tem extrato OFX");
        assert!(!l.insights.is_empty() && !l.resumo.is_empty());
        let r = &l.totais;
        assert!((r.resultado_realizado - (r.receita_realizada - r.despesa_realizada)).abs() < 0.02);

        // com orçamento manual: usa o orçado e recalcula o desvio
        salvar_orcamento(
            &pool,
            padaria,
            "2026-11",
            &[
                LinhaOrcamentoEntrada { grupo: "receita_bruta".into(), valor: 1_000_000.0 },
                LinhaOrcamentoEntrada { grupo: "despesas_operacionais".into(), valor: 10.0 },
            ],
        )
        .await
        .unwrap();
        let m = leitura(&pool, padaria, "2026-11").await.unwrap();
        assert_eq!(m.orcamento_origem, "manual");
        let rb = m.orcado_vs_realizado.iter().find(|x| x.grupo == "receita_bruta").unwrap();
        assert_eq!(rb.orcado, 1_000_000.0);
        assert_eq!(rb.efeito, "desfavoravel");
        assert!(m.insights[0].tom == "critico" || m.insights[0].tom == "atencao");

        // validação
        assert!(salvar_orcamento(&pool, padaria, "2026-13", &[]).await.is_err());
        assert!(
            salvar_orcamento(&pool, padaria, "2026-11", &[LinhaOrcamentoEntrada { grupo: "xpto".into(), valor: 1.0 }])
                .await
                .is_err()
        );
    }
}
