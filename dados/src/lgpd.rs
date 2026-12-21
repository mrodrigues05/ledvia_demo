//! LGPD: exportar e excluir todos os dados de um cliente.
//!
//! A exportação traz cada tabela que guarda dados do cliente, com todas as
//! colunas, menos segredos (credenciais cifradas dos ERPs e hashes de senha).
//! A exclusão apaga o cliente; as chaves estrangeiras com ON DELETE CASCADE
//! levam junto todas as camadas (bruto, padronizado), fechamentos, conversas,
//! orçamentos e usuários do cliente. A trilha de auditoria fica, sem o dado.

use serde_json::{Map, Value};
use sqlx::SqlitePool;

/// Tabelas com `cliente_id`, na ordem da exportação.
const TABELAS: &[&str] = &[
    "fontes",
    "ingestoes",
    "registros_brutos",
    "categorias",
    "contas_bancarias",
    "contrapartes",
    "lancamentos",
    "movimentos_bancarios",
    "notas_fiscais",
    "orcamentos",
    "fechamentos",
    "conversas",
    "usuarios",
    "avisos",
    "pedidos_pendencia",
    "pedido_respostas",
    "anotacoes",
];

/// Colunas que nunca saem numa exportação.
const SEGREDOS: &[&str] = &["config_cifrada", "senha_hash", "falhas_login", "bloqueado_ate", "totp_segredo", "totp_ultimo_passo", "link_hash", "link_cifrado", "anexo_bytes"];

async fn colunas(pool: &SqlitePool, tabela: &str) -> Result<Vec<String>, sqlx::Error> {
    let todas: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info(?) ORDER BY cid").bind(tabela).fetch_all(pool).await?;
    Ok(todas.into_iter().filter(|c| !SEGREDOS.contains(&c.as_str())).collect())
}

async fn tabela_json(pool: &SqlitePool, tabela: &str, coluna_filtro: &str, cliente_id: i64) -> Result<Value, sqlx::Error> {
    let seguro = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    let cols = colunas(pool, tabela).await?;
    assert!(seguro(tabela) && seguro(coluna_filtro) && cols.iter().all(|c| seguro(c)), "identificador inesperado");
    let pares: Vec<String> = cols.iter().map(|c| format!("'{c}', \"{c}\"")).collect();
    // nomes vêm do catálogo do próprio SQLite (pragma), não do usuário
    let sql = format!(
        "SELECT COALESCE(json_group_array(json_object({})), '[]') FROM \"{tabela}\" WHERE \"{coluna_filtro}\" = ?",
        pares.join(", ")
    );
    let texto: String = sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(cliente_id).fetch_one(pool).await?;
    Ok(serde_json::from_str(&texto).unwrap_or(Value::Array(vec![])))
}

pub async fn exportar(pool: &SqlitePool, cliente_id: i64) -> Result<Value, sqlx::Error> {
    let mut saida = Map::new();
    saida.insert("formato".into(), Value::from("ledvia-exportacao-v1"));
    saida.insert("gerado_em".into(), Value::from(chrono::Utc::now().to_rfc3339()));
    let cliente = tabela_json(pool, "clientes", "id", cliente_id).await?;
    saida.insert("cliente".into(), cliente.get(0).cloned().unwrap_or(Value::Null));
    let mut tabelas = Map::new();
    for t in TABELAS {
        tabelas.insert((*t).into(), tabela_json(pool, t, "cliente_id", cliente_id).await?);
    }
    // perguntas do assistente ligadas às conversas do cliente
    let perguntas: String = sqlx::query_scalar(
        "SELECT COALESCE(json_group_array(json_object('conversa_id', p.conversa_id, 'ferramenta', p.ferramenta,
                'entrada', p.entrada, 'sql_executado', p.sql_executado, 'resumo', p.resumo, 'erro', p.erro)), '[]')
         FROM perguntas p JOIN conversas c ON c.id = p.conversa_id WHERE c.cliente_id = ?",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await?;
    tabelas.insert("perguntas".into(), serde_json::from_str(&perguntas).unwrap_or(Value::Array(vec![])));
    // edições do texto dos fechamentos (quem mudou o quê)
    let edicoes: String = sqlx::query_scalar(
        "SELECT COALESCE(json_group_array(json_object('competencia', f.competencia, 'usuario_nome', e.usuario_nome,
                'editado_em', e.editado_em, 'explicacao_antes', e.explicacao_antes, 'explicacao_depois', e.explicacao_depois)), '[]')
         FROM fechamento_edicoes e JOIN fechamentos f ON f.id = e.fechamento_id WHERE f.cliente_id = ?",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await?;
    tabelas.insert("fechamento_edicoes".into(), serde_json::from_str(&edicoes).unwrap_or(Value::Array(vec![])));
    saida.insert("tabelas".into(), Value::Object(tabelas));
    Ok(Value::Object(saida))
}

pub async fn excluir(pool: &SqlitePool, cliente_id: i64) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    // e-mails de conta dos acessos dessa empresa (o resto sai em cascata)
    sqlx::query("DELETE FROM emails_sistema WHERE usuario_id IN (SELECT id FROM usuarios WHERE cliente_id = ?)")
        .bind(cliente_id)
        .execute(&mut *tx)
        .await?;
    // arquivos originais que só alimentavam esta empresa
    let arquivos: Vec<i64> = sqlx::query_scalar("SELECT arquivo_id FROM arquivo_clientes WHERE cliente_id = ?").bind(cliente_id).fetch_all(&mut *tx).await?;
    // importações pedidas para esta empresa (a prévia guarda nomes e valores)
    sqlx::query("DELETE FROM importacoes WHERE cliente_id = ?").bind(cliente_id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM clientes WHERE id = ?").bind(cliente_id).execute(&mut *tx).await?;
    for a in arquivos {
        sqlx::query("DELETE FROM arquivos_enviados WHERE id = ? AND NOT EXISTS (SELECT 1 FROM arquivo_clientes WHERE arquivo_id = ?)")
            .bind(a)
            .bind(a)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn exporta_sem_segredos_e_exclui_tudo() {
        let pool = {
            let dir = tempfile::tempdir().unwrap();
            let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
            std::mem::forget(dir);
            crate::conectar(&url).await.unwrap()
        };
        let cofre = crate::cofre::Cofre::com_chave(&[1; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let id = clientes[0].id;
        let outro = clientes[1].id;
        let antes_outro: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ?").bind(outro).fetch_one(&pool).await.unwrap();

        let e = exportar(&pool, id).await.unwrap();
        assert_eq!(e["cliente"]["id"], id);
        assert!(e["tabelas"]["lancamentos"].as_array().unwrap().len() > 10);
        let texto = e.to_string();
        assert!(!texto.contains("config_cifrada") && !texto.contains("senha_hash"));

        excluir(&pool, id).await.unwrap();
        for t in TABELAS {
            let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {t} WHERE cliente_id = ?"))).bind(id).fetch_one(&pool).await.unwrap();
            assert_eq!(n, 0, "{t} ainda tem dados do cliente excluído");
        }
        let depois_outro: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ?").bind(outro).fetch_one(&pool).await.unwrap();
        assert_eq!(antes_outro, depois_outro, "outro cliente intacto");
    }
}
