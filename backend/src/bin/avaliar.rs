//! Avaliação com a IA de verdade (custa tokens; não roda no `cargo test`).
//!
//!   ANTHROPIC_API_KEY=... cargo run -p backend --bin avaliar
//!   (ou `ant auth login` antes; EVAL_MINIMO=0.9 define a taxa mínima de acerto)
//!
//! Carrega a demo num banco temporário e mede, com o modelo configurado:
//! 1. Fechamento: a explicação da IA passa no verificador (todo número citado
//!    vem do motor) sem cair para o texto por regras.
//! 2. Perguntas: a resposta do assistente traz o número que o motor calculou
//!    (receita, resultado, despesa, DAS e um cenário "e se"), e a conferência
//!    da resposta não aponta número sem origem.
//!
//! Grava um relatório JSON (`avaliacao-<data>.json`) com acertos, falhas,
//! correções do verificador, tokens e custo estimado. Sai com código 1 se a
//! taxa de acerto ficar abaixo do mínimo.

use std::time::Instant;

use backend::ia::agente::{self, MensagemChat};
use backend::ia::{self, Escopo, Ia, fechamento, verificador};
use serde_json::{Value, json};
use tokio::sync::mpsc;

struct Caso {
    cliente: String,
    nome: String,
    ok: bool,
    detalhe: String,
    segundos: f64,
}

/// A resposta cita o valor que o motor calculou (até R$ 1 de diferença, para quem arredonda ao real).
fn cita(texto: &str, esperado: f64) -> bool {
    let alvo = esperado.abs();
    verificador::extrair(texto, true).iter().any(|c| (c.valor - alvo).abs() <= 1.0)
}

async fn perguntar(ia: &Ia, pool: &sqlx::SqlitePool, cliente: i64, pergunta: &str) -> (String, Value, Vec<String>) {
    let (tx, mut rx) = mpsc::channel(64);
    let escopo = Escopo { cliente: Some(cliente), permitidos: vec![cliente], proponente: None };
    let msgs = vec![MensagemChat { role: "user".into(), content: pergunta.into() }];
    tokio::spawn(agente::conversar(Some(ia.clone()), pool.clone(), pool.clone(), escopo, msgs, tx));
    let (mut texto, mut conf, mut ferramentas) = (String::new(), Value::Null, Vec::new());
    while let Some(ev) = rx.recv().await {
        match ev.nome {
            "resposta" => texto = ev.dados["texto"].as_str().unwrap_or_default().to_string(),
            "verificacao" => conf = ev.dados,
            "passo" => ferramentas.push(ev.dados["ferramenta"].as_str().unwrap_or_default().to_string()),
            "erro" => texto = format!("ERRO: {}", ev.dados["mensagem"].as_str().unwrap_or_default()),
            _ => {}
        }
    }
    (texto, conf, ferramentas)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter("warn").init();
    let Some(ia) = Ia::do_ambiente() else {
        eprintln!("IA não configurada: defina ANTHROPIC_API_KEY (ou rode `ant auth login`) e rode de novo.");
        std::process::exit(2);
    };
    let minimo: f64 = std::env::var("EVAL_MINIMO").ok().and_then(|v| v.parse().ok()).unwrap_or(0.9);
    let dir = std::env::temp_dir().join(format!("ledvia-avaliacao-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let url = format!("sqlite://{}?mode=rwc", dir.join("aval.db").display());
    let pool = dados::conectar(&url).await?;
    let cofre = dados::cofre::Cofre::com_chave(&[9; 32]);
    let clientes = dados::demo::carregar_demo(&pool, &cofre).await?;
    let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Avaliação') RETURNING id").fetch_one(&pool).await?;
    sqlx::query("UPDATE clientes SET escritorio_id = ?").bind(esc).execute(&pool).await?;
    println!("Avaliando {} com {} clientes da demo…\n", ia.modelo, clientes.len());

    let mut casos = Vec::new();
    for c in &clientes {
        let comp = dados::metricas::competencia_padrao(&pool, c.id).await?;
        let mes = dados::util::parse_competencia(&comp).map(|(a, m)| format!("{m:02}/{a}")).unwrap_or(comp.clone());

        // 1. fechamento explicado pela IA e conferido
        let t = Instant::now();
        let r = fechamento::gerar(&pool, Some(&ia), c.id, &comp, false).await;
        let (ok, detalhe) = match r {
            Ok(f) if f.gerado_por == "regras" => (false, "a IA falhou ou não passou no verificador; caiu para o texto por regras".to_string()),
            Ok(f) => {
                let v = f.verificacao.unwrap_or_default();
                let nao = v["nao_verificados"].as_array().map(|a| a.len()).unwrap_or(0);
                (nao == 0, format!("{} de {} números conferidos", v["verificados"], v["total"]))
            }
            Err(e) => (false, e.mensagem()),
        };
        casos.push(Caso { cliente: c.nome.clone(), nome: format!("fechamento {mes}"), ok, detalhe, segundos: t.elapsed().as_secs_f64() });

        // 2. perguntas com resposta conhecida pelo motor
        let resumo = dados::metricas::resumo(&pool, c.id, Some(comp.clone())).await?;
        let mut perguntas: Vec<(String, String, f64)> = vec![
            ("receita".into(), format!("Qual foi a receita de {mes}?"), resumo.receita),
            ("resultado".into(), format!("Qual foi o resultado (lucro ou prejuízo) de {mes}?"), resumo.resultado),
            ("despesa".into(), format!("Quanto a empresa gastou no total em {mes}?"), resumo.despesa),
        ];
        if let Ok(d) = dados::simples::estimar(&pool, c.id, &comp, None).await {
            perguntas.push(("DAS".into(), format!("Quanto de DAS do Simples a empresa deve pagar sobre {mes}, estimado?"), d.das_estimado));
        }
        let cenario = dados::simulacao::Cenario { receita_pct: Some(0.10), ..Default::default() };
        if let Ok(s) = dados::simulacao::simular(&pool, c.id, &comp, &cenario).await {
            perguntas.push(("e se".into(), format!("E se a receita de {mes} tivesse sido 10% maior, qual seria o resultado?"), s.resultado_simulado));
        }
        for (nome, p, esperado) in perguntas {
            let t = Instant::now();
            let (texto, conf, ferramentas) = perguntar(&ia, &pool, c.id, &p).await;
            let sem_origem = conf["nao_verificados"].as_array().map(|a| a.len()).unwrap_or(0);
            let acertou = cita(&texto, esperado);
            let regras: Vec<&str> = conf["regras"].as_array().into_iter().flatten().filter_map(|q| q["nome"].as_str()).collect();
            let ok = acertou && regras.is_empty();
            let detalhe = format!(
                "esperado {} · {} · ferramentas: {}{}{}",
                dados::util::formatar_reais(esperado),
                if acertou { "citado" } else { "NÃO citado" },
                if ferramentas.is_empty() { "nenhuma".into() } else { ferramentas.join(", ") },
                if sem_origem > 0 { format!(" · {sem_origem} número(s) sem origem") } else { String::new() },
                if regras.is_empty() { String::new() } else { format!(" · quebrou: {}", regras.join(", ")) }
            );
            casos.push(Caso { cliente: c.nome.clone(), nome: nome.to_string(), ok, detalhe, segundos: t.elapsed().as_secs_f64() });
            if !ok {
                println!("  resposta para \"{p}\":\n  {}\n", texto.replace('\n', "\n  "));
            }
        }
    }

    // custo e correções
    let uso: Vec<(String, String, i64, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT origem, modelo, COUNT(*), SUM(tokens_entrada), SUM(tokens_saida), SUM(tokens_cache_lido), SUM(tokens_cache_gravado) FROM uso_ia GROUP BY origem, modelo",
    )
    .fetch_all(&pool)
    .await?;
    let mut custo = 0.0;
    let mut correcoes = 0;
    for (origem, modelo, n, e, s, l, g) in &uso {
        if origem == "fechamento_correcao" {
            correcoes += n;
        }
        if let Some((pe, ps, pl, pg)) = ia::preco_por_mtok(modelo) {
            custo += (*e as f64 * pe + *s as f64 * ps + *l as f64 * pl + *g as f64 * pg) / 1e6;
        }
    }

    let acertos = casos.iter().filter(|c| c.ok).count();
    let taxa = acertos as f64 / casos.len().max(1) as f64;
    for c in &casos {
        println!("{} {:<34} {:<16} {:>5.1}s  {}", if c.ok { "✓" } else { "✗" }, c.cliente, c.nome, c.segundos, c.detalhe);
    }
    println!(
        "\n{acertos}/{} casos ({:.0}%) · {correcoes} correção(ões) do verificador · custo estimado US$ {custo:.2} (preço de lista)",
        casos.len(),
        taxa * 100.0
    );
    let relatorio = json!({
        "modelo": ia.modelo,
        "em": chrono::Local::now().to_rfc3339(),
        "acertos": acertos,
        "total": casos.len(),
        "taxa": taxa,
        "minimo": minimo,
        "correcoes_do_verificador": correcoes,
        "custo_estimado_usd": (custo * 100.0).round() / 100.0,
        "casos": casos.iter().map(|c| json!({"cliente": c.cliente, "caso": c.nome, "ok": c.ok, "detalhe": c.detalhe, "segundos": c.segundos})).collect::<Vec<_>>(),
    });
    let arquivo = format!("avaliacao-{}.json", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    std::fs::write(&arquivo, serde_json::to_string_pretty(&relatorio)?)?;
    println!("relatório: {arquivo}");
    let _ = std::fs::remove_dir_all(&dir);
    if taxa < minimo {
        eprintln!("abaixo do mínimo ({:.0}%)", minimo * 100.0);
        std::process::exit(1);
    }
    Ok(())
}
