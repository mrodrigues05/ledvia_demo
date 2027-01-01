use std::time::Instant;

use super::*;
use crate::pipeline::testes::banco;

const EXEMPLOS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../frontend/public/exemplos/");

fn exemplo(nome: &str) -> Arquivo {
    let bytes = std::fs::read(format!("{EXEMPLOS}{nome}")).unwrap();
    abrir(nome, &bytes).unwrap()
}

fn csv(nome: &str, texto: &str) -> Arquivo {
    abrir(nome, texto.as_bytes()).unwrap()
}

async fn escritorio(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Escritório') RETURNING id").fetch_one(pool).await.unwrap()
}

/// CNPJ fictício válido a partir dos 12 primeiros caracteres.
fn cnpj(base: &str) -> String {
    (0..100).map(|n| format!("{base}{n:02}")).find(|c| cnpj_confere(c)).unwrap()
}

fn pedido(existentes: Existentes) -> Pedido {
    Pedido { mapeamento: None, existentes }
}

fn esperado(p: &Previa) -> Esperado {
    Esperado { novos: p.totais.novos, atualizar: p.totais.atualizar }
}

fn linha<'a>(p: &'a Previa, nome: &str) -> &'a LinhaPrevia {
    p.linhas.iter().find(|l| l.nome.starts_with(nome)).unwrap_or_else(|| panic!("sem a linha {nome}"))
}

async fn campo(pool: &SqlitePool, id: i64, col: &str) -> Option<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT CAST({col} AS TEXT) FROM clientes WHERE id = ?"))).bind(id).fetch_one(pool).await.unwrap()
}

async fn id_por_nome(pool: &SqlitePool, nome: &str) -> i64 {
    sqlx::query_scalar("SELECT id FROM clientes WHERE nome LIKE ? || '%'").bind(nome).fetch_one(pool).await.unwrap()
}

async fn quantos(pool: &SqlitePool, esc: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM clientes WHERE escritorio_id = ?").bind(esc).fetch_one(pool).await.unwrap()
}

#[test]
fn titulos_variados_viram_o_mesmo_campo() {
    let casos = [
        ("Razão Social", Campo::Nome),
        ("NOME EMPRESARIAL", Campo::Nome),
        ("Nome do Cliente", Campo::Nome),
        ("Nome Fantasia", Campo::Fantasia),
        ("CNPJ/CPF", Campo::Documento),
        ("CPF / CNPJ", Campo::Documento),
        ("Inscrição Estadual", Campo::InscricaoEstadual),
        ("I.E.", Campo::InscricaoEstadual),
        ("Insc. Municipal", Campo::InscricaoMunicipal),
        ("Regime Tributário", Campo::Regime),
        ("Tributação", Campo::Regime),
        ("Forma de Tributação", Campo::Regime),
        ("CNAE Principal", Campo::Cnae),
        ("Código CNAE", Campo::Cnae),
        ("Cód.", Campo::Codigo),
        ("Código da Empresa", Campo::Codigo),
        ("Município/UF", Campo::MunicipioUf),
        ("Cidade", Campo::Municipio),
        ("UF", Campo::Uf),
        ("Data de Abertura", Campo::Abertura),
        ("Início das Atividades", Campo::Abertura),
        ("Data Início Atividade", Campo::Abertura),
        ("E-mail do Responsável", Campo::Email),
        ("Telefone do responsável", Campo::Telefone),
        ("Nome do Responsável", Campo::Responsavel),
        ("Sócio Administrador", Campo::Responsavel),
        ("Situação", Campo::Situacao),
        ("Anexo do Simples", Campo::Anexo),
        ("Fator R", Campo::FatorR),
        ("Nº de Empregados", Campo::Folha),
    ];
    let errados: Vec<_> = casos
        .iter()
        .filter(|(t, c)| campo_do_titulo(t).map(|x| x.0) != Some(*c))
        .map(|(t, c)| (*t, *c, campo_do_titulo(t)))
        .collect();
    assert!(errados.is_empty(), "{errados:?}");
    assert_eq!(campo_do_titulo("Observações"), None);
    assert_eq!(campo_do_titulo(""), None);
    // dois títulos para o mesmo campo: fica o sinônimo exato
    let cab: Vec<String> = ["CPF do sócio", "Razão Social", "CNPJ", "Cliente desde"].map(String::from).to_vec();
    let m = sugerir(&cab);
    assert_eq!((m.get(&Campo::Documento), m.get(&Campo::Nome)), (Some(&2), Some(&1)));
}

#[test]
fn documento_confere_o_digito_verificador() {
    let ok = |v: &str| ler_documento(v).unwrap().unwrap();
    assert_eq!(ok("90.100.001/0001-09"), ("90100001000109".into(), None));
    // alfanumérico (Receita, desde julho de 2026), em minúsculas e com pontuação
    assert_eq!(ok("12.abc.345/0001-88").0, "12ABC345000188");
    assert_eq!(ok("111.444.777-35").0, "11144477735");
    // o Excel tirou o zero do começo
    let (d, aviso) = ok("1234567000195");
    assert_eq!(d, "01234567000195");
    assert!(aviso.unwrap().contains("zeros"));
    assert_eq!(ler_documento("").unwrap(), None);
    assert_eq!(ler_documento("ISENTO").unwrap(), None);
    for ruim in ["90.100.001/0001-08", "12.ABC.345/0001-89", "111.444.777-36", "00.000.000/0000-00", "111.111.111-11", "123", "12.ABC.345/0001"] {
        assert!(ler_documento(ruim).is_err(), "{ruim}");
    }
    assert!(ler_documento("90.100.001/0001-08").unwrap_err().contains("dígito verificador"));
}

#[test]
fn nomes_de_regime_comuns() {
    for (v, r) in [
        ("Simples Nacional", Some("simples_nacional")),
        ("SN", Some("simples_nacional")),
        ("Simples Nacional - Excesso de sublimite", Some("simples_nacional")),
        ("SIMEI", Some("mei")),
        ("Simples Nacional - MEI", Some("mei")),
        ("Microempreendedor Individual", Some("mei")),
        ("Lucro Presumido", Some("lucro_presumido")),
        ("Presumido", Some("lucro_presumido")),
        ("LP", Some("lucro_presumido")),
        ("Lucro Real Trimestral", Some("lucro_real")),
        ("lucro_real", Some("lucro_real")),
        ("Imune", None),
        ("Lucro Arbitrado", None),
        ("Não optante pelo Simples", None),
        ("2", None),
    ] {
        assert_eq!(ler_regime(v), r, "{v}");
    }
    assert_eq!(ler_anexo("Anexo III").unwrap(), (Some("III"), None));
    assert_eq!(ler_anexo("5").unwrap(), (Some("V"), None));
    assert_eq!(ler_anexo("V - fator R").unwrap(), (Some("V"), Some(true)));
    assert_eq!(ler_anexo("III ou V").unwrap(), (Some("III"), Some(true)));
    assert!(ler_anexo("VI").is_err());
}

#[tokio::test]
async fn os_tres_arquivos_de_exemplo() {
    let (pool, _d) = banco().await;
    let esc = escritorio(&pool).await;

    // estilo Domínio: ; e Windows-1252, título no topo, cabeçalho repetido no meio, total no fim
    let p = previa(&pool, esc, &exemplo("carteira-estilo-dominio.csv"), &Pedido::default()).await.unwrap();
    assert_eq!((p.linha_cabecalho, p.lembrada.is_none()), (4, true));
    assert_eq!(p.totais, Totais { linhas: 13, novos: 9, atualizar: 0, iguais: 0, pular: 0, erros: 2, ignoradas: 2 });
    for (c, i) in [(Campo::Codigo, 0), (Campo::Nome, 1), (Campo::Fantasia, 2), (Campo::Documento, 3), (Campo::Regime, 8), (Campo::Abertura, 9), (Campo::Situacao, 10)] {
        assert_eq!(p.mapeamento.colunas.get(&c), Some(&i), "{c:?}");
    }
    assert_eq!(linha(&p, "Transportes").erros, ["CNPJ 90.100.007/0001-79 com dígito verificador errado"]);
    assert!(linha(&p, "Associação").erros[0].contains("regime \"Imune\" desconhecido"));
    assert_eq!(linha(&p, "Confecções").acao, Acao::Ignorar);
    assert_eq!(linha(&p, "Total de empresas").acao, Acao::Ignorar);
    let estudio = linha(&p, "Estúdio");
    assert_eq!((estudio.acao, estudio.documento.as_deref()), (Acao::Novo, Some("12.ABC.345/0001-88")));
    let ana = linha(&p, "Ana Lima");
    assert_eq!((ana.regime.as_deref(), ana.falta.clone()), (Some("mei"), vec!["atividade do MEI".to_string(), "CNAE".into()]));
    assert_eq!(linha(&p, "Padaria").falta, ["anexo do Simples", "CNAE"]);
    let regimes: Vec<_> = p.regimes.iter().map(|r| (r.valor.as_str(), r.origem, r.linhas)).collect();
    assert!(regimes.contains(&("Imune", "desconhecido", 1)) && regimes.contains(&("Simples Nacional", "lido", 5)), "{regimes:?}");

    // genérico (vírgula, UTF-8): CPF, número sem o zero, repetido, regime desconhecido, e-mail e telefone ruins
    let p = previa(&pool, esc, &exemplo("carteira-generica.csv"), &Pedido::default()).await.unwrap();
    assert_eq!(p.totais, Totais { linhas: 8, novos: 6, atualizar: 0, iguais: 0, pular: 0, erros: 2, ignoradas: 0 });
    assert_eq!(linha(&p, "Bar do Porto Ltda (filial").erros, ["mesmo CNPJ/CPF da linha 6"]);
    assert!(linha(&p, "Gráfica").erros[0].contains("Lucro Arbitrado"));
    assert_eq!(linha(&p, "Rafael").documento.as_deref(), Some("111.444.777-35"));
    let bar = linha(&p, "Bar do Porto Ltda");
    assert_eq!(bar.avisos.len(), 2, "{:?}", bar.avisos);
    assert_eq!(p.mapeamento.colunas.get(&Campo::MunicipioUf), Some(&4));

    // Excel do escritório: CNPJ como número, anexo com fator R no texto, folha pelo número de empregados
    let p = previa(&pool, esc, &exemplo("carteira-escritorio.xlsx"), &Pedido::default()).await.unwrap();
    assert_eq!((p.aba.as_str(), p.linha_cabecalho, p.totais.novos, p.totais.erros), ("Clientes", 3, 5, 0));
    assert_eq!(linha(&p, "Clínica").falta, ["fator R", "data de abertura", "CNAE"]);
    assert_eq!(linha(&p, "Escritório Traço").falta, ["data de abertura", "CNAE"]);
    assert!(linha(&p, "Distribuidora").avisos[0].contains("zeros"));
    assert_eq!(linha(&p, "Studio").falta, ["anexo do Simples", "data de abertura", "CNAE"]);
    let resumo: Vec<_> = p.pendencias.iter().map(|r| (r.item.as_str(), r.clientes)).collect();
    assert_eq!(resumo, [("anexo do Simples", 1), ("fator R", 1), ("data de abertura", 4), ("CNAE", 5)]);
    assert_eq!(quantos(&pool, esc).await, 0, "a prévia não grava nada");
}

#[tokio::test]
async fn importa_atualiza_ou_pula_e_desfaz() {
    let (pool, _d) = banco().await;
    let esc = escritorio(&pool).await;
    let outro = escritorio(&pool).await;
    // o mesmo CNPJ em outro escritório não é "já existe"
    sqlx::query("INSERT INTO clientes (nome, cnpj, escritorio_id) VALUES ('Padaria de outro escritório', '90100001000109', ?)").bind(outro).execute(&pool).await.unwrap();

    let dominio = exemplo("carteira-estilo-dominio.csv");
    let p = previa(&pool, esc, &dominio, &Pedido::default()).await.unwrap();
    let r = importar(&pool, esc, None, &dominio, &Pedido::default(), esperado(&p)).await.unwrap();
    assert_eq!((r.criados, r.atualizados, r.erros, r.ignoradas), (9, 0, 2, 2));
    assert_eq!(quantos(&pool, esc).await, 9);
    let padaria = id_por_nome(&pool, "Padaria Grão").await;
    assert_eq!(campo(&pool, padaria, "cnpj").await.as_deref(), Some("90100001000109"));
    assert_eq!(campo(&pool, padaria, "regime_tributario").await.as_deref(), Some("simples_nacional"));
    assert_eq!(campo(&pool, padaria, "data_abertura").await.as_deref(), Some("2019-03-15"));
    assert_eq!(campo(&pool, padaria, "codigo_origem").await.as_deref(), Some("1"));
    assert_eq!(campo(&pool, padaria, "municipio").await.as_deref(), Some("Campinas"));
    assert_eq!(campo(&pool, id_por_nome(&pool, "Estúdio").await, "cnpj").await.as_deref(), Some("12ABC345000188"));
    assert_eq!(r.pendencias.len(), 9);

    // o mesmo arquivo de novo: tudo já existe
    let p = previa(&pool, esc, &dominio, &pedido(Existentes::Atualizar)).await.unwrap();
    assert_eq!((p.totais.novos, p.totais.iguais), (0, 9));
    assert!(p.lembrada.is_some(), "a estrutura ficou lembrada");
    assert!(matches!(importar(&pool, esc, None, &dominio, &pedido(Existentes::Atualizar), esperado(&p)).await, Err(ErroCarteira::Invalido(_))));

    // um mês aprovado na oficina: o regime não muda pela importação
    let oficina = id_por_nome(&pool, "Oficina").await;
    sqlx::query("INSERT INTO fechamentos (cliente_id, competencia, gerado_por, metricas, explicacao, status) VALUES (?, '2026-10', 'regras', '{}', '{}', 'revisado')")
        .bind(oficina)
        .execute(&pool)
        .await
        .unwrap();
    let generico = exemplo("carteira-generica.csv");
    let extra = csv(
        "extra.csv",
        &format!("Razão Social;CNPJ;Regime;Inscrição Estadual\nOficina Roda Firme Ltda;{};Simples Nacional;999.999.999.999\n", "90.100.002/0001-45"),
    );
    let p = previa(&pool, esc, &extra, &pedido(Existentes::Atualizar)).await.unwrap();
    let l = &p.linhas[0];
    assert_eq!((l.acao, l.cliente_id), (Acao::Atualizar, Some(oficina)));
    assert_eq!(l.mudancas, ["inscrição estadual: 234.567.891.112 → 999.999.999.999"]);
    assert!(l.avisos[0].contains("há mês aprovado"), "{:?}", l.avisos);
    // pular: nada muda
    let p = previa(&pool, esc, &extra, &pedido(Existentes::Pular)).await.unwrap();
    assert_eq!((p.totais.pular, p.totais.atualizar, p.linhas[0].acao), (1, 0, Acao::Pular));

    // o genérico com "atualizar": a padaria ganha CNAE e o contato; os outros entram
    let p = previa(&pool, esc, &generico, &pedido(Existentes::Atualizar)).await.unwrap();
    assert_eq!((p.totais.novos, p.totais.atualizar), (5, 1));
    let lp = linha(&p, "Padaria");
    assert_eq!(lp.acao, Acao::Atualizar);
    assert!(lp.mudancas.contains(&"CNAE: não informado → 1091-1/02".to_string()), "{:?}", lp.mudancas);
    // esperado diferente do que a base mostra agora: não grava
    let errado = Esperado { novos: 4, atualizar: 1 };
    assert!(matches!(importar(&pool, esc, None, &generico, &pedido(Existentes::Atualizar), errado).await, Err(ErroCarteira::Mudou(_))));
    assert_eq!(quantos(&pool, esc).await, 9);
    let r = importar(&pool, esc, None, &generico, &pedido(Existentes::Atualizar), esperado(&p)).await.unwrap();
    assert_eq!((r.criados, r.atualizados), (5, 1));
    assert_eq!(campo(&pool, padaria, "cnae").await.as_deref(), Some("1091102"));
    assert_eq!(campo(&pool, padaria, "responsavel_email").await.as_deref(), Some("marcos@graodourado.exemplo"));
    assert_eq!(campo(&pool, padaria, "responsavel_telefone").await.as_deref(), Some("19998765432"));
    assert_eq!(campo(&pool, id_por_nome(&pool, "Rafael").await, "cnpj").await.as_deref(), Some("11144477735"));
    assert_eq!(campo(&pool, id_por_nome(&pool, "Ateliê").await, "regime_tributario").await.as_deref(), Some("mei"));

    // depois da importação: alguém troca o e-mail da padaria e envia dados do escritório de arquitetura
    sqlx::query("UPDATE clientes SET responsavel_email = 'novo@graodourado.exemplo' WHERE id = ?").bind(padaria).execute(&pool).await.unwrap();
    let traco = id_por_nome(&pool, "Escritório Traço").await;
    sqlx::query("INSERT INTO fontes (cliente_id, tipo, nome) VALUES (?, 'planilha', 'Planilha')").bind(traco).execute(&pool).await.unwrap();

    let lista = listar(&pool, esc).await.unwrap();
    assert_eq!((lista.len(), lista[0].criados, lista[0].atualizados), (2, 5, 1));
    assert!(listar(&pool, outro).await.unwrap().is_empty());
    assert!(matches!(desfazer(&pool, outro, r.importacao_id).await, Err(ErroCarteira::NaoEncontrado(_))));
    let d = desfazer(&pool, esc, r.importacao_id).await.unwrap();
    assert_eq!((d.apagados, d.restaurados), (4, 1));
    let motivos: Vec<_> = d.mantidos.iter().map(|m| (m.nome.as_str(), m.motivo.as_str())).collect();
    assert_eq!(
        motivos,
        [
            ("Padaria Grão Dourado Ltda", "mudado depois da importação, ficou como está: e-mail do responsável"),
            ("Escritório Traço Fino Arquitetura Ltda", "já tem trabalho depois da importação (dados enviados)"),
        ]
    );
    assert_eq!(quantos(&pool, esc).await, 10);
    assert_eq!(campo(&pool, padaria, "cnae").await, None, "voltou ao que era");
    assert_eq!(campo(&pool, padaria, "responsavel_telefone").await, None);
    assert_eq!(campo(&pool, padaria, "responsavel_email").await.as_deref(), Some("novo@graodourado.exemplo"), "o que mudou depois fica");
    assert!(matches!(desfazer(&pool, esc, r.importacao_id).await, Err(ErroCarteira::Invalido(_))), "só desfaz uma vez");
    assert!(listar(&pool, esc).await.unwrap()[0].desfeita_em.is_some());
    // o cliente do outro escritório nunca foi tocado
    assert_eq!(sqlx::query_scalar::<_, String>("SELECT nome FROM clientes WHERE escritorio_id = ?").bind(outro).fetch_one(&pool).await.unwrap(), "Padaria de outro escritório");

    // a lista de pendências da carteira sai do cadastro gravado
    let pend = pendencias(&pool, esc).await.unwrap();
    assert_eq!(pend.len(), 10);
    assert_eq!(pend.iter().find(|p| p.cliente_id == oficina).unwrap().falta, ["CNAE"]);
}

#[tokio::test]
async fn regime_desconhecido_o_escritorio_diz_qual_e_e_fica_lembrado() {
    let (pool, _d) = banco().await;
    let esc = escritorio(&pool).await;
    let texto = format!(
        "Empresa;Doc;Trib.;Folha\nAlfa Serviços Ltda;{};1;sim\nBeta Comércio Ltda;{};2;não\nGama Ltda;{};1;3\nDelta Ltda;{};9;\n",
        cnpj("901000200001"),
        cnpj("901000210001"),
        cnpj("901000220001"),
        cnpj("901000230001")
    );
    let arq = csv("codigos.csv", &texto);
    let p = previa(&pool, esc, &arq, &Pedido::default()).await.unwrap();
    // "Trib." e "Doc" não são sinônimos: o escritório escolhe as colunas
    assert_eq!(p.mapeamento.colunas.get(&Campo::Regime), None);
    assert_eq!(p.mapeamento.colunas.get(&Campo::Folha), Some(&3));
    let mut m = p.mapeamento.clone();
    m.colunas.insert(Campo::Documento, 1);
    m.colunas.insert(Campo::Regime, 2);
    let p = previa(&pool, esc, &arq, &Pedido { mapeamento: Some(m.clone()), existentes: Existentes::Pular }).await.unwrap();
    assert_eq!((p.totais.novos, p.totais.erros), (0, 4), "códigos de regime: o sistema não adivinha");
    assert_eq!(p.regimes.iter().map(|r| (r.valor.as_str(), r.linhas)).collect::<Vec<_>>(), [("1", 2), ("2", 1), ("9", 1)]);
    m.regimes.insert("1".into(), "simples_nacional".into());
    m.regimes.insert("2".into(), "lucro_presumido".into());
    // "9" = o escritório não sabe: entra sem regime, e o regime vira pendência
    m.regimes.insert("9".into(), String::new());
    let pedido = Pedido { mapeamento: Some(m.clone()), existentes: Existentes::Pular };
    let p = previa(&pool, esc, &arq, &pedido).await.unwrap();
    assert_eq!((p.totais.novos, p.totais.erros), (4, 0));
    assert_eq!(linha(&p, "Delta").falta, ["regime", "CNAE"]);
    assert!(p.regimes.iter().all(|r| r.origem == "escolhido"));
    // mapeamento inválido é recusado
    let mut ruim = m.clone();
    ruim.colunas.insert(Campo::Nome, 1);
    assert!(matches!(previa(&pool, esc, &arq, &Pedido { mapeamento: Some(ruim), existentes: Existentes::Pular }).await, Err(ErroCarteira::Invalido(_))));
    let mut ruim = m.clone();
    ruim.regimes.insert("1".into(), "isento".into());
    assert!(previa(&pool, esc, &arq, &Pedido { mapeamento: Some(ruim), existentes: Existentes::Pular }).await.is_err());

    importar(&pool, esc, None, &arq, &pedido, esperado(&p)).await.unwrap();
    let gama = id_por_nome(&pool, "Gama").await;
    assert_eq!(campo(&pool, gama, "tem_folha").await.as_deref(), Some("1"), "3 empregados");
    assert_eq!(campo(&pool, id_por_nome(&pool, "Beta").await, "regime_tributario").await.as_deref(), Some("lucro_presumido"));

    // o arquivo do mês seguinte, com o mesmo cabeçalho e outro título: já vem com as colunas e os regimes
    let seguinte = csv("codigos-2.csv", &format!("Empresa;Doc;Trib.;Folha\nÉpsilon Ltda;{};2;não\n", cnpj("901000240001")));
    let p = previa(&pool, esc, &seguinte, &Pedido::default()).await.unwrap();
    assert_eq!(p.lembrada.as_ref().map(|l| (l.exemplo.as_deref(), l.usos)), Some((Some("codigos.csv"), 1)));
    assert_eq!(p.mapeamento, m);
    assert_eq!((p.totais.novos, p.linhas[0].regime.as_deref()), (1, Some("lucro_presumido")));
    // outro escritório não vê a memória deste
    let outro = escritorio(&pool).await;
    assert!(previa(&pool, outro, &seguinte, &Pedido::default()).await.unwrap().lembrada.is_none());
}

#[tokio::test]
async fn cliente_sem_cnpj_e_achado_pelo_nome_uma_vez_so() {
    let (pool, _d) = banco().await;
    let esc = escritorio(&pool).await;
    let id: i64 = sqlx::query_scalar("INSERT INTO clientes (nome, escritorio_id) VALUES ('Padaria Central Ltda', ?) RETURNING id").bind(esc).fetch_one(&pool).await.unwrap();
    let texto = format!("Razão Social;CNPJ\nPadaria Central Ltda;{}\nPADARIA CENTRAL LTDA.;{}\n", cnpj("901000400001"), cnpj("901000410001"));
    let arq = csv("p.csv", &texto);
    let p = previa(&pool, esc, &arq, &pedido(Existentes::Atualizar)).await.unwrap();
    assert_eq!((p.linhas[0].acao, p.linhas[0].cliente_id), (Acao::Atualizar, Some(id)));
    assert_eq!(p.linhas[0].mudancas, [format!("CNPJ: não informado → {}", formatar_documento(&cnpj("901000400001")))]);
    assert_eq!(p.linhas[1].erros, ["é o mesmo cliente da linha 2 (pelo nome); confira o CNPJ"]);
    importar(&pool, esc, None, &arq, &pedido(Existentes::Atualizar), esperado(&p)).await.unwrap();
    assert_eq!(campo(&pool, id, "cnpj").await, Some(cnpj("901000400001")));
}

#[tokio::test]
async fn arquivo_sem_cabecalho_ou_sem_nome() {
    let (pool, _d) = banco().await;
    let esc = escritorio(&pool).await;
    let sem = csv("x.csv", "1;2;3\n4;5;6\n");
    assert!(matches!(previa(&pool, esc, &sem, &Pedido::default()).await, Err(ErroCarteira::Invalido(m)) if m.contains("linha de títulos")));
    // sem coluna de nome: a prévia sai, para o escritório escolher a coluna; nada entra assim
    let so_cnpj = csv("y.csv", &format!("CNPJ;Regime\n{};Simples\n", cnpj("901000300001")));
    let p = previa(&pool, esc, &so_cnpj, &Pedido::default()).await.unwrap();
    assert!(p.avisos[0].contains("nome"), "{:?}", p.avisos);
    assert_eq!((p.totais.novos, p.totais.erros, p.linhas[0].erros.clone()), (0, 1, vec!["sem nome (razão social)".to_string()]));
    assert!(matches!(importar(&pool, esc, None, &so_cnpj, &Pedido::default(), Esperado::default()).await, Err(ErroCarteira::Invalido(_))));
}

/// 2.000 clientes: prévia, gravação e desfazer têm de ser rápidos.
#[tokio::test]
async fn dois_mil_clientes() {
    let (pool, _d) = banco().await;
    let esc = escritorio(&pool).await;
    let regimes = ["Simples Nacional", "Lucro Presumido", "Lucro Real", "MEI"];
    let mut texto = String::from("Código;Razão Social;CNPJ;Regime de Tributação;CNAE;Município/UF;Data de abertura;E-mail\n");
    for i in 0..2_000 {
        let c = cnpj(&format!("9{i:07}0001"));
        texto.push_str(&format!("{i};Empresa Fictícia {i} Ltda;{c};{};4721-1/02;Campinas/SP;01/02/2020;contato{i}@exemplo.com.br\n", regimes[i % 4]));
    }
    let arq = csv("grande.csv", &texto);

    let t = Instant::now();
    let p = previa(&pool, esc, &arq, &Pedido::default()).await.unwrap();
    let t_previa = t.elapsed();
    assert_eq!((p.totais.novos, p.totais.erros), (2_000, 0));

    let t = Instant::now();
    let r = importar(&pool, esc, None, &arq, &Pedido::default(), esperado(&p)).await.unwrap();
    let t_importar = t.elapsed();
    assert_eq!(r.criados, 2_000);
    assert_eq!(quantos(&pool, esc).await, 2_000);

    // de novo, com "atualizar": tudo igual
    let t = Instant::now();
    let p = previa(&pool, esc, &arq, &pedido(Existentes::Atualizar)).await.unwrap();
    let t_previa2 = t.elapsed();
    assert_eq!(p.totais.iguais, 2_000);

    let t = Instant::now();
    let d = desfazer(&pool, esc, r.importacao_id).await.unwrap();
    let t_desfazer = t.elapsed();
    assert_eq!(d.apagados, 2_000);
    assert_eq!(quantos(&pool, esc).await, 0);

    println!("2.000 clientes: prévia {t_previa:?}, gravação {t_importar:?}, prévia com todos existentes {t_previa2:?}, desfazer {t_desfazer:?}");
    // folga larga para a compilação de teste (sem otimização) e máquina ocupada
    for (o_que, t) in [("prévia", t_previa), ("gravação", t_importar), ("prévia 2", t_previa2), ("desfazer", t_desfazer)] {
        assert!(t.as_secs_f64() < 5.0, "{o_que} levou {t:?}");
    }
}
