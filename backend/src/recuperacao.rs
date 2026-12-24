//! Códigos de recuperação do segundo fator.
//!
//! Ao ativar o aplicativo autenticador, a pessoa recebe 10 códigos de uso único (mostrados uma
//! vez). Sem o celular, um deles entra no lugar do código do aplicativo: no login, para desativar
//! o segundo fator (trocar de aparelho) e para gerar códigos novos. Cada uso avisa por e-mail.
//!
//! Formato `xxxxx-xxxxx`: 10 caracteres de um alfabeto de 32 sem letras ambíguas (sem i, l, o),
//! 50 bits cada. Guardamos só o SHA-256 de `usuario:codigo`; o login já bloqueia depois de 5
//! tentativas erradas.

use rand_core::{OsRng, RngCore};
use sqlx::SqlitePool;

pub const QUANTIDADE: usize = 10;
const ALFABETO: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz023456789";
const TAMANHO: usize = 10;

/// Minúsculas, sem traço nem espaço; `o` vira `0` (o alfabeto não tem `o`).
pub fn normalizar(codigo: &str) -> String {
    codigo.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).map(|c| if c == 'o' { '0' } else { c }).collect()
}

/// Código do aplicativo tem 6 dígitos; o de recuperação, 10 caracteres.
pub fn e_de_recuperacao(codigo: &str) -> bool {
    normalizar(codigo).len() == TAMANHO
}

fn um_codigo() -> String {
    let mut b = [0u8; TAMANHO];
    OsRng.fill_bytes(&mut b);
    // 256 é múltiplo de 32: o resto não enviesa
    let s: String = b.iter().map(|x| ALFABETO[(*x as usize) % 32] as char).collect();
    format!("{}-{}", &s[..5], &s[5..])
}

fn hash(usuario_id: i64, codigo: &str) -> String {
    dados::util::sha256_hex(format!("{usuario_id}:{}", normalizar(codigo)).as_bytes())
}

/// Troca todos os códigos da pessoa por 10 novos e devolve os novos (para mostrar uma vez).
pub async fn substituir(pool: &SqlitePool, usuario_id: i64) -> Result<Vec<String>, sqlx::Error> {
    let codigos: Vec<String> = (0..QUANTIDADE).map(|_| um_codigo()).collect();
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM codigos_recuperacao WHERE usuario_id = ?").bind(usuario_id).execute(&mut *tx).await?;
    for c in &codigos {
        sqlx::query("INSERT INTO codigos_recuperacao (usuario_id, hash) VALUES (?, ?)").bind(usuario_id).bind(hash(usuario_id, c)).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(codigos)
}

/// Gasta um código. `Some(restantes)` se valeu; `None` se não existe ou já foi usado.
pub async fn usar(pool: &SqlitePool, usuario_id: i64, codigo: &str) -> Result<Option<i64>, sqlx::Error> {
    let r = sqlx::query("UPDATE codigos_recuperacao SET usado_em = datetime('now') WHERE usuario_id = ? AND hash = ? AND usado_em IS NULL")
        .bind(usuario_id)
        .bind(hash(usuario_id, codigo))
        .execute(pool)
        .await?;
    if r.rows_affected() == 0 {
        return Ok(None);
    }
    Ok(Some(restantes(pool, usuario_id).await?))
}

pub async fn restantes(pool: &SqlitePool, usuario_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM codigos_recuperacao WHERE usuario_id = ? AND usado_em IS NULL").bind(usuario_id).fetch_one(pool).await
}

pub async fn apagar(pool: &SqlitePool, usuario_id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM codigos_recuperacao WHERE usuario_id = ?").bind(usuario_id).execute(pool).await?;
    Ok(())
}

/// E-mail de segurança para a própria pessoa (uso de código, segundo fator zerado pelo sócio).
pub async fn avisar(pool: &SqlitePool, usuario_id: i64, assunto: &str, corpo: &str) -> Result<(), sqlx::Error> {
    let (email, escritorio): (String, i64) = sqlx::query_as("SELECT email, escritorio_id FROM usuarios WHERE id = ?").bind(usuario_id).fetch_one(pool).await?;
    let corpo = format!("{corpo}\n\nSe não foi você, troque a sua senha e fale com o sócio do escritório.");
    dados::emails::enfileirar(pool, Some(escritorio), Some(usuario_id), "alerta_operacao", &email, assunto, &corpo).await?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn formato_e_normalizacao() {
        let c = um_codigo();
        assert_eq!(c.len(), 11);
        assert_eq!(&c[5..6], "-");
        assert!(c.chars().filter(|x| *x != '-').all(|x| ALFABETO.contains(&(x as u8))));
        assert!(e_de_recuperacao(&c));
        assert!(!e_de_recuperacao("123456"));
        // digitado de qualquer jeito: maiúsculas, espaço, sem traço, "o" no lugar de "0"
        assert_eq!(normalizar(" AB0CD-EFGH2 "), "ab0cdefgh2");
        assert_eq!(normalizar("abocd efgh2"), "ab0cdefgh2");
        let todos: std::collections::HashSet<_> = (0..1000).map(|_| um_codigo()).collect();
        assert_eq!(todos.len(), 1000);
    }
}
