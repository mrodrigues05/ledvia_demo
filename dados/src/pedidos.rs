//! Pedidos de pendência ao cliente.
//!
//! O motor separa o que o escritório resolve sozinho (há sugestão de
//! categoria ou de conciliação) do que só o cliente sabe (movimento no banco
//! sem lançamento correspondente, lançamento sem categoria e sem histórico).
//! O rascunho é montado por regra, sem IA; o escritório edita e aprova, e o
//! envio entra na caixa de saída de avisos. Nada sai sem aprovação.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::util::formatar_reais;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemPedido {
    /// movimento | lancamento
    pub tipo: String,
    pub ref_id: i64,
    pub data: String,
    pub descricao: Option<String>,
    pub valor: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Rascunho {
    pub assunto: String,
    pub corpo: String,
    pub itens: Vec<ItemPedido>,
    /// Pendências que o escritório resolve sozinho (há sugestão) e por isso ficaram fora.
    pub resolvidas_pelo_escritorio: usize,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Pedido {
    pub id: i64,
    pub cliente_id: i64,
    pub status: String,
    pub assunto: String,
    pub corpo: String,
    #[sqlx(json)]
    pub itens: Vec<ItemPedido>,
    pub criado_em: String,
    pub enviado_em: Option<String>,
    pub avisos: i64,
    pub resposta: Option<String>,
    pub respondido_em: Option<String>,
    pub resolvido_em: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ErroPedido {
    #[error("{0}")]
    Invalido(String),
    #[error("pedido não encontrado")]
    NaoEncontrado,
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

const MAX_ITENS: i64 = 40;

fn data_br(d: &str) -> String {
    let p: Vec<&str> = d.get(..10).unwrap_or(d).split('-').collect();
    if p.len() == 3 { format!("{}/{}/{}", p[2], p[1], p[0]) } else { d.to_string() }
}

/// Uma linha por item; itens com a mesma descrição e o mesmo valor (tarifas
/// mensais, por exemplo) viram uma linha só, com a quantidade e o período.
fn linhas(c: &mut String, itens: &[&ItemPedido]) {
    let mut grupos: Vec<(String, i64, Vec<&str>)> = Vec::new();
    for i in itens {
        let d = i.descricao.clone().unwrap_or_else(|| "sem descrição".into());
        let v = (i.valor * 100.0).round() as i64;
        match grupos.iter_mut().find(|(gd, gv, _)| *gd == d && *gv == v) {
            Some(g) => g.2.push(&i.data),
            None => grupos.push((d, v, vec![&i.data])),
        }
    }
    for (d, v, mut datas) in grupos {
        let valor = formatar_reais(v as f64 / 100.0);
        if datas.len() == 1 {
            c.push_str(&format!("• {} · {d} · {valor}\n", data_br(datas[0])));
        } else {
            datas.sort();
            c.push_str(&format!("• {d} · {valor} cada · {}× (de {} a {})\n", datas.len(), data_br(datas[0]), data_br(datas[datas.len() - 1])));
        }
    }
}

/// Texto padrão do pedido a partir dos itens (o escritório pode editar antes de enviar).
pub fn texto(nome_cliente: &str, escritorio: &str, itens: &[ItemPedido]) -> (String, String) {
    let movs: Vec<&ItemPedido> = itens.iter().filter(|i| i.tipo == "movimento").collect();
    let lancs: Vec<&ItemPedido> = itens.iter().filter(|i| i.tipo == "lancamento").collect();
    let mut c = format!("Olá! Para fecharmos o mês da {nome_cliente}, precisamos de algumas informações que só vocês têm.\n");
    if !movs.is_empty() {
        c.push_str("\nMovimentos no banco sem lançamento correspondente. O que foi cada um (e, se tiver, o comprovante)?\n");
        linhas(&mut c, &movs);
    }
    if !lancs.is_empty() {
        c.push_str("\nLançamentos sem categoria. A que se referem?\n");
        linhas(&mut c, &lancs);
    }
    c.push_str(&format!("\nVocê pode responder pelo portal Ledvia, em Pendências. Obrigado!\n{escritorio}"));
    (format!("{nome_cliente}: {} para o fechamento", crate::util::qtd(itens.len(), "pendência", "pendências")), c)
}

/// Monta o rascunho com o que só o cliente sabe responder.
pub async fn rascunho(pool: &SqlitePool, cliente_id: i64, escritorio: &str) -> Result<Rascunho, sqlx::Error> {
    let nome: String = sqlx::query_scalar("SELECT nome FROM clientes WHERE id = ?").bind(cliente_id).fetch_one(pool).await?;
    let com_sugestao_mov: HashSet<i64> = crate::higiene::sugestoes_conciliacao(pool, cliente_id, 500)
        .await?
        .into_iter()
        .filter(|s| !s.candidatos.is_empty())
        .map(|s| s.movimento_id)
        .collect();
    let com_sugestao_cat: HashSet<i64> =
        crate::higiene::sugestoes_categoria(pool, cliente_id, 500).await?.into_iter().map(|s| s.lancamento_id).collect();
    // movimentos já pedidos em um pedido aberto não entram de novo
    let abertos: Vec<(String,)> =
        sqlx::query_as("SELECT itens FROM pedidos_pendencia WHERE cliente_id = ? AND status IN ('rascunho', 'enviado', 'respondido')")
            .bind(cliente_id)
            .fetch_all(pool)
            .await?;
    let ja: HashSet<(String, i64)> = abertos
        .iter()
        .flat_map(|(j,)| serde_json::from_str::<Vec<ItemPedido>>(j).unwrap_or_default())
        .map(|i| (i.tipo, i.ref_id))
        .collect();

    let movs: Vec<(i64, String, Option<String>, i64)> = sqlx::query_as(
        "SELECT id, data, descricao, CAST(ROUND(valor * 100) AS INTEGER) FROM movimentos_bancarios
         WHERE cliente_id = ? AND lancamento_id IS NULL ORDER BY valor DESC, id",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    let lancs: Vec<(i64, String, Option<String>, i64)> = sqlx::query_as(
        "SELECT id, data_competencia, descricao, CAST(ROUND(valor * 100) AS INTEGER) FROM lancamentos
         WHERE cliente_id = ? AND categoria_id IS NULL AND status <> 'cancelado' ORDER BY valor DESC, id",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;

    let mut resolvidas = 0;
    let mut itens = Vec::new();
    for (id, data, descricao, c) in movs {
        if com_sugestao_mov.contains(&id) {
            resolvidas += 1;
        } else if !ja.contains(&("movimento".to_string(), id)) {
            itens.push(ItemPedido { tipo: "movimento".into(), ref_id: id, data, descricao, valor: c as f64 / 100.0 });
        }
    }
    for (id, data, descricao, c) in lancs {
        if com_sugestao_cat.contains(&id) {
            resolvidas += 1;
        } else if !ja.contains(&("lancamento".to_string(), id)) {
            itens.push(ItemPedido { tipo: "lancamento".into(), ref_id: id, data, descricao, valor: c as f64 / 100.0 });
        }
    }
    itens.truncate(MAX_ITENS as usize);
    let (assunto, corpo) = texto(&nome, escritorio, &itens);
    Ok(Rascunho { assunto, corpo, itens, resolvidas_pelo_escritorio: resolvidas })
}

const SELECT: &str = "SELECT id, cliente_id, status, assunto, corpo, itens, criado_em, enviado_em, avisos, resposta, respondido_em, resolvido_em
                      FROM pedidos_pendencia";

pub async fn obter(pool: &SqlitePool, cliente_id: i64, id: i64) -> Result<Pedido, ErroPedido> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE id = ? AND cliente_id = ?")))
        .bind(id)
        .bind(cliente_id)
        .fetch_optional(pool)
        .await?
        .ok_or(ErroPedido::NaoEncontrado)
}

/// Pedidos do cliente; `so_enviados` esconde rascunhos e cancelados (visão do cliente final).
pub async fn listar(pool: &SqlitePool, cliente_id: i64, so_enviados: bool) -> Result<Vec<Pedido>, sqlx::Error> {
    let filtro = if so_enviados { " AND status IN ('enviado', 'respondido', 'resolvido')" } else { "" };
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE cliente_id = ?{filtro} ORDER BY id DESC LIMIT 100")))
        .bind(cliente_id)
        .fetch_all(pool)
        .await
}

pub async fn criar(pool: &SqlitePool, cliente_id: i64, usuario: Option<i64>, assunto: &str, corpo: &str, itens: &[ItemPedido]) -> Result<Pedido, ErroPedido> {
    if assunto.trim().is_empty() || corpo.trim().is_empty() {
        return Err(ErroPedido::Invalido("assunto e texto são obrigatórios".into()));
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO pedidos_pendencia (cliente_id, assunto, corpo, itens, criado_por) VALUES (?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(cliente_id)
    .bind(assunto.trim())
    .bind(corpo.trim())
    .bind(serde_json::to_string(itens).unwrap_or_else(|_| "[]".into()))
    .bind(usuario)
    .fetch_one(pool)
    .await?;
    obter(pool, cliente_id, id).await
}

/// Aprova e envia: um aviso por acesso ativo do cliente, na caixa de saída.
/// Sem acesso de cliente, o pedido não sai (o escritório copia o texto e envia por outro canal).
pub async fn enviar(pool: &SqlitePool, cliente_id: i64, id: i64) -> Result<Pedido, ErroPedido> {
    let p = obter(pool, cliente_id, id).await?;
    if p.status != "rascunho" {
        return Err(ErroPedido::Invalido("só um rascunho pode ser enviado".into()));
    }
    let destinos: Vec<(i64, String)> = sqlx::query_as("SELECT id, email FROM usuarios WHERE cliente_id = ? AND papel = 'cliente' AND ativo = 1")
        .bind(cliente_id)
        .fetch_all(pool)
        .await?;
    if destinos.is_empty() {
        return Err(ErroPedido::Invalido(
            "a empresa não tem acesso de cliente ativo; convide alguém em Equipe e acesso ou copie o texto e envie por outro canal".into(),
        ));
    }
    let mut tx = pool.begin().await?;
    for (uid, email) in &destinos {
        sqlx::query("INSERT INTO avisos (cliente_id, usuario_id, canal, destino, assunto, corpo) VALUES (?, ?, 'email', ?, ?, ?)")
            .bind(cliente_id)
            .bind(uid)
            .bind(email)
            .bind(&p.assunto)
            .bind(&p.corpo)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE pedidos_pendencia SET status = 'enviado', enviado_em = datetime('now'), avisos = ? WHERE id = ?")
        .bind(destinos.len() as i64)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    obter(pool, cliente_id, id).await
}

/// Resposta do cliente final pelo portal.
pub async fn responder(pool: &SqlitePool, cliente_id: i64, id: i64, resposta: &str) -> Result<Pedido, ErroPedido> {
    let p = obter(pool, cliente_id, id).await?;
    if !matches!(p.status.as_str(), "enviado" | "respondido") {
        return Err(ErroPedido::Invalido("este pedido não está aberto para resposta".into()));
    }
    let r = resposta.trim();
    if r.is_empty() || r.len() > 20_000 {
        return Err(ErroPedido::Invalido("escreva a resposta (até 20 mil caracteres)".into()));
    }
    sqlx::query("UPDATE pedidos_pendencia SET status = 'respondido', resposta = ?, respondido_em = datetime('now') WHERE id = ?")
        .bind(r)
        .bind(id)
        .execute(pool)
        .await?;
    obter(pool, cliente_id, id).await
}

/// Escritório encerra o pedido: `resolvido` (já tratado) ou `cancelado` (rascunho descartado).
pub async fn encerrar(pool: &SqlitePool, cliente_id: i64, id: i64, cancelar: bool) -> Result<Pedido, ErroPedido> {
    let p = obter(pool, cliente_id, id).await?;
    let ok = if cancelar { p.status == "rascunho" } else { matches!(p.status.as_str(), "enviado" | "respondido") };
    if !ok {
        return Err(ErroPedido::Invalido(if cancelar { "só um rascunho pode ser descartado" } else { "só um pedido enviado pode ser resolvido" }.into()));
    }
    let novo = if cancelar { "cancelado" } else { "resolvido" };
    sqlx::query("UPDATE pedidos_pendencia SET status = ?, resolvido_em = datetime('now') WHERE id = ?").bind(novo).bind(id).execute(pool).await?;
    obter(pool, cliente_id, id).await
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn rascunho_aprovacao_envio_e_resposta() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let r = rascunho(&pool, c, "Escritório E").await.unwrap();
        assert!(!r.itens.is_empty(), "a demo tem pendências que só o cliente sabe");
        assert!(r.corpo.contains("portal Ledvia"));
        // a tarifa mensal da demo aparece agrupada numa linha só
        assert!(r.corpo.contains("cada ·"), "{}", r.corpo);
        // nenhum item com sugestão entra no pedido
        let sug: HashSet<i64> = crate::higiene::sugestoes_conciliacao(&pool, c, 500).await.unwrap().into_iter().map(|s| s.movimento_id).collect();
        assert!(r.itens.iter().filter(|i| i.tipo == "movimento").all(|i| !sug.contains(&i.ref_id)));

        let p = criar(&pool, c, None, &r.assunto, &r.corpo, &r.itens).await.unwrap();
        assert_eq!(p.status, "rascunho");
        // itens já pedidos não se repetem no próximo rascunho
        assert!(rascunho(&pool, c, "E").await.unwrap().itens.is_empty());
        // sem acesso de cliente, não envia
        assert!(matches!(enviar(&pool, c, p.id).await, Err(ErroPedido::Invalido(_))));
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('E') RETURNING id").fetch_one(&pool).await.unwrap();
        sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel, cliente_id) VALUES (?, 'Ana', 'ana@x.com', 'h', 'cliente', ?)")
            .bind(esc)
            .bind(c)
            .execute(&pool)
            .await
            .unwrap();
        assert!(responder(&pool, c, p.id, "x").await.is_err(), "rascunho não recebe resposta");
        let p = enviar(&pool, c, p.id).await.unwrap();
        assert_eq!((p.status.as_str(), p.avisos), ("enviado", 1));
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM avisos WHERE cliente_id = ? AND assunto = ?").bind(c).bind(&p.assunto).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1);
        assert!(enviar(&pool, c, p.id).await.is_err(), "não reenvia");
        let p = responder(&pool, c, p.id, "O PIX de 12/11 foi um aporte do sócio.").await.unwrap();
        assert_eq!(p.status, "respondido");
        let p = encerrar(&pool, c, p.id, false).await.unwrap();
        assert_eq!(p.status, "resolvido");
        assert_eq!(listar(&pool, c, true).await.unwrap().len(), 1);
        assert!(matches!(obter(&pool, c + 999, p.id).await, Err(ErroPedido::NaoEncontrado)));
    }
}
