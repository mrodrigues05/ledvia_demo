//! O inventário confere com o banco de verdade, e excluir não deixa rastro.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use super::inventario::{BINARIOS, Exclusao, Exportacao, SEGREDOS, TABELAS};
use super::*;

const NOME_A: &str = "Panificadora Três Irmãos Ltda";
const CNPJ_A: &str = "90000001000138";
const NOME_B: &str = "Mercado Beira Rio Ltda";
const CNPJ_B: &str = "90000002000182";

async fn banco() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::conectar(&format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display())).await.unwrap();
    (pool, dir)
}

async fn tabelas_do_banco(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' AND name <> '_sqlx_migrations' ORDER BY name")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[derive(sqlx::FromRow, Debug, Clone)]
struct Coluna {
    name: String,
    #[sqlx(rename = "type")]
    tipo: String,
    pk: i64,
}

async fn colunas(pool: &SqlitePool, tabela: &str) -> Vec<Coluna> {
    sqlx::query_as("SELECT name, type, pk FROM pragma_table_info(?) ORDER BY cid").bind(tabela).fetch_all(pool).await.unwrap()
}

/// (coluna, tabela apontada, o que acontece ao apagar)
async fn chaves(pool: &SqlitePool, tabela: &str) -> Vec<(String, String, String)> {
    sqlx::query_as("SELECT \"from\", \"table\", on_delete FROM pragma_foreign_key_list(?)").bind(tabela).fetch_all(pool).await.unwrap()
}

/// Tabela nova sem destino na exportação e na exclusão: este teste para o commit.
#[tokio::test]
async fn toda_tabela_do_banco_esta_classificada() {
    let (pool, _d) = banco().await;
    let no_banco: BTreeSet<String> = tabelas_do_banco(&pool).await.into_iter().collect();
    let no_inventario: BTreeSet<String> = TABELAS.iter().map(|t| t.nome.to_string()).collect();
    assert_eq!(TABELAS.len(), no_inventario.len(), "tabela repetida no inventário");
    let faltam: Vec<_> = no_banco.difference(&no_inventario).collect();
    assert!(faltam.is_empty(), "classifique em dados/src/lgpd/inventario.rs (exporta? apaga?): {faltam:?}");
    let sobram: Vec<_> = no_inventario.difference(&no_banco).collect();
    assert!(sobram.is_empty(), "não existem mais no banco: {sobram:?}");

    // quem alcança a empresa pelas chaves estrangeiras, e quem sai em cascata com ela
    let mut fks = BTreeMap::new();
    for t in &no_banco {
        fks.insert(t.clone(), chaves(&pool, t).await);
    }
    let alcanca = |cascata: bool| {
        let mut v = BTreeSet::from(["clientes".to_string()]);
        loop {
            let novas: Vec<String> = fks
                .iter()
                .filter(|(t, f)| !v.contains(*t) && f.iter().any(|(_, alvo, ao)| v.contains(alvo) && (!cascata || ao == "CASCADE")))
                .map(|(t, _)| t.clone())
                .collect();
            if novas.is_empty() {
                return v;
            }
            v.extend(novas);
        }
    };
    let (ligadas, em_cascata) = (alcanca(false), alcanca(true));
    for t in TABELAS {
        let tem_cliente = colunas(&pool, t.nome).await.iter().any(|c| c.name.contains("cliente_id"));
        if ligadas.contains(t.nome) || tem_cliente {
            assert!(!matches!(t.exclusao, Exclusao::Guarda(_)), "{}: tem dado de empresa; não pode ficar como está", t.nome);
        }
        if t.exclusao == Exclusao::Apaga {
            assert!(em_cascata.contains(t.nome), "{}: diz que apaga, mas nenhuma chave com ON DELETE CASCADE leva até a empresa", t.nome);
        }
        let motivo = [
            match t.exportacao {
                Exportacao::Exporta(c) | Exportacao::NaoExporta(c) => c,
            },
            match t.exclusao {
                Exclusao::Apaga => "sai em cascata",
                Exclusao::Limpa(m) | Exclusao::Guarda(m) => m,
            },
        ];
        assert!(motivo.iter().all(|m| m.len() > 6), "{}: diga o motivo", t.nome);
    }
}

/// Quem aponta para uma tabela de muitas linhas precisa de índice (fixo ou de apoio): sem ele, a
/// exclusão de uma empresa grande trava a escrita por minutos.
#[tokio::test]
async fn exclusao_nao_varre_tabela_a_cada_linha() {
    let (pool, _d) = banco().await;
    for t in tabelas_do_banco(&pool).await {
        for (coluna, alvo, _) in chaves(&pool, &t).await {
            let grande = ["registros_brutos", "ingestoes", "lancamentos", "movimentos_bancarios", "contrapartes", "categorias", "notas_fiscais"].contains(&alvo.as_str());
            let indexada: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pragma_index_list(?1) i, pragma_index_info(i.name) c WHERE i.partial = 0 AND c.seqno = 0 AND c.name = ?2)",
            )
            .bind(&t)
            .bind(&coluna)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert!(!grande || indexada || APOIO.contains(&(t.as_str(), coluna.as_str())), "{t}.{coluna} aponta para {alvo}: ponha em lgpd::APOIO");
        }
    }
}

/// Coluna com cara de segredo numa tabela exportada precisa estar na lista de segredos.
#[tokio::test]
async fn coluna_com_cara_de_segredo_nao_sai() {
    // conferidas uma a uma: resumo de conteúdo, não de senha
    const INOFENSIVAS: &[&str] = &["hash", "sha256", "chave", "chave_estrutura", "chave_descricao", "totp_ativo", "link_expira"];
    let (pool, _d) = banco().await;
    for t in TABELAS.iter().filter(|t| matches!(t.exportacao, Exportacao::Exporta(_))) {
        for c in colunas(&pool, t.nome).await {
            let suspeita = ["senha", "hash", "token", "segredo", "secret", "cifrad", "totp", "chave", "link", "credencial"].iter().any(|s| c.name.contains(s));
            assert!(
                !suspeita || SEGREDOS.contains(&c.name.as_str()) || INOFENSIVAS.contains(&c.name.as_str()),
                "{}.{} parece segredo: ponha em SEGREDOS ou, se não for, em INOFENSIVAS",
                t.nome,
                c.name
            );
            assert!(c.tipo != "BLOB" || BINARIOS.contains(&c.name.as_str()), "{}.{}: binário sai como arquivo, não no JSON", t.nome, c.name);
        }
    }
}

/// Valor que o CHECK da coluna aceita (ou o formato que o código grava).
fn valor_fixo(tabela: &str, coluna: &str, cliente: i64, marca: &str, sha: &str) -> Option<String> {
    let lista = |campo: &str| serde_json::json!([{"cliente_id": cliente, campo: marca, "resultado": "falhou", "erro": marca}]).to_string();
    Some(match (tabela, coluna) {
        ("usuarios", "papel") => "cliente".into(),
        ("fechamentos", "status") => "rascunho".into(),
        ("avisos", "canal") => "email".into(),
        ("avisos" | "emails_sistema" | "checklist_itens", "status") => "pendente".into(),
        ("tokens_conta", "finalidade") => "convite".into(),
        ("emails_sistema", "tipo") => "convite".into(),
        ("lotes_fechamento", "origem") => "manual".into(),
        ("lotes_fechamento", "detalhes") => lista("nome"),
        ("preparos", "resultado") => lista("cliente"),
        ("clientes", "anexo_simples") => "I".into(),
        ("honorarios", "reajuste") => "nenhum".into(),
        ("clientes", "atividades_presumido") => r#"[{"atividade":"servicos","parte_pontos":10000}]"#.into(),
        ("clientes", "comparacao_regimes") => r#"{"iss_pontos":500}"#.into(),
        ("clientes", "cnae") => "4721102".into(),
        ("clientes", "uf") => "SP".into(),
        ("carteira_leituras", "mapeamento") => serde_json::json!({"colunas": {}, "regimes": {marca: ""}}).to_string(),
        ("carteira_importacao_clientes", "acao") => "atualizado".into(),
        ("carteira_importacao_clientes", "antes" | "depois") => serde_json::json!({"nome": marca}).to_string(),
        ("pedidos_pendencia", "status") => "rascunho".into(),
        ("uso_ia", "origem") => "chat".into(),
        ("duplicidades", "decisao") => "manter".into(),
        ("piloto_ocorrencias", "tipo") => "outro".into(),
        ("oportunidades_decisoes", "decisao") => "aceita".into(),
        ("pedido_respostas", "canal") => "link".into(),
        ("arquivos_enviados", "armazenado") => "externo".into(),
        ("arquivos_enviados", "sha256") => sha.into(),
        ("movimentos_bancarios", "origem") => "banco".into(),
        ("email_entrada_mensagens", "situacao") => "quarentena".into(),
        ("rotinas", "plano") => serde_json::json!({"nome": marca, "clientes": [cliente, 999_999]}).to_string(),
        ("leituras_memorizadas", "empresas") => serde_json::json!([{"nome": marca}, {"nome": "Outra qualquer"}]).to_string(),
        _ => return None,
    })
}

/// Uma linha em cada tabela, com o nome e o CNPJ da empresa em toda coluna de texto. As colunas e
/// a ordem vêm do esquema: tabela nova entra sozinha (e o CHECK dela, em `valor_fixo`).
/// `do_escritorio` = nas tabelas em que a empresa é opcional, a linha fica sem empresa.
async fn semear(pool: &SqlitePool, armazem: &Armazem, escritorio: i64, nome: &str, cnpj: &str, do_escritorio: Option<i64>) -> i64 {
    let mut ids: BTreeMap<String, i64> = BTreeMap::from([("escritorios".into(), escritorio)]);
    let mut n = 0;
    if let Some(c) = do_escritorio {
        ids.insert("clientes".into(), c);
    }
    let mut faltam: Vec<&str> =
        TABELAS.iter().filter(|t| !matches!(t.exclusao, Exclusao::Guarda(_)) && !(do_escritorio.is_some() && t.nome == "clientes")).map(|t| t.nome).collect();
    while !faltam.is_empty() {
        let mut adiadas = Vec::new();
        for t in faltam.clone() {
            let fks = chaves(pool, t).await;
            if fks.iter().any(|(_, alvo, _)| !ids.contains_key(alvo) && alvo != t) {
                adiadas.push(t);
                continue;
            }
            let cliente = ids.get("clientes").copied().unwrap_or(0);
            let cols = colunas(pool, t).await;
            let opcional: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pragma_table_info(?) WHERE name = 'cliente_id' AND \"notnull\" = 0 AND pk = 0)").bind(t).fetch_one(pool).await.unwrap();
            if do_escritorio.is_some() && !(opcional && t != "usuarios") {
                ids.entry(t.into()).or_insert(0);
                continue;
            }
            let (mut nomes, mut valores): (Vec<String>, Vec<Value>) = (vec![], vec![]);
            let mut binario: Option<String> = None;
            for c in cols {
                n += 1;
                let marca = format!("{nome} {cnpj} {n}");
                let v = if c.name == "id" && c.pk == 1 && c.tipo == "INTEGER" {
                    continue;
                } else if t == "clientes" && c.name == "nome" {
                    nome.into()
                } else if t == "clientes" && c.name == "cnpj" {
                    cnpj.into()
                } else if c.name == "cliente_id" {
                    if do_escritorio.is_some() { Value::Null } else { cliente.into() }
                } else if let Some((_, alvo, _)) = fks.iter().find(|(de, ..)| *de == c.name) {
                    ids.get(alvo).copied().filter(|i| *i > 0).into()
                } else if SEGREDOS.contains(&c.name.as_str()) && c.tipo == "TEXT" {
                    format!("SEGREDO-{n}-{}", &cnpj[..9]).into()
                } else if c.tipo == "BLOB" {
                    binario = Some(c.name.clone());
                    continue;
                } else if c.tipo == "TEXT" {
                    let sha = if t == "arquivos_enviados" && c.name == "sha256" { armazem.guardar(marca.as_bytes()).await.unwrap() } else { String::new() };
                    valor_fixo(t, &c.name, cliente, &marca, &sha).unwrap_or(marca).into()
                } else {
                    1.into()
                };
                nomes.push(format!("\"{}\"", c.name));
                valores.push(v);
            }
            if let Some(b) = binario {
                nomes.push(b);
                valores.push(format!("{nome} em bytes").into());
            }
            let sql = format!(
                "INSERT INTO \"{t}\" ({}) SELECT {} RETURNING rowid",
                nomes.join(", "),
                (0..valores.len()).map(|i| format!("json_extract(?1, '$[{i}]')")).collect::<Vec<_>>().join(", ")
            );
            let sem_rowid: i64 = sqlx::query_scalar("SELECT wr FROM pragma_table_list(?)").bind(t).fetch_one(pool).await.unwrap();
            let sql = if sem_rowid == 1 { sql.replace("RETURNING rowid", "RETURNING 1") } else { sql };
            let id: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .bind(Value::Array(valores).to_string())
                .fetch_one(pool)
                .await
                .unwrap_or_else(|e| panic!("{t}: não consegui semear ({e}); se a tabela tem CHECK, diga um valor em valor_fixo"));
            ids.insert(t.into(), id);
        }
        assert!(adiadas.len() < faltam.len(), "chaves em círculo: {adiadas:?}");
        faltam = adiadas;
    }
    ids["clientes"]
}

/// Todas as linhas do banco: (tabela, linha em texto, binários inclusive).
async fn tudo(pool: &SqlitePool) -> Vec<(String, String)> {
    let mut saida = Vec::new();
    for t in tabelas_do_banco(pool).await {
        let cols: Vec<String> = colunas(pool, &t).await.into_iter().map(|c| format!("COALESCE(CAST(\"{}\" AS TEXT), '')", c.name)).collect();
        let linhas: Vec<String> =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT {} FROM \"{t}\"", cols.join(" || ' | ' || ")))).fetch_all(pool).await.unwrap();
        saida.extend(linhas.into_iter().map(|l| (t.clone(), l)));
    }
    saida
}

fn de(nome: &str, cnpj: &str) -> Procurada {
    Procurada::nova(&[nome.into()], &[cnpj.into()], &[])
}

async fn cenario() -> (SqlitePool, Armazem, i64, i64, i64, tempfile::TempDir) {
    let (pool, dir) = banco().await;
    let armazem = Armazem::pasta(&dir.path().join("arquivos")).unwrap();
    let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Contábil Exemplo') RETURNING id").fetch_one(&pool).await.unwrap();
    let a = semear(&pool, &armazem, esc, NOME_A, CNPJ_A, None).await;
    semear(&pool, &armazem, esc, NOME_A, "90.000.001/0001-38", Some(a)).await;
    let b = semear(&pool, &armazem, esc, NOME_B, CNPJ_B, None).await;
    (pool, armazem, esc, a, b, dir)
}

#[tokio::test]
async fn excluir_nao_deixa_rastro_em_tabela_nenhuma_nem_no_armazem() {
    let (pool, armazem, esc, a, b, dir) = cenario().await;
    let (procura_a, procura_b) = (de(NOME_A, CNPJ_A), de(NOME_B, CNPJ_B));
    // dado de B que cita A (venda entre as duas): é de B e fica
    sqlx::query("UPDATE lancamentos SET documento = ? WHERE cliente_id = ?").bind(format!("venda para {NOME_A}")).bind(b).execute(&pool).await.unwrap();

    let antes = tudo(&pool).await;
    for t in TABELAS.iter().filter(|t| !matches!(t.exclusao, Exclusao::Guarda(_))) {
        assert!(antes.iter().any(|(n, l)| n == t.nome && (procura_a.cita(l) || l.contains(&a.to_string()))), "{}: o teste não semeou a empresa", t.nome);
    }
    excluir(&pool, &armazem, a).await.unwrap();

    let depois = tudo(&pool).await;
    for (t, l) in &depois {
        assert!(!procura_a.cita(l) || (t == "lancamentos" && procura_b.cita(l)), "{t} ainda cita a empresa excluída: {l}");
    }
    for t in TABELAS.iter().filter(|t| t.exclusao == Exclusao::Apaga && t.nome != "clientes") {
        if colunas(&pool, t.nome).await.iter().any(|c| c.name == "cliente_id") {
            let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM \"{}\" WHERE cliente_id = ?", t.nome))).bind(a).fetch_one(&pool).await.unwrap();
            assert_eq!(n, 0, "{}", t.nome);
        }
    }
    for sha in armazem.listar().await.unwrap() {
        let bytes = armazem.ler(&sha).await.unwrap();
        assert!(!procura_a.cita(&String::from_utf8_lossy(&bytes)), "arquivo da empresa excluída continua guardado");
    }
    // a outra empresa: cada linha dela continua lá, igual
    for (t, l) in antes.iter().filter(|(_, l)| procura_b.cita(l)) {
        assert!(depois.contains(&(t.clone(), l.clone())), "{t}: linha da outra empresa mudou: {l}");
    }
    let vinculo: Vec<String> = sqlx::query_scalar("SELECT a.sha256 FROM arquivos_enviados a JOIN arquivo_clientes ac ON ac.arquivo_id = a.id WHERE ac.cliente_id = ?").bind(b).fetch_all(&pool).await.unwrap();
    assert!(procura_b.cita(&String::from_utf8_lossy(&armazem.ler(&vinculo[0]).await.unwrap())), "o arquivo da outra ficou");

    // o que fica na auditoria: a ação, a hora e o número; nada mais
    let (email, detalhe, cliente): (String, Option<String>, i64) =
        sqlx::query_as("SELECT usuario_email, detalhe, cliente_id FROM auditoria WHERE escritorio_id = ? AND cliente_id = ?").bind(esc).bind(a).fetch_one(&pool).await.unwrap();
    assert_eq!((email.as_str(), detalhe, cliente), ("pessoa da empresa excluída", None, a));
    let contagens: (i64, i64) = sqlx::query_as("SELECT (SELECT COUNT(*) FROM uso_ia), (SELECT COUNT(*) FROM piloto_ocorrencias)").fetch_one(&pool).await.unwrap();
    assert_eq!(contagens, (3, 3), "custo da IA e ocorrências continuam contando");

    // nem no espaço das linhas apagadas, dentro do arquivo do banco: só sobra a citação que é de B
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&pool).await.unwrap();
    let bruto = std::fs::read(dir.path().join("t.db")).unwrap();
    assert_eq!(bruto.windows(NOME_A.len()).filter(|w| *w == NOME_A.as_bytes()).count(), 1);
}

#[tokio::test]
async fn exporta_tudo_da_empresa_sem_segredo_e_sem_a_outra() {
    let (pool, armazem, _, a, b, _d) = cenario().await;
    // um arquivo que alimenta as duas
    sqlx::query("INSERT INTO arquivos_enviados (escritorio_id, nome, sha256, tamanho, bytes, impressao, armazenado) SELECT escritorio_id, 'carteira.xlsx', ?, 1, X'', 'x', 'externo' FROM clientes WHERE id = ?")
        .bind(armazem.guardar(format!("{NOME_A} e {NOME_B}").as_bytes()).await.unwrap())
        .bind(a)
        .execute(&pool)
        .await
        .unwrap();
    for c in [a, b] {
        sqlx::query("INSERT INTO arquivo_clientes (arquivo_id, cliente_id) SELECT id, ? FROM arquivos_enviados WHERE nome = 'carteira.xlsx'").bind(c).execute(&pool).await.unwrap();
    }
    // outro só dela, mas com uma empresa que o contador não quis gravar
    let ignorada: i64 = sqlx::query_scalar("INSERT INTO arquivos_enviados (escritorio_id, nome, sha256, tamanho, bytes, impressao, armazenado) SELECT escritorio_id, 'grupo.xlsx', ?, 1, X'', 'x', 'externo' FROM clientes WHERE id = ? RETURNING id")
        .bind(armazem.guardar(b"dela e de uma terceira").await.unwrap())
        .bind(a)
        .fetch_one(&pool)
        .await
        .unwrap();
    crate::memoria_leitura::vincular_arquivo(&pool, ignorada, a).await.unwrap();
    sqlx::query("INSERT INTO importacoes (escritorio_id, arquivo_id, nome, estado, resultado) SELECT escritorio_id, ?, 'grupo.xlsx', 'concluida', '{\"ignoradas\":[\"Terceira\"]}' FROM clientes WHERE id = ?").bind(ignorada).bind(a).execute(&pool).await.unwrap();
    let token = "ab".repeat(32);
    sqlx::query("UPDATE avisos SET corpo = ? WHERE cliente_id = ?").bind(format!("responda em https://exemplo.com/r/{token}")).bind(a).execute(&pool).await.unwrap();

    let mut zip = zip::ZipArchive::new(exportar(&pool, &armazem, a).await.unwrap()).unwrap();
    let nomes: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    let mut texto = BTreeMap::new();
    for n in &nomes {
        let mut t = String::new();
        zip.by_name(n).unwrap().read_to_string(&mut t).unwrap();
        assert!(!t.contains("SEGREDO-") && !t.contains(&token), "{n} traz segredo");
        assert!(!de(NOME_B, CNPJ_B).cita(&t), "{n} traz dado de outra empresa: {t}");
        if n.ends_with(".json") {
            let v: Value = serde_json::from_str(&t).unwrap_or_else(|e| panic!("{n}: {e}"));
            assert!(!v.as_array().unwrap().is_empty(), "{n} saiu vazio");
        }
        texto.insert(n.clone(), t);
    }
    for t in TABELAS {
        let saiu = nomes.contains(&format!("dados/{}.json", t.nome));
        assert_eq!(saiu, matches!(t.exportacao, Exportacao::Exporta(_)), "{}", t.nome);
    }
    assert!(texto["dados/lotes_fechamento_desta_empresa.json"].contains(NOME_A) && texto["dados/preparos_desta_empresa.json"].contains(NOME_A));
    assert_eq!(nomes.iter().filter(|n| n.starts_with("arquivos/")).count(), 1, "{nomes:?}");
    assert_eq!(nomes.iter().filter(|n| n.starts_with("anexos/")).count(), 1, "{nomes:?}");
    let leia = &texto["LEIA-ME.txt"];
    assert!(leia.contains("carteira.xlsx") && leia.contains("grupo.xlsx") && leia.contains("prévia"), "{leia}");

    // antes de excluir, o sócio vê o arquivo comum; depois, ele não existe mais
    let comuns = antes_de_excluir(&pool, a).await.unwrap();
    assert_eq!((comuns.len(), comuns[0].nome.as_str(), &comuns[0].outras), (1, "carteira.xlsx", &vec![NOME_B.to_string()]));
    excluir(&pool, &armazem, a).await.unwrap();
    assert_eq!(armazem.listar().await.unwrap().len(), 1, "sobra só o arquivo da outra");
}

#[tokio::test]
async fn arquivo_que_nao_abre_vira_aviso_no_leia_me() {
    let (pool, armazem, _, a, _, _d) = cenario().await;
    for sha in armazem.listar().await.unwrap() {
        armazem.apagar(&sha).await.unwrap();
    }
    let mut zip = zip::ZipArchive::new(exportar(&pool, &armazem, a).await.unwrap()).unwrap();
    let mut leia = String::new();
    zip.by_name("LEIA-ME.txt").unwrap().read_to_string(&mut leia).unwrap();
    assert!(leia.contains("ATENÇÃO: arquivos que não foi possível ler"), "{leia}");
    assert!(!zip.file_names().any(|n| n.unwrap().starts_with("arquivos/")));
}

#[tokio::test]
async fn regras_do_que_e_do_escritorio_inteiro() {
    let (pool, armazem, esc, a, b, _d) = cenario().await;
    let outro: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Outro') RETURNING id").fetch_one(&pool).await.unwrap();
    // conversas do escritório todo: deste (sem citar a empresa), de outro escritório e uma sem registro
    let mut conversas = Vec::new();
    for dono in [Some(esc), Some(outro), None] {
        let c: i64 = sqlx::query_scalar("INSERT INTO conversas (pergunta, resposta) VALUES ('quem mais atrasou?', 'uma deve R$ 9 mil') RETURNING id").fetch_one(&pool).await.unwrap();
        if let Some(d) = dono {
            sqlx::query("INSERT INTO uso_ia (escritorio_id, origem, modelo, referencia) VALUES (?, 'chat', 'm', ?)").bind(d).bind(format!("conversa:{c}")).execute(&pool).await.unwrap();
        }
        conversas.push(c);
    }
    // rotina só desta empresa sai; a de "todas" fica; nome antigo também some
    let plano = |ids: Value| serde_json::json!({"nome": "Pedidos", "clientes": ids}).to_string();
    for (nome, ids) in [("só dela", serde_json::json!([a])), ("das duas", serde_json::json!([a, b])), ("de todas", Value::Null)] {
        sqlx::query("INSERT INTO rotinas (escritorio_id, nome, plano, texto_original) VALUES (?, ?, ?, 'avise a Doceria Velha')").bind(esc).bind(nome).bind(plano(ids)).execute(&pool).await.unwrap();
    }
    sqlx::query("INSERT INTO auditoria (escritorio_id, usuario_email, metodo, caminho, cliente_id, status, detalhe) VALUES (?, 'ana@exemplo.com', 'PATCH', '/x', ?, 200, ?)")
        .bind(esc)
        .bind(a)
        .bind(format!("nome: Doceria Velha → {NOME_A}; CNPJ: não informado → 90.000.001/0001-38"))
        .execute(&pool)
        .await
        .unwrap();
    // importação em andamento segura a exclusão
    sqlx::query("UPDATE importacoes SET estado = 'gravando' WHERE cliente_id = ?").bind(a).execute(&pool).await.unwrap();
    assert!(matches!(excluir(&pool, &armazem, a).await, Err(ErroLgpd::Ocupado(_))));
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM clientes").fetch_one(&pool).await.unwrap(), 2, "nada saiu");
    sqlx::query("UPDATE importacoes SET estado = 'concluida'").execute(&pool).await.unwrap();

    excluir(&pool, &armazem, a).await.unwrap();
    let ficaram: Vec<i64> = sqlx::query_scalar("SELECT id FROM conversas WHERE cliente_id IS NULL").fetch_all(&pool).await.unwrap();
    assert_eq!(ficaram, conversas[1..], "sai a deste escritório; a de outro e a sem dono que não cita ficam");
    let rotinas: Vec<(String, String, Option<String>)> = sqlx::query_as("SELECT nome, plano, texto_original FROM rotinas WHERE nome LIKE '%d%s' ORDER BY id").fetch_all(&pool).await.unwrap();
    let texto = Some("avise a [empresa excluída]".to_string());
    assert_eq!(rotinas, vec![("das duas".into(), plano(serde_json::json!([b])), texto.clone()), ("de todas".into(), plano(Value::Null), texto)]);
    let leitura: String = sqlx::query_scalar("SELECT empresas FROM leituras_memorizadas ORDER BY id LIMIT 1").fetch_one(&pool).await.unwrap();
    assert_eq!(leitura, r#"[{"nome":"Outra qualquer"}]"#, "o desenho da planilha fica, a sugestão da empresa sai");
    // quem mexeu, da equipe, continua na auditoria
    let email: String = sqlx::query_scalar("SELECT usuario_email FROM auditoria WHERE metodo = 'PATCH' AND caminho = '/x'").fetch_one(&pool).await.unwrap();
    assert_eq!(email, "ana@exemplo.com");
    excluir(&pool, &armazem, a).await.unwrap(); // de novo: não faz nada
}

/// Medida, não conferência: `cargo test --release -p dados mede_empresa_grande -- --ignored --nocapture`.
/// 5 anos de uma empresa com 2 mil títulos por mês e 300 MB de arquivos.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn mede_empresa_grande() {
    let (pool, armazem, esc, a, b, _d) = cenario().await;
    sqlx::query("PRAGMA synchronous = OFF").execute(&pool).await.unwrap();
    for c in [a, b] {
        for (sql, n) in [
            ("INSERT INTO registros_brutos (ingestao_id, fonte_id, cliente_id, entidade, id_externo, payload, hash)
              SELECT i.id, i.fonte_id, i.cliente_id, 'lancamento', 'b' || s.value, json_object('descricao', 'Título ' || s.value, 'obs', hex(randomblob(150))), hex(randomblob(16))
              FROM ingestoes i, generate_series_ids s WHERE i.cliente_id = ?1", 120_000),
            ("INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, data_competencia, data_vencimento, status, fonte_id, id_externo)
              SELECT ?1, CASE s.value % 3 WHEN 0 THEN 'receita' ELSE 'despesa' END, 'Título ' || s.value, 100.5, date('2022-01-01', '+' || (s.value % 1800) || ' days'), date('2022-01-01', '+' || (s.value % 1800) || ' days'), 'pago',
                     (SELECT id FROM fontes WHERE cliente_id = ?1), 'l' || s.value FROM generate_series_ids s", 120_000),
        ] {
            let serie = format!("(WITH RECURSIVE n(value) AS (SELECT 1 UNION ALL SELECT value + 1 FROM n WHERE value < {n}) SELECT value FROM n)");
            sqlx::query(sqlx::AssertSqlSafe(sql.replace("generate_series_ids", &serie))).bind(c).execute(&pool).await.unwrap();
        }
    }
    for i in 0..30_u32 {
        let mut x = i + 1;
        let bytes: Vec<u8> = (0..10_000_000).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
        let id = crate::memoria_leitura::guardar_arquivo(&pool, &armazem, esc, &format!("{i}.xlsx"), &bytes, "x", None).await.unwrap();
        crate::memoria_leitura::vincular_arquivo(&pool, id, a).await.unwrap();
    }
    for i in 0..200_000 / 1000 {
        let v = Value::Array((0..1000).map(|j| (i * 1000 + j).into()).collect()).to_string();
        sqlx::query("INSERT INTO auditoria (escritorio_id, usuario_email, metodo, caminho, status, detalhe) SELECT ?, 'ana@exemplo.com', 'POST', '/api/clientes/' || value, 200, 'nome: Padaria → Mercado' FROM json_each(?)").bind(esc).bind(v).execute(&pool).await.unwrap();
    }
    let memoria = |campo: &str| -> u64 {
        std::fs::read_to_string("/proc/self/status").unwrap().lines().find(|l| l.starts_with(campo)).and_then(|l| l.split_whitespace().nth(1)).unwrap().parse::<u64>().unwrap() / 1024
    };
    let (antes, t) = (memoria("VmRSS"), std::time::Instant::now());
    // zera o pico para medir só a exportação
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let f = exportar(&pool, &armazem, a).await.unwrap();
    println!("exportar: {:?}, {} MB, memória {antes} MB → pico {} MB", t.elapsed(), f.metadata().unwrap().len() / 1_000_000, memoria("VmHWM"));
    println!("  da qual anônima agora: {} MB; do arquivo do banco mapeado: {} MB", memoria("RssAnon"), memoria("RssFile"));
    let t = std::time::Instant::now();
    excluir(&pool, &armazem, a).await.unwrap();
    println!("excluir: {:?}", t.elapsed());
}
