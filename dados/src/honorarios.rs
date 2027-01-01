//! Honorários do escritório e cobrança do mês por Pix (demanda L8).
//!
//! O sócio cadastra o honorário de cada cliente (valor mensal, dia de vencimento, reajuste anual
//! por índice digitado à mão ou percentual fixo) e os serviços avulsos. A cobrança do mês é gerada
//! sozinha quando a carteira ou o portal abre o mês, com o Pix copia e cola estático (chave do
//! escritório, valor e identificador) e o atalho do WhatsApp. Nada de banco, boleto ou cobrança paga:
//! quem marca como pago é o escritório.

pub mod pix;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::pedidos::url_whatsapp;
use crate::util::{formatar_reais, parse_competencia, somar_meses};

#[derive(Debug, thiserror::Error)]
pub enum ErroHonorario {
    #[error("{0}")]
    Invalido(String),
    #[error("{0}")]
    NaoEncontrado(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

type R<T> = Result<T, ErroHonorario>;

fn invalido<T>(m: &str) -> R<T> {
    Err(ErroHonorario::Invalido(m.into()))
}

/// O honorário cadastrado de um cliente.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, PartialEq)]
pub struct Cadastro {
    pub valor_centavos: i64,
    pub dia_vencimento: i64,
    /// AAAA-MM: o primeiro mês cobrado.
    pub inicio: String,
    /// nenhum | indice | fixo
    pub reajuste: String,
    /// Nome do índice (IPCA, IGP-M...), quando o reajuste é por índice.
    pub indice: Option<String>,
    /// Percentual do próximo reajuste em centésimos de ponto (450 = 4,50%). No índice, o escritório
    /// digita o do ano; depois de aplicado, volta a ficar vazio.
    pub reajuste_pontos: Option<i64>,
    pub mes_reajuste: Option<i64>,
    /// AAAA-MM do último reajuste aplicado.
    pub ultimo_reajuste: Option<String>,
    pub ativo: bool,
}

/// Valor mensal de `competencia`: (valor, reajuste aplicado agora, a conta, reajuste pendente).
/// O reajuste vale no mês escolhido, depois de um ano de contrato e uma vez por ano.
pub fn mensal(c: &Cadastro, competencia: &str) -> (i64, bool, String, bool) {
    let base = format!("Honorário mensal: {}.", formatar_reais(c.valor_centavos as f64 / 100.0));
    let mes = parse_competencia(competencia).map(|(_, m)| m as i64);
    let um_ano = somar_meses(&c.inicio, 12).is_some_and(|d| competencia >= d.as_str());
    let ja = c.ultimo_reajuste.as_deref().is_some_and(|u| u.get(..4) == competencia.get(..4) || u >= competencia);
    if c.reajuste == "nenhum" || c.mes_reajuste != mes || !um_ano || ja {
        return (c.valor_centavos, false, base, false);
    }
    let nome = if c.reajuste == "indice" { c.indice.clone().unwrap_or_else(|| "índice".into()) } else { "percentual fixo".into() };
    let Some(p) = c.reajuste_pontos else {
        return (c.valor_centavos, false, format!("{base} Reajuste anual pendente: informe o {nome} do ano no cadastro."), true);
    };
    // metade para cima, em centavos
    let novo = ((c.valor_centavos as i128 * (10_000 + p) as i128 + 5_000) / 10_000) as i64;
    let conta = format!(
        "Reajuste anual ({nome}): {} × (1 + {}%) = {}.",
        formatar_reais(c.valor_centavos as f64 / 100.0),
        pontos_br(p),
        formatar_reais(novo as f64 / 100.0)
    );
    (novo, true, conta, false)
}

/// 450 → "4,50".
fn pontos_br(p: i64) -> String {
    format!("{}{},{:02}", if p < 0 { "-" } else { "" }, p.abs() / 100, p.abs() % 100)
}

/// Dia de vencimento no mês; dia 31 em mês de 30 dias vira o último dia.
pub fn vencimento(competencia: &str, dia: i64) -> Option<NaiveDate> {
    let (a, m) = parse_competencia(competencia)?;
    let primeiro = NaiveDate::from_ymd_opt(a, m, 1)?;
    let ultimo = primeiro.checked_add_months(chrono::Months::new(1))?.pred_opt()?;
    NaiveDate::from_ymd_opt(a, m, (dia.clamp(1, 31) as u32).min(ultimo.day()))
}

/// a_receber | enviado | pago | atrasado
pub fn situacao(vencimento: &str, enviada: bool, paga: bool, hoje: NaiveDate) -> &'static str {
    let venceu = NaiveDate::parse_from_str(vencimento, "%Y-%m-%d").is_ok_and(|v| hoje > v);
    match (paga, venceu, enviada) {
        (true, ..) => "pago",
        (false, true, _) => "atrasado",
        (false, false, true) => "enviado",
        _ => "a_receber",
    }
}

/// Identificador da cobrança no Pix (até 25 letras e números).
pub fn txid(cliente_id: i64, competencia: &str) -> String {
    format!("LV{cliente_id}C{}", competencia.replace('-', ""))
}

/// "1.234,56", "1234,56" ou "1234.56" → centavos.
pub fn ler_valor(t: &str) -> R<i64> {
    match crate::obrigacoes::ler_valor(t) {
        Ok(Some(v)) if v > 0 => Ok(v),
        _ => invalido("valor inválido; use, por exemplo, 1.234,56"),
    }
}

/// "4,5" ou "4.50" (por cento) → centésimos de ponto.
pub fn ler_percentual(t: &str) -> R<Option<i64>> {
    let t = t.trim().trim_end_matches('%').trim();
    if t.is_empty() {
        return Ok(None);
    }
    match t.replace(',', ".").parse::<f64>() {
        Ok(v) if (-50.0..=100.0).contains(&v) => Ok(Some((v * 100.0).round() as i64)),
        _ => invalido("percentual inválido; use, por exemplo, 4,5"),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, PartialEq)]
pub struct Pix {
    pub chave: String,
    pub recebedor: String,
    pub cidade: String,
}

pub async fn obter_pix(pool: &SqlitePool, escritorio_id: i64) -> Result<Option<Pix>, sqlx::Error> {
    sqlx::query_as("SELECT chave, recebedor, cidade FROM pix_escritorio WHERE escritorio_id = ?").bind(escritorio_id).fetch_optional(pool).await
}

pub async fn salvar_pix(pool: &SqlitePool, escritorio_id: i64, p: &Pix, por: &str) -> R<Pix> {
    let chave = pix::validar_chave(&p.chave).map_err(ErroHonorario::Invalido)?;
    // o próprio payload confere nome e cidade
    pix::payload(&chave, &p.recebedor, &p.cidade, None, "").map_err(ErroHonorario::Invalido)?;
    sqlx::query(
        "INSERT INTO pix_escritorio (escritorio_id, chave, recebedor, cidade, atualizado_por) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (escritorio_id) DO UPDATE SET chave = excluded.chave, recebedor = excluded.recebedor, cidade = excluded.cidade,
             atualizado_em = datetime('now'), atualizado_por = excluded.atualizado_por",
    )
    .bind(escritorio_id)
    .bind(&chave)
    .bind(p.recebedor.trim())
    .bind(p.cidade.trim())
    .bind(por)
    .execute(pool)
    .await?;
    Ok(Pix { chave, recebedor: p.recebedor.trim().into(), cidade: p.cidade.trim().into() })
}

const SELECT_CADASTRO: &str = "SELECT valor_centavos, dia_vencimento, inicio, reajuste, indice, reajuste_pontos, mes_reajuste, ultimo_reajuste, ativo != 0 AS ativo FROM honorarios";

pub async fn cadastro(pool: &SqlitePool, cliente_id: i64) -> Result<Option<Cadastro>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT_CADASTRO} WHERE cliente_id = ?"))).bind(cliente_id).fetch_optional(pool).await
}

/// Grava o cadastro e refaz as cobranças ainda não pagas do mês de `hoje` em diante.
pub async fn salvar_cadastro(pool: &SqlitePool, cliente_id: i64, c: &Cadastro, por: &str, hoje: NaiveDate) -> R<()> {
    if c.valor_centavos <= 0 {
        return invalido("informe o valor mensal");
    }
    if !(1..=31).contains(&c.dia_vencimento) {
        return invalido("dia de vencimento deve ser de 1 a 31");
    }
    if parse_competencia(&c.inicio).is_none() {
        return invalido("início deve ser AAAA-MM");
    }
    if !["nenhum", "indice", "fixo"].contains(&c.reajuste.as_str()) {
        return invalido("reajuste deve ser nenhum, indice ou fixo");
    }
    if c.reajuste != "nenhum" && !c.mes_reajuste.is_some_and(|m| (1..=12).contains(&m)) {
        return invalido("escolha o mês do reajuste anual");
    }
    if c.reajuste == "fixo" && c.reajuste_pontos.is_none() {
        return invalido("informe o percentual fixo do reajuste");
    }
    let indice = c.indice.as_deref().map(str::trim).filter(|i| !i.is_empty() && c.reajuste == "indice");
    if c.reajuste == "indice" && indice.is_none() {
        return invalido("informe o nome do índice (IPCA, IGP-M...)");
    }
    sqlx::query(
        "INSERT INTO honorarios (cliente_id, valor_centavos, dia_vencimento, inicio, reajuste, indice, reajuste_pontos, mes_reajuste, ativo, atualizado_por)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (cliente_id) DO UPDATE SET valor_centavos = excluded.valor_centavos, dia_vencimento = excluded.dia_vencimento, inicio = excluded.inicio,
             reajuste = excluded.reajuste, indice = excluded.indice, reajuste_pontos = excluded.reajuste_pontos, mes_reajuste = excluded.mes_reajuste,
             ativo = excluded.ativo, atualizado_em = datetime('now'), atualizado_por = excluded.atualizado_por",
    )
    .bind(cliente_id)
    .bind(c.valor_centavos)
    .bind(c.dia_vencimento)
    .bind(&c.inicio)
    .bind(&c.reajuste)
    .bind(indice)
    .bind(if c.reajuste == "nenhum" { None } else { c.reajuste_pontos })
    .bind(if c.reajuste == "nenhum" { None } else { c.mes_reajuste })
    .bind(c.ativo)
    .bind(por)
    .execute(pool)
    .await?;
    let mes = hoje.format("%Y-%m").to_string();
    let abertas: Vec<String> = sqlx::query_scalar("SELECT competencia FROM cobrancas WHERE cliente_id = ? AND competencia >= ? AND paga_em IS NULL")
        .bind(cliente_id)
        .bind(&mes)
        .fetch_all(pool)
        .await?;
    for m in abertas {
        refazer(pool, cliente_id, &m).await?;
    }
    Ok(())
}

/// Recalcula a cobrança não paga do mês com o cadastro e os avulsos de agora. Se o valor muda,
/// o envio volta a "a enviar": o cliente tem de receber o Pix novo.
async fn refazer(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> R<()> {
    let Some(c) = cadastro(pool, cliente_id).await? else { return Ok(()) };
    let extras: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(valor_centavos), 0) FROM honorarios_extras WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_one(pool)
        .await?;
    let venc = vencimento(competencia, c.dia_vencimento).map(|d| d.to_string()).unwrap_or_default();
    let conta = conta_da_cobranca(&format!("Honorário mensal: {}.", formatar_reais(c.valor_centavos as f64 / 100.0)), extras);
    sqlx::query(
        "UPDATE cobrancas SET enviada_em = CASE WHEN valor_centavos = ?3 + ?4 THEN enviada_em END,
                              enviada_por = CASE WHEN valor_centavos = ?3 + ?4 THEN enviada_por END,
                              mensal_centavos = ?3, extras_centavos = ?4, valor_centavos = ?3 + ?4, vencimento = ?5, conta = ?6
         WHERE cliente_id = ?1 AND competencia = ?2 AND paga_em IS NULL",
    )
    .bind(cliente_id)
    .bind(competencia)
    .bind(c.valor_centavos)
    .bind(extras)
    .bind(venc)
    .bind(conta)
    .execute(pool)
    .await?;
    Ok(())
}

fn conta_da_cobranca(mensal: &str, extras: i64) -> String {
    if extras > 0 { format!("{mensal} Serviços avulsos do mês: {}.", formatar_reais(extras as f64 / 100.0)) } else { mensal.to_string() }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Extra {
    pub id: i64,
    pub cliente_id: i64,
    pub competencia: String,
    pub descricao: String,
    pub valor_centavos: i64,
    pub criado_por: Option<String>,
}

/// Serviço avulso cobrado junto com o honorário do mês.
pub async fn incluir_extra(pool: &SqlitePool, cliente_id: i64, competencia: &str, descricao: &str, valor_centavos: i64, por: &str) -> R<i64> {
    if parse_competencia(competencia).is_none() {
        return invalido("mês deve ser AAAA-MM");
    }
    let descricao = descricao.trim();
    if descricao.is_empty() || descricao.chars().count() > 200 {
        return invalido("descreva o serviço (até 200 letras)");
    }
    exigir_aberta(pool, cliente_id, competencia).await?;
    let id = sqlx::query_scalar("INSERT INTO honorarios_extras (cliente_id, competencia, descricao, valor_centavos, criado_por) VALUES (?, ?, ?, ?, ?) RETURNING id")
        .bind(cliente_id)
        .bind(competencia)
        .bind(descricao)
        .bind(valor_centavos)
        .bind(por)
        .fetch_one(pool)
        .await?;
    refazer(pool, cliente_id, competencia).await?;
    Ok(id)
}

pub async fn remover_extra(pool: &SqlitePool, cliente_id: i64, extra: i64) -> R<()> {
    let comp: Option<String> = sqlx::query_scalar("SELECT competencia FROM honorarios_extras WHERE id = ? AND cliente_id = ?").bind(extra).bind(cliente_id).fetch_optional(pool).await?;
    let Some(comp) = comp else { return Err(ErroHonorario::NaoEncontrado("serviço avulso não encontrado".into())) };
    exigir_aberta(pool, cliente_id, &comp).await?;
    sqlx::query("DELETE FROM honorarios_extras WHERE id = ?").bind(extra).execute(pool).await?;
    refazer(pool, cliente_id, &comp).await
}

async fn exigir_aberta(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> R<()> {
    let paga: Option<Option<String>> = sqlx::query_scalar("SELECT paga_em FROM cobrancas WHERE cliente_id = ? AND competencia = ?").bind(cliente_id).bind(competencia).fetch_optional(pool).await?;
    if paga.flatten().is_some() {
        return invalido("a cobrança deste mês já foi paga; lance o serviço no mês seguinte");
    }
    Ok(())
}

/// Gera a cobrança de `mes` dos clientes que ainda não têm: só do início do contrato até o mês de
/// `hoje`, e nunca antes do último reajuste (o valor de antes já não está no cadastro).
pub async fn gerar(pool: &SqlitePool, clientes: &[i64], mes: &str, hoje: NaiveDate) -> R<()> {
    if parse_competencia(mes).is_none() {
        return invalido("mês deve ser AAAA-MM");
    }
    if mes > hoje.format("%Y-%m").to_string().as_str() {
        return Ok(());
    }
    let ids = serde_json::to_string(clientes).unwrap_or_else(|_| "[]".into());
    let pendentes: Vec<(i64,)> = sqlx::query_as(
        "SELECT h.cliente_id FROM honorarios h WHERE h.cliente_id IN (SELECT value FROM json_each(?1)) AND h.ativo = 1 AND h.inicio <= ?2
           AND (h.ultimo_reajuste IS NULL OR h.ultimo_reajuste <= ?2)
           AND NOT EXISTS (SELECT 1 FROM cobrancas c WHERE c.cliente_id = h.cliente_id AND c.competencia = ?2)",
    )
    .bind(&ids)
    .bind(mes)
    .fetch_all(pool)
    .await?;
    for (cliente_id,) in pendentes {
        let mut tx = pool.begin().await?;
        let c: Cadastro = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT_CADASTRO} WHERE cliente_id = ?"))).bind(cliente_id).fetch_one(&mut *tx).await?;
        let (valor, reajustou, texto, _) = mensal(&c, mes);
        let extras: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(valor_centavos), 0) FROM honorarios_extras WHERE cliente_id = ? AND competencia = ?")
            .bind(cliente_id)
            .bind(mes)
            .fetch_one(&mut *tx)
            .await?;
        let venc = vencimento(mes, c.dia_vencimento).map(|d| d.to_string()).unwrap_or_default();
        let feita = sqlx::query(
            "INSERT OR IGNORE INTO cobrancas (cliente_id, competencia, vencimento, mensal_centavos, extras_centavos, valor_centavos, conta, txid)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(cliente_id)
        .bind(mes)
        .bind(&venc)
        .bind(valor)
        .bind(extras)
        .bind(valor + extras)
        .bind(conta_da_cobranca(&texto, extras))
        .bind(txid(cliente_id, mes))
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if feita == 1 && reajustou {
            sqlx::query(
                "UPDATE honorarios SET valor_centavos = ?, ultimo_reajuste = ?, reajuste_pontos = CASE WHEN reajuste = 'indice' THEN NULL ELSE reajuste_pontos END
                 WHERE cliente_id = ?",
            )
            .bind(valor)
            .bind(mes)
            .bind(cliente_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Cobranca {
    pub id: i64,
    pub cliente_id: i64,
    pub cliente: String,
    pub competencia: String,
    pub vencimento: String,
    pub mensal_centavos: i64,
    pub extras_centavos: i64,
    pub valor_centavos: i64,
    pub conta: String,
    pub txid: String,
    pub enviada_em: Option<String>,
    pub enviada_por: Option<String>,
    pub paga_em: Option<String>,
    pub paga_por: Option<String>,
    /// a_receber | enviado | pago | atrasado
    #[sqlx(skip)]
    pub situacao: String,
    /// Pix copia e cola (sem a chave do escritório cadastrada, vazio).
    #[sqlx(skip)]
    pub pix: Option<String>,
    #[sqlx(skip)]
    pub whatsapp_url: Option<String>,
    /// QR code em SVG: só no portal do cliente e na cobrança aberta.
    #[sqlx(skip)]
    pub qr_svg: Option<String>,
    #[sqlx(skip)]
    pub extras: Vec<Extra>,
}

const SELECT_COBRANCA: &str = "SELECT b.id, b.cliente_id, c.nome AS cliente, b.competencia, b.vencimento, b.mensal_centavos, b.extras_centavos, b.valor_centavos,
        b.conta, b.txid, b.enviada_em, b.enviada_por, b.paga_em, b.paga_por
   FROM cobrancas b JOIN clientes c ON c.id = b.cliente_id";

fn mes_longo(c: &str) -> String {
    const M: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
    parse_competencia(c).map(|(a, m)| format!("{} de {a}", M[m as usize - 1])).unwrap_or_else(|| c.into())
}

/// Texto pronto para o WhatsApp, com o Pix copia e cola.
pub fn mensagem(escritorio: &str, cliente: &str, b: &Cobranca, pix: &str, portal: &str) -> String {
    let venc = NaiveDate::parse_from_str(&b.vencimento, "%Y-%m-%d").map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_default();
    format!(
        "Olá, {cliente}. Aqui é do {escritorio}.\nHonorários de {}: {}, vencimento {venc}.\nPix copia e cola:\n{pix}\nTambém está no seu portal, em Pagar: {portal}",
        mes_longo(&b.competencia),
        formatar_reais(b.valor_centavos as f64 / 100.0)
    )
}

struct Contexto {
    escritorio: String,
    portal: String,
    pix: Option<Pix>,
}

async fn contexto(pool: &SqlitePool, escritorio_id: i64, app_url: &str) -> Result<Contexto, sqlx::Error> {
    let escritorio = crate::marca::obter(pool, escritorio_id).await?.nome;
    Ok(Contexto { escritorio, portal: format!("{}/pagar", app_url.trim_end_matches('/')), pix: obter_pix(pool, escritorio_id).await? })
}

fn completar(b: &mut Cobranca, ctx: &Contexto, whatsapp: Option<&str>, hoje: NaiveDate, qr: bool) {
    b.situacao = situacao(&b.vencimento, b.enviada_em.is_some(), b.paga_em.is_some(), hoje).into();
    b.pix = ctx.pix.as_ref().and_then(|p| pix::payload(&p.chave, &p.recebedor, &p.cidade, Some(b.valor_centavos), &b.txid).ok());
    if let Some(p) = &b.pix {
        b.whatsapp_url = Some(url_whatsapp(whatsapp, &mensagem(&ctx.escritorio, &b.cliente, b, p, &ctx.portal)));
        if qr && b.paga_em.is_none() {
            b.qr_svg = pix::qr_svg(p).ok();
        }
    }
}

async fn extras_de(pool: &SqlitePool, ids: &str, mes: Option<&str>) -> Result<Vec<Extra>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, cliente_id, competencia, descricao, valor_centavos, criado_por FROM honorarios_extras
         WHERE cliente_id IN (SELECT value FROM json_each(?1)) AND (?2 IS NULL OR competencia = ?2) ORDER BY competencia, id",
    )
    .bind(ids)
    .bind(mes)
    .fetch_all(pool)
    .await
}

/// Um cliente na carteira de honorários.
#[derive(Debug, Clone, Serialize)]
pub struct LinhaCliente {
    pub cliente_id: i64,
    pub cliente: String,
    pub whatsapp: Option<String>,
    pub cadastro: Option<Cadastro>,
    /// Reajuste por índice que chega neste mês sem o índice digitado.
    pub reajuste_pendente: bool,
    /// Tudo o que não foi pago, vencido ou não.
    pub aberto_centavos: i64,
    pub atrasado_centavos: i64,
    pub atrasadas: i64,
    /// Tudo o que já venceu (pago ou não): a base da inadimplência.
    pub vencido_centavos: i64,
    /// atrasado ÷ vencido, em centésimos de ponto.
    pub inadimplencia_pontos: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Carteira {
    pub mes: String,
    pub hoje: String,
    pub pix: Option<Pix>,
    pub cobrancas: Vec<Cobranca>,
    pub extras_futuros: Vec<Extra>,
    pub clientes: Vec<LinhaCliente>,
    /// Soma das cobranças do mês.
    pub a_receber_mes_centavos: i64,
    pub recebido_mes_centavos: i64,
    pub em_aberto_mes_centavos: i64,
    /// Vencido e não pago, de todos os meses.
    pub atrasado_centavos: i64,
    pub vencido_centavos: i64,
    pub inadimplencia_pontos: Option<i64>,
    pub sem_cadastro: usize,
}

fn razao(a: i64, b: i64) -> Option<i64> {
    (b > 0).then(|| ((a as i128 * 10_000 + b as i128 / 2) / b as i128) as i64)
}

/// A carteira de honorários do mês: gera as cobranças que faltam e soma o que há a receber.
pub async fn carteira(pool: &SqlitePool, escritorio_id: i64, clientes: &[i64], mes: &str, hoje: NaiveDate, app_url: &str) -> R<Carteira> {
    gerar(pool, clientes, mes, hoje).await?;
    let ids = serde_json::to_string(clientes).unwrap_or_else(|_| "[]".into());
    let ctx = contexto(pool, escritorio_id, app_url).await?;
    let pessoas: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, nome, whatsapp FROM clientes WHERE id IN (SELECT value FROM json_each(?)) ORDER BY nome").bind(&ids).fetch_all(pool).await?;
    let cadastros: Vec<(i64, Cadastro)> = {
        #[derive(sqlx::FromRow)]
        struct De {
            cliente_id: i64,
            #[sqlx(flatten)]
            cadastro: Cadastro,
        }
        let v: Vec<De> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{} WHERE cliente_id IN (SELECT value FROM json_each(?))",
            SELECT_CADASTRO.replacen("SELECT ", "SELECT cliente_id, ", 1)
        )))
        .bind(&ids)
        .fetch_all(pool)
        .await?;
        v.into_iter().map(|d| (d.cliente_id, d.cadastro)).collect()
    };
    let todas: Vec<Cobranca> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT_COBRANCA} WHERE b.cliente_id IN (SELECT value FROM json_each(?1)) ORDER BY b.vencimento, c.nome")))
        .bind(&ids)
        .fetch_all(pool)
        .await?;
    let extras = extras_de(pool, &ids, None).await?;
    let mut clientes_linhas = Vec::new();
    for (id, nome, whatsapp) in &pessoas {
        let cadastro = cadastros.iter().find(|(c, _)| c == id).map(|(_, c)| c.clone());
        let minhas: Vec<&Cobranca> = todas.iter().filter(|b| b.cliente_id == *id).collect();
        let venceu = |b: &Cobranca| situacao(&b.vencimento, false, false, hoje) == "atrasado";
        let aberto = minhas.iter().filter(|b| b.paga_em.is_none()).map(|b| b.valor_centavos).sum();
        let atrasadas: Vec<&&Cobranca> = minhas.iter().filter(|b| b.paga_em.is_none() && venceu(b)).collect();
        let atrasado: i64 = atrasadas.iter().map(|b| b.valor_centavos).sum();
        let vencido: i64 = minhas.iter().filter(|b| venceu(b)).map(|b| b.valor_centavos).sum();
        clientes_linhas.push(LinhaCliente {
            cliente_id: *id,
            cliente: nome.clone(),
            whatsapp: whatsapp.clone(),
            reajuste_pendente: cadastro.as_ref().is_some_and(|c| c.ativo && mensal(c, mes).3),
            cadastro,
            aberto_centavos: aberto,
            atrasado_centavos: atrasado,
            atrasadas: atrasadas.len() as i64,
            vencido_centavos: vencido,
            inadimplencia_pontos: razao(atrasado, vencido),
        });
    }
    let mut cobrancas: Vec<Cobranca> = todas.iter().filter(|b| b.competencia == mes).cloned().collect();
    for b in &mut cobrancas {
        let zap = pessoas.iter().find(|p| p.0 == b.cliente_id).and_then(|p| p.2.clone());
        completar(b, &ctx, zap.as_deref(), hoje, false);
        b.extras = extras.iter().filter(|e| e.cliente_id == b.cliente_id && e.competencia == b.competencia).cloned().collect();
    }
    let soma = |f: &dyn Fn(&Cobranca) -> bool| cobrancas.iter().filter(|b| f(b)).map(|b| b.valor_centavos).sum::<i64>();
    let (atrasado, vencido) = (clientes_linhas.iter().map(|c| c.atrasado_centavos).sum(), clientes_linhas.iter().map(|c| c.vencido_centavos).sum());
    Ok(Carteira {
        mes: mes.into(),
        hoje: hoje.to_string(),
        a_receber_mes_centavos: soma(&|_| true),
        recebido_mes_centavos: soma(&|b| b.paga_em.is_some()),
        em_aberto_mes_centavos: soma(&|b| b.paga_em.is_none()),
        atrasado_centavos: atrasado,
        vencido_centavos: vencido,
        inadimplencia_pontos: razao(atrasado, vencido),
        sem_cadastro: clientes_linhas.iter().filter(|c| c.cadastro.is_none()).count(),
        extras_futuros: extras.into_iter().filter(|e| e.competencia.as_str() > mes && !cobrancas.iter().any(|b| b.cliente_id == e.cliente_id && b.competencia == e.competencia)).collect(),
        pix: ctx.pix.clone(),
        cobrancas,
        clientes: clientes_linhas,
    })
}

/// As cobranças do cliente (portal, em Pagar): as abertas com o Pix e o QR code, e as pagas do ano.
pub async fn do_cliente(pool: &SqlitePool, escritorio_id: i64, cliente_id: i64, hoje: NaiveDate, app_url: &str) -> R<Vec<Cobranca>> {
    let mes = hoje.format("%Y-%m").to_string();
    gerar(pool, &[cliente_id], &mes, hoje).await?;
    let ctx = contexto(pool, escritorio_id, app_url).await?;
    let um_ano = somar_meses(&mes, -12).unwrap_or_default();
    let mut v: Vec<Cobranca> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT_COBRANCA} WHERE b.cliente_id = ? AND (b.paga_em IS NULL OR b.competencia >= ?) ORDER BY b.competencia DESC LIMIT 24"
    )))
    .bind(cliente_id)
    .bind(um_ano)
    .fetch_all(pool)
    .await?;
    let ids = serde_json::to_string(&[cliente_id]).unwrap_or_default();
    let extras = extras_de(pool, &ids, None).await?;
    for b in &mut v {
        completar(b, &ctx, None, hoje, true);
        // o cliente não recebe o atalho do WhatsApp do escritório
        b.whatsapp_url = None;
        b.extras = extras.iter().filter(|e| e.competencia == b.competencia).cloned().collect();
    }
    Ok(v)
}

/// Registra que a cobrança foi enviada ao cliente (o escritório clicou no WhatsApp).
pub async fn marcar_enviada(pool: &SqlitePool, cliente_id: i64, cobranca: i64, por: &str) -> R<()> {
    let n = sqlx::query("UPDATE cobrancas SET enviada_em = datetime('now'), enviada_por = ? WHERE id = ? AND cliente_id = ?")
        .bind(por)
        .bind(cobranca)
        .bind(cliente_id)
        .execute(pool)
        .await?
        .rows_affected();
    if n == 0 { Err(ErroHonorario::NaoEncontrado("cobrança não encontrada".into())) } else { Ok(()) }
}

/// Marca (ou desmarca) como paga. É manual: a Ledvia não lê o extrato do escritório.
pub async fn marcar_paga(pool: &SqlitePool, cliente_id: i64, cobranca: i64, paga: bool, por: &str) -> R<()> {
    let n = sqlx::query(
        "UPDATE cobrancas SET paga_em = CASE WHEN ?1 THEN datetime('now') END, paga_por = CASE WHEN ?1 THEN ?2 END WHERE id = ?3 AND cliente_id = ?4",
    )
    .bind(paga)
    .bind(por)
    .bind(cobranca)
    .bind(cliente_id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 { Err(ErroHonorario::NaoEncontrado("cobrança não encontrada".into())) } else { Ok(()) }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cad(reajuste: &str, pontos: Option<i64>) -> Cadastro {
        Cadastro {
            valor_centavos: 120_000,
            dia_vencimento: 31,
            inicio: "2025-03".into(),
            reajuste: reajuste.into(),
            indice: (reajuste == "indice").then(|| "IPCA".into()),
            reajuste_pontos: pontos,
            mes_reajuste: Some(3),
            ultimo_reajuste: None,
            ativo: true,
        }
    }

    #[test]
    fn reajuste_anual_uma_vez_e_depois_de_um_ano() {
        let c = cad("fixo", Some(500));
        assert_eq!(mensal(&c, "2025-03").0, 120_000, "no primeiro mês não reajusta");
        assert_eq!(mensal(&c, "2026-02").0, 120_000);
        let (v, aplicado, conta, _) = mensal(&c, "2026-03");
        assert_eq!((v, aplicado), (126_000, true));
        assert!(conta.contains("R$ 1.200,00 × (1 + 5,00%) = R$ 1.260,00"), "{conta}");
        let depois = Cadastro { valor_centavos: 126_000, ultimo_reajuste: Some("2026-03".into()), ..c.clone() };
        assert_eq!(mensal(&depois, "2026-03").0, 126_000, "não reajusta duas vezes");
        // índice sem o percentual do ano: fica pendente, sem mudar o valor
        let (v, aplicado, conta, pendente) = mensal(&cad("indice", None), "2026-03");
        assert_eq!((v, aplicado, pendente), (120_000, false, true));
        assert!(conta.contains("informe o IPCA"));
        // 4,62% de R$ 1.200,00 = R$ 55,44
        assert_eq!(mensal(&cad("indice", Some(462)), "2027-03").0, 125_544);
    }

    #[test]
    fn vencimento_e_situacao() {
        assert_eq!(vencimento("2026-02", 31).unwrap().to_string(), "2026-02-28");
        assert_eq!(vencimento("2026-12", 10).unwrap().to_string(), "2026-12-10");
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        assert_eq!(situacao("2026-12-10", true, false, hoje), "atrasado");
        assert_eq!(situacao("2026-12-15", true, false, hoje), "enviado");
        assert_eq!(situacao("2026-12-20", false, false, hoje), "a_receber");
        assert_eq!(situacao("2026-12-10", false, true, hoje), "pago");
        assert_eq!(txid(42, "2026-12"), "LV42C202612");
        assert_eq!(ler_percentual("4,5%").unwrap(), Some(450));
    }

    #[tokio::test]
    async fn carteira_gera_a_cobranca_com_pix_e_soma_os_atrasados() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Escritório Exemplo') RETURNING id").fetch_one(&pool).await.unwrap();
        let cli: i64 = sqlx::query_scalar("INSERT INTO clientes (nome, escritorio_id, whatsapp) VALUES ('Padaria Fictícia', ?, '5511900000000') RETURNING id").bind(esc).fetch_one(&pool).await.unwrap();
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        salvar_pix(&pool, esc, &Pix { chave: "00000000-0000-4000-8000-000000000001".into(), recebedor: "Escritório Exemplo".into(), cidade: "Curitiba".into() }, "Sócia").await.unwrap();
        let c = Cadastro { inicio: "2026-11".into(), dia_vencimento: 10, ..cad("nenhum", None) };
        salvar_cadastro(&pool, cli, &c, "Sócia", hoje).await.unwrap();
        incluir_extra(&pool, cli, "2026-12", "Alteração contratual", 30_000, "Sócia").await.unwrap();
        // novembro venceu e não foi pago; dezembro vence dia 10 e já passou
        let nov = carteira(&pool, esc, &[cli], "2026-11", hoje, "https://app.exemplo").await.unwrap();
        assert_eq!(nov.cobrancas.len(), 1);
        let dez = carteira(&pool, esc, &[cli], "2026-12", hoje, "https://app.exemplo").await.unwrap();
        let b = &dez.cobrancas[0];
        assert_eq!((b.mensal_centavos, b.extras_centavos, b.valor_centavos), (120_000, 30_000, 150_000));
        assert_eq!(b.situacao, "atrasado");
        let pix = b.pix.as_deref().unwrap();
        assert!(pix.contains("54071500.00") && pix.contains("LV") && pix.contains("0136"), "{pix}");
        assert!(b.whatsapp_url.as_deref().unwrap().starts_with("https://wa.me/5511900000000?text="));
        assert_eq!(dez.clientes[0].atrasado_centavos, 270_000);
        assert_eq!(dez.inadimplencia_pontos, Some(10_000));
        // pago: sai do atrasado; o avulso não entra mais no mês pago
        marcar_paga(&pool, cli, b.id, true, "Sócia").await.unwrap();
        assert!(incluir_extra(&pool, cli, "2026-12", "Outro", 1_000, "Sócia").await.is_err());
        let dez = carteira(&pool, esc, &[cli], "2026-12", hoje, "https://app.exemplo").await.unwrap();
        assert_eq!((dez.recebido_mes_centavos, dez.atrasado_centavos), (150_000, 120_000));
        assert_eq!(dez.inadimplencia_pontos, Some(4_444), "R$ 1.200 de R$ 2.700");
        // o portal traz o QR code só da cobrança aberta
        let portal = do_cliente(&pool, esc, cli, hoje, "https://app.exemplo").await.unwrap();
        assert!(portal.iter().any(|b| b.competencia == "2026-11" && b.qr_svg.is_some()));
        assert!(portal.iter().any(|b| b.competencia == "2026-12" && b.qr_svg.is_none() && b.situacao == "pago"));
        assert!(portal.iter().all(|b| b.whatsapp_url.is_none()));
        // mudar o valor refaz a cobrança aberta do mês em diante, não a paga
        salvar_cadastro(&pool, cli, &Cadastro { valor_centavos: 100_000, ..c }, "Sócia", hoje).await.unwrap();
        let dez = carteira(&pool, esc, &[cli], "2026-12", hoje, "https://app.exemplo").await.unwrap();
        assert_eq!(dez.cobrancas[0].valor_centavos, 150_000);
    }
}
