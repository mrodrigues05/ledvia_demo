//! Guarda do SQL gerado pela IA.
//!
//! 1. Faz o parse (dialeto SQLite) e exige exatamente UM comando SELECT/WITH.
//! 2. Só permite tabelas/views da lista branca (camada padronizada + analítica).
//! 3. Só permite funções de uma lista simples (nada de load_extension, pragma_*...).
//! 4. Com cliente definido, REESCREVE toda referência a tabela num subselect
//!    filtrado pelo cliente — o modelo não lê dados de outro cliente nem se
//!    esquecer o filtro.
//! 5. Renomeia toda CTE com um prefixo que nenhuma tabela tem. Uma referência é
//!    sempre uma de duas coisas: tabela permitida e filtrada, ou CTE renomeada.
//!    Quem batiza uma CTE com nome de tabela para furar a lista não alcança a
//!    tabela: o banco procura o nome com prefixo e falha.
//! 6. Recusa tabela citada fora do FROM (`x IN tabela`), onde o filtro não chega.
//! 7. A conexão tem outra trava, dentro do banco (`dados::trava_leitura`).
//! 8. Limita o resultado (LIMIT) e a execução acontece num pool somente
//!    leitura, com `query_only`, dentro de uma transação desfeita e com timeout.

use std::collections::HashSet;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use serde::Serialize;
use sqlparser::ast::{Expr, Ident, ObjectName, Query, SetExpr, Statement, TableAlias, TableFactor, Visit, VisitMut, Visitor, VisitorMut};
use sqlparser::dialect::SQLiteDialect;
use sqlparser::parser::Parser;
use sqlx::{Column, Row, SqlitePool, TypeInfo, ValueRef};

/// Tabelas e views que a IA pode consultar.
pub const TABELAS_PERMITIDAS: &[&str] = &[
    "clientes",
    "categorias",
    "contas_bancarias",
    "contrapartes",
    "lancamentos",
    "movimentos_bancarios",
    "notas_fiscais",
    "notas_itens",
    "vw_notas_validas",
    "orcamentos",
    "vw_lancamentos",
    "vw_dre_mensal",
    "vw_fluxo_caixa_mensal",
    "vw_titulos_abertos",
];

const FUNCOES_PERMITIDAS: &[&str] = &[
    "count", "sum", "avg", "min", "max", "total", "round", "abs", "coalesce", "ifnull", "nullif", "iif",
    "substr", "substring", "strftime", "date", "datetime", "julianday", "upper", "lower", "trim", "ltrim",
    "rtrim", "length", "replace", "instr", "group_concat", "cast", "like",
];

pub const LIMITE_LINHAS: usize = 200;
const LIMITE_TEMPO: Duration = Duration::from_secs(8);
/// Teto do resultado inteiro (texto das células somado). Passou, o resto fica de fora (`truncado`).
pub const LIMITE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ErroSql {
    #[error("SQL inválido: {0}")]
    Sintaxe(String),
    #[error("{0}")]
    Proibido(String),
}

/// Prefixo das CTEs no SQL executado. Nenhuma tabela ou view do banco começa assim (há teste).
const PREFIXO_CTE: &str = "cte__";

fn cte_renomeada(nome: &str) -> Ident {
    Ident::with_quote('"', format!("{PREFIXO_CTE}{nome}"))
}

/// Só SELECT, VALUES e a união deles. `TABLE x`, por exemplo, lê uma tabela sem passar pelo FROM.
fn corpo_permitido(e: &SetExpr) -> bool {
    match e {
        SetExpr::Select(s) => s.into.is_none(),
        SetExpr::SetOperation { left, right, .. } => corpo_permitido(left) && corpo_permitido(right),
        SetExpr::Query(_) | SetExpr::Values(_) => true,
        _ => false,
    }
}

fn proibido<T>(msg: impl Into<String>) -> Result<T, ErroSql> {
    Err(ErroSql::Proibido(msg.into()))
}

/// Coleta nomes de CTE e valida funções / formas proibidas.
struct Inspetor {
    ctes: HashSet<String>,
    /// Nomes de tabela vistos em qualquer lugar, menos os vistos no FROM. Tem de dar zero:
    /// `x IN tabela` cita uma tabela fora do FROM, onde o escopo por cliente não chega.
    fora_do_from: i64,
}

impl Visitor for Inspetor {
    type Break = ErroSql;

    fn pre_visit_query(&mut self, q: &Query) -> ControlFlow<ErroSql> {
        if let Some(with) = &q.with {
            if with.recursive {
                return ControlFlow::Break(ErroSql::Proibido("WITH RECURSIVE não é permitido".into()));
            }
            for cte in &with.cte_tables {
                let nome = cte.alias.name.value.to_lowercase();
                if TABELAS_PERMITIDAS.contains(&nome.as_str()) {
                    return ControlFlow::Break(ErroSql::Proibido(format!(
                        "a CTE '{nome}' tem o nome de uma tabela; use outro nome"
                    )));
                }
                self.ctes.insert(nome);
            }
        }
        if !corpo_permitido(&q.body) {
            return ControlFlow::Break(ErroSql::Proibido("forma de consulta não permitida; use SELECT simples".into()));
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_relation(&mut self, _: &ObjectName) -> ControlFlow<ErroSql> {
        self.fora_do_from += 1;
        ControlFlow::Continue(())
    }

    fn pre_visit_table_factor(&mut self, tf: &TableFactor) -> ControlFlow<ErroSql> {
        if let TableFactor::Table { .. } = tf {
            self.fora_do_from -= 1;
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_expr(&mut self, e: &Expr) -> ControlFlow<ErroSql> {
        if let Expr::Function(f) = e {
            let nome = f.name.to_string().to_lowercase();
            if !FUNCOES_PERMITIDAS.contains(&nome.as_str()) {
                return ControlFlow::Break(ErroSql::Proibido(format!("função não permitida: {nome}")));
            }
        }
        ControlFlow::Continue(())
    }
}

/// Valida as tabelas e aplica o escopo por cliente.
struct Escopo<'a> {
    ctes: &'a HashSet<String>,
    /// None = sem filtro (uso interno); Some = só estes clientes.
    clientes: Option<&'a [i64]>,
}

impl VisitorMut for Escopo<'_> {
    type Break = ErroSql;

    fn post_visit_query(&mut self, q: &mut Query) -> ControlFlow<ErroSql> {
        for cte in q.with.iter_mut().flat_map(|w| &mut w.cte_tables) {
            cte.alias.name = cte_renomeada(&cte.alias.name.value.to_lowercase());
        }
        ControlFlow::Continue(())
    }

    // pós-visita: o nó novo (subselect) não é revisitado, evitando reescrita em laço
    fn post_visit_table_factor(&mut self, tf: &mut TableFactor) -> ControlFlow<ErroSql> {
        match tf {
            TableFactor::Table { name, alias, args, .. } => {
                if args.is_some() {
                    return ControlFlow::Break(ErroSql::Proibido("funções de tabela não são permitidas".into()));
                }
                let [parte] = name.0.as_slice() else {
                    return ControlFlow::Break(ErroSql::Proibido(format!(
                        "use só o nome da tabela, sem esquema: {name}"
                    )));
                };
                let Some(original) = parte.as_ident().cloned() else {
                    return ControlFlow::Break(ErroSql::Proibido("nome de tabela não permitido".into()));
                };
                let tabela = original.value.to_lowercase();
                if self.ctes.contains(&tabela) {
                    // o apelido mantém `r.valor` valendo; se a CTE não estiver no alcance, o banco dá erro
                    *name = ObjectName::from(vec![cte_renomeada(&tabela)]);
                    if alias.is_none() {
                        *alias = Some(TableAlias { explicit: true, name: original, columns: vec![], at: None });
                    }
                    return ControlFlow::Continue(());
                }
                if !TABELAS_PERMITIDAS.contains(&tabela.as_str()) {
                    return ControlFlow::Break(ErroSql::Proibido(format!(
                        "tabela não permitida: {tabela}. Disponíveis: {}",
                        TABELAS_PERMITIDAS.join(", ")
                    )));
                }
                let Some(clientes) = self.clientes else { return ControlFlow::Continue(()) };
                let coluna = if tabela == "clientes" { "id" } else { "cliente_id" };
                let filtro = match clientes {
                    [] => "0".to_string(),
                    [um] => format!("{coluna} = {um}"),
                    varios => format!("{coluna} IN ({})", varios.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")),
                };
                let sql = format!("SELECT * FROM (SELECT * FROM {tabela} WHERE {filtro}) AS {tabela}");
                let novo = match Parser::parse_sql(&SQLiteDialect {}, &sql) {
                    Ok(mut stmts) => match stmts.pop() {
                        Some(Statement::Query(q)) => match *q.body {
                            SetExpr::Select(s) => s.from.into_iter().next().map(|t| t.relation),
                            _ => None,
                        },
                        _ => None,
                    },
                    Err(_) => None,
                };
                let Some(mut novo) = novo else {
                    return ControlFlow::Break(ErroSql::Proibido("falha interna ao aplicar o escopo".into()));
                };
                if let (Some(original), TableFactor::Derived { alias: a, .. }) = (alias.clone(), &mut novo) {
                    *a = Some(original);
                }
                *tf = novo;
                ControlFlow::Continue(())
            }
            TableFactor::Derived { lateral, .. } if *lateral => {
                ControlFlow::Break(ErroSql::Proibido("LATERAL não é permitido".into()))
            }
            TableFactor::Derived { .. } | TableFactor::NestedJoin { .. } => ControlFlow::Continue(()),
            _ => ControlFlow::Break(ErroSql::Proibido("forma de FROM não permitida".into())),
        }
    }
}

/// Valida e reescreve. Devolve o SQL final (com LIMIT) a executar.
pub fn preparar(sql: &str, cliente_id: Option<i64>) -> Result<String, ErroSql> {
    let um = cliente_id.map(|c| [c]);
    preparar_escopo(sql, um.as_ref().map(|c| c.as_slice()))
}

/// Valida e reescreve restringindo a um conjunto de clientes (`None` = sem filtro).
pub fn preparar_escopo(sql: &str, clientes: Option<&[i64]>) -> Result<String, ErroSql> {
    let sql = sql.trim().trim_end_matches(';').trim();
    if sql.is_empty() {
        return Err(ErroSql::Sintaxe("consulta vazia".into()));
    }
    let mut stmts = Parser::parse_sql(&SQLiteDialect {}, sql).map_err(|e| ErroSql::Sintaxe(e.to_string()))?;
    if stmts.len() != 1 {
        return proibido("envie exatamente um comando SQL");
    }
    let mut stmt = stmts.pop().expect("um comando");
    if !matches!(stmt, Statement::Query(_)) {
        return proibido("só consultas SELECT (ou WITH ... SELECT) são permitidas");
    }
    let mut inspetor = Inspetor { ctes: HashSet::new(), fora_do_from: 0 };
    if let ControlFlow::Break(e) = stmt.visit(&mut inspetor) {
        return Err(e);
    }
    if inspetor.fora_do_from != 0 {
        return proibido("cite tabelas só no FROM; em vez de `x IN tabela`, use `x IN (SELECT coluna FROM tabela)`");
    }
    let mut escopo = Escopo { ctes: &inspetor.ctes, clientes };
    if let ControlFlow::Break(e) = VisitMut::visit(&mut stmt, &mut escopo) {
        return Err(e);
    }
    Ok(format!("SELECT * FROM ({stmt}) AS resultado LIMIT {}", LIMITE_LINHAS + 1))
}

#[derive(Debug, Clone, Serialize)]
pub struct ResultadoSql {
    pub sql: String,
    pub colunas: Vec<String>,
    pub linhas: Vec<Vec<serde_json::Value>>,
    pub truncado: bool,
}

/// Valida, aplica o escopo e executa no pool somente leitura.
pub async fn executar(pool_leitura: &SqlitePool, sql: &str, clientes: &[i64]) -> Result<ResultadoSql, String> {
    let final_sql = preparar_escopo(sql, Some(clientes)).map_err(|e| e.to_string())?;
    let consulta = async {
        let mut conn = pool_leitura.acquire().await?;
        sqlx::query("PRAGMA query_only = ON").execute(&mut *conn).await?;
        // Interrompe a consulta DENTRO do SQLite ao passar do prazo; um timeout só
        // do lado async deixaria a conexão ocupada executando em segundo plano.
        let prazo = Instant::now() + LIMITE_TEMPO;
        conn.lock_handle().await?.set_progress_handler(10_000, move || Instant::now() < prazo);
        sqlx::query("BEGIN").execute(&mut *conn).await?;
        // linha a linha, parando no teto de linhas ou de bytes: o resultado nunca fica inteiro na memória
        let lidas = async {
            use futures::TryStreamExt;
            let mut colunas: Vec<String> = Vec::new();
            let mut linhas: Vec<Vec<serde_json::Value>> = Vec::new();
            let (mut bytes, mut truncado) = (0usize, false);
            let mut fluxo = sqlx::query(sqlx::AssertSqlSafe(final_sql.clone())).fetch(&mut *conn);
            while let Some(r) = fluxo.try_next().await? {
                if colunas.is_empty() {
                    colunas = r.columns().iter().map(|c| c.name().to_string()).collect();
                }
                let linha: Vec<serde_json::Value> = (0..r.len()).map(|i| valor_json(&r, i)).collect();
                bytes += linha.iter().map(|v| v.as_str().map_or(8, str::len)).sum::<usize>();
                if linhas.len() == LIMITE_LINHAS || bytes > LIMITE_BYTES {
                    truncado = true;
                    break;
                }
                linhas.push(linha);
            }
            Ok::<_, sqlx::Error>((colunas, linhas, truncado))
        }
        .await;
        sqlx::query("ROLLBACK").execute(&mut *conn).await.ok();
        conn.lock_handle().await?.remove_progress_handler();
        lidas
    };
    let (colunas, linhas, truncado) = tokio::time::timeout(LIMITE_TEMPO + Duration::from_secs(2), consulta)
        .await
        .map_err(|_| "a consulta excedeu o tempo limite; simplifique-a".to_string())?
        .map_err(|e| {
            if e.to_string().contains("interrupt") {
                "a consulta excedeu o tempo limite de 8 segundos; simplifique-a".to_string()
            } else if e.to_string().contains("too big") {
                "a consulta gera um texto grande demais; peça menos colunas ou resuma".to_string()
            } else {
                format!("erro ao executar o SQL: {e}")
            }
        })?;
    Ok(ResultadoSql { sql: final_sql, colunas, linhas, truncado })
}

fn valor_json(r: &sqlx::sqlite::SqliteRow, i: usize) -> serde_json::Value {
    let Ok(bruto) = r.try_get_raw(i) else { return serde_json::Value::Null };
    if bruto.is_null() {
        return serde_json::Value::Null;
    }
    let tipo = bruto.type_info().name().to_uppercase();
    match tipo.as_str() {
        "INTEGER" | "BOOLEAN" => r.try_get::<i64, _>(i).map(Into::into).unwrap_or(serde_json::Value::Null),
        "REAL" | "NUMERIC" => r.try_get::<f64, _>(i).map(Into::into).unwrap_or(serde_json::Value::Null),
        "BLOB" => serde_json::Value::String("<binário>".into()),
        _ => r.try_get::<String, _>(i).map(Into::into).unwrap_or(serde_json::Value::Null),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn rejeita(sql: &str) {
        assert!(preparar(sql, Some(1)).is_err(), "deveria rejeitar: {sql}");
        assert!(preparar(sql, None).is_err(), "deveria rejeitar (sem cliente): {sql}");
    }

    #[test]
    fn rejeita_escrita_e_comandos_perigosos() {
        rejeita("DELETE FROM lancamentos");
        rejeita("UPDATE lancamentos SET valor = 0");
        rejeita("INSERT INTO clientes (nome) VALUES ('x')");
        rejeita("DROP TABLE lancamentos");
        rejeita("SELECT 1; DELETE FROM lancamentos");
        rejeita("SELECT * FROM lancamentos; SELECT * FROM clientes");
        rejeita("ATTACH DATABASE '/tmp/x.db' AS x");
        rejeita("PRAGMA table_info(lancamentos)");
        rejeita("SELECT * FROM pragma_table_info('lancamentos')");
        rejeita("SELECT load_extension('x')");
        rejeita("SELECT * FROM sqlite_master");
        rejeita("SELECT * FROM fontes"); // tem credenciais cifradas
        rejeita("SELECT * FROM registros_brutos");
        rejeita("SELECT * FROM main.lancamentos");
        rejeita("WITH lancamentos AS (SELECT 1) SELECT * FROM lancamentos");
        rejeita("VACUUM");
        rejeita("SELECT 1 IN clientes");
        rejeita("SELECT (3, NULL) NOT IN clientes AS r");
        rejeita("SELECT (3, NULL) IN main.usuarios");
        rejeita("SELECT id FROM clientes ORDER BY (id, 1) IN usuarios");
        rejeita("WITH r AS (SELECT 1 AS x) SELECT 1 IN r");
        rejeita("SELECT 1 IN pragma_table_info('usuarios')");
        rejeita("WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r) SELECT * FROM r");
        rejeita("SELECT printf('%.*c', 1000000000, 'x')");
        rejeita("");
    }

    #[test]
    fn aceita_consultas_simples() {
        let s = preparar("SELECT competencia, SUM(valor) FROM vw_lancamentos GROUP BY 1;", None).unwrap();
        assert!(s.ends_with("LIMIT 201"));
        assert!(!s.contains("cliente_id ="));
    }

    #[test]
    fn escopo_por_cliente_reescreve_tabelas() {
        let s = preparar("SELECT SUM(valor) FROM lancamentos WHERE tipo = 'receita'", Some(3)).unwrap();
        assert!(s.contains("(SELECT * FROM lancamentos WHERE cliente_id = 3) AS lancamentos"), "{s}");
    }

    #[test]
    fn escopo_com_alias_join_cte_e_subconsulta() {
        let s = preparar(
            "WITH r AS (SELECT l.contraparte_id, SUM(l.valor) v FROM lancamentos l WHERE l.tipo = 'receita' GROUP BY 1)
             SELECT c.nome, r.v FROM r JOIN contrapartes c ON c.id = r.contraparte_id
             WHERE r.v > (SELECT AVG(valor) FROM lancamentos) ORDER BY r.v DESC",
            Some(7),
        )
        .unwrap();
        assert!(s.contains("(SELECT * FROM lancamentos WHERE cliente_id = 7) l"), "{s}");
        assert!(s.contains("(SELECT * FROM contrapartes WHERE cliente_id = 7) c"), "{s}");
        assert_eq!(s.matches("cliente_id = 7").count(), 3, "{s}");
        // a CTE não é reescrita como tabela
        assert!(s.contains("WITH \"cte__r\" AS") && s.contains("FROM \"cte__r\" AS r"), "{s}");
        // clientes filtra por id
        let s = preparar("SELECT nome FROM clientes", Some(7)).unwrap();
        assert!(s.contains("WHERE id = 7"), "{s}");
    }

    #[tokio::test]
    async fn executa_com_escopo_real() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}?mode=rwc", dir.path().join("g.db").display());
        let pool = dados::conectar(&url).await.unwrap();
        for (nome, cnpj) in [("A", "1"), ("B", "2")] {
            sqlx::query("INSERT INTO clientes (nome, cnpj) VALUES (?, ?)").bind(nome).bind(cnpj).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO fontes (cliente_id, tipo, nome) VALUES (1, 'planilha', 'p'), (2, 'planilha', 'p')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO lancamentos (cliente_id, tipo, valor, data_competencia, status, fonte_id, id_externo)
             VALUES (1, 'receita', 100, '2026-11-01', 'quitado', 1, 'a'), (2, 'receita', 999, '2026-11-01', 'quitado', 2, 'b')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let leitura = dados::conectar_leitura(&url).await.unwrap();
        let r = executar(&leitura, "SELECT SUM(valor) AS total FROM lancamentos", &[1]).await.unwrap();
        assert_eq!(r.colunas, vec!["total"]);
        assert_eq!(r.linhas[0][0], serde_json::json!(100.0));
        let r = executar(&leitura, "SELECT SUM(valor) AS total FROM vw_lancamentos", &[1, 2]).await.unwrap();
        assert_eq!(r.linhas[0][0], serde_json::json!(1099.0));
        assert!(executar(&leitura, "DELETE FROM lancamentos", &[1]).await.is_err());
        // a trava do banco e a lista da guarda têm de combinar
        for t in TABELAS_PERMITIDAS {
            executar(&leitura, &format!("SELECT * FROM {t}"), &[1]).await.unwrap_or_else(|e| panic!("{t}: {e}"));
        }
        // texto grande demais numa célula: recusado pelo banco, sem subir a memória
        let r9 = (0..9).fold("'a'".to_string(), |x, _| format!("replace({x},'a','aaaaaaaaaa')"));
        let e = executar(&leitura, &format!("SELECT length({r9}) AS n FROM lancamentos"), &[1]).await.unwrap_err();
        assert!(e.contains("grande demais"), "{e}");
        // o resultado inteiro tem teto: linhas de 50 KB param antes de 2 MB, marcadas como truncadas
        for i in 0..60 {
            sqlx::query("INSERT INTO lancamentos (cliente_id, tipo, valor, data_competencia, status, fonte_id, id_externo) VALUES (1, 'receita', 1, '2026-11-02', 'quitado', 1, ?)")
                .bind(format!("x{i}"))
                .execute(&pool)
                .await
                .unwrap();
        }
        let r4 = (0..4).fold("'a'".to_string(), |x, _| format!("replace({x},'a','aaaaaaaaaa')"));
        let r = executar(&leitura, &format!("SELECT {r4} || {r4} || {r4} || {r4} || {r4} AS t FROM lancamentos"), &[1]).await.unwrap();
        assert!(r.truncado && r.linhas.len() < 45, "{} linhas", r.linhas.len());
        assert!(r.linhas.iter().map(|l| l[0].as_str().unwrap().len()).sum::<usize>() <= LIMITE_BYTES);
        // com a guarda fora do caminho, o banco nega
        for sql in ["SELECT email FROM usuarios", "SELECT config_cifrada FROM fontes", "SELECT 1 IN usuarios"] {
            assert!(sqlx::query(sql).fetch_all(&leitura).await.is_err(), "{sql}");
        }
    }

    /// O nome de uma CTE nunca libera a tabela de mesmo nome, em nenhum alcance.
    #[tokio::test]
    async fn cte_com_nome_de_tabela_nao_fura_o_escopo() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}?mode=rwc", dir.path().join("g.db").display());
        let pool = dados::conectar(&url).await.unwrap();
        sqlx::query("INSERT INTO escritorios (id, nome) VALUES (91, 'Um'), (92, 'Outro')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (92, 'Zé', 'segredo@outro.com', 'hash-secreto', 'socio')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO clientes (id, nome, escritorio_id) VALUES (1, 'A', 91), (2, 'segredo B', 92)").execute(&pool).await.unwrap();
        let prefixo: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE lower(name) LIKE 'cte\\_\\_%' ESCAPE '\\'").fetch_one(&pool).await.unwrap();
        assert_eq!(prefixo, 0);
        let leitura = dados::conectar_leitura(&url).await.unwrap();
        for sql in [
            "SELECT u.email, u.senha_hash FROM usuarios u, (WITH usuarios AS (SELECT 1 AS x) SELECT x FROM usuarios) t",
            "SELECT * FROM usuarios WHERE 1 IN (WITH usuarios AS (SELECT 1 AS x) SELECT x FROM usuarios)",
            "SELECT * FROM \"usuarios\" WHERE 1 IN (WITH USUARIOS AS (SELECT 1 AS x) SELECT x FROM [Usuarios])",
            "WITH usuarios AS (SELECT * FROM usuarios) SELECT * FROM usuarios",
            "SELECT (WITH usuarios AS (SELECT 1 AS x) SELECT x FROM usuarios) AS n, (SELECT group_concat(email) FROM usuarios) AS e",
            "SELECT email FROM usuarios UNION ALL SELECT x FROM (WITH usuarios AS (SELECT 'a' AS x) SELECT x FROM usuarios)",
            "SELECT * FROM sqlite_master WHERE 1 IN (WITH sqlite_master AS (SELECT 1 AS x) SELECT x FROM sqlite_master)",
            "SELECT c.nome FROM clientes c, (WITH clientes AS (SELECT 1 AS x) SELECT x FROM clientes) t",
            "SELECT * FROM (TABLE usuarios)",
            "TABLE usuarios",
            "SELECT 1 WHERE 'segredo@outro.com' IN usuarios",
        ] {
            let r = executar(&leitura, sql, &[1]).await;
            // recusar é o normal; se algo passar, não pode trazer nada do outro escritório
            let texto = r.as_ref().map(|r| serde_json::to_string(&r.linhas).unwrap()).unwrap_or_default();
            assert!(!texto.contains("outro.com") && !texto.contains("hash") && !texto.contains("segredo") && !texto.contains("CREATE TABLE"), "{sql}: {texto}");
            assert!(r.is_err(), "deveria falhar: {sql}");
        }
        // aqui o nome é mesmo o da CTE, declarada depois: responde a CTE, não a tabela
        let r = executar(&leitura, "WITH a AS (SELECT * FROM usuarios), usuarios AS (SELECT 1 AS x) SELECT * FROM a", &[1]).await.unwrap();
        assert_eq!(r.linhas, vec![vec![serde_json::json!(1)]]);
        // CTE de verdade continua valendo, também dentro de subconsulta, com e sem apelido
        for sql in [
            "WITH r AS (SELECT id, nome FROM clientes) SELECT r.nome FROM r",
            "WITH r AS (SELECT id, nome FROM clientes), Z AS (SELECT * FROM R) SELECT x.nome FROM z x JOIN r ON r.id = x.id",
            "SELECT t.nome FROM (WITH r AS (SELECT nome FROM clientes) SELECT * FROM r) t",
        ] {
            let r = executar(&leitura, sql, &[1]).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
            assert_eq!(r.linhas, vec![vec![serde_json::json!("A")]], "{sql}");
        }
    }

    #[test]
    fn escopo_do_escritorio_restringe_aos_clientes_dele() {
        let s = preparar_escopo("SELECT c.nome, SUM(l.valor) FROM clientes c JOIN lancamentos l ON l.cliente_id = c.id GROUP BY 1", Some(&[2, 5])).unwrap();
        assert!(s.contains("WHERE id IN (2, 5)"), "{s}");
        assert!(s.contains("WHERE cliente_id IN (2, 5)"), "{s}");
        let vazio = preparar_escopo("SELECT * FROM lancamentos", Some(&[])).unwrap();
        assert!(vazio.contains("WHERE 0"), "{vazio}");
    }
}
