//! LGPD: exportar e excluir todos os dados de uma empresa.
//!
//! - [`inventario`] diz o destino de cada tabela do banco, com o motivo. Um teste lê o esquema
//!   real e falha quando falta uma.
//! - [`exportar`] monta um `.zip` com as tabelas em JSON, os arquivos originais e os anexos, sem
//!   segredos (credenciais, hashes de senha, segundo fator, links).
//! - [`excluir`] apaga a empresa. O que é só dela sai em cascata; o que é do escritório inteiro
//!   (conversas sem empresa escolhida, lotes, preparos, importações, e-mails) perde a parte dela.
//!
//! O que fica depois de excluir: na auditoria, quem fez, quando, qual ação e o número interno da
//! empresa; em `uso_ia` e no piloto, contagens sem a empresa. Nada disso tem nome, CNPJ ou valor.
//! Texto de OUTRA empresa que cite esta (um lançamento contra ela, por exemplo) é dado da outra
//! e não é tocado.

mod exportacao;
pub mod inventario;
mod mencao;

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;
use sqlx::{Sqlite, SqliteConnection, SqlitePool, Transaction};

use crate::armazem::{Armazem, ErroArmazem};
use mencao::Procurada;

#[derive(Debug, thiserror::Error)]
pub enum ErroLgpd {
    /// Não dá para fazer agora; a mensagem diz o que esperar.
    #[error("{0}")]
    Ocupado(&'static str),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
    #[error(transparent)]
    Armazem(#[from] ErroArmazem),
    #[error("arquivo exportado: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("arquivo exportado: {0}")]
    Escrita(#[from] std::io::Error),
    #[error("exportação interrompida")]
    Interrompida,
}

/// Arquivo original que alimenta esta empresa e também outra.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ArquivoComum {
    pub id: i64,
    pub nome: String,
    /// As outras empresas, por nome.
    pub outras: Vec<String>,
}

async fn arquivos_comuns(conn: &mut SqliteConnection, cliente_id: i64) -> Result<Vec<ArquivoComum>, sqlx::Error> {
    let linhas: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT a.id, a.nome, c.nome FROM arquivo_clientes meu
         JOIN arquivo_clientes seu ON seu.arquivo_id = meu.arquivo_id AND seu.cliente_id <> meu.cliente_id
         JOIN arquivos_enviados a ON a.id = meu.arquivo_id JOIN clientes c ON c.id = seu.cliente_id
         WHERE meu.cliente_id = ? ORDER BY a.id, c.nome",
    )
    .bind(cliente_id)
    .fetch_all(conn)
    .await?;
    let mut saida: Vec<ArquivoComum> = Vec::new();
    for (id, nome, outra) in linhas {
        match saida.last_mut() {
            Some(u) if u.id == id => u.outras.push(outra),
            _ => saida.push(ArquivoComum { id, nome, outras: vec![outra] }),
        }
    }
    Ok(saida)
}

/// O que o sócio precisa saber antes de excluir: arquivos que saem e também são de outra empresa.
pub async fn antes_de_excluir(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<ArquivoComum>, sqlx::Error> {
    arquivos_comuns(&mut *pool.acquire().await?, cliente_id).await
}

/// O `.zip` com tudo da empresa, num arquivo temporário que o sistema apaga ao fechar.
pub async fn exportar(pool: &SqlitePool, armazem: &Armazem, cliente_id: i64) -> Result<std::fs::File, ErroLgpd> {
    let (pool, armazem) = (pool.clone(), armazem.clone());
    let tokio = tokio::runtime::Handle::current();
    // comprimir ocupa a thread: roda fora das que atendem o site
    tokio::task::spawn_blocking(move || tokio.block_on(exportacao::montar(&pool, &armazem, cliente_id))).await.map_err(|_| ErroLgpd::Interrompida)?
}

/// Exclui a empresa e tudo dela, no banco e no armazenamento de arquivos (o que falhar ali sai na
/// limpeza de órfãos ao iniciar o servidor).
pub async fn excluir(pool: &SqlitePool, armazem: &Armazem, cliente_id: i64) -> Result<(), ErroLgpd> {
    let shas = {
        let mut conn = pool.acquire().await?;
        // zera no disco o espaço das linhas apagadas, só durante esta exclusão
        sqlx::query("PRAGMA secure_delete = ON").execute(&mut *conn).await?;
        let r = excluir_do_banco(&mut conn, cliente_id).await;
        sqlx::query("PRAGMA secure_delete = OFF").execute(&mut *conn).await?;
        r?
    };
    if let Err(e) = crate::memoria_leitura::apagar_sem_uso(pool, armazem, &shas).await {
        tracing::error!(cliente_id, erro = %e, "arquivos da empresa excluída não saíram do armazenamento; a limpeza ao iniciar tenta de novo");
    }
    Ok(())
}

/// Os nomes e CNPJs que a empresa teve, até onde o banco sabe.
async fn identidades(tx: &mut Transaction<'_, Sqlite>, cliente_id: i64, escritorio: Option<i64>, nome: String, cnpj: Option<String>) -> Result<Procurada, sqlx::Error> {
    let mut nomes = BTreeSet::from([nome]);
    let mut documentos: BTreeSet<String> = cnpj.into_iter().collect();
    // trocas de cadastro: "nome: X → Y; CNPJ: a → b" (`cadastro::detalhar`)
    let trocas: Vec<String> = sqlx::query_scalar("SELECT detalhe FROM auditoria WHERE cliente_id = ? AND detalhe LIKE '%→%'").bind(cliente_id).fetch_all(&mut **tx).await?;
    for t in trocas.iter().flat_map(|t| t.split("; ")) {
        let (alvo, valores) = match (t.strip_prefix("nome: "), t.strip_prefix("CNPJ: ")) {
            (Some(v), _) => (&mut nomes, v),
            (_, Some(v)) => (&mut documentos, v),
            _ => continue,
        };
        alvo.extend(valores.split(" → ").filter(|v| *v != "não informado").map(str::to_string));
    }
    // nome que a planilha usava e nome da época de cada lote
    let usados: Vec<String> = sqlx::query_scalar(
        "SELECT json_extract(j.value, '$.nome') FROM lotes_fechamento l, json_each(CASE WHEN json_valid(l.detalhes) THEN l.detalhes ELSE '[]' END) j
           WHERE l.escritorio_id = ?2 AND j.type = 'object' AND json_extract(j.value, '$.cliente_id') = ?1 AND json_type(j.value, '$.nome') = 'text'
         UNION
         SELECT json_extract(j.value, '$.nome') FROM importacoes i, json_each(CASE WHEN json_valid(i.resultado) THEN i.resultado ELSE '{}' END, '$.empresas') j
           WHERE i.escritorio_id = ?2 AND j.type = 'object' AND json_extract(j.value, '$.cliente_id') = ?1 AND json_type(j.value, '$.nome') = 'text'",
    )
    .bind(cliente_id)
    .bind(escritorio)
    .fetch_all(&mut **tx)
    .await?;
    nomes.extend(usados);
    let outras: Vec<String> = sqlx::query_scalar("SELECT nome FROM clientes WHERE escritorio_id = ? AND id <> ?").bind(escritorio).bind(cliente_id).fetch_all(&mut **tx).await?;
    // um nome que hoje é de outra empresa não serve para procurar esta
    nomes.retain(|n| !outras.contains(n));
    let v = |s: BTreeSet<String>| s.into_iter().collect::<Vec<_>>();
    Ok(Procurada::nova(&v(nomes), &v(documentos), &outras))
}

/// Chaves estrangeiras sem índice para tabelas de muitas linhas. A cada linha apagada o SQLite
/// procura quem aponta para ela; sem índice, lê a tabela inteira de novo (com 120 mil registros,
/// não tinha acabado em 4 minutos, com a escrita travada). O índice existe só dentro da transação da exclusão:
/// permanente, custaria em toda importação de todas as empresas.
const APOIO: &[(&str, &str)] = &[
    ("registros_brutos", "ingestao_id"),
    ("exclusoes_origem", "ingestao_id"),
    ("lancamentos", "categoria_id"),
    ("lancamentos", "bruto_id"),
    ("lancamentos", "contraparte_id"),
    ("movimentos_bancarios", "bruto_id"),
    ("notas_fiscais", "bruto_id"),
    ("notas_fiscais", "contraparte_id"),
    ("contrapartes", "bruto_id"),
    ("categorias", "bruto_id"),
    ("contas_bancarias", "bruto_id"),
    ("conciliacoes_rejeitadas", "lancamento_id"),
    ("duplicidades", "outro_id"),
    ("ajustes_contabeis", "lancamento_id"),
    ("ajustes_contabeis", "movimento_id"),
];

/// Apaga do banco e devolve os sha256 dos arquivos que saíram.
async fn excluir_do_banco(conn: &mut SqliteConnection, cliente_id: i64) -> Result<Vec<String>, ErroLgpd> {
    use sqlx::Connection;
    // já começa como escrita: nada muda entre o que se lê aqui e o que se apaga
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
    let Some((nome, cnpj, escritorio)): Option<(String, Option<String>, Option<i64>)> =
        sqlx::query_as("SELECT nome, cnpj, escritorio_id FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(&mut *tx).await?
    else {
        return Ok(vec![]);
    };
    let p = identidades(&mut tx, cliente_id, escritorio, nome, cnpj).await?;

    let importacoes = importacoes_dela(&mut tx, cliente_id, escritorio, &p).await?;
    let arquivos = arquivos_dela(&mut tx, cliente_id, escritorio, &importacoes, &p).await?;
    let (importacoes, arquivos) = (serde_json::json!(importacoes).to_string(), serde_json::json!(arquivos).to_string());
    // uma leitura ou gravação no meio recriaria a empresa depois de apagada
    let andamento: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM importacoes WHERE estado IN ('lendo', 'gravando')
            AND (id IN (SELECT value FROM json_each(?1)) OR arquivo_id IN (SELECT value FROM json_each(?2))))",
    )
    .bind(&importacoes)
    .bind(&arquivos)
    .fetch_one(&mut *tx)
    .await?;
    if andamento {
        return Err(ErroLgpd::Ocupado("há uma importação em andamento com dados desta empresa; espere terminar e exclua de novo"));
    }

    // pessoas da empresa: o e-mail delas sai da auditoria e os avisos de conta saem inteiros
    sqlx::query("UPDATE auditoria SET usuario_email = 'pessoa da empresa excluída' WHERE usuario_id IN (SELECT id FROM usuarios WHERE cliente_id = ?)")
        .bind(cliente_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM emails_sistema WHERE usuario_id IN (SELECT id FROM usuarios WHERE cliente_id = ?1) OR destino IN (SELECT email FROM usuarios WHERE cliente_id = ?1)")
        .bind(cliente_id)
        .execute(&mut *tx)
        .await?;
    // a auditoria fica com quem, quando, a ação e o id; o detalhe tem nome, CNPJ e pendências
    sqlx::query("UPDATE auditoria SET detalhe = NULL WHERE cliente_id = ? AND detalhe IS NOT NULL").bind(cliente_id).execute(&mut *tx).await?;
    // contagens que ficam, sem texto nem pessoa
    sqlx::query("UPDATE piloto_ocorrencias SET descricao = ?, registrada_por = NULL WHERE cliente_id = ?").bind(mencao::TROCA).bind(cliente_id).execute(&mut *tx).await?;
    sqlx::query("UPDATE piloto_eventos SET referencia = NULL, usuario = NULL WHERE cliente_id = ?").bind(cliente_id).execute(&mut *tx).await?;
    sqlx::query("UPDATE uso_ia SET referencia = NULL, erro = CASE WHEN erro LIKE 'regra_ia:%' THEN erro WHEN erro IS NOT NULL THEN 'erro' END WHERE cliente_id = ?")
        .bind(cliente_id)
        .execute(&mut *tx)
        .await?;

    if let Some(esc) = escritorio {
        apagar_conversas_do_escritorio(&mut tx, esc, cliente_id, &p).await?;
        tirar_das_listas(&mut tx, esc, cliente_id).await?;
        tirar_das_rotinas(&mut tx, esc, cliente_id).await?;
        tirar_das_leituras(&mut tx, esc, &p).await?;
    }
    sqlx::query("DELETE FROM importacoes WHERE id IN (SELECT value FROM json_each(?))").bind(&importacoes).execute(&mut *tx).await?;
    let shas: Vec<String> =
        sqlx::query_scalar("DELETE FROM arquivos_enviados WHERE id IN (SELECT value FROM json_each(?)) RETURNING sha256").bind(&arquivos).fetch_all(&mut *tx).await?;
    // o resto da empresa sai em cascata
    for (tabela, coluna) in APOIO {
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE INDEX tmp_exclusao_{tabela}_{coluna} ON {tabela} ({coluna})"))).execute(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM clientes WHERE id = ?").bind(cliente_id).execute(&mut *tx).await?;
    for (tabela, coluna) in APOIO {
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP INDEX tmp_exclusao_{tabela}_{coluna}"))).execute(&mut *tx).await?;
    }
    if let Some(esc) = escritorio {
        limpar_textos(&mut tx, esc, cliente_id, &p).await?;
    }
    tx.commit().await?;
    Ok(shas)
}

/// Importações que leram dados desta empresa: pedidas para ela, com arquivo dela, ou com ela entre
/// as empresas da planilha. Importação de outra empresa que só cita o nome desta não entra.
async fn importacoes_dela(tx: &mut Transaction<'_, Sqlite>, cliente_id: i64, escritorio: Option<i64>, p: &Procurada) -> Result<BTreeSet<i64>, sqlx::Error> {
    let mut ids: BTreeSet<i64> = sqlx::query_scalar("SELECT id FROM importacoes WHERE cliente_id = ?1 OR arquivo_id IN (SELECT arquivo_id FROM arquivo_clientes WHERE cliente_id = ?1)")
        .bind(cliente_id)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect();
    let candidatas: Vec<i64> = sqlx::query_scalar("SELECT id FROM importacoes WHERE escritorio_id = ? AND cliente_id IS NULL").bind(escritorio).fetch_all(&mut **tx).await?;
    for id in candidatas.into_iter().filter(|i| !ids.contains(i)).collect::<Vec<_>>() {
        // uma por vez: a prévia de uma planilha grande tem alguns MB
        let (nome, previa, decisao, resultado, erro): (String, Option<String>, Option<String>, Option<String>, Option<String>) =
            sqlx::query_as("SELECT nome, previa, decisao, resultado, erro FROM importacoes WHERE id = ?").bind(id).fetch_one(&mut **tx).await?;
        let na_lista = [&previa, &decisao, &resultado].into_iter().flatten().any(|j| {
            let v: Value = serde_json::from_str(j).unwrap_or_default();
            v["empresas"].as_array().is_some_and(|e| {
                e.iter().any(|x| {
                    let citada = |c: &str| x[c].as_str().is_some_and(|n| p.cita(n));
                    x["cliente_id"].as_i64() == Some(cliente_id) || x["destino"]["cliente_id"].as_i64() == Some(cliente_id) || citada("nome") || citada("novo_nome")
                })
            })
        });
        if na_lista || p.cita(&nome) || erro.is_some_and(|e| p.cita(&e)) {
            ids.insert(id);
        }
    }
    Ok(ids)
}

/// Arquivos originais que saem: os que alimentam a empresa (mesmo que também alimentem outra: o
/// arquivo traz dados das duas, e o que já entrou da outra fica no banco), os das importações
/// apagadas e os que não alimentam empresa nenhuma, porque não dá para saber de quem são.
async fn arquivos_dela(tx: &mut Transaction<'_, Sqlite>, cliente_id: i64, escritorio: Option<i64>, importacoes: &BTreeSet<i64>, p: &Procurada) -> Result<BTreeSet<i64>, sqlx::Error> {
    let mut ids: BTreeSet<i64> = sqlx::query_scalar(
        "SELECT arquivo_id FROM arquivo_clientes WHERE cliente_id = ?1
         UNION SELECT arquivo_id FROM importacoes WHERE arquivo_id IS NOT NULL AND id IN (SELECT value FROM json_each(?2))
         UNION SELECT a.id FROM arquivos_enviados a WHERE a.escritorio_id = ?3 AND a.enviado_em < datetime('now', '-1 day')
            AND NOT EXISTS (SELECT 1 FROM arquivo_clientes ac WHERE ac.arquivo_id = a.id)
            AND NOT EXISTS (SELECT 1 FROM importacoes i WHERE i.arquivo_id = a.id AND i.estado IN ('lendo', 'revisao', 'gravando'))",
    )
    .bind(cliente_id)
    .bind(serde_json::json!(importacoes).to_string())
    .bind(escritorio)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    // o nome do arquivo cita a empresa e ele não alimenta outra
    let soltos: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, nome FROM arquivos_enviados a WHERE escritorio_id = ? AND NOT EXISTS (SELECT 1 FROM arquivo_clientes ac WHERE ac.arquivo_id = a.id)")
            .bind(escritorio)
            .fetch_all(&mut **tx)
            .await?;
    ids.extend(soltos.into_iter().filter(|(_, n)| p.cita(n)).map(|(id, _)| id));
    Ok(ids)
}

/// Conversa do escritório todo: sai inteira, e todas as deste escritório. Ela pode falar da empresa
/// sem dizer o nome ("quem mais atrasou deve R$ 9 mil"), nenhuma tela a mostra e não há como
/// separar com certeza. `conversas` não guarda o escritório: ele vem do registro de uso da IA. Sem
/// registro (o servidor caiu no meio da resposta), só sai a que cita ou consultou a empresa, para
/// não apagar a de outro escritório.
async fn apagar_conversas_do_escritorio(tx: &mut Transaction<'_, Sqlite>, escritorio: i64, cliente_id: i64, p: &Procurada) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM conversas WHERE cliente_id IS NULL AND id IN
            (SELECT CAST(substr(referencia, 10) AS INTEGER) FROM uso_ia WHERE escritorio_id = ? AND referencia LIKE 'conversa:%')",
    )
    .bind(escritorio)
    .execute(&mut **tx)
    .await?;
    let sem_dono: Vec<(i64, String, bool)> = sqlx::query_as(
        "SELECT c.id, concat_ws(' ', c.pergunta, c.resposta, c.erro, c.verificacao,
                (SELECT group_concat(concat_ws(' ', q.entrada, q.sql_executado, q.resumo, q.erro), ' ') FROM perguntas q WHERE q.conversa_id = c.id)),
                EXISTS (SELECT 1 FROM perguntas q WHERE q.conversa_id = c.id AND json_valid(q.entrada) AND json_extract(q.entrada, '$.cliente_id') = ?)
         FROM conversas c WHERE c.cliente_id IS NULL AND NOT EXISTS (SELECT 1 FROM uso_ia u WHERE u.referencia = 'conversa:' || c.id AND u.escritorio_id IS NOT NULL)",
    )
    .bind(cliente_id)
    .fetch_all(&mut **tx)
    .await?;
    for (id, texto, consultou) in sem_dono {
        if consultou || p.cita(&texto) {
            sqlx::query("DELETE FROM conversas WHERE id = ?").bind(id).execute(&mut **tx).await?;
        }
    }
    Ok(())
}

/// Tira a empresa das listas de resultado dos lotes e dos preparos. Lista ilegível sai inteira.
async fn tirar_das_listas(tx: &mut Transaction<'_, Sqlite>, escritorio: i64, cliente_id: i64) -> Result<(), sqlx::Error> {
    for (tabela, coluna) in [("lotes_fechamento", "detalhes"), ("preparos", "resultado")] {
        let linhas: Vec<(i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT id, {coluna} FROM {tabela} WHERE escritorio_id = ? AND {coluna} IS NOT NULL")))
            .bind(escritorio)
            .fetch_all(&mut **tx)
            .await?;
        for (id, texto) in linhas {
            let mut lista = match serde_json::from_str::<Value>(&texto) {
                Ok(Value::Array(l)) => l,
                _ => vec![],
            };
            let antes = lista.len();
            lista.retain(|x| x["cliente_id"].as_i64() != Some(cliente_id));
            if lista.len() != antes || antes == 0 {
                sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE {tabela} SET {coluna} = ? WHERE id = ?"))).bind(Value::Array(lista).to_string()).bind(id).execute(&mut **tx).await?;
            }
        }
    }
    Ok(())
}

/// Tira a empresa do plano das rotinas. Se era a única, a rotina sai: plano sem lista de
/// empresas quer dizer "todas".
async fn tirar_das_rotinas(tx: &mut Transaction<'_, Sqlite>, escritorio: i64, cliente_id: i64) -> Result<(), sqlx::Error> {
    let linhas: Vec<(i64, String)> = sqlx::query_as("SELECT id, plano FROM rotinas WHERE escritorio_id = ?").bind(escritorio).fetch_all(&mut **tx).await?;
    for (id, plano) in linhas {
        let Ok(mut v) = serde_json::from_str::<Value>(&plano) else { continue };
        let Some(lista) = v.get_mut("clientes").and_then(Value::as_array_mut) else { continue };
        let antes = lista.len();
        lista.retain(|x| x.as_i64() != Some(cliente_id));
        if lista.len() == antes {
            continue;
        }
        if lista.is_empty() {
            sqlx::query("DELETE FROM rotinas WHERE id = ?").bind(id).execute(&mut **tx).await?;
        } else {
            sqlx::query("UPDATE rotinas SET plano = ? WHERE id = ?").bind(v.to_string()).bind(id).execute(&mut **tx).await?;
        }
    }
    Ok(())
}

/// Tira a empresa das sugestões de cada leitura de planilha (nome, atividade, regime). O desenho
/// da planilha fica: outras empresas usam o mesmo.
async fn tirar_das_leituras(tx: &mut Transaction<'_, Sqlite>, escritorio: i64, p: &Procurada) -> Result<(), sqlx::Error> {
    let linhas: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, empresas FROM leituras_memorizadas WHERE escritorio_id = ? AND empresas IS NOT NULL").bind(escritorio).fetch_all(&mut **tx).await?;
    for (id, texto) in linhas {
        let Ok(Value::Array(mut lista)) = serde_json::from_str::<Value>(&texto) else { continue };
        let antes = lista.len();
        lista.retain(|x| !p.cita(&x.to_string()));
        if lista.len() != antes {
            sqlx::query("UPDATE leituras_memorizadas SET empresas = ? WHERE id = ?").bind(Value::Array(lista).to_string()).bind(id).execute(&mut **tx).await?;
        }
    }
    Ok(())
}

/// Última passada: todo texto do escritório que ainda cite a empresa pelo nome ou CNPJ. As colunas
/// vêm do esquema, então coluna nova entra sozinha. Linha de outra empresa não é tocada.
async fn limpar_textos(tx: &mut Transaction<'_, Sqlite>, escritorio: i64, cliente_id: i64, p: &Procurada) -> Result<(), sqlx::Error> {
    let filtros = p.filtros();
    for t in inventario::TABELAS.iter().filter(|t| matches!(t.exclusao, inventario::Exclusao::Limpa(_))) {
        let colunas: Vec<(String, String)> = sqlx::query_as("SELECT name, type FROM pragma_table_info(?) ORDER BY cid").bind(t.nome).fetch_all(&mut **tx).await?;
        let tem = |c: &str| colunas.iter().any(|(n, _)| n == c);
        let dono = match t.nome {
            // apagadas acima, sem a coluna do escritório
            "conversas" | "perguntas" => continue,
            "rotina_execucoes" => "rotina_id IN (SELECT id FROM rotinas WHERE escritorio_id = ?1)",
            _ => "escritorio_id = ?1",
        };
        let sem_outra = if tem("cliente_id") { "AND (cliente_id IS NULL OR cliente_id = ?2)" } else { "" };
        for (coluna, _) in colunas.iter().filter(|(_, tipo)| tipo == "TEXT") {
            let onde = (0..filtros.len()).map(|i| format!("\"{coluna}\" LIKE ?{}", i + 3)).collect::<Vec<_>>().join(" OR ");
            let sql = format!("SELECT rowid, \"{coluna}\" FROM \"{}\" WHERE {dono} {sem_outra} AND ({onde})", t.nome);
            let mut q = sqlx::query_as::<_, (i64, String)>(sqlx::AssertSqlSafe(sql)).bind(escritorio).bind(cliente_id);
            for f in &filtros {
                q = q.bind(f);
            }
            for (id, texto) in q.fetch_all(&mut **tx).await? {
                let Some(limpo) = p.sem(&texto) else { continue };
                // e-mail tem mais que o nome (valores, pendências); a chave da conta é única
                if matches!(t.nome, "emails_sistema" | "classes_memorizadas") {
                    sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM \"{}\" WHERE rowid = ?", t.nome))).bind(id).execute(&mut **tx).await?;
                } else {
                    sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE \"{}\" SET \"{coluna}\" = ? WHERE rowid = ?", t.nome))).bind(limpo).bind(id).execute(&mut **tx).await?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes;
