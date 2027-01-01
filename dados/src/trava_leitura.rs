//! Trava dentro do SQLite para as consultas livres da IA.
//!
//! A guarda (`backend::ia::guarda_sql`) lê o texto da consulta e pode ser enganada por uma forma
//! de escrever que ninguém previu. Aqui quem decide é o próprio banco: ao preparar a consulta ele
//! pergunta, tabela por tabela e coluna por coluna, se pode ler. O que não está na lista é negado,
//! escrito de que jeito for. Esta trava não filtra por cliente; isso é trabalho da guarda.

use std::ffi::{CStr, c_char, c_int, c_void};

use libsqlite3_sys as ffi;
use sqlx::sqlite::SqliteConnection;

/// Tabelas e visões que as consultas livres alcançam, direto ou por dentro de uma visão.
const TABELAS: &[&str] = &[
    "clientes",
    "categorias",
    "contas_bancarias",
    "contrapartes",
    "lancamentos",
    "movimentos_bancarios",
    "notas_fiscais",
    "notas_itens",
    "orcamentos",
    "vw_notas_validas",
    "vw_lancamentos",
    "vw_dre_mensal",
    "vw_fluxo_caixa_mensal",
    "vw_titulos_abertos",
];

/// Maior texto que uma consulta pode montar (bytes). Os campos das tabelas acima são curtos.
pub const LIMITE_TEXTO: i32 = 100_000;
/// Mais colunas que uma consulta pode pedir.
pub const LIMITE_COLUNAS: i32 = 200;

/// `fontes` guarda credenciais cifradas: só as colunas que `vw_lancamentos` mostra.
/// O nome vazio é como o SQLite avisa que a tabela entrou na conta sem nenhuma coluna ser lida.
const COLUNAS_DE_FONTES: &[&str] = &["", "id", "tipo", "nome"];

fn pode_ler(tabela: &str, coluna: &str) -> bool {
    let igual = |l: &&str| l.eq_ignore_ascii_case(tabela);
    TABELAS.iter().any(igual)
        || (tabela.eq_ignore_ascii_case("fontes") && COLUNAS_DE_FONTES.iter().any(|c| c.eq_ignore_ascii_case(coluna)))
}

/// SAFETY: o SQLite passa ponteiros nulos ou textos terminados em zero, válidos durante a chamada.
unsafe extern "C" fn autorizar(_: *mut c_void, acao: c_int, a: *const c_char, b: *const c_char, _: *const c_char, _: *const c_char) -> c_int {
    let texto = |p: *const c_char| if p.is_null() { "" } else { unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("?") };
    let pode = match acao {
        ffi::SQLITE_SELECT | ffi::SQLITE_FUNCTION | ffi::SQLITE_TRANSACTION => true,
        ffi::SQLITE_READ => pode_ler(texto(a), texto(b)),
        ffi::SQLITE_PRAGMA => texto(a).eq_ignore_ascii_case("query_only") && texto(b).eq_ignore_ascii_case("ON"),
        _ => false,
    };
    if pode { ffi::SQLITE_OK } else { ffi::SQLITE_DENY }
}

/// Liga a trava na conexão, para o resto da vida dela.
pub async fn ligar(conn: &mut SqliteConnection) -> Result<(), sqlx::Error> {
    let mut trava = conn.lock_handle().await?;
    // SAFETY: a conexão está aberta e travada por nós; a função é estática e não usa dado do chamador.
    let r = unsafe { ffi::sqlite3_set_authorizer(trava.as_raw_handle().as_ptr(), Some(autorizar), std::ptr::null_mut()) };
    if r != ffi::SQLITE_OK {
        return Err(sqlx::Error::Protocol("não consegui ligar a trava de leitura".into()));
    }
    // tetos de memória da consulta: texto de uma célula e colunas por linha
    // SAFETY: mesma conexão aberta e travada acima.
    unsafe {
        ffi::sqlite3_limit(trava.as_raw_handle().as_ptr(), ffi::SQLITE_LIMIT_LENGTH, LIMITE_TEXTO);
        ffi::sqlite3_limit(trava.as_raw_handle().as_ptr(), ffi::SQLITE_LIMIT_COLUMN, LIMITE_COLUNAS);
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    #[tokio::test]
    async fn o_banco_nega_o_que_nao_esta_na_lista() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
        let pool = crate::conectar(&url).await.unwrap();
        let todas: Vec<String> = sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type IN ('table', 'view')").fetch_all(&pool).await.unwrap();
        let leitura = crate::conectar_leitura(&url).await.unwrap();
        let mut abertas = Vec::new();
        for t in &todas {
            for sql in [format!("SELECT * FROM \"{t}\""), format!("SELECT COUNT(*) FROM \"{t}\"")] {
                let ok = sqlx::query(sqlx::AssertSqlSafe(sql.clone())).fetch_all(&leitura).await.is_ok();
                let na_lista = super::TABELAS.contains(&t.as_str());
                assert_eq!(ok, na_lista || (t == "fontes" && sql.contains("COUNT")), "{sql}");
                if ok && na_lista { abertas.push(t.clone()); }
            }
        }
        assert_eq!(abertas.len(), super::TABELAS.len() * 2, "toda tabela da lista existe: {abertas:?}");
        // teto de texto: uma consulta não monta texto de megabytes na memória
        let grande = "SELECT length(replace(replace(replace(replace(replace(replace('a','a','aaaaaaaaaa'),'a','aaaaaaaaaa'),'a','aaaaaaaaaa'),'a','aaaaaaaaaa'),'a','aaaaaaaaaa'),'a','aaaaaaaaaa'))";
        let e = sqlx::query_scalar::<_, i64>(grande).fetch_one(&leitura).await.unwrap_err();
        assert!(e.to_string().contains("too big"), "{e}");
        assert_eq!(sqlx::query_scalar::<_, i64>("SELECT length(replace(replace('a','a','aaaaaaaaaa'),'a','aaaaaaaaaa'))").fetch_one(&leitura).await.unwrap(), 100);
        let colunas = (0..=super::LIMITE_COLUNAS).map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
        assert!(sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {colunas}"))).fetch_all(&leitura).await.is_err(), "colunas demais");
        for sql in ["SELECT 1 IN usuarios", "SELECT name FROM sqlite_master", "SELECT name FROM pragma_table_info('usuarios')",
                    "SELECT config_cifrada FROM fontes", "SELECT rowid FROM usuarios", "PRAGMA query_only = OFF", "ATTACH ':memory:' AS x", "PRAGMA table_info(usuarios)"] {
            assert!(sqlx::query(sql).fetch_all(&leitura).await.is_err(), "{sql}");
        }
    }
}
