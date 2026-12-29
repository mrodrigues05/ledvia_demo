//! Edição do cadastro do cliente: nome, CNPJ, regime, segmento e data de abertura.
//!
//! O regime é lido na hora por quem calcula (DAS, decisão de março, oportunidades, checklist), então
//! trocar já vale. O CNPJ não: ao ler o XML, ele diz se a nota é venda, compra ou de outra empresa,
//! e isso fica gravado na nota. Por isso a troca do CNPJ relê as notas da camada bruta na MESMA
//! transação: ou muda tudo, ou nada muda.
//!
//! O fechamento aprovado guarda os próprios números e não é tocado aqui. Quando a troca mexe em nota
//! ou em conta de mês aprovado, a primeira chamada desfaz tudo e devolve o [`Efeito`]; só grava com
//! `confirmar`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::pipeline::{self, Cliente, ErroPipeline};
use crate::util::formatar_documento;

/// `None` = não mexe no campo; texto vazio = apaga.
#[derive(Debug, Default, Clone)]
pub struct Edicao {
    pub nome: Option<String>,
    pub cnpj: Option<String>,
    pub regime_tributario: Option<String>,
    pub segmento: Option<String>,
    /// AAAA-MM-DD.
    pub data_abertura: Option<String>,
}

/// O que a troca do CNPJ faz com as notas já lidas de XML.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct EfeitoNotas {
    pub lidas: i64,
    /// Notas que trocam de lado (venda, compra) ou deixam de valer ou passam a valer.
    pub mudam: i64,
    /// Notas em que o CNPJ do cliente não aparece.
    pub de_outras_antes: i64,
    pub de_outras_depois: i64,
    /// Total de vendas pelas notas válidas, todos os meses.
    pub vendas_antes_centavos: i64,
    pub vendas_depois_centavos: i64,
    pub meses: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Efeito {
    pub muda_regime: bool,
    /// A data de abertura muda o RBT12 do 1º ano: DAS e comparação de regimes, feitos na hora.
    pub muda_abertura: bool,
    /// Meses aprovados com conta feita na hora (DAS, checklist) ou nota afetada pela troca.
    pub meses_aprovados: Vec<String>,
    pub notas: Option<EfeitoNotas>,
}

#[derive(Debug)]
pub enum Resultado {
    /// Nada foi gravado: falta confirmar.
    Confirmar(Efeito),
    /// `detalhe` = o que mudou, de → para, para a auditoria. Vazio = nada mudou.
    Salvo { cliente: Cliente, detalhe: String },
}

fn rotulo_regime(r: &str) -> String {
    match r {
        "simples_nacional" => "Simples Nacional",
        "lucro_presumido" => "Lucro Presumido",
        "lucro_real" => "Lucro Real",
        "mei" => "MEI",
        outro => outro,
    }
    .to_string()
}

fn detalhar(antes: &Cliente, depois: &Cliente) -> String {
    let campo = |nome: &str, a: Option<String>, b: Option<String>| {
        let t = |v: Option<String>| v.unwrap_or_else(|| "não informado".into());
        (a != b).then(|| format!("{nome}: {} → {}", t(a), t(b)))
    };
    let cnpj = |c: &Cliente| c.cnpj.as_deref().map(formatar_documento);
    let regime = |c: &Cliente| c.regime_tributario.as_deref().map(rotulo_regime);
    [
        campo("nome", Some(antes.nome.clone()), Some(depois.nome.clone())),
        campo("CNPJ", cnpj(antes), cnpj(depois)),
        campo("regime", regime(antes), regime(depois)),
        campo("segmento", antes.segmento.clone(), depois.segmento.clone()),
        campo("data de abertura", antes.data_abertura.as_deref().map(data_br), depois.data_abertura.as_deref().map(data_br)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("; ")
}

fn data_br(d: &str) -> String {
    match (d.get(..4), d.get(5..7), d.get(8..10)) {
        (Some(a), Some(m), Some(dia)) => format!("{dia}/{m}/{a}"),
        _ => d.to_string(),
    }
}

/// Data de abertura: vazio apaga; senão AAAA-MM-DD de um dia que existe, de 1900 até hoje.
pub fn validar_data(d: &str) -> Result<Option<String>, ErroPipeline> {
    let d = d.trim();
    if d.is_empty() {
        return Ok(None);
    }
    let invalida = || ErroPipeline::Invalido("data de abertura inválida; use AAAA-MM-DD".into());
    let b = d.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return Err(invalida());
    }
    let n = |r: std::ops::Range<usize>| d.get(r).and_then(|t| t.parse::<u32>().ok());
    let (Some(a), Some(m), Some(dia)) = (n(0..4), n(5..7), n(8..10)) else { return Err(invalida()) };
    let bissexto = a % 4 == 0 && (a % 100 != 0 || a % 400 == 0);
    let ultimo = match m {
        2 if bissexto => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    if a < 1900 || dia == 0 || dia > ultimo {
        return Err(invalida());
    }
    let hoje = chrono::Local::now().format("%Y-%m-%d").to_string();
    if d > hoje.as_str() {
        return Err(ErroPipeline::Invalido("a data de abertura não pode ser depois de hoje".into()));
    }
    Ok(Some(d.to_string()))
}

/// Como cada nota está gravada: mês e o que decide se ela conta e de que lado.
#[derive(PartialEq, sqlx::FromRow)]
struct Nota {
    id: i64,
    mes: String,
    tipo: String,
    situacao: Option<String>,
    venda_centavos: Option<i64>,
    compra_centavos: Option<i64>,
}

async fn notas(tx: &mut Transaction<'_, Sqlite>, cliente_id: i64) -> Result<(BTreeMap<i64, Nota>, i64), sqlx::Error> {
    let linhas: Vec<Nota> = sqlx::query_as(
        "SELECT n.id, substr(n.data_emissao, 1, 7) AS mes, n.tipo, n.situacao, n.venda_centavos, n.compra_centavos
         FROM notas_fiscais n JOIN fontes f ON f.id = n.fonte_id WHERE n.cliente_id = ? AND f.tipo = ?",
    )
    .bind(cliente_id)
    .bind(pipeline::FONTE_LIDA_PELO_CNPJ)
    .fetch_all(&mut **tx)
    .await?;
    let vendas: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(venda_centavos), 0) FROM vw_notas_validas WHERE cliente_id = ?").bind(cliente_id).fetch_one(&mut **tx).await?;
    Ok((linhas.into_iter().map(|n| (n.id, n)).collect(), vendas))
}

/// Relê as notas com o CNPJ que já está gravado no cliente e diz o que mudou.
async fn reler_notas(tx: &mut Transaction<'_, Sqlite>, cliente_id: i64) -> Result<Option<EfeitoNotas>, ErroPipeline> {
    // leitura em andamento começou com o CNPJ antigo e gravaria por cima
    let lendo: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ingestoes i JOIN fontes f ON f.id = i.fonte_id
          WHERE i.cliente_id = ? AND f.tipo = ? AND i.status = 'executando' AND i.iniciada_em > datetime('now', '-10 minutes'))",
    )
    .bind(cliente_id)
    .bind(pipeline::FONTE_LIDA_PELO_CNPJ)
    .fetch_one(&mut **tx)
    .await?;
    if lendo {
        return Err(ErroPipeline::Invalido("há notas fiscais sendo lidas agora; espere terminar e salve o CNPJ de novo".into()));
    }
    let (antes, vendas_antes_centavos) = notas(tx, cliente_id).await?;
    if antes.is_empty() {
        return Ok(None);
    }
    pipeline::reler_pelo_cnpj(tx, cliente_id).await?;
    let (depois, vendas_depois_centavos) = notas(tx, cliente_id).await?;
    let de_outras = |v: &BTreeMap<i64, Nota>| v.values().filter(|n| n.situacao.as_deref() == Some("de_terceiros")).count() as i64;
    let mudaram: Vec<&Nota> = depois.iter().filter(|(id, n)| antes.get(id) != Some(n)).map(|(_, n)| n).collect();
    Ok(Some(EfeitoNotas {
        lidas: antes.len() as i64,
        mudam: mudaram.len() as i64,
        de_outras_antes: de_outras(&antes),
        de_outras_depois: de_outras(&depois),
        vendas_antes_centavos,
        vendas_depois_centavos,
        meses: mudaram.iter().map(|n| n.mes.clone()).collect::<BTreeSet<_>>().into_iter().collect(),
    }))
}

/// Edita o cadastro. Sem `confirmar`, a troca que afeta nota lida ou mês aprovado não é gravada.
pub async fn editar(pool: &SqlitePool, id: i64, e: &Edicao, confirmar: bool) -> Result<Resultado, ErroPipeline> {
    // trava de escrita desde o começo: o que se lê aqui não muda até o fim
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let antes = pipeline::obter_cliente(&mut *tx, id).await?.ok_or_else(|| ErroPipeline::NaoEncontrado("cliente não encontrado".into()))?;
    let depois = Cliente {
        id,
        nome: match &e.nome {
            Some(n) => pipeline::validar_nome(n)?,
            None => antes.nome.clone(),
        },
        cnpj: match &e.cnpj {
            Some(c) => pipeline::validar_cnpj(Some(c))?,
            None => antes.cnpj.clone(),
        },
        regime_tributario: match &e.regime_tributario {
            Some(r) => pipeline::validar_regime(Some(r))?,
            None => antes.regime_tributario.clone(),
        },
        segmento: match &e.segmento {
            Some(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
            None => antes.segmento.clone(),
        },
        data_abertura: match &e.data_abertura {
            Some(d) => validar_data(d)?,
            None => antes.data_abertura.clone(),
        },
    };
    let detalhe = detalhar(&antes, &depois);
    if detalhe.is_empty() {
        return Ok(Resultado::Salvo { cliente: antes, detalhe });
    }
    sqlx::query("UPDATE clientes SET nome = ?, cnpj = ?, regime_tributario = ?, segmento = ?, data_abertura = ? WHERE id = ?")
        .bind(&depois.nome)
        .bind(&depois.cnpj)
        .bind(&depois.regime_tributario)
        .bind(&depois.segmento)
        .bind(&depois.data_abertura)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let muda_regime = antes.regime_tributario != depois.regime_tributario;
    let muda_abertura = antes.data_abertura != depois.data_abertura;
    let notas = if antes.cnpj != depois.cnpj { reler_notas(&mut tx, id).await?.filter(|n| n.mudam > 0) } else { None };
    let aprovados: Vec<String> = sqlx::query_scalar("SELECT competencia FROM fechamentos WHERE cliente_id = ? AND status = 'revisado' ORDER BY competencia")
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
    let meses_aprovados: Vec<String> = aprovados.into_iter().filter(|m| muda_regime || muda_abertura || notas.as_ref().is_some_and(|n| n.meses.contains(m))).collect();
    if !confirmar && (notas.is_some() || !meses_aprovados.is_empty()) {
        tx.rollback().await?;
        return Ok(Resultado::Confirmar(Efeito { muda_regime, muda_abertura, meses_aprovados, notas }));
    }
    tx.commit().await?;
    // os achados "nota sem receita" e parecidos saem das notas; falha aqui não desfaz a edição
    if notas.is_some()
        && let Err(erro) = crate::conferencia::rodar(pool, id).await
    {
        tracing::warn!(cliente_id = id, erro = %erro, "conferência de qualidade falhou depois da troca do CNPJ");
    }
    Ok(Resultado::Salvo { cliente: depois, detalhe })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::cofre::Cofre;
    use crate::fontes::Entrada;
    use crate::pipeline::{criar_cliente, fonte_de_arquivo, ingerir};

    const A: &str = "90000001000138";
    const A2: &str = "90000001000219";
    const B: &str = "90000002000182";
    const C: &str = "90000003000127";
    /// Alfanumérico, como a Receita emite desde julho de 2026.
    const ALFA: &str = "12ABC34501DE35";

    fn nfe(emit: &str, dest: &str, n: u32, dia: &str, valor: &str) -> (String, Vec<u8>) {
        let ch = format!("352611{emit}55001{n:09}1000000010");
        let xml = format!(
            "<nfeProc><NFe><infNFe Id=\"NFe{ch}\"><ide><mod>55</mod><nNF>{n}</nNF><dhEmi>{dia}T10:00:00-03:00</dhEmi><tpNF>1</tpNF></ide>\
             <emit><CNPJ>{emit}</CNPJ><xNome>Emitente</xNome></emit><dest><CNPJ>{dest}</CNPJ><xNome>Destinatário</xNome></dest>\
             <det><prod><NCM>19059090</NCM><CFOP>5102</CFOP><vProd>{valor}</vProd></prod></det>\
             <total><ICMSTot><vProd>{valor}</vProd><vNF>{valor}</vNF></ICMSTot></total></infNFe></NFe>\
             <protNFe><infProt><chNFe>{ch}</chNFe><cStat>100</cStat></infProt></protNFe></nfeProc>"
        );
        (format!("{n}.xml"), xml.into_bytes())
    }

    fn cnpj(c: &str) -> Edicao {
        Edicao { cnpj: Some(c.into()), ..Default::default() }
    }

    async fn vendas_e_compras(pool: &SqlitePool, id: i64) -> (i64, i64) {
        sqlx::query_as("SELECT COALESCE(SUM(venda_centavos), 0), COALESCE(SUM(compra_centavos), 0) FROM vw_notas_validas WHERE cliente_id = ?").bind(id).fetch_one(pool).await.unwrap()
    }

    /// Cliente `c` com uma venda de A para B (outubro, 100), uma compra de A feita a C (novembro, 40)
    /// e uma venda de A cancelada (novembro, 70).
    async fn com_notas(pool: &SqlitePool, c: Option<&str>) -> i64 {
        let id = criar_cliente(pool, "Padaria", c, None, None).await.unwrap().id;
        let f = fonte_de_arquivo(pool, &Cofre::com_chave(&[1; 32]), id, "nfe_xml", "XML").await.unwrap().id;
        let ch = format!("352611{A}55001{:09}1000000010", 3);
        let cancela = format!("<procEventoNFe><evento><infEvento><chNFe>{ch}</chNFe><tpEvento>110111</tpEvento></infEvento></evento></procEventoNFe>");
        let arquivos = vec![nfe(A, B, 1, "2026-10-03", "100.00"), nfe(C, A, 2, "2026-11-05", "40.00"), nfe(A, B, 3, "2026-11-07", "70.00"), ("c.xml".into(), cancela.into_bytes())];
        let i = ingerir(pool, &Cofre::com_chave(&[1; 32]), f, Entrada::Arquivos { arquivos }).await.unwrap();
        assert_eq!(i.status, "sucesso", "{:?}", i.erro);
        id
    }

    async fn aprovar(pool: &SqlitePool, id: i64, comp: &str) {
        sqlx::query("INSERT INTO fechamentos (cliente_id, competencia, gerado_por, metricas, explicacao, status) VALUES (?, ?, 'regras', '{\"resultado\": 1}', '{}', 'revisado')")
            .bind(id)
            .bind(comp)
            .execute(pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn trocar_o_cnpj_rele_as_notas_so_depois_de_confirmar() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        // digitado errado: o CNPJ de B. A venda de A para B entrou como compra de B
        let id = com_notas(&pool, Some(B)).await;
        aprovar(&pool, id, "2026-10").await;
        aprovar(&pool, id, "2026-09").await;
        assert_eq!(vendas_e_compras(&pool, id).await, (0, 10_000));

        let Resultado::Confirmar(e) = editar(&pool, id, &cnpj(A), false).await.unwrap() else { panic!("tinha de pedir confirmação") };
        let n = e.notas.unwrap();
        // a cancelada muda de lado (compra de B para venda de A), mas segue fora da conta
        assert_eq!((n.lidas, n.mudam, n.de_outras_antes, n.de_outras_depois), (3, 3, 1, 0));
        assert_eq!((n.vendas_antes_centavos, n.vendas_depois_centavos), (0, 10_000));
        assert_eq!(n.meses, ["2026-10", "2026-11"]);
        assert_eq!((e.muda_regime, e.meses_aprovados), (false, vec!["2026-10".to_string()]), "setembro não tem nota que muda");
        // nada foi gravado
        assert_eq!(vendas_e_compras(&pool, id).await, (0, 10_000));
        assert_eq!(pipeline::obter_cliente(&pool, id).await.unwrap().unwrap().cnpj.as_deref(), Some(B));

        let Resultado::Salvo { detalhe, .. } = editar(&pool, id, &cnpj("90.000.001/0001-38"), true).await.unwrap() else { panic!() };
        assert_eq!(detalhe, "CNPJ: 90.000.002/0001-82 → 90.000.001/0001-38");
        assert_eq!(vendas_e_compras(&pool, id).await, (10_000, 4_000));
        let itens: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(i.centavos), 0) FROM notas_itens i JOIN vw_notas_validas n ON n.id = i.nota_id").fetch_one(&pool).await.unwrap();
        assert_eq!(itens, 10_000, "os itens do DAS separado acompanham");
        // o mês aprovado guarda os próprios números
        let m: String = sqlx::query_scalar("SELECT metricas FROM fechamentos WHERE cliente_id = ? AND competencia = '2026-10'").bind(id).fetch_one(&pool).await.unwrap();
        assert_eq!(m, "{\"resultado\": 1}");

        // filial: mesma raiz, as mesmas notas valem e não há o que confirmar
        assert!(matches!(editar(&pool, id, &cnpj(A2), false).await.unwrap(), Resultado::Salvo { .. }));
        assert_eq!(vendas_e_compras(&pool, id).await, (10_000, 4_000));

        // CNPJ que não aparece em nota nenhuma: tudo sai da conta, e o aviso diz isso
        let Resultado::Confirmar(e) = editar(&pool, id, &cnpj(ALFA), false).await.unwrap() else { panic!() };
        let n = e.notas.unwrap();
        assert_eq!((n.mudam, n.de_outras_depois, n.vendas_depois_centavos), (3, 3, 0));
        // reler é o mesmo que ter lido com o CNPJ certo desde o começo
        assert!(matches!(editar(&pool, id, &cnpj(A), true).await.unwrap(), Resultado::Salvo { .. }));
        let certo = com_notas(&pool, Some(A)).await;
        assert_eq!(vendas_e_compras(&pool, id).await, vendas_e_compras(&pool, certo).await);
    }

    #[tokio::test]
    async fn preencher_cnpj_e_regime_do_cliente_da_planilha() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let id = criar_cliente(&pool, "Da planilha", None, None, None).await.unwrap().id;
        // sem nota e sem mês aprovado: grava direto; CNPJ com letras fica com as letras
        let e = Edicao { cnpj: Some("12.abc.345/01de-35".into()), regime_tributario: Some("simples_nacional".into()), segmento: Some("  ".into()), ..Default::default() };
        let Resultado::Salvo { cliente, detalhe } = editar(&pool, id, &e, false).await.unwrap() else { panic!() };
        assert_eq!((cliente.cnpj.as_deref(), cliente.nome.as_str(), cliente.segmento), (Some(ALFA), "Da planilha", None));
        assert_eq!(detalhe, "CNPJ: não informado → 12.ABC.345/01DE-35; regime: não informado → Simples Nacional");
        // salvar igual não registra mudança
        let Resultado::Salvo { detalhe, .. } = editar(&pool, id, &e, false).await.unwrap() else { panic!() };
        assert_eq!(detalhe, "");
        // regime com mês aprovado pede confirmação, porque o DAS daquele mês é calculado na hora
        aprovar(&pool, id, "2026-10").await;
        let r = Edicao { regime_tributario: Some("lucro_real".into()), ..Default::default() };
        let Resultado::Confirmar(ef) = editar(&pool, id, &r, false).await.unwrap() else { panic!() };
        assert_eq!(ef, Efeito { muda_regime: true, muda_abertura: false, meses_aprovados: vec!["2026-10".into()], notas: None });
        // data de abertura também: o RBT12 do 1º ano (DAS e comparação de regimes) é calculado na hora
        let d = Edicao { data_abertura: Some("2026-06-01".into()), ..Default::default() };
        let Resultado::Confirmar(ef) = editar(&pool, id, &d, false).await.unwrap() else { panic!("tinha de pedir confirmação") };
        assert_eq!(ef, Efeito { muda_regime: false, muda_abertura: true, meses_aprovados: vec!["2026-10".into()], notas: None });
        assert_eq!(pipeline::obter_cliente(&pool, id).await.unwrap().unwrap().data_abertura, None, "nada gravado");
        let Resultado::Salvo { detalhe, .. } = editar(&pool, id, &d, true).await.unwrap() else { panic!() };
        assert_eq!(detalhe, "data de abertura: não informado → 01/06/2026");
        // só o nome: não afeta número nenhum
        let n = Edicao { nome: Some(" Padaria Nova ".into()), ..Default::default() };
        let Resultado::Salvo { cliente, .. } = editar(&pool, id, &n, false).await.unwrap() else { panic!() };
        assert_eq!(cliente.nome, "Padaria Nova");
        for ruim in [
            Edicao { nome: Some(" ".into()), ..Default::default() },
            Edicao { regime_tributario: Some("isento".into()), ..Default::default() },
            cnpj("isento"),
        ] {
            assert!(matches!(editar(&pool, id, &ruim, true).await, Err(ErroPipeline::Invalido(_))), "{ruim:?}");
        }
        assert!(matches!(editar(&pool, 999, &n, true).await, Err(ErroPipeline::NaoEncontrado(_))));
    }

    #[tokio::test]
    async fn nao_troca_o_cnpj_no_meio_da_leitura_das_notas() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let id = com_notas(&pool, Some(B)).await;
        sqlx::query("UPDATE ingestoes SET status = 'executando'").execute(&pool).await.unwrap();
        assert!(matches!(editar(&pool, id, &cnpj(A), true).await, Err(ErroPipeline::Invalido(m)) if m.contains("sendo lidas")));
        assert_eq!(pipeline::obter_cliente(&pool, id).await.unwrap().unwrap().cnpj.as_deref(), Some(B), "nada mudou");
    }
}
