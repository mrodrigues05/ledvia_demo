//! Obrigações do mês da carteira e entrega de guias com confirmação (demanda L2).
//!
//! O calendário sai de `motor::obrigacoes` (código puro); aqui se junta o que é
//! fato: a guia que o escritório enviou, quem é o responsável, quando o cliente
//! abriu no portal e, se informado, quando pagou. Enviar a guia publica no
//! portal e põe um e-mail na caixa de saída (`avisos`): só sai se o escritório
//! configurou um enviador. O WhatsApp é o atalho wa.me com o texto pronto.

use std::collections::HashSet;

use chrono::NaiveDate;
use motor::obrigacoes::{self as cal, Perfil};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::checklist::Pessoa;
use crate::pedidos::{Anexo, url_whatsapp};

#[derive(Debug, thiserror::Error)]
pub enum ErroObrigacao {
    #[error("{0}")]
    Invalido(String),
    #[error("{0}")]
    NaoEncontrado(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Serialize)]
pub struct Linha {
    pub cliente_id: i64,
    pub cliente: String,
    pub chave: String,
    pub nome: String,
    pub competencia: String,
    pub vencimento: String,
    pub data_legal: String,
    pub regra: String,
    /// a_gerar | enviada | aberta | paga (calculada em `motor::obrigacoes::situacao`)
    pub situacao: &'static str,
    pub atrasada: bool,
    pub guia_id: Option<i64>,
    pub responsavel_id: Option<i64>,
    pub responsavel: Option<String>,
    /// valor digitado pelo escritório ao enviar a guia (R$)
    pub valor: Option<f64>,
    pub arquivo_nome: Option<String>,
    pub enviada_em: Option<String>,
    pub enviada_por: Option<String>,
    pub aberta_em: Option<String>,
    pub aberturas: i64,
    pub paga_em: Option<String>,
    /// atalho wa.me com a mensagem pronta (só guia enviada)
    pub whatsapp_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct PerfilCliente {
    pub cliente_id: i64,
    pub nome: String,
    pub regime: Option<String>,
    pub tem_folha: bool,
    pub tem_parcelamento: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Contagem {
    pub total: usize,
    pub a_gerar: usize,
    pub enviadas: usize,
    pub abertas: usize,
    pub pagas: usize,
    pub atrasadas: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Painel {
    pub mes: String,
    pub hoje: String,
    pub linhas: Vec<Linha>,
    pub contagem: Contagem,
    /// o que o calendário ainda não cobre, por cliente
    pub fora: Vec<(String, String)>,
    pub perfis: Vec<PerfilCliente>,
    pub equipe: Vec<Pessoa>,
}

#[derive(sqlx::FromRow)]
struct GuiaBanco {
    id: i64,
    cliente_id: i64,
    obrigacao: String,
    competencia: String,
    vencimento: String,
    responsavel_id: Option<i64>,
    responsavel: Option<String>,
    valor_centavos: Option<i64>,
    arquivo_nome: Option<String>,
    enviada_em: Option<String>,
    enviada_por: Option<String>,
    aberta_em: Option<String>,
    aberturas: i64,
    paga_em: Option<String>,
}

const SELECT_GUIA: &str = "SELECT g.id, g.cliente_id, g.obrigacao, g.competencia, g.vencimento, g.responsavel_id, u.nome AS responsavel,
        g.valor_centavos, g.arquivo_nome, g.enviada_em, g.enviada_por, g.aberta_em, g.aberturas, g.paga_em
   FROM guias g LEFT JOIN usuarios u ON u.id = g.responsavel_id";

fn data_br(d: &str) -> String {
    NaiveDate::parse_from_str(d, "%Y-%m-%d").map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_else(|_| d.to_string())
}

/// Texto pronto para o WhatsApp: link do portal, valor e vencimento.
pub fn mensagem_guia(escritorio: &str, cliente: &str, nome: &str, competencia: &str, vencimento: &str, valor: Option<f64>, portal: &str) -> String {
    let valor = valor.map(|v| format!("\nValor: {}", motor::util::formatar_reais(v))).unwrap_or_default();
    format!(
        "Olá, {cliente}. Aqui é do {escritorio}.\nA guia {nome} (referência {competencia}) está no seu portal: {portal}{valor}\nVencimento: {}",
        data_br(vencimento)
    )
}

/// "1.234,56", "1234,56" ou "1234.56" → centavos. Vazio = sem valor.
pub fn ler_valor(t: &str) -> Result<Option<i64>, ErroObrigacao> {
    let t = t.trim().trim_start_matches("R$").trim();
    if t.is_empty() {
        return Ok(None);
    }
    let normal = if t.contains(',') { t.replace('.', "").replace(',', ".") } else { t.to_string() };
    match normal.parse::<f64>() {
        Ok(v) if (0.0..1e12).contains(&v) => Ok(Some((v * 100.0).round() as i64)),
        _ => Err(ErroObrigacao::Invalido("valor inválido; use, por exemplo, 1.234,56".into())),
    }
}

async fn perfis(pool: &SqlitePool, clientes: &[i64]) -> Result<Vec<PerfilCliente>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id AS cliente_id, nome, regime_tributario AS regime, tem_folha != 0 AS tem_folha, tem_parcelamento != 0 AS tem_parcelamento
           FROM clientes WHERE id IN (SELECT value FROM json_each(?)) ORDER BY nome",
    )
    .bind(serde_json::to_string(clientes).unwrap_or_else(|_| "[]".into()))
    .fetch_all(pool)
    .await
}

#[allow(clippy::too_many_arguments)]
fn linha(c: &PerfilCliente, chave: &str, competencia: &str, vencimento: &str, data_legal: &str, regra: &str, g: Option<&GuiaBanco>, hoje: NaiveDate, contexto: &Contexto) -> Linha {
    let enviada = g.is_some_and(|g| g.enviada_em.is_some());
    let situacao = cal::situacao(enviada, g.is_some_and(|g| g.aberta_em.is_some()), g.is_some_and(|g| g.paga_em.is_some()));
    let venc = NaiveDate::parse_from_str(vencimento, "%Y-%m-%d").unwrap_or(hoje);
    let valor = g.and_then(|g| g.valor_centavos).map(|c| c as f64 / 100.0);
    let nome = cal::nome(chave);
    let whatsapp_url = enviada.then(|| {
        let numero = contexto.whatsapp.iter().find(|(id, _)| *id == c.cliente_id).and_then(|(_, n)| n.as_deref());
        url_whatsapp(numero, &mensagem_guia(&contexto.escritorio, &c.nome, nome, competencia, vencimento, valor, &contexto.portal))
    });
    Linha {
        cliente_id: c.cliente_id,
        cliente: c.nome.clone(),
        chave: chave.to_string(),
        nome: nome.to_string(),
        competencia: competencia.to_string(),
        vencimento: vencimento.to_string(),
        data_legal: data_legal.to_string(),
        regra: regra.to_string(),
        situacao,
        atrasada: cal::atrasada(venc, hoje, situacao),
        guia_id: g.map(|g| g.id),
        responsavel_id: g.and_then(|g| g.responsavel_id),
        responsavel: g.and_then(|g| g.responsavel.clone()),
        valor,
        arquivo_nome: g.and_then(|g| g.arquivo_nome.clone()),
        enviada_em: g.and_then(|g| g.enviada_em.clone()),
        enviada_por: g.and_then(|g| g.enviada_por.clone()),
        aberta_em: g.and_then(|g| g.aberta_em.clone()),
        aberturas: g.map_or(0, |g| g.aberturas),
        paga_em: g.and_then(|g| g.paga_em.clone()),
        whatsapp_url,
    }
}

struct Contexto {
    escritorio: String,
    portal: String,
    whatsapp: Vec<(i64, Option<String>)>,
}

/// O mês de vencimento `mes` (AAAA-MM) da carteira `clientes`.
pub async fn painel(pool: &SqlitePool, escritorio_id: i64, clientes: &[i64], mes: &str, hoje: NaiveDate, app_url: &str) -> Result<Painel, ErroObrigacao> {
    if cal::ler_mes(mes).is_none() {
        return Err(ErroObrigacao::Invalido("mês deve ser AAAA-MM".into()));
    }
    let perfis = perfis(pool, clientes).await?;
    let ids = serde_json::to_string(clientes).unwrap_or_else(|_| "[]".into());
    let guias: Vec<GuiaBanco> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT_GUIA} WHERE g.cliente_id IN (SELECT value FROM json_each(?1)) AND substr(g.vencimento, 1, 7) = ?2"
    )))
    .bind(&ids)
    .bind(mes)
    .fetch_all(pool)
    .await?;
    let escritorio: Option<String> = sqlx::query_scalar("SELECT nome FROM escritorios WHERE id = ?").bind(escritorio_id).fetch_optional(pool).await?;
    let whatsapp: Vec<(i64, Option<String>)> =
        sqlx::query_as("SELECT id, whatsapp FROM clientes WHERE id IN (SELECT value FROM json_each(?))").bind(&ids).fetch_all(pool).await?;
    let contexto = Contexto { escritorio: escritorio.unwrap_or_else(|| "seu escritório de contabilidade".into()), portal: format!("{}/pagar", app_url.trim_end_matches('/')), whatsapp };
    let mut linhas = Vec::new();
    let mut fora = Vec::new();
    let mut usadas = HashSet::new();
    for c in &perfis {
        let p = Perfil { regime: c.regime.as_deref(), tem_folha: c.tem_folha, tem_parcelamento: c.tem_parcelamento };
        let Some(calendario) = cal::do_mes(mes, &p) else { continue };
        for f in calendario.fora {
            fora.push((c.nome.clone(), f.to_string()));
        }
        for o in calendario.obrigacoes {
            let g = guias.iter().find(|g| g.cliente_id == c.cliente_id && g.obrigacao == o.chave && g.competencia == o.competencia);
            if let Some(g) = g {
                usadas.insert(g.id);
            }
            let venc = g.filter(|g| g.enviada_em.is_some()).map(|g| g.vencimento.clone()).unwrap_or_else(|| o.vencimento.to_string());
            linhas.push(linha(c, o.chave, &o.competencia, &venc, &o.data_legal.to_string(), o.regra, g, hoje, &contexto));
        }
    }
    // guia enviada que o calendário de agora não traz (o perfil mudou depois): continua à vista
    for g in guias.iter().filter(|g| !usadas.contains(&g.id) && g.enviada_em.is_some()) {
        if let Some(c) = perfis.iter().find(|c| c.cliente_id == g.cliente_id) {
            linhas.push(linha(c, &g.obrigacao, &g.competencia, &g.vencimento, &g.vencimento, "guia enviada fora do calendário de agora", Some(g), hoje, &contexto));
        }
    }
    linhas.sort_by(|a, b| b.atrasada.cmp(&a.atrasada).then(a.vencimento.cmp(&b.vencimento)).then(a.cliente.cmp(&b.cliente)).then(a.chave.cmp(&b.chave)));
    let mut contagem = Contagem { total: linhas.len(), ..Default::default() };
    for l in &linhas {
        match l.situacao {
            "a_gerar" => contagem.a_gerar += 1,
            "enviada" => contagem.enviadas += 1,
            "aberta" => contagem.abertas += 1,
            _ => contagem.pagas += 1,
        }
        contagem.atrasadas += l.atrasada as usize;
    }
    let equipe = sqlx::query_as("SELECT id, nome FROM usuarios WHERE escritorio_id = ? AND papel IN ('socio', 'analista') AND ativo = 1 ORDER BY nome")
        .bind(escritorio_id)
        .fetch_all(pool)
        .await?;
    Ok(Painel { mes: mes.to_string(), hoje: hoje.to_string(), linhas, contagem, fora, perfis, equipe })
}

/// Folha e parcelamento mudam o calendário do cliente.
pub async fn definir_perfil(pool: &SqlitePool, cliente_id: i64, tem_folha: bool, tem_parcelamento: bool) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE clientes SET tem_folha = ?, tem_parcelamento = ? WHERE id = ?").bind(tem_folha).bind(tem_parcelamento).bind(cliente_id).execute(pool).await?;
    Ok(())
}

/// A obrigação precisa estar no calendário do cliente no mês do vencimento.
async fn conferir(pool: &SqlitePool, cliente_id: i64, chave: &str, competencia: &str, vencimento: &str) -> Result<cal::Obrigacao, ErroObrigacao> {
    let c = perfis(pool, &[cliente_id]).await?.pop().ok_or_else(|| ErroObrigacao::NaoEncontrado("cliente não encontrado".into()))?;
    let mes = vencimento.get(..7).unwrap_or("");
    let p = Perfil { regime: c.regime.as_deref(), tem_folha: c.tem_folha, tem_parcelamento: c.tem_parcelamento };
    cal::do_mes(mes, &p)
        .and_then(|cal| cal.obrigacoes.into_iter().find(|o| o.chave == chave && o.competencia == competencia))
        .ok_or_else(|| ErroObrigacao::Invalido("essa obrigação não está no calendário do cliente nesse mês".into()))
}

/// Linha da guia, criada se ainda não existe. Devolve o id.
async fn guia_id(pool: &SqlitePool, cliente_id: i64, o: &cal::Obrigacao) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO guias (cliente_id, obrigacao, competencia, vencimento) VALUES (?, ?, ?, ?)
         ON CONFLICT (cliente_id, obrigacao, competencia) DO UPDATE SET obrigacao = excluded.obrigacao RETURNING id",
    )
    .bind(cliente_id)
    .bind(o.chave)
    .bind(&o.competencia)
    .bind(o.vencimento.to_string())
    .fetch_one(pool)
    .await
}

pub struct NovaGuia<'a> {
    pub chave: &'a str,
    pub competencia: &'a str,
    /// o vencimento do calendário (identifica o mês)
    pub vencimento: &'a str,
    /// a data que está na guia, se diferente (ex.: guia emitida com outra data)
    pub vencimento_guia: Option<&'a str>,
    pub valor_centavos: Option<i64>,
    pub arquivo: Anexo,
    pub por: &'a str,
}

/// Publica a guia no portal do cliente e põe um e-mail para cada acesso do cliente na caixa de saída.
/// Reenviar troca o arquivo e zera a abertura (a confirmação vale para o arquivo novo).
pub async fn enviar(pool: &SqlitePool, cliente_id: i64, n: NovaGuia<'_>) -> Result<i64, ErroObrigacao> {
    let o = conferir(pool, cliente_id, n.chave, n.competencia, n.vencimento).await?;
    let pdf = n.arquivo.bytes.starts_with(b"%PDF-");
    if !pdf {
        return Err(ErroObrigacao::Invalido("a guia precisa ser um arquivo PDF".into()));
    }
    if n.arquivo.bytes.len() > crate::pedidos::MAX_ANEXO {
        return Err(ErroObrigacao::Invalido("PDF de até 10 MB".into()));
    }
    let vencimento = match n.vencimento_guia.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => NaiveDate::parse_from_str(v, "%Y-%m-%d").map_err(|_| ErroObrigacao::Invalido("vencimento da guia deve ser AAAA-MM-DD".into()))?.to_string(),
        None => o.vencimento.to_string(),
    };
    let id = guia_id(pool, cliente_id, &o).await?;
    sqlx::query(
        "UPDATE guias SET arquivo = ?, arquivo_nome = ?, arquivo_tipo = 'application/pdf', valor_centavos = ?, vencimento = ?,
                enviada_em = datetime('now'), enviada_por = ?, aberta_em = NULL, aberturas = 0 WHERE id = ?",
    )
    .bind(&n.arquivo.bytes)
    .bind(&n.arquivo.nome)
    .bind(n.valor_centavos)
    .bind(&vencimento)
    .bind(n.por)
    .bind(id)
    .execute(pool)
    .await?;
    let (cliente, escritorio): (String, String) =
        sqlx::query_as("SELECT c.nome, COALESCE(e.nome, 'seu escritório de contabilidade') FROM clientes c LEFT JOIN escritorios e ON e.id = c.escritorio_id WHERE c.id = ?")
            .bind(cliente_id)
            .fetch_one(pool)
            .await?;
    let assunto = format!("Guia {} ({}) disponível no portal", o.nome, o.competencia);
    let valor = n.valor_centavos.map(|c| format!(" Valor: {}.", motor::util::formatar_reais(c as f64 / 100.0))).unwrap_or_default();
    let destinatarios: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, nome, email FROM usuarios WHERE cliente_id = ? AND papel = 'cliente' AND ativo = 1").bind(cliente_id).fetch_all(pool).await?;
    for (uid, nome, email) in destinatarios {
        let corpo = format!(
            "Olá, {nome}.\n\nO {escritorio} enviou a guia {} de {} para a {cliente}.{valor} Vencimento: {}.\n\nA guia está no portal Ledvia, em Pagar.",
            o.nome,
            o.competencia,
            data_br(&vencimento)
        );
        sqlx::query(
            "INSERT INTO avisos (cliente_id, usuario_id, canal, destino, assunto, corpo)
             SELECT ?, ?, 'email', ?, ?, ? WHERE NOT EXISTS (SELECT 1 FROM avisos WHERE usuario_id = ? AND assunto = ? AND status = 'pendente')",
        )
        .bind(cliente_id)
        .bind(uid)
        .bind(&email)
        .bind(&assunto)
        .bind(&corpo)
        .bind(uid)
        .bind(&assunto)
        .execute(pool)
        .await?;
    }
    Ok(id)
}

/// Responsável pela obrigação do mês (alguém da equipe do escritório do cliente; `None` tira).
pub async fn definir_responsavel(pool: &SqlitePool, cliente_id: i64, chave: &str, competencia: &str, vencimento: &str, responsavel: Option<i64>) -> Result<(), ErroObrigacao> {
    let o = conferir(pool, cliente_id, chave, competencia, vencimento).await?;
    if let Some(r) = responsavel {
        let ok: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM usuarios u JOIN clientes c ON c.escritorio_id = u.escritorio_id
             WHERE u.id = ? AND c.id = ? AND u.papel IN ('socio', 'analista') AND u.ativo = 1",
        )
        .bind(r)
        .bind(cliente_id)
        .fetch_optional(pool)
        .await?;
        if ok.is_none() {
            return Err(ErroObrigacao::Invalido("responsável precisa ser alguém da equipe do escritório".into()));
        }
    }
    let id = guia_id(pool, cliente_id, &o).await?;
    sqlx::query("UPDATE guias SET responsavel_id = ? WHERE id = ?").bind(responsavel).bind(id).execute(pool).await?;
    Ok(())
}

/// O escritório informa que a guia foi paga (ou desfaz).
pub async fn marcar_paga(pool: &SqlitePool, cliente_id: i64, guia: i64, paga: bool) -> Result<(), ErroObrigacao> {
    let r = sqlx::query("UPDATE guias SET paga_em = CASE WHEN ? THEN COALESCE(paga_em, datetime('now')) END WHERE id = ? AND cliente_id = ? AND enviada_em IS NOT NULL")
        .bind(paga)
        .bind(guia)
        .bind(cliente_id)
        .execute(pool)
        .await?;
    if r.rows_affected() == 0 {
        return Err(ErroObrigacao::NaoEncontrado("guia não encontrada".into()));
    }
    Ok(())
}

/// Guia como o cliente vê no portal (Pagar).
#[derive(Debug, Clone, Serialize)]
pub struct GuiaPortal {
    pub id: i64,
    pub nome: String,
    pub competencia: String,
    pub vencimento: String,
    pub valor: Option<f64>,
    pub arquivo_nome: Option<String>,
    pub enviada_em: Option<String>,
    pub aberta_em: Option<String>,
    pub paga_em: Option<String>,
}

/// As guias enviadas ao cliente, da mais nova para a mais antiga (até 24).
pub async fn do_cliente(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<GuiaPortal>, sqlx::Error> {
    let gs: Vec<GuiaBanco> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT_GUIA} WHERE g.cliente_id = ? AND g.enviada_em IS NOT NULL ORDER BY g.vencimento DESC, g.id DESC LIMIT 24"
    )))
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    Ok(gs
        .into_iter()
        .map(|g| GuiaPortal {
            id: g.id,
            nome: cal::nome(&g.obrigacao).to_string(),
            competencia: g.competencia,
            vencimento: g.vencimento,
            valor: g.valor_centavos.map(|c| c as f64 / 100.0),
            arquivo_nome: g.arquivo_nome,
            enviada_em: g.enviada_em,
            aberta_em: g.aberta_em,
            paga_em: g.paga_em,
        })
        .collect())
}

/// O PDF da guia. Quando quem abre é o cliente, registra a abertura (a primeira fica guardada).
pub async fn abrir(pool: &SqlitePool, cliente_id: i64, guia: i64, pelo_cliente: bool) -> Result<Option<Anexo>, sqlx::Error> {
    type Arquivo = (Option<String>, Option<String>, Option<Vec<u8>>);
    let a: Option<Arquivo> =
        sqlx::query_as("SELECT arquivo_nome, arquivo_tipo, arquivo FROM guias WHERE id = ? AND cliente_id = ? AND enviada_em IS NOT NULL")
            .bind(guia)
            .bind(cliente_id)
            .fetch_optional(pool)
            .await?;
    let Some((Some(nome), tipo, Some(bytes))) = a else { return Ok(None) };
    if pelo_cliente {
        sqlx::query("UPDATE guias SET aberta_em = COALESCE(aberta_em, datetime('now')), aberturas = aberturas + 1 WHERE id = ?").bind(guia).execute(pool).await?;
    }
    Ok(Some(Anexo { nome, tipo: tipo.unwrap_or_else(|| "application/pdf".into()), bytes }))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn valor_em_reais() {
        assert_eq!(ler_valor("1.234,56").unwrap(), Some(123456));
        assert_eq!(ler_valor("R$ 99,9").unwrap(), Some(9990));
        assert_eq!(ler_valor("10.5").unwrap(), Some(1050));
        assert_eq!(ler_valor(" ").unwrap(), None);
        assert!(ler_valor("abc").is_err());
        assert!(ler_valor("-3").is_err());
    }

    #[test]
    fn mensagem_tem_portal_valor_e_vencimento() {
        let m = mensagem_guia("Escritório X", "Padaria", "DAS do Simples Nacional", "2026-11", "2026-12-21", Some(1234.5), "https://app/pagar");
        assert!(m.contains("https://app/pagar") && m.contains("R$ 1.234,50") && m.contains("21/12/2026"), "{m}");
    }

    #[tokio::test]
    async fn enviar_abrir_e_confirmar() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let c = crate::pipeline::criar_cliente(&pool, "Padaria", Some("12345678000190"), Some("simples_nacional"), None).await.unwrap().id;
        let hoje = d("2026-12-22");
        let p = painel(&pool, 1, &[c], "2026-12", hoje, "https://app").await.unwrap();
        assert_eq!(p.linhas.len(), 1);
        let das = &p.linhas[0];
        assert_eq!((das.chave.as_str(), das.vencimento.as_str(), das.situacao, das.atrasada), ("das", "2026-12-21", "a_gerar", true));
        assert_eq!(p.contagem.atrasadas, 1);
        // folha liga DCTFWeb e FGTS
        definir_perfil(&pool, c, true, false).await.unwrap();
        assert_eq!(painel(&pool, 1, &[c], "2026-12", hoje, "https://app").await.unwrap().linhas.len(), 3);
        // não é PDF
        let nova = |bytes: &[u8]| NovaGuia {
            chave: "das",
            competencia: "2026-11",
            vencimento: "2026-12-21",
            vencimento_guia: None,
            valor_centavos: Some(12345),
            arquivo: Anexo { nome: "das.pdf".into(), tipo: "application/pdf".into(), bytes: bytes.to_vec() },
            por: "Sofia",
        };
        assert!(enviar(&pool, c, nova(b"oi")).await.is_err());
        let fora = NovaGuia { chave: "defis", ..nova(b"%PDF-1.4") };
        assert!(enviar(&pool, c, fora).await.is_err(), "DEFIS não vence em dezembro");
        let id = enviar(&pool, c, nova(b"%PDF-1.4 guia")).await.unwrap();
        let l = painel(&pool, 1, &[c], "2026-12", hoje, "https://app").await.unwrap().linhas.into_iter().find(|l| l.chave == "das").unwrap();
        assert_eq!((l.situacao, l.atrasada, l.valor), ("enviada", true, Some(123.45)));
        assert!(l.whatsapp_url.as_deref().unwrap().starts_with("https://wa.me/?text="), "sem telefone: escolhe o contato");
        // o escritório baixar não conta como abertura
        assert!(abrir(&pool, c, id, false).await.unwrap().is_some());
        assert!(do_cliente(&pool, c).await.unwrap()[0].aberta_em.is_none());
        assert!(abrir(&pool, c + 1, id, true).await.unwrap().is_none(), "guia de outro cliente");
        abrir(&pool, c, id, true).await.unwrap().unwrap();
        let l = painel(&pool, 1, &[c], "2026-12", hoje, "https://app").await.unwrap().linhas.into_iter().find(|l| l.chave == "das").unwrap();
        assert_eq!((l.situacao, l.atrasada, l.aberturas), ("aberta", false, 1));
        assert!(l.aberta_em.is_some());
        marcar_paga(&pool, c, id, true).await.unwrap();
        assert!(do_cliente(&pool, c).await.unwrap()[0].paga_em.is_some());
        // reenviar zera a abertura
        enviar(&pool, c, nova(b"%PDF-1.4 nova")).await.unwrap();
        assert!(do_cliente(&pool, c).await.unwrap()[0].aberta_em.is_none());
    }
}
