//! `POST /api/importar`: envie qualquer planilha e receba tudo pronto.
//!
//! 1. o motor lê o arquivo (CSV/XLSX, todas as abas) e propõe um mapeamento
//!    por regras;
//! 2. a IA (chave do servidor) olha uma amostra e corrige o mapeamento;
//! 3. o MOTOR aplica o mapeamento a todas as linhas (descartes explicados);
//! 4. a IA classifica as contas na DRE (travas de código no que volta);
//! 5. o motor monta um livro por empresa e confere a soma ao centavo;
//! 6. cada empresa vira (ou reaproveita) um cliente e entra pelo pipeline de
//!    sempre (camada bruta → padronizada → SQL), com origem rastreável;
//! 7. o fechamento do último mês fechado é gerado (motor + explicação conferida).
//!
//! Sem IA configurada, as regras fazem a leitura e a classificação.

use std::collections::HashMap;

use axum::extract::{Multipart, State};
use axum::{Extension, Json};
use dados::fontes::Entrada;
use dados::fontes::planilha_lida::Pacote;
use dados::pipeline;
use motor::planilha::{self, Classe, Leitura};
use serde::Serialize;
use serde_json::{Value, json};

use crate::acesso::Usuario;
use crate::api::{AppEstado, ErroApi};
use crate::ia;
use crate::ia::planilha::EmpresaSugerida;

#[derive(Debug, Serialize)]
pub struct Etapa {
    pub etapa: String,
    /// "ia" | "regras" | "motor" | "aviso"
    pub por: String,
    pub detalhe: String,
}

#[derive(Debug, Serialize)]
pub struct EmpresaImportada {
    pub cliente_id: i64,
    pub nome: String,
    pub cliente_novo: bool,
    pub conferencia: Value,
    pub ingestao: pipeline::Ingestao,
    pub fechamento: Option<Value>,
    /// Pares suspeitos de duplicidade com OUTRAS fontes, a decidir.
    pub duplicidades: i64,
}

#[derive(Debug, Serialize)]
pub struct Importacao {
    pub arquivo: String,
    pub leitura_por: String,
    pub classificacao_por: String,
    pub etapas: Vec<Etapa>,
    pub observacoes: Vec<String>,
    pub mapeamento: planilha::Mapeamento,
    pub descartes: Vec<planilha::Descarte>,
    pub empresas: Vec<EmpresaImportada>,
}

fn etapa(etapas: &mut Vec<Etapa>, nome: &str, por: &str, detalhe: impl Into<String>) {
    etapas.push(Etapa { etapa: nome.into(), por: por.into(), detalhe: detalhe.into() });
}

/// Aplica o mapeamento; vazio ou com erro conta como falha.
fn aplicar(arq: &planilha::Arquivo, m: &planilha::Mapeamento) -> Result<Leitura, String> {
    let l = planilha::aplicar(arq, m)?;
    if l.linhas.is_empty() {
        return Err("nenhuma linha virou lançamento".into());
    }
    Ok(l)
}

pub struct Pedido {
    pub nome: String,
    pub bytes: Vec<u8>,
    /// Cliente de destino (só quando a planilha é de uma empresa).
    pub cliente_id: Option<i64>,
    pub gerar_fechamento: bool,
}

/// O fluxo completo (também usado pelos testes, com `ia = None`).
pub async fn importar(e: &AppEstado, escritorio_id: i64, p: Pedido) -> Result<Importacao, ErroApi> {
    let mut etapas = Vec::new();
    let mut observacoes = Vec::new();
    let arq = planilha::ler(&p.nome, &p.bytes).map_err(ErroApi::requisicao)?;
    let linhas: usize = arq.abas.iter().map(|a| a.linhas.len()).sum();
    etapa(&mut etapas, "ler", "motor", format!("{} aba(s), {linhas} linha(s)", arq.abas.len()));
    if let Some(c) = p.cliente_id {
        let dono: Option<Option<i64>> = sqlx::query_scalar("SELECT escritorio_id FROM clientes WHERE id = ?").bind(c).fetch_optional(&e.pool).await?;
        if dono.flatten() != Some(escritorio_id) {
            return Err(ErroApi::nao_encontrado("cliente não encontrado"));
        }
    }
    let uso = (&e.pool, p.cliente_id);
    let impressao = planilha::impressao(&arq);
    let regras = planilha::sugerir(&arq);

    // 2-3. mapeamento: IA corrige a proposta; o motor aplica a todas as linhas
    let mut empresas_ia: Vec<EmpresaSugerida> = Vec::new();
    let mut leitura_por = "regras";
    let (mapeamento, leitura) = match &e.ia {
        Some(ia) => {
            let amostra = planilha::amostra(&arq, 45);
            match ia::planilha::mapear(uso, ia, &p.nome, &amostra, &regras).await {
                Ok(prop) => match aplicar(&arq, &prop.mapeamento) {
                    Ok(l) => {
                        leitura_por = "ia";
                        empresas_ia = prop.empresas;
                        observacoes = prop.observacoes;
                        etapa(&mut etapas, "entender a estrutura", "ia", format!("{} tabela(s) mapeada(s)", prop.mapeamento.tabelas.len()));
                        (prop.mapeamento, l)
                    }
                    Err(err) => {
                        etapa(&mut etapas, "entender a estrutura", "aviso", format!("o mapeamento da IA não funcionou ({err}); usei as regras"));
                        let l = aplicar(&arq, &regras).map_err(|e| ErroApi::requisicao(format!("não consegui ler a planilha: {e}")))?;
                        (regras, l)
                    }
                },
                Err(err) => {
                    etapa(&mut etapas, "entender a estrutura", "aviso", format!("{err}; usei as regras"));
                    let l = aplicar(&arq, &regras).map_err(|e| ErroApi::requisicao(format!("não consegui ler a planilha: {e}")))?;
                    (regras, l)
                }
            }
        }
        None => {
            let l = aplicar(&arq, &regras).map_err(|e| ErroApi::requisicao(format!("não consegui ler a planilha: {e}")))?;
            etapa(&mut etapas, "entender a estrutura", "regras", "IA não configurada no servidor; leitura por palavras-chave");
            (regras, l)
        }
    };
    etapa(
        &mut etapas,
        "aplicar a todas as linhas",
        "motor",
        format!("{} lançamento(s) de {} linha(s) percorrida(s); {} descartada(s) com motivo", leitura.linhas.len(), leitura.percorridas, leitura.descartes.len()),
    );

    // 4. classificação das contas
    let mut classes: HashMap<String, Classe> = HashMap::new();
    let mut classificacao_por = "regras";
    if let Some(ia) = &e.ia {
        let atividade = empresas_ia.iter().filter_map(|x| x.atividade.clone()).collect::<Vec<_>>().join(", ");
        match ia::planilha::classificar_contas(uso, ia, &atividade, &leitura.chaves).await {
            Ok(c) => {
                let conflitos = leitura
                    .chaves
                    .iter()
                    .filter(|k| matches!(k.tipo.as_deref(), Some(t @ ("receita" | "despesa")) if c.get(&k.chave).is_some_and(|x| x.tipo != t)))
                    .count();
                classificacao_por = "ia";
                etapa(&mut etapas, "classificar as contas", "ia", format!("{} de {} conta(s) classificada(s)", c.len(), leitura.chaves.len()));
                if conflitos > 0 {
                    etapa(&mut etapas, "classificar as contas", "aviso", format!("{conflitos} conta(s) com tipo da planilha diferente do grupo; vale o tipo da planilha, confira no plano de contas"));
                }
                classes = c;
            }
            Err(err) => etapa(&mut etapas, "classificar as contas", "aviso", format!("{err}; usei as regras")),
        }
    } else {
        etapa(&mut etapas, "classificar as contas", "regras", format!("{} conta(s) pelas palavras-chave", leitura.chaves.len()));
    }

    // 5. um livro por empresa, conferido ao centavo
    let montagens = planilha::montar(&leitura, &classes, 1);
    let todas_conferem = montagens.iter().all(|m| m.conferencia["confere"] == json!(true));
    etapa(&mut etapas, "conferir", "motor", if todas_conferem { "soma lida = soma gravada, ao centavo, em todas as empresas".to_string() } else { "ATENÇÃO: alguma soma não conferiu".to_string() });

    // 6. clientes + pipeline
    let uma_so = montagens.len() == 1;
    let mut empresas = Vec::new();
    for m in montagens {
        let sugestao = empresas_ia.iter().find(|x| dados::util::normalizar_texto(&x.nome) == dados::util::normalizar_texto(&m.empresa));
        let (cliente_id, novo) = match p.cliente_id.filter(|_| uma_so) {
            Some(c) => (c, false),
            None => cliente_por_nome(e, escritorio_id, &m.empresa, sugestao).await?,
        };
        if let Some(anexo) = sugestao.and_then(|s| s.anexo_simples.as_deref()).filter(|_| novo) {
            let _ = dados::simples::configurar(&e.pool, cliente_id, Some(anexo), false).await;
        }
        let pacote = Pacote { arquivo: p.nome.clone(), lancamentos: m.livro.lancamentos.clone(), grupos: m.livro.grupos.clone().into_iter().collect(), arquivo_id: None, leitura: None };
        let bytes = serde_json::to_vec(&pacote).map_err(|err| ErroApi::interno(err.to_string()))?;
        let fonte = pipeline::fonte_por_estrutura(&e.pool, &e.cofre, cliente_id, "planilha_lida", &format!("Planilha: {}", p.nome), &impressao).await?;
        let ingestao = pipeline::ingerir(&e.pool, &e.cofre, fonte.id, Entrada::Arquivo { nome: p.nome.clone(), bytes }).await?;

        // 7. fechamento do último mês fechado com dados
        let fechamento = if p.gerar_fechamento {
            let competencia = m.livro.competencia_padrao(&chrono::Local::now().format("%Y-%m-%d").to_string());
            match ia::fechamento::gerar(&e.pool, e.ia.as_ref(), cliente_id, &competencia).await {
                Ok(f) => Some(json!({"competencia": f.competencia, "gerado_por": f.gerado_por, "verificacao": f.verificacao})),
                Err(err) => Some(json!({"competencia": competencia, "erro": err.mensagem})),
            }
        } else {
            None
        };
        let duplicidades = dados::duplicidades::contar(&e.pool, cliente_id).await?;
        empresas.push(EmpresaImportada { cliente_id, nome: m.empresa, cliente_novo: novo, conferencia: m.conferencia, ingestao, fechamento, duplicidades });
    }
    etapa(&mut etapas, "gravar", "motor", format!("{} empresa(s) gravada(s) na base (camada bruta → padronizada)", empresas.len()));
    Ok(Importacao {
        arquivo: p.nome,
        leitura_por: leitura_por.into(),
        classificacao_por: classificacao_por.into(),
        etapas,
        observacoes,
        mapeamento,
        descartes: leitura.descartes,
        empresas,
    })
}

/// Cliente do escritório com esse nome (sem caixa/acento) ou um novo.
async fn cliente_por_nome(e: &AppEstado, escritorio_id: i64, nome: &str, sugestao: Option<&EmpresaSugerida>) -> Result<(i64, bool), ErroApi> {
    let alvo = dados::util::normalizar_texto(nome);
    let existentes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE escritorio_id = ?").bind(escritorio_id).fetch_all(&e.pool).await?;
    if let Some((id, _)) = existentes.iter().find(|(_, n)| dados::util::normalizar_texto(n) == alvo) {
        return Ok((*id, false));
    }
    let regime = sugestao.and_then(|s| s.regime.as_deref()).filter(|r| ["simples_nacional", "lucro_presumido", "lucro_real"].contains(r));
    let segmento = sugestao.and_then(|s| s.atividade.as_deref());
    let c = pipeline::criar_cliente(&e.pool, nome, None, regime, segmento).await?;
    sqlx::query("UPDATE clientes SET escritorio_id = ? WHERE id = ?").bind(escritorio_id).bind(c.id).execute(&e.pool).await?;
    Ok((c.id, true))
}

/// Rota multipart: `arquivo` (obrigatório), `cliente_id` e `fechamento` ("nao" para pular).
pub async fn rota(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, mut multipart: Multipart) -> Result<Json<Importacao>, ErroApi> {
    let mut arquivo: Option<(String, Vec<u8>)> = None;
    let mut cliente_id = None;
    let mut gerar_fechamento = true;
    while let Some(campo) = multipart.next_field().await.map_err(|err| ErroApi::requisicao(format!("multipart inválido: {err}")))? {
        match campo.name() {
            Some("arquivo") => {
                let nome = campo.file_name().unwrap_or("planilha.csv").to_string();
                let bytes = campo.bytes().await.map_err(|err| ErroApi::requisicao(format!("falha ao ler o arquivo: {err}")))?;
                arquivo = Some((nome, bytes.to_vec()));
            }
            Some("cliente_id") => cliente_id = campo.text().await.ok().and_then(|t| t.trim().parse::<i64>().ok()),
            Some("fechamento") => gerar_fechamento = campo.text().await.map(|t| t.trim() != "nao").unwrap_or(true),
            _ => {}
        }
    }
    let (nome, bytes) = arquivo.ok_or_else(|| ErroApi::requisicao("envie o arquivo no campo 'arquivo'"))?;
    if bytes.is_empty() {
        return Err(ErroApi::requisicao("arquivo vazio"));
    }
    // acesso de cliente: sempre a própria empresa
    let cliente_id = u.cliente_id.or(cliente_id);
    Ok(Json(importar(&e, u.escritorio_id, Pedido { nome, bytes, cliente_id, gerar_fechamento }).await?))
}
