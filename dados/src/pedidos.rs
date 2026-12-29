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
    /// Perguntas que o fechamento do mês em aberto sugere (já no texto); valem mesmo sem extrato.
    pub perguntas: Vec<String>,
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
    pub lembretes: i64,
    pub lembrado_em: Option<String>,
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
    texto_com_perguntas(nome_cliente, escritorio, itens, &[])
}

/// Como [`texto`], com as perguntas do fechamento no fim.
pub fn texto_com_perguntas(nome_cliente: &str, escritorio: &str, itens: &[ItemPedido], perguntas: &[String]) -> (String, String) {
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
    if !perguntas.is_empty() {
        c.push_str("\nSobre o fechamento do mês:\n");
        for p in perguntas {
            c.push_str(&format!("• {p}\n"));
        }
    }
    // no portal do cliente o menu se chama "Pedidos"
    c.push_str(&format!("\nVocê pode responder pelo portal Ledvia, em Pedidos. Obrigado!\n{escritorio}"));
    (format!("{nome_cliente}: {} para o fechamento", crate::util::qtd(itens.len() + perguntas.len(), "pendência", "pendências")), c)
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
    let abertos: Vec<(String, String)> =
        sqlx::query_as("SELECT itens, corpo FROM pedidos_pendencia WHERE cliente_id = ? AND status IN ('rascunho', 'enviado', 'respondido')")
            .bind(cliente_id)
            .fetch_all(pool)
            .await?;
    let ja: HashSet<(String, i64)> = abertos
        .iter()
        .flat_map(|(j, _)| serde_json::from_str::<Vec<ItemPedido>>(j).unwrap_or_default())
        .map(|i| (i.tipo, i.ref_id))
        .collect();

    let movs: Vec<(i64, String, Option<String>, i64)> = sqlx::query_as(
        "SELECT id, data, descricao, CAST(ROUND(valor * 100) AS INTEGER) FROM movimentos_bancarios
         WHERE cliente_id = ? AND origem = 'banco' AND lancamento_id IS NULL ORDER BY valor DESC, id",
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
    // as perguntas do fechamento mais recente ainda não aprovado (não dependem do extrato);
    // a que já está no texto de um pedido aberto não entra de novo
    let sugeridas: Option<String> = sqlx::query_scalar(
        "SELECT json_extract(explicacao, '$.perguntas_para_o_cliente') FROM fechamentos
         WHERE cliente_id = ? AND status <> 'revisado' ORDER BY competencia DESC LIMIT 1",
    )
    .bind(cliente_id)
    .fetch_optional(pool)
    .await?
    .flatten();
    let perguntas: Vec<String> = sugeridas
        .and_then(|j| serde_json::from_str::<Vec<String>>(&j).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty() && !abertos.iter().any(|(_, corpo)| corpo.contains(p.as_str())))
        .collect();
    let (assunto, corpo) = texto_com_perguntas(&nome, escritorio, &itens, &perguntas);
    Ok(Rascunho { assunto, corpo, itens, perguntas, resolvidas_pelo_escritorio: resolvidas })
}

const SELECT: &str = "SELECT id, cliente_id, status, assunto, corpo, itens, criado_em, enviado_em, avisos, resposta, respondido_em, resolvido_em, lembretes, lembrado_em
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

/// Aprova e envia. Cria o link de resposta (sem login, vale 30 dias) e põe na
/// caixa de saída um e-mail por acesso ativo do cliente e, com a API do WhatsApp
/// configurada e o número da empresa, uma mensagem de WhatsApp. Sem nenhum dos
/// dois, o pedido fica enviado e o escritório manda o link pelo atalho do WhatsApp.
pub async fn enviar(pool: &SqlitePool, cofre: &crate::cofre::Cofre, cliente_id: i64, id: i64, envio: &Envio) -> Result<Pedido, ErroPedido> {
    let p = obter(pool, cliente_id, id).await?;
    if p.status != "rascunho" {
        return Err(ErroPedido::Invalido("só um rascunho pode ser enviado".into()));
    }
    let destinos: Vec<(i64, String)> = sqlx::query_as("SELECT id, email FROM usuarios WHERE cliente_id = ? AND papel = 'cliente' AND ativo = 1")
        .bind(cliente_id)
        .fetch_all(pool)
        .await?;
    let (cliente, escritorio, whatsapp) = nomes(pool, cliente_id).await?;
    let token = token_aleatorio();
    let link = link_publico(&envio.app_url, &token);
    let corpo_email = format!("{}\n\nPara responder item por item, sem senha (e mandar foto do comprovante): {link}", p.corpo);
    let mut tx = pool.begin().await?;
    let mut avisos = 0i64;
    for (uid, email) in &destinos {
        sqlx::query("INSERT INTO avisos (cliente_id, usuario_id, canal, destino, assunto, corpo) VALUES (?, ?, 'email', ?, ?, ?)")
            .bind(cliente_id)
            .bind(uid)
            .bind(email)
            .bind(&p.assunto)
            .bind(&corpo_email)
            .execute(&mut *tx)
            .await?;
        avisos += 1;
    }
    if let (true, Some(n)) = (envio.whatsapp_api, &whatsapp) {
        let v = valor(&p.itens, &[]);
        sqlx::query("INSERT INTO avisos (cliente_id, canal, destino, assunto, corpo) VALUES (?, 'whatsapp', ?, ?, ?)")
            .bind(cliente_id)
            .bind(n)
            .bind(&p.assunto)
            .bind(mensagem_whatsapp(&escritorio, &cliente, &v, &link, false))
            .execute(&mut *tx)
            .await?;
        avisos += 1;
    }
    sqlx::query(
        "UPDATE pedidos_pendencia SET status = 'enviado', enviado_em = datetime('now'), avisos = ?,
         link_hash = ?, link_cifrado = ?, link_expira = datetime('now', ?) WHERE id = ?",
    )
    .bind(avisos)
    .bind(crate::util::sha256_hex(token.as_bytes()))
    .bind(cofre.cifrar(&serde_json::Value::from(token.clone())))
    .bind(format!("+{DIAS_LINK} days"))
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    obter(pool, cliente_id, id).await
}

/// 32 bytes aleatórios em hexadecimal (o token do link).
fn token_aleatorio() -> String {
    use chacha20poly1305::aead::rand_core::RngCore;
    let mut b = [0u8; 32];
    chacha20poly1305::aead::OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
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
    // encerrado, o link de resposta para de valer
    sqlx::query("UPDATE pedidos_pendencia SET status = ?, resolvido_em = datetime('now'), link_expira = datetime('now') WHERE id = ?")
        .bind(novo)
        .bind(id)
        .execute(pool)
        .await?;
    obter(pool, cliente_id, id).await
}

/// O escritório devolveu um item ao cliente (resposta errada): respostas até `ate_resposta`
/// não contam mais para o item, e a nota aparece no link.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Devolucao {
    pub id: i64,
    pub tipo: String,
    pub ref_id: i64,
    pub nota: String,
    pub ate_resposta: i64,
    pub usuario: Option<String>,
    pub criada_em: String,
}

pub async fn devolucoes(pool: &SqlitePool, pedido_id: i64) -> Result<Vec<Devolucao>, sqlx::Error> {
    sqlx::query_as("SELECT id, tipo, ref_id, nota, ate_resposta, usuario, criada_em FROM pedido_devolucoes WHERE pedido_id = ? ORDER BY id")
        .bind(pedido_id)
        .fetch_all(pool)
        .await
}

/// Devolve ao cliente itens que vieram com resposta errada: o item reabre no mesmo link (as
/// respostas de antes ficam no histórico, mas não contam) e o pedido volta a esperar o cliente.
pub async fn devolver(pool: &SqlitePool, cliente_id: i64, id: i64, tipo: &str, refs: &[i64], nota: &str, usuario: &str) -> Result<Pedido, ErroPedido> {
    let p = obter(pool, cliente_id, id).await?;
    if !matches!(p.status.as_str(), "enviado" | "respondido") {
        return Err(ErroPedido::Invalido("só um pedido enviado pode voltar ao cliente".into()));
    }
    let nota = nota.trim();
    if nota.is_empty() || nota.chars().count() > MAX_TEXTO_ITEM {
        return Err(ErroPedido::Invalido(format!("escreva o que o cliente precisa corrigir (até {MAX_TEXTO_ITEM} caracteres)")));
    }
    if refs.is_empty() || refs.iter().any(|r| !p.itens.iter().any(|i| i.tipo == tipo && i.ref_id == *r)) {
        return Err(ErroPedido::Invalido("item não faz parte deste pedido".into()));
    }
    let mut tx = pool.begin().await?;
    let ate: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM pedido_respostas WHERE pedido_id = ?").bind(id).fetch_one(&mut *tx).await?;
    for r in refs {
        sqlx::query("INSERT INTO pedido_devolucoes (pedido_id, cliente_id, tipo, ref_id, nota, ate_resposta, usuario) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind(id)
            .bind(cliente_id)
            .bind(tipo)
            .bind(r)
            .bind(nota)
            .bind(ate)
            .bind(usuario)
            .execute(&mut *tx)
            .await?;
    }
    // volta a esperar o cliente; o link vale pelo menos mais uma semana
    sqlx::query("UPDATE pedidos_pendencia SET status = 'enviado', link_expira = MAX(COALESCE(link_expira, ''), datetime('now', '+7 days')) WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    obter(pool, cliente_id, id).await
}

/// Marca curta do estado dos pedidos do cliente (uma consulta, sem montar a lista): muda quando
/// o cliente responde, quando o escritório devolve ou encerra. A tela consulta a cada 30 s.
pub async fn versao(pool: &SqlitePool, cliente_id: i64) -> Result<String, sqlx::Error> {
    let (n, status, resp, dev): (i64, String, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(group_concat(id || status, ','), ''),
                (SELECT COALESCE(MAX(id), 0) FROM pedido_respostas WHERE cliente_id = ?1),
                (SELECT COUNT(*) FROM pedido_devolucoes WHERE cliente_id = ?1)
         FROM pedidos_pendencia WHERE cliente_id = ?1",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await?;
    Ok(format!("{n}:{}:{resp}:{dev}", crate::util::sha256_hex(status.as_bytes()).get(..12).unwrap_or("")))
}

/// Última devolução do item, se houver.
fn devolucao_do_item<'a>(devolucoes: &'a [Devolucao], tipo: &str, ref_id: i64) -> Option<&'a Devolucao> {
    devolucoes.iter().rev().find(|d| d.tipo == tipo && d.ref_id == ref_id)
}

/// Respostas que valem: sem as que vieram antes da última devolução do item.
pub fn respostas_validas(respostas: &[RespostaItem], devolucoes: &[Devolucao]) -> Vec<RespostaItem> {
    respostas
        .iter()
        .filter(|r| match (r.tipo.as_deref(), r.ref_id) {
            (Some(t), Some(i)) => devolucao_do_item(devolucoes, t, i).is_none_or(|d| r.id > d.ate_resposta),
            _ => true,
        })
        .cloned()
        .collect()
}

/// Como [`valor_com_geral`], com as devoluções: item devolvido só conta com resposta nova
/// (a resposta geral pelo portal deixa de valer para ele).
pub fn valor_com_devolucoes(itens: &[ItemPedido], respostas: &[RespostaItem], devolucoes: &[Devolucao], resposta_geral: bool) -> ValorPedido {
    let validas = respostas_validas(respostas, devolucoes);
    let (com_geral, sem_geral): (Vec<ItemPedido>, Vec<ItemPedido>) = itens.iter().cloned().partition(|i| resposta_geral && devolucao_do_item(devolucoes, &i.tipo, i.ref_id).is_none());
    let a = valor_com_geral(&com_geral, &validas, true);
    let b = valor_com_geral(&sem_geral, &validas, false);
    let c = |x: f64| (x * 100.0).round() as i64;
    let r = |x: i64| x as f64 / 100.0;
    ValorPedido {
        total: r(c(a.total) + c(b.total)),
        respondido: r(c(a.respondido) + c(b.respondido)),
        faltando: r(c(a.faltando) + c(b.faltando)),
        itens: a.itens + b.itens,
        itens_respondidos: a.itens_respondidos + b.itens_respondidos,
        itens_faltando: a.itens_faltando + b.itens_faltando,
    }
}

/// Notas das devoluções de itens ainda sem resposta nova (vão no link e no WhatsApp).
fn notas_abertas(itens: &[ItemPedido], respostas: &[RespostaItem], devolucoes: &[Devolucao]) -> Vec<String> {
    let validas = respostas_validas(respostas, devolucoes);
    let mut notas: Vec<String> = vec![];
    for i in itens {
        if let Some(d) = devolucao_do_item(devolucoes, &i.tipo, i.ref_id) {
            let respondeu = validas.iter().any(|r| r.tipo.as_deref() == Some(i.tipo.as_str()) && r.ref_id == Some(i.ref_id));
            let linha = format!("{}: {}", i.descricao.as_deref().unwrap_or("item"), d.nota);
            if !respondeu && !notas.contains(&linha) {
                notas.push(linha);
            }
        }
    }
    notas
}

// ---------- link de resposta, WhatsApp e respostas item a item ----------

/// Validade do link de resposta (sem login).
pub const DIAS_LINK: i64 = 30;
/// Lembretes automáticos: no máximo 2, a cada 3 dias sem resposta.
pub const MAX_LEMBRETES: i64 = 2;
pub const DIAS_ENTRE_LEMBRETES: i64 = 3;
const MAX_RESPOSTAS: i64 = 200;
pub const MAX_TEXTO_ITEM: usize = 4000;

/// Como o pedido sai: endereço público (para o link) e se há API do WhatsApp configurada.
#[derive(Debug, Clone, Default)]
pub struct Envio {
    pub app_url: String,
    pub whatsapp_api: bool,
}

/// Quanto o pedido representa em reais e quanto ainda falta explicar (em código, ao centavo).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ValorPedido {
    pub total: f64,
    pub respondido: f64,
    pub faltando: f64,
    pub itens: usize,
    pub itens_respondidos: usize,
    pub itens_faltando: usize,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RespostaItem {
    pub id: i64,
    pub tipo: Option<String>,
    pub ref_id: Option<i64>,
    pub texto: String,
    pub anexo_nome: Option<String>,
    pub anexo_tipo: Option<String>,
    pub canal: String,
    pub criada_em: String,
}

/// Pedido com o valor em reais, as respostas e (para o escritório) o link e o atalho do WhatsApp.
#[derive(Debug, Clone, Serialize)]
pub struct PedidoDetalhe {
    #[serde(flatten)]
    pub pedido: Pedido,
    pub valor: ValorPedido,
    pub respostas: Vec<RespostaItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whatsapp_url: Option<String>,
    /// O que de fato saiu pela caixa de saída (e-mail, WhatsApp pela API).
    pub entrega: Entrega,
    /// O que o escritório escreveu além do texto padrão (uma pergunta a mais, um recado).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recado: Option<String>,
    /// Itens devolvidos ao cliente, com a nota.
    pub devolucoes: Vec<Devolucao>,
}

/// Mensagens do pedido na caixa de saída. "Enviado" só com `enviadas > 0`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Entrega {
    pub enviadas: i64,
    pub pendentes: i64,
    pub falhas: i64,
    /// Quando a primeira mensagem saiu de fato.
    pub primeira_em: Option<String>,
}

/// O cliente respondeu o pedido inteiro num texto só, pelo portal.
pub fn tem_resposta_geral(p: &Pedido) -> bool {
    p.resposta.as_deref().is_some_and(|r| !r.trim().is_empty())
}

/// Linhas do texto do pedido que não estão no texto padrão: o que o escritório
/// acrescentou (por exemplo, uma pergunta sobre a conta de luz).
pub fn recado(corpo: &str, padrao: &str) -> Option<String> {
    let base: HashSet<&str> = padrao.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    // pedidos antigos diziam "em Pendências": a linha mudou de nome, não é recado do escritório
    let extra: Vec<&str> = corpo.lines().map(str::trim).filter(|l| !l.is_empty() && !base.contains(l) && !l.starts_with("Você pode responder pelo portal Ledvia")).collect();
    (!extra.is_empty()).then(|| extra.join("\n"))
}

/// Mensagens que saíram (ou não) para este pedido: mesmo cliente e assunto, criadas no envio.
pub async fn entrega(pool: &SqlitePool, p: &Pedido) -> Result<Entrega, sqlx::Error> {
    let Some(desde) = p.enviado_em.as_deref() else { return Ok(Entrega::default()) };
    let (enviadas, pendentes, falhas, primeira_em): (i64, i64, i64, Option<String>) = sqlx::query_as(
        "SELECT COALESCE(SUM(status = 'enviado'), 0), COALESCE(SUM(status = 'pendente'), 0), COALESCE(SUM(status NOT IN ('enviado', 'pendente')), 0),
                MIN(CASE WHEN status = 'enviado' THEN enviado_em END)
         FROM avisos WHERE cliente_id = ? AND assunto = ? AND criado_em >= ?",
    )
    .bind(p.cliente_id)
    .bind(&p.assunto)
    .bind(desde)
    .fetch_one(pool)
    .await?;
    Ok(Entrega { enviadas, pendentes, falhas, primeira_em })
}

fn centavos(v: f64) -> i64 {
    (v.abs() * 100.0).round() as i64
}

/// Soma dos itens (em módulo: o que importa é quanto dinheiro está sem explicação)
/// e quanto já foi respondido. Um item conta como respondido com texto ou anexo.
pub fn valor(itens: &[ItemPedido], respostas: &[RespostaItem]) -> ValorPedido {
    valor_com_geral(itens, respostas, false)
}

/// Como [`valor`]; `resposta_geral`: o cliente respondeu o pedido inteiro num texto só, pelo
/// portal. Aí todo item conta como respondido (o escritório lê o texto), como pelo link.
pub fn valor_com_geral(itens: &[ItemPedido], respostas: &[RespostaItem], resposta_geral: bool) -> ValorPedido {
    let respondido = |i: &ItemPedido| {
        resposta_geral
            || respostas.iter().any(|r| r.tipo.as_deref() == Some(i.tipo.as_str()) && r.ref_id == Some(i.ref_id) && (!r.texto.trim().is_empty() || r.anexo_nome.is_some()))
    };
    let (mut total, mut resp, mut n_resp) = (0i64, 0i64, 0usize);
    for i in itens {
        total += centavos(i.valor);
        if respondido(i) {
            resp += centavos(i.valor);
            n_resp += 1;
        }
    }
    ValorPedido {
        total: total as f64 / 100.0,
        respondido: resp as f64 / 100.0,
        faltando: (total - resp) as f64 / 100.0,
        itens: itens.len(),
        itens_respondidos: n_resp,
        itens_faltando: itens.len() - n_resp,
    }
}

/// Número de WhatsApp só com dígitos, com o código do país. Aceita "(11) 98765-4321"
/// (assume Brasil, 55) ou "+351 912 345 678" (outro país, com +).
pub fn normalizar_whatsapp(entrada: &str) -> Result<String, String> {
    let digitos: String = entrada.chars().filter(char::is_ascii_digit).collect();
    let estrangeiro = entrada.trim_start().starts_with('+') && !digitos.starts_with("55");
    let n = if estrangeiro {
        digitos
    } else if (10..=11).contains(&digitos.len()) {
        format!("55{digitos}")
    } else {
        digitos
    };
    let ok = if estrangeiro { (8..=15).contains(&n.len()) } else { n.starts_with("55") && (12..=13).contains(&n.len()) };
    if ok { Ok(n) } else { Err("número de WhatsApp inválido: use DDD + número, por exemplo (11) 98765-4321".into()) }
}

/// Mesmo número? No Brasil, o WhatsApp às vezes manda o celular sem o 9 da frente.
pub fn mesmo_whatsapp(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let sem_nove = |n: &str| -> Option<String> {
        (n.starts_with("55") && n.len() == 13 && n.as_bytes()[4] == b'9').then(|| format!("{}{}", &n[..4], &n[5..]))
    };
    sem_nove(a).as_deref() == Some(b) || sem_nove(b).as_deref() == Some(a)
}

fn codificar_url(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// Atalho "clique para conversar": abre o WhatsApp com a mensagem pronta.
pub fn url_whatsapp(numero: Option<&str>, texto: &str) -> String {
    format!("https://wa.me/{}?text={}", numero.unwrap_or(""), codificar_url(texto))
}

fn resumo_falta(v: &ValorPedido) -> String {
    format!("{} ({} sem explicação)", crate::util::qtd(v.itens_faltando, "item", "itens"), formatar_reais(v.faltando))
}

/// "falta 1 item (R$ …)" / "faltam 2 itens (R$ …)": o verbo concorda com a quantidade.
fn falta(v: &ValorPedido) -> String {
    format!("{} {}", if v.itens_faltando == 1 { "falta" } else { "faltam" }, resumo_falta(v))
}

/// Mensagem curta, numa linha só (vale como parâmetro de modelo do WhatsApp).
pub fn mensagem_whatsapp(escritorio: &str, cliente: &str, v: &ValorPedido, link: &str, lembrete: bool) -> String {
    if lembrete {
        format!(
            "Olá! Aqui é {escritorio}, lembrando: para fecharmos o mês da {cliente} ainda {}. Leva poucos minutos, item por item, e dá para mandar foto do comprovante: {link}",
            falta(v)
        )
    } else {
        format!(
            "Olá! Aqui é {escritorio}. Para fecharmos o mês da {cliente} {}. Responda item por item, sem senha, e mande foto do comprovante se tiver: {link}",
            falta(v)
        )
    }
}

/// Resposta automática a uma mensagem recebida pelo WhatsApp.
pub fn mensagem_recebido(v: &ValorPedido, link: &str) -> String {
    if v.itens_faltando == 0 {
        "Recebido, obrigado! O escritório já tem as respostas de todos os itens.".into()
    } else {
        format!("Recebido, obrigado! O escritório vai ler. Para responder item por item ({} ainda em aberto) ou mandar comprovantes: {link}", resumo_falta(v))
    }
}

pub fn link_publico(app_url: &str, token: &str) -> String {
    format!("{}/r/{token}", app_url.trim_end_matches('/'))
}

async fn nomes(pool: &SqlitePool, cliente_id: i64) -> Result<(String, String, Option<String>), sqlx::Error> {
    sqlx::query_as("SELECT c.nome, COALESCE(e.nome, 'seu escritório de contabilidade'), c.whatsapp FROM clientes c LEFT JOIN escritorios e ON e.id = c.escritorio_id WHERE c.id = ?")
        .bind(cliente_id)
        .fetch_one(pool)
        .await
}

pub async fn whatsapp_do_cliente(pool: &SqlitePool, cliente_id: i64) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT whatsapp FROM clientes WHERE id = ?").bind(cliente_id).fetch_one(pool).await
}

pub async fn definir_whatsapp(pool: &SqlitePool, cliente_id: i64, numero: Option<&str>) -> Result<Option<String>, ErroPedido> {
    let n = match numero.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => Some(normalizar_whatsapp(s).map_err(ErroPedido::Invalido)?),
        None => None,
    };
    sqlx::query("UPDATE clientes SET whatsapp = ? WHERE id = ?").bind(&n).bind(cliente_id).execute(pool).await?;
    Ok(n)
}

pub async fn respostas(pool: &SqlitePool, pedido_id: i64) -> Result<Vec<RespostaItem>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, tipo, ref_id, texto, anexo_nome, anexo_tipo, canal, criada_em FROM pedido_respostas WHERE pedido_id = ? ORDER BY id",
    )
    .bind(pedido_id)
    .fetch_all(pool)
    .await
}

fn token_do_link(cofre: &crate::cofre::Cofre, cifrado: Option<&str>) -> Option<String> {
    cofre.decifrar(cifrado?).ok()?.as_str().map(str::to_string)
}

/// Pedidos com valor e respostas. `com_link`: o escritório vê o link e o atalho do WhatsApp.
pub async fn detalhar(
    pool: &SqlitePool,
    cofre: &crate::cofre::Cofre,
    cliente_id: i64,
    pedidos: Vec<Pedido>,
    com_link: bool,
    app_url: &str,
) -> Result<Vec<PedidoDetalhe>, sqlx::Error> {
    let (cliente, escritorio, whatsapp) = nomes(pool, cliente_id).await?;
    let mut saida = Vec::with_capacity(pedidos.len());
    for p in pedidos {
        let respostas = respostas(pool, p.id).await?;
        let devolucoes = devolucoes(pool, p.id).await?;
        let valor = valor_com_devolucoes(&p.itens, &respostas, &devolucoes, tem_resposta_geral(&p));
        let recado = recado(&p.corpo, &texto(&cliente, &escritorio, &p.itens).1);
        let (mut link, mut whatsapp_url) = (None, None);
        if com_link && matches!(p.status.as_str(), "enviado" | "respondido") {
            let cifrado: Option<String> = sqlx::query_scalar("SELECT link_cifrado FROM pedidos_pendencia WHERE id = ?").bind(p.id).fetch_one(pool).await?;
            if let Some(t) = token_do_link(cofre, cifrado.as_deref()) {
                let l = link_publico(app_url, &t);
                let lembrete = valor.itens_respondidos > 0 || p.lembretes > 0 || !devolucoes.is_empty();
                let mut msg = mensagem_whatsapp(&escritorio, &cliente, &valor, &l, lembrete);
                if let Some(r) = &recado {
                    msg.push_str(&format!("\n\n{r}"));
                }
                for n in notas_abertas(&p.itens, &respostas, &devolucoes) {
                    msg.push_str(&format!("\n\nPrecisamos de outra resposta para {n}"));
                }
                whatsapp_url = Some(url_whatsapp(whatsapp.as_deref(), &msg));
                link = Some(l);
            }
        }
        let entrega = entrega(pool, &p).await?;
        saida.push(PedidoDetalhe { pedido: p, valor, respostas, link, whatsapp_url, entrega, recado, devolucoes });
    }
    Ok(saida)
}

/// Pedido pelo link de resposta: só enviado ou respondido e dentro da validade.
#[derive(Debug, Clone, Serialize)]
pub struct PedidoPublico {
    pub cliente: String,
    pub escritorio: String,
    pub assunto: String,
    pub status: String,
    pub itens: Vec<ItemPedido>,
    pub respostas: Vec<RespostaItem>,
    pub valor: ValorPedido,
    pub validade: String,
    /// O que o escritório escreveu além do texto padrão.
    pub recado: Option<String>,
    /// Itens que o escritório devolveu (resposta errada), com a nota.
    pub devolucoes: Vec<Devolucao>,
    #[serde(skip)]
    pub id: i64,
    #[serde(skip)]
    pub cliente_id: i64,
}

/// (id, cliente, status, assunto, itens, validade, corpo, resposta pelo portal)
type LinhaPublica = (i64, i64, String, String, String, String, String, Option<String>);

pub async fn por_link(pool: &SqlitePool, token: &str) -> Result<Option<PedidoPublico>, sqlx::Error> {
    let linha: Option<LinhaPublica> = sqlx::query_as(
        "SELECT id, cliente_id, status, assunto, itens, link_expira, corpo, resposta FROM pedidos_pendencia
         WHERE link_hash = ? AND status IN ('enviado', 'respondido') AND link_expira > datetime('now')",
    )
    .bind(crate::util::sha256_hex(token.as_bytes()))
    .fetch_optional(pool)
    .await?;
    let Some((id, cliente_id, status, assunto, itens, validade, corpo, geral)) = linha else { return Ok(None) };
    let itens: Vec<ItemPedido> = serde_json::from_str(&itens).unwrap_or_default();
    let (cliente, escritorio, _) = nomes(pool, cliente_id).await?;
    let respostas = respostas(pool, id).await?;
    let devolucoes = devolucoes(pool, id).await?;
    let valor = valor_com_devolucoes(&itens, &respostas, &devolucoes, geral.as_deref().is_some_and(|r| !r.trim().is_empty()));
    let recado = recado(&corpo, &texto(&cliente, &escritorio, &itens).1);
    Ok(Some(PedidoPublico { cliente, escritorio, assunto, status, itens, respostas, valor, validade, recado, devolucoes, id, cliente_id }))
}

/// Anexo de uma resposta (foto ou PDF do comprovante).
pub struct Anexo {
    pub nome: String,
    pub tipo: String,
    pub bytes: Vec<u8>,
}

pub const MAX_ANEXO: usize = 10 * 1024 * 1024;
const TIPOS_ANEXO: &[&str] = &["image/jpeg", "image/png", "image/webp", "image/heic", "image/heif", "application/pdf"];

pub fn tipo_anexo_aceito(tipo: &str) -> bool {
    TIPOS_ANEXO.contains(&tipo.split(';').next().unwrap_or("").trim())
}

/// Grava a resposta de um item (ou geral, sem item) e marca o pedido como respondido.
/// `origem_id` (mensagem do WhatsApp) evita gravar a mesma mensagem duas vezes.
pub async fn responder_item(
    pool: &SqlitePool,
    pedido_id: i64,
    item: Option<(&str, i64)>,
    texto: &str,
    anexo: Option<Anexo>,
    canal: &str,
    origem_id: Option<&str>,
) -> Result<Option<i64>, ErroPedido> {
    let (cliente_id, status, itens): (i64, String, String) =
        sqlx::query_as("SELECT cliente_id, status, itens FROM pedidos_pendencia WHERE id = ?").bind(pedido_id).fetch_optional(pool).await?.ok_or(ErroPedido::NaoEncontrado)?;
    if !matches!(status.as_str(), "enviado" | "respondido") {
        return Err(ErroPedido::Invalido("este pedido não está aberto para resposta".into()));
    }
    if let Some((tipo, ref_id)) = item {
        let itens: Vec<ItemPedido> = serde_json::from_str(&itens).unwrap_or_default();
        if !itens.iter().any(|i| i.tipo == tipo && i.ref_id == ref_id) {
            return Err(ErroPedido::Invalido("item não faz parte deste pedido".into()));
        }
    }
    let texto = texto.trim();
    if texto.is_empty() && anexo.is_none() {
        return Err(ErroPedido::Invalido("escreva a resposta ou anexe o comprovante".into()));
    }
    if texto.chars().count() > MAX_TEXTO_ITEM {
        return Err(ErroPedido::Invalido(format!("resposta longa demais (até {MAX_TEXTO_ITEM} caracteres)")));
    }
    if let Some(a) = &anexo {
        if a.bytes.len() > MAX_ANEXO {
            return Err(ErroPedido::Invalido("arquivo maior que 10 MB".into()));
        }
        if !tipo_anexo_aceito(&a.tipo) {
            return Err(ErroPedido::Invalido("envie foto (JPG, PNG, WEBP, HEIC) ou PDF".into()));
        }
    }
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pedido_respostas WHERE pedido_id = ?").bind(pedido_id).fetch_one(pool).await?;
    if n >= MAX_RESPOSTAS {
        return Err(ErroPedido::Invalido("limite de respostas deste pedido; fale com o escritório".into()));
    }
    let (an, at, ab) = match anexo {
        Some(a) => (Some(a.nome.chars().take(200).collect::<String>()), Some(a.tipo), Some(a.bytes)),
        None => (None, None, None),
    };
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO pedido_respostas (pedido_id, cliente_id, tipo, ref_id, texto, anexo_nome, anexo_tipo, anexo_bytes, canal, origem_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (origem_id) DO NOTHING RETURNING id",
    )
    .bind(pedido_id)
    .bind(cliente_id)
    .bind(item.map(|i| i.0))
    .bind(item.map(|i| i.1))
    .bind(texto)
    .bind(an)
    .bind(at)
    .bind(ab)
    .bind(canal)
    .bind(origem_id)
    .fetch_optional(pool)
    .await?;
    if id.is_some() {
        sqlx::query("UPDATE pedidos_pendencia SET status = 'respondido', respondido_em = datetime('now') WHERE id = ?").bind(pedido_id).execute(pool).await?;
    }
    Ok(id)
}

pub async fn anexo(pool: &SqlitePool, cliente_id: i64, pedido_id: i64, resposta_id: i64) -> Result<Option<Anexo>, sqlx::Error> {
    type Linha = (Option<String>, Option<String>, Option<Vec<u8>>);
    let r: Option<Linha> = sqlx::query_as(
        "SELECT anexo_nome, anexo_tipo, anexo_bytes FROM pedido_respostas WHERE id = ? AND pedido_id = ? AND cliente_id = ?",
    )
    .bind(resposta_id)
    .bind(pedido_id)
    .bind(cliente_id)
    .fetch_optional(pool)
    .await?;
    Ok(r.and_then(|(n, t, b)| Some(Anexo { nome: n?, tipo: t?, bytes: b? })))
}

/// Mensagem recebida pelo WhatsApp: vai para o pedido aberto mais recente de
/// uma empresa com esse número (só pedidos enviados com link válido).
/// Devolve o pedido e o cliente, ou `None` se o número não tem pedido aberto.
pub async fn receber_whatsapp(
    pool: &SqlitePool,
    telefone: &str,
    texto: &str,
    anexo: Option<Anexo>,
    origem_id: &str,
) -> Result<Option<(i64, i64)>, ErroPedido> {
    let abertos: Vec<(i64, i64, String)> = sqlx::query_as(
        "SELECT p.id, p.cliente_id, c.whatsapp FROM pedidos_pendencia p JOIN clientes c ON c.id = p.cliente_id
         WHERE c.whatsapp IS NOT NULL AND p.status IN ('enviado', 'respondido') AND p.link_expira > datetime('now')
         ORDER BY p.enviado_em DESC, p.id DESC",
    )
    .fetch_all(pool)
    .await?;
    let Some((pedido, cliente, _)) = abertos.into_iter().find(|(_, _, w)| mesmo_whatsapp(w, telefone)) else { return Ok(None) };
    let texto = if texto.trim().is_empty() && anexo.is_none() { "(mensagem sem texto)" } else { texto };
    responder_item(pool, pedido, None, texto, anexo, "whatsapp", Some(origem_id)).await?;
    Ok(Some((pedido, cliente)))
}

/// Lembrete: texto com o que ainda falta; com a API do WhatsApp e número, entra na caixa de saída.
#[derive(Debug, Clone, Serialize)]
pub struct Lembrete {
    pub texto: String,
    pub whatsapp_url: String,
    pub enfileirado: bool,
}

pub async fn lembrar(pool: &SqlitePool, cofre: &crate::cofre::Cofre, cliente_id: i64, id: i64, envio: &Envio) -> Result<Lembrete, ErroPedido> {
    let p = obter(pool, cliente_id, id).await?;
    if !matches!(p.status.as_str(), "enviado" | "respondido") {
        return Err(ErroPedido::Invalido("só um pedido enviado recebe lembrete".into()));
    }
    let cifrado: Option<String> = sqlx::query_scalar("SELECT link_cifrado FROM pedidos_pendencia WHERE id = ?").bind(id).fetch_one(pool).await?;
    let token = token_do_link(cofre, cifrado.as_deref()).ok_or_else(|| ErroPedido::Invalido("pedido sem link de resposta".into()))?;
    let (cliente, escritorio, whatsapp) = nomes(pool, cliente_id).await?;
    let (rs, ds) = (respostas(pool, id).await?, devolucoes(pool, id).await?);
    let v = valor_com_devolucoes(&p.itens, &rs, &ds, tem_resposta_geral(&p));
    if v.itens_faltando == 0 {
        return Err(ErroPedido::Invalido("todos os itens já foram respondidos".into()));
    }
    let mut texto = mensagem_whatsapp(&escritorio, &cliente, &v, &link_publico(&envio.app_url, &token), true);
    for n in notas_abertas(&p.itens, &rs, &ds) {
        texto.push_str(&format!("\n\nPrecisamos de outra resposta para {n}"));
    }
    let enfileirado = envio.whatsapp_api && whatsapp.is_some();
    let mut tx = pool.begin().await?;
    if let (true, Some(n)) = (enfileirado, &whatsapp) {
        sqlx::query("INSERT INTO avisos (cliente_id, canal, destino, assunto, corpo) VALUES (?, 'whatsapp', ?, ?, ?)")
            .bind(cliente_id)
            .bind(n)
            .bind(format!("Lembrete: {}", p.assunto))
            .bind(&texto)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE pedidos_pendencia SET lembretes = lembretes + 1, lembrado_em = datetime('now') WHERE id = ?").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Lembrete { whatsapp_url: url_whatsapp(whatsapp.as_deref(), &texto), texto, enfileirado })
}

/// Pedidos que pedem lembrete automático: enviados, sem nenhuma resposta, com WhatsApp,
/// há 3 dias ou mais (desde o envio ou o último lembrete) e com menos de 2 lembretes.
pub async fn lembretes_devidos(pool: &SqlitePool) -> Result<Vec<(i64, i64)>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.cliente_id, p.id FROM pedidos_pendencia p JOIN clientes c ON c.id = p.cliente_id
         WHERE p.status = 'enviado' AND c.whatsapp IS NOT NULL AND p.link_cifrado IS NOT NULL
           AND p.link_expira > datetime('now') AND p.lembretes < {MAX_LEMBRETES}
           AND COALESCE(p.lembrado_em, p.enviado_em) <= datetime('now', '-{DIAS_ENTRE_LEMBRETES} days')
           AND NOT EXISTS (SELECT 1 FROM pedido_respostas r WHERE r.pedido_id = p.id)"
    )))
    .fetch_all(pool)
    .await
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn rascunho_traz_as_perguntas_do_fechamento_mesmo_sem_extrato() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let q = "O que explica o aumento de 300% em Luz neste mês?";
        sqlx::query("INSERT INTO fechamentos (cliente_id, competencia, gerado_por, metricas, explicacao) VALUES (?, '2099-01', 'regras', '{}', ?)")
            .bind(c)
            .bind(serde_json::json!({ "perguntas_para_o_cliente": [q] }).to_string())
            .execute(&pool)
            .await
            .unwrap();
        let r = rascunho(&pool, c, "E").await.unwrap();
        assert_eq!(r.perguntas, vec![q.to_string()]);
        assert!(r.corpo.contains(q), "{}", r.corpo);
        criar(&pool, c, None, &r.assunto, &r.corpo, &r.itens).await.unwrap();
        // já está num pedido aberto: não entra de novo
        assert!(rascunho(&pool, c, "E").await.unwrap().perguntas.is_empty());
    }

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
        let envio = Envio { app_url: "https://app.exemplo".into(), whatsapp_api: false };
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('E') RETURNING id").fetch_one(&pool).await.unwrap();
        sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel, cliente_id) VALUES (?, 'Ana', 'ana@x.com', 'h', 'cliente', ?)")
            .bind(esc)
            .bind(c)
            .execute(&pool)
            .await
            .unwrap();
        assert!(responder(&pool, c, p.id, "x").await.is_err(), "rascunho não recebe resposta");
        let p = enviar(&pool, &cofre, c, p.id, &envio).await.unwrap();
        assert_eq!((p.status.as_str(), p.avisos), ("enviado", 1));
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM avisos WHERE cliente_id = ? AND assunto = ?").bind(c).bind(&p.assunto).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1);
        assert!(enviar(&pool, &cofre, c, p.id, &envio).await.is_err(), "não reenvia");
        let p = responder(&pool, c, p.id, "O PIX de 12/11 foi um aporte do sócio.").await.unwrap();
        assert_eq!(p.status, "respondido");
        let p = encerrar(&pool, c, p.id, false).await.unwrap();
        assert_eq!(p.status, "resolvido");
        assert_eq!(listar(&pool, c, true).await.unwrap().len(), 1);
        assert!(matches!(obter(&pool, c + 999, p.id).await, Err(ErroPedido::NaoEncontrado)));
    }

    #[test]
    fn numero_de_whatsapp() {
        assert_eq!(normalizar_whatsapp("(11) 98765-4321").unwrap(), "5511987654321");
        assert_eq!(normalizar_whatsapp("+55 11 8765-4321").unwrap(), "551187654321");
        assert_eq!(normalizar_whatsapp("+351 912 345 678").unwrap(), "351912345678");
        assert!(normalizar_whatsapp("1234").is_err());
        assert!(mesmo_whatsapp("5511987654321", "551187654321"), "o WhatsApp manda sem o 9");
        assert!(!mesmo_whatsapp("5511987654321", "5511987654322"));
        assert_eq!(url_whatsapp(Some("5511987654321"), "a b&c"), "https://wa.me/5511987654321?text=a%20b%26c");
    }

    #[test]
    fn valor_do_pedido_ao_centavo() {
        let item = |t: &str, id, v| ItemPedido { tipo: t.into(), ref_id: id, data: "2026-11-05".into(), descricao: None, valor: v };
        let itens = vec![item("movimento", 1, -1200.10), item("movimento", 2, 300.05), item("lancamento", 1, 0.1)];
        let r = |t: &str, id, texto: &str, anexo: bool| RespostaItem {
            id: 1, tipo: Some(t.into()), ref_id: Some(id), texto: texto.into(), anexo_nome: anexo.then(|| "nota.jpg".into()),
            anexo_tipo: None, canal: "link".into(), criada_em: String::new(),
        };
        let v = valor(&itens, &[]);
        assert_eq!((v.total, v.faltando, v.itens_faltando), (1500.25, 1500.25, 3));
        // resposta vazia não conta; anexo sem texto conta; resposta do lançamento 1 não vale para o movimento 1
        let v = valor(&itens, &[r("movimento", 1, " ", false), r("movimento", 2, "", true), r("lancamento", 1, "taxa", false)]);
        assert_eq!((v.respondido, v.faltando, v.itens_respondidos), (300.15, 1200.10, 2));
        let m = mensagem_whatsapp("Contábil X", "Padaria", &v, "https://l", false);
        assert!(m.contains("falta 1 item (R$ 1.200,10 sem explicação)") && !m.contains('\n'), "{m}");
    }

    #[tokio::test]
    async fn link_whatsapp_respostas_e_lembretes() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let r = rascunho(&pool, c, "Escritório E").await.unwrap();
        let p = criar(&pool, c, None, &r.assunto, &r.corpo, &r.itens).await.unwrap();
        assert_eq!(definir_whatsapp(&pool, c, Some("(11) 98765-4321")).await.unwrap().as_deref(), Some("5511987654321"));
        let envio = Envio { app_url: "https://app.exemplo/".into(), whatsapp_api: true };
        // sem acesso de cliente, sai pelo WhatsApp (API configurada)
        let p = enviar(&pool, &cofre, c, p.id, &envio).await.unwrap();
        assert_eq!(p.avisos, 1);
        let (canal, corpo): (String, String) = sqlx::query_as("SELECT canal, corpo FROM avisos WHERE cliente_id = ? ORDER BY id DESC").bind(c).fetch_one(&pool).await.unwrap();
        assert_eq!(canal, "whatsapp");
        let token = corpo.rsplit("/r/").next().unwrap().to_string();
        assert_eq!(token.len(), 64, "{corpo}");

        // o link abre o pedido; o escritório vê o mesmo link
        let publico = por_link(&pool, &token).await.unwrap().expect("link válido");
        assert_eq!(publico.valor.itens_faltando, r.itens.len());
        assert!(por_link(&pool, &"0".repeat(64)).await.unwrap().is_none());
        let det = detalhar(&pool, &cofre, c, vec![p.clone()], true, "https://app.exemplo").await.unwrap();
        assert_eq!(det[0].link.as_deref(), Some(format!("https://app.exemplo/r/{token}").as_str()));
        assert!(det[0].whatsapp_url.as_deref().unwrap().starts_with("https://wa.me/5511987654321?text="));
        assert!(detalhar(&pool, &cofre, c, vec![p.clone()], false, "").await.unwrap()[0].link.is_none(), "cliente não recebe o link");

        // resposta por item, com comprovante; item de fora e arquivo de tipo errado são recusados
        let i0 = &r.itens[0];
        let foto = || Some(Anexo { nome: "nota.jpg".into(), tipo: "image/jpeg".into(), bytes: vec![0xFF, 0xD8, 1] });
        responder_item(&pool, p.id, Some((&i0.tipo, i0.ref_id)), "Aporte do sócio", foto(), "link", None).await.unwrap();
        assert!(responder_item(&pool, p.id, Some(("movimento", -5)), "x", None, "link", None).await.is_err());
        let exe = Some(Anexo { nome: "x.exe".into(), tipo: "application/x-msdownload".into(), bytes: vec![1] });
        assert!(responder_item(&pool, p.id, Some((&i0.tipo, i0.ref_id)), "", exe, "link", None).await.is_err());
        let publico = por_link(&pool, &token).await.unwrap().unwrap();
        assert_eq!((publico.status.as_str(), publico.valor.itens_respondidos), ("respondido", 1));
        let rid = publico.respostas[0].id;
        assert_eq!(anexo(&pool, c, p.id, rid).await.unwrap().unwrap().bytes, vec![0xFF, 0xD8, 1]);
        assert!(anexo(&pool, c + 1, p.id, rid).await.unwrap().is_none());

        // resposta errada: o escritório devolve o item com nota; ele reabre no mesmo link
        assert!(devolver(&pool, c, p.id, &i0.tipo, &[i0.ref_id], "  ", "Sofia").await.is_err(), "sem nota não devolve");
        assert!(devolver(&pool, c, p.id, "movimento", &[-5], "x", "Sofia").await.is_err(), "item de fora");
        let d = devolver(&pool, c, p.id, &i0.tipo, &[i0.ref_id], "Esse PIX foi enviado, não recebido: o que foi pago?", "Sofia").await.unwrap();
        assert_eq!(d.status, "enviado", "volta a esperar o cliente");
        let publico = por_link(&pool, &token).await.unwrap().expect("o link continua valendo");
        assert_eq!((publico.valor.itens_respondidos, publico.devolucoes.len()), (0, 1));
        assert_eq!(respostas_validas(&publico.respostas, &publico.devolucoes).len(), 0, "a resposta errada fica no histórico, mas não conta");
        let det = detalhar(&pool, &cofre, c, vec![d.clone()], true, "https://app.exemplo").await.unwrap();
        assert!(det[0].whatsapp_url.as_deref().unwrap().contains("outra%20resposta") || det[0].whatsapp_url.as_deref().unwrap().contains("outra+resposta"), "a nota vai no WhatsApp");
        let marca = versao(&pool, c).await.unwrap();
        responder_item(&pool, p.id, Some((&i0.tipo, i0.ref_id)), "Conserto da vitrine", None, "link", None).await.unwrap();
        assert_ne!(versao(&pool, c).await.unwrap(), marca, "a resposta muda a marca que a tela consulta");
        let publico = por_link(&pool, &token).await.unwrap().unwrap();
        assert_eq!((publico.status.as_str(), publico.valor.itens_respondidos), ("respondido", 1));

        // mensagem pelo WhatsApp (o número chega sem o 9) vai para o pedido aberto; a mesma mensagem não grava duas vezes
        assert_eq!(receber_whatsapp(&pool, "551187654321", "Os outros são tarifas", None, "wamid.A").await.unwrap(), Some((p.id, c)));
        receber_whatsapp(&pool, "551187654321", "Os outros são tarifas", None, "wamid.A").await.unwrap();
        assert_eq!(respostas(&pool, p.id).await.unwrap().iter().filter(|x| x.canal == "whatsapp").count(), 1);
        assert_eq!(receber_whatsapp(&pool, "5521900000000", "oi", None, "wamid.B").await.unwrap(), None, "número sem pedido");

        // lembrete: entra na caixa de saída com o que falta; só pedido sem resposta recebe o automático
        let l = lembrar(&pool, &cofre, c, p.id, &envio).await.unwrap();
        assert!(l.enfileirado && (l.texto.contains("ainda faltam") || l.texto.contains("ainda falta ")), "{l:?}");
        assert!(lembretes_devidos(&pool).await.unwrap().is_empty());
        sqlx::query("UPDATE pedidos_pendencia SET status = 'enviado', lembrado_em = datetime('now', '-4 days') WHERE id = ?").bind(p.id).execute(&pool).await.unwrap();
        sqlx::query("DELETE FROM pedido_respostas").execute(&pool).await.unwrap();
        assert_eq!(lembretes_devidos(&pool).await.unwrap(), vec![(c, p.id)]);

        // encerrado, o link para de valer
        encerrar(&pool, c, p.id, false).await.unwrap();
        assert!(por_link(&pool, &token).await.unwrap().is_none());
        assert!(receber_whatsapp(&pool, "5511987654321", "oi", None, "wamid.C").await.unwrap().is_none());
    }
}
