//! Liga as regras de comportamento da IA (`motor::regras_ia`) ao banco: monta o
//! que a conferência precisa saber da conversa e registra a regra que quebrou.
//!
//! O registro usa a linha que cada chamada já tem em `uso_ia`: no campo `erro`
//! entra só o nome da regra (`regra_ia:numero_com_origem`), nunca o texto.

use std::collections::BTreeSet;

pub use motor::regras_ia::*;
use serde_json::Value;
use sqlx::SqlitePool;

use super::Escopo;

pub const PREFIXO: &str = "regra_ia:";

/// Regras quebradas gravadas no campo `erro`; `None` = é um erro de verdade.
pub fn do_registro(erro: &str) -> Option<Vec<String>> {
    erro.strip_prefix(PREFIXO).map(|r| r.split(',').map(str::to_string).collect())
}

/// Marca a chamada cuja resposta quebrou uma regra. Nunca falha a operação.
pub async fn marcar(pool: &SqlitePool, uso: Option<i64>, quebras: &[Quebra]) {
    let Some(id) = uso.filter(|_| !quebras.is_empty()) else { return };
    let ids: BTreeSet<&str> = quebras.iter().map(|q| q.regra).collect();
    let texto = format!("{PREFIXO}{}", ids.into_iter().collect::<Vec<_>>().join(","));
    if let Err(e) = sqlx::query("UPDATE uso_ia SET erro = ? WHERE id = ? AND erro IS NULL").bind(texto).bind(id).execute(pool).await {
        tracing::warn!("não foi possível registrar a regra quebrada: {e}");
    }
}

fn mes_atual() -> String {
    chrono::Local::now().format("%Y-%m").to_string()
}

async fn aprovados(pool: &SqlitePool, clientes: &[i64]) -> Vec<(i64, String)> {
    sqlx::query_as("SELECT cliente_id, competencia FROM fechamentos WHERE status = 'revisado' AND cliente_id IN (SELECT value FROM json_each(?))")
        .bind(serde_json::to_string(clientes).unwrap_or_default())
        .fetch_all(pool)
        .await
        .unwrap_or_default()
}

async fn nomes(pool: &SqlitePool, clientes: &[i64]) -> Vec<(i64, String)> {
    sqlx::query_as("SELECT id, nome FROM clientes WHERE id IN (SELECT value FROM json_each(?))")
        .bind(serde_json::to_string(clientes).unwrap_or_default())
        .fetch_all(pool)
        .await
        .unwrap_or_default()
}

/// Uma conversa do assistente vista pela conferência.
pub struct Conversa {
    pub ctx: Contexto,
    clientes: Vec<i64>,
    aprovados: Vec<(i64, String)>,
    /// Clientes que as ferramentas consultaram; `None` = alguma olhou todos.
    consultados: Option<BTreeSet<i64>>,
    escritorio_todo: bool,
}

impl Conversa {
    pub async fn nova(pool: &SqlitePool, escopo: &Escopo) -> Self {
        let clientes = escopo.clientes_sql();
        let mut ctx = Contexto::novo(mes_atual());
        if let Some(aberto) = escopo.cliente {
            // o acesso de cliente não pode saber, nem por um aviso, quem mais o escritório atende
            let todos = if escopo.proponente.is_some() { nomes(pool, &escopo.permitidos).await } else { nomes(pool, &[aberto]).await };
            for (id, nome) in todos {
                if id == aberto { ctx.cliente = Some(nome) } else { ctx.outros_clientes.push(nome) }
            }
        }
        let aprovados = aprovados(pool, &clientes).await;
        let mut c = Conversa { ctx, clientes, aprovados, consultados: Some(BTreeSet::new()), escritorio_todo: escopo.cliente.is_none() };
        c.atualizar();
        c
    }

    pub fn ferramenta(&mut self, nome: &str, entrada: &Value, resultado: &str, erro: bool) {
        if !erro && nome != "calcular" {
            match entrada["cliente_id"].as_i64() {
                Some(id) => {
                    if let Some(c) = &mut self.consultados {
                        c.insert(id);
                    }
                }
                None => self.consultados = None,
            }
        }
        self.ctx.ferramenta(nome, entrada, resultado, erro);
        self.atualizar();
    }

    /// Mês aprovado, na conversa do escritório, é o aprovado em todos os clientes consultados.
    fn atualizar(&mut self) {
        let base: Vec<i64> = match &self.consultados {
            Some(c) if self.escritorio_todo && !c.is_empty() => c.iter().copied().collect(),
            _ => self.clientes.clone(),
        };
        let mut por_mes: std::collections::BTreeMap<&str, usize> = Default::default();
        for (_, m) in self.aprovados.iter().filter(|(c, _)| base.contains(c)) {
            *por_mes.entry(m).or_default() += 1;
        }
        self.ctx.meses_aprovados = por_mes.into_iter().filter(|(_, n)| *n == base.len()).map(|(m, _)| m.to_string()).collect();
        self.ctx.varios_clientes = base.len() > 1;
    }
}

/// Contexto do texto do fechamento. `lido` é o que a IA recebe além das métricas
/// (anotações e memória): pode ser citado, mas os números de lá não valem.
pub async fn do_fechamento(pool: &SqlitePool, cliente: i64, lido: &[&str]) -> Contexto {
    let mut ctx = Contexto::novo(mes_atual());
    let todos: Vec<i64> = sqlx::query_scalar("SELECT id FROM clientes WHERE escritorio_id = (SELECT escritorio_id FROM clientes WHERE id = ?)")
        .bind(cliente)
        .fetch_all(pool)
        .await
        .unwrap_or_default();
    for (id, nome) in nomes(pool, &todos).await {
        if id == cliente { ctx.cliente = Some(nome) } else { ctx.outros_clientes.push(nome) }
    }
    ctx.meses_aprovados = aprovados(pool, &[cliente]).await.into_iter().map(|(_, m)| m).collect();
    lido.iter().for_each(|t| ctx.fonte(t));
    ctx
}
