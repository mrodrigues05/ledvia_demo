//! O arquivo exportado: um `.zip` com um JSON por tabela, os arquivos originais e os anexos.
//!
//! As linhas saem do banco em blocos e os arquivos em pedaços, direto para um arquivo temporário
//! sem nome (o sistema apaga quando ele fecha). A memória não cresce com o tamanho da empresa.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};

use sqlx::{Sqlite, SqlitePool, Transaction};
use zip::write::{SimpleFileOptions, ZipWriter};

use super::inventario::{BINARIOS, Exportacao, SEGREDOS, TABELAS};
use super::ErroLgpd;
use crate::armazem::Armazem;

/// Linhas lidas do banco de cada vez.
const BLOCO: usize = 500;

/// Registros do escritório inteiro de que só o trecho da empresa sai: (nome no arquivo, consulta).
const TRECHOS: &[(&str, &str)] = &[
    (
        "lotes_fechamento_desta_empresa",
        "SELECT json_object('lote_id', l.id, 'competencia', l.competencia, 'iniciado_em', l.iniciado_em, 'resultado', json(j.value))
         FROM lotes_fechamento l, json_each(CASE WHEN json_valid(l.detalhes) THEN l.detalhes ELSE '[]' END) j
         WHERE l.escritorio_id = (SELECT escritorio_id FROM clientes WHERE id = ?1) AND j.type = 'object' AND json_extract(j.value, '$.cliente_id') = ?1 ORDER BY l.id",
    ),
    (
        "preparos_desta_empresa",
        "SELECT json_object('preparo_id', p.id, 'competencia', p.competencia, 'criado_em', p.criado_em, 'resultado', json(j.value))
         FROM preparos p, json_each(CASE WHEN json_valid(p.resultado) THEN p.resultado ELSE '[]' END) j
         WHERE p.escritorio_id = (SELECT escritorio_id FROM clientes WHERE id = ?1) AND j.type = 'object' AND json_extract(j.value, '$.cliente_id') = ?1 ORDER BY p.id",
    ),
];

/// O link de resposta de um pedido (`/r/<64 hexadecimais>`) abre sem senha: sai do texto.
fn sem_links(texto: String) -> String {
    const MARCA: &str = "/r/";
    if !texto.contains(MARCA) {
        return texto;
    }
    let mut saida = String::with_capacity(texto.len());
    let mut resto = texto.as_str();
    while let Some(i) = resto.find(MARCA) {
        let depois = &resto[i + MARCA.len()..];
        let n = depois.bytes().take_while(u8::is_ascii_hexdigit).count();
        saida.push_str(&resto[..i + MARCA.len()]);
        saida.push_str(if n >= 32 { "[link removido]" } else { &depois[..n] });
        resto = &depois[n..];
    }
    saida.push_str(resto);
    saida
}

/// Nome seguro dentro do zip: sem pasta, sem caractere que o Windows recuse.
fn nome_seguro(nome: &str) -> String {
    let limpo: String = nome.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let limpo = limpo.trim_matches(['.', ' ']);
    let mut curto: Vec<char> = limpo.chars().collect();
    if curto.len() > 120 {
        // corta no começo: a extensão fica
        curto.drain(..curto.len() - 120);
    }
    if curto.is_empty() { "arquivo".into() } else { curto.into_iter().collect() }
}

struct Pacote {
    zip: ZipWriter<File>,
}

impl Pacote {
    fn abrir(&mut self, nome: &str) -> Result<(), ErroLgpd> {
        // nível baixo: planilha já vem comprimida, e texto encolhe quase o mesmo
        Ok(self.zip.start_file(nome, SimpleFileOptions::default().compression_level(Some(3)).large_file(true))?)
    }

    fn escrever(&mut self, texto: &str) -> Result<(), ErroLgpd> {
        Ok(self.zip.write_all(texto.as_bytes())?)
    }
}

/// A tabela tem `rowid`? (as `WITHOUT ROWID` não têm)
async fn tem_rowid(tx: &mut Transaction<'_, Sqlite>, tabela: &str) -> Result<bool, sqlx::Error> {
    let sem: i64 = sqlx::query_scalar("SELECT wr FROM pragma_table_list(?) WHERE schema = 'main'").bind(tabela).fetch_one(&mut **tx).await?;
    Ok(sem == 0)
}

async fn exportar_tabela(tx: &mut Transaction<'_, Sqlite>, pacote: &mut Pacote, tabela: &str, condicao: &str, cliente_id: i64) -> Result<usize, ErroLgpd> {
    // nomes vêm do catálogo do próprio SQLite e a condição, do inventário: nada do usuário
    let colunas: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info(?) ORDER BY cid").bind(tabela).fetch_all(&mut **tx).await?;
    let pares: Vec<String> = colunas
        .iter()
        .filter(|c| !SEGREDOS.contains(&c.as_str()) && !BINARIOS.contains(&c.as_str()))
        .map(|c| format!("'{c}', \"{c}\""))
        .collect();
    let objeto = format!("json_object({})", pares.join(", "));
    if !tem_rowid(tx, tabela).await? {
        // só tabela pequena de decisões é assim: sai de uma vez
        let linhas: Vec<String> =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT {objeto} FROM \"{tabela}\" WHERE {condicao}"))).bind(cliente_id).fetch_all(&mut **tx).await?;
        pacote.abrir(&format!("dados/{tabela}.json"))?;
        pacote.escrever(&format!("[\n{}\n]\n", linhas.join(",\n")))?;
        return Ok(linhas.len());
    }
    // os números das linhas primeiro (8 bytes cada), depois o conteúdo bloco a bloco
    let ids: Vec<i64> =
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!("SELECT json_group_array(r) FROM (SELECT rowid AS r FROM \"{tabela}\" WHERE {condicao} ORDER BY rowid)")))
            .bind(cliente_id)
            .fetch_one(&mut **tx)
            .await
            .map(|j| serde_json::from_str(&j).unwrap_or_default())?;
    pacote.abrir(&format!("dados/{tabela}.json"))?;
    pacote.escrever("[")?;
    let sql = format!("SELECT group_concat(j, ',\n') FROM (SELECT {objeto} AS j FROM \"{tabela}\" WHERE rowid IN (SELECT value FROM json_each(?)) ORDER BY rowid)");
    for (i, bloco) in ids.chunks(BLOCO).enumerate() {
        let texto: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql.clone())).bind(serde_json::json!(bloco).to_string()).fetch_one(&mut **tx).await?;
        pacote.escrever(if i == 0 { "\n" } else { ",\n" })?;
        pacote.escrever(&sem_links(texto.unwrap_or_default()))?;
    }
    pacote.escrever("\n]\n")?;
    Ok(ids.len())
}

/// (id, nome, sha256, onde está, traz outra empresa que o contador escolheu não gravar)
type Original = (i64, String, String, String, bool);

fn leia_me(empresa: &str, contagem: &[(String, usize)], fora: &[String], falhas: &[String]) -> String {
    let mut s = format!(
        "Exportação dos dados de {empresa}\nGerada em {} (UTC)\n\n\
         dados/      um arquivo JSON por tabela; centavos são inteiros\n\
         arquivos/   planilhas e extratos originais enviados\n\
         anexos/     comprovantes que a empresa mandou nas respostas\n\n\
         Mês sem status \"revisado\" em dados/fechamentos.json é prévia: o contador ainda não aprovou.\n",
        chrono::Utc::now().format("%Y-%m-%d %H:%M")
    );
    if !fora.is_empty() {
        s.push_str("\nArquivos originais que NÃO estão aqui, porque trazem também dados de outra empresa do escritório:\n");
        for a in fora {
            s.push_str(&format!("  - {a}\n"));
        }
        s.push_str("Os lançamentos desta empresa que vieram deles estão em dados/.\n");
    }
    if !falhas.is_empty() {
        s.push_str("\nATENÇÃO: arquivos que não foi possível ler do armazenamento. Avise o suporte:\n");
        for f in falhas {
            s.push_str(&format!("  - {f}\n"));
        }
    }
    s.push_str("\nO que não sai: senhas, credenciais dos sistemas, segundo fator, chaves e links de acesso.\nTabelas que não saem, e por quê:\n");
    for t in TABELAS {
        if let Exportacao::NaoExporta(motivo) = t.exportacao {
            s.push_str(&format!("  - {}: {motivo}\n", t.nome));
        }
    }
    s.push_str("\nLinhas por tabela:\n");
    for (t, n) in contagem {
        s.push_str(&format!("  - {t}: {n}\n"));
    }
    s
}

/// Monta o `.zip` da empresa num arquivo temporário, já posicionado no começo. Trava a thread
/// enquanto comprime: chame fora das threads do servidor (ver [`super::exportar`]).
pub(super) async fn montar(pool: &SqlitePool, armazem: &Armazem, cliente_id: i64) -> Result<File, ErroLgpd> {
    let mut pacote = Pacote { zip: ZipWriter::new(tempfile::tempfile()?) };
    // uma transação de leitura: todas as tabelas do mesmo instante
    let mut tx = pool.begin().await?;
    let nome: String = sqlx::query_scalar("SELECT nome FROM clientes WHERE id = ?").bind(cliente_id).fetch_one(&mut *tx).await?;
    let mut contagem = Vec::new();
    for t in TABELAS {
        if let Exportacao::Exporta(condicao) = t.exportacao {
            contagem.push((t.nome.to_string(), exportar_tabela(&mut tx, &mut pacote, t.nome, condicao, cliente_id).await?));
        }
    }
    for (nome, sql) in TRECHOS {
        let linhas: Vec<String> = sqlx::query_scalar(*sql).bind(cliente_id).fetch_all(&mut *tx).await?;
        pacote.abrir(&format!("dados/{nome}.json"))?;
        pacote.escrever(&format!("[\n{}\n]\n", linhas.join(",\n")))?;
        contagem.push((nome.to_string(), linhas.len()));
    }
    let comuns: Vec<i64> = super::arquivos_comuns(&mut tx, cliente_id).await?.into_iter().map(|a| a.id).collect();
    let originais: Vec<Original> = sqlx::query_as(
        "SELECT a.id, a.nome, a.sha256, a.armazenado,
                EXISTS (SELECT 1 FROM importacoes i WHERE i.arquivo_id = a.id AND json_array_length(CASE WHEN json_valid(i.resultado) THEN i.resultado ELSE '{}' END, '$.ignoradas') > 0)
         FROM arquivos_enviados a JOIN arquivo_clientes ac ON ac.arquivo_id = a.id WHERE ac.cliente_id = ? ORDER BY a.id",
    )
    .bind(cliente_id)
    .fetch_all(&mut *tx)
    .await?;
    let anexos: Vec<(i64, Option<String>)> =
        sqlx::query_as("SELECT id, anexo_nome FROM pedido_respostas WHERE cliente_id = ? AND anexo_bytes IS NOT NULL ORDER BY id").bind(cliente_id).fetch_all(&mut *tx).await?;
    let guias: Vec<(i64, Option<String>)> =
        sqlx::query_as("SELECT id, arquivo_nome FROM guias WHERE cliente_id = ? AND arquivo IS NOT NULL ORDER BY id").bind(cliente_id).fetch_all(&mut *tx).await?;
    // os arquivos podem demorar: não segura a leitura do banco enquanto isso
    tx.commit().await?;

    let mut falhas = Vec::new();
    let mut fora = Vec::new();
    for (id, nome, sha, onde, tem_ignorada) in originais {
        if tem_ignorada || comuns.contains(&id) {
            fora.push(nome);
            continue;
        }
        let destino = format!("arquivos/{id}-{}", nome_seguro(&nome));
        pacote.abrir(&destino)?;
        let r = if onde == "banco" {
            let bytes: Vec<u8> = sqlx::query_scalar("SELECT bytes FROM arquivos_enviados WHERE id = ?").bind(id).fetch_one(pool).await?;
            pacote.zip.write_all(&bytes).map_err(Into::into)
        } else {
            armazem.copiar(&sha, &mut pacote.zip).await
        };
        if let Err(e) = r {
            tracing::error!(cliente_id, arquivo_id = id, erro = %e, "exportação: arquivo original não lido");
            pacote.zip.abort_file()?;
            falhas.push(nome);
        }
    }
    for (id, nome) in anexos {
        let bytes: Option<Vec<u8>> = sqlx::query_scalar("SELECT anexo_bytes FROM pedido_respostas WHERE id = ?").bind(id).fetch_optional(pool).await?.flatten();
        if let Some(b) = bytes {
            pacote.abrir(&format!("anexos/{id}-{}", nome_seguro(nome.as_deref().unwrap_or("anexo"))))?;
            pacote.zip.write_all(&b)?;
        }
    }
    for (id, nome) in guias {
        let bytes: Option<Vec<u8>> = sqlx::query_scalar("SELECT arquivo FROM guias WHERE id = ?").bind(id).fetch_optional(pool).await?.flatten();
        if let Some(b) = bytes {
            pacote.abrir(&format!("guias/{id}-{}", nome_seguro(nome.as_deref().unwrap_or("guia.pdf"))))?;
            pacote.zip.write_all(&b)?;
        }
    }
    pacote.abrir("LEIA-ME.txt")?;
    pacote.escrever(&leia_me(&nome, &contagem, &fora, &falhas))?;
    let mut f = pacote.zip.finish()?;
    f.seek(SeekFrom::Start(0))?;
    Ok(f)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn link_de_resposta_sai_do_texto() {
        let t = "a".repeat(64);
        assert_eq!(sem_links(format!("abra https://x.com/r/{t} hoje, ou /r/{t}")), "abra https://x.com/r/[link removido] hoje, ou /r/[link removido]");
        assert_eq!(sem_links("custo/r/mês /r/abc fim".into()), "custo/r/mês /r/abc fim");
    }

    #[test]
    fn nome_de_arquivo_nao_escapa_da_pasta() {
        assert_eq!(nome_seguro("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(nome_seguro("a:b\n.csv"), "a_b_.csv");
        assert_eq!(nome_seguro(".."), "arquivo");
        assert!(nome_seguro(&format!("{}.xlsx", "é".repeat(300))).ends_with(".xlsx"));
    }
}
