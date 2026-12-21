//! Memória do escritório: o que o contador anotou sobre o mês de um cliente
//! ("troca do forno, não se repete"). As anotações voltam nos meses seguintes
//! junto da mesma conta, vão para a IA como contexto e, quando marcadas como
//! "não se repete", o motor mostra o resultado sem o evento
//! (`motor::causas::sem_nao_recorrentes`). A anotação é do escritório: o
//! papel cliente não a vê.

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::causas::{PorQueMudou, SemNaoRecorrentes, sem_nao_recorrentes};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, sqlx::FromRow)]
pub struct Anotacao {
    pub id: i64,
    pub cliente_id: i64,
    pub cliente: String,
    pub competencia: String,
    /// Conta (categoria) anotada; vazio = o mês todo.
    pub conta: String,
    pub texto: String,
    pub nao_recorrente: bool,
    pub autor: String,
    pub criada_em: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NovaAnotacao {
    pub competencia: String,
    #[serde(default)]
    pub conta: Option<String>,
    pub texto: String,
    #[serde(default)]
    pub nao_recorrente: bool,
}

#[derive(Debug)]
pub enum ErroAnotacao {
    Invalida(String),
    Banco(sqlx::Error),
}

impl From<sqlx::Error> for ErroAnotacao {
    fn from(e: sqlx::Error) -> Self {
        ErroAnotacao::Banco(e)
    }
}

const COLUNAS: &str = "a.id, a.cliente_id, c.nome AS cliente, a.competencia, a.conta, a.texto, a.nao_recorrente != 0 AS nao_recorrente, a.autor, a.criada_em";

/// Grava (ou substitui) a anotação do cliente para o mês e a conta.
pub async fn salvar(pool: &SqlitePool, cliente_id: i64, n: &NovaAnotacao, autor: &str) -> Result<Anotacao, ErroAnotacao> {
    if crate::util::parse_competencia(&n.competencia).is_none() {
        return Err(ErroAnotacao::Invalida("competência inválida; use AAAA-MM".into()));
    }
    let texto = n.texto.trim();
    if texto.is_empty() {
        return Err(ErroAnotacao::Invalida("escreva a anotação".into()));
    }
    if texto.chars().count() > 1000 {
        return Err(ErroAnotacao::Invalida("anotação longa demais (máximo de 1.000 caracteres)".into()));
    }
    let conta = n.conta.as_deref().map(str::trim).unwrap_or_default();
    if conta.is_empty() && n.nao_recorrente {
        return Err(ErroAnotacao::Invalida("\"não se repete\" vale para uma conta; escolha a conta".into()));
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO anotacoes (cliente_id, competencia, conta, texto, nao_recorrente, autor) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (cliente_id, competencia, conta) DO UPDATE SET texto = excluded.texto,
             nao_recorrente = excluded.nao_recorrente, autor = excluded.autor, criada_em = datetime('now')
         RETURNING id",
    )
    .bind(cliente_id)
    .bind(&n.competencia)
    .bind(conta)
    .bind(texto)
    .bind(n.nao_recorrente)
    .bind(autor)
    .fetch_one(pool)
    .await?;
    Ok(obter(pool, cliente_id, id).await?.expect("acabou de ser gravada"))
}

pub async fn obter(pool: &SqlitePool, cliente_id: i64, id: i64) -> Result<Option<Anotacao>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUNAS} FROM anotacoes a JOIN clientes c ON c.id = a.cliente_id WHERE a.cliente_id = ? AND a.id = ?"
    )))
    .bind(cliente_id)
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// Apaga; `false` se não existia (ou é de outro cliente).
pub async fn apagar(pool: &SqlitePool, cliente_id: i64, id: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("DELETE FROM anotacoes WHERE cliente_id = ? AND id = ?").bind(cliente_id).bind(id).execute(pool).await?;
    Ok(r.rows_affected() > 0)
}

/// Anotações do mês de um cliente.
pub async fn do_mes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<Anotacao>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUNAS} FROM anotacoes a JOIN clientes c ON c.id = a.cliente_id
         WHERE a.cliente_id = ? AND a.competencia = ? ORDER BY a.conta"
    )))
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await
}

/// A anotação mais recente de cada conta (e do mês todo) ANTES de `competencia`:
/// é o que o escritório já sabe quando a mesma conta volta a mexer.
pub async fn anteriores(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<Anotacao>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUNAS} FROM anotacoes a JOIN clientes c ON c.id = a.cliente_id
         WHERE a.cliente_id = ? AND a.competencia < ?
           AND a.competencia = (SELECT MAX(b.competencia) FROM anotacoes b
                                WHERE b.cliente_id = a.cliente_id AND b.conta = a.conta AND b.competencia < ?)
         ORDER BY a.competencia DESC, a.conta LIMIT 30"
    )))
    .bind(cliente_id)
    .bind(competencia)
    .bind(competencia)
    .fetch_all(pool)
    .await
}

/// Todas as anotações dos clientes visíveis, mais recentes primeiro; `busca`
/// filtra por texto, conta ou nome do cliente.
pub async fn listar(pool: &SqlitePool, clientes: &[i64], busca: Option<&str>) -> Result<Vec<Anotacao>, sqlx::Error> {
    if clientes.is_empty() {
        return Ok(vec![]);
    }
    let marcadores = vec!["?"; clientes.len()].join(",");
    let mut q = format!("SELECT {COLUNAS} FROM anotacoes a JOIN clientes c ON c.id = a.cliente_id WHERE a.cliente_id IN ({marcadores})");
    let termo = busca.map(str::trim).filter(|b| !b.is_empty()).map(|b| format!("%{}%", b.to_lowercase()));
    if termo.is_some() {
        q.push_str(" AND (lower(a.texto) LIKE ? OR lower(a.conta) LIKE ? OR lower(c.nome) LIKE ?)");
    }
    q.push_str(" ORDER BY a.competencia DESC, a.criada_em DESC LIMIT 500");
    let mut consulta = sqlx::query_as::<_, Anotacao>(sqlx::AssertSqlSafe(q));
    for c in clientes {
        consulta = consulta.bind(c);
    }
    if let Some(t) = &termo {
        consulta = consulta.bind(t).bind(t).bind(t);
    }
    consulta.fetch_all(pool).await
}

/// O "por que mudou" com a memória do escritório: anotações do mês, as
/// anteriores das mesmas contas e o resultado sem o que não se repete.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PorQueComMemoria {
    #[serde(flatten)]
    pub base: PorQueMudou,
    pub anotacoes: Vec<Anotacao>,
    /// Anotações de meses anteriores das contas que aparecem como causa agora.
    pub anteriores: Vec<Anotacao>,
    pub sem_nao_recorrentes: Option<SemNaoRecorrentes>,
}

pub async fn por_que_com_memoria(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<PorQueComMemoria>, sqlx::Error> {
    let Some(base) = crate::causas::por_que_mudou(pool, cliente_id, competencia).await? else { return Ok(None) };
    let anotacoes = do_mes(pool, cliente_id, competencia).await?;
    let contas: Vec<&str> = base.causas.iter().filter_map(|c| c.conta.as_deref()).collect();
    let anteriores = anteriores(pool, cliente_id, competencia)
        .await?
        .into_iter()
        .filter(|a| a.conta.is_empty() || contas.contains(&a.conta.as_str()))
        .collect();
    let nao_rec: Vec<String> = anotacoes.iter().filter(|a| a.nao_recorrente).map(|a| a.conta.clone()).collect();
    let sem = sem_nao_recorrentes(&base, &nao_rec);
    Ok(Some(PorQueComMemoria { base, anotacoes, anteriores, sem_nao_recorrentes: sem }))
}

/// Texto para a IA: o que o escritório anotou (fatos confirmados pelo contador).
pub fn para_ia(anotacoes: &[Anotacao]) -> String {
    anotacoes
        .iter()
        .map(|a| {
            let conta = if a.conta.is_empty() { "mês todo".to_string() } else { a.conta.clone() };
            let rec = if a.nao_recorrente { " [não se repete]" } else { "" };
            format!("- {} · {conta}{rec}: {}", motor::simples::mes_br(&a.competencia), a.texto)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn anotacao_volta_no_mes_seguinte_e_tira_o_evento_do_resultado() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let padaria = clientes[0].id;
        // a demo já traz a anotação da manutenção de novembro
        let p = por_que_com_memoria(&pool, padaria, "2026-11").await.unwrap().unwrap();
        let manut = p.base.causas.iter().find(|c| c.conta.as_deref() == Some("Manutenção de equipamentos")).unwrap();
        let s = p.sem_nao_recorrentes.clone().expect("manutenção anotada como não recorrente");
        assert!((s.resultado_recorrente - (p.base.resultado_atual - manut.efeito)).abs() < 0.005);
        assert_eq!(p.anotacoes.len(), 1);

        // substitui (mesma conta e mês) em vez de duplicar
        let n = NovaAnotacao { competencia: "2026-11".into(), conta: Some("Manutenção de equipamentos".into()), texto: "Compressor do forno".into(), nao_recorrente: false };
        let a = salvar(&pool, padaria, &n, "Sofia").await.unwrap();
        let p = por_que_com_memoria(&pool, padaria, "2026-11").await.unwrap().unwrap();
        assert_eq!(p.anotacoes.len(), 1);
        assert!(p.sem_nao_recorrentes.is_none(), "deixou de ser não recorrente");

        // aparece como memória em dezembro só se a conta mexer em dezembro
        let dez = anteriores(&pool, padaria, "2026-12").await.unwrap();
        assert!(dez.iter().any(|x| x.id == a.id));
        assert!(anteriores(&pool, padaria, "2026-11").await.unwrap().iter().all(|x| x.id != a.id));

        // validações
        let sem_conta = NovaAnotacao { competencia: "2026-11".into(), conta: None, texto: "x".into(), nao_recorrente: true };
        assert!(matches!(salvar(&pool, padaria, &sem_conta, "S").await, Err(ErroAnotacao::Invalida(_))));
        let vazia = NovaAnotacao { competencia: "2026-11".into(), conta: None, texto: "  ".into(), nao_recorrente: false };
        assert!(matches!(salvar(&pool, padaria, &vazia, "S").await, Err(ErroAnotacao::Invalida(_))));

        // busca e escopo
        assert_eq!(listar(&pool, &[padaria], Some("forno")).await.unwrap().len(), 1);
        assert!(listar(&pool, &[clientes[1].id], Some("forno")).await.unwrap().is_empty());
        assert!(!apagar(&pool, clientes[1].id, a.id).await.unwrap(), "não apaga pelo cliente errado");
        assert!(apagar(&pool, padaria, a.id).await.unwrap());
        assert!(para_ia(&[]).is_empty());
    }
}
