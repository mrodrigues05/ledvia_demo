//! Notas direto do governo (demanda L1): com o certificado A1 do cliente, a Ledvia busca as
//! NF-e na Distribuição DF-e da SEFAZ e as NFS-e no Ambiente de Dados Nacional, todo dia.
//!
//! O documento baixado entra pelo mesmo caminho do XML enviado pelo escritório: a fonte de
//! arquivo `nfe_xml` do cliente, o leitor `fontes::notas_xml`, a camada bruta (que não duplica
//! a nota já enviada à mão: o id é a chave) e a conferência da ingestão.
//!
//! Certificado: cifrado pelo cofre (`CHAVE_CREDENCIAIS`), nunca volta à tela, e cada uso fica
//! na auditoria (quem, quando, para quê). O último NSU fica por cliente e serviço; sem
//! documento novo, nenhuma consulta antes de 1 hora (regra da SEFAZ; na NFS-e, por cautela).

pub mod certificado;
pub mod nfe;
pub mod nfse;
pub mod transporte;
mod xml;

#[cfg(test)]
mod testes;

use std::io::Read;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chrono::{Duration, NaiveDate, NaiveDateTime};
use serde::Serialize;
use serde_json::json;
use sqlx::{Row, SqlitePool};

use crate::cofre::Cofre;
use crate::fontes::{self, Entrada};
use crate::pipeline;
pub use transporte::{ErroTransporte, Transporte, TransporteGravado, TransporteHttp};

const FORMATO: &str = "%Y-%m-%d %H:%M:%S";
/// Sem documento novo (ou com tudo lido): o governo pede 1 hora sem consultar.
const ESPERA_SEM_NOVIDADE: i64 = 1;
/// Páginas (de até 50 documentos) por busca; o resto fica para a próxima.
const MAX_PAGINAS: usize = 20;
/// Um documento aberto do gzip não passa disto (proteção contra arquivo que incha).
const MAX_DOCUMENTO: u64 = 10 * 1024 * 1024;
/// Aviso de vencimento do certificado.
pub const DIAS_AVISO_VENCIMENTO: i64 = 30;

pub const SERVICOS: [(&str, &str); 2] = [("nfe", "NF-e (SEFAZ)"), ("nfse", "NFS-e (Ambiente Nacional)")];

/// Sigla e código IBGE das UF (cUFAutor da NF-e).
pub const UFS: [(&str, &str); 27] = [
    ("AC", "12"), ("AL", "27"), ("AP", "16"), ("AM", "13"), ("BA", "29"), ("CE", "23"), ("DF", "53"), ("ES", "32"), ("GO", "52"),
    ("MA", "21"), ("MT", "51"), ("MS", "50"), ("MG", "31"), ("PA", "15"), ("PB", "25"), ("PR", "41"), ("PE", "26"), ("PI", "22"),
    ("RJ", "33"), ("RN", "24"), ("RS", "43"), ("RO", "11"), ("RR", "14"), ("SC", "42"), ("SP", "35"), ("SE", "28"), ("TO", "17"),
];

fn txt(t: NaiveDateTime) -> String {
    t.format(FORMATO).to_string()
}

fn ler_data(t: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(t, FORMATO).ok()
}

fn br(d: NaiveDate) -> String {
    d.format("%d/%m/%Y").to_string()
}

fn digitos(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

#[derive(Debug, thiserror::Error)]
pub enum ErroNotasGov {
    /// Mensagem para o escritório, já em português claro.
    #[error("{0}")]
    Invalido(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

impl From<pipeline::ErroPipeline> for ErroNotasGov {
    fn from(e: pipeline::ErroPipeline) -> Self {
        ErroNotasGov::Invalido(e.to_string())
    }
}

fn invalido(m: impl Into<String>) -> ErroNotasGov {
    ErroNotasGov::Invalido(m.into())
}

// ---------- certificado ----------

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InfoCertificado {
    pub titular: String,
    pub documento: String,
    pub valido_ate: String,
    pub uf: String,
    pub enviado_em: String,
    pub dias_para_vencer: i64,
    /// vence em até 30 dias
    pub vence_logo: bool,
    pub vencido: bool,
}

fn info(titular: String, documento: String, valido_ate: String, uf: String, enviado_em: String, hoje: NaiveDate) -> InfoCertificado {
    let dias = NaiveDate::parse_from_str(&valido_ate, "%Y-%m-%d").map(|v| (v - hoje).num_days()).unwrap_or(-1);
    let uf = UFS.iter().find(|(_, c)| *c == uf).map_or(uf, |(s, _)| s.to_string());
    InfoCertificado { titular, documento, valido_ate, uf, enviado_em, dias_para_vencer: dias, vence_logo: (0..=DIAS_AVISO_VENCIMENTO).contains(&dias), vencido: dias < 0 }
}

pub async fn certificado(pool: &SqlitePool, cliente_id: i64, hoje: NaiveDate) -> Result<Option<InfoCertificado>, sqlx::Error> {
    let r: Option<(String, String, String, String, String)> =
        sqlx::query_as("SELECT titular, documento, valido_ate, uf, enviado_em FROM certificados_cliente WHERE cliente_id = ?").bind(cliente_id).fetch_optional(pool).await?;
    Ok(r.map(|(t, d, v, u, e)| info(t, d, v, u, e, hoje)))
}

fn codigo_uf(uf: &str) -> Option<&'static str> {
    let u = uf.trim().to_uppercase();
    UFS.iter().find(|(s, c)| *s == u || *c == u).map(|(_, c)| *c)
}

async fn cnpj_cliente(pool: &SqlitePool, cliente_id: i64) -> Result<String, ErroNotasGov> {
    let c = pipeline::obter_cliente(pool, cliente_id).await?.ok_or_else(|| invalido("cliente não encontrado"))?;
    let d = digitos(c.cnpj.as_deref().unwrap_or_default());
    if d.len() != 14 && d.len() != 11 {
        return Err(invalido("cadastre o CNPJ do cliente antes: é por ele que o governo entrega as notas"));
    }
    Ok(d)
}

/// O que vem do formulário de envio do certificado.
pub struct EnvioCertificado<'a> {
    pub pfx: &'a [u8],
    pub senha: &'a str,
    pub uf: &'a str,
    pub quem: &'a str,
}

/// Guarda o certificado do cliente (substitui o anterior). A senha não fica guardada.
pub async fn salvar_certificado(pool: &SqlitePool, cofre: &Cofre, cliente_id: i64, e: EnvioCertificado<'_>, hoje: NaiveDate) -> Result<InfoCertificado, ErroNotasGov> {
    let uf = codigo_uf(e.uf).ok_or_else(|| invalido("escolha a UF do cliente"))?;
    let cnpj = cnpj_cliente(pool, cliente_id).await?;
    let a = certificado::abrir(e.pfx, e.senha).map_err(invalido)?;
    if a.valido_ate < hoje {
        return Err(invalido(format!("este certificado venceu em {}: envie o certificado novo", br(a.valido_ate))));
    }
    if a.documento.is_empty() {
        return Err(invalido("o certificado não diz de qual CNPJ é: envie o e-CNPJ A1 do cliente"));
    }
    if !certificado::mesma_empresa(&a.documento, &cnpj) {
        return Err(invalido(format!("este certificado é de outro CNPJ ({}): envie o do próprio cliente", a.documento)));
    }
    let cifrado = cofre.cifrar(&json!({"pem": a.identidade_pem}));
    sqlx::query(
        "INSERT INTO certificados_cliente (cliente_id, titular, documento, valido_ate, uf, identidade_cifrada, enviado_por, enviado_em)
         VALUES (?, ?, ?, ?, ?, ?, ?, datetime('now'))
         ON CONFLICT(cliente_id) DO UPDATE SET titular = excluded.titular, documento = excluded.documento, valido_ate = excluded.valido_ate,
           uf = excluded.uf, identidade_cifrada = excluded.identidade_cifrada, enviado_por = excluded.enviado_por, enviado_em = excluded.enviado_em",
    )
    .bind(cliente_id)
    .bind(&a.titular)
    .bind(&a.documento)
    .bind(a.valido_ate.to_string())
    .bind(uf)
    .bind(cifrado)
    .bind(e.quem)
    .execute(pool)
    .await?;
    // certificado novo: a busca diária começa na próxima volta do agendador e o erro antigo some
    for (s, _) in SERVICOS {
        sqlx::query(
            "INSERT INTO notas_governo (cliente_id, servico) VALUES (?, ?)
             ON CONFLICT(cliente_id, servico) DO UPDATE SET ultimo_erro = NULL, falhas = 0, proxima_busca = NULL",
        )
        .bind(cliente_id)
        .bind(s)
        .execute(pool)
        .await?;
    }
    Ok(certificado(pool, cliente_id, hoje).await?.expect("acabou de ser gravado"))
}

/// Remove o certificado. O que já entrou fica; a busca para.
pub async fn remover_certificado(pool: &SqlitePool, cliente_id: i64) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM certificados_cliente WHERE cliente_id = ?").bind(cliente_id).execute(pool).await?.rows_affected() > 0)
}

/// Quem pediu a busca: a pessoa (id e e-mail) ou o agendador.
#[derive(Debug, Clone)]
pub struct Quem {
    pub usuario_id: Option<i64>,
    pub nome: String,
}

impl Quem {
    pub fn agendador() -> Self {
        Quem { usuario_id: None, nome: "agendador".into() }
    }
}

/// Registra o uso do certificado na auditoria do escritório (quem, quando, para quê).
async fn registrar_uso(pool: &SqlitePool, cliente_id: i64, quem: &Quem, servico: &str, para_que: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO auditoria (escritorio_id, usuario_id, usuario_email, metodo, caminho, cliente_id, status, detalhe)
         SELECT escritorio_id, ?, ?, 'USO', ?, id, 200, ? FROM clientes WHERE id = ?",
    )
    .bind(quem.usuario_id)
    .bind(&quem.nome)
    .bind(format!("certificado:{servico}"))
    .bind(format!("certificado A1 usado para: {para_que}"))
    .bind(cliente_id)
    .execute(pool)
    .await?;
    Ok(())
}

// ---------- estado ----------

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct EstadoServico {
    pub servico: String,
    pub nome: String,
    pub ultimo_nsu: String,
    pub ultima_busca: Option<String>,
    pub proxima_busca: Option<String>,
    pub nao_antes_de: Option<String>,
    pub notas_total: i64,
    pub notas_ultima: i64,
    pub resumos_total: i64,
    pub ultimo_erro: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Estado {
    pub certificado: Option<InfoCertificado>,
    pub servicos: Vec<EstadoServico>,
    /// Resumos de NF-e recebidas que ainda não viraram nota completa.
    pub resumos_pendentes: i64,
}

pub async fn estado(pool: &SqlitePool, cliente_id: i64, hoje: NaiveDate) -> Result<Estado, sqlx::Error> {
    let linhas = sqlx::query("SELECT * FROM notas_governo WHERE cliente_id = ?").bind(cliente_id).fetch_all(pool).await?;
    let servicos = SERVICOS
        .iter()
        .map(|(s, nome)| {
            let l = linhas.iter().find(|l| l.get::<String, _>("servico") == *s);
            EstadoServico {
                servico: s.to_string(),
                nome: nome.to_string(),
                ultimo_nsu: l.map(|l| l.get("ultimo_nsu")).unwrap_or_else(|| "0".into()),
                ultima_busca: l.and_then(|l| l.get("ultima_busca")),
                proxima_busca: l.and_then(|l| l.get("proxima_busca")),
                nao_antes_de: l.and_then(|l| l.get("nao_antes_de")),
                notas_total: l.map(|l| l.get("notas_total")).unwrap_or(0),
                notas_ultima: l.map(|l| l.get("notas_ultima")).unwrap_or(0),
                resumos_total: l.map(|l| l.get("resumos_total")).unwrap_or(0),
                ultimo_erro: l.and_then(|l| l.get("ultimo_erro")),
            }
        })
        .collect();
    let resumos_pendentes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notas_governo_resumos r WHERE r.cliente_id = ?1
           AND NOT EXISTS (SELECT 1 FROM fontes f JOIN registros_brutos b ON b.fonte_id = f.id AND b.entidade = 'nfe' AND b.id_externo = r.chave WHERE f.cliente_id = ?1)",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await?;
    Ok(Estado { certificado: certificado(pool, cliente_id, hoje).await?, servicos, resumos_pendentes })
}

// ---------- busca ----------

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ResultadoBusca {
    pub servico: String,
    /// Notas (e cancelamentos) que a fonte ainda não tinha.
    pub notas_novas: i64,
    pub resumos_novos: i64,
    pub documentos: usize,
    pub ingestao_id: Option<i64>,
    pub erro: Option<String>,
    pub mensagem: String,
}

/// Abre o docZip (base64 de gzip) em texto.
pub fn abrir_documento(zip: &str) -> Result<String, String> {
    let limpo: String = zip.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = B64.decode(limpo).map_err(|_| "documento com base64 inválido".to_string())?;
    let mut saida = Vec::new();
    flate2::read::GzDecoder::new(&bytes[..]).take(MAX_DOCUMENTO + 1).read_to_end(&mut saida).map_err(|_| "documento com gzip inválido".to_string())?;
    if saida.len() as u64 > MAX_DOCUMENTO {
        return Err("documento grande demais".into());
    }
    Ok(crate::util::decodificar_texto(&saida))
}

/// O que a busca de um serviço juntou antes de gravar.
#[derive(Default)]
struct Coleta {
    arquivos: Vec<(String, Vec<u8>)>,
    resumos: Vec<(nfe::Resumo, String)>,
    ultimo_nsu: Option<String>,
    max_nsu: Option<String>,
    documentos: usize,
    /// Tudo lido (ou o governo disse que não há nada): 1 hora sem consultar.
    sem_novidade: bool,
    erro: Option<String>,
    ignorados: usize,
}

async fn coletar_nfe(t: &dyn Transporte, pem: &str, uf: &str, doc: &str, mut ult: String) -> Coleta {
    let mut c = Coleta::default();
    for _ in 0..MAX_PAGINAS {
        let (status, corpo) = match t.nfe(pem, nfe::envelope(t.tp_amb(), uf, doc, &ult)).await {
            Ok(r) => r,
            Err(e) => {
                c.erro = Some(e.to_string());
                break;
            }
        };
        let r = match nfe::ler_resposta(&corpo) {
            Ok(r) => r,
            Err(e) => {
                c.erro = Some(format!("{e} (HTTP {status})"));
                break;
            }
        };
        match r.c_stat.as_str() {
            "137" => {
                c.sem_novidade = true;
                break;
            }
            "138" => {}
            "656" => {
                c.sem_novidade = true;
                c.erro = Some("a SEFAZ pediu uma pausa por excesso de consultas (código 656). Tento de novo sozinho daqui a 1 hora".into());
                break;
            }
            outro => {
                c.erro = Some(format!("a SEFAZ respondeu: {} (código {outro})", r.x_motivo));
                break;
            }
        }
        for d in &r.documentos {
            c.documentos += 1;
            let Ok(xml) = abrir_documento(&d.zip) else {
                c.ignorados += 1;
                continue;
            };
            if d.schema.starts_with("resNFe") {
                match nfe::ler_resumo(&xml) {
                    Some(res) => c.resumos.push((res, d.nsu.clone())),
                    None => c.ignorados += 1,
                }
            } else if d.schema.starts_with("resEvento") {
                // resumo de evento: sem efeito na conta; o evento completo vem em procEventoNFe
                c.ignorados += 1;
            } else {
                c.arquivos.push((format!("nfe-nsu-{}.xml", d.nsu), xml.into_bytes()));
            }
        }
        let avancou = nfe::nsu(&r.ult_nsu) > nfe::nsu(&ult);
        if avancou {
            ult = r.ult_nsu.clone();
            c.ultimo_nsu = Some(r.ult_nsu.clone());
        }
        c.max_nsu = Some(r.max_nsu.clone());
        // tudo lido: a NT pede 1 hora antes de perguntar de novo
        if !avancou || nfe::nsu(&r.ult_nsu) >= nfe::nsu(&r.max_nsu) {
            c.sem_novidade = true;
            break;
        }
    }
    c
}

async fn coletar_nfse(t: &dyn Transporte, pem: &str, mut ult: u64) -> Coleta {
    let mut c = Coleta::default();
    for _ in 0..MAX_PAGINAS {
        let (status, corpo) = match t.nfse(pem, ult).await {
            Ok(r) => r,
            Err(e) => {
                c.erro = Some(e.to_string());
                break;
            }
        };
        let r = match nfse::ler_resposta(status, &corpo) {
            Ok(r) => r,
            Err(e) => {
                c.erro = Some(e);
                break;
            }
        };
        match r.situacao {
            "nenhum" => {
                c.sem_novidade = true;
                break;
            }
            "rejeicao" => {
                let motivo = if r.erros.is_empty() { format!("HTTP {status}") } else { r.erros.join("; ") };
                c.erro = Some(format!("o Ambiente Nacional da NFS-e recusou: {motivo}"));
                break;
            }
            _ => {}
        }
        let mut maior = ult;
        for d in &r.documentos {
            // se o NSU pedido for inclusivo, o último já lido volta: não conta de novo
            if ult > 0 && d.nsu <= ult {
                continue;
            }
            maior = maior.max(d.nsu);
            c.documentos += 1;
            match abrir_documento(&d.zip) {
                Ok(xml) => c.arquivos.push((format!("nfse-nsu-{}.xml", d.nsu), xml.into_bytes())),
                Err(_) => c.ignorados += 1,
            }
        }
        if maior <= ult {
            c.sem_novidade = true;
            break;
        }
        ult = maior;
        c.ultimo_nsu = Some(maior.to_string());
        c.max_nsu = Some(maior.to_string());
        if r.documentos.len() < 50 {
            c.sem_novidade = true;
            break;
        }
    }
    c
}

/// Busca agora um serviço para o cliente e grava o que veio. Respeita o intervalo do governo.
pub async fn buscar(
    pool: &SqlitePool,
    cofre: &Cofre,
    t: &dyn Transporte,
    cliente_id: i64,
    servico: &str,
    quem: &Quem,
    agora: NaiveDateTime,
) -> Result<ResultadoBusca, ErroNotasGov> {
    let nome = SERVICOS.iter().find(|(s, _)| *s == servico).map(|(_, n)| *n).ok_or_else(|| invalido("serviço desconhecido: use nfe ou nfse"))?;
    let cert: Option<(String, String, String)> =
        sqlx::query_as("SELECT valido_ate, uf, identidade_cifrada FROM certificados_cliente WHERE cliente_id = ?").bind(cliente_id).fetch_optional(pool).await?;
    let Some((valido_ate, uf, cifrado)) = cert else { return Err(invalido("envie o certificado A1 do cliente para começar")) };
    sqlx::query("INSERT INTO notas_governo (cliente_id, servico) VALUES (?, ?) ON CONFLICT DO NOTHING").bind(cliente_id).bind(servico).execute(pool).await?;
    let (ultimo_nsu, nao_antes_de, falhas): (String, Option<String>, i64) =
        sqlx::query_as("SELECT ultimo_nsu, nao_antes_de, falhas FROM notas_governo WHERE cliente_id = ? AND servico = ?").bind(cliente_id).bind(servico).fetch_one(pool).await?;
    if let Some(limite) = nao_antes_de.as_deref().and_then(ler_data).filter(|l| *l > agora) {
        let min = (limite - agora).num_minutes().max(1);
        return Err(invalido(format!("{nome}: o governo pede 1 hora entre consultas quando não há nota nova. Dá para buscar de novo em {min} min")));
    }
    let falha = Falha { pool, cliente_id, servico, agora, falhas };
    if NaiveDate::parse_from_str(&valido_ate, "%Y-%m-%d").is_ok_and(|v| v < agora.date()) {
        let v = NaiveDate::parse_from_str(&valido_ate, "%Y-%m-%d").map(br).unwrap_or(valido_ate);
        return falha.gravar(format!("o certificado venceu em {v}: envie o certificado novo para a busca voltar"), None).await;
    }
    let cnpj = match cnpj_cliente(pool, cliente_id).await {
        Ok(c) => c,
        Err(ErroNotasGov::Invalido(m)) => return falha.gravar(m, None).await,
        Err(e) => return Err(e),
    };
    let Some(pem) = cofre.decifrar(&cifrado).ok().and_then(|v| v.get("pem").and_then(|p| p.as_str()).map(str::to_string)) else {
        return falha.gravar("não consegui abrir o certificado guardado (a chave do servidor mudou?): envie o certificado de novo".into(), None).await;
    };
    let para_que = if quem.usuario_id.is_some() { format!("buscar agora as notas {nome}") } else { format!("busca diária das notas {nome}") };
    registrar_uso(pool, cliente_id, quem, servico, &para_que).await?;

    let c = match servico {
        "nfe" => coletar_nfe(t, &pem, &uf, &cnpj, ultimo_nsu).await,
        _ => coletar_nfse(t, &pem, ultimo_nsu.parse().unwrap_or(0)).await,
    };

    // grava o que veio pelo mesmo caminho do XML enviado
    let mut ingestao = None;
    if !c.arquivos.is_empty() {
        let plugin = fontes::plugin("nfe_xml").expect("plugin de notas");
        let fonte = pipeline::fonte_de_arquivo(pool, cofre, cliente_id, "nfe_xml", plugin.nome).await?;
        let i = pipeline::ingerir(pool, cofre, fonte.id, Entrada::Arquivos { arquivos: c.arquivos }).await?;
        if i.status != "sucesso" {
            // a nota não entrou: o NSU não anda, para buscar de novo
            let m = format!("as notas chegaram do governo, mas a leitura falhou: {}", i.erro.clone().unwrap_or_default());
            return falha.gravar(m, Some(i.id)).await;
        }
        ingestao = Some(i);
    }
    let mut resumos_novos = 0;
    for (r, nsu) in &c.resumos {
        resumos_novos += sqlx::query(
            "INSERT OR IGNORE INTO notas_governo_resumos (cliente_id, chave, emitente_doc, emitente_nome, emissao, valor, nsu) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(cliente_id)
        .bind(&r.chave)
        .bind(&r.emitente_doc)
        .bind(&r.emitente_nome)
        .bind(&r.emissao)
        .bind(r.valor)
        .bind(nsu)
        .execute(pool)
        .await?
        .rows_affected() as i64;
    }
    // nota nova = chave que a fonte ainda não tinha (a mesma nota enviada à mão antes não conta)
    let notas_novas: i64 = match &ingestao {
        Some(i) => sqlx::query_scalar(
            "SELECT COUNT(DISTINCT b.entidade || ':' || b.id_externo) FROM registros_brutos b WHERE b.fonte_id = ? AND b.ingestao_id = ?
               AND NOT EXISTS (SELECT 1 FROM registros_brutos o WHERE o.fonte_id = b.fonte_id AND o.entidade = b.entidade AND o.id_externo = b.id_externo AND o.id < b.id)",
        )
        .bind(i.fonte_id)
        .bind(i.id)
        .fetch_one(pool)
        .await?,
        None => 0,
    };
    let nao_antes = c.sem_novidade.then(|| txt(agora + Duration::hours(ESPERA_SEM_NOVIDADE)));
    let (proxima, falhas_novas) = if c.erro.is_some() && !c.sem_novidade {
        (agora + crate::agenda::espera_apos_falhas(falhas + 1), falhas + 1)
    } else if c.sem_novidade {
        (agora + Duration::hours(24), 0)
    } else {
        // ficou documento para depois (mais de 20 páginas): continua na próxima hora
        (agora + Duration::hours(ESPERA_SEM_NOVIDADE), 0)
    };
    if c.ignorados > 0 {
        tracing::info!(cliente_id, servico, ignorados = c.ignorados, "notas do governo: documentos sem efeito na conta");
    }
    let erro = c.erro.map(|e| if notas_novas > 0 { format!("{e} (antes disso, {} entraram)", crate::util::qtd(notas_novas, "nota", "notas")) } else { e });
    sqlx::query(
        "UPDATE notas_governo SET ultimo_nsu = COALESCE(?, ultimo_nsu), max_nsu = COALESCE(?, max_nsu), ultima_busca = ?, nao_antes_de = ?,
           proxima_busca = ?, notas_total = notas_total + ?, notas_ultima = ?, resumos_total = resumos_total + ?, ultimo_erro = ?, falhas = ?
         WHERE cliente_id = ? AND servico = ?",
    )
    .bind(&c.ultimo_nsu)
    .bind(&c.max_nsu)
    .bind(txt(agora))
    .bind(nao_antes)
    .bind(txt(proxima))
    .bind(notas_novas)
    .bind(notas_novas)
    .bind(resumos_novos)
    .bind(&erro)
    .bind(falhas_novas)
    .bind(cliente_id)
    .bind(servico)
    .execute(pool)
    .await?;
    let mensagem = match (&erro, notas_novas, resumos_novos) {
        (Some(e), _, _) => e.clone(),
        (None, 0, 0) => format!("{nome}: nenhuma nota nova no governo"),
        (None, n, r) => {
            let mut m = format!("{nome}: {}", crate::util::qtd(n, "nota nova entrou", "notas novas entraram"));
            if r > 0 {
                m.push_str(&format!("; {} de compra só em resumo (falta a manifestação)", crate::util::qtd(r, "nota", "notas")));
            }
            m
        }
    };
    Ok(ResultadoBusca { servico: servico.into(), notas_novas, resumos_novos, documentos: c.documentos, ingestao_id: ingestao.map(|i| i.id), erro, mensagem })
}

/// Grava a falha da busca: o erro em português, a espera crescente e o NSU parado.
struct Falha<'a> {
    pool: &'a SqlitePool,
    cliente_id: i64,
    servico: &'a str,
    agora: NaiveDateTime,
    falhas: i64,
}

impl Falha<'_> {
    async fn gravar(&self, m: String, ingestao_id: Option<i64>) -> Result<ResultadoBusca, ErroNotasGov> {
        sqlx::query("UPDATE notas_governo SET ultimo_erro = ?, falhas = falhas + 1, ultima_busca = ?, proxima_busca = ? WHERE cliente_id = ? AND servico = ?")
            .bind(&m)
            .bind(txt(self.agora))
            .bind(txt(self.agora + crate::agenda::espera_apos_falhas(self.falhas + 1)))
            .bind(self.cliente_id)
            .bind(self.servico)
            .execute(self.pool)
            .await?;
        Ok(ResultadoBusca { servico: self.servico.into(), notas_novas: 0, resumos_novos: 0, documentos: 0, ingestao_id, erro: Some(m.clone()), mensagem: m })
    }
}

/// Busca diária: os clientes com certificado válido cujo horário chegou. O agendador do back-end
/// chama a cada minuto; cada serviço é reservado antes da busca (duas passadas não repetem).
pub async fn executar_pendentes(pool: &SqlitePool, cofre: &Cofre, t: &dyn Transporte, agora: NaiveDateTime) -> Result<Vec<ResultadoBusca>, sqlx::Error> {
    let devidos: Vec<(i64, String)> = sqlx::query_as(
        "SELECT c.cliente_id, s.servico FROM certificados_cliente c
         CROSS JOIN (SELECT 'nfe' AS servico UNION ALL SELECT 'nfse') s
         LEFT JOIN notas_governo n ON n.cliente_id = c.cliente_id AND n.servico = s.servico
         WHERE c.valido_ate >= ?1
           AND (n.proxima_busca IS NULL OR n.proxima_busca <= ?2)
           AND (n.nao_antes_de IS NULL OR n.nao_antes_de <= ?2)
         ORDER BY n.proxima_busca, c.cliente_id LIMIT 20",
    )
    .bind(agora.date().to_string())
    .bind(txt(agora))
    .fetch_all(pool)
    .await?;
    let mut feitas = Vec::new();
    for (cliente, servico) in devidos {
        sqlx::query(
            "INSERT INTO notas_governo (cliente_id, servico, proxima_busca) VALUES (?1, ?2, ?3)
             ON CONFLICT(cliente_id, servico) DO UPDATE SET proxima_busca = ?3",
        )
        .bind(cliente)
        .bind(&servico)
        .bind(txt(agora + Duration::hours(24)))
        .execute(pool)
        .await?;
        match buscar(pool, cofre, t, cliente, &servico, &Quem::agendador(), agora).await {
            Ok(r) => feitas.push(r),
            Err(ErroNotasGov::Banco(e)) => return Err(e),
            Err(ErroNotasGov::Invalido(m)) => tracing::warn!(cliente, servico, "notas do governo: {m}"),
        }
    }
    Ok(feitas)
}
