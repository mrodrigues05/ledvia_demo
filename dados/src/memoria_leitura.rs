//! Memória da leitura de planilhas, por escritório (ver migração 0020):
//! a leitura de cada estrutura de arquivo, a classificação de cada conta
//! (com a correção do contador prevalecendo) e o arquivo original.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;
use sqlx::SqlitePool;

use crate::armazem::{Armazem, ErroArmazem};

use crate::util::{normalizar_texto, sha256_hex};

#[derive(Debug, Clone, Serialize)]
pub struct LeituraMemorizada {
    pub id: i64,
    pub impressao: String,
    pub mapeamento: Value,
    pub empresas: Value,
    pub origem: String,
    pub exemplo: Option<String>,
    pub usos: i64,
    pub criada_em: String,
    pub usada_em: Option<String>,
}

type Linha = (i64, String, String, Option<String>, String, Option<String>, i64, String, Option<String>);

fn de_linha(r: Linha) -> LeituraMemorizada {
    LeituraMemorizada {
        id: r.0,
        impressao: r.1,
        mapeamento: serde_json::from_str(&r.2).unwrap_or(Value::Null),
        empresas: r.3.and_then(|e| serde_json::from_str(&e).ok()).unwrap_or(Value::Array(vec![])),
        origem: r.4,
        exemplo: r.5,
        usos: r.6,
        criada_em: r.7,
        usada_em: r.8,
    }
}

const COLUNAS: &str = "id, impressao, mapeamento, empresas, origem, exemplo, usos, criada_em, usada_em";

pub async fn buscar_leitura(pool: &SqlitePool, escritorio_id: i64, impressao: &str) -> Result<Option<LeituraMemorizada>, sqlx::Error> {
    let r: Option<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUNAS} FROM leituras_memorizadas WHERE escritorio_id = ? AND impressao = ?")))
        .bind(escritorio_id)
        .bind(impressao)
        .fetch_optional(pool)
        .await?;
    Ok(r.map(de_linha))
}

pub async fn listar_leituras(pool: &SqlitePool, escritorio_id: i64) -> Result<Vec<LeituraMemorizada>, sqlx::Error> {
    let r: Vec<Linha> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUNAS} FROM leituras_memorizadas WHERE escritorio_id = ? ORDER BY COALESCE(usada_em, criada_em) DESC")))
        .bind(escritorio_id)
        .fetch_all(pool)
        .await?;
    Ok(r.into_iter().map(de_linha).collect())
}

fn peso(origem: &str) -> i32 {
    match origem {
        "contador" => 3,
        "ia" => 2,
        _ => 1,
    }
}

/// Guarda (ou atualiza) a leitura de uma estrutura. Nunca troca uma leitura
/// de origem mais forte (contador > ia > regras) por uma mais fraca.
pub async fn lembrar_leitura(
    pool: &SqlitePool,
    escritorio_id: i64,
    impressao: &str,
    mapeamento: &Value,
    empresas: &Value,
    origem: &str,
    exemplo: &str,
) -> Result<i64, sqlx::Error> {
    if let Some(atual) = buscar_leitura(pool, escritorio_id, impressao).await?
        && peso(&atual.origem) > peso(origem)
    {
        return Ok(atual.id);
    }
    sqlx::query_scalar(
        "INSERT INTO leituras_memorizadas (escritorio_id, impressao, mapeamento, empresas, origem, exemplo) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (escritorio_id, impressao) DO UPDATE SET mapeamento = excluded.mapeamento, empresas = excluded.empresas,
            origem = excluded.origem, exemplo = excluded.exemplo
         RETURNING id",
    )
    .bind(escritorio_id)
    .bind(impressao)
    .bind(mapeamento.to_string())
    .bind(empresas.to_string())
    .bind(origem)
    .bind(exemplo)
    .fetch_one(pool)
    .await
}

pub async fn marcar_uso(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE leituras_memorizadas SET usos = usos + 1, usada_em = datetime('now') WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

/// Esquece uma leitura: o próximo envio dessa estrutura volta a ser lido pela IA.
pub async fn esquecer_leitura(pool: &SqlitePool, escritorio_id: i64, id: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("DELETE FROM leituras_memorizadas WHERE id = ? AND escritorio_id = ?").bind(id).bind(escritorio_id).execute(pool).await?;
    Ok(r.rows_affected() > 0)
}

#[derive(Debug, Clone, Serialize)]
pub struct ClasseMemorizada {
    pub categoria: Option<String>,
    pub grupo: String,
    pub tipo: String,
    pub origem: String,
}

/// Classes já conhecidas para estas chaves.
pub async fn classes(pool: &SqlitePool, escritorio_id: i64, chaves: &[String]) -> Result<HashMap<String, ClasseMemorizada>, sqlx::Error> {
    let todas: Vec<(String, Option<String>, String, String, String)> =
        sqlx::query_as("SELECT chave, categoria, grupo, tipo, origem FROM classes_memorizadas WHERE escritorio_id = ? AND chave NOT LIKE 'cat:%'")
            .bind(escritorio_id)
            .fetch_all(pool)
            .await?;
    let alvo: std::collections::HashSet<&str> = chaves.iter().map(String::as_str).collect();
    Ok(todas
        .into_iter()
        .filter(|(c, ..)| alvo.contains(c.as_str()))
        .map(|(c, categoria, grupo, tipo, origem)| (c, ClasseMemorizada { categoria, grupo, tipo, origem }))
        .collect())
}

/// Guarda classes vindas da IA (não sobrescreve correção do contador).
pub async fn lembrar_classes(pool: &SqlitePool, escritorio_id: i64, itens: &[(String, Option<String>, String, String)]) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    for (chave, categoria, grupo, tipo) in itens {
        sqlx::query(
            "INSERT INTO classes_memorizadas (escritorio_id, chave, categoria, grupo, tipo, origem) VALUES (?, ?, ?, ?, ?, 'ia')
             ON CONFLICT (escritorio_id, chave) DO UPDATE SET categoria = excluded.categoria, grupo = excluded.grupo, tipo = excluded.tipo,
                atualizada_em = datetime('now')
             WHERE classes_memorizadas.origem <> 'contador'",
        )
        .bind(escritorio_id)
        .bind(chave)
        .bind(categoria)
        .bind(grupo)
        .bind(tipo)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// O contador ajustou a classe de uma conta na prévia da importação: vale
/// para os próximos envios e prevalece sobre a IA.
pub async fn lembrar_classe_do_contador(pool: &SqlitePool, escritorio_id: i64, chave: &str, categoria: Option<&str>, grupo: &str, tipo: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO classes_memorizadas (escritorio_id, chave, categoria, grupo, tipo, origem) VALUES (?, ?, ?, ?, ?, 'contador')
         ON CONFLICT (escritorio_id, chave) DO UPDATE SET categoria = excluded.categoria, grupo = excluded.grupo, tipo = excluded.tipo,
            origem = 'contador', atualizada_em = datetime('now')",
    )
    .bind(escritorio_id)
    .bind(chave)
    .bind(categoria)
    .bind(grupo)
    .bind(tipo)
    .execute(pool)
    .await?;
    Ok(())
}

/// Correções do contador por NOME de conta (normalizado) → grupo.
pub async fn grupos_do_contador(pool: &SqlitePool, escritorio_id: i64) -> Result<HashMap<String, String>, sqlx::Error> {
    let r: Vec<(String, String)> = sqlx::query_as("SELECT substr(chave, 5), grupo FROM classes_memorizadas WHERE escritorio_id = ? AND chave LIKE 'cat:%'")
        .bind(escritorio_id)
        .fetch_all(pool)
        .await?;
    Ok(r.into_iter().collect())
}

/// O contador reclassificou uma conta no plano de contas: vale para os
/// próximos envios do escritório (`None` = voltou ao automático, esquece).
pub async fn corrigir_grupo(pool: &SqlitePool, escritorio_id: i64, nome: &str, tipo: &str, grupo: Option<&str>) -> Result<(), sqlx::Error> {
    let chave = format!("cat:{}", normalizar_texto(nome));
    match grupo {
        Some(g) => {
            sqlx::query(
                "INSERT INTO classes_memorizadas (escritorio_id, chave, categoria, grupo, tipo, origem) VALUES (?, ?, ?, ?, ?, 'contador')
                 ON CONFLICT (escritorio_id, chave) DO UPDATE SET grupo = excluded.grupo, tipo = excluded.tipo, origem = 'contador', atualizada_em = datetime('now')",
            )
            .bind(escritorio_id)
            .bind(&chave)
            .bind(nome)
            .bind(g)
            .bind(tipo)
            .execute(pool)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM classes_memorizadas WHERE escritorio_id = ? AND chave = ?").bind(escritorio_id).bind(&chave).execute(pool).await?;
        }
    }
    Ok(())
}

/// Guarda o arquivo original: os bytes vão para o armazenamento de arquivos (fora do banco,
/// pelo sha256) e o banco fica com os metadados. O mesmo conteúdo é guardado uma vez só.
pub async fn guardar_arquivo(
    pool: &SqlitePool,
    armazem: &Armazem,
    escritorio_id: i64,
    nome: &str,
    bytes: &[u8],
    impressao: &str,
    por: Option<&str>,
) -> Result<i64, ErroArmazem> {
    let sha = armazem.guardar(bytes).await?;
    Ok(sqlx::query_scalar(
        "INSERT INTO arquivos_enviados (escritorio_id, nome, sha256, tamanho, bytes, impressao, enviado_por, armazenado)
         VALUES (?, ?, ?, ?, X'', ?, ?, 'externo')
         ON CONFLICT (escritorio_id, sha256) DO UPDATE SET nome = excluded.nome, enviado_em = datetime('now'),
            bytes = X'', armazenado = 'externo'
         RETURNING id",
    )
    .bind(escritorio_id)
    .bind(nome)
    .bind(&sha)
    .bind(bytes.len() as i64)
    .bind(impressao)
    .bind(por)
    .fetch_one(pool)
    .await?)
}

pub async fn vincular_arquivo(pool: &SqlitePool, arquivo_id: i64, cliente_id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT OR IGNORE INTO arquivo_clientes (arquivo_id, cliente_id) VALUES (?, ?)").bind(arquivo_id).bind(cliente_id).execute(pool).await?;
    Ok(())
}

/// (nome, bytes) de um arquivo do escritório. Linha antiga ainda no banco: lê de lá.
pub async fn obter_arquivo(pool: &SqlitePool, armazem: &Armazem, escritorio_id: i64, id: i64) -> Result<Option<(String, Vec<u8>)>, ErroArmazem> {
    let linha: Option<(String, String, String, Vec<u8>)> =
        sqlx::query_as("SELECT nome, sha256, armazenado, bytes FROM arquivos_enviados WHERE id = ? AND escritorio_id = ?")
            .bind(id)
            .bind(escritorio_id)
            .fetch_optional(pool)
            .await?;
    match linha {
        None => Ok(None),
        Some((nome, _, onde, bytes)) if onde == "banco" => Ok(Some((nome, bytes))),
        Some((nome, sha, _, _)) => Ok(Some((nome, armazem.ler(&sha).await?))),
    }
}

/// Move os arquivos antigos (bytes no banco) para o armazenamento, um por vez: guarda, lê de
/// volta conferindo o hash e só então esvazia os bytes no banco. Devolve quantos moveu.
pub async fn mover_para_armazem(pool: &SqlitePool, armazem: &Armazem) -> Result<usize, ErroArmazem> {
    let (mut movidos, mut depois_de) = (0, 0_i64);
    loop {
        let linha: Option<(i64, String, Vec<u8>)> =
            sqlx::query_as("SELECT id, sha256, bytes FROM arquivos_enviados WHERE armazenado = 'banco' AND id > ? ORDER BY id LIMIT 1")
                .bind(depois_de)
                .fetch_optional(pool)
                .await?;
        let Some((id, sha, bytes)) = linha else { return Ok(movidos) };
        depois_de = id;
        if sha256_hex(&bytes) != sha {
            // bytes no banco não batem com o sha registrado: fica no banco, como está
            tracing::error!(arquivo_id = id, "arquivo no banco com sha diferente do registrado; mantido no banco");
            continue;
        }
        armazem.guardar(&bytes).await?;
        armazem.ler(&sha).await?; // confere que voltou intacto antes de esvaziar o banco
        sqlx::query("UPDATE arquivos_enviados SET bytes = X'', armazenado = 'externo' WHERE id = ? AND armazenado = 'banco'")
            .bind(id)
            .execute(pool)
            .await?;
        movidos += 1;
    }
}

/// Apaga do armazenamento os conteúdos que nenhuma linha usa (sobras de uma exclusão que não
/// conseguiu apagar no armazenamento). Roda ao iniciar.
pub async fn limpar_orfaos(pool: &SqlitePool, armazem: &Armazem) -> Result<usize, ErroArmazem> {
    let guardados = armazem.listar().await?;
    let mut sobras = Vec::new();
    for sha in guardados {
        let em_uso: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM arquivos_enviados WHERE sha256 = ?)").bind(&sha).fetch_one(pool).await?;
        if !em_uso {
            sobras.push(sha);
        }
    }
    apagar_sem_uso(pool, armazem, &sobras).await
}

/// Depois de apagar linhas de `arquivos_enviados`: apaga do armazenamento os conteúdos que
/// nenhuma linha usa mais (o mesmo sha pode estar em outro escritório).
pub async fn apagar_sem_uso(pool: &SqlitePool, armazem: &Armazem, shas: &[String]) -> Result<usize, ErroArmazem> {
    let mut apagados = 0;
    for sha in shas {
        let em_uso: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM arquivos_enviados WHERE sha256 = ?)").bind(sha).fetch_one(pool).await?;
        if !em_uso {
            armazem.apagar(sha).await?;
            apagados += 1;
        }
    }
    Ok(apagados)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ArquivoEnviado {
    pub id: i64,
    pub nome: String,
    pub tamanho: i64,
    pub enviado_por: Option<String>,
    pub enviado_em: String,
}

/// Arquivos enviados que alimentam um cliente.
pub async fn arquivos_do_cliente(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<ArquivoEnviado>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.id, a.nome, a.tamanho, a.enviado_por, a.enviado_em FROM arquivos_enviados a
         JOIN arquivo_clientes ac ON ac.arquivo_id = a.id WHERE ac.cliente_id = ? ORDER BY a.enviado_em DESC, a.id DESC",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn arquivo_antigo_no_banco_sai_para_o_armazem_sem_perder_nada() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
        let pool = crate::conectar(&url).await.unwrap();
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Contábil Exemplo') RETURNING id").fetch_one(&pool).await.unwrap();
        // como as versões antigas gravavam: bytes dentro do banco
        let antigo = b"data;valor\n01/11/2026;10,00\n".to_vec();
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO arquivos_enviados (escritorio_id, nome, sha256, tamanho, bytes, impressao) VALUES (?, 'velho.csv', ?, ?, ?, 'x') RETURNING id",
        )
        .bind(esc)
        .bind(sha256_hex(&antigo))
        .bind(antigo.len() as i64)
        .bind(&antigo)
        .fetch_one(&pool)
        .await
        .unwrap();
        // um registro com bytes que não batem com o sha: fica onde está
        sqlx::query("INSERT INTO arquivos_enviados (escritorio_id, nome, sha256, tamanho, bytes, impressao) VALUES (?, 'ruim.csv', 'ab', 3, X'010203', 'x')")
            .bind(esc)
            .execute(&pool)
            .await
            .unwrap();
        let armazem = Armazem::pasta(&dir.path().join("arquivos")).unwrap();
        // ainda no banco: lê de lá
        assert_eq!(obter_arquivo(&pool, &armazem, esc, id).await.unwrap().unwrap().1, antigo);

        assert_eq!(mover_para_armazem(&pool, &armazem).await.unwrap(), 1);
        assert_eq!(mover_para_armazem(&pool, &armazem).await.unwrap(), 0, "não repete");
        let (onde, tam): (String, i64) =
            sqlx::query_as("SELECT armazenado, length(bytes) FROM arquivos_enviados WHERE id = ?").bind(id).fetch_one(&pool).await.unwrap();
        assert_eq!((onde.as_str(), tam), ("externo", 0));
        assert_eq!(obter_arquivo(&pool, &armazem, esc, id).await.unwrap().unwrap().1, antigo);
        let ruim: String = sqlx::query_scalar("SELECT armazenado FROM arquivos_enviados WHERE nome = 'ruim.csv'").fetch_one(&pool).await.unwrap();
        assert_eq!(ruim, "banco");

        // novo envio do mesmo conteúdo: não duplica nem no banco nem no armazenamento
        let de_novo = guardar_arquivo(&pool, &armazem, esc, "velho (1).csv", &antigo, "x", None).await.unwrap();
        assert_eq!(de_novo, id);
        assert_eq!(armazem.listar().await.unwrap().len(), 1);

        // sobra no armazenamento sem linha no banco: a limpeza apaga
        let sobra = armazem.guardar(b"sem dono").await.unwrap();
        assert_eq!(limpar_orfaos(&pool, &armazem).await.unwrap(), 1);
        assert!(!armazem.listar().await.unwrap().contains(&sobra));
        assert_eq!(armazem.listar().await.unwrap().len(), 1);
    }
}
