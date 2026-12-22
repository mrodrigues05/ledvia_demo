//! Comparação com empresas do mesmo CNAE: busca os totais de 12 meses da
//! empresa e das empresas comparáveis e entrega ao motor (`motor::benchmark`),
//! que faz as contas.
//!
//! Quem entra no grupo:
//! - as outras empresas da carteira do mesmo escritório com CNAE informado;
//! - as empresas dos outros escritórios da rede de comparação, se o escritório
//!   também participa (reciprocidade);
//! - a base de referência (`benchmark_referencia`), como a fictícia da demonstração.

use motor::benchmark::{self, Amostra, Benchmark, Origem, Totais};
use serde::Serialize;
use sqlx::SqlitePool;

#[derive(Debug, Clone, Serialize)]
pub struct BenchmarkCliente {
    pub cnae: Option<String>,
    pub cnae_formatado: Option<String>,
    /// Primeira e última competência da janela.
    pub de: Option<String>,
    pub ate: Option<String>,
    /// O escritório participa da rede de comparação.
    pub rede: bool,
    #[serde(flatten)]
    pub benchmark: Benchmark,
}

pub async fn cnae_do_cliente(pool: &SqlitePool, cliente_id: i64) -> Result<Option<String>, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, Option<String>>("SELECT cnae FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?.flatten())
}

/// Grava o CNAE (7 dígitos, com ou sem pontuação); vazio apaga. `Err` = formato inválido.
pub async fn definir_cnae(pool: &SqlitePool, cliente_id: i64, cnae: &str) -> Result<Result<Option<String>, String>, sqlx::Error> {
    let valor = if cnae.trim().is_empty() {
        None
    } else {
        match benchmark::normalizar_cnae(cnae) {
            Some(c) => Some(c),
            None => return Ok(Err("o CNAE tem 7 dígitos, como 1091-1/02".into())),
        }
    };
    sqlx::query("UPDATE clientes SET cnae = ? WHERE id = ?").bind(&valor).bind(cliente_id).execute(pool).await?;
    Ok(Ok(valor))
}

/// Soma uma linha (grupo, tipo, centavos) nos totais.
fn somar(t: &mut Totais, grupo: &str, tipo: &str, centavos: i64) {
    if grupo == "nao_operacional" {
        return;
    }
    let sinal = if tipo == "receita" { 1 } else { -1 };
    t.resultado += sinal * centavos;
    match grupo {
        "receita_bruta" => t.receita_bruta += sinal * centavos,
        "deducoes" => t.deducoes -= sinal * centavos,
        "custos" => t.custos -= sinal * centavos,
        "despesas_operacionais" => t.despesas_operacionais -= sinal * centavos,
        "despesas_financeiras" => t.despesas_financeiras -= sinal * centavos,
        _ => {}
    }
}

/// Totais de cada empresa do conjunto `filtro` (SQL sobre `cl`, com os binds dados) entre `de` e `ate`.
const TOTAIS: &str = "
    SELECT a.cliente_id, COALESCE(c.grupo_dre, 'nao_classificado'), a.tipo, SUM(a.centavos)
    FROM agregado_mensal a
    JOIN clientes cl ON cl.id = a.cliente_id
    LEFT JOIN categorias c ON c.id = a.categoria_id
    LEFT JOIN configuracao_escritorio ce ON ce.escritorio_id = cl.escritorio_id
    WHERE a.qtd > 0 AND a.competencia BETWEEN ?1 AND ?2 AND FILTRO
    GROUP BY 1, 2, 3";

const MESES: &str = "
    SELECT a.cliente_id, COUNT(DISTINCT a.competencia)
    FROM agregado_mensal a
    JOIN clientes cl ON cl.id = a.cliente_id
    JOIN categorias c ON c.id = a.categoria_id AND c.grupo_dre = 'receita_bruta'
    LEFT JOIN configuracao_escritorio ce ON ce.escritorio_id = cl.escritorio_id
    WHERE a.qtd > 0 AND a.tipo = 'receita' AND a.centavos > 0 AND a.competencia BETWEEN ?1 AND ?2 AND FILTRO
    GROUP BY 1";

/// Empresas comparáveis: mesma divisão CNAE, sem a própria; da carteira, ou da rede se as duas pontas participam.
const PARES: &str = "cl.cnae IS NOT NULL AND substr(cl.cnae, 1, 2) = ?3 AND cl.id <> ?4
    AND (cl.escritorio_id IS ?5 OR (?6 = 1 AND COALESCE(ce.benchmark_rede, 0) = 1))";

/// (cnae, receita bruta, deduções, custos, despesas operacionais, despesas financeiras, resultado, meses)
type LinhaReferencia = (String, i64, i64, i64, i64, i64, i64, i64);

/// `filtro` é sempre uma das constantes deste módulo (nada vindo de fora).
async fn totais(pool: &SqlitePool, de: &str, ate: &str, filtro: &str, binds: (&str, i64, Option<i64>, bool)) -> Result<std::collections::BTreeMap<i64, Totais>, sqlx::Error> {
    let mut por: std::collections::BTreeMap<i64, Totais> = Default::default();
    let linhas: Vec<(i64, String, String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(TOTAIS.replace("FILTRO", filtro)))
        .bind(de)
        .bind(ate)
        .bind(binds.0)
        .bind(binds.1)
        .bind(binds.2)
        .bind(binds.3)
        .fetch_all(pool)
        .await?;
    for (id, grupo, tipo, centavos) in linhas {
        somar(por.entry(id).or_default(), &grupo, &tipo, centavos);
    }
    let meses: Vec<(i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(MESES.replace("FILTRO", filtro)))
        .bind(de)
        .bind(ate)
        .bind(binds.0)
        .bind(binds.1)
        .bind(binds.2)
        .bind(binds.3)
        .fetch_all(pool)
        .await?;
    for (id, n) in meses {
        por.entry(id).or_default().meses = n as u32;
    }
    Ok(por)
}

/// Compara a empresa com as do mesmo CNAE nos 12 meses até a última competência com receita.
pub async fn comparar(pool: &SqlitePool, cliente_id: i64) -> Result<Option<BenchmarkCliente>, sqlx::Error> {
    let Some((cnae, escritorio)): Option<(Option<String>, Option<i64>)> =
        sqlx::query_as("SELECT cnae, escritorio_id FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?
    else {
        return Ok(None);
    };
    let rede: bool = match escritorio {
        Some(e) => sqlx::query_scalar::<_, i64>("SELECT benchmark_rede FROM configuracao_escritorio WHERE escritorio_id = ?").bind(e).fetch_optional(pool).await?.unwrap_or(0) == 1,
        None => false,
    };
    let ate: Option<String> = sqlx::query_scalar(
        "SELECT MAX(a.competencia) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.qtd > 0 AND a.tipo = 'receita' AND c.grupo_dre = 'receita_bruta' AND a.centavos > 0",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await?;
    let de = ate.as_deref().and_then(|a| motor::util::somar_meses(a, -11));
    let divisao = cnae.as_deref().map(|c| c[..2].to_string()).unwrap_or_default();
    let (mut empresa, mut amostras) = (Totais::default(), Vec::new());
    if let (Some(de), Some(ate)) = (de.as_deref(), ate.as_deref()) {
        let binds = (divisao.as_str(), cliente_id, escritorio, rede);
        // os binds são os mesmos dos pares; os "?n = ?n" só mantêm a numeração dos parâmetros
        empresa = totais(pool, de, ate, "cl.id = ?4 AND ?3 = ?3 AND ?5 IS ?5 AND ?6 = ?6", binds).await?.remove(&cliente_id).unwrap_or_default();
        if cnae.is_some() {
            let cnaes: Vec<(i64, String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT cl.id, cl.cnae, cl.escritorio_id IS ?5 FROM clientes cl
                 LEFT JOIN configuracao_escritorio ce ON ce.escritorio_id = cl.escritorio_id
                 WHERE ?1 = ?1 AND ?2 = ?2 AND {PARES}"
            )))
            .bind(de)
            .bind(ate)
            .bind(&divisao)
            .bind(cliente_id)
            .bind(escritorio)
            .bind(rede)
            .fetch_all(pool)
            .await?;
            let mut por = totais(pool, de, ate, PARES, binds).await?;
            for (id, c, mesma) in cnaes {
                if let Some(t) = por.remove(&id) {
                    amostras.push(Amostra { origem: if mesma { Origem::Carteira } else { Origem::Rede }, cnae: c, totais: t });
                }
            }
            let refs: Vec<LinhaReferencia> = sqlx::query_as(
                "SELECT cnae, receita_bruta, deducoes, custos, despesas_operacionais, despesas_financeiras, resultado, meses
                 FROM benchmark_referencia WHERE substr(cnae, 1, 2) = ?",
            )
            .bind(&divisao)
            .fetch_all(pool)
            .await?;
            amostras.extend(refs.into_iter().map(|(c, rb, de, cu, dop, dfi, res, m)| Amostra {
                origem: Origem::Referencia,
                cnae: c,
                totais: Totais { receita_bruta: rb, deducoes: de, custos: cu, despesas_operacionais: dop, despesas_financeiras: dfi, resultado: res, meses: m as u32 },
            }));
        }
    }
    let b = benchmark::comparar(&empresa, cnae.as_deref().unwrap_or(""), &amostras);
    Ok(Some(BenchmarkCliente { cnae_formatado: cnae.as_deref().map(benchmark::formatar_cnae), cnae, de, ate, rede, benchmark: b }))
}

/// Base fictícia da demonstração: 8 empresas inventadas por CNAE, em torno de
/// indicadores típicos (custos, despesas operacionais e financeiras em % da receita).
/// Determinística; não substitui uma base real.
pub async fn semear_referencia_demo(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    const FONTE: &str = "demonstracao";
    let ja: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM benchmark_referencia WHERE fonte = ?").bind(FONTE).fetch_one(pool).await?;
    if ja > 0 {
        return Ok(());
    }
    // (cnae, receita mensal típica em R$, custos, despesas operacionais, despesas financeiras, deduções) em fração da receita
    let perfis: &[(&str, f64, f64, f64, f64, f64)] = &[
        ("1091102", 85_000.0, 0.36, 0.45, 0.012, 0.06),
        ("6201501", 100_000.0, 0.14, 0.62, 0.008, 0.08),
        ("4639701", 380_000.0, 0.66, 0.19, 0.010, 0.07),
        ("7112000", 90_000.0, 0.20, 0.30, 0.006, 0.09),
    ];
    let mut semente: u64 = 0x5EED_BE7C;
    let mut sorteio = move || {
        semente = semente.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((semente >> 33) as f64 / (1u64 << 31) as f64) * 2.0 - 1.0 // −1 a 1
    };
    let mut tx = pool.begin().await?;
    for (cnae, receita, custos, desp, fin, ded) in perfis {
        for _ in 0..8 {
            let rb = (receita * 12.0 * (1.0 + 0.45 * sorteio()) * 100.0).round() as i64;
            let parte = |base: f64, folga: f64, s: f64| ((rb as f64) * (base * (1.0 + folga * s)).max(0.0)).round() as i64;
            let (d, c, o, f) = (parte(*ded, 0.15, sorteio()), parte(*custos, 0.18, sorteio()), parte(*desp, 0.20, sorteio()), parte(*fin, 0.6, sorteio()));
            sqlx::query(
                "INSERT INTO benchmark_referencia (cnae, fonte, receita_bruta, deducoes, custos, despesas_operacionais, despesas_financeiras, resultado, meses)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, 12)",
            )
            .bind(cnae)
            .bind(FONTE)
            .bind(rb)
            .bind(d)
            .bind(c)
            .bind(o)
            .bind(f)
            .bind(rb - d - c - o - f)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await
}

#[cfg(test)]
mod testes {
    use super::*;

    async fn copiar_agregado(pool: &SqlitePool, de: i64, para: i64, fator: f64) {
        sqlx::query(
            "INSERT INTO agregado_mensal (cliente_id, competencia, tipo, categoria_id, centavos, qtd)
             SELECT ?, competencia, tipo, categoria_id, CAST(ROUND(centavos * ?) AS INTEGER), qtd FROM agregado_mensal WHERE cliente_id = ?",
        )
        .bind(para)
        .bind(fator)
        .bind(de)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn demo_carteira_e_rede_com_reciprocidade() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let padaria = clientes[0].id;

        // demonstração: 8 empresas fictícias da mesma subclasse
        let b = comparar(&pool, padaria).await.unwrap().unwrap();
        assert_eq!((b.cnae.as_deref(), b.benchmark.nivel.as_deref(), b.benchmark.empresas), (Some("1091102"), Some("subclasse"), 8));
        assert_eq!(b.benchmark.composicao.referencia, 8);
        assert_eq!(b.benchmark.meses, 12);
        // o indicador bate com a soma direta da DRE agregada
        let (desp, receita): (f64, f64) = sqlx::query_as(
            "SELECT SUM(CASE WHEN grupo_dre = 'despesas_operacionais' THEN valor ELSE 0 END),
                    SUM(CASE WHEN grupo_dre = 'receita_bruta' THEN valor ELSE 0 END)
             FROM vw_dre_agregada WHERE cliente_id = ? AND competencia BETWEEN ? AND ?",
        )
        .bind(padaria)
        .bind(b.de.as_deref())
        .bind(b.ate.as_deref())
        .fetch_one(&pool)
        .await
        .unwrap();
        let ind = b.benchmark.indicadores.iter().find(|i| i.chave == "despesas_operacionais").unwrap();
        assert!((ind.empresa - desp / receita).abs() < 0.0001, "{} × {}", ind.empresa, desp / receita);
        let ganho = ind.impacto_mensal.expect("demo: despesa acima da mediana");
        assert!((ganho - (ind.empresa - ind.mediana) * receita / 12.0).abs() < 1.0, "{ganho}");
        assert!(serde_json::to_string(&b).unwrap().contains("\"composicao\""));

        // sem base de referência: dois escritórios, 3 empresas na carteira do A, 5 no B
        sqlx::query("DELETE FROM benchmark_referencia").execute(&pool).await.unwrap();
        let a: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('A') RETURNING id").fetch_one(&pool).await.unwrap();
        let bb: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('B') RETURNING id").fetch_one(&pool).await.unwrap();
        sqlx::query("UPDATE clientes SET escritorio_id = ?").bind(a).execute(&pool).await.unwrap();
        let novo = |nome: String, esc: i64, cnae: &'static str| {
            let pool = pool.clone();
            async move {
                let id: i64 = sqlx::query_scalar("INSERT INTO clientes (nome, escritorio_id, cnae) VALUES (?, ?, ?) RETURNING id")
                    .bind(nome)
                    .bind(esc)
                    .bind(cnae)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                id
            }
        };
        for k in 0..2 {
            let id = novo(format!("A{k}"), a, "1091101").await;
            copiar_agregado(&pool, padaria, id, 1.0 + k as f64 * 0.1).await;
        }
        for k in 0..5 {
            let id = novo(format!("B{k}"), bb, "1091102").await;
            copiar_agregado(&pool, padaria, id, 0.8).await;
        }
        // só a carteira: 2 empresas, sem grupo
        let b = comparar(&pool, padaria).await.unwrap().unwrap();
        assert!(b.benchmark.nivel.is_none(), "{:?}", b.benchmark.composicao);
        // A participa, B não: ainda sem grupo (reciprocidade)
        sqlx::query("INSERT INTO configuracao_escritorio (escritorio_id, benchmark_rede) VALUES (?, 1)").bind(a).execute(&pool).await.unwrap();
        assert!(comparar(&pool, padaria).await.unwrap().unwrap().benchmark.nivel.is_none());
        // os dois participam: subclasse com as 5 do B
        sqlx::query("INSERT INTO configuracao_escritorio (escritorio_id, benchmark_rede) VALUES (?, 1)").bind(bb).execute(&pool).await.unwrap();
        let b = comparar(&pool, padaria).await.unwrap().unwrap();
        assert!(b.rede);
        assert_eq!((b.benchmark.nivel.as_deref(), b.benchmark.composicao.rede, b.benchmark.composicao.carteira), (Some("subclasse"), 5, 0));
        // B deixa a rede: as empresas dele somem do grupo
        sqlx::query("UPDATE configuracao_escritorio SET benchmark_rede = 0 WHERE escritorio_id = ?").bind(bb).execute(&pool).await.unwrap();
        assert!(comparar(&pool, padaria).await.unwrap().unwrap().benchmark.nivel.is_none());

        // CNAE: formato
        assert!(definir_cnae(&pool, padaria, "10.91-1").await.unwrap().is_err());
        assert_eq!(definir_cnae(&pool, padaria, "1091-1/01").await.unwrap().unwrap().as_deref(), Some("1091101"));
        assert_eq!(definir_cnae(&pool, padaria, "").await.unwrap().unwrap(), None);
        assert!(comparar(&pool, padaria).await.unwrap().unwrap().benchmark.resumo.contains("Informe o CNAE"));
    }
}
