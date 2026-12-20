//! Rotinas do escritório em linguagem natural.
//!
//! O contador escreve ("todo dia 3, prepara o mês anterior e gera os rascunhos;
//! toda segunda, pede as pendências de quem tiver mais de 5"). A IA só traduz o
//! texto num `Plano` feito de blocos de um catálogo fixo; o código valida, descreve
//! o plano em português (sem depender do texto da IA) e só grava quando o contador
//! salva. No horário, o agendador executa os blocos, que nunca alteram a base por
//! conta própria: rodam o preparo do mês, geram rascunhos ou deixam propostas.

use anthropic::types::beta::messages::{BetaEffortLevel, BetaFallbacksParam, BetaMessageParam, BetaOutputConfig, BetaThinkingConfigAdaptive, MessageCreateParams};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Extension;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::AppEstado;
use crate::acesso::Usuario;
use crate::acoes::{self, Acao};
use crate::api::ErroApi;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Mes {
    /// O mês que se fecha (anterior ao da execução).
    Anterior,
    Atual,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Agenda {
    /// Todo mês, no dia (1 a 28).
    Mensal { dia: u32 },
    /// Toda semana, no dia (1 = segunda … 7 = domingo).
    Semanal { dia_semana: u32 },
    /// Só quando alguém clica em "executar agora".
    Manual,
}

/// O catálogo: tudo o que uma rotina pode fazer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "bloco", rename_all = "snake_case")]
pub enum Passo {
    /// Confere a carteira e deixa propostas (o mesmo "Preparar o mês").
    PrepararMes { mes: Mes },
    /// Gera os rascunhos de fechamento de todos os clientes (pula os revisados).
    GerarRascunhos { mes: Mes },
    /// Propõe pedido de pendência a quem tiver pelo menos N itens sem explicação.
    ProporPedidosPendencia { minimo_itens: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Plano {
    pub nome: String,
    pub agenda: Agenda,
    pub passos: Vec<Passo>,
    /// Ids dos clientes; ausente = todos os do escritório.
    #[serde(default)]
    pub clientes: Option<Vec<i64>>,
}

const DIAS: [&str; 7] = ["segunda", "terça", "quarta", "quinta", "sexta", "sábado", "domingo"];

fn mes_txt(m: Mes) -> &'static str {
    match m {
        Mes::Anterior => "do mês anterior",
        Mes::Atual => "do mês corrente",
    }
}

/// Valida o plano (vale para o que vem da IA e do formulário).
pub async fn validar(pool: &SqlitePool, escritorio_id: i64, p: &Plano) -> Result<(), String> {
    if p.nome.trim().is_empty() || p.nome.chars().count() > 80 {
        return Err("dê um nome de até 80 caracteres".into());
    }
    match p.agenda {
        Agenda::Mensal { dia } if !(1..=28).contains(&dia) => return Err("o dia do mês vai de 1 a 28".into()),
        Agenda::Semanal { dia_semana } if !(1..=7).contains(&dia_semana) => return Err("o dia da semana vai de 1 (segunda) a 7 (domingo)".into()),
        _ => {}
    }
    if p.passos.is_empty() || p.passos.len() > 6 {
        return Err("a rotina precisa de 1 a 6 passos".into());
    }
    for s in &p.passos {
        if let Passo::ProporPedidosPendencia { minimo_itens } = s
            && !(1..=500).contains(minimo_itens)
        {
            return Err("o mínimo de itens vai de 1 a 500".into());
        }
    }
    if let Some(ids) = &p.clientes {
        if ids.is_empty() {
            return Err("escolha pelo menos um cliente (ou todos)".into());
        }
        for id in ids {
            let ok: Option<i64> = sqlx::query_scalar("SELECT id FROM clientes WHERE id = ? AND escritorio_id = ?")
                .bind(id)
                .bind(escritorio_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
            if ok.is_none() {
                return Err(format!("cliente {id} não encontrado"));
            }
        }
    }
    Ok(())
}

/// O que a rotina vai fazer, em português, montado pelo código a partir do plano.
pub fn descrever(p: &Plano) -> Vec<String> {
    let quando = match p.agenda {
        Agenda::Mensal { dia } => format!("Todo dia {dia} do mês"),
        Agenda::Semanal { dia_semana } => format!("Toda {}", DIAS[(dia_semana as usize).clamp(1, 7) - 1]),
        Agenda::Manual => "Quando você mandar executar".into(),
    };
    let quem = match &p.clientes {
        None => "todos os clientes".to_string(),
        Some(ids) => dados::util::qtd(ids.len(), "cliente escolhido", "clientes escolhidos"),
    };
    let mut linhas = vec![format!("{quando}, para {quem}:")];
    for s in &p.passos {
        linhas.push(match s {
            Passo::PrepararMes { mes } => format!("preparar o fechamento {} (conferências e propostas para você aprovar)", mes_txt(*mes)),
            Passo::GerarRascunhos { mes } => format!("gerar os rascunhos de fechamento {} (os revisados ficam como estão)", mes_txt(*mes)),
            Passo::ProporPedidosPendencia { minimo_itens } => {
                format!("propor pedido de pendência a quem tiver pelo menos {} sem explicação (você aprova antes de criar)", dados::util::qtd(*minimo_itens, "item", "itens"))
            }
        });
    }
    linhas
}

/// Se a rotina deve rodar hoje (uma vez por período).
pub fn devida(agenda: &Agenda, ultima: Option<NaiveDate>, hoje: NaiveDate) -> bool {
    match *agenda {
        Agenda::Mensal { dia } => hoje.day() >= dia && ultima.is_none_or(|u| (u.year(), u.month()) != (hoje.year(), hoje.month())),
        Agenda::Semanal { dia_semana } => hoje.weekday().number_from_monday() == dia_semana && ultima != Some(hoje),
        Agenda::Manual => false,
    }
}

fn competencia(m: Mes, hoje: NaiveDate) -> String {
    match m {
        Mes::Anterior => crate::ia::fila::competencia_a_fechar(hoje),
        Mes::Atual => hoje.format("%Y-%m").to_string(),
    }
}

/// Executa os passos, em ordem. Devolve uma linha por passo.
pub async fn executar(e: &AppEstado, rotina_id: i64, escritorio_id: i64, nome: &str, p: &Plano, hoje: NaiveDate) -> Result<Vec<String>, String> {
    let pool = &e.pool;
    let clientes: Vec<i64> = match &p.clientes {
        Some(ids) => ids.clone(),
        None => sqlx::query_scalar("SELECT id FROM clientes WHERE escritorio_id = ? ORDER BY id").bind(escritorio_id).fetch_all(pool).await.map_err(|e| e.to_string())?,
    };
    let quem = format!("rotina: {nome}");
    let mut log = Vec::new();
    for s in &p.passos {
        match s {
            Passo::PrepararMes { mes } => {
                let c = competencia(*mes, hoje);
                let r = crate::preparo::preparar(pool, escritorio_id, &clientes, &c, "manual", Some(&quem)).await.map_err(|e| e.mensagem)?;
                let n = |s: &str| r.clientes.iter().filter(|x| x.situacao == s).count();
                log.push(format!("preparo de {c}: {}, {} com propostas, {}", dados::util::qtd(n("travado"), "travado", "travados"), n("aguardando_aprovacao"), dados::util::qtd(n("pronto"), "pronto", "prontos")));
            }
            Passo::GerarRascunhos { mes } => {
                let c = competencia(*mes, hoje);
                match crate::ia::fila::criar_lote(pool, escritorio_id, &c, "manual", Some(&quem)).await.map_err(|e| e.mensagem)? {
                    Some(lote) => {
                        crate::ia::fila::executar_lote(e.clone(), escritorio_id, lote, c.clone()).await.map_err(|e| e.to_string())?;
                        log.push(format!("rascunhos de {c} gerados (lote {lote})"));
                    }
                    None => log.push(format!("rascunhos de {c}: já há um lote em andamento")),
                }
            }
            Passo::ProporPedidosPendencia { minimo_itens } => {
                let escritorio: String = sqlx::query_scalar("SELECT nome FROM escritorios WHERE id = ?").bind(escritorio_id).fetch_one(pool).await.map_err(|e| e.to_string())?;
                let o = acoes::Origem { escritorio_id, origem: "rotina", referencia: Some(format!("rotina:{rotina_id}")), criada_por: Some(&quem) };
                let mut propostas = 0;
                for c in &clientes {
                    let r = dados::pedidos::rascunho(pool, *c, &escritorio).await.map_err(|e| e.to_string())?;
                    if r.itens.len() as u32 >= *minimo_itens {
                        let motivo = format!("{} sem explicação (mínimo da rotina: {minimo_itens})", dados::util::qtd(r.itens.len(), "item", "itens"));
                        if acoes::propor(pool, &o, *c, &Acao::PedirAoCliente { assunto: r.assunto, corpo: r.corpo, itens: r.itens }, Some(&motivo)).await.is_ok() {
                            propostas += 1;
                        }
                    }
                }
                log.push(dados::util::qtd(propostas, "pedido de pendência proposto", "pedidos de pendência propostos"));
            }
        }
    }
    Ok(log)
}

// ---------- IA: texto → plano ----------

#[derive(Debug, Deserialize)]
struct RespostaIa {
    plano: Value,
    #[serde(default)]
    duvidas: Vec<String>,
}

const CATALOGO: &str = r#"Formato do plano (JSON):
{"nome": "nome curto",
 "agenda": {"tipo": "mensal", "dia": 1..28} | {"tipo": "semanal", "dia_semana": 1..7 (1 = segunda)} | {"tipo": "manual"},
 "passos": [ ... de 1 a 6 ... ],
 "clientes": null (todos) ou [ids]}
Passos possíveis (SÓ estes):
 {"bloco": "preparar_mes", "mes": "anterior" | "atual"}      confere a carteira e deixa propostas para o contador aprovar
 {"bloco": "gerar_rascunhos", "mes": "anterior" | "atual"}   gera os rascunhos de fechamento de todos os clientes
 {"bloco": "propor_pedidos_pendencia", "minimo_itens": n}    propõe pedido de pendência a quem tiver pelo menos n itens sem explicação"#;

/// A IA traduz o texto num plano. O código valida; o que não couber no catálogo vira dúvida.
pub async fn planejar(e: &AppEstado, u: &Usuario, texto: &str) -> Result<(Plano, Vec<String>), ErroApi> {
    let ia = e.ia.as_ref().ok_or_else(|| ErroApi::requisicao("a IA não está configurada no servidor; monte a rotina pelo formulário"))?;
    let clientes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE escritorio_id = ? ORDER BY nome").bind(u.escritorio_id).fetch_all(&e.pool).await?;
    let lista = clientes.iter().map(|(id, n)| format!("{id}: {n}")).collect::<Vec<_>>().join("\n");
    let pedido = format!(
        "Você configura rotinas de um escritório de contabilidade. Traduza o pedido do contador num plano usando SOMENTE os blocos do catálogo. \
Você não executa nada e não faz contas: o sistema executa o plano depois que o contador revisar.

Pedido do contador:
{texto}

Clientes do escritório (id: nome):
{lista}

{CATALOGO}

Se alguma parte do pedido não couber nos blocos, deixe-a de fora e explique em \"duvidas\" (frases curtas). Se o pedido não disser quando, use \"manual\".
Responda SOMENTE com JSON: {{\"plano\": {{...}}, \"duvidas\": [\"...\"]}}"
    );
    let params = MessageCreateParams::new(ia.modelo.clone(), [BetaMessageParam::user(pedido)], 8000)
        .thinking(BetaThinkingConfigAdaptive::new())
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low))
        .add_beta(crate::ia::BETA_FALLBACK)
        .fallbacks(BetaFallbacksParam::Default);
    let chamada = crate::ia::Chamada { origem: "rotina", escritorio: Some(u.escritorio_id), referencia: Some("rotina:rascunho".into()), ..Default::default() };
    let inicio = std::time::Instant::now();
    let r = match ia.cliente.beta().messages().create(&params).await {
        Ok(r) => r,
        Err(err) => {
            crate::ia::registrar(&e.pool, &chamada, &ia.modelo, inicio, crate::ia::Desfecho { erro: Some(err.to_string()), ..Default::default() }).await;
            return Err(ErroApi::requisicao(format!("a IA não respondeu: {err}")));
        }
    };
    let desfecho = crate::ia::Desfecho { usage: Some(&r.usage), parada: r.stop_reason.as_ref().and_then(crate::ia::nome_parada), ..Default::default() };
    crate::ia::registrar(&e.pool, &chamada, &ia.modelo, inicio, desfecho).await;
    let resposta: RespostaIa = crate::ia::planilha::extrair_json(&r.text()).map_err(ErroApi::requisicao)?;
    let plano: Plano = serde_json::from_value(resposta.plano).map_err(|err| ErroApi::requisicao(format!("a IA montou um plano fora do catálogo ({err}); reescreva o pedido ou use o formulário")))?;
    validar(&e.pool, u.escritorio_id, &plano).await.map_err(|m| ErroApi::requisicao(format!("plano da IA inválido: {m}")))?;
    let duvidas = resposta.duvidas.into_iter().map(|d| d.chars().take(240).collect()).take(5).collect();
    Ok((plano, duvidas))
}

// ---------- rotas ----------

#[derive(Debug, Serialize)]
pub struct Rotina {
    pub id: i64,
    pub nome: String,
    pub texto_original: Option<String>,
    pub plano: Plano,
    pub descricao: Vec<String>,
    pub ativa: bool,
    pub criada_por: Option<String>,
    pub criada_em: String,
    pub ultima_execucao: Option<String>,
    pub execucoes: Vec<Value>,
}

type LinhaRotina = (i64, String, Option<String>, String, i64, Option<String>, String, Option<String>);

async fn carregar(pool: &SqlitePool, escritorio_id: i64, id: Option<i64>) -> Result<Vec<Rotina>, sqlx::Error> {
    let linhas: Vec<LinhaRotina> = sqlx::query_as(
        "SELECT id, nome, texto_original, plano, ativa, criada_por, criada_em, ultima_execucao FROM rotinas
         WHERE escritorio_id = ? AND (? IS NULL OR id = ?) ORDER BY id DESC",
    )
    .bind(escritorio_id)
    .bind(id)
    .bind(id)
    .fetch_all(pool)
    .await?;
    let mut saida = Vec::new();
    for (id, nome, texto_original, plano, ativa, criada_por, criada_em, ultima_execucao) in linhas {
        let Ok(plano) = serde_json::from_str::<Plano>(&plano) else { continue };
        let execs: Vec<(String, String, String, Option<String>)> =
            sqlx::query_as("SELECT origem, iniciada_em, resultado, erro FROM rotina_execucoes WHERE rotina_id = ? ORDER BY id DESC LIMIT 5").bind(id).fetch_all(pool).await?;
        let execucoes = execs
            .into_iter()
            .map(|(origem, em, r, erro)| json!({"origem": origem, "iniciada_em": em, "resultado": serde_json::from_str::<Value>(&r).unwrap_or_default(), "erro": erro}))
            .collect();
        saida.push(Rotina { id, nome, texto_original, descricao: descrever(&plano), plano, ativa: ativa == 1, criada_por, criada_em, ultima_execucao, execucoes });
    }
    Ok(saida)
}

async fn uma(pool: &SqlitePool, escritorio_id: i64, id: i64) -> Result<Rotina, ErroApi> {
    carregar(pool, escritorio_id, Some(id)).await?.into_iter().next().ok_or_else(|| ErroApi::nao_encontrado("rotina não encontrada"))
}

#[derive(Deserialize)]
pub struct PedidoRascunho {
    pub texto: String,
}

/// `POST /api/rotinas/rascunho` `{texto}` → `{plano, descricao, duvidas}`. Nada é gravado.
pub async fn rota_rascunho(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(p): Json<PedidoRascunho>) -> Result<Json<Value>, ErroApi> {
    let texto = p.texto.trim();
    if texto.is_empty() || texto.chars().count() > 1000 {
        return Err(ErroApi::requisicao("descreva a rotina em até 1000 caracteres"));
    }
    let (plano, duvidas) = planejar(&e, &u, texto).await?;
    Ok(Json(json!({"plano": plano, "descricao": descrever(&plano), "duvidas": duvidas})))
}

#[derive(Deserialize)]
pub struct NovaRotina {
    pub plano: Plano,
    pub texto_original: Option<String>,
}

/// `POST /api/rotinas` `{plano, texto_original?}`: salvar é a aprovação do contador.
pub async fn rota_criar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(n): Json<NovaRotina>) -> Result<(StatusCode, Json<Rotina>), ErroApi> {
    validar(&e.pool, u.escritorio_id, &n.plano).await.map_err(ErroApi::requisicao)?;
    let id: i64 = sqlx::query_scalar("INSERT INTO rotinas (escritorio_id, nome, texto_original, plano, criada_por) VALUES (?, ?, ?, ?, ?) RETURNING id")
        .bind(u.escritorio_id)
        .bind(n.plano.nome.trim())
        .bind(n.texto_original.map(|t| t.chars().take(1000).collect::<String>()))
        .bind(serde_json::to_string(&n.plano).unwrap_or_default())
        .bind(&u.nome)
        .fetch_one(&e.pool)
        .await?;
    Ok((StatusCode::CREATED, Json(uma(&e.pool, u.escritorio_id, id).await?)))
}

pub async fn rota_listar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Vec<Rotina>>, ErroApi> {
    Ok(Json(carregar(&e.pool, u.escritorio_id, None).await?))
}

#[derive(Deserialize)]
pub struct Mudanca {
    pub ativa: bool,
}

/// `PATCH /api/rotinas/:id` `{ativa}`: liga ou desliga.
pub async fn rota_alterar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(m): Json<Mudanca>) -> Result<Json<Rotina>, ErroApi> {
    uma(&e.pool, u.escritorio_id, id).await?;
    sqlx::query("UPDATE rotinas SET ativa = ? WHERE id = ?").bind(m.ativa as i64).bind(id).execute(&e.pool).await?;
    Ok(Json(uma(&e.pool, u.escritorio_id, id).await?))
}

pub async fn rota_apagar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<StatusCode, ErroApi> {
    uma(&e.pool, u.escritorio_id, id).await?;
    sqlx::query("DELETE FROM rotinas WHERE id = ?").bind(id).execute(&e.pool).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn rodar_e_registrar(e: &AppEstado, r: &Rotina, escritorio_id: i64, origem: &str, hoje: NaiveDate) -> Result<(), sqlx::Error> {
    let (resultado, erro) = match executar(e, r.id, escritorio_id, &r.nome, &r.plano, hoje).await {
        Ok(log) => (log, None),
        Err(m) => (vec![], Some(m)),
    };
    sqlx::query("INSERT INTO rotina_execucoes (rotina_id, origem, resultado, erro) VALUES (?, ?, ?, ?)")
        .bind(r.id)
        .bind(origem)
        .bind(serde_json::to_string(&resultado).unwrap_or_default())
        .bind(erro)
        .execute(&e.pool)
        .await?;
    Ok(())
}

/// `POST /api/rotinas/:id/executar`: roda agora (não muda a agenda).
pub async fn rota_executar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<Json<Rotina>, ErroApi> {
    let r = uma(&e.pool, u.escritorio_id, id).await?;
    rodar_e_registrar(&e, &r, u.escritorio_id, "manual", chrono::Local::now().date_naive()).await?;
    Ok(Json(uma(&e.pool, u.escritorio_id, id).await?))
}

/// Chamado pelo agendador: roda as rotinas ativas devidas hoje (uma vez por período).
pub async fn executar_devidas(e: &AppEstado, hoje: NaiveDate) -> Result<usize, sqlx::Error> {
    let ativas: Vec<(i64, i64)> = sqlx::query_as("SELECT id, escritorio_id FROM rotinas WHERE ativa = 1 ORDER BY id").fetch_all(&e.pool).await?;
    let mut n = 0;
    for (id, escritorio_id) in ativas {
        let Some(r) = carregar(&e.pool, escritorio_id, Some(id)).await?.into_iter().next() else { continue };
        let ultima = r.ultima_execucao.as_deref().and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        if !devida(&r.plano.agenda, ultima, hoje) {
            continue;
        }
        // marca antes de rodar: dois servidores (ou dois minutos) não rodam duas vezes
        let marcou = sqlx::query("UPDATE rotinas SET ultima_execucao = ? WHERE id = ? AND ultima_execucao IS ?")
            .bind(hoje.to_string())
            .bind(id)
            .bind(&r.ultima_execucao)
            .execute(&e.pool)
            .await?
            .rows_affected();
        if marcou == 0 {
            continue;
        }
        rodar_e_registrar(e, &r, escritorio_id, "agendada", hoje).await?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn agenda_uma_vez_por_periodo() {
        let m = Agenda::Mensal { dia: 3 };
        assert!(!devida(&m, None, d("2027-01-02")));
        assert!(devida(&m, None, d("2027-01-03")));
        assert!(devida(&m, None, d("2027-01-20")), "servidor parado no dia 3 roda depois");
        assert!(!devida(&m, Some(d("2027-01-03")), d("2027-01-04")));
        assert!(devida(&m, Some(d("2027-01-03")), d("2027-02-03")));
        let s = Agenda::Semanal { dia_semana: 1 };
        assert!(devida(&s, None, d("2027-01-04")), "4/1/2027 é segunda");
        assert!(!devida(&s, Some(d("2027-01-04")), d("2027-01-04")));
        assert!(!devida(&s, None, d("2027-01-05")));
        assert!(!devida(&Agenda::Manual, None, d("2027-01-05")));
    }

    #[test]
    fn descricao_vem_do_plano() {
        let p = Plano {
            nome: "Fechamento".into(),
            agenda: Agenda::Semanal { dia_semana: 1 },
            passos: vec![Passo::PrepararMes { mes: Mes::Anterior }, Passo::ProporPedidosPendencia { minimo_itens: 5 }],
            clientes: None,
        };
        let t = descrever(&p).join(" ");
        assert!(t.starts_with("Toda segunda, para todos os clientes"), "{t}");
        assert!(t.contains("mês anterior") && t.contains("pelo menos 5"), "{t}");
    }
}
