//! Fila de fechamentos do escritório: gerar os rascunhos de todos os
//! clientes de uma vez (manual ou no dia configurado), editar o texto antes
//! de revisar (com histórico) e a fila de revisão do mês.
//!
//! Os números continuam saindo do motor: a geração em lote só chama
//! [`super::fechamento::gerar`] para cada cliente. A edição muda apenas o
//! texto; os números citados no texto editado passam pela mesma conferência
//! contra as métricas do motor, e o que não bate fica marcado para o revisor.

use std::sync::Arc;

use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Row, SqlitePool};

use super::fechamento::{self, Explicacao, Fechamento};
use crate::api::{Estado, ErroApi};

/// Quantos fechamentos geram ao mesmo tempo num lote.
const PARALELO: usize = 3;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Lote {
    pub id: i64,
    pub competencia: String,
    pub origem: String,
    pub iniciado_por: Option<String>,
    pub iniciado_em: String,
    pub concluido_em: Option<String>,
    pub total: i64,
    pub gerados: i64,
    pub pulados: i64,
    pub falhas: i64,
    #[sqlx(json(nullable))]
    pub detalhes: Option<serde_json::Value>,
}

const SELECT_LOTE: &str =
    "SELECT id, competencia, origem, iniciado_por, iniciado_em, concluido_em, total, gerados, pulados, falhas, detalhes FROM lotes_fechamento";

pub async fn obter_lote(pool: &SqlitePool, escritorio: i64, id: i64) -> Result<Option<Lote>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT_LOTE} WHERE id = ? AND escritorio_id = ?"))).bind(id).bind(escritorio).fetch_optional(pool).await
}

pub async fn listar_lotes(pool: &SqlitePool, escritorio: i64) -> Result<Vec<Lote>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT_LOTE} WHERE escritorio_id = ? ORDER BY id DESC LIMIT 20"))).bind(escritorio).fetch_all(pool).await
}

/// Cria o lote (registro) e devolve o id. `None` se já existe um lote
/// automático para a competência (ou um lote em andamento para ela).
pub async fn criar_lote(pool: &SqlitePool, escritorio: i64, competencia: &str, origem: &str, quem: Option<&str>) -> Result<Option<i64>, ErroApi> {
    if dados::util::parse_competencia(competencia).is_none() {
        return Err(ErroApi::requisicao("competência inválida; use AAAA-MM"));
    }
    let andamento: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lotes_fechamento WHERE escritorio_id = ? AND competencia = ? AND concluido_em IS NULL")
        .bind(escritorio)
        .bind(competencia)
        .fetch_one(pool)
        .await?;
    if andamento > 0 {
        return Ok(None);
    }
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM clientes WHERE escritorio_id = ?").bind(escritorio).fetch_one(pool).await?;
    let r = sqlx::query_scalar(
        "INSERT INTO lotes_fechamento (escritorio_id, competencia, origem, iniciado_por, total) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(escritorio)
    .bind(competencia)
    .bind(origem)
    .bind(quem)
    .bind(total)
    .fetch_optional(pool)
    .await?;
    Ok(r)
}

/// Executa o lote: gera o rascunho de cada cliente do escritório (pula os já
/// revisados e os meses sem lançamento) e registra o resultado de cada um.
pub async fn executar_lote(estado: Arc<Estado>, escritorio: i64, lote: i64, competencia: String) -> Result<(), sqlx::Error> {
    let clientes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE escritorio_id = ? ORDER BY nome")
        .bind(escritorio)
        .fetch_all(&estado.pool)
        .await?;
    let resultados: Vec<serde_json::Value> = futures::stream::iter(clientes)
        .map(|(id, nome)| {
            let estado = estado.clone();
            let competencia = competencia.clone();
            async move {
                let status: Option<String> = sqlx::query_scalar("SELECT status FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
                    .bind(id)
                    .bind(&competencia)
                    .fetch_optional(&estado.pool)
                    .await
                    .ok()
                    .flatten();
                if status.as_deref() == Some("revisado") {
                    return json!({"cliente_id": id, "nome": nome, "resultado": "pulado", "erro": null});
                }
                match fechamento::gerar(&estado.pool, estado.ia.as_ref(), id, &competencia, false).await {
                    Ok(f) => json!({"cliente_id": id, "nome": nome, "resultado": "gerado", "gerado_por": f.gerado_por, "erro": null}),
                    // falta receber os dados: não é falha da geração (e não vira alerta por e-mail)
                    Err(e @ fechamento::Recusa::SemLancamento(_)) => json!({"cliente_id": id, "nome": nome, "resultado": "sem_lancamento", "erro": e.mensagem()}),
                    Err(e) => json!({"cliente_id": id, "nome": nome, "resultado": "falhou", "erro": e.mensagem()}),
                }
            }
        })
        .buffer_unordered(PARALELO)
        .collect()
        .await;
    // empresa excluída enquanto o lote rodava: o resultado dela não volta para o banco
    let restam: Vec<i64> = sqlx::query_scalar("SELECT id FROM clientes WHERE escritorio_id = ?").bind(escritorio).fetch_all(&estado.pool).await?;
    let resultados: Vec<serde_json::Value> = resultados.into_iter().filter(|r| r["cliente_id"].as_i64().is_some_and(|c| restam.contains(&c))).collect();
    let conta = |r: &str| resultados.iter().filter(|v| v["resultado"] == r).count() as i64;
    sqlx::query("UPDATE lotes_fechamento SET concluido_em = datetime('now'), total = ?, gerados = ?, pulados = ?, falhas = ?, detalhes = ? WHERE id = ?")
        .bind(resultados.len() as i64)
        .bind(conta("gerado"))
        .bind(conta("pulado") + conta("sem_lancamento"))
        .bind(conta("falhou"))
        .bind(serde_json::Value::Array(resultados.clone()).to_string())
        .bind(lote)
        .execute(&estado.pool)
        .await?;
    let falhas = conta("falhou");
    if falhas > 0 {
        let nomes: Vec<String> = resultados.iter().filter(|v| v["resultado"] == "falhou").filter_map(|v| v["nome"].as_str().map(String::from)).collect();
        dados::emails::alertar_socios(
            &estado.pool,
            escritorio,
            &format!("Fechamentos de {competencia}: {falhas} não foram gerados"),
            &format!("A geração em lote de {competencia} falhou para: {}. Abra a Fila de fechamentos para ver o motivo e tentar de novo.", nomes.join(", ")),
        )
        .await?;
    }
    Ok(())
}

/// Mês anterior ao de `hoje` (o mês que se fecha).
pub fn competencia_a_fechar(hoje: chrono::NaiveDate) -> String {
    dados::util::somar_meses(&hoje.format("%Y-%m").to_string(), -1).unwrap_or_default()
}

/// Escritórios cujo dia de fechamento automático chegou e que ainda não têm
/// lote automático do mês anterior. Chamado pelo agendador a cada minuto.
pub async fn lotes_automaticos_devidos(pool: &SqlitePool, hoje: chrono::NaiveDate) -> Result<Vec<(i64, String)>, sqlx::Error> {
    use chrono::Datelike;
    let competencia = competencia_a_fechar(hoje);
    let escritorios: Vec<i64> = sqlx::query_scalar(
        "SELECT c.escritorio_id FROM configuracao_escritorio c
         WHERE c.dia_fechamento_auto IS NOT NULL AND c.dia_fechamento_auto <= ?
           AND NOT EXISTS (SELECT 1 FROM lotes_fechamento l WHERE l.escritorio_id = c.escritorio_id AND l.competencia = ? AND l.origem = 'automatico')",
    )
    .bind(hoje.day() as i64)
    .bind(&competencia)
    .fetch_all(pool)
    .await?;
    Ok(escritorios.into_iter().map(|e| (e, competencia.clone())).collect())
}

// ---------- configuração ----------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Configuracao {
    /// Dia do mês (1 a 28) em que os rascunhos do mês anterior são gerados; `None` = desligado.
    pub dia_fechamento_auto: Option<i64>,
    /// Dia do mês (1 a 28) em que o preparo do mês roda sozinho; `None` = desligado.
    #[serde(default)]
    pub dia_preparo_auto: Option<i64>,
    /// Participa da rede de comparação por CNAE (empresta os totais anônimos e compara com os dos outros participantes).
    #[serde(default)]
    pub benchmark_rede: bool,
}

pub async fn configuracao(pool: &SqlitePool, escritorio: i64) -> Result<Configuracao, sqlx::Error> {
    let dias: Option<(Option<i64>, Option<i64>, i64)> = sqlx::query_as(
        "SELECT dia_fechamento_auto, dia_preparo_auto, benchmark_rede FROM configuracao_escritorio WHERE escritorio_id = ?",
    )
    .bind(escritorio)
    .fetch_optional(pool)
    .await?;
    let (dia_fechamento_auto, dia_preparo_auto, rede) = dias.unwrap_or_default();
    Ok(Configuracao { dia_fechamento_auto, dia_preparo_auto, benchmark_rede: rede == 1 })
}

pub async fn salvar_configuracao(pool: &SqlitePool, escritorio: i64, c: &Configuracao) -> Result<Configuracao, ErroApi> {
    if c.dia_fechamento_auto.is_some_and(|d| !(1..=28).contains(&d)) || c.dia_preparo_auto.is_some_and(|d| !(1..=28).contains(&d)) {
        return Err(ErroApi::requisicao("o dia automático vai de 1 a 28"));
    }
    sqlx::query(
        "INSERT INTO configuracao_escritorio (escritorio_id, dia_fechamento_auto, dia_preparo_auto, benchmark_rede) VALUES (?, ?, ?, ?)
         ON CONFLICT (escritorio_id) DO UPDATE SET dia_fechamento_auto = excluded.dia_fechamento_auto, dia_preparo_auto = excluded.dia_preparo_auto,
             benchmark_rede = excluded.benchmark_rede",
    )
    .bind(escritorio)
    .bind(c.dia_fechamento_auto)
    .bind(c.dia_preparo_auto)
    .bind(c.benchmark_rede as i64)
    .execute(pool)
    .await?;
    Ok(configuracao(pool, escritorio).await?)
}

// ---------- fila de revisão ----------

#[derive(Debug, Clone, Serialize)]
pub struct ItemFila {
    pub cliente_id: i64,
    pub cliente: String,
    /// "sem_fechamento" | "rascunho" | "revisado"
    pub status: String,
    pub gerado_por: Option<String>,
    pub gerado_em: Option<String>,
    pub revisado_por: Option<String>,
    /// Números do texto que não batem com o motor (0 = tudo conferido).
    pub numeros_sem_origem: i64,
    pub alertas: i64,
    pub alertas_altos: i64,
    pub edicoes: i64,
    /// R$ de receita e despesa do mês em conta sem grupo da DRE.
    pub sem_grupo: f64,
    /// Nenhum lançamento no mês: falta receber os dados (ou a empresa ficou sem movimento).
    pub sem_lancamento: bool,
}

/// Situação do fechamento da competência para cada cliente visível, na ordem
/// de trabalho: sem fechamento e rascunhos com problema primeiro.
pub async fn fila(pool: &SqlitePool, clientes: &[i64], competencia: &str) -> Result<Vec<ItemFila>, sqlx::Error> {
    let ids = serde_json::to_string(clientes).unwrap_or_else(|_| "[]".into());
    let (ini, fim) = dados::util::intervalo_mes(competencia).unwrap_or_default();
    let linhas = sqlx::query(
        "SELECT c.id, c.nome, f.status, f.gerado_por, f.gerado_em, f.revisado_por, f.verificacao, f.explicacao,
                (SELECT COUNT(*) FROM fechamento_edicoes e WHERE e.fechamento_id = f.id),
                (SELECT COALESCE(SUM(ABS(t)), 0) FROM (SELECT SUM(a.centavos) AS t FROM agregado_mensal a LEFT JOIN categorias g ON g.id = a.categoria_id
                  WHERE a.cliente_id = c.id AND a.competencia = ?1 AND a.qtd > 0 AND COALESCE(g.grupo_dre, 'nao_classificado') = 'nao_classificado' GROUP BY a.tipo)),
                NOT EXISTS (SELECT 1 FROM lancamentos l WHERE l.cliente_id = c.id AND l.status <> 'cancelado' AND l.data_competencia >= ?3 AND l.data_competencia < ?4)
         FROM clientes c LEFT JOIN fechamentos f ON f.cliente_id = c.id AND f.competencia = ?1
         WHERE c.id IN (SELECT value FROM json_each(?2)) ORDER BY c.nome",
    )
    .bind(competencia)
    .bind(ids)
    .bind(ini)
    .bind(fim)
    .fetch_all(pool)
    .await?;
    let mut itens: Vec<ItemFila> = linhas
        .iter()
        .map(|r| {
            let verificacao: Option<serde_json::Value> = r.get::<Option<String>, _>(6).and_then(|v| serde_json::from_str(&v).ok());
            let explicacao: Option<serde_json::Value> = r.get::<Option<String>, _>(7).and_then(|v| serde_json::from_str(&v).ok());
            let alertas = explicacao.as_ref().and_then(|e| e["alertas"].as_array().cloned()).unwrap_or_default();
            ItemFila {
                cliente_id: r.get(0),
                cliente: r.get(1),
                status: r.get::<Option<String>, _>(2).unwrap_or_else(|| "sem_fechamento".into()),
                gerado_por: r.get(3),
                gerado_em: r.get(4),
                revisado_por: r.get(5),
                numeros_sem_origem: verificacao.as_ref().and_then(|v| v["nao_verificados"].as_array().map(|a| a.len() as i64)).unwrap_or(0),
                alertas: alertas.len() as i64,
                alertas_altos: alertas.iter().filter(|a| a["severidade"] == "alta").count() as i64,
                edicoes: r.get(8),
                sem_grupo: r.get::<i64, _>(9) as f64 / 100.0,
                sem_lancamento: r.get(10),
            }
        })
        .collect();
    let ordem = |i: &ItemFila| match i.status.as_str() {
        "sem_fechamento" => 0,
        "rascunho" if i.sem_grupo > 0.0 || i.numeros_sem_origem > 0 || i.alertas_altos > 0 => 1,
        "rascunho" => 2,
        _ => 3,
    };
    itens.sort_by_key(|i| (ordem(i), i.cliente.clone()));
    Ok(itens)
}

// ---------- edição do texto ----------

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Edicao {
    pub id: i64,
    pub usuario_nome: String,
    pub editado_em: String,
    #[sqlx(json)]
    pub explicacao_antes: serde_json::Value,
    #[sqlx(json)]
    pub explicacao_depois: serde_json::Value,
    #[sqlx(json(nullable))]
    pub verificacao: Option<serde_json::Value>,
}

pub async fn edicoes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<Edicao>, sqlx::Error> {
    sqlx::query_as(
        "SELECT e.id, e.usuario_nome, e.editado_em, e.explicacao_antes, e.explicacao_depois, e.verificacao
         FROM fechamento_edicoes e JOIN fechamentos f ON f.id = e.fechamento_id
         WHERE f.cliente_id = ? AND f.competencia = ? ORDER BY e.id DESC",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await
}

fn limpa(v: Vec<String>) -> Vec<String> {
    v.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Troca o texto do rascunho pelo editado, guarda o antes e o depois e
/// refaz a conferência de números (o humano também não inventa número).
pub async fn editar(pool: &SqlitePool, cliente_id: i64, competencia: &str, usuario: (i64, &str), nova: Explicacao) -> Result<Fechamento, ErroApi> {
    let linha: Option<(i64, String, String, String)> =
        sqlx::query_as("SELECT id, status, explicacao, metricas FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
            .bind(cliente_id)
            .bind(competencia)
            .fetch_optional(pool)
            .await?;
    let Some((id, status, antes, metricas)) = linha else {
        return Err(ErroApi::nao_encontrado("fechamento não encontrado; gere-o primeiro"));
    };
    let ja_revisado = || ErroApi { status: axum::http::StatusCode::CONFLICT, mensagem: "fechamento revisado não se edita; reabra-o antes".into() };
    if status == "revisado" {
        return Err(ja_revisado());
    }
    let nova = Explicacao {
        resumo_executivo: nova.resumo_executivo.trim().to_string(),
        destaques: nova.destaques.into_iter().filter(|d| !d.titulo.trim().is_empty() || !d.explicacao.trim().is_empty()).collect(),
        alertas: nova.alertas.into_iter().filter(|a| !a.titulo.trim().is_empty()).collect(),
        perguntas_para_o_cliente: limpa(nova.perguntas_para_o_cliente),
        pendencias: limpa(nova.pendencias),
    };
    if nova.resumo_executivo.is_empty() {
        return Err(ErroApi::requisicao("o resumo executivo não pode ficar vazio"));
    }
    // mesma conferência da geração: só valem números presentes nas métricas gravadas
    let mut refs = super::verificador::Referencias::default();
    refs.adicionar_json(&metricas);
    let verificacao = super::verificador::conferir(&fechamento::texto_da_explicacao(&nova), &refs);
    let depois = serde_json::to_string(&nova).unwrap_or_default();
    let verificacao_json = serde_json::to_string(&verificacao).unwrap_or_default();
    if depois == antes {
        return Ok(fechamento::listar(pool, cliente_id).await?.into_iter().find(|f| f.id == id).expect("existe"));
    }
    let mut tx = pool.begin().await?;
    sqlx::query("INSERT INTO fechamento_edicoes (fechamento_id, usuario_id, usuario_nome, explicacao_antes, explicacao_depois, verificacao) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(id)
        .bind(usuario.0)
        .bind(usuario.1)
        .bind(&antes)
        .bind(&depois)
        .bind(&verificacao_json)
        .execute(&mut *tx)
        .await?;
    // aprovado por outra pessoa nesse meio-tempo: a edição não entra
    let gravou = sqlx::query("UPDATE fechamentos SET explicacao = ?, verificacao = ? WHERE id = ? AND status = 'rascunho'")
        .bind(&depois)
        .bind(&verificacao_json)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if gravou.rows_affected() == 0 {
        return Err(ja_revisado());
    }
    tx.commit().await?;
    Ok(fechamento::listar(pool, cliente_id).await?.into_iter().find(|f| f.id == id).expect("acabou de ser gravado"))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mes_a_fechar() {
        let d = |s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(competencia_a_fechar(d("2026-12-05")), "2026-11");
        assert_eq!(competencia_a_fechar(d("2027-01-03")), "2026-12");
    }
}
