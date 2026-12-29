//! Papéis de trabalho: a conciliação de cada conta patrimonial no fim do mês.
//!
//! Para cada conta do ativo, passivo e PL com saldo ou movimento no mês:
//!
//! ```text
//! saldo contábil (balancete) = saldo do documento + itens de conciliação + diferença não explicada
//! ```
//!
//! O documento é automático quando a base já o tem: o **extrato** para as
//! contas bancárias (saldo inicial + movimentos) e os **títulos em aberto**
//! para Clientes e Fornecedores (com o aging por vencimento). Nas demais, a
//! equipe informa o saldo do documento. Os itens de conciliação do banco saem
//! sozinhos (movimento do extrato sem lançamento, pagamento do livro sem
//! movimento); os outros a equipe lança com descrição e valor.
//!
//! Cada papel é **preparado** por alguém e **revisado** por outra pessoa. A
//! assinatura guarda os números da tela: se o saldo, o documento ou os itens
//! mudarem depois, o papel fica desatualizado e precisa ser assinado de novo.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use motor::contabil::{CAIXA_SEM_CONTA, CLIENTES, FORNECEDORES, titulos_em_aberto};

use crate::contabil::Base;

#[derive(Debug, thiserror::Error)]
pub enum ErroPapel {
    #[error("{0}")]
    Invalido(String),
    #[error("conta sem papel de trabalho neste mês")]
    NaoEncontrado,
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

// ---------- regras (sem I/O) ----------

/// saldo contábil − documento − itens; `None` sem documento.
pub fn nao_explicada(contabil: i64, suporte: Option<i64>, itens: i64) -> Option<i64> {
    suporte.map(|s| contabil - s - itens)
}

/// O que foi gravado na assinatura.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Assinatura {
    pub preparado: bool,
    pub revisado: bool,
    pub contabil: Option<i64>,
    pub suporte: Option<i64>,
    pub itens: Option<i64>,
}

/// sem_suporte | com_diferenca | conciliado | preparado | revisado | desatualizado
pub fn situacao(contabil: i64, suporte: Option<i64>, itens: i64, a: &Assinatura) -> &'static str {
    if a.preparado {
        if a.contabil != Some(contabil) || a.suporte != suporte || a.itens != Some(itens) {
            return "desatualizado";
        }
        return if a.revisado { "revisado" } else { "preparado" };
    }
    match nao_explicada(contabil, suporte, itens) {
        None => "sem_suporte",
        Some(0) => "conciliado",
        Some(_) => "com_diferenca",
    }
}

/// Faixa de atraso de um título no fim do mês (dias depois do vencimento).
pub fn faixa_aging(dias_vencido: i64) -> &'static str {
    match dias_vencido {
        ..=0 => "a_vencer",
        1..=30 => "1_30",
        31..=60 => "31_60",
        61..=90 => "61_90",
        _ => "mais_90",
    }
}

pub const FAIXAS: [(&str, &str); 5] = [("a_vencer", "A vencer"), ("1_30", "Vencidos de 1 a 30 dias"), ("31_60", "De 31 a 60 dias"), ("61_90", "De 61 a 90 dias"), ("mais_90", "Mais de 90 dias")];

// ---------- papéis do mês ----------

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Papel {
    pub conta: String,
    pub nome: String,
    /// ativo | passivo | pl
    pub classe: String,
    /// Saldo final do mês no balancete, com sinal pela natureza (positivo = saldo normal), em centavos.
    pub saldo_contabil: i64,
    /// extrato | titulos_receber | titulos_pagar | informado
    pub tipo_suporte: &'static str,
    pub suporte: Option<i64>,
    pub fonte_suporte: Option<String>,
    pub itens_automaticos: i64,
    pub qtd_itens_automaticos: i64,
    pub itens_manuais: i64,
    pub qtd_itens_manuais: i64,
    pub nao_explicada: Option<i64>,
    pub situacao: &'static str,
    pub preparado_por: Option<String>,
    pub preparado_em: Option<String>,
    pub revisado_por: Option<String>,
    pub revisado_em: Option<String>,
    /// Escritório de uma pessoa só: quem preparou também revisou (fica registrado assim).
    pub revisado_pelo_mesmo: bool,
    pub nota: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Totais {
    pub contas: usize,
    pub revisadas: usize,
    pub preparadas: usize,
    pub conciliadas: usize,
    pub com_diferenca: usize,
    pub sem_suporte: usize,
    pub desatualizadas: usize,
    /// A maior diferença não explicada, em módulo, em centavos. Não a soma: a mesma falta pode aparecer em
    /// duas contas (banco e clientes).
    pub maior_nao_explicada: i64,
}

pub fn totais(papeis: &[Papel]) -> Totais {
    let n = |s: &str| papeis.iter().filter(|p| p.situacao == s).count();
    Totais {
        contas: papeis.len(),
        revisadas: n("revisado"),
        preparadas: n("preparado"),
        conciliadas: n("conciliado"),
        com_diferenca: n("com_diferenca"),
        sem_suporte: n("sem_suporte"),
        desatualizadas: n("desatualizado"),
        maior_nao_explicada: papeis.iter().filter_map(|p| p.nao_explicada).map(i64::abs).max().unwrap_or(0),
    }
}

/// Início do mês seguinte (AAAA-MM-DD), exclusivo.
fn fim_do_mes(competencia: &str) -> Option<String> {
    crate::util::parse_competencia(competencia)?;
    crate::util::somar_meses(competencia, 1).map(|m| format!("{m}-01"))
}

type LinhaGravada = (String, Option<i64>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<i64>, Option<i64>, Option<i64>, i64, i64);

/// Extrato de cada conta bancária (por nome) até o fim do mês.
#[derive(Debug, Default, Clone)]
struct Extrato {
    saldo: i64,
    movimentos: i64,
    sem_lancamento: (i64, i64),
    sem_movimento: (i64, i64),
    /// Pares conciliados que não caem no mesmo mês ou na mesma conta.
    pares: Vec<ItemAutomatico>,
}

type LinhaPar = (String, Option<String>, String, i64, Option<String>, i64, String);

fn data_br(d: &str) -> String {
    NaiveDate::parse_from_str(d, "%Y-%m-%d").map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_else(|_| d.to_string())
}

/// Itens de conciliação dos pares extrato × título: em trânsito (um lado
/// dentro do mês, o outro fora) ou lançados em outra conta. Devolve (conta, item).
#[allow(clippy::too_many_arguments)]
pub fn classificar_par(conta_m: &str, conta_l: Option<&str>, data_m: &str, valor_m: i64, data_l: Option<&str>, valor_l: i64, descricao: &str, fim: &str, desde_m: &str) -> Vec<(String, ItemAutomatico)> {
    let m_dentro = data_m < fim && data_m >= desde_m;
    let l_dentro = data_l.is_some_and(|d| d < fim);
    let item = |origem: &str, motivo: String, data: &str, centavos: i64| ItemAutomatico { origem: origem.into(), motivo, data: data.into(), descricao: descricao.into(), centavos };
    let mut v = Vec::new();
    if conta_l == Some(conta_m) {
        if m_dentro && !l_dentro {
            let quando = data_l.map(|d| format!("pago no livro só em {}", data_br(d))).unwrap_or_else(|| "ainda em aberto no livro".into());
            v.push((conta_m.to_string(), item("transito_extrato", format!("No extrato em {}; {quando}", data_br(data_m)), data_m, -valor_m)));
        } else if l_dentro && !m_dentro {
            let d = data_l.unwrap_or_default();
            v.push((conta_m.to_string(), item("transito_livro", format!("Pago no livro em {}; no extrato só em {}", data_br(d), data_br(data_m)), d, valor_l)));
        }
        return v;
    }
    if m_dentro {
        let onde = conta_l.map(|c| format!("lançado no livro em {c}")).unwrap_or_else(|| "lançado no livro sem conta bancária".into());
        v.push((conta_m.to_string(), item("outra_conta_extrato", format!("No extrato desta conta em {}; {onde}", data_br(data_m)), data_m, -valor_m)));
    }
    if l_dentro && let Some(c) = conta_l {
        let d = data_l.unwrap_or_default();
        v.push((c.to_string(), item("outra_conta_livro", format!("Lançado nesta conta em {}; o movimento está no extrato de {conta_m}", data_br(d)), d, valor_l)));
    }
    v
}

/// Nomes cadastrados de uma conta da contabilidade (o próprio e os apelidos).
fn nomes_da_conta(b: &crate::contabil::Bancos, nome: &str) -> Vec<String> {
    let mut v: Vec<String> = b.apelidos.iter().filter(|(_, f)| f.as_str() == nome).map(|(k, _)| k.clone()).collect();
    v.push(nome.to_string());
    v
}

async fn extratos(pool: &SqlitePool, cliente_id: i64, fim: &str, bancos: &crate::contabil::Bancos) -> Result<std::collections::HashMap<String, Extrato>, sqlx::Error> {
    // por conta cadastrada e dia: o saldo inicial vale a partir da sua data, que é por conta da contabilidade
    let dias: Vec<(String, String, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT cb.nome, m.data, COUNT(*),
                SUM(CASE m.tipo WHEN 'credito' THEN 1 ELSE -1 END * CAST(ROUND(m.valor * 100) AS INTEGER)),
                SUM(m.lancamento_id IS NULL),
                COALESCE(SUM(CASE WHEN m.lancamento_id IS NULL THEN (CASE m.tipo WHEN 'credito' THEN 1 ELSE -1 END) * CAST(ROUND(m.valor * 100) AS INTEGER) END), 0)
         FROM movimentos_bancarios m JOIN contas_bancarias cb ON cb.id = m.conta_bancaria_id
         WHERE m.cliente_id = ? AND m.origem = 'banco' AND m.data < ? GROUP BY cb.nome, m.data",
    )
    .bind(cliente_id)
    .bind(fim)
    .fetch_all(pool)
    .await?;
    let mut saida: std::collections::HashMap<String, Extrato> =
        bancos.contas.iter().map(|c| (c.nome.clone(), Extrato { saldo: c.saldo_inicial, ..Default::default() })).collect();
    for (nome, data, qtd, soma, n_sem, c_sem) in dias {
        let final_ = bancos.nome(&nome).to_string();
        let desde = bancos.contas.iter().find(|c| c.nome == final_).and_then(|c| c.data_saldo_inicial.clone()).unwrap_or_default();
        if data < desde {
            continue;
        }
        let e = saida.entry(final_).or_default();
        e.saldo += soma;
        e.movimentos += qtd;
        e.sem_lancamento.0 += n_sem;
        e.sem_lancamento.1 += c_sem;
    }
    let sem_mov: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT cb.nome, COUNT(*), COALESCE(SUM(CASE l.tipo WHEN 'receita' THEN 1 ELSE -1 END * CAST(ROUND(COALESCE(l.valor_pago, l.valor) * 100) AS INTEGER)), 0)
         FROM lancamentos l JOIN contas_bancarias cb ON cb.id = l.conta_bancaria_id
         WHERE l.cliente_id = ? AND l.status = 'quitado' AND COALESCE(l.data_pagamento, l.data_competencia) < ?
           AND NOT EXISTS (SELECT 1 FROM movimentos_bancarios m WHERE m.lancamento_id = l.id)
         GROUP BY cb.nome",
    )
    .bind(cliente_id)
    .bind(fim)
    .fetch_all(pool)
    .await?;
    for (nome, n, c) in sem_mov {
        let e = saida.entry(bancos.nome(&nome).to_string()).or_default();
        e.sem_movimento.0 += n;
        e.sem_movimento.1 += c;
    }
    // pares conciliados fora do mês ou da conta (a conta final dos apelidos sai no próprio SQL)
    let apelidos = serde_json::to_string(&bancos.apelidos).unwrap_or_else(|_| "{}".into());
    let pares: Vec<LinhaPar> = crate::util::de_json_em_lote(sqlx::query_scalar(
        "WITH ap AS (SELECT key AS nome, value AS final FROM json_each(?3)),
         pares AS (
           SELECT COALESCE((SELECT final FROM ap WHERE ap.nome = cm.nome), cm.nome) AS conta_m,
                  CASE WHEN cl.nome IS NULL THEN NULL ELSE COALESCE((SELECT final FROM ap WHERE ap.nome = cl.nome), cl.nome) END AS conta_l,
                  m.data AS data_m, (CASE m.tipo WHEN 'credito' THEN 1 ELSE -1 END) * CAST(ROUND(m.valor * 100) AS INTEGER) AS valor_m,
                  CASE WHEN l.status = 'quitado' THEN COALESCE(l.data_pagamento, l.data_competencia) END AS data_l,
                  (CASE l.tipo WHEN 'receita' THEN 1 ELSE -1 END) * CAST(ROUND(COALESCE(l.valor_pago, l.valor) * 100) AS INTEGER) AS valor_l,
                  COALESCE(NULLIF(l.descricao, ''), NULLIF(m.descricao, ''), 'Movimento') AS descricao
           FROM movimentos_bancarios m JOIN contas_bancarias cm ON cm.id = m.conta_bancaria_id
           JOIN lancamentos l ON l.id = m.lancamento_id LEFT JOIN contas_bancarias cl ON cl.id = l.conta_bancaria_id
           WHERE m.cliente_id = ?1 AND (m.data < ?2 OR (l.status = 'quitado' AND COALESCE(l.data_pagamento, l.data_competencia) < ?2)))
         SELECT json_group_array(json_array(conta_m, conta_l, data_m, valor_m, data_l, valor_l, descricao)) FROM pares
         WHERE conta_l IS NULL OR conta_l <> conta_m OR (data_m < ?2) <> (data_l IS NOT NULL AND data_l < ?2)",
    )
    .bind(cliente_id)
    .bind(fim)
    .bind(&apelidos)
    .fetch_one(pool)
    .await?)?;
    for (conta_m, conta_l, data_m, valor_m, data_l, valor_l, descricao) in pares {
        let desde = bancos.contas.iter().find(|c| c.nome == conta_m).and_then(|c| c.data_saldo_inicial.clone()).unwrap_or_default();
        for (conta, item) in classificar_par(&conta_m, conta_l.as_deref(), &data_m, valor_m, data_l.as_deref(), valor_l, &descricao, fim, &desde) {
            saida.entry(conta).or_default().pares.push(item);
        }
    }
    Ok(saida)
}

/// Papéis do mês a partir de uma base já carregada (o resumo da contabilidade).
pub async fn calcular(pool: &SqlitePool, cliente_id: i64, competencia: &str, base: &Base) -> Result<Vec<Papel>, ErroPapel> {
    let fim = fim_do_mes(competencia).ok_or_else(|| ErroPapel::Invalido("competência inválida; use AAAA-MM".into()))?;
    let balancete = base.contabilidade.balancete(competencia, competencia, &base.livro).map_err(ErroPapel::Invalido)?;
    let gravadas: Vec<LinhaGravada> = sqlx::query_as(
        "SELECT p.conta, p.suporte_centavos, p.fonte_suporte, p.nota, p.preparado_por, p.preparado_em, p.revisado_por, p.revisado_em,
                p.assinado_contabil, p.assinado_suporte, p.assinado_itens,
                (SELECT COUNT(*) FROM papeis_itens i WHERE i.papel_id = p.id), (SELECT COALESCE(SUM(centavos), 0) FROM papeis_itens i WHERE i.papel_id = p.id)
         FROM papeis_trabalho p WHERE p.cliente_id = ? AND p.competencia = ?",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    let tem_banco = balancete.linhas.iter().any(|l| l.codigo.starts_with("1.1.1.01.") && l.codigo != CAIXA_SEM_CONTA);
    let extratos = if tem_banco { extratos(pool, cliente_id, &fim, &crate::contabil::bancos(pool, cliente_id).await?).await? } else { Default::default() };

    // contas patrimoniais analíticas com saldo ou movimento, mais as que já têm papel gravado
    let mut contas: Vec<(String, String, String, i64)> = balancete
        .linhas
        .iter()
        .filter(|l| !l.sintetica && matches!(l.classe.as_str(), "ativo" | "passivo" | "pl"))
        .map(|l| (l.codigo.clone(), l.nome.clone(), l.classe.clone(), (l.saldo_final * 100.0).round() as i64))
        .collect();
    for g in &gravadas {
        if !contas.iter().any(|c| c.0 == g.0) {
            let conta = base.contabilidade.conta(&g.0);
            contas.push((g.0.clone(), conta.map(|c| c.nome.clone()).unwrap_or_else(|| g.0.clone()), conta.map(|c| c.classe.clone()).unwrap_or_else(|| "ativo".into()), 0));
        }
    }

    let mut papeis = Vec::with_capacity(contas.len());
    for (conta, nome, classe, saldo) in contas {
        let g = gravadas.iter().find(|g| g.0 == conta);
        let (mut tipo, mut suporte, mut auto, mut qtd_auto) = ("informado", None, 0, 0);
        if conta == CLIENTES {
            (tipo, suporte) = ("titulos_receber", Some(titulos_em_aberto(&base.livro, "receita", &fim)));
        } else if conta == FORNECEDORES {
            (tipo, suporte) = ("titulos_pagar", Some(titulos_em_aberto(&base.livro, "despesa", &fim)));
        } else if conta.starts_with("1.1.1.01.") && conta != CAIXA_SEM_CONTA
            && let Some(e) = extratos.get(&nome).filter(|e| e.movimentos > 0)
        {
            tipo = "extrato";
            suporte = Some(e.saldo);
            // no extrato e não no livro: o livro tem a menos; no livro e não no extrato: a mais
            auto = -e.sem_lancamento.1 + e.sem_movimento.1 + e.pares.iter().map(|i| i.centavos).sum::<i64>();
            qtd_auto = e.sem_lancamento.0 + e.sem_movimento.0 + e.pares.len() as i64;
        }
        let mut fonte = None;
        if tipo == "informado" {
            suporte = g.and_then(|g| g.1);
            fonte = g.and_then(|g| g.2.clone());
        }
        let (qtd_man, man) = g.map(|g| (g.11, g.12)).unwrap_or((0, 0));
        let itens = auto + man;
        let a = g
            .map(|g| Assinatura { preparado: g.4.is_some(), revisado: g.6.is_some(), contabil: g.8, suporte: g.9, itens: g.10 })
            .unwrap_or_default();
        papeis.push(Papel {
            situacao: situacao(saldo, suporte, itens, &a),
            nao_explicada: nao_explicada(saldo, suporte, itens),
            conta,
            nome,
            classe,
            saldo_contabil: saldo,
            tipo_suporte: tipo,
            suporte,
            fonte_suporte: fonte,
            itens_automaticos: auto,
            qtd_itens_automaticos: qtd_auto,
            itens_manuais: man,
            qtd_itens_manuais: qtd_man,
            preparado_por: g.and_then(|g| g.4.clone()),
            preparado_em: g.and_then(|g| g.5.clone()),
            revisado_por: g.and_then(|g| g.6.clone()),
            revisado_em: g.and_then(|g| g.7.clone()),
            revisado_pelo_mesmo: g.is_some_and(|g| g.6.is_some() && g.6 == g.4),
            nota: g.and_then(|g| g.3.clone()),
        });
    }
    Ok(papeis)
}

/// Papéis do mês do cliente; `None` se o cliente não existe.
pub async fn listar(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<Vec<Papel>>, ErroPapel> {
    let Some(base) = crate::contabil::resumo(pool, cliente_id).await? else { return Ok(None) };
    Ok(Some(calcular(pool, cliente_id, competencia, &base).await?))
}

// ---------- detalhe de um papel ----------

#[derive(Debug, Clone, Serialize)]
pub struct ItemManual {
    pub id: i64,
    pub descricao: String,
    pub centavos: i64,
    pub criado_por: String,
    pub criado_em: String,
}

/// Item de conciliação que a base encontrou sozinha (contas bancárias).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ItemAutomatico {
    /// extrato (movimento sem lançamento) | livro (pagamento sem movimento) |
    /// transito_extrato | transito_livro (conciliados em meses diferentes) |
    /// outra_conta_extrato | outra_conta_livro (conciliados com outra conta)
    pub origem: String,
    pub motivo: String,
    pub data: String,
    pub descricao: String,
    /// No sinal da conciliação: + o livro tem a mais que o extrato.
    pub centavos: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Faixa {
    pub chave: String,
    pub rotulo: String,
    pub qtd: i64,
    pub centavos: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Detalhe {
    pub competencia: String,
    pub papel: Papel,
    pub itens: Vec<ItemManual>,
    /// Até 50 de cada origem, os maiores primeiro.
    pub automaticos: Vec<ItemAutomatico>,
    pub aging: Vec<Faixa>,
    /// As 10 contrapartes com mais em aberto.
    pub contrapartes: Vec<Faixa>,
    /// Contas bancárias cadastradas que formam esta conta (ERP e extrato, por exemplo).
    pub contas_do_extrato: Vec<String>,
    /// Escritório de uma pessoa só: quem prepara pode revisar.
    pub equipe_unica: bool,
}

async fn equipe_ativa(pool: &SqlitePool, cliente_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM usuarios u JOIN clientes c ON c.escritorio_id = u.escritorio_id
         WHERE c.id = ? AND u.papel IN ('socio', 'analista') AND u.ativo = 1",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await
}

pub async fn detalhe(pool: &SqlitePool, cliente_id: i64, competencia: &str, conta: &str) -> Result<Detalhe, ErroPapel> {
    let papeis = listar(pool, cliente_id, competencia).await?.ok_or(ErroPapel::NaoEncontrado)?;
    let papel = papeis.into_iter().find(|p| p.conta == conta).ok_or(ErroPapel::NaoEncontrado)?;
    let fim = fim_do_mes(competencia).ok_or_else(|| ErroPapel::Invalido("competência inválida".into()))?;
    let itens: Vec<(i64, String, i64, String, String)> = sqlx::query_as(
        "SELECT i.id, i.descricao, i.centavos, i.criado_por, i.criado_em FROM papeis_itens i JOIN papeis_trabalho p ON p.id = i.papel_id
         WHERE p.cliente_id = ? AND p.competencia = ? AND p.conta = ? ORDER BY i.id",
    )
    .bind(cliente_id)
    .bind(competencia)
    .bind(conta)
    .fetch_all(pool)
    .await?;
    let itens = itens.into_iter().map(|(id, descricao, centavos, criado_por, criado_em)| ItemManual { id, descricao, centavos, criado_por, criado_em }).collect();

    let mut automaticos = Vec::new();
    let mut contas_do_extrato = Vec::new();
    if papel.tipo_suporte == "extrato" {
        let bancos = crate::contabil::bancos(pool, cliente_id).await?;
        let desde = bancos.contas.iter().find(|c| c.nome == papel.nome).and_then(|c| c.data_saldo_inicial.clone()).unwrap_or_default();
        contas_do_extrato = nomes_da_conta(&bancos, &papel.nome);
        let nomes = serde_json::to_string(&contas_do_extrato).unwrap_or_default();
        let json: Option<String> = sqlx::query_scalar(
            "SELECT json_group_array(json_object('origem', origem, 'motivo', motivo, 'data', data, 'descricao', descricao, 'centavos', centavos)) FROM (
               SELECT * FROM (
                 SELECT 'extrato' AS origem, 'No extrato, sem lançamento no livro' AS motivo, m.data, COALESCE(m.descricao, 'Movimento do extrato') AS descricao,
                        -(CASE m.tipo WHEN 'credito' THEN 1 ELSE -1 END) * CAST(ROUND(m.valor * 100) AS INTEGER) AS centavos
                 FROM movimentos_bancarios m JOIN contas_bancarias cb ON cb.id = m.conta_bancaria_id
                 WHERE m.cliente_id = ?1 AND cb.nome IN (SELECT value FROM json_each(?2)) AND m.origem = 'banco' AND m.lancamento_id IS NULL AND m.data < ?3 AND m.data >= ?4
                 ORDER BY ABS(centavos) DESC LIMIT 50)
               UNION ALL
               SELECT * FROM (
                 SELECT 'livro', 'Pago no livro, sem movimento no extrato', COALESCE(l.data_pagamento, l.data_competencia),
                        COALESCE(NULLIF(l.descricao, ''), 'Título') || COALESCE(' · ' || cp.nome, ''),
                        (CASE l.tipo WHEN 'receita' THEN 1 ELSE -1 END) * CAST(ROUND(COALESCE(l.valor_pago, l.valor) * 100) AS INTEGER) AS centavos
                 FROM lancamentos l JOIN contas_bancarias cb ON cb.id = l.conta_bancaria_id LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id
                 WHERE l.cliente_id = ?1 AND cb.nome IN (SELECT value FROM json_each(?2)) AND l.status = 'quitado' AND COALESCE(l.data_pagamento, l.data_competencia) < ?3
                   AND NOT EXISTS (SELECT 1 FROM movimentos_bancarios m WHERE m.lancamento_id = l.id)
                 ORDER BY ABS(centavos) DESC LIMIT 50))",
        )
        .bind(cliente_id)
        .bind(&nomes)
        .bind(&fim)
        .bind(&desde)
        .fetch_one(pool)
        .await?;
        let mut pares = extratos(pool, cliente_id, &fim, &bancos).await?.remove(&papel.nome).map(|e| e.pares).unwrap_or_default();
        pares.sort_by_key(|i| std::cmp::Reverse(i.centavos.abs()));
        automaticos = pares;
        automaticos.extend(crate::util::de_json_em_lote::<ItemAutomatico>(json)?);
    }

    let (mut aging, mut contrapartes) = (Vec::new(), Vec::new());
    if let Some(tipo) = match papel.tipo_suporte {
        "titulos_receber" => Some("receita"),
        "titulos_pagar" => Some("despesa"),
        _ => None,
    } {
        let ultimo = NaiveDate::parse_from_str(&fim, "%Y-%m-%d").map(|d| (d - Duration::days(1)).to_string()).unwrap_or_default();
        let por_dias: Vec<(i64, i64, i64)> = sqlx::query_as(
            "WITH l AS (
               SELECT valor, data_vencimento, data_competencia FROM lancamentos
               WHERE cliente_id = ?1 AND tipo = ?2 AND status = 'aberto' AND data_competencia < ?3
               UNION ALL
               SELECT valor, data_vencimento, data_competencia FROM lancamentos
               WHERE cliente_id = ?1 AND data_pagamento >= ?3 AND tipo = ?2 AND status = 'quitado' AND data_competencia < ?3)
             SELECT CAST(julianday(?4) - julianday(COALESCE(l.data_vencimento, l.data_competencia)) AS INTEGER) AS dias, COUNT(*),
                    SUM(CAST(ROUND(l.valor * 100) AS INTEGER))
             FROM l GROUP BY dias",
        )
        .bind(cliente_id)
        .bind(tipo)
        .bind(&fim)
        .bind(&ultimo)
        .fetch_all(pool)
        .await?;
        aging = FAIXAS.iter().map(|(k, r)| Faixa { chave: k.to_string(), rotulo: r.to_string(), qtd: 0, centavos: 0 }).collect();
        for (dias, qtd, c) in por_dias {
            let k = faixa_aging(dias);
            if let Some(f) = aging.iter_mut().find(|f| f.chave == k) {
                f.qtd += qtd;
                f.centavos += c;
            }
        }
        let cps: Vec<(Option<String>, i64, i64)> = sqlx::query_as(
            "WITH l AS (
               SELECT valor, contraparte_id FROM lancamentos
               WHERE cliente_id = ?1 AND tipo = ?2 AND status = 'aberto' AND data_competencia < ?3
               UNION ALL
               SELECT valor, contraparte_id FROM lancamentos
               WHERE cliente_id = ?1 AND data_pagamento >= ?3 AND tipo = ?2 AND status = 'quitado' AND data_competencia < ?3)
             SELECT cp.nome, COUNT(*), SUM(CAST(ROUND(l.valor * 100) AS INTEGER)) AS c
             FROM l LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id
             GROUP BY l.contraparte_id ORDER BY c DESC LIMIT 10",
        )
        .bind(cliente_id)
        .bind(tipo)
        .bind(&fim)
        .fetch_all(pool)
        .await?;
        contrapartes = cps
            .into_iter()
            .map(|(nome, qtd, centavos)| Faixa { chave: nome.clone().unwrap_or_default(), rotulo: nome.unwrap_or_else(|| "Sem contraparte".into()), qtd, centavos })
            .collect();
    }
    Ok(Detalhe { competencia: competencia.to_string(), papel, itens, automaticos, aging, contrapartes, contas_do_extrato, equipe_unica: equipe_ativa(pool, cliente_id).await? <= 1 })
}

// ---------- o que a equipe grava ----------

async fn papel_do_mes(pool: &SqlitePool, cliente_id: i64, competencia: &str, conta: &str) -> Result<Papel, ErroPapel> {
    let papeis = listar(pool, cliente_id, competencia).await?.ok_or(ErroPapel::NaoEncontrado)?;
    papeis.into_iter().find(|p| p.conta == conta).ok_or(ErroPapel::NaoEncontrado)
}

async fn linha(pool: &SqlitePool, cliente_id: i64, competencia: &str, conta: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO papeis_trabalho (cliente_id, competencia, conta) VALUES (?, ?, ?)
         ON CONFLICT (cliente_id, competencia, conta) DO UPDATE SET conta = excluded.conta RETURNING id",
    )
    .bind(cliente_id)
    .bind(competencia)
    .bind(conta)
    .fetch_one(pool)
    .await
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Edicao {
    /// Saldo do documento, em centavos; `Some(None)` apaga. Só em contas sem documento automático.
    #[serde(default, deserialize_with = "talvez_nulo")]
    pub suporte_centavos: Option<Option<i64>>,
    pub fonte_suporte: Option<String>,
    pub nota: Option<String>,
}

fn talvez_nulo<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<i64>>, D::Error> {
    Ok(Some(Option::<i64>::deserialize(d)?))
}

fn texto(t: &Option<String>, max: usize, campo: &str) -> Result<Option<Option<String>>, ErroPapel> {
    match t {
        None => Ok(None),
        Some(s) if s.chars().count() > max => Err(ErroPapel::Invalido(format!("{campo} de até {max} caracteres"))),
        Some(s) => Ok(Some(Some(s.trim().to_string()).filter(|s| !s.is_empty()))),
    }
}

pub async fn editar(pool: &SqlitePool, cliente_id: i64, competencia: &str, conta: &str, e: &Edicao) -> Result<(), ErroPapel> {
    let papel = papel_do_mes(pool, cliente_id, competencia, conta).await?;
    if e.suporte_centavos.is_some() && papel.tipo_suporte != "informado" {
        return Err(ErroPapel::Invalido("o documento desta conta vem da base (extrato ou títulos em aberto); explique a diferença com itens de conciliação".into()));
    }
    if let Some(Some(c)) = e.suporte_centavos
        && c.abs() > 1_000_000_000_000_000
    {
        return Err(ErroPapel::Invalido("valor fora do limite".into()));
    }
    let fonte = texto(&e.fonte_suporte, 200, "a fonte do documento")?;
    let nota = texto(&e.nota, 1000, "a nota")?;
    let id = linha(pool, cliente_id, competencia, conta).await?;
    sqlx::query(
        "UPDATE papeis_trabalho SET
           suporte_centavos = CASE WHEN ?1 THEN ?2 ELSE suporte_centavos END,
           fonte_suporte = CASE WHEN ?3 THEN ?4 ELSE fonte_suporte END,
           nota = CASE WHEN ?5 THEN ?6 ELSE nota END
         WHERE id = ?7",
    )
    .bind(e.suporte_centavos.is_some())
    .bind(e.suporte_centavos.flatten())
    .bind(fonte.is_some())
    .bind(fonte.flatten())
    .bind(nota.is_some())
    .bind(nota.flatten())
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn adicionar_item(pool: &SqlitePool, cliente_id: i64, competencia: &str, conta: &str, descricao: &str, centavos: i64, usuario: &str, agora: NaiveDateTime) -> Result<i64, ErroPapel> {
    papel_do_mes(pool, cliente_id, competencia, conta).await?;
    let descricao = descricao.trim();
    if descricao.is_empty() || descricao.chars().count() > 200 {
        return Err(ErroPapel::Invalido("descreva o item em até 200 caracteres".into()));
    }
    if centavos == 0 || centavos.abs() > 1_000_000_000_000_000 {
        return Err(ErroPapel::Invalido("o item precisa de um valor diferente de zero".into()));
    }
    let id = linha(pool, cliente_id, competencia, conta).await?;
    Ok(sqlx::query_scalar("INSERT INTO papeis_itens (papel_id, descricao, centavos, criado_por, criado_em) VALUES (?, ?, ?, ?, ?) RETURNING id")
        .bind(id)
        .bind(descricao)
        .bind(centavos)
        .bind(usuario)
        .bind(agora.format("%Y-%m-%d %H:%M:%S").to_string())
        .fetch_one(pool)
        .await?)
}

pub async fn remover_item(pool: &SqlitePool, cliente_id: i64, competencia: &str, conta: &str, item: i64) -> Result<(), ErroPapel> {
    let r = sqlx::query(
        "DELETE FROM papeis_itens WHERE id = ? AND papel_id = (SELECT id FROM papeis_trabalho WHERE cliente_id = ? AND competencia = ? AND conta = ?)",
    )
    .bind(item)
    .bind(cliente_id)
    .bind(competencia)
    .bind(conta)
    .execute(pool)
    .await?;
    if r.rows_affected() == 0 {
        return Err(ErroPapel::NaoEncontrado);
    }
    Ok(())
}

/// Preparar, revisar ou reabrir um papel.
pub async fn assinar(pool: &SqlitePool, cliente_id: i64, competencia: &str, conta: &str, acao: &str, usuario: &str, agora: NaiveDateTime) -> Result<(), ErroPapel> {
    let p = papel_do_mes(pool, cliente_id, competencia, conta).await?;
    let quando = agora.format("%Y-%m-%d %H:%M:%S").to_string();
    let id = linha(pool, cliente_id, competencia, conta).await?;
    match acao {
        "preparar" => {
            let Some(ne) = p.nao_explicada else {
                return Err(ErroPapel::Invalido("informe o saldo do documento antes de preparar".into()));
            };
            if ne != 0 && p.nota.is_none() {
                return Err(ErroPapel::Invalido(format!(
                    "falta explicar {}: lance itens de conciliação ou escreva na nota por que aceitar a diferença",
                    motor::util::formatar_reais(ne as f64 / 100.0)
                )));
            }
            sqlx::query(
                "UPDATE papeis_trabalho SET preparado_por = ?, preparado_em = ?, revisado_por = NULL, revisado_em = NULL,
                   assinado_contabil = ?, assinado_suporte = ?, assinado_itens = ? WHERE id = ?",
            )
            .bind(usuario)
            .bind(&quando)
            .bind(p.saldo_contabil)
            .bind(p.suporte)
            .bind(p.itens_automaticos + p.itens_manuais)
            .bind(id)
            .execute(pool)
            .await?;
        }
        "revisar" => {
            if p.situacao != "preparado" {
                return Err(ErroPapel::Invalido(match p.situacao {
                    "revisado" => "o papel já está revisado".into(),
                    "desatualizado" => "os números mudaram depois da preparação: prepare de novo antes de revisar".into(),
                    _ => "o papel precisa ser preparado antes da revisão".into(),
                }));
            }
            if p.preparado_por.as_deref() == Some(usuario) && equipe_ativa(pool, cliente_id).await? > 1 {
                return Err(ErroPapel::Invalido("a revisão é de outra pessoa da equipe, não de quem preparou".into()));
            }
            sqlx::query("UPDATE papeis_trabalho SET revisado_por = ?, revisado_em = ? WHERE id = ?").bind(usuario).bind(&quando).bind(id).execute(pool).await?;
        }
        "reabrir" => {
            sqlx::query(
                "UPDATE papeis_trabalho SET preparado_por = NULL, preparado_em = NULL, revisado_por = NULL, revisado_em = NULL,
                   assinado_contabil = NULL, assinado_suporte = NULL, assinado_itens = NULL WHERE id = ?",
            )
            .bind(id)
            .execute(pool)
            .await?;
        }
        _ => return Err(ErroPapel::Invalido("ação deve ser preparar, revisar ou reabrir".into())),
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn situacao_e_diferenca() {
        assert_eq!(nao_explicada(1000, Some(900), 100), Some(0));
        assert_eq!(nao_explicada(1000, None, 0), None);
        let nada = Assinatura::default();
        assert_eq!(situacao(1000, None, 0, &nada), "sem_suporte");
        assert_eq!(situacao(1000, Some(1000), 0, &nada), "conciliado");
        assert_eq!(situacao(1000, Some(900), 0, &nada), "com_diferenca");
        let prep = Assinatura { preparado: true, revisado: false, contabil: Some(1000), suporte: Some(900), itens: Some(100) };
        assert_eq!(situacao(1000, Some(900), 100, &prep), "preparado");
        assert_eq!(situacao(1000, Some(900), 100, &Assinatura { revisado: true, ..prep.clone() }), "revisado");
        assert_eq!(situacao(1001, Some(900), 100, &prep), "desatualizado", "o saldo mudou");
        assert_eq!(situacao(1000, Some(900), 0, &prep), "desatualizado", "um item saiu");
    }

    #[test]
    fn pares_em_transito_e_em_outra_conta() {
        let fim = "2026-12-01";
        // no extrato em novembro, pago no livro em dezembro: o livro tem a menos
        let v = classificar_par("Itaú", Some("Itaú"), "2026-11-30", 1000, Some("2026-12-02"), 1000, "Venda", fim, "");
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].0.as_str(), v[0].1.origem.as_str(), v[0].1.centavos), ("Itaú", "transito_extrato", -1000));
        // pago no livro em novembro, no extrato em dezembro: o livro tem a mais
        let v = classificar_par("Itaú", Some("Itaú"), "2026-12-01", -500, Some("2026-11-29"), -500, "Aluguel", fim, "");
        assert_eq!((v[0].1.origem.as_str(), v[0].1.centavos), ("transito_livro", -500));
        // mesmo mês e mesma conta: nada a conciliar
        assert!(classificar_par("Itaú", Some("Itaú"), "2026-11-10", 1, Some("2026-11-10"), 1, "x", fim, "").is_empty());
        // título sem conta bancária: só o lado do extrato
        let v = classificar_par("Itaú", None, "2026-11-10", -64000, Some("2026-11-10"), -64000, "Tarifa", fim, "");
        assert_eq!((v.len(), v[0].1.origem.as_str(), v[0].1.centavos), (1, "outra_conta_extrato", 64000));
        // título em outra conta: item nas duas
        let v = classificar_par("Itaú", Some("Bradesco"), "2026-11-10", 300, Some("2026-11-10"), 300, "x", fim, "");
        assert_eq!(v.iter().map(|(c, i)| (c.as_str(), i.centavos)).collect::<Vec<_>>(), vec![("Itaú", -300), ("Bradesco", 300)]);
        // movimento antes do saldo inicial não entra no extrato
        assert!(classificar_par("Itaú", None, "2025-12-31", 1, None, 1, "x", fim, "2026-01-01").is_empty());
    }

    #[test]
    fn faixas_de_atraso() {
        assert_eq!(faixa_aging(-10), "a_vencer");
        assert_eq!(faixa_aging(0), "a_vencer");
        assert_eq!(faixa_aging(1), "1_30");
        assert_eq!(faixa_aging(30), "1_30");
        assert_eq!(faixa_aging(31), "31_60");
        assert_eq!(faixa_aging(90), "61_90");
        assert_eq!(faixa_aging(91), "mais_90");
    }

    async fn base() -> (SqlitePool, tempfile::TempDir, i64) {
        let (pool, d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Escritório Teste') RETURNING id").fetch_one(&pool).await.unwrap();
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        sqlx::query("UPDATE clientes SET escritorio_id = ?").bind(esc).execute(&pool).await.unwrap();
        for (nome, email) in [("Sofia", "sofia@exemplo.com"), ("Marcos", "marcos@exemplo.com")] {
            sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, ?, ?, 'x', 'analista')").bind(esc).bind(nome).bind(email).execute(&pool).await.unwrap();
        }
        (pool, d, c)
    }

    fn agora() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 3).unwrap().and_hms_opt(10, 0, 0).unwrap()
    }

    #[tokio::test]
    async fn papeis_do_mes_conciliam_com_a_base() {
        let (pool, _d, c) = base().await;
        let comp = "2026-11";
        let papeis = listar(&pool, c, comp).await.unwrap().unwrap();
        assert!(!papeis.is_empty());
        // Clientes e Fornecedores: documento = títulos em aberto, que fecham com o balancete
        for conta in [CLIENTES, FORNECEDORES] {
            if let Some(p) = papeis.iter().find(|p| p.conta == conta) {
                assert_eq!(p.nao_explicada, Some(0), "{p:?}");
                assert_eq!(p.situacao, "conciliado");
            }
        }
        // banco com extrato: saldo do extrato + itens automáticos explicam o saldo contábil
        let banco = papeis.iter().find(|p| p.tipo_suporte == "extrato").expect("a demo tem extrato");
        assert!(banco.suporte.is_some());
        let det = detalhe(&pool, c, comp, &banco.conta).await.unwrap();
        // na demo o extrato fecha com o livro: o que sobra são itens em trânsito e o título sem conta
        assert_eq!(banco.nao_explicada, Some(0), "{banco:?}");
        if banco.qtd_itens_automaticos <= 50 {
            assert_eq!(det.automaticos.len() as i64, banco.qtd_itens_automaticos);
            assert_eq!(det.automaticos.iter().map(|i| i.centavos).sum::<i64>(), banco.itens_automaticos);
        }
        // aging de Clientes soma o saldo do documento
        if let Some(cli) = papeis.iter().find(|p| p.conta == CLIENTES) {
            let d = detalhe(&pool, c, comp, CLIENTES).await.unwrap();
            assert_eq!(d.aging.iter().map(|f| f.centavos).sum::<i64>(), cli.suporte.unwrap());
            assert!(!d.contrapartes.is_empty());
        }
        // conta sem documento automático: informar, explicar e assinar
        let outra = papeis.iter().find(|p| p.tipo_suporte == "informado").cloned();
        if let Some(p) = outra {
            assert!(matches!(assinar(&pool, c, comp, &p.conta, "preparar", "Sofia", agora()).await, Err(ErroPapel::Invalido(_))), "sem documento não prepara");
            editar(&pool, c, comp, &p.conta, &Edicao { suporte_centavos: Some(Some(p.saldo_contabil - 1234)), fonte_suporte: Some("relatório do cliente".into()), nota: None }).await.unwrap();
            assert!(matches!(assinar(&pool, c, comp, &p.conta, "preparar", "Sofia", agora()).await, Err(ErroPapel::Invalido(_))), "diferença sem explicação");
            let item = adicionar_item(&pool, c, comp, &p.conta, "Lançamento de 30/11 que o relatório ainda não tem", 1234, "Sofia", agora()).await.unwrap();
            let pp = papel_do_mes(&pool, c, comp, &p.conta).await.unwrap();
            assert_eq!((pp.nao_explicada, pp.situacao), (Some(0), "conciliado"));
            assign_e_revisar(&pool, c, comp, &p.conta).await;
            // tirar o item depois da revisão: desatualiza
            remover_item(&pool, c, comp, &p.conta, item).await.unwrap();
            assert_eq!(papel_do_mes(&pool, c, comp, &p.conta).await.unwrap().situacao, "desatualizado");
        }
        // documento automático não se edita à mão
        assert!(editar(&pool, c, comp, &banco.conta, &Edicao { suporte_centavos: Some(Some(1)), ..Default::default() }).await.is_err());
        assert!(matches!(detalhe(&pool, c, comp, "9.9.9").await, Err(ErroPapel::NaoEncontrado)));
    }

    async fn assign_e_revisar(pool: &SqlitePool, c: i64, comp: &str, conta: &str) {
        assert!(assinar(pool, c, comp, conta, "revisar", "Marcos", agora()).await.is_err(), "revisar antes de preparar");
        assinar(pool, c, comp, conta, "preparar", "Sofia", agora()).await.unwrap();
        assert_eq!(papel_do_mes(pool, c, comp, conta).await.unwrap().situacao, "preparado");
        assert!(assinar(pool, c, comp, conta, "revisar", "Sofia", agora()).await.is_err(), "quem prepara não revisa");
        assinar(pool, c, comp, conta, "revisar", "Marcos", agora()).await.unwrap();
        let p = papel_do_mes(pool, c, comp, conta).await.unwrap();
        assert_eq!((p.situacao, p.revisado_por.as_deref()), ("revisado", Some("Marcos")));
    }

    #[tokio::test]
    async fn banco_preparado_e_revisado_e_totais() {
        let (pool, _d, c) = base().await;
        let comp = "2026-11";
        let papeis = listar(&pool, c, comp).await.unwrap().unwrap();
        let banco = papeis.iter().find(|p| p.tipo_suporte == "extrato").unwrap().clone();
        if banco.nao_explicada != Some(0) {
            editar(&pool, c, comp, &banco.conta, &Edicao { nota: Some("diferença de data entre extrato e livro".into()), ..Default::default() }).await.unwrap();
        }
        assign_e_revisar(&pool, c, comp, &banco.conta).await;
        let t = totais(&listar(&pool, c, comp).await.unwrap().unwrap());
        assert_eq!(t.revisadas, 1);
        assert_eq!(t.contas, papeis.len());
        // reabrir apaga as assinaturas
        assinar(&pool, c, comp, &banco.conta, "reabrir", "Sofia", agora()).await.unwrap();
        assert!(papel_do_mes(&pool, c, comp, &banco.conta).await.unwrap().preparado_por.is_none());
        assert!(!papel_do_mes(&pool, c, comp, &banco.conta).await.unwrap().revisado_pelo_mesmo);

        // escritório de uma pessoa só: quem preparou conclui a revisão, registrada como do mesmo usuário
        sqlx::query("UPDATE usuarios SET ativo = 0 WHERE id <> (SELECT MIN(id) FROM usuarios WHERE papel IN ('socio', 'analista') AND ativo = 1)").execute(&pool).await.unwrap();
        assert!(detalhe(&pool, c, comp, &banco.conta).await.unwrap().equipe_unica);
        assinar(&pool, c, comp, &banco.conta, "preparar", "Sofia", agora()).await.unwrap();
        assinar(&pool, c, comp, &banco.conta, "revisar", "Sofia", agora()).await.unwrap();
        let p = papel_do_mes(&pool, c, comp, &banco.conta).await.unwrap();
        assert_eq!((p.situacao, p.revisado_por.as_deref(), p.revisado_pelo_mesmo), ("revisado", Some("Sofia"), true));
    }
}
