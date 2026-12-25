//! Exportação para o Domínio: o de-para das contas por cliente, o preparo do arquivo de uma
//! competência (a conta fica no motor, `motor::dominio`) e o registro de cada arquivo gerado.
//!
//! Regras:
//! - só sai o mês com o fechamento revisado (o número oficial, com os ajustes aprovados);
//! - o de-para vale enquanto a conta tiver o mesmo nome; renomeada ou reclassificada, pede de novo
//!   (um código da Ledvia pode passar a ser de outra conta e herdar o código errado);
//! - cada arquivo gerado fica registrado, e a tela avisa quando o mês já saiu antes.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::contabil::recorte;

#[derive(Debug)]
pub enum ErroDominio {
    Invalido(String),
    SemLancamentos,
    Banco(sqlx::Error),
}

impl From<sqlx::Error> for ErroDominio {
    fn from(e: sqlx::Error) -> Self {
        ErroDominio::Banco(e)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ContaPreparo {
    pub conta: String,
    pub nome: String,
    pub codigo_dominio: Option<String>,
    /// Havia de-para, mas a conta mudou de nome desde então: precisa de confirmação.
    pub mudou: bool,
    pub debitos: f64,
    pub creditos: f64,
    /// Conta "a classificar" ou transitória: o ideal é reclassificar antes de exportar.
    pub a_classificar: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportacaoFeita {
    pub id: i64,
    pub competencia: String,
    pub lotes: i64,
    pub total: f64,
    pub gerado_por: Option<String>,
    pub gerado_em: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Preparo {
    pub competencia: String,
    pub cnpj: Option<String>,
    pub fechamento: Option<String>,
    pub revisado_em: Option<String>,
    /// O arquivo pode ser baixado agora.
    pub pronto: bool,
    /// O que falta para o arquivo sair (vazio quando pronto).
    pub pendencias: Vec<String>,
    pub lancamentos: usize,
    pub lotes: usize,
    pub total: f64,
    pub abertura_fora: usize,
    pub mesma_conta: usize,
    pub contas: Vec<ContaPreparo>,
    pub avisos: Vec<String>,
    /// Arquivos já gerados desta competência (o mais recente primeiro).
    pub ja_exportado: Vec<ExportacaoFeita>,
    #[serde(skip)]
    pub conteudo: Option<String>,
}

fn reais(c: i64) -> f64 {
    c as f64 / 100.0
}

fn a_classificar(conta: &str) -> bool {
    conta == motor::contabil::TRANSITORIA || conta == motor::contabil::CAIXA_SEM_CONTA || conta.starts_with("3.9") || conta.starts_with("4.9")
}

/// De-para salvo: conta → (nome quando foi feito, código do Domínio).
pub async fn depara(pool: &SqlitePool, cliente_id: i64) -> Result<HashMap<String, (String, String)>, sqlx::Error> {
    let linhas: Vec<(String, String, String)> = sqlx::query_as("SELECT conta, nome, codigo FROM dominio_contas WHERE cliente_id = ?").bind(cliente_id).fetch_all(pool).await?;
    Ok(linhas.into_iter().map(|(c, n, k)| (c, (n, k))).collect())
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemDepara {
    pub conta: String,
    pub nome: String,
    /// Vazio apaga o de-para da conta.
    pub codigo: String,
}

pub async fn salvar_depara(pool: &SqlitePool, cliente_id: i64, itens: &[ItemDepara], usuario: &str) -> Result<usize, ErroDominio> {
    if itens.len() > 2000 {
        return Err(ErroDominio::Invalido("de-para grande demais".into()));
    }
    let mut tx = pool.begin().await?;
    let mut n = 0;
    for it in itens {
        let conta = it.conta.trim();
        if conta.is_empty() || conta.len() > 40 {
            return Err(ErroDominio::Invalido("conta inválida".into()));
        }
        if it.codigo.trim().is_empty() {
            sqlx::query("DELETE FROM dominio_contas WHERE cliente_id = ? AND conta = ?").bind(cliente_id).bind(conta).execute(&mut *tx).await?;
            continue;
        }
        let codigo = motor::dominio::codigo_reduzido(&it.codigo)
            .ok_or_else(|| ErroDominio::Invalido(format!("código do Domínio inválido para {conta}: use o código reduzido, só com números")))?;
        if codigo.len() > 12 {
            return Err(ErroDominio::Invalido(format!("código do Domínio longo demais para {conta}")));
        }
        sqlx::query(
            "INSERT INTO dominio_contas (cliente_id, conta, nome, codigo, atualizado_por) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (cliente_id, conta) DO UPDATE SET nome = excluded.nome, codigo = excluded.codigo,
               atualizado_por = excluded.atualizado_por, atualizado_em = datetime('now')",
        )
        .bind(cliente_id)
        .bind(conta)
        .bind(it.nome.trim())
        .bind(&codigo)
        .bind(usuario)
        .execute(&mut *tx)
        .await?;
        n += 1;
    }
    tx.commit().await?;
    Ok(n)
}

/// Os arquivos já gerados de uma competência, o mais recente primeiro.
pub async fn exportacoes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<ExportacaoFeita>, sqlx::Error> {
    let linhas: Vec<(i64, String, i64, i64, Option<String>, String)> = sqlx::query_as(
        "SELECT id, competencia, lotes, total_centavos, gerado_por, gerado_em FROM exportacoes_contabeis
         WHERE cliente_id = ? AND destino = 'dominio' AND competencia = ? ORDER BY id DESC",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    Ok(linhas
        .into_iter()
        .map(|(id, competencia, lotes, total, gerado_por, gerado_em)| ExportacaoFeita { id, competencia, lotes, total: reais(total), gerado_por, gerado_em })
        .collect())
}

/// Prepara a exportação de uma competência: o que entra, o de-para de cada conta, o que falta.
pub async fn preparar(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Preparo, ErroDominio> {
    let ini = format!("{competencia}-01");
    let fim = crate::util::somar_meses(competencia, 1).map(|m| format!("{m}-01")).ok_or_else(|| ErroDominio::Invalido("competência inválida; use AAAA-MM".into()))?;
    let base = recorte(pool, cliente_id, competencia, competencia).await?.ok_or(ErroDominio::SemLancamentos)?;
    let cnpj: Option<String> = sqlx::query_scalar::<_, Option<String>>("SELECT cnpj FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?.flatten();
    let fech: Option<(String, Option<String>)> = sqlx::query_as("SELECT status, revisado_em FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_optional(pool)
        .await?;
    let salvo = depara(pool, cliente_id).await?;
    let nome = |conta: &str| base.contabilidade.conta(conta).map(|c| c.nome.clone()).unwrap_or_else(|| conta.to_string());
    // de-para só vale com o mesmo nome de quando foi feito
    let validos: HashMap<String, String> = salvo.iter().filter(|(conta, (n, _))| *n == nome(conta)).map(|(conta, (_, k))| (conta.clone(), k.clone())).collect();
    let diario: Vec<motor::contabil::LancamentoContabil> =
        base.contabilidade.diario.iter().filter(|l| l.data.as_str() >= ini.as_str() && l.data.as_str() < fim.as_str()).cloned().collect();
    let mut pendencias = Vec::new();
    if !fech.as_ref().is_some_and(|f| f.0 == "revisado") {
        pendencias.push(format!(
            "revise o fechamento de {} antes de exportar: só o número oficial vai para o Domínio",
            motor::transicao::mes_extenso(competencia)
        ));
    }
    let (arquivo, resumo) = match motor::dominio::exportar(cnpj.as_deref().unwrap_or(""), &diario, &validos) {
        Ok(a) => (Some(a.conteudo), a.resumo),
        Err((m, r)) => {
            pendencias.push(m);
            (None, r)
        }
    };
    let contas: Vec<ContaPreparo> = resumo
        .contas
        .iter()
        .map(|c| ContaPreparo {
            nome: nome(&c.conta),
            mudou: c.codigo_dominio.is_none() && salvo.contains_key(&c.conta),
            codigo_dominio: c.codigo_dominio.clone().or_else(|| salvo.get(&c.conta).map(|s| s.1.clone())),
            debitos: reais(c.debitos),
            creditos: reais(c.creditos),
            a_classificar: a_classificar(&c.conta),
            conta: c.conta.clone(),
        })
        .collect();
    let mut avisos: Vec<String> = contas
        .iter()
        .filter(|c| c.a_classificar)
        .map(|c| format!("{}: {} a classificar; reclassifique antes ou aponte para a conta transitória do Domínio", c.nome, motor::simples::brl(c.debitos.max(c.creditos))))
        .collect();
    if contas.iter().any(|c| c.mudou) {
        avisos.push("Há contas que mudaram de nome desde o de-para: confirme o código do Domínio delas.".into());
    }
    let ja_exportado = exportacoes(pool, cliente_id, competencia).await?;
    let pronto = pendencias.is_empty() && arquivo.is_some();
    Ok(Preparo {
        competencia: competencia.to_string(),
        cnpj,
        fechamento: fech.as_ref().map(|f| f.0.clone()),
        revisado_em: fech.and_then(|f| f.1),
        pronto,
        pendencias,
        lancamentos: resumo.lancamentos,
        lotes: resumo.lotes,
        total: reais(resumo.total_centavos),
        abertura_fora: resumo.abertura_fora,
        mesma_conta: resumo.mesma_conta,
        contas,
        avisos,
        ja_exportado,
        conteudo: if pronto { arquivo } else { None },
    })
}

/// Registra um arquivo gerado (para avisar antes de importar o mesmo mês de novo).
pub async fn registrar(pool: &SqlitePool, cliente_id: i64, p: &Preparo, conteudo: &str, usuario: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO exportacoes_contabeis (cliente_id, competencia, lotes, total_centavos, sha256, gerado_por) VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(cliente_id)
    .bind(&p.competencia)
    .bind(p.lotes as i64)
    .bind((p.total * 100.0).round() as i64)
    .bind(crate::util::sha256_hex(conteudo.as_bytes()))
    .bind(usuario)
    .fetch_one(pool)
    .await
}
