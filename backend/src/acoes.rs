//! Ações propostas pela IA, executadas pelo código só depois da aprovação.
//!
//! A IA (assistente, preparar o mês, rotinas) nunca altera a base: ela chama
//! `propor`, que valida os parâmetros contra a base e monta o resumo em código.
//! O contador vê a proposta e aprova ou recusa; ao aprovar, `executar` chama as
//! mesmas funções das telas (plano de contas, duplicidades, pedidos, fechamento).

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Extension;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::AppEstado;
use crate::acesso::{self, Usuario};
use crate::api::ErroApi;

/// O que pode ser proposto. Tudo o mais a IA só pode sugerir em texto.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Acao {
    /// Mover uma conta (categoria) do cliente para outro grupo da DRE.
    ReclassificarConta { categoria_id: i64, grupo: String },
    /// Criar um pedido de pendência ao cliente (fica em rascunho para o contador enviar).
    PedirAoCliente {
        assunto: String,
        corpo: String,
        /// Movimentos/lançamentos citados (o preparo do mês preenche; o assistente não).
        #[serde(default)]
        itens: Vec<dados::pedidos::ItemPedido>,
    },
    /// Marcar um lançamento como duplicado de outro (sai dos cálculos; dá para desfazer).
    IgnorarDuplicidade { ignorar: i64, manter: i64 },
    /// Gerar (ou refazer) o rascunho do fechamento do mês.
    GerarFechamento { competencia: String },
}

impl Acao {
    pub fn tipo(&self) -> &'static str {
        match self {
            Acao::ReclassificarConta { .. } => "reclassificar_conta",
            Acao::PedirAoCliente { .. } => "pedir_ao_cliente",
            Acao::IgnorarDuplicidade { .. } => "ignorar_duplicidade",
            Acao::GerarFechamento { .. } => "gerar_fechamento",
        }
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Proposta {
    pub id: i64,
    pub cliente_id: i64,
    pub cliente: String,
    pub tipo: String,
    #[sqlx(json)]
    pub parametros: Value,
    pub resumo: String,
    pub motivo: Option<String>,
    pub origem: String,
    pub referencia: Option<String>,
    pub estado: String,
    pub criada_por: Option<String>,
    pub decidida_por: Option<String>,
    pub decidida_em: Option<String>,
    pub resultado: Option<String>,
    pub erro: Option<String>,
    pub criada_em: String,
}

const SELECAO: &str = "SELECT a.id, a.cliente_id, c.nome AS cliente, a.tipo, a.parametros, a.resumo, a.motivo, a.origem, a.referencia,
       a.estado, a.criada_por, a.decidida_por, a.decidida_em, a.resultado, a.erro, a.criada_em
  FROM acoes_propostas a JOIN clientes c ON c.id = a.cliente_id";

fn reais(v: f64) -> String {
    dados::util::formatar_reais(v)
}

/// Confere a ação contra a base do cliente e devolve o resumo legível (feito em código).
pub async fn validar(pool: &SqlitePool, cliente_id: i64, acao: &Acao) -> Result<String, String> {
    let erro_bd = |e: sqlx::Error| e.to_string();
    match acao {
        Acao::ReclassificarConta { categoria_id, grupo } => {
            let rotulo = |g: &str| dados::plano_contas::grupos_validos().iter().find(|(v, _)| *v == g).map(|(_, r)| r.to_string());
            let novo = rotulo(grupo).ok_or_else(|| format!("grupo \"{grupo}\" não existe"))?;
            let (nome, atual): (String, Option<String>) = sqlx::query_as("SELECT nome, grupo_dre FROM categorias WHERE id = ? AND cliente_id = ?")
                .bind(categoria_id)
                .bind(cliente_id)
                .fetch_optional(pool)
                .await
                .map_err(erro_bd)?
                .ok_or_else(|| format!("a conta {categoria_id} não é deste cliente"))?;
            let atual = atual.unwrap_or_else(|| "nao_classificado".into());
            if &atual == grupo {
                return Err(format!("\"{nome}\" já está em {novo}"));
            }
            let de = rotulo(&atual).unwrap_or(atual);
            Ok(format!("Mover a conta \"{nome}\" de {de} para {novo}"))
        }
        Acao::PedirAoCliente { assunto, corpo, itens } => {
            if itens.len() > 200 {
                return Err("no máximo 200 itens por pedido".into());
            }
            if assunto.trim().is_empty() || corpo.trim().is_empty() {
                return Err("o pedido precisa de assunto e texto".into());
            }
            if assunto.chars().count() > 140 || corpo.chars().count() > 4000 {
                return Err("assunto até 140 caracteres e texto até 4000".into());
            }
            let n = if itens.is_empty() { String::new() } else { format!(", {}", dados::util::qtd(itens.len(), "item", "itens")) };
            Ok(format!("Criar pedido ao cliente: \"{}\"{n} (fica em rascunho para você revisar e enviar)", assunto.trim()))
        }
        Acao::IgnorarDuplicidade { ignorar, manter } => {
            if ignorar == manter {
                return Err("escolha dois lançamentos diferentes".into());
            }
            let mut partes = Vec::new();
            for id in [ignorar, manter] {
                let l: Option<(Option<String>, f64, String, String)> =
                    sqlx::query_as("SELECT descricao, valor, data_competencia, status FROM lancamentos WHERE id = ? AND cliente_id = ?")
                        .bind(id)
                        .bind(cliente_id)
                        .fetch_optional(pool)
                        .await
                        .map_err(erro_bd)?;
                let (descricao, valor, data, status) = l.ok_or_else(|| format!("o lançamento {id} não é deste cliente"))?;
                if id == ignorar && status == "cancelado" {
                    return Err(format!("o lançamento {id} já está fora dos cálculos"));
                }
                partes.push(format!("{} de {} em {data}", descricao.unwrap_or_else(|| "sem descrição".into()), reais(valor)));
            }
            Ok(format!("Tirar dos cálculos o lançamento {ignorar} ({}) por ser duplicado do {manter} ({})", partes[0], partes[1]))
        }
        Acao::GerarFechamento { competencia } => {
            if dados::util::parse_competencia(competencia).is_none() {
                return Err("competência inválida; use AAAA-MM".into());
            }
            let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ? AND substr(data_competencia, 1, 7) = ?")
                .bind(cliente_id)
                .bind(competencia)
                .fetch_one(pool)
                .await
                .map_err(erro_bd)?;
            if n == 0 {
                return Err(format!("não há lançamentos em {competencia}"));
            }
            let revisado: Option<String> = sqlx::query_scalar("SELECT status FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
                .bind(cliente_id)
                .bind(competencia)
                .fetch_optional(pool)
                .await
                .map_err(erro_bd)?;
            if revisado.as_deref() == Some("revisado") {
                return Err(format!("o fechamento de {competencia} já foi revisado; reabra antes de refazer"));
            }
            Ok(format!("Gerar o rascunho do fechamento de {competencia} ({})", dados::util::qtd(n, "lançamento", "lançamentos")))
        }
    }
}

/// Quem propõe e por quê.
pub struct Origem<'a> {
    pub escritorio_id: i64,
    pub origem: &'static str,
    pub referencia: Option<String>,
    pub criada_por: Option<&'a str>,
}

/// Valida e grava a proposta (pendente). A mesma ação pendente não duplica: devolve a existente.
pub async fn propor(pool: &SqlitePool, o: &Origem<'_>, cliente_id: i64, acao: &Acao, motivo: Option<&str>) -> Result<Proposta, String> {
    let do_escritorio: Option<i64> = sqlx::query_scalar("SELECT id FROM clientes WHERE id = ? AND escritorio_id = ?")
        .bind(cliente_id)
        .bind(o.escritorio_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?;
    if do_escritorio.is_none() {
        return Err(format!("cliente {cliente_id} não encontrado"));
    }
    let resumo = validar(pool, cliente_id, acao).await?;
    let mut parametros = serde_json::to_value(acao).map_err(|e| e.to_string())?;
    if let Some(m) = parametros.as_object_mut() {
        m.remove("tipo");
    }
    let motivo = motivo.map(|m| m.trim().chars().take(600).collect::<String>()).filter(|m| !m.is_empty());
    sqlx::query(
        "INSERT INTO acoes_propostas (escritorio_id, cliente_id, tipo, parametros, resumo, motivo, origem, referencia, criada_por)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
    )
    .bind(o.escritorio_id)
    .bind(cliente_id)
    .bind(acao.tipo())
    .bind(parametros.to_string())
    .bind(&resumo)
    .bind(&motivo)
    .bind(o.origem)
    .bind(&o.referencia)
    .bind(o.criada_por)
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    sqlx::query_as::<_, Proposta>(sqlx::AssertSqlSafe(format!("{SELECAO} WHERE a.cliente_id = ? AND a.tipo = ? AND a.parametros = ? AND a.estado = 'pendente'")))
        .bind(cliente_id)
        .bind(acao.tipo())
        .bind(parametros.to_string())
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())
}

fn acao_de(p: &Proposta) -> Result<Acao, ErroApi> {
    let mut v = p.parametros.clone();
    v["tipo"] = json!(p.tipo);
    serde_json::from_value(v).map_err(|e| ErroApi::requisicao(format!("proposta ilegível: {e}")))
}

/// Executa pelas mesmas funções das telas. Devolve um texto curto do que foi feito.
async fn executar(e: &AppEstado, u: &Usuario, p: &Proposta) -> Result<String, ErroApi> {
    let id = p.cliente_id;
    match acao_de(p)? {
        Acao::ReclassificarConta { categoria_id, grupo } => {
            let conta = dados::plano_contas::reclassificar(&e.pool, id, categoria_id, Some(&grupo)).await?;
            dados::memoria_leitura::corrigir_grupo(&e.pool, u.escritorio_id, &conta.nome, &conta.tipo, Some(&grupo)).await?;
            Ok(format!("\"{}\" agora está em {}", conta.nome, conta.rotulo_grupo))
        }
        Acao::PedirAoCliente { assunto, corpo, itens } => {
            let pedido = dados::pedidos::criar(&e.pool, id, Some(u.id), &assunto, &corpo, &itens).await?;
            Ok(format!("pedido {} criado em rascunho", pedido.id))
        }
        Acao::IgnorarDuplicidade { ignorar, manter } => {
            dados::duplicidades::ignorar(&e.pool, id, ignorar, manter, &u.email).await?;
            Ok(format!("lançamento {ignorar} fora dos cálculos (desfaça em Duplicidades)"))
        }
        Acao::GerarFechamento { competencia } => {
            let f = crate::ia::fechamento::gerar(&e.pool, e.ia.as_ref(), id, &competencia).await?;
            Ok(format!("rascunho do fechamento de {} gerado ({})", f.competencia, f.gerado_por))
        }
    }
}

#[derive(Deserialize)]
pub struct Filtro {
    pub estado: Option<String>,
    pub cliente_id: Option<i64>,
}

/// `GET /api/acoes?estado=pendente&cliente_id=`: propostas dos clientes visíveis (mais recentes primeiro).
pub async fn listar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(f): Query<Filtro>) -> Result<Json<Vec<Proposta>>, ErroApi> {
    let visiveis = acesso::clientes_visiveis(&e.pool, &u).await?;
    let todas = sqlx::query_as::<_, Proposta>(sqlx::AssertSqlSafe(format!(
        "{SELECAO} WHERE a.escritorio_id = ? AND (? IS NULL OR a.estado = ?) AND (? IS NULL OR a.cliente_id = ?) ORDER BY a.id DESC LIMIT 200"
    )))
    .bind(u.escritorio_id)
    .bind(&f.estado)
    .bind(&f.estado)
    .bind(f.cliente_id)
    .bind(f.cliente_id)
    .fetch_all(&e.pool)
    .await?;
    Ok(Json(todas.into_iter().filter(|p| visiveis.contains(&p.cliente_id)).collect()))
}

async fn obter(e: &AppEstado, u: &Usuario, id: i64) -> Result<Proposta, ErroApi> {
    let p = sqlx::query_as::<_, Proposta>(sqlx::AssertSqlSafe(format!("{SELECAO} WHERE a.id = ? AND a.escritorio_id = ?")))
        .bind(id)
        .bind(u.escritorio_id)
        .fetch_optional(&e.pool)
        .await?
        .ok_or_else(|| ErroApi::nao_encontrado("proposta não encontrada"))?;
    if !acesso::clientes_visiveis(&e.pool, u).await?.contains(&p.cliente_id) {
        return Err(ErroApi::nao_encontrado("proposta não encontrada"));
    }
    Ok(p)
}

fn conflito(estado: &str) -> ErroApi {
    ErroApi { status: StatusCode::CONFLICT, mensagem: format!("a proposta está '{estado}', não pendente") }
}

/// `POST /api/acoes/:id/aprovar`: revalida (a base pode ter mudado), executa e registra quem aprovou.
pub async fn aprovar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<Json<Proposta>, ErroApi> {
    let p = obter(&e, &u, id).await?;
    // a troca de estado é a trava: dois cliques não executam duas vezes
    let trocou = sqlx::query("UPDATE acoes_propostas SET estado = 'executando', decidida_por = ?, decidida_em = datetime('now') WHERE id = ? AND estado = 'pendente'")
        .bind(&u.nome)
        .bind(id)
        .execute(&e.pool)
        .await?
        .rows_affected();
    if trocou == 0 {
        return Err(conflito(&p.estado));
    }
    let r = match acao_de(&p) {
        Ok(a) => match validar(&e.pool, p.cliente_id, &a).await {
            Ok(_) => executar(&e, &u, &p).await,
            Err(m) => Err(ErroApi::requisicao(m)),
        },
        Err(err) => Err(err),
    };
    match r {
        Ok(feito) => {
            sqlx::query("UPDATE acoes_propostas SET estado = 'aprovada', resultado = ? WHERE id = ?").bind(&feito).bind(id).execute(&e.pool).await?;
        }
        Err(err) => {
            sqlx::query("UPDATE acoes_propostas SET estado = 'falhou', erro = ? WHERE id = ?").bind(&err.mensagem).bind(id).execute(&e.pool).await?;
        }
    }
    Ok(Json(obter(&e, &u, id).await?))
}

/// `POST /api/acoes/:id/recusar`: nada é executado.
pub async fn recusar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<Json<Proposta>, ErroApi> {
    let p = obter(&e, &u, id).await?;
    let trocou = sqlx::query("UPDATE acoes_propostas SET estado = 'recusada', decidida_por = ?, decidida_em = datetime('now') WHERE id = ? AND estado = 'pendente'")
        .bind(&u.nome)
        .bind(id)
        .execute(&e.pool)
        .await?
        .rows_affected();
    if trocou == 0 {
        return Err(conflito(&p.estado));
    }
    Ok(Json(obter(&e, &u, id).await?))
}
