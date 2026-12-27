//! Saúde dos dados da carteira: numa tela, o que está errado ou parado nos dados de cada
//! cliente (fonte com erro ou desatualizada, achados da conferência, exclusões suspensas),
//! com o valor em reais de cada um (sem total: podem repetir dinheiro). E os alertas por e-mail aos sócios, um por episódio.
//!
//! Tudo é leitura do que já foi calculado (saúde das fontes, conferência gravada depois de
//! cada leitura, exclusões): o painel não recalcula nada pesado.

use std::collections::HashSet;

use chrono::NaiveDateTime;
use serde::Serialize;
use sqlx::SqlitePool;

use crate::conferencia::Achado;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Problema {
    /// fonte | conferencia | exclusoes
    pub origem: &'static str,
    /// critico | atencao | info
    pub gravidade: &'static str,
    pub titulo: String,
    pub detalhe: String,
    /// R$ em jogo, em centavos, quando há valor.
    pub centavos: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaudeCliente {
    pub cliente_id: i64,
    pub nome: String,
    /// ok | atencao | critico
    pub estado: &'static str,
    /// O problema de maior valor: só ordena. Não há total: dois problemas podem falar do mesmo dinheiro.
    #[serde(skip)]
    pub maior_centavos: i64,
    pub conferido_em: Option<String>,
    pub problemas: Vec<Problema>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Painel {
    pub clientes: Vec<SaudeCliente>,
    pub resumo: Resumo,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Resumo {
    pub clientes: usize,
    pub ok: usize,
    pub atencao: usize,
    pub critico: usize,
}

fn peso(g: &str) -> u8 {
    match g {
        "critico" => 2,
        "atencao" => 1,
        _ => 0,
    }
}

/// Junta os sinais de um cliente (pura). `suspensas` = (quantidade, centavos).
pub fn montar(
    cliente_id: i64,
    nome: String,
    fontes: &[crate::agenda::SaudeFonte],
    conferido_em: Option<String>,
    achados: &[Achado],
    suspensas: (i64, i64),
) -> SaudeCliente {
    let mut problemas = Vec::new();
    for f in fontes {
        let gravidade = match f.estado {
            "com_erro" => "critico",
            "desatualizada" => "atencao",
            "sem_dados" => "info",
            _ => continue,
        };
        problemas.push(Problema { origem: "fonte", gravidade, titulo: f.nome.clone(), detalhe: f.mensagem.clone(), centavos: None });
    }
    for a in achados {
        let gravidade = match a.gravidade.as_str() {
            "alta" => "critico",
            "media" => "atencao",
            _ => "info",
        };
        problemas.push(Problema { origem: "conferencia", gravidade, titulo: a.titulo.clone(), detalhe: a.mensagem.clone(), centavos: Some(a.centavos) });
    }
    if suspensas.0 > 0 {
        problemas.push(Problema {
            origem: "exclusoes",
            gravidade: "atencao",
            titulo: format!("{} sumiram da fonte de uma vez", crate::util::qtd(suspensas.0, "lançamento", "lançamentos")),
            detalhe: "Parece falha da fonte, então nada foi alterado. Confirme em Fontes de dados se foram mesmo excluídos no ERP.".into(),
            centavos: Some(suspensas.1),
        });
    }
    if conferido_em.is_none() && !fontes.is_empty() {
        problemas.push(Problema {
            origem: "conferencia",
            gravidade: "info",
            titulo: "Ainda não conferido".into(),
            detalhe: "A conferência roda depois da próxima leitura, ou em Fontes de dados → Conferir agora.".into(),
            centavos: None,
        });
    }
    problemas.sort_by(|a, b| peso(b.gravidade).cmp(&peso(a.gravidade)).then(b.centavos.unwrap_or(0).cmp(&a.centavos.unwrap_or(0))));
    let estado = match problemas.iter().map(|p| peso(p.gravidade)).max().unwrap_or(0) {
        2 => "critico",
        1 => "atencao",
        _ => "ok",
    };
    let maior_centavos = problemas.iter().filter_map(|p| p.centavos).max().unwrap_or(0);
    SaudeCliente { cliente_id, nome, estado, maior_centavos, conferido_em, problemas }
}

/// Painel dos clientes informados: críticos primeiro, depois atenção; dentro, quem tem o problema de maior valor primeiro.
pub async fn painel(pool: &SqlitePool, clientes: &[i64], agora: NaiveDateTime) -> Result<Painel, sqlx::Error> {
    let nomes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE id IN (SELECT value FROM json_each(?)) ORDER BY nome")
        .bind(serde_json::to_string(clientes).unwrap_or_default())
        .fetch_all(pool)
        .await?;
    let suspensas: std::collections::HashMap<i64, (i64, i64)> = sqlx::query_as::<_, (i64, i64, i64)>(
        "SELECT cliente_id, COUNT(*), COALESCE(SUM(centavos), 0) FROM exclusoes_origem
         WHERE aplicada = 0 AND voltou_em IS NULL AND desfeita_em IS NULL AND cliente_id IN (SELECT value FROM json_each(?))
         GROUP BY cliente_id",
    )
    .bind(serde_json::to_string(clientes).unwrap_or_default())
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|(c, n, s)| (c, (n, s)))
    .collect();
    let mut linhas = Vec::with_capacity(nomes.len());
    for (id, nome) in nomes {
        let fontes = crate::agenda::saude(pool, id, agora).await?;
        let conf = crate::conferencia::ultima(pool, id).await?;
        linhas.push(montar(id, nome, &fontes, conf.calculado_em, &conf.achados, suspensas.get(&id).copied().unwrap_or((0, 0))));
    }
    linhas.sort_by(|a, b| peso(b.estado).cmp(&peso(a.estado)).then(b.maior_centavos.cmp(&a.maior_centavos)).then(a.nome.cmp(&b.nome)));
    let resumo = Resumo {
        clientes: linhas.len(),
        ok: linhas.iter().filter(|l| l.estado == "ok").count(),
        atencao: linhas.iter().filter(|l| l.estado == "atencao").count(),
        critico: linhas.iter().filter(|l| l.estado == "critico").count(),
    };
    Ok(Painel { clientes: linhas, resumo })
}

// ---------- alertas aos sócios ----------

/// Envia o alerta se o episódio `chave` ainda não foi avisado. Devolve se avisou.
pub async fn alertar_uma_vez(pool: &SqlitePool, cliente_id: i64, chave: &str, assunto: &str, corpo: &str) -> Result<bool, sqlx::Error> {
    let Some(escritorio) = sqlx::query_scalar::<_, Option<i64>>("SELECT escritorio_id FROM clientes WHERE id = ?")
        .bind(cliente_id)
        .fetch_optional(pool)
        .await?
        .flatten()
    else {
        return Ok(false);
    };
    let novo = sqlx::query("INSERT OR IGNORE INTO alertas_dados (chave, cliente_id) VALUES (?, ?)")
        .bind(chave)
        .bind(cliente_id)
        .execute(pool)
        .await?
        .rows_affected()
        == 1;
    if novo {
        crate::emails::alertar_socios(pool, escritorio, assunto, corpo).await?;
    }
    Ok(novo)
}

/// Encerra os episódios com `prefixo` que não estão em `ativos` (o problema se resolveu:
/// se voltar, avisa de novo).
async fn encerrar(pool: &SqlitePool, prefixo: &str, ativos: &HashSet<String>) -> Result<(), sqlx::Error> {
    let chaves: Vec<String> = sqlx::query_scalar("SELECT chave FROM alertas_dados WHERE substr(chave, 1, length(?1)) = ?1")
        .bind(prefixo)
        .fetch_all(pool)
        .await?;
    for c in chaves.into_iter().filter(|c| !ativos.contains(c)) {
        sqlx::query("DELETE FROM alertas_dados WHERE chave = ?").bind(c).execute(pool).await?;
    }
    Ok(())
}

async fn nome_cliente(pool: &SqlitePool, cliente_id: i64) -> Result<String, sqlx::Error> {
    Ok(sqlx::query_scalar("SELECT nome FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?.unwrap_or_default())
}

fn brl(c: i64) -> String {
    motor::simples::brl(c as f64 / 100.0)
}

/// Depois de cada conferência: avisa os achados de gravidade alta que ainda não foram
/// avisados (um e-mail com todos os novos). Os resolvidos saem e voltam a avisar se reaparecerem.
pub async fn alertar_conferencia(pool: &SqlitePool, cliente_id: i64, achados: &[Achado]) -> Result<usize, sqlx::Error> {
    let prefixo = format!("conferencia:{cliente_id}:");
    let altos: Vec<(&Achado, String)> =
        achados.iter().filter(|a| a.gravidade == "alta").map(|a| (a, format!("{prefixo}{}:{}", a.regra, a.titulo))).collect();
    encerrar(pool, &prefixo, &altos.iter().map(|(_, c)| c.clone()).collect()).await?;
    let mut novos = Vec::new();
    for (a, chave) in &altos {
        let ja: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM alertas_dados WHERE chave = ?)").bind(chave).fetch_one(pool).await?;
        if !ja {
            novos.push((*a, chave.clone()));
        }
    }
    if novos.is_empty() {
        return Ok(0);
    }
    let cliente = nome_cliente(pool, cliente_id).await?;
    let maior = novos.iter().map(|(a, _)| a.centavos).max().unwrap_or(0);
    let assunto = format!("Dados a conferir: {cliente}");
    let mut corpo = format!(
        "A conferência dos dados de {cliente} encontrou {} ({}{}):\n",
        crate::util::qtd(novos.len() as i64, "problema", "problemas"),
        if novos.len() > 1 { "o maior, de " } else { "" },
        brl(maior)
    );
    for (a, _) in &novos {
        corpo.push_str(&format!("\n- {} ({}): {}\n  Conta: {}\n", a.titulo, brl(a.centavos), a.mensagem, a.conta.join("; ")));
    }
    corpo.push_str("\nVeja e resolva em Fontes de dados → Conferência dos dados.");
    for (i, (_, chave)) in novos.iter().enumerate() {
        // um e-mail só: as outras chaves são marcadas sem novo envio
        if i == 0 {
            alertar_uma_vez(pool, cliente_id, chave, &assunto, &corpo).await?;
        } else {
            sqlx::query("INSERT OR IGNORE INTO alertas_dados (chave, cliente_id) VALUES (?, ?)").bind(chave).bind(cliente_id).execute(pool).await?;
        }
    }
    Ok(novos.len())
}

/// Exclusões suspensas pelo freio: o escritório precisa decidir.
pub async fn alertar_suspensas(pool: &SqlitePool, cliente_id: i64, ingestao_id: i64, qtd: i64, centavos: i64) -> Result<bool, sqlx::Error> {
    let cliente = nome_cliente(pool, cliente_id).await?;
    alertar_uma_vez(
        pool,
        cliente_id,
        &format!("exclusoes:{cliente_id}:{ingestao_id}"),
        &format!("Lançamentos sumiram da fonte: {cliente}"),
        &format!(
            "Na última leitura de {cliente}, {} ({}) não vieram da fonte. Foi muita coisa de uma vez, então parece \
             falha da fonte e nada foi alterado.\n\nSe foram mesmo excluídos no ERP, confirme em Fontes de dados → \
             Conferência dos dados → \"Foram excluídos: tirar das contas\".",
            crate::util::qtd(qtd, "lançamento", "lançamentos"),
            brl(centavos)
        ),
    )
    .await
}

/// Fontes desatualizadas (o extrato do mês não chegou, o ERP parou de sincronizar): um aviso
/// por episódio. Fonte com erro já avisa na falha (agenda). Rode de hora em hora.
pub async fn alertar_desatualizadas(pool: &SqlitePool, agora: NaiveDateTime) -> Result<usize, sqlx::Error> {
    let clientes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE escritorio_id IS NOT NULL").fetch_all(pool).await?;
    let mut enviados = 0;
    for (id, cliente) in clientes {
        for f in crate::agenda::saude(pool, id, agora).await? {
            let prefixo = format!("desatualizada:{}:", f.fonte_id);
            if f.estado != "desatualizada" {
                encerrar(pool, &prefixo, &HashSet::new()).await?;
                continue;
            }
            let chave = format!("{prefixo}{}", f.ultima_ingestao.as_deref().unwrap_or(""));
            let assunto = format!("Fonte parada: {} ({cliente})", f.nome);
            let corpo = format!(
                "A fonte \"{}\" de {cliente} não recebe dados novos. {}\n\nSem dados novos, painel, caixa e fechamento \
                 ficam no que já foi lido. Envie o arquivo do mês ou confira a sincronização em Fontes de dados.",
                f.nome, f.mensagem
            );
            if alertar_uma_vez(pool, id, &chave, &assunto, &corpo).await? {
                enviados += 1;
            }
        }
    }
    Ok(enviados)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn fonte(estado: &'static str) -> crate::agenda::SaudeFonte {
        crate::agenda::SaudeFonte {
            fonte_id: 1,
            nome: "Omie".into(),
            tipo: "omie".into(),
            estado,
            mensagem: "m".into(),
            ultima_ingestao: Some("2026-12-01 10:00:00".into()),
            agendamento: "diario".into(),
        }
    }

    fn achado(g: &str, c: i64) -> Achado {
        Achado { regra: "r".into(), gravidade: g.into(), titulo: format!("t{c}"), mensagem: "m".into(), centavos: c, conta: vec![], acao: None, meses: vec![] }
    }

    #[test]
    fn estado_e_o_pior_problema_e_o_valor_e_o_do_maior() {
        let s = montar(1, "A".into(), &[fonte("em_dia")], Some("x".into()), &[], (0, 0));
        assert_eq!((s.estado, s.problemas.len()), ("ok", 0));
        let s = montar(1, "A".into(), &[fonte("desatualizada")], Some("x".into()), &[achado("media", 500)], (3, 1_000));
        assert_eq!((s.estado, s.maior_centavos), ("atencao", 1_000), "não soma: o achado pode falar dos mesmos lançamentos");
        let s = montar(1, "A".into(), &[fonte("com_erro")], Some("x".into()), &[achado("alta", 900), achado("media", 50)], (0, 0));
        assert_eq!(s.estado, "critico");
        assert_eq!(s.problemas[0].origem, "conferencia"); // crítico de maior valor primeiro
        assert_eq!(s.problemas[1].origem, "fonte");
        // nunca conferido é informação, não alarme
        let s = montar(1, "A".into(), &[fonte("em_dia")], None, &[], (0, 0));
        assert_eq!((s.estado, s.problemas.len()), ("ok", 1));
    }

    #[tokio::test]
    async fn alerta_uma_vez_por_episodio() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Esc') RETURNING id").fetch_one(&pool).await.unwrap();
        sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, 'Sócia', 'socia@exemplo.test', 'x', 'socio')")
            .bind(esc)
            .execute(&pool)
            .await
            .unwrap();
        let cli = crate::pipeline::criar_cliente(&pool, "Padaria Ficticia", None, None, None).await.unwrap();
        sqlx::query("UPDATE clientes SET escritorio_id = ? WHERE id = ?").bind(esc).bind(cli.id).execute(&pool).await.unwrap();
        let emails = || async { sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM emails_sistema").fetch_one(&pool).await.unwrap() };

        let a = [achado("alta", 30_000), achado("alta", 10_000), achado("media", 5)];
        assert_eq!(alertar_conferencia(&pool, cli.id, &a).await.unwrap(), 2);
        assert_eq!(emails().await, 1, "um e-mail com os dois");
        let corpo: String = sqlx::query_scalar("SELECT corpo FROM emails_sistema").fetch_one(&pool).await.unwrap();
        assert!(corpo.contains("2 problemas (o maior, de R$ 300,00)"), "{corpo}");
        // mesma conferência de novo: nada novo
        assert_eq!(alertar_conferencia(&pool, cli.id, &a).await.unwrap(), 0);
        // um se resolve e depois volta: avisa de novo
        alertar_conferencia(&pool, cli.id, &a[..1]).await.unwrap();
        sqlx::query("UPDATE emails_sistema SET status = 'enviado'").execute(&pool).await.unwrap();
        assert_eq!(alertar_conferencia(&pool, cli.id, &a).await.unwrap(), 1);
        assert_eq!(emails().await, 2);

        assert!(alertar_suspensas(&pool, cli.id, 9, 12, 77_000).await.unwrap());
        assert!(!alertar_suspensas(&pool, cli.id, 9, 12, 77_000).await.unwrap());
    }
}
