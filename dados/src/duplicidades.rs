//! Duplicidade ENTRE fontes: o mesmo dinheiro entrando duas vezes (a venda
//! na planilha do cliente e no ERP, a conta de luz no contas a pagar e no
//! livro caixa). Critério determinístico: mesmo tipo, mesmo valor ao
//! centavo, datas a até 3 dias, fontes diferentes, nenhum cancelado.
//!
//! Nada sai da DRE sozinho: o contador decide. "Ignorar" um lado o deixa fora
//! dos cálculos (como cancelado) e a decisão vale nas próximas ingestões;
//! "não é duplicado" some da lista. As duas decisões podem ser desfeitas.

use serde::Serialize;
use sqlx::{Row, SqlitePool};

pub const DIAS_DE_TOLERANCIA: i64 = 3;

#[derive(Debug, Clone, Serialize)]
pub struct Lado {
    pub id: i64,
    pub fonte: String,
    pub fonte_tipo: String,
    pub data: String,
    pub descricao: Option<String>,
    pub categoria: Option<String>,
    pub contraparte: Option<String>,
    pub valor: f64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Par {
    pub tipo: String,
    pub a: Lado,
    pub b: Lado,
    /// Qual lado a regra sugere ignorar: o que veio da planilha, se o outro
    /// veio de uma fonte estruturada (ERP, NF-e); senão, o mais recente.
    pub sugerido_ignorar: i64,
    /// Repetido dentro da mesma fonte (a mesma linha duas vezes na planilha).
    pub mesma_fonte: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Decisao {
    pub id: i64,
    pub decisao: String,
    pub lancamento_id: i64,
    pub outro_id: i64,
    pub descricao: Option<String>,
    pub valor: f64,
    pub decidido_por: Option<String>,
    pub decidido_em: String,
}

const SQL_LADO: &str = "SELECT l.id, f.nome, f.tipo, l.data_competencia, l.descricao, c.nome, cp.nome, l.valor, l.status
    FROM lancamentos l JOIN fontes f ON f.id = l.fonte_id
    LEFT JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id
    WHERE l.id = ?";

async fn lado(pool: &SqlitePool, id: i64) -> Result<Lado, sqlx::Error> {
    let r = sqlx::query(SQL_LADO).bind(id).fetch_one(pool).await?;
    Ok(Lado {
        id: r.get(0),
        fonte: r.get(1),
        fonte_tipo: r.get(2),
        data: r.get(3),
        descricao: r.get(4),
        categoria: r.get(5),
        contraparte: r.get(6),
        valor: r.get(7),
        status: r.get(8),
    })
}

fn de_planilha(tipo: &str) -> bool {
    tipo == "planilha" || tipo == "planilha_lida"
}

/// Pares suspeitos ainda sem decisão (até `limite`).
pub async fn listar(pool: &SqlitePool, cliente_id: i64, limite: i64) -> Result<Vec<Par>, sqlx::Error> {
    listar_do_mes(pool, cliente_id, None, limite).await
}

/// Como [`listar`]; com `competencia`, só os pares com ao menos um lado no mês.
pub async fn listar_do_mes(pool: &SqlitePool, cliente_id: i64, competencia: Option<&str>, limite: i64) -> Result<Vec<Par>, sqlx::Error> {
    // repetido na mesma fonte: mesma data, tipo, valor, descrição e contraparte (a conta da
    // qualidade do mês usa o mesmo critério). Cada cópia forma par com a primeira.
    let repetidos: Vec<(i64, i64, String)> = sqlx::query_as(
        "WITH g AS (
            SELECT id, tipo, FIRST_VALUE(id) OVER w AS primeiro, ROW_NUMBER() OVER w AS n FROM lancamentos
             WHERE cliente_id = ?1 AND status <> 'cancelado' AND (?2 IS NULL OR (data_competencia >= ?2 || '-01' AND data_competencia < date(?2 || '-01', '+1 month')))
             WINDOW w AS (PARTITION BY fonte_id, tipo, CAST(ROUND(valor * 100) AS INTEGER), data_competencia, COALESCE(contraparte_id, -1), COALESCE(descricao, '') ORDER BY id))
         SELECT g.primeiro, g.id, g.tipo FROM g
         WHERE g.n > 1 AND NOT EXISTS (SELECT 1 FROM duplicidades d
                           WHERE (d.lancamento_id = g.primeiro AND d.outro_id = g.id) OR (d.lancamento_id = g.id AND d.outro_id = g.primeiro))
         ORDER BY g.id DESC LIMIT ?3",
    )
    .bind(cliente_id)
    .bind(competencia)
    .bind(limite)
    .fetch_all(pool)
    .await?;
    let mut saida = Vec::with_capacity(repetidos.len());
    for (ia, ib, tipo) in repetidos {
        let (a, b) = (lado(pool, ia).await?, lado(pool, ib).await?);
        let sugerido_ignorar = b.id;
        saida.push(Par { tipo, a, b, sugerido_ignorar, mesma_fonte: true });
    }
    let limite = limite - saida.len() as i64;
    if limite <= 0 {
        return Ok(saida);
    }
    // duplicidade entre fontes: com uma fonte só, nem cruza os lançamentos (200 mil: 0,5 s → ms)
    let duas_fontes: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM lancamentos WHERE cliente_id = ?1 AND status <> 'cancelado'
           AND fonte_id <> (SELECT fonte_id FROM lancamentos WHERE cliente_id = ?1 AND status <> 'cancelado' LIMIT 1) LIMIT 1",
    )
    .bind(cliente_id)
    .fetch_optional(pool)
    .await?;
    if duas_fontes.is_none() {
        return Ok(saida);
    }
    // Parte das fontes menores: cada par tem ao menos um lado fora da maior fonte, então
    // não precisa varrer os 200 mil lançamentos da planilha principal (0,9 s → 30 ms).
    // CROSS JOIN fixa `a` (as fontes menores) por fora; sem ele o SQLite pode inverter.
    let pares: Vec<(i64, i64, String)> = sqlx::query_as(
        "WITH maior AS (SELECT f.id FROM fontes f WHERE f.cliente_id = ?1
                        ORDER BY (SELECT COUNT(*) FROM lancamentos l WHERE l.fonte_id = f.id) DESC, f.id LIMIT 1)
         SELECT MIN(a.id, b.id), MAX(a.id, b.id), a.tipo FROM lancamentos a
         CROSS JOIN lancamentos b ON b.cliente_id = a.cliente_id AND b.fonte_id <> a.fonte_id AND b.tipo = a.tipo
              AND CAST(ROUND(b.valor * 100) AS INTEGER) = CAST(ROUND(a.valor * 100) AS INTEGER)
              AND b.data_competencia BETWEEN date(a.data_competencia, '-' || ?2 || ' days') AND date(a.data_competencia, '+' || ?2 || ' days')
              AND (b.fonte_id = (SELECT id FROM maior) OR b.id > a.id)
         WHERE a.cliente_id = ?1 AND a.fonte_id <> (SELECT id FROM maior)
           AND a.status <> 'cancelado' AND b.status <> 'cancelado'
           AND (?4 IS NULL OR substr(a.data_competencia, 1, 7) = ?4 OR substr(b.data_competencia, 1, 7) = ?4)
           AND NOT EXISTS (SELECT 1 FROM duplicidades d
                           WHERE (d.lancamento_id = a.id AND d.outro_id = b.id) OR (d.lancamento_id = b.id AND d.outro_id = a.id))
         ORDER BY MAX(a.data_competencia, b.data_competencia) DESC, 1 LIMIT ?3",
    )
    .bind(cliente_id)
    .bind(DIAS_DE_TOLERANCIA)
    .bind(limite)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    for (ia, ib, tipo) in pares {
        let (a, b) = (lado(pool, ia).await?, lado(pool, ib).await?);
        let sugerido_ignorar = match (de_planilha(&a.fonte_tipo), de_planilha(&b.fonte_tipo)) {
            (true, false) => a.id,
            (false, true) => b.id,
            _ => b.id,
        };
        saida.push(Par { tipo, a, b, sugerido_ignorar, mesma_fonte: false });
    }
    Ok(saida)
}

/// Quantos pares suspeitos sem decisão (para o painel e a importação).
pub async fn contar(pool: &SqlitePool, cliente_id: i64) -> Result<i64, sqlx::Error> {
    Ok(listar(pool, cliente_id, 1000).await?.len() as i64)
}

#[derive(Debug, thiserror::Error)]
pub enum ErroDuplicidade {
    #[error("{0}")]
    Invalido(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

async fn do_cliente(pool: &SqlitePool, cliente_id: i64, id: i64) -> Result<String, ErroDuplicidade> {
    let s: Option<String> = sqlx::query_scalar("SELECT status FROM lancamentos WHERE id = ? AND cliente_id = ?").bind(id).bind(cliente_id).fetch_optional(pool).await?;
    s.ok_or_else(|| ErroDuplicidade::Invalido(format!("lançamento {id} não encontrado")))
}

/// "É duplicado": `ignorar` sai dos cálculos; `manter` fica.
pub async fn ignorar(pool: &SqlitePool, cliente_id: i64, ignorar: i64, manter: i64, usuario: &str) -> Result<(), ErroDuplicidade> {
    if ignorar == manter {
        return Err(ErroDuplicidade::Invalido("escolha dois lançamentos diferentes".into()));
    }
    let status = do_cliente(pool, cliente_id, ignorar).await?;
    do_cliente(pool, cliente_id, manter).await?;
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO duplicidades (cliente_id, lancamento_id, outro_id, decisao, status_anterior, decidido_por) VALUES (?, ?, ?, 'ignorar', ?, ?)
         ON CONFLICT (lancamento_id, outro_id) DO UPDATE SET decisao = 'ignorar', decidido_por = excluded.decidido_por, decidido_em = datetime('now')",
    )
    .bind(cliente_id)
    .bind(ignorar)
    .bind(manter)
    .bind(&status)
    .bind(usuario)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE lancamentos SET status = 'cancelado' WHERE id = ?").bind(ignorar).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

/// "Não é duplicado": os dois ficam e o par sai da lista.
pub async fn manter_ambos(pool: &SqlitePool, cliente_id: i64, a: i64, b: i64, usuario: &str) -> Result<(), ErroDuplicidade> {
    do_cliente(pool, cliente_id, a).await?;
    do_cliente(pool, cliente_id, b).await?;
    sqlx::query("INSERT OR IGNORE INTO duplicidades (cliente_id, lancamento_id, outro_id, decisao, decidido_por) VALUES (?, ?, ?, 'manter', ?)")
        .bind(cliente_id)
        .bind(a.min(b))
        .bind(a.max(b))
        .bind(usuario)
        .execute(pool)
        .await?;
    Ok(())
}

/// Decisões tomadas (para conferir e desfazer).
pub async fn decisoes(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Decisao>, sqlx::Error> {
    let linhas = sqlx::query(
        "SELECT d.id, d.decisao, d.lancamento_id, d.outro_id, l.descricao, l.valor, d.decidido_por, d.decidido_em
         FROM duplicidades d JOIN lancamentos l ON l.id = d.lancamento_id WHERE d.cliente_id = ? ORDER BY d.id DESC LIMIT 200",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    Ok(linhas
        .iter()
        .map(|r| Decisao {
            id: r.get(0),
            decisao: r.get(1),
            lancamento_id: r.get(2),
            outro_id: r.get(3),
            descricao: r.get(4),
            valor: r.get(5),
            decidido_por: r.get(6),
            decidido_em: r.get(7),
        })
        .collect())
}

/// Desfaz uma decisão; quem estava ignorado volta ao status anterior.
pub async fn desfazer(pool: &SqlitePool, cliente_id: i64, decisao_id: i64) -> Result<(), ErroDuplicidade> {
    let d: Option<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT lancamento_id, decisao, status_anterior FROM duplicidades WHERE id = ? AND cliente_id = ?")
            .bind(decisao_id)
            .bind(cliente_id)
            .fetch_optional(pool)
            .await?;
    let Some((lanc, decisao, anterior)) = d else { return Err(ErroDuplicidade::Invalido("decisão não encontrada".into())) };
    let mut tx = pool.begin().await?;
    if decisao == "ignorar" {
        sqlx::query("UPDATE lancamentos SET status = ? WHERE id = ?").bind(anterior.unwrap_or_else(|| "quitado".into())).bind(lanc).execute(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM duplicidades WHERE id = ?").bind(decisao_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
