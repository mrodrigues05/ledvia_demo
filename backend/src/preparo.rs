//! "Preparar o mês": confere cada cliente da carteira, em código, e transforma
//! o que achou em propostas para o contador aprovar (`acoes`).
//!
//! Conferências (todas determinísticas):
//! - há lançamentos no mês? (sem lançamentos: travado);
//! - saúde das fontes (fonte com erro: travado; desatualizada: aviso);
//! - duplicidades suspeitas no mês → proposta de tirar o lado sugerido pela regra;
//! - contas sem grupo com movimento no mês → proposta pelo classificador do motor;
//! - movimentos sem lançamento → proposta de pedido ao cliente (rascunho já existente);
//! - ajustes de fechamento prontos (tarifa sem lançamento, título sem conta,
//!   provisão de despesa recorrente, estorno de provisão) → propostas (`dados::ajustes`);
//! - fechamento do mês: sem fechamento → proposta de gerar; rascunho → revisar.
//!
//! Nada é executado aqui: só propostas, que o contador aprova na página Agentes.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Extension;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;

use crate::AppEstado;
use crate::acesso::{self, Usuario};
use crate::acoes::{self, Acao};
use crate::api::ErroApi;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    /// "bloqueio" | "aviso" | "proposta" | "ok"
    pub tipo: String,
    pub texto: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparoCliente {
    pub cliente_id: i64,
    pub cliente: String,
    /// "travado" | "aguardando_aprovacao" | "revisar_fechamento" | "pronto"
    pub situacao: String,
    pub itens: Vec<Item>,
    /// Propostas pendentes deste cliente (criadas agora ou antes).
    pub propostas: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Preparo {
    pub id: i64,
    pub competencia: String,
    pub origem: String,
    pub iniciado_por: Option<String>,
    pub criado_em: String,
    pub clientes: Vec<PreparoCliente>,
}

fn item(tipo: &str, texto: impl Into<String>) -> Item {
    Item { tipo: tipo.into(), texto: texto.into() }
}

/// Confere um cliente e grava as propostas. Erros de validação de uma proposta viram aviso.
pub async fn preparar_cliente(pool: &SqlitePool, origem: &acoes::Origem<'_>, escritorio_nome: &str, cliente_id: i64, competencia: &str) -> Result<PreparoCliente, sqlx::Error> {
    let cliente: String = sqlx::query_scalar("SELECT nome FROM clientes WHERE id = ?").bind(cliente_id).fetch_one(pool).await?;
    let mut itens = Vec::new();
    let mut travado = false;
    let propor = async |itens: &mut Vec<Item>, acao: Acao, motivo: String| match acoes::propor(pool, origem, cliente_id, &acao, Some(&motivo)).await {
        Ok(p) => itens.push(item("proposta", p.resumo)),
        Err(m) => itens.push(item("aviso", format!("não deu para propor: {m}"))),
    };

    // 1. dados do mês
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ? AND substr(data_competencia, 1, 7) = ? AND status <> 'cancelado'")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_one(pool)
        .await?;
    if n == 0 {
        travado = true;
        itens.push(item("bloqueio", format!("nenhum lançamento em {competencia}: falta receber os dados do mês")));
    } else {
        itens.push(item("ok", format!("{} no mês", dados::util::qtd(n, "lançamento", "lançamentos"))));
    }

    // 2. fontes
    for f in dados::agenda::saude(pool, cliente_id, dados::agenda::agora()).await? {
        match f.estado {
            "erro" => {
                travado = true;
                itens.push(item("bloqueio", format!("fonte \"{}\" com erro: {}", f.nome, f.mensagem)));
            }
            "desatualizada" => itens.push(item("aviso", format!("fonte \"{}\" desatualizada: {}", f.nome, f.mensagem))),
            _ => {}
        }
    }

    // 3. duplicidades do mês (o lado a tirar é o que a regra sugere)
    let pares: Vec<_> = dados::duplicidades::listar(pool, cliente_id, 50).await?.into_iter().filter(|p| p.a.data.starts_with(competencia) || p.b.data.starts_with(competencia)).take(5).collect();
    for p in pares {
        let (tirar, fica) = if p.sugerido_ignorar == p.a.id { (&p.a, &p.b) } else { (&p.b, &p.a) };
        let motivo = format!("mesmo valor em {} e {} com datas próximas ({} e {})", tirar.fonte, fica.fonte, tirar.data, fica.data);
        propor(&mut itens, Acao::IgnorarDuplicidade { ignorar: tirar.id, manter: fica.id }, motivo).await;
    }

    // 4. contas sem grupo com movimento no mês
    let sem_grupo: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT DISTINCT c.id, c.nome, c.tipo FROM categorias c JOIN lancamentos l ON l.categoria_id = c.id
         WHERE c.cliente_id = ? AND COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'
           AND substr(l.data_competencia, 1, 7) = ? AND l.status <> 'cancelado' ORDER BY c.nome LIMIT 20",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    for (id, nome, tipo) in sem_grupo {
        let grupo = motor::classificar::classificar(&nome, &tipo);
        if grupo == "nao_classificado" {
            itens.push(item("aviso", format!("a conta \"{nome}\" está sem grupo da DRE; classifique no plano de contas")));
        } else {
            propor(&mut itens, Acao::ReclassificarConta { categoria_id: id, grupo: grupo.to_string() }, "pelas palavras-chave do classificador do motor".into()).await;
        }
    }

    // 5. pendências que só o cliente resolve (o mesmo rascunho da tela de pedidos)
    let r = dados::pedidos::rascunho(pool, cliente_id, escritorio_nome).await?;
    if !r.itens.is_empty() {
        let motivo = format!("{} sem explicação que o escritório não resolve sozinho", dados::util::qtd(r.itens.len(), "item", "itens"));
        propor(&mut itens, Acao::PedirAoCliente { assunto: r.assunto, corpo: r.corpo, itens: r.itens }, motivo).await;
    }

    // 6. ajustes de fechamento que o agente acha (os recusados não voltam)
    match crate::acoes::propor_ajustes(pool, origem, cliente_id, competencia, dados::agenda::agora().date()).await {
        Ok((novas, erros)) => {
            for p in novas {
                itens.push(item("proposta", p.resumo));
            }
            for m in erros {
                itens.push(item("aviso", format!("não deu para propor: {m}")));
            }
        }
        Err(dados::ajustes::ErroAjuste::Banco(e)) => return Err(e),
        Err(e) => itens.push(item("aviso", format!("ajustes de fechamento: {e}"))),
    }

    // 7. fechamento
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_optional(pool)
        .await?;
    let mut revisar = false;
    match status.as_deref() {
        Some("revisado") => itens.push(item("ok", format!("fechamento de {competencia} revisado"))),
        Some(_) => {
            revisar = true;
            itens.push(item("aviso", format!("rascunho do fechamento de {competencia} aguardando a sua revisão")));
        }
        None if !travado => propor(&mut itens, Acao::GerarFechamento { competencia: competencia.to_string() }, "dados do mês sem bloqueio e ainda sem fechamento".into()).await,
        None => {}
    }

    let propostas: Vec<i64> = sqlx::query_scalar("SELECT id FROM acoes_propostas WHERE cliente_id = ? AND estado = 'pendente' ORDER BY id")
        .bind(cliente_id)
        .fetch_all(pool)
        .await?;
    let situacao = if travado {
        "travado"
    } else if !propostas.is_empty() {
        "aguardando_aprovacao"
    } else if revisar {
        "revisar_fechamento"
    } else {
        "pronto"
    };
    Ok(PreparoCliente { cliente_id, cliente, situacao: situacao.into(), itens, propostas })
}

/// Prepara os clientes informados e grava o preparo.
pub async fn preparar(pool: &SqlitePool, escritorio_id: i64, clientes: &[i64], competencia: &str, origem: &str, quem: Option<&str>) -> Result<Preparo, ErroApi> {
    if dados::util::parse_competencia(competencia).is_none() {
        return Err(ErroApi::requisicao("competência inválida; use AAAA-MM"));
    }
    let escritorio: String = sqlx::query_scalar("SELECT nome FROM escritorios WHERE id = ?").bind(escritorio_id).fetch_one(pool).await?;
    let id: i64 = sqlx::query_scalar("INSERT INTO preparos (escritorio_id, competencia, origem, iniciado_por, resultado) VALUES (?, ?, ?, ?, '[]') RETURNING id")
        .bind(escritorio_id)
        .bind(competencia)
        .bind(origem)
        .bind(quem)
        .fetch_one(pool)
        .await?;
    let o = acoes::Origem { escritorio_id, origem: "preparar_mes", referencia: Some(format!("preparo:{id}")), criada_por: quem };
    let mut resultado = Vec::new();
    for c in clientes {
        resultado.push(preparar_cliente(pool, &o, &escritorio, *c, competencia).await?);
    }
    // empresa excluída enquanto o preparo rodava: o resultado dela não volta para o banco
    let restam: Vec<i64> = sqlx::query_scalar("SELECT id FROM clientes WHERE escritorio_id = ?").bind(escritorio_id).fetch_all(pool).await?;
    resultado.retain(|r: &PreparoCliente| restam.contains(&r.cliente_id));
    // travados primeiro, depois o que espera aprovação
    let ordem = |s: &str| ["travado", "aguardando_aprovacao", "revisar_fechamento", "pronto"].iter().position(|x| *x == s).unwrap_or(9);
    resultado.sort_by(|a, b| ordem(&a.situacao).cmp(&ordem(&b.situacao)).then(a.cliente.cmp(&b.cliente)));
    sqlx::query("UPDATE preparos SET resultado = ? WHERE id = ?").bind(serde_json::to_string(&resultado).unwrap_or_default()).bind(id).execute(pool).await?;
    Ok(obter(pool, escritorio_id, id).await?.expect("acabou de ser gravado"))
}

type Linha = (i64, String, String, Option<String>, String, String);

pub async fn obter(pool: &SqlitePool, escritorio_id: i64, id: i64) -> Result<Option<Preparo>, sqlx::Error> {
    let l: Option<Linha> = sqlx::query_as("SELECT id, competencia, origem, iniciado_por, criado_em, resultado FROM preparos WHERE id = ? AND escritorio_id = ?")
        .bind(id)
        .bind(escritorio_id)
        .fetch_optional(pool)
        .await?;
    Ok(l.map(|(id, competencia, origem, iniciado_por, criado_em, r)| Preparo {
        id,
        competencia,
        origem,
        iniciado_por,
        criado_em,
        clientes: serde_json::from_str(&r).unwrap_or_default(),
    }))
}

/// Escritórios cujo dia de preparo automático chegou e que ainda não prepararam o mês.
pub async fn automaticos_devidos(pool: &SqlitePool, hoje: chrono::NaiveDate) -> Result<Vec<(i64, String)>, sqlx::Error> {
    use chrono::Datelike;
    let competencia = crate::ia::fila::competencia_a_fechar(hoje);
    let escritorios: Vec<i64> = sqlx::query_scalar(
        "SELECT c.escritorio_id FROM configuracao_escritorio c
         WHERE c.dia_preparo_auto IS NOT NULL AND c.dia_preparo_auto <= ?
           AND NOT EXISTS (SELECT 1 FROM preparos p WHERE p.escritorio_id = c.escritorio_id AND p.competencia = ? AND p.origem = 'automatico')",
    )
    .bind(hoje.day() as i64)
    .bind(&competencia)
    .fetch_all(pool)
    .await?;
    Ok(escritorios.into_iter().map(|e| (e, competencia.clone())).collect())
}

/// Preparo automático de um escritório: todos os clientes.
pub async fn automatico(pool: &SqlitePool, escritorio_id: i64, competencia: &str) -> Result<Preparo, ErroApi> {
    let clientes: Vec<i64> = sqlx::query_scalar("SELECT id FROM clientes WHERE escritorio_id = ? ORDER BY id").bind(escritorio_id).fetch_all(pool).await?;
    preparar(pool, escritorio_id, &clientes, competencia, "automatico", None).await
}

#[derive(Deserialize)]
pub struct Pedido {
    pub competencia: Option<String>,
}

/// `POST /api/preparos` `{competencia?}`: prepara os clientes visíveis ao usuário (padrão: o mês que se fecha).
pub async fn rota_preparar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(p): Json<Pedido>) -> Result<(StatusCode, Json<Preparo>), ErroApi> {
    let competencia = p.competencia.map(|c| c.trim().to_string()).unwrap_or_else(|| crate::ia::fila::competencia_a_fechar(chrono::Local::now().date_naive()));
    let visiveis = acesso::clientes_visiveis(&e.pool, &u).await?;
    let r = preparar(&e.pool, u.escritorio_id, &visiveis, &competencia, "manual", Some(&u.nome)).await?;
    Ok((StatusCode::CREATED, Json(r)))
}

/// `GET /api/preparos`: os 10 mais recentes, com a contagem por situação.
pub async fn rota_listar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Vec<Value>>, ErroApi> {
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM preparos WHERE escritorio_id = ? ORDER BY id DESC LIMIT 10").bind(u.escritorio_id).fetch_all(&e.pool).await?;
    let mut saida = Vec::new();
    for id in ids {
        if let Some(p) = obter(&e.pool, u.escritorio_id, id).await? {
            let conta = |s: &str| p.clientes.iter().filter(|c| c.situacao == s).count();
            saida.push(serde_json::json!({
                "id": p.id, "competencia": p.competencia, "origem": p.origem, "iniciado_por": p.iniciado_por, "criado_em": p.criado_em,
                "clientes": p.clientes.len(), "travados": conta("travado"), "aguardando_aprovacao": conta("aguardando_aprovacao"),
                "revisar_fechamento": conta("revisar_fechamento"), "prontos": conta("pronto"),
            }));
        }
    }
    Ok(Json(saida))
}

/// `GET /api/preparos/:id` (só os clientes visíveis ao usuário).
pub async fn rota_obter(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<Json<Preparo>, ErroApi> {
    let mut p = obter(&e.pool, u.escritorio_id, id).await?.ok_or_else(|| ErroApi::nao_encontrado("preparo não encontrado"))?;
    let visiveis = acesso::clientes_visiveis(&e.pool, &u).await?;
    p.clientes.retain(|c| visiveis.contains(&c.cliente_id));
    Ok(Json(p))
}
