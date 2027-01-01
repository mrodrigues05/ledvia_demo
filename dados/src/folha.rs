//! Resumo da folha importado (demanda L7): o arquivo que o sistema de folha exporta vira os
//! títulos da folha do mês, sem digitar.
//!
//! - A leitura e as contas são do motor (`motor::resumo_folha`); aqui ficam o arquivo guardado,
//!   a estrutura lembrada (a mesma memória das planilhas, com a impressão `folha:…`), o que já
//!   existe no mês e a gravação.
//! - A gravação vai pelo pipeline de sempre (bruto → padronizado → SQL), na fonte "Resumo da
//!   folha": lançar de novo o mesmo mês substitui os títulos dele, sem duplicar.
//! - As categorias são de folha (`motor::simples::e_folha`): o fator R e a comparação de regimes
//!   passam a ver a folha sozinhos. Provisão fica fora do fator R.

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqlitePool;

use motor::planilha::{self, Arquivo};
use motor::resumo_folha::{self as rf, Conferencia, Linha, Mapeamento, Titulo, Totais};

use crate::armazem::{Armazem, ErroArmazem};
use crate::cofre::Cofre;
use crate::fontes::Entrada;
use crate::fontes::planilha_lida::Pacote;
use crate::memoria_leitura;
use crate::pipeline::{self, ErroPipeline, Ingestao};

/// Fonte dos títulos da folha (uma por cliente).
pub const FONTE: &str = "Resumo da folha";
const CHAVE_FONTE: &str = "resumo_folha";
pub const MAX_ARQUIVO: usize = 10 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ErroFolha {
    #[error("{0}")]
    Invalido(String),
    #[error("{0}")]
    NaoEncontrado(String),
    #[error("erro de banco de dados: {0}")]
    Banco(#[from] sqlx::Error),
    #[error(transparent)]
    Armazem(#[from] ErroArmazem),
    #[error(transparent)]
    Pipeline(#[from] ErroPipeline),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FolhaImportada {
    pub id: i64,
    pub competencia: String,
    pub nome: String,
    pub funcionarios: i64,
    pub totais: Totais,
    pub titulos: Vec<Titulo>,
    pub ingestao_id: Option<i64>,
    pub gravada_por: Option<String>,
    pub gravada_em: String,
}

/// O que a tela mostra antes de lançar: nada entra na base aqui.
#[derive(Debug, Clone, Serialize)]
pub struct Previa {
    pub arquivo_id: i64,
    pub nome: String,
    pub competencia: String,
    pub competencia_no_arquivo: Option<String>,
    pub mapeamento: Mapeamento,
    /// Células do cabeçalho (formato "colunas"), para o escritório trocar a coluna de um campo.
    pub cabecalho: Vec<String>,
    /// memoria | regras | escolhida
    pub estrutura: String,
    pub funcionarios: Vec<Linha>,
    pub total_do_arquivo: Option<Linha>,
    pub descartes: Vec<(String, String)>,
    pub conferencias: Vec<Conferencia>,
    pub totais: Option<Totais>,
    pub titulos: Vec<Titulo>,
    pub total_titulos: i64,
    pub avisos: Vec<String>,
    pub pode_lancar: bool,
    pub ja_lancada: Option<FolhaImportada>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Lancada {
    pub folha: FolhaImportada,
    pub ingestao: Ingestao,
}

fn chave(arq: &Arquivo) -> String {
    format!("folha:{}", planilha::impressao(arq))
}

fn validar_competencia(c: &str) -> Result<(), ErroFolha> {
    match motor::util::parse_competencia(c) {
        Some(_) if c.len() == 7 => Ok(()),
        _ => Err(ErroFolha::Invalido("competência inválida; use AAAA-MM".into())),
    }
}

fn abrir(nome: &str, bytes: &[u8]) -> Result<Arquivo, ErroFolha> {
    let ext = nome.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    if !matches!(ext.as_str(), "csv" | "txt" | "xlsx" | "xls" | "ods") {
        return Err(ErroFolha::Invalido("envie o resumo da folha em planilha (.xlsx, .xls, .ods) ou .csv".into()));
    }
    if bytes.is_empty() {
        return Err(ErroFolha::Invalido("arquivo vazio".into()));
    }
    if bytes.len() > MAX_ARQUIVO {
        return Err(ErroFolha::Invalido(format!("arquivo maior que {} MB", MAX_ARQUIVO / 1024 / 1024)));
    }
    planilha::ler(nome, bytes).map_err(|e| ErroFolha::Invalido(format!("não consegui abrir o arquivo: {e}")))
}

/// A fonte dos títulos da folha, se já existe.
async fn fonte_da_folha(pool: &SqlitePool, cliente_id: i64) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM fontes WHERE cliente_id = ? AND tipo = 'planilha_lida' AND chave_estrutura = ? ORDER BY id LIMIT 1")
        .bind(cliente_id)
        .bind(CHAVE_FONTE)
        .fetch_optional(pool)
        .await
}

/// Folha do mês que já entrou por outra fonte (ERP, planilha, extrato): (categoria, centavos).
async fn folha_de_outras_fontes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<(String, i64)>, sqlx::Error> {
    let Some((de, ate)) = motor::util::intervalo(competencia, competencia) else { return Ok(vec![]) };
    let fonte = fonte_da_folha(pool, cliente_id).await?.unwrap_or(-1);
    let linhas: Vec<(String, i64)> = sqlx::query_as(
        "SELECT c.nome, CAST(ROUND(SUM(l.valor) * 100) AS INTEGER) FROM lancamentos l JOIN categorias c ON c.id = l.categoria_id
         WHERE l.cliente_id = ? AND l.tipo = 'despesa' AND l.status <> 'cancelado' AND l.data_competencia >= ? AND l.data_competencia < ? AND l.fonte_id <> ?
         GROUP BY c.nome ORDER BY c.nome",
    )
    .bind(cliente_id)
    .bind(de)
    .bind(ate)
    .bind(fonte)
    .fetch_all(pool)
    .await?;
    Ok(linhas.into_iter().filter(|(n, c)| *c > 0 && motor::simples::e_folha(n)).collect())
}

async fn mes_aprovado(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM fechamentos WHERE cliente_id = ? AND competencia = ? AND status = 'revisado')")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_one(pool)
        .await
}

type LinhaFolha = (i64, String, String, i64, String, String, Option<i64>, Option<String>, String);

pub async fn listar(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<FolhaImportada>, sqlx::Error> {
    let r: Vec<LinhaFolha> = sqlx::query_as(
        "SELECT id, competencia, nome, funcionarios, totais, titulos, ingestao_id, gravada_por, gravada_em FROM folhas_importadas WHERE cliente_id = ? ORDER BY competencia DESC LIMIT 24",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    Ok(r.into_iter()
        .map(|r| FolhaImportada {
            id: r.0,
            competencia: r.1,
            nome: r.2,
            funcionarios: r.3,
            totais: serde_json::from_str(&r.4).unwrap_or_default(),
            titulos: serde_json::from_str(&r.5).unwrap_or_default(),
            ingestao_id: r.6,
            gravada_por: r.7,
            gravada_em: r.8,
        })
        .collect())
}

/// Monta a prévia de um arquivo já aberto com o mapeamento escolhido.
async fn montar(pool: &SqlitePool, cliente_id: i64, competencia: &str, arquivo_id: i64, arq: &Arquivo, m: Mapeamento, estrutura: &str) -> Result<Previa, ErroFolha> {
    let leitura = rf::aplicar(arq, &m).map_err(|e| ErroFolha::Invalido(format!("não consegui ler a folha: {e}")))?;
    let (conferencias, totais) = rf::conferir(&leitura);
    let titulos = match &totais {
        Some(t) => rf::titulos(competencia, t).map_err(ErroFolha::Invalido)?,
        None => vec![],
    };
    let mut avisos = Vec::new();
    let no_arquivo = rf::competencia_no_arquivo(arq);
    if let Some(c) = no_arquivo.as_deref().filter(|c| *c != competencia) {
        avisos.push(format!("O arquivo diz {}, e a folha vai entrar em {}: confira o mês antes de lançar.", motor::simples::mes_br(c), motor::simples::mes_br(competencia)));
    }
    if !leitura.descartes.is_empty() {
        avisos.push(format!("{} de fora: {}", dados_qtd(leitura.descartes.len()), leitura.descartes.iter().take(3).map(|(l, m)| format!("{l} ({m})")).collect::<Vec<_>>().join("; ")));
    }
    let outras = folha_de_outras_fontes(pool, cliente_id, competencia).await?;
    if !outras.is_empty() {
        let soma: i64 = outras.iter().map(|(_, c)| c).sum();
        avisos.push(format!(
            "Já há {} de folha lançada em {} por outras fontes ({}). Confira em Duplicidades para não contar duas vezes.",
            rf::brl_c(soma),
            motor::simples::mes_br(competencia),
            outras.iter().map(|(n, c)| format!("{n}: {}", rf::brl_c(*c))).collect::<Vec<_>>().join("; ")
        ));
    }
    let aprovado = mes_aprovado(pool, cliente_id, competencia).await?;
    if aprovado {
        avisos.push(format!("O fechamento de {} já foi aprovado: reabra o mês antes de lançar a folha.", motor::simples::mes_br(competencia)));
    }
    let cabecalho = (m.formato == "colunas")
        .then(|| arq.abas.iter().find(|a| a.nome == m.aba).and_then(|a| a.linhas.get(m.cabecalho)).cloned())
        .flatten()
        .unwrap_or_default();
    let ja_lancada = listar(pool, cliente_id).await?.into_iter().find(|f| f.competencia == competencia);
    Ok(Previa {
        arquivo_id,
        nome: arq.nome.clone(),
        competencia: competencia.to_string(),
        competencia_no_arquivo: no_arquivo,
        cabecalho,
        estrutura: estrutura.to_string(),
        pode_lancar: totais.is_some() && !titulos.is_empty() && !aprovado,
        total_titulos: titulos.iter().map(|t| t.centavos).sum(),
        mapeamento: m,
        funcionarios: leitura.funcionarios,
        total_do_arquivo: leitura.total_do_arquivo,
        descartes: leitura.descartes,
        conferencias,
        totais,
        titulos,
        avisos,
        ja_lancada,
    })
}

fn dados_qtd(n: usize) -> String {
    crate::util::qtd(n, "linha ficou", "linhas ficaram")
}

/// Mapeamento: o escolhido na tela, o lembrado da estrutura ou o das regras.
async fn mapeamento(pool: &SqlitePool, escritorio_id: i64, arq: &Arquivo, escolhido: Option<Mapeamento>) -> Result<(Mapeamento, &'static str), ErroFolha> {
    if let Some(m) = escolhido {
        if !matches!(m.formato.as_str(), "colunas" | "rotulos") {
            return Err(ErroFolha::Invalido("formato do mapeamento inválido".into()));
        }
        return Ok((m, "escolhida"));
    }
    if let Some(lembrada) = memoria_leitura::buscar_leitura(pool, escritorio_id, &chave(arq)).await?
        && let Ok(m) = serde_json::from_value::<Mapeamento>(lembrada.mapeamento.clone())
        && rf::aplicar(arq, &m).is_ok()
    {
        memoria_leitura::marcar_uso(pool, lembrada.id).await?;
        return Ok((m, "memoria"));
    }
    rf::sugerir(arq)
        .map(|m| (m, "regras"))
        .ok_or_else(|| ErroFolha::Invalido("não reconheci as colunas do resumo da folha (proventos, descontos, INSS, FGTS, líquido); confira se é o resumo mensal".into()))
}

/// Lê o arquivo e devolve a prévia. O arquivo original fica guardado para a gravação.
#[allow(clippy::too_many_arguments)]
pub async fn ler(
    pool: &SqlitePool,
    armazem: &Armazem,
    escritorio_id: i64,
    cliente_id: i64,
    competencia: &str,
    nome: &str,
    bytes: &[u8],
    escolhido: Option<Mapeamento>,
    por: &str,
) -> Result<Previa, ErroFolha> {
    validar_competencia(competencia)?;
    let arq = abrir(nome, bytes)?;
    let arquivo_id = memoria_leitura::guardar_arquivo(pool, armazem, escritorio_id, nome, bytes, &planilha::impressao(&arq), Some(por)).await?;
    let (m, estrutura) = mapeamento(pool, escritorio_id, &arq, escolhido).await?;
    montar(pool, cliente_id, competencia, arquivo_id, &arq, m, estrutura).await
}

/// Prévia de novo a partir do arquivo guardado (outra competência ou outra coluna).
pub async fn reler(pool: &SqlitePool, armazem: &Armazem, escritorio_id: i64, cliente_id: i64, competencia: &str, arquivo_id: i64, escolhido: Option<Mapeamento>) -> Result<Previa, ErroFolha> {
    validar_competencia(competencia)?;
    let (nome, bytes) = memoria_leitura::obter_arquivo(pool, armazem, escritorio_id, arquivo_id).await?.ok_or_else(|| ErroFolha::NaoEncontrado("arquivo não encontrado".into()))?;
    let arq = abrir(&nome, &bytes)?;
    let (m, estrutura) = mapeamento(pool, escritorio_id, &arq, escolhido).await?;
    montar(pool, cliente_id, competencia, arquivo_id, &arq, m, estrutura).await
}

/// Lança a folha: as contas são refeitas do arquivo guardado (nada vem pronto da tela), e só
/// com a folha conferida. Lançar de novo o mesmo mês substitui os títulos dele.
#[allow(clippy::too_many_arguments)]
pub async fn lancar(
    pool: &SqlitePool,
    cofre: &Cofre,
    armazem: &Armazem,
    escritorio_id: i64,
    cliente_id: i64,
    competencia: &str,
    arquivo_id: i64,
    escolhido: Option<Mapeamento>,
    por: &str,
) -> Result<Lancada, ErroFolha> {
    let previa = reler(pool, armazem, escritorio_id, cliente_id, competencia, arquivo_id, escolhido).await?;
    let (Some(totais), true) = (previa.totais.clone(), previa.pode_lancar) else {
        let motivo = previa
            .conferencias
            .iter()
            .find(|c| !c.ok)
            .map(|c| c.texto.clone())
            .or_else(|| previa.avisos.iter().find(|a| a.contains("aprovado")).cloned())
            .unwrap_or_else(|| "a folha não fecha".into());
        return Err(ErroFolha::Invalido(format!("folha não lançada: {motivo}")));
    };
    let lancamentos: Vec<motor::livro::Lancamento> = previa
        .titulos
        .iter()
        .enumerate()
        .map(|(i, t)| motor::livro::Lancamento {
            id: i as i64 + 1,
            tipo: "despesa".into(),
            data_competencia: t.data_competencia.clone(),
            data_vencimento: t.vencimento.clone(),
            data_pagamento: None,
            centavos: t.centavos,
            centavos_pagos: None,
            status: "aberto".into(),
            descricao: Some(t.descricao.clone()),
            categoria: Some(t.categoria.clone()),
            contraparte: Some(t.contraparte.clone()),
            fonte: FONTE.into(),
            local: Some(format!("{} · {}", previa.nome, t.chave)),
            bruto: Some(json!({"titulo": t.chave, "conta": t.conta, "debito": t.debito, "credito": t.credito, "vencimento": t.regra})),
            conta_bancaria: None,
        })
        .collect();
    let pacote = Pacote {
        arquivo: previa.nome.clone(),
        grupos: lancamentos.iter().filter_map(|l| l.categoria.clone()).map(|c| (c, rf::GRUPO.to_string())).collect(),
        lancamentos,
        grupos_do_tipo: Default::default(),
        arquivo_id: Some(arquivo_id),
        leitura: Some(json!({"tipo": CHAVE_FONTE, "impressao": previa.mapeamento.aba, "competencia": competencia})),
    };
    let bytes = serde_json::to_vec(&pacote).map_err(|e| ErroFolha::Invalido(e.to_string()))?;
    let fonte = pipeline::fonte_por_estrutura(pool, cofre, cliente_id, "planilha_lida", FONTE, CHAVE_FONTE).await?;
    let ingestao = pipeline::ingerir(pool, cofre, fonte.id, Entrada::Arquivo { nome: previa.nome.clone(), bytes }).await?;
    if ingestao.status == "erro" {
        return Err(ErroFolha::Invalido(format!("folha não lançada: {}", ingestao.erro.clone().unwrap_or_default())));
    }
    memoria_leitura::vincular_arquivo(pool, arquivo_id, cliente_id).await?;
    // a estrutura fica lembrada; a escolha do escritório vale mais que a das regras
    let (_, bytes_arq) = memoria_leitura::obter_arquivo(pool, armazem, escritorio_id, arquivo_id).await?.ok_or_else(|| ErroFolha::NaoEncontrado("arquivo não encontrado".into()))?;
    let arq = abrir(&previa.nome, &bytes_arq)?;
    let origem = if previa.estrutura == "escolhida" { "contador" } else { "regras" };
    memoria_leitura::lembrar_leitura(pool, escritorio_id, &chave(&arq), &json!(previa.mapeamento), &json!([]), origem, &format!("{FONTE}: {}", previa.nome)).await?;
    sqlx::query(
        "INSERT INTO folhas_importadas (cliente_id, competencia, arquivo_id, nome, funcionarios, totais, titulos, ingestao_id, gravada_por)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (cliente_id, competencia) DO UPDATE SET arquivo_id = excluded.arquivo_id, nome = excluded.nome, funcionarios = excluded.funcionarios,
            totais = excluded.totais, titulos = excluded.titulos, ingestao_id = excluded.ingestao_id, gravada_por = excluded.gravada_por, gravada_em = datetime('now')",
    )
    .bind(cliente_id)
    .bind(competencia)
    .bind(arquivo_id)
    .bind(&previa.nome)
    .bind(previa.funcionarios.len() as i64)
    .bind(serde_json::to_string(&totais).unwrap_or_default())
    .bind(serde_json::to_string(&previa.titulos).unwrap_or_default())
    .bind(ingestao.id)
    .bind(por)
    .execute(pool)
    .await?;
    if let Err(e) = crate::conferencia::rodar(pool, cliente_id).await {
        tracing::warn!(cliente_id, "conferência depois da folha: {e}");
    }
    let folha = listar(pool, cliente_id).await?.into_iter().find(|f| f.competencia == competencia).ok_or_else(|| ErroFolha::NaoEncontrado("folha".into()))?;
    Ok(Lancada { folha, ingestao })
}

#[cfg(test)]
mod testes {
    use super::*;

    async fn base() -> (SqlitePool, tempfile::TempDir, i64, i64) {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::conectar(&format!("sqlite://{}?mode=rwc", dir.path().join("f.db").display())).await.unwrap();
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Escritório Fictício') RETURNING id").fetch_one(&pool).await.unwrap();
        let c: i64 = sqlx::query_scalar("INSERT INTO clientes (nome, escritorio_id, regime_tributario, anexo_simples, fator_r) VALUES ('Clínica Fictícia', ?, 'simples_nacional', 'V', 1) RETURNING id")
            .bind(esc)
            .fetch_one(&pool)
            .await
            .unwrap();
        (pool, dir, esc, c)
    }

    const CSV: &str = "Resumo da folha 11/2026\nFuncionário;Total de proventos;INSS;IRRF;Total de descontos;Líquido;FGTS;INSS empresa\nAna Fictícia;3.500,00;315,00;45,20;660,20;2.839,80;280,00;700,00\nBruno Fictício;2.000,00;160,00;0,00;160,00;1.840,00;160,00;400,00\nTotal;5.500,00;475,00;45,20;820,20;4.679,80;440,00;1.100,00\n";

    #[tokio::test]
    async fn le_lanca_substitui_e_alimenta_o_fator_r() {
        let (pool, _dir, esc, c) = base().await;
        let armazem = Armazem::memoria();
        let cofre = Cofre::com_chave(&[3; 32]);
        let antes = crate::simples::estimar(&pool, c, "2026-12", None).await.unwrap().fator_r.unwrap().folha_12m;
        let p = ler(&pool, &armazem, esc, c, "2026-11", "folha.csv", CSV.as_bytes(), None, "ana@exemplo").await.unwrap();
        assert!(p.pode_lancar, "{:?}", p.conferencias);
        assert_eq!((p.estrutura.as_str(), p.competencia_no_arquivo.as_deref()), ("regras", Some("2026-11")));
        assert_eq!(p.total_titulos, 550_000 + 110_000 + 44_000);
        // outra competência que a do arquivo: avisa
        let outra = reler(&pool, &armazem, esc, c, "2026-10", p.arquivo_id, None).await.unwrap();
        assert!(outra.avisos.iter().any(|a| a.contains("O arquivo diz 11/2026")), "{:?}", outra.avisos);

        let l = lancar(&pool, &cofre, &armazem, esc, c, "2026-11", p.arquivo_id, None, "ana@exemplo").await.unwrap();
        assert_eq!(l.ingestao.status, "sucesso", "{:?}", l.ingestao);
        assert_eq!(l.folha.titulos.len(), 6);
        let soma: f64 = sqlx::query_scalar("SELECT SUM(valor) FROM lancamentos WHERE cliente_id = ?").bind(c).fetch_one(&pool).await.unwrap();
        assert_eq!((soma * 100.0).round() as i64, 704_000);
        // a folha entra no fator R de dezembro (janela de 12 meses até novembro): salários + INSS + FGTS
        let depois = crate::simples::estimar(&pool, c, "2026-12", None).await.unwrap().fator_r.unwrap().folha_12m;
        assert_eq!(((depois - antes) * 100.0).round() as i64, 704_000);

        // lançar de novo o mesmo arquivo não duplica; a estrutura agora é lembrada
        let p2 = ler(&pool, &armazem, esc, c, "2026-11", "outro-nome.csv", CSV.as_bytes(), None, "ana@exemplo").await.unwrap();
        assert_eq!(p2.estrutura, "memoria");
        assert!(p2.ja_lancada.is_some());
        lancar(&pool, &cofre, &armazem, esc, c, "2026-11", p2.arquivo_id, None, "ana@exemplo").await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ?").bind(c).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 6);
        assert_eq!(listar(&pool, c).await.unwrap().len(), 1);

        // mês aprovado não recebe folha
        sqlx::query("INSERT INTO fechamentos (cliente_id, competencia, gerado_por, status, metricas, explicacao) VALUES (?, '2026-11', 'regras', 'revisado', '{}', '{}')").bind(c).execute(&pool).await.unwrap();
        let e = lancar(&pool, &cofre, &armazem, esc, c, "2026-11", p2.arquivo_id, None, "ana@exemplo").await.unwrap_err();
        assert!(e.to_string().contains("aprovado"), "{e}");
    }

    #[tokio::test]
    async fn folha_que_nao_fecha_nao_lanca_e_escolha_do_escritorio_vale() {
        let (pool, _dir, esc, c) = base().await;
        let armazem = Armazem::memoria();
        let cofre = Cofre::com_chave(&[3; 32]);
        let errado = CSV.replace("Total;5.500,00", "Total;5.600,00");
        let p = ler(&pool, &armazem, esc, c, "2026-11", "folha.csv", errado.as_bytes(), None, "ana").await.unwrap();
        assert!(!p.pode_lancar && p.titulos.is_empty());
        let e = lancar(&pool, &cofre, &armazem, esc, c, "2026-11", p.arquivo_id, None, "ana").await.unwrap_err();
        assert!(e.to_string().contains("≠ total do arquivo"), "{e}");
        // o escritório tira o FGTS do mapeamento: lança sem o FGTS e a estrutura fica lembrada como dele
        let p = ler(&pool, &armazem, esc, c, "2026-11", "folha.csv", CSV.as_bytes(), None, "ana").await.unwrap();
        let mut m = p.mapeamento.clone();
        m.colunas.remove(&rf::Campo::Fgts);
        let l = lancar(&pool, &cofre, &armazem, esc, c, "2026-11", p.arquivo_id, Some(m), "ana").await.unwrap();
        assert!(l.folha.titulos.iter().all(|t| t.chave != "fgts"));
        let p3 = ler(&pool, &armazem, esc, c, "2026-11", "folha.csv", CSV.as_bytes(), None, "ana").await.unwrap();
        assert_eq!(p3.estrutura, "memoria");
        assert!(!p3.mapeamento.colunas.contains_key(&rf::Campo::Fgts));
        // arquivo que não é planilha
        assert!(ler(&pool, &armazem, esc, c, "2026-11", "folha.pdf", b"%PDF-1.4", None, "ana").await.is_err());
        assert!(ler(&pool, &armazem, esc, c, "11/2026", "folha.csv", CSV.as_bytes(), None, "ana").await.is_err());
    }
}
