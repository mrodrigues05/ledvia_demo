//! Avaliação da leitura de planilhas no conjunto `avaliacao/planilhas`.
//!
//!   cargo run -p backend --bin avaliar_leitura            # regras (grátis, determinístico)
//!   cargo run -p backend --bin avaliar_leitura -- --ia    # IA de verdade (custa tokens)
//!
//! Com `--ia` precisa de ANTHROPIC_API_KEY (ou `ant auth login`). Grava
//! `avaliacao-leitura-<modo>-<data>.json` com a nota de cada arquivo e, no
//! modo IA, tokens e custo estimado. A IA só propõe o mapeamento e a
//! classificação; o motor aplica e o placar compara com o gabarito.

use std::path::Path;

use backend::avaliacao_leitura::{self, Nota, Resumo};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let com_ia = std::env::args().any(|a| a == "--ia");
    let pasta = std::env::args().skip(1).find(|a| !a.starts_with("--")).unwrap_or_else(|| "avaliacao/planilhas".into());
    let pasta = Path::new(&pasta);
    let resumo = if com_ia {
        let ia = backend::ia::Ia::do_ambiente().ok_or_else(|| anyhow::anyhow!("IA não configurada: defina ANTHROPIC_API_KEY ou rode `ant auth login`"))?;
        let dir = std::env::temp_dir().join(format!("ledvia-avaliacao-leitura-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let pool = dados::conectar(&format!("sqlite://{}?mode=rwc", dir.join("aval.db").display())).await?;
        let mut notas = Vec::new();
        for (g, bytes) in avaliacao_leitura::conjunto(pasta).map_err(anyhow::Error::msg)? {
            eprintln!("lendo {}…", g.arquivo);
            notas.push(match avaliacao_leitura::ler_com_ia(&pool, &ia, &g.arquivo, &bytes).await {
                Ok(m) => avaliacao_leitura::pontuar(&g, &m),
                Err(e) => Nota { arquivo: g.arquivo.clone(), dificuldade: g.dificuldade.clone(), erro: Some(e), ..Default::default() },
            });
        }
        let uso: (i64, i64, i64, i64) =
            sqlx::query_as("SELECT COALESCE(SUM(tokens_entrada),0), COALESCE(SUM(tokens_saida),0), COALESCE(SUM(tokens_cache_lido),0), COALESCE(SUM(tokens_cache_gravado),0) FROM uso_ia")
                .fetch_one(&pool)
                .await?;
        let custo = backend::ia::preco_por_mtok(&ia.modelo).map(|(e, s, l, g)| (uso.0 as f64 * e + uso.1 as f64 * s + uso.2 as f64 * l + uso.3 as f64 * g) / 1e6);
        eprintln!("tokens: {} entrada, {} saída · custo estimado US$ {}", uso.0, uso.1, custo.map(|c| format!("{c:.4}")).unwrap_or("?".into()));
        Resumo::de("ia", notas)
    } else {
        avaliacao_leitura::avaliar_regras(pasta).map_err(anyhow::Error::msg)?
    };
    println!("{}", resumo.texto());
    let arq = format!("avaliacao-leitura-{}-{}.json", resumo.modo, chrono::Local::now().format("%Y%m%d-%H%M"));
    std::fs::write(&arq, serde_json::to_vec_pretty(&resumo)?)?;
    println!("relatório: {arq}");
    Ok(())
}
