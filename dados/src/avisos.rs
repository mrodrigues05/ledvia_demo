//! Avisos ao cliente final, por caixa de saída (outbox).
//!
//! O evento de negócio (fechamento revisado) grava o aviso numa transação
//! curta; o envio é de um `Enviador` (e-mail, WhatsApp) que consome as
//! pendentes. Assim, nenhum aviso se perde se o provedor estiver fora, e o
//! escritório vê o que foi (ou não) enviado.

use serde::Serialize;
use sqlx::{SqliteConnection, SqlitePool};

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Aviso {
    pub id: i64,
    pub canal: String,
    pub destino: String,
    pub assunto: String,
    pub corpo: String,
    pub status: String,
    pub criado_em: String,
    pub enviado_em: Option<String>,
    pub erro: Option<String>,
}

/// "2026-11" → "11/2026".
fn mes(c: &str) -> String {
    crate::util::parse_competencia(c).map(|(a, m)| format!("{m:02}/{a}")).unwrap_or_else(|| c.to_string())
}

fn assunto(competencia: &str) -> String {
    format!("Fechamento de {} disponível", mes(competencia))
}

/// O fechamento voltou a rascunho: tira da fila os avisos que ainda não saíram.
pub async fn fechamento_reaberto(conn: &mut SqliteConnection, cliente_id: i64, competencia: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM avisos WHERE cliente_id = ? AND assunto = ? AND status = 'pendente'")
        .bind(cliente_id)
        .bind(assunto(competencia))
        .execute(conn)
        .await?;
    Ok(())
}

/// Enfileira um e-mail para cada acesso ativo de cliente da empresa,
/// avisando que o fechamento do mês está disponível. Não duplica avisos
/// pendentes do mesmo assunto. Devolve quantos avisos novos entraram.
pub async fn fechamento_revisado(pool: &SqlitePool, cliente_id: i64, competencia: &str, escritorio: &str) -> Result<usize, sqlx::Error> {
    let destinatarios: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, nome, email FROM usuarios WHERE cliente_id = ? AND papel = 'cliente' AND ativo = 1")
            .bind(cliente_id)
            .fetch_all(pool)
            .await?;
    let assunto = assunto(competencia);
    let mut novos = 0;
    for (uid, nome, email) in destinatarios {
        let corpo = format!(
            "Olá, {nome}.\n\nO {escritorio} revisou o fechamento de {} da sua empresa. \
             Os números, a explicação do mês e as perguntas para você estão no portal Ledvia, em Fechamento.\n\n\
             Os números são calculados pelo motor da Ledvia e revisados pelo escritório; a IA apenas explica.",
            mes(competencia)
        );
        let r = sqlx::query(
            "INSERT INTO avisos (cliente_id, usuario_id, canal, destino, assunto, corpo)
             SELECT ?, ?, 'email', ?, ?, ?
             WHERE NOT EXISTS (SELECT 1 FROM avisos WHERE usuario_id = ? AND assunto = ? AND status = 'pendente')",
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
        novos += r.rows_affected() as usize;
    }
    Ok(novos)
}

pub async fn listar(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Aviso>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, canal, destino, assunto, corpo, status, criado_em, enviado_em, erro FROM avisos
         WHERE cliente_id = ? ORDER BY id DESC LIMIT 100",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await
}

/// Um canal de envio. A v1 não traz provedor (falta credencial de e-mail e
/// WhatsApp Business); quem tiver implementa `enviar` e chama `despachar`.
pub trait Enviador {
    fn canal(&self) -> &'static str;
    fn enviar(&self, destino: &str, assunto: &str, corpo: &str) -> impl std::future::Future<Output = Result<(), String>> + Send;
}

/// Envia as pendentes do canal do enviador e registra o resultado de cada uma.
pub async fn despachar<E: Enviador>(pool: &SqlitePool, enviador: &E, limite: i64) -> Result<(usize, usize), sqlx::Error> {
    let pendentes: Vec<Aviso> = sqlx::query_as(
        "SELECT id, canal, destino, assunto, corpo, status, criado_em, enviado_em, erro FROM avisos
         WHERE status = 'pendente' AND canal = ? ORDER BY id LIMIT ?",
    )
    .bind(enviador.canal())
    .bind(limite)
    .fetch_all(pool)
    .await?;
    let (mut ok, mut falhas) = (0, 0);
    for a in pendentes {
        // o lote leva tempo: o aviso pode ter sido cancelado (fechamento reaberto) enquanto isso
        let vale: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM avisos WHERE id = ? AND status = 'pendente')").bind(a.id).fetch_one(pool).await?;
        if !vale {
            continue;
        }
        match enviador.enviar(&a.destino, &a.assunto, &a.corpo).await {
            Ok(()) => {
                sqlx::query("UPDATE avisos SET status = 'enviado', enviado_em = datetime('now'), erro = NULL WHERE id = ?")
                    .bind(a.id)
                    .execute(pool)
                    .await?;
                ok += 1;
            }
            Err(e) => {
                sqlx::query("UPDATE avisos SET status = 'falhou', erro = ? WHERE id = ?").bind(e).bind(a.id).execute(pool).await?;
                falhas += 1;
            }
        }
    }
    Ok((ok, falhas))
}

#[cfg(test)]
mod testes {
    use super::*;

    struct Falso;
    impl Enviador for Falso {
        fn canal(&self) -> &'static str {
            "email"
        }
        async fn enviar(&self, destino: &str, _: &str, _: &str) -> Result<(), String> {
            if destino.starts_with("erro") { Err("caixa cheia".into()) } else { Ok(()) }
        }
    }

    #[tokio::test]
    async fn enfileira_sem_duplicar_e_despacha() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('E') RETURNING id").fetch_one(&pool).await.unwrap();
        for email in ["ana@x.com", "erro@x.com"] {
            sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel, cliente_id) VALUES (?, 'N', ?, 'h', 'cliente', ?)")
                .bind(esc)
                .bind(email)
                .bind(c)
                .execute(&pool)
                .await
                .unwrap();
        }
        assert_eq!(fechamento_revisado(&pool, c, "2026-11", "Escritório E").await.unwrap(), 2);
        assert_eq!(fechamento_revisado(&pool, c, "2026-11", "Escritório E").await.unwrap(), 0, "não duplica pendente");
        let l = listar(&pool, c).await.unwrap();
        assert!(l[0].assunto.contains("11/2026") && l[0].corpo.contains("a IA apenas explica"));
        assert_eq!(despachar(&pool, &Falso, 10).await.unwrap(), (1, 1));
        let l = listar(&pool, c).await.unwrap();
        assert!(l.iter().any(|a| a.status == "falhou" && a.erro.as_deref() == Some("caixa cheia")));
    }

    /// Reabrir no meio do lote: quem ainda não foi enviado não recebe "fechamento disponível".
    #[tokio::test]
    async fn aviso_cancelado_no_meio_do_lote_nao_sai() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let c: i64 = sqlx::query_scalar("INSERT INTO clientes (nome) VALUES ('Mercado') RETURNING id").fetch_one(&pool).await.unwrap();
        for email in ["ana@exemplo.com", "bia@exemplo.com"] {
            sqlx::query("INSERT INTO avisos (cliente_id, canal, destino, assunto, corpo) VALUES (?, 'email', ?, 'Fechamento de 11/2026 disponível', 'x')")
                .bind(c)
                .bind(email)
                .execute(&pool)
                .await
                .unwrap();
        }
        struct Cancela(SqlitePool);
        impl Enviador for Cancela {
            fn canal(&self) -> &'static str {
                "email"
            }
            async fn enviar(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
                sqlx::query("DELETE FROM avisos WHERE destino = 'bia@exemplo.com'").execute(&self.0).await.unwrap();
                Ok(())
            }
        }
        assert_eq!(despachar(&pool, &Cancela(pool.clone()), 10).await.unwrap(), (1, 0));
    }
}
