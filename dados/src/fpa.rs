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

pub use motor::fpa::*;

use crate::metricas::{dre_mes, linhas_dre};
use crate::util::{arred2, competencia_anterior, fim_do_mes, intervalo, iso, parse_competencia};

pub use crate::util::somar_meses;

// ---------------------------------------------------------------- tipos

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
                 FROM movimentos_bancarios WHERE cliente_id = ?1 AND origem = 'banco' AND data < ?2)",
    )
    .bind(cliente_id)
    .bind(&inicio)
    .fetch_one(pool)
    .await?;
    let liquidos: HashMap<String, f64> = sqlx::query_as::<_, (String, f64)>(
        "SELECT substr(data, 1, 7), SUM(CASE WHEN tipo = 'credito' THEN CAST(ROUND(valor * 100) AS INTEGER) ELSE -CAST(ROUND(valor * 100) AS INTEGER) END) / 100.0
         FROM movimentos_bancarios WHERE cliente_id = ? AND origem = 'banco' AND data >= ? AND data < ? GROUP BY 1",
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
    let (realizado, realizado_origem) = match realizado_revisado(pool, cliente_id, competencia).await? {
        Some(r) => (r, "fechamento_revisado"),
        None => (dre_mes(pool, cliente_id, competencia).await?.into_iter().collect::<HashMap<_, _>>(), "base"),
    };
    let manual = orcamento_manual(pool, cliente_id, competencia).await?;
    let (orcado, orcamento_origem) = if manual.is_empty() {
        let anterior = competencia_anterior(competencia).unwrap_or_default();
        let (soma, meses) = dre_janela(pool, cliente_id, &anterior, JANELA).await?;
        (referencia_automatica(&soma, meses), "referencia_automatica")
    } else {
        (manual, "manual")
    };
    let serie_longa = serie_mensal(pool, cliente_id, competencia, 36).await?;
    let saldos = saldos_fim_de_mes(pool, cliente_id, &meses_caixa(&serie_longa, competencia)).await?;
    let (janela, meses_janela) = dre_janela(pool, cliente_id, competencia, JANELA).await?;
    let insumos = InsumosFpa {
        competencia: competencia.to_string(),
        realizado,
        realizado_origem,
        orcado,
        orcamento_origem,
        serie_longa,
        saldos,
        janela,
        meses_janela,
        a_receber: em_aberto(pool, cliente_id, "receita", &fim).await?,
        a_pagar: em_aberto(pool, cliente_id, "despesa", &fim).await?,
    };
    let mut l = montar(&insumos);
    l.calculado_em_ms = (inicio.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
    Ok(l)
}

#[cfg(test)]
mod testes {
    use super::*;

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
