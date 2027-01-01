//! Extrato por e-mail encaminhado (demanda L5): a rota de entrada e as rotas do escritório.
//!
//! `POST /api/publico/email/extrato` recebe a mensagem crua (MIME), como um serviço de entrada
//! de e-mail ou um script de IMAP entrega, com o segredo compartilhado `EMAIL_ENTRADA_SEGREDO`
//! (cabeçalho `X-Ledvia-Segredo` ou `Authorization: Bearer`). Sem o segredo no ambiente, a rota
//! fica desligada. O destinatário (`extrato+<token>@…`) diz o cliente; o envelope pode vir em
//! `X-Ledvia-Destinatario`. Cada anexo aceito vai pelo MESMO caminho do envio pela tela:
//! - OFX: fonte de arquivo e pipeline (`api::ingerir_arquivo`);
//! - CSV e XLSX: a leitura de planilha em segundo plano, com a revisão de sempre em Fontes;
//! - PDF: ainda não há leitor; o arquivo fica guardado e entra uma pendência no checklist.
//!
//! Remetente desconhecido (ou com falha de SPF/DKIM/DMARC) não importa nada: quarentena até o
//! escritório aprovar. Tudo vai para a auditoria. Passo a passo do provedor: `docs/email-extrato.md`.

use std::collections::HashSet;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use dados::email_entrada::{self as ee, AnexoRegistrado, TipoAnexo};
use dados::fontes::Entrada;
use dados::memoria_leitura;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::acesso::{DetalheAuditoria, Usuario};
use crate::api::{AppEstado, ErroApi};

const CAMINHO: &str = "/api/publico/email/extrato";
/// Segredo curto é fácil de adivinhar: a rota fica desligada.
const MIN_SEGREDO: usize = 24;

fn var(n: &str) -> Option<String> {
    std::env::var(n).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn segredo() -> Option<String> {
    var("EMAIL_ENTRADA_SEGREDO").filter(|s| s.len() >= MIN_SEGREDO)
}

fn dominio() -> Option<String> {
    var("EMAIL_ENTRADA_DOMINIO").map(|d| d.trim_start_matches('@').to_lowercase())
}

/// Comparação em tempo constante (o segredo não vaza pela demora da resposta).
fn iguais(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn segredo_do_pedido(cab: &HeaderMap) -> Option<String> {
    let texto = |n: &str| cab.get(n).and_then(|v| v.to_str().ok()).map(str::trim);
    texto("x-ledvia-segredo").map(str::to_string).or_else(|| texto("authorization").and_then(|v| v.strip_prefix("Bearer ")).map(|v| v.trim().to_string()))
}

fn mb(n: usize) -> usize {
    n / 1024 / 1024
}

/// `POST /api/publico/email/extrato`
pub(crate) async fn rota_entrada(State(e): State<AppEstado>, cab: HeaderMap, corpo: Bytes) -> Response {
    let Some(segredo) = segredo() else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"erro": "entrada de extrato por e-mail desligada (falta EMAIL_ENTRADA_SEGREDO com 24 caracteres ou mais)"}))).into_response();
    };
    if !segredo_do_pedido(&cab).is_some_and(|s| iguais(s.as_bytes(), segredo.as_bytes())) {
        return (StatusCode::UNAUTHORIZED, Json(json!({"erro": "segredo da entrada de e-mail inválido"}))).into_response();
    }
    match receber(&e, &cab, &corpo).await {
        Ok(v) => (StatusCode::OK, Json(v)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn auditar(pool: &SqlitePool, escritorio_id: i64, cliente_id: i64, quem: &str, metodo: &str, detalhe: &str) {
    let r = sqlx::query("INSERT INTO auditoria (escritorio_id, usuario_email, metodo, caminho, cliente_id, status, detalhe) VALUES (?, ?, ?, ?, ?, 200, ?)")
        .bind(escritorio_id)
        .bind(quem)
        .bind(metodo)
        .bind(CAMINHO)
        .bind(cliente_id)
        .bind(detalhe)
        .execute(pool)
        .await;
    if let Err(err) = r {
        tracing::error!("auditoria do e-mail: {err}");
    }
}

/// Resumo dos anexos para a auditoria e para a tela.
fn resumo(anexos: &[AnexoRegistrado]) -> String {
    anexos.iter().map(|a| format!("{}: {}{}", a.nome, a.situacao, a.motivo.as_deref().map(|m| format!(" ({m})")).unwrap_or_default())).collect::<Vec<_>>().join("; ")
}

async fn receber(e: &AppEstado, cab: &HeaderMap, corpo: &[u8]) -> Result<Value, ErroApi> {
    if corpo.is_empty() {
        return Err(ErroApi::requisicao("mensagem vazia"));
    }
    let m = ee::ler_mensagem(corpo);
    // o destinatário do envelope (dito pelo provedor) vale mais que o To da mensagem
    let envelope = cab.get("x-ledvia-destinatario").and_then(|v| v.to_str().ok()).map(ee::enderecos).unwrap_or_default();
    let mut dono = None;
    for d in envelope.iter().chain(m.destinatarios.iter()) {
        if let Some(t) = ee::token_do_endereco(d)
            && let Some(c) = ee::cliente_do_token(&e.pool, &t).await?
        {
            dono = Some(c);
            break;
        }
    }
    let Some((cliente_id, escritorio_id)) = dono else {
        tracing::warn!(remetente = ?m.remetente, "e-mail de extrato para endereço desconhecido");
        return Err(ErroApi::nao_encontrado("destinatário desconhecido"));
    };
    // o provedor reenvia quando não recebe resposta: a mesma mensagem não entra duas vezes
    if let Some(mid) = &m.message_id
        && let Some(id) = ee::ja_recebida(&e.pool, cliente_id, mid).await?
    {
        return Ok(json!({"mensagem_id": id, "situacao": "repetida"}));
    }
    let remetente = m.remetente.clone();
    let quem = format!("e-mail: {}", remetente.as_deref().unwrap_or("sem remetente"));
    let mut anexos = Vec::new();
    let mut aceitos: Vec<(usize, Vec<u8>)> = Vec::new();
    for (i, a) in m.anexos.into_iter().enumerate() {
        let mut r = AnexoRegistrado {
            nome: a.nome.chars().take(150).collect(),
            tipo: None,
            tamanho: a.tamanho,
            sha256: None,
            arquivo_id: None,
            situacao: "recusado".into(),
            motivo: None,
            ingestao_id: None,
            importacao_id: None,
            checklist_item_id: None,
        };
        if i >= ee::MAX_ANEXOS {
            r.motivo = Some(format!("mais de {} anexos na mensagem", ee::MAX_ANEXOS));
        } else if a.grande_demais {
            r.motivo = Some(format!("maior que {} MB", mb(ee::MAX_ANEXO)));
        } else {
            match ee::triar(&a.nome, &a.bytes) {
                Ok((nome, tipo)) => {
                    // guardado já, mesmo em quarentena: aprovar depois não depende de reenviar
                    r.arquivo_id = Some(memoria_leitura::guardar_arquivo(&e.pool, &e.armazem, escritorio_id, &nome, &a.bytes, "", Some(&quem)).await?);
                    r.nome = nome;
                    r.tipo = Some(tipo);
                    r.sha256 = Some(dados::util::sha256_hex(&a.bytes));
                    r.situacao = "aguardando".into();
                    aceitos.push((anexos.len(), a.bytes));
                }
                Err(motivo) => r.motivo = Some(motivo),
            }
        }
        anexos.push(r);
    }
    let conhecido = match &remetente {
        Some(r) => ee::remetente_conhecido(&e.pool, cliente_id, escritorio_id, r).await?,
        None => false,
    };
    let (situacao, motivo) = if aceitos.is_empty() {
        ("sem_anexo", Some(if anexos.is_empty() { "mensagem sem anexo".to_string() } else { "nenhum anexo OFX, CSV, XLSX ou PDF que passasse na conferência".to_string() }))
    } else if let Some(f) = &m.autenticacao_falhou {
        ("quarentena", Some(format!("o provedor de e-mail marcou {f}: o remetente pode ser falso; o escritório decide")))
    } else if !conhecido {
        ("quarentena", Some(format!("remetente desconhecido ({}): o escritório aprova antes de importar", remetente.as_deref().unwrap_or("sem remetente"))))
    } else {
        ("importada", None)
    };
    let motivo = match (motivo, m.partes_ignoradas) {
        (Some(t), n) if n > 0 => Some(format!("{t}; {n} partes além do limite não foram lidas")),
        (None, n) if n > 0 => Some(format!("{n} partes além do limite não foram lidas")),
        (t, _) => t,
    };
    let id = match ee::registrar(&e.pool, cliente_id, remetente.as_deref(), &m.assunto, m.message_id.as_deref(), situacao, motivo.as_deref(), &anexos).await {
        Ok(id) => id,
        // duas entregas da mesma mensagem ao mesmo tempo: a outra já registrou
        Err(sqlx::Error::Database(d)) if d.is_unique_violation() => return Ok(json!({"situacao": "repetida"})),
        Err(err) => return Err(err.into()),
    };
    if situacao == "importada" {
        importar_anexos(e, escritorio_id, cliente_id, &quem, &mut anexos, aceitos).await;
        ee::atualizar_anexos(&e.pool, id, &anexos).await?;
    }
    auditar(&e.pool, escritorio_id, cliente_id, &quem, "EMAIL", &format!("extrato por e-mail, {situacao}{}. {}", motivo.as_deref().map(|m| format!(": {m}")).unwrap_or_default(), resumo(&anexos))).await;
    Ok(json!({
        "mensagem_id": id,
        "situacao": situacao,
        "motivo": motivo,
        "anexos": anexos.iter().map(|a| json!({"nome": a.nome, "situacao": a.situacao, "motivo": a.motivo})).collect::<Vec<_>>(),
    }))
}

/// Cada anexo aceito pelo caminho do envio pela tela. O erro de um não para os outros: fica no anexo.
async fn importar_anexos(e: &AppEstado, escritorio_id: i64, cliente_id: i64, quem: &str, anexos: &mut [AnexoRegistrado], aceitos: Vec<(usize, Vec<u8>)>) {
    let mut vistos = HashSet::new();
    for (i, bytes) in aceitos {
        let a = &mut anexos[i];
        if let Err(err) = importar_um(e, escritorio_id, cliente_id, quem, a, bytes, &mut vistos).await {
            a.situacao = "erro".into();
            a.motivo = Some(err.mensagem);
        }
    }
}

async fn importar_um(e: &AppEstado, escritorio_id: i64, cliente_id: i64, quem: &str, a: &mut AnexoRegistrado, bytes: Vec<u8>, vistos: &mut HashSet<String>) -> Result<(), ErroApi> {
    let sha = a.sha256.clone().unwrap_or_default();
    if !vistos.insert(sha.clone()) || ee::arquivo_ja_recebido(&e.pool, cliente_id, &sha).await? {
        a.situacao = "repetido".into();
        a.motivo = Some("este arquivo já chegou antes: nada a importar de novo".into());
        return Ok(());
    }
    if let Some(arquivo) = a.arquivo_id {
        memoria_leitura::vincular_arquivo(&e.pool, arquivo, cliente_id).await?;
    }
    match a.tipo {
        Some(TipoAnexo::Ofx) => {
            let ing = crate::api::ingerir_arquivo(e, cliente_id, "ofx", Entrada::Arquivo { nome: a.nome.clone(), bytes }).await?;
            a.ingestao_id = Some(ing.id);
            if ing.status == "erro" {
                a.situacao = "erro".into();
                a.motivo = ing.erro;
            } else {
                a.situacao = "importado".into();
                a.motivo = Some(format!("{} novos, {} já conhecidos", dados::util::qtd(ing.brutos_novos, "registro", "registros"), ing.brutos_iguais));
            }
        }
        Some(TipoAnexo::Csv | TipoAnexo::Xlsx) => {
            a.importacao_id = Some(crate::importar::previa_sem_tela(e, escritorio_id, cliente_id, &a.nome, bytes, quem).await?);
            a.situacao = "em_revisao".into();
            a.motivo = Some("lida como as planilhas enviadas pela tela: confira e confirme em Fontes".into());
        }
        Some(TipoAnexo::Pdf) => {
            // sem leitor de PDF: nada é inventado; fica a pendência para alguém conferir o mês anterior
            let hoje = chrono::Local::now().format("%Y-%m").to_string();
            let comp = motor::util::somar_meses(&hoje, -1).unwrap_or(hoje);
            let nome: String = a.nome.chars().take(60).collect();
            let item = dados::checklist::criar_avulso(&e.pool, cliente_id, &comp, &format!("Extrato em PDF recebido por e-mail, conferir: {nome}"), None).await?;
            a.checklist_item_id = Some(item);
            a.situacao = "pendencia".into();
            a.motivo = Some(format!("ainda não há leitor de PDF de extrato: o arquivo ficou guardado e entrou a pendência no checklist de {}", motor::simples::mes_br(&comp)));
        }
        None => {}
    }
    Ok(())
}

// ---------- rotas do escritório ----------

async fn estado(e: &AppEstado, cliente_id: i64) -> Result<Value, ErroApi> {
    crate::api::exigir_cliente(&e.pool, cliente_id).await?;
    let token = ee::token_do_cliente(&e.pool, cliente_id).await?;
    let dominio = dominio();
    Ok(json!({
        "ligado": segredo().is_some(),
        "dominio_configurado": dominio.is_some(),
        "endereco": dominio.as_deref().map(|d| ee::endereco(&token, d)),
        "parte_local": format!("extrato+{token}"),
        "remetentes": ee::remetentes(&e.pool, cliente_id).await?,
        "mensagens": ee::listar(&e.pool, cliente_id, 15).await?,
        "limites": {"anexo_mb": mb(ee::MAX_ANEXO), "anexos": ee::MAX_ANEXOS, "tipos": ["OFX", "CSV", "XLSX", "PDF"]},
    }))
}

/// `GET /api/clientes/{id}/email-entrada`
pub(crate) async fn rota_obter(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<Json<Value>, ErroApi> {
    Ok(Json(estado(&e, id).await?))
}

/// `POST /api/clientes/{id}/email-entrada/trocar`: o endereço antigo para de receber na hora.
pub(crate) async fn rota_trocar(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<(Extension<DetalheAuditoria>, Json<Value>), ErroApi> {
    crate::api::exigir_cliente(&e.pool, id).await?;
    ee::trocar_token(&e.pool, id).await?;
    Ok((Extension(DetalheAuditoria("endereço de extrato por e-mail trocado; o antigo parou de receber".into())), Json(estado(&e, id).await?)))
}

#[derive(Deserialize)]
pub struct NovoRemetente {
    email: String,
}

/// `POST /api/clientes/{id}/email-entrada/remetentes` com `{"email": …}`
pub(crate) async fn rota_aprovar_remetente(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(r): Json<NovoRemetente>) -> Result<(Extension<DetalheAuditoria>, Json<Value>), ErroApi> {
    crate::api::exigir_cliente(&e.pool, id).await?;
    let email = ee::enderecos(&r.email).into_iter().next().filter(|x| x.len() <= 200).ok_or_else(|| ErroApi::requisicao("e-mail inválido"))?;
    ee::aprovar_remetente(&e.pool, id, &email, &u.email).await?;
    Ok((Extension(DetalheAuditoria(format!("remetente aprovado para extrato por e-mail: {email}"))), Json(estado(&e, id).await?)))
}

/// `DELETE /api/clientes/{id}/email-entrada/remetentes/{remetente}`
pub(crate) async fn rota_remover_remetente(State(e): State<AppEstado>, Path((id, remetente)): Path<(i64, i64)>) -> Result<Json<Value>, ErroApi> {
    if !ee::remover_remetente(&e.pool, id, remetente).await? {
        return Err(ErroApi::nao_encontrado("remetente não encontrado"));
    }
    Ok(Json(estado(&e, id).await?))
}

#[derive(Deserialize, Default)]
pub struct Aprovacao {
    #[serde(default)]
    lembrar_remetente: bool,
}

async fn em_quarentena(e: &AppEstado, cliente_id: i64, id: i64) -> Result<ee::MensagemRegistrada, ErroApi> {
    let m = ee::obter(&e.pool, cliente_id, id).await?.ok_or_else(|| ErroApi::nao_encontrado("mensagem não encontrada"))?;
    if m.situacao != "quarentena" {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: "esta mensagem já foi decidida".into() });
    }
    Ok(m)
}

/// `POST /api/clientes/{id}/email-entrada/mensagens/{mensagem}/aprovar`: importa os anexos da
/// quarentena pelo mesmo caminho; com `lembrar_remetente`, o remetente passa a ser conhecido.
pub(crate) async fn rota_aprovar(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path((id, msg)): Path<(i64, i64)>,
    corpo: Option<Json<Aprovacao>>,
) -> Result<(Extension<DetalheAuditoria>, Json<ee::MensagemRegistrada>), ErroApi> {
    let a = corpo.map(|Json(a)| a).unwrap_or_default();
    let m = em_quarentena(&e, id, msg).await?;
    let escritorio_id = u.escritorio_id;
    // trava primeiro: dois cliques não importam duas vezes
    if !ee::decidir(&e.pool, id, msg, "aprovada", &m.anexos, &u.email).await? {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: "esta mensagem já foi decidida".into() });
    }
    let mut anexos = m.anexos.clone();
    let mut aceitos = Vec::new();
    for (i, x) in anexos.iter_mut().enumerate().filter(|(_, x)| x.situacao == "aguardando") {
        match x.arquivo_id {
            Some(arq) => match memoria_leitura::obter_arquivo(&e.pool, &e.armazem, escritorio_id, arq).await {
                Ok(Some((_, bytes))) => aceitos.push((i, bytes)),
                _ => {
                    x.situacao = "erro".into();
                    x.motivo = Some("o arquivo guardado não foi encontrado; peça o reenvio".into());
                }
            },
            None => x.situacao = "erro".into(),
        }
    }
    let quem = format!("e-mail: {} (aprovado por {})", m.remetente.as_deref().unwrap_or("sem remetente"), u.email);
    importar_anexos(&e, escritorio_id, id, &quem, &mut anexos, aceitos).await;
    ee::atualizar_anexos(&e.pool, msg, &anexos).await?;
    if a.lembrar_remetente
        && let Some(r) = &m.remetente
    {
        ee::aprovar_remetente(&e.pool, id, r, &u.email).await?;
    }
    let detalhe = format!(
        "extrato por e-mail aprovado (de {}{}). {}",
        m.remetente.as_deref().unwrap_or("sem remetente"),
        if a.lembrar_remetente { ", remetente lembrado" } else { "" },
        resumo(&anexos)
    );
    let m = ee::obter(&e.pool, id, msg).await?.ok_or_else(|| ErroApi::nao_encontrado("mensagem não encontrada"))?;
    Ok((Extension(DetalheAuditoria(detalhe)), Json(m)))
}

/// `POST /api/clientes/{id}/email-entrada/mensagens/{mensagem}/recusar`: nada é importado.
pub(crate) async fn rota_recusar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path((id, msg)): Path<(i64, i64)>) -> Result<(Extension<DetalheAuditoria>, Json<ee::MensagemRegistrada>), ErroApi> {
    let m = em_quarentena(&e, id, msg).await?;
    let mut anexos = m.anexos.clone();
    for x in anexos.iter_mut().filter(|x| x.situacao == "aguardando") {
        x.situacao = "descartado".into();
        x.motivo = Some(format!("recusado por {}", u.email));
    }
    if !ee::decidir(&e.pool, id, msg, "recusada", &anexos, &u.email).await? {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: "esta mensagem já foi decidida".into() });
    }
    let detalhe = format!("extrato por e-mail recusado (de {}); nada importado", m.remetente.as_deref().unwrap_or("sem remetente"));
    let m = ee::obter(&e.pool, id, msg).await?.ok_or_else(|| ErroApi::nao_encontrado("mensagem não encontrada"))?;
    Ok((Extension(DetalheAuditoria(detalhe)), Json(m)))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn segredo_em_tempo_constante_e_do_cabecalho() {
        assert!(iguais(b"abc", b"abc") && !iguais(b"abc", b"abd") && !iguais(b"abc", b"abcd"));
        let mut h = HeaderMap::new();
        h.insert("authorization", "Bearer xyz".parse().unwrap());
        assert_eq!(segredo_do_pedido(&h).as_deref(), Some("xyz"));
        h.insert("x-ledvia-segredo", "abc".parse().unwrap());
        assert_eq!(segredo_do_pedido(&h).as_deref(), Some("abc"));
    }
}
