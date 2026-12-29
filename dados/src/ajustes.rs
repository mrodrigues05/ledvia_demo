//! Ajustes de fechamento: o agente acha, o escritório aprova.
//!
//! Cinco espécies, todas achadas e calculadas em código a partir da base do
//! cliente (a IA não entra na conta):
//! - `lancar_movimento`: movimento do extrato sem lançamento (tarifa, IOF,
//!   rendimento...) vira lançamento quitado, já conciliado com o movimento. A
//!   categoria vem do histórico do próprio cliente (descrições parecidas) ou de
//!   palavras-chave do extrato; sem categoria, o agente não propõe sozinho;
//! - `conciliar`: movimento sem lançamento que tem um título quitado compatível
//!   (a mesma pontuação da conciliação assistida);
//! - `definir_conta`: título pago sem conta bancária cujo movimento está no extrato;
//! - `provisionar`: despesa da mesma contraparte nos 3 meses anteriores que não
//!   veio no mês; o valor é a mediana dos 3 meses;
//! - `estornar_provisao`: a despesa real chegou; a provisão sai.
//!
//! Nada muda sem aprovação (as propostas passam por `acoes`). Cada ajuste
//! aplicado fica registrado em `ajustes_contabeis`, com quem aprovou, e pode ser
//! desfeito. Mês com fechamento revisado não recebe ajuste: reabra antes.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::util::{formatar_reais, normalizar_texto};

#[derive(Debug, thiserror::Error)]
pub enum ErroAjuste {
    #[error("{0}")]
    Invalido(String),
    #[error("{0}")]
    NaoEncontrado(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

fn invalido(m: impl Into<String>) -> ErroAjuste {
    ErroAjuste::Invalido(m.into())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "especie", rename_all = "snake_case")]
pub enum Ajuste {
    LancarMovimento {
        movimento_id: i64,
        categoria_id: Option<i64>,
        /// Conta que o cliente não tem e que o ajuste cria (p.ex. "Tarifas bancárias").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nova_categoria: Option<NovaCategoria>,
    },
    Conciliar { movimento_id: i64, lancamento_id: i64 },
    DefinirConta { lancamento_id: i64, conta_bancaria_id: i64 },
    Provisionar { competencia: String, contraparte_id: i64, centavos: i64, categoria_id: Option<i64> },
    EstornarProvisao { lancamento_id: i64 },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NovaCategoria {
    pub nome: String,
    /// Grupo da DRE da conta nova.
    pub grupo: String,
}

impl Ajuste {
    pub fn especie(&self) -> &'static str {
        match self {
            Ajuste::LancarMovimento { .. } => "lancar_movimento",
            Ajuste::Conciliar { .. } => "conciliar",
            Ajuste::DefinirConta { .. } => "definir_conta",
            Ajuste::Provisionar { .. } => "provisionar",
            Ajuste::EstornarProvisao { .. } => "estornar_provisao",
        }
    }

    /// Identifica o ajuste sem a categoria: casa o candidato com a proposta
    /// mesmo depois de o escritório trocar a categoria.
    pub fn chave(&self) -> String {
        match self {
            Ajuste::LancarMovimento { movimento_id, .. } => format!("lancar_movimento:{movimento_id}"),
            Ajuste::Conciliar { movimento_id, lancamento_id } => format!("conciliar:{movimento_id}:{lancamento_id}"),
            Ajuste::DefinirConta { lancamento_id, .. } => format!("definir_conta:{lancamento_id}"),
            Ajuste::Provisionar { competencia, contraparte_id, .. } => format!("provisionar:{contraparte_id}:{competencia}"),
            Ajuste::EstornarProvisao { lancamento_id } => format!("estornar_provisao:{lancamento_id}"),
        }
    }

    pub fn categoria(&self) -> Option<i64> {
        match self {
            Ajuste::LancarMovimento { categoria_id, .. } | Ajuste::Provisionar { categoria_id, .. } => *categoria_id,
            _ => None,
        }
    }

    /// Troca a categoria (só nas espécies que criam lançamento).
    pub fn com_categoria(&self, nova: Option<i64>) -> Result<Ajuste, ErroAjuste> {
        let mut a = self.clone();
        match &mut a {
            Ajuste::LancarMovimento { categoria_id, nova_categoria, .. } => {
                *categoria_id = nova;
                *nova_categoria = None;
            }
            Ajuste::Provisionar { categoria_id, .. } => *categoria_id = nova,
            _ => return Err(invalido("este ajuste não tem categoria")),
        }
        Ok(a)
    }
}

/// O que o ajuste faz, calculado em código antes da aprovação.
#[derive(Debug, Clone, Serialize)]
pub struct Previa {
    pub competencia: String,
    pub resumo: String,
    /// Efeito no resultado do mês, em centavos (+ aumenta, − reduz).
    pub efeito: i64,
}

fn reais(centavos: i64) -> String {
    formatar_reais(centavos as f64 / 100.0)
}

fn data_br(d: &str) -> String {
    NaiveDate::parse_from_str(d, "%Y-%m-%d").map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_else(|_| d.to_string())
}

fn mes_br(comp: &str) -> String {
    const MESES: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    let m: usize = comp.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(0);
    match MESES.get(m.wrapping_sub(1)) {
        Some(n) => format!("{n}/{}", &comp[..4]),
        None => comp.to_string(),
    }
}

fn fim_do_mes(comp: &str) -> Option<String> {
    crate::util::parse_competencia(comp)?;
    crate::util::somar_meses(comp, 1).map(|m| format!("{m}-01"))
}

/// Mediana de valores em centavos (média dos dois do meio, arredondada, quando par).
pub fn mediana(v: &[i64]) -> i64 {
    let mut s = v.to_vec();
    s.sort_unstable();
    match s.len() {
        0 => 0,
        n if n % 2 == 1 => s[n / 2],
        n => (s[n / 2 - 1] + s[n / 2] + 1).div_euclid(2),
    }
}

/// Efeito no resultado: receita soma, despesa subtrai; conta fora da DRE não mexe.
pub fn efeito(tipo: &str, centavos: i64, grupo: Option<&str>) -> i64 {
    if grupo == Some("nao_operacional") {
        return 0;
    }
    if tipo == "receita" { centavos } else { -centavos }
}

#[derive(Debug, Clone, Serialize)]
pub struct Categoria {
    pub id: i64,
    pub nome: String,
    pub tipo: String,
    pub grupo: String,
}

async fn categorias(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Categoria>, sqlx::Error> {
    let linhas: Vec<(i64, String, String, String)> =
        sqlx::query_as("SELECT id, nome, tipo, COALESCE(grupo_dre, 'nao_classificado') FROM categorias WHERE cliente_id = ? ORDER BY nome, id")
            .bind(cliente_id)
            .fetch_all(pool)
            .await?;
    // a mesma conta pode vir de duas fontes: fica a de menor id
    let mut vistos = HashSet::new();
    let mut v: Vec<Categoria> = Vec::new();
    for (id, nome, tipo, grupo) in linhas {
        if vistos.insert((normalizar_texto(&nome), tipo.clone())) {
            v.push(Categoria { id, nome, tipo, grupo });
        } else if let Some(c) = v.iter_mut().find(|c| normalizar_texto(&c.nome) == normalizar_texto(&nome) && c.tipo == tipo && id < c.id) {
            c.id = id;
        }
    }
    Ok(v)
}

async fn categoria_do_cliente(pool: &SqlitePool, cliente_id: i64, id: i64, tipo: &str) -> Result<(String, String), ErroAjuste> {
    let c: Option<(String, String, String)> = sqlx::query_as("SELECT nome, tipo, COALESCE(grupo_dre, 'nao_classificado') FROM categorias WHERE id = ? AND cliente_id = ?")
        .bind(id)
        .bind(cliente_id)
        .fetch_optional(pool)
        .await?;
    let (nome, t, grupo) = c.ok_or_else(|| invalido(format!("a categoria {id} não é deste cliente")))?;
    if t != tipo {
        return Err(invalido(format!("\"{nome}\" é conta de {t}; este lançamento é {tipo}")));
    }
    Ok((nome, grupo))
}

async fn bloqueio(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<String>, sqlx::Error> {
    let st: Option<String> = sqlx::query_scalar("SELECT status FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_optional(pool)
        .await?;
    Ok((st.as_deref() == Some("revisado")).then(|| format!("o fechamento de {} já foi revisado; reabra antes de ajustar", mes_br(competencia))))
}

/// A conta da contabilidade de um movimento: a do livro quando o extrato tem outro nome.
/// Lançar na conta do livro mantém a regra que une "Itaú" e "Banco 341 c/c ..." de pé.
async fn conta_do_livro(pool: &SqlitePool, cliente_id: i64, conta_id: i64) -> Result<(i64, String), sqlx::Error> {
    let nome: String = sqlx::query_scalar("SELECT nome FROM contas_bancarias WHERE id = ?").bind(conta_id).fetch_one(pool).await?;
    let b = crate::contabil::bancos(pool, cliente_id).await?;
    let final_ = b.nome(&nome).to_string();
    if final_ == nome {
        return Ok((conta_id, nome));
    }
    let id: Option<i64> = sqlx::query_scalar("SELECT id FROM contas_bancarias WHERE cliente_id = ? AND nome = ? ORDER BY id LIMIT 1")
        .bind(cliente_id)
        .bind(&final_)
        .fetch_optional(pool)
        .await?;
    Ok((id.unwrap_or(conta_id), final_))
}

/// (data, tipo, valor em centavos, descrição, conta, conta_id, lancamento_id)
type Movimento = (String, String, i64, Option<String>, Option<String>, Option<i64>, Option<i64>);

async fn movimento(pool: &SqlitePool, cliente_id: i64, id: i64) -> Result<Movimento, ErroAjuste> {
    sqlx::query_as(
        "SELECT m.data, m.tipo, CAST(ROUND(m.valor * 100) AS INTEGER), m.descricao, cb.nome, m.conta_bancaria_id, m.lancamento_id
         FROM movimentos_bancarios m LEFT JOIN contas_bancarias cb ON cb.id = m.conta_bancaria_id WHERE m.id = ? AND m.cliente_id = ? AND m.origem = 'banco'",
    )
    .bind(id)
    .bind(cliente_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| ErroAjuste::NaoEncontrado(format!("movimento {id} não encontrado")))
}

/// (tipo, descrição, valor em centavos, competência, pagamento, status, conta_id, fonte, id_externo, contraparte_id)
type Titulo = (String, Option<String>, i64, String, Option<String>, String, Option<i64>, String, String, Option<i64>);

async fn titulo(pool: &SqlitePool, cliente_id: i64, id: i64) -> Result<Titulo, ErroAjuste> {
    sqlx::query_as(
        "SELECT l.tipo, l.descricao, CAST(ROUND(COALESCE(l.valor_pago, l.valor) * 100) AS INTEGER), l.data_competencia, l.data_pagamento,
                l.status, l.conta_bancaria_id, f.tipo, l.id_externo, l.contraparte_id
         FROM lancamentos l JOIN fontes f ON f.id = l.fonte_id WHERE l.id = ? AND l.cliente_id = ?",
    )
    .bind(id)
    .bind(cliente_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| ErroAjuste::NaoEncontrado(format!("lançamento {id} não encontrado")))
}

fn texto(d: &Option<String>, padrao: &str) -> String {
    d.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(padrao).to_string()
}

/// Confere o ajuste contra a base e monta o resumo (em código).
pub async fn validar(pool: &SqlitePool, cliente_id: i64, a: &Ajuste) -> Result<Previa, ErroAjuste> {
    let previa = match a {
        Ajuste::LancarMovimento { movimento_id, categoria_id, nova_categoria } => {
            let (data, tipo, cent, desc, conta, conta_id, lanc) = movimento(pool, cliente_id, *movimento_id).await?;
            if lanc.is_some() {
                return Err(invalido("o movimento já está conciliado"));
            }
            if conta_id.is_none() {
                return Err(invalido("o movimento não tem conta bancária"));
            }
            let tipo_l = if tipo == "credito" { "receita" } else { "despesa" };
            // o nome da conta na contabilidade (o do ERP quando o extrato tem outro)
            let conta = match conta_id {
                Some(c) => Some(conta_do_livro(pool, cliente_id, c).await?.1),
                None => conta,
            };
            let (cat, grupo) = match (categoria_id, nova_categoria) {
                (Some(id), _) => {
                    let (n, g) = categoria_do_cliente(pool, cliente_id, *id, tipo_l).await?;
                    (format!(" em {n}"), Some(g))
                }
                (None, Some(nova)) => {
                    let rotulo = crate::plano_contas::grupos_validos()
                        .into_iter()
                        .find(|(g, _)| *g == nova.grupo)
                        .map(|(_, r)| r)
                        .ok_or_else(|| invalido(format!("grupo \"{}\" não existe", nova.grupo)))?;
                    let nome = nova.nome.trim();
                    if nome.is_empty() || nome.chars().count() > 80 {
                        return Err(invalido("o nome da conta nova precisa ter de 1 a 80 caracteres"));
                    }
                    (format!(" em {nome} (conta nova, em {rotulo})"), Some(nova.grupo.clone()))
                }
                (None, None) => (" sem categoria".to_string(), None),
            };
            Previa {
                competencia: data[..7].to_string(),
                resumo: format!(
                    "Lançar \"{}\" de {} em {} ({}) como {tipo_l}{cat}, já conciliado com o extrato",
                    texto(&desc, "movimento do extrato"),
                    reais(cent),
                    data_br(&data),
                    conta.unwrap_or_default()
                ),
                efeito: efeito(tipo_l, cent, grupo.as_deref()),
            }
        }
        Ajuste::Conciliar { movimento_id, lancamento_id } => {
            let (data, tipo, cent, desc, _, _, lanc) = movimento(pool, cliente_id, *movimento_id).await?;
            if lanc.is_some() {
                return Err(invalido("o movimento já está conciliado"));
            }
            let (t, d, v, _, pag, status, _, _, _, _) = titulo(pool, cliente_id, *lancamento_id).await?;
            if (t == "receita") != (tipo == "credito") {
                return Err(invalido("sentidos diferentes: crédito liga com receita e débito com despesa"));
            }
            if status != "quitado" {
                return Err(invalido("o lançamento não está pago"));
            }
            let usado: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM movimentos_bancarios WHERE lancamento_id = ?").bind(lancamento_id).fetch_one(pool).await?;
            if usado > 0 {
                return Err(invalido("o lançamento já está ligado a outro movimento"));
            }
            Previa {
                competencia: data[..7].to_string(),
                resumo: format!(
                    "Conciliar o movimento \"{}\" de {} em {} com o lançamento \"{}\" de {} pago em {}",
                    texto(&desc, "do extrato"),
                    reais(cent),
                    data_br(&data),
                    texto(&d, "sem descrição"),
                    reais(v),
                    pag.as_deref().map(data_br).unwrap_or_default()
                ),
                efeito: 0,
            }
        }
        Ajuste::DefinirConta { lancamento_id, conta_bancaria_id } => {
            let (_, d, v, comp, pag, status, conta, _, _, _) = titulo(pool, cliente_id, *lancamento_id).await?;
            if conta.is_some() {
                return Err(invalido("o lançamento já tem conta bancária"));
            }
            if status != "quitado" {
                return Err(invalido("o lançamento não está pago"));
            }
            let existe: Option<i64> = sqlx::query_scalar("SELECT id FROM contas_bancarias WHERE id = ? AND cliente_id = ?")
                .bind(conta_bancaria_id)
                .bind(cliente_id)
                .fetch_optional(pool)
                .await?;
            existe.ok_or_else(|| invalido("a conta bancária não é deste cliente"))?;
            let (_, nome) = conta_do_livro(pool, cliente_id, *conta_bancaria_id).await?;
            let quando = pag.unwrap_or(comp);
            Previa {
                competencia: quando[..7].to_string(),
                resumo: format!("Pôr o lançamento \"{}\" de {} pago em {} na conta {nome}, onde o extrato mostra o pagamento", texto(&d, "sem descrição"), reais(v), data_br(&quando)),
                efeito: 0,
            }
        }
        Ajuste::Provisionar { competencia, contraparte_id, centavos, categoria_id } => {
            if crate::util::parse_competencia(competencia).is_none() {
                return Err(invalido("competência inválida; use AAAA-MM"));
            }
            if *centavos <= 0 {
                return Err(invalido("a provisão precisa de valor positivo"));
            }
            let nome: Option<String> = sqlx::query_scalar("SELECT nome FROM contrapartes WHERE id = ? AND cliente_id = ?")
                .bind(contraparte_id)
                .bind(cliente_id)
                .fetch_optional(pool)
                .await?;
            let nome = nome.ok_or_else(|| invalido("a contraparte não é deste cliente"))?;
            let ja: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ? AND contraparte_id = ? AND tipo = 'despesa' AND status <> 'cancelado' AND substr(data_competencia, 1, 7) = ?",
            )
            .bind(cliente_id)
            .bind(contraparte_id)
            .bind(competencia)
            .fetch_one(pool)
            .await?;
            if ja > 0 {
                return Err(invalido(format!("{nome} já tem despesa em {}", mes_br(competencia))));
            }
            let (cat, grupo) = match categoria_id {
                Some(id) => {
                    let (n, g) = categoria_do_cliente(pool, cliente_id, *id, "despesa").await?;
                    (format!(" em {n}"), Some(g))
                }
                None => (String::new(), None),
            };
            Previa {
                competencia: competencia.clone(),
                resumo: format!("Provisionar {} de {nome} em {}{cat} (despesa a pagar, a conferir quando o documento chegar)", reais(*centavos), mes_br(competencia)),
                efeito: efeito("despesa", *centavos, grupo.as_deref()),
            }
        }
        Ajuste::EstornarProvisao { lancamento_id } => {
            let (_, d, v, comp, _, status, _, fonte, id_ext, _) = titulo(pool, cliente_id, *lancamento_id).await?;
            if fonte != "ajuste" || !id_ext.starts_with("prov:") {
                return Err(invalido("só provisões do escritório podem ser estornadas aqui"));
            }
            if status != "aberto" {
                return Err(invalido("a provisão não está em aberto"));
            }
            Previa {
                competencia: comp[..7].to_string(),
                resumo: format!("Estornar \"{}\" de {} em {}: a despesa real já está no livro", texto(&d, "provisão"), reais(v), mes_br(&comp[..7])),
                efeito: v,
            }
        }
    };
    if let Some(m) = bloqueio(pool, cliente_id, &previa.competencia).await? {
        return Err(invalido(m));
    }
    Ok(previa)
}

/// A fonte dos lançamentos que o escritório cria (não aparece em Fontes nem sincroniza).
async fn fonte_ajustes(tx: &mut sqlx::SqliteConnection, cliente_id: i64) -> Result<i64, sqlx::Error> {
    let id: Option<i64> = sqlx::query_scalar("SELECT id FROM fontes WHERE cliente_id = ? AND tipo = 'ajuste' ORDER BY id LIMIT 1").bind(cliente_id).fetch_optional(&mut *tx).await?;
    match id {
        Some(id) => Ok(id),
        None => sqlx::query_scalar("INSERT INTO fontes (cliente_id, tipo, nome) VALUES (?, 'ajuste', 'Ajustes do escritório') RETURNING id").bind(cliente_id).fetch_one(&mut *tx).await,
    }
}

/// A conta nova do ajuste; se o cliente já tem uma com o mesmo nome e tipo, usa essa.
async fn criar_categoria(tx: &mut sqlx::SqliteConnection, cliente_id: i64, fonte: i64, nova: &NovaCategoria, tipo: &str) -> Result<i64, sqlx::Error> {
    let nome = nova.nome.trim();
    let existentes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM categorias WHERE cliente_id = ? AND tipo = ? ORDER BY id").bind(cliente_id).bind(tipo).fetch_all(&mut *tx).await?;
    if let Some((id, _)) = existentes.iter().find(|(_, n)| normalizar_texto(n) == normalizar_texto(nome)) {
        return Ok(*id);
    }
    sqlx::query_scalar(
        "INSERT INTO categorias (cliente_id, nome, tipo, grupo_dre, grupo_dre_manual, fonte_id, id_externo) VALUES (?, ?, ?, ?, 1, ?, ?)
         ON CONFLICT (fonte_id, id_externo) DO UPDATE SET nome = excluded.nome RETURNING id",
    )
    .bind(cliente_id)
    .bind(nome)
    .bind(tipo)
    .bind(&nova.grupo)
    .bind(fonte)
    .bind(format!("cat:{tipo}:{}", normalizar_texto(nome)))
    .fetch_one(&mut *tx)
    .await
}

/// Executa o ajuste aprovado e registra. Devolve o id do registro.
pub async fn executar(pool: &SqlitePool, cliente_id: i64, a: &Ajuste, quem: &str, proposta_id: Option<i64>) -> Result<i64, ErroAjuste> {
    let previa = validar(pool, cliente_id, a).await?;
    let lanc: Option<i64>;
    let mut mov: Option<i64> = None;
    let desfazer: Value;
    // leituras que dependem de outras funções antes da transação
    let conta_livro = match a {
        Ajuste::LancarMovimento { movimento_id, .. } => {
            let (_, _, _, _, _, conta_id, _) = movimento(pool, cliente_id, *movimento_id).await?;
            Some(conta_do_livro(pool, cliente_id, conta_id.unwrap_or_default()).await?.0)
        }
        Ajuste::DefinirConta { conta_bancaria_id, .. } => Some(conta_do_livro(pool, cliente_id, *conta_bancaria_id).await?.0),
        _ => None,
    };
    let mut tx = pool.begin().await?;
    match a {
        Ajuste::LancarMovimento { movimento_id, categoria_id, nova_categoria } => {
            let (data, tipo, cent, desc, _, _, _) = movimento(pool, cliente_id, *movimento_id).await?;
            let fonte = fonte_ajustes(&mut tx, cliente_id).await?;
            let tipo_l = if tipo == "credito" { "receita" } else { "despesa" };
            let categoria_id = match (categoria_id, nova_categoria) {
                (Some(id), _) => Some(*id),
                (None, Some(nova)) => Some(criar_categoria(&mut tx, cliente_id, fonte, nova, tipo_l).await?),
                (None, None) => None,
            };
            let valor = cent as f64 / 100.0;
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, valor_pago, data_competencia, data_pagamento, status,
                    categoria_id, categoria_manual, conta_bancaria_id, conta_manual, fonte_id, id_externo)
                 VALUES (?, ?, ?, ?, ?, ?, ?, 'quitado', ?, ?, ?, 1, ?, ?) RETURNING id",
            )
            .bind(cliente_id)
            .bind(tipo_l)
            .bind(texto(&desc, "Movimento do extrato"))
            .bind(valor)
            .bind(valor)
            .bind(&data)
            .bind(&data)
            .bind(categoria_id)
            .bind(categoria_id.is_some() as i64)
            .bind(conta_livro)
            .bind(fonte)
            .bind(format!("mov:{movimento_id}"))
            .fetch_one(&mut *tx)
            .await?;
            let n = sqlx::query("UPDATE movimentos_bancarios SET lancamento_id = ? WHERE id = ? AND lancamento_id IS NULL")
                .bind(id)
                .bind(movimento_id)
                .execute(&mut *tx)
                .await?
                .rows_affected();
            if n != 1 {
                return Err(invalido("o movimento foi conciliado enquanto isso"));
            }
            (lanc, mov) = (Some(id), Some(*movimento_id));
            desfazer = json!({ "apagar_lancamento": id });
        }
        Ajuste::Conciliar { movimento_id, lancamento_id } => {
            sqlx::query("DELETE FROM conciliacoes_rejeitadas WHERE movimento_id = ? AND lancamento_id = ?").bind(movimento_id).bind(lancamento_id).execute(&mut *tx).await?;
            let n = sqlx::query("UPDATE movimentos_bancarios SET lancamento_id = ? WHERE id = ? AND lancamento_id IS NULL")
                .bind(lancamento_id)
                .bind(movimento_id)
                .execute(&mut *tx)
                .await?
                .rows_affected();
            if n != 1 {
                return Err(invalido("o movimento foi conciliado enquanto isso"));
            }
            (lanc, mov) = (Some(*lancamento_id), Some(*movimento_id));
            desfazer = json!({ "desconciliar": movimento_id });
        }
        Ajuste::DefinirConta { lancamento_id, .. } => {
            let manual: i64 = sqlx::query_scalar("SELECT conta_manual FROM lancamentos WHERE id = ?").bind(lancamento_id).fetch_one(&mut *tx).await?;
            sqlx::query("UPDATE lancamentos SET conta_bancaria_id = ?, conta_manual = 1 WHERE id = ? AND conta_bancaria_id IS NULL")
                .bind(conta_livro)
                .bind(lancamento_id)
                .execute(&mut *tx)
                .await?;
            lanc = Some(*lancamento_id);
            desfazer = json!({ "tirar_conta": lancamento_id, "conta_manual": manual });
        }
        Ajuste::Provisionar { competencia, contraparte_id, centavos, categoria_id } => {
            // dia e prazo da última despesa da contraparte
            let ultimo: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT data_competencia, data_vencimento FROM lancamentos WHERE cliente_id = ? AND contraparte_id = ? AND tipo = 'despesa'
                   AND status <> 'cancelado' AND data_competencia < ? ORDER BY data_competencia DESC, id DESC LIMIT 1",
            )
            .bind(cliente_id)
            .bind(contraparte_id)
            .bind(format!("{competencia}-01"))
            .fetch_optional(&mut *tx)
            .await?;
            let (data, venc) = datas_da_provisao(competencia, ultimo.as_ref().map(|(c, v)| (c.as_str(), v.as_deref())));
            let nome: String = sqlx::query_scalar("SELECT nome FROM contrapartes WHERE id = ?").bind(contraparte_id).fetch_one(&mut *tx).await?;
            let fonte = fonte_ajustes(&mut tx, cliente_id).await?;
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, data_competencia, data_vencimento, status,
                    categoria_id, categoria_manual, contraparte_id, fonte_id, id_externo)
                 VALUES (?, 'despesa', ?, ?, ?, ?, 'aberto', ?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(cliente_id)
            .bind(format!("Provisão: {nome}"))
            .bind(*centavos as f64 / 100.0)
            .bind(&data)
            .bind(&venc)
            .bind(categoria_id)
            .bind(categoria_id.is_some() as i64)
            .bind(contraparte_id)
            .bind(fonte)
            .bind(format!("prov:{contraparte_id}:{competencia}"))
            .fetch_one(&mut *tx)
            .await?;
            lanc = Some(id);
            desfazer = json!({ "apagar_lancamento": id });
        }
        Ajuste::EstornarProvisao { lancamento_id } => {
            sqlx::query("UPDATE lancamentos SET status = 'cancelado' WHERE id = ? AND status = 'aberto'").bind(lancamento_id).execute(&mut *tx).await?;
            lanc = Some(*lancamento_id);
            desfazer = json!({ "reabrir": lancamento_id });
        }
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO ajustes_contabeis (cliente_id, competencia, especie, descricao, centavos, lancamento_id, movimento_id, desfazer, proposta_id, aprovado_por)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(cliente_id)
    .bind(&previa.competencia)
    .bind(a.especie())
    .bind(&previa.resumo)
    .bind(previa.efeito)
    .bind(lanc)
    .bind(mov)
    .bind(desfazer.to_string())
    .bind(proposta_id)
    .bind(quem)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Data de competência e vencimento da provisão: o mesmo dia do mês e o mesmo
/// prazo da última despesa (dia limitado ao fim do mês); sem histórico, dia 1º.
pub fn datas_da_provisao(competencia: &str, ultimo: Option<(&str, Option<&str>)>) -> (String, Option<String>) {
    let primeiro = NaiveDate::parse_from_str(&format!("{competencia}-01"), "%Y-%m-%d").ok();
    let Some(primeiro) = primeiro else { return (format!("{competencia}-01"), None) };
    let ultimo_dia = crate::util::somar_meses(competencia, 1)
        .and_then(|m| NaiveDate::parse_from_str(&format!("{m}-01"), "%Y-%m-%d").ok())
        .and_then(|d| d.pred_opt())
        .unwrap_or(primeiro);
    let Some((comp, venc)) = ultimo else { return (primeiro.to_string(), None) };
    let Ok(c) = NaiveDate::parse_from_str(comp, "%Y-%m-%d") else { return (primeiro.to_string(), None) };
    use chrono::Datelike;
    let dia = c.day().min(ultimo_dia.day());
    let data = primeiro.with_day(dia).unwrap_or(primeiro);
    let prazo = venc.and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok()).map(|v| (v - c).num_days());
    (data.to_string(), prazo.map(|p| (data + chrono::Duration::days(p)).to_string()))
}

/// Desfaz um ajuste aplicado.
pub async fn desfazer(pool: &SqlitePool, cliente_id: i64, id: i64, quem: &str) -> Result<(), ErroAjuste> {
    let r: Option<(String, String, Option<String>)> =
        sqlx::query_as("SELECT competencia, desfazer, desfeito_em FROM ajustes_contabeis WHERE id = ? AND cliente_id = ?").bind(id).bind(cliente_id).fetch_optional(pool).await?;
    let (comp, d, desfeito) = r.ok_or_else(|| ErroAjuste::NaoEncontrado("ajuste não encontrado".into()))?;
    if desfeito.is_some() {
        return Err(invalido("o ajuste já foi desfeito"));
    }
    if let Some(m) = bloqueio(pool, cliente_id, &comp).await? {
        return Err(invalido(m));
    }
    let d: Value = serde_json::from_str(&d).unwrap_or_default();
    if let Some(m) = d["desconciliar"].as_i64() {
        // lembra o par recusado: a conciliação automática não religa
        crate::higiene::desfazer_conciliacao(pool, cliente_id, m).await?;
    }
    let mut tx = pool.begin().await?;
    if let Some(l) = d["apagar_lancamento"].as_i64() {
        sqlx::query("DELETE FROM lancamentos WHERE id = ? AND cliente_id = ? AND fonte_id IN (SELECT id FROM fontes WHERE tipo = 'ajuste')")
            .bind(l)
            .bind(cliente_id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(l) = d["tirar_conta"].as_i64() {
        sqlx::query("UPDATE lancamentos SET conta_bancaria_id = NULL, conta_manual = ? WHERE id = ? AND cliente_id = ?")
            .bind(d["conta_manual"].as_i64().unwrap_or(0))
            .bind(l)
            .bind(cliente_id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(l) = d["reabrir"].as_i64() {
        sqlx::query("UPDATE lancamentos SET status = 'aberto' WHERE id = ? AND cliente_id = ? AND status = 'cancelado'").bind(l).bind(cliente_id).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE ajustes_contabeis SET desfeito_por = ?, desfeito_em = datetime('now') WHERE id = ?").bind(quem).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

// ---------- o agente: achar os candidatos ----------

#[derive(Debug, Clone, Serialize)]
pub struct Candidato {
    pub ajuste: Ajuste,
    pub chave: String,
    pub especie: &'static str,
    pub data: String,
    pub descricao: String,
    pub conta: Option<String>,
    /// Valor do item, em centavos (positivo).
    pub centavos: i64,
    /// Efeito no resultado do mês, em centavos.
    pub efeito: i64,
    pub categoria: Option<String>,
    /// receita | despesa, nas espécies que criam lançamento (filtra as categorias).
    pub tipo_lancamento: Option<&'static str>,
    /// Por que o agente propõe (de onde veio cada número).
    pub motivo: String,
    /// Linhas do cálculo, quando há conta (p.ex. os 3 meses da provisão).
    pub calculo: Vec<String>,
    /// O agente propõe sozinho; os outros ficam para o escritório decidir.
    pub pronto: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Candidatos {
    pub competencia: String,
    pub itens: Vec<Candidato>,
    /// O que o agente viu e não vira ajuste (transferências entre contas...).
    pub avisos: Vec<String>,
    /// Fechamento revisado: nada a propor.
    pub bloqueio: Option<String>,
}

/// Regras de palavras-chave do extrato → (trechos do nome da categoria, grupo da DRE, motivo).
fn palavra_chave(desc: &str, tipo: &str) -> Option<(&'static [&'static str], &'static str, &'static str, &'static str)> {
    let tem = |ps: &[&str]| ps.iter().any(|p| desc.contains(p));
    // palavra curta só vale inteira: "mora" não é "moradia", "iof" não é "biofarma"
    let palavra = |p: &str| motor::classificar::tem_palavra(desc, &[p]);
    if tipo == "despesa" {
        // cesta de serviços do banco, não a cesta básica nem a de Natal
        let cesta_do_banco = palavra("cesta") && !tem(&["cesta basica", "natal", "aliment"]);
        if cesta_do_banco || tem(&["tarifa", "tar ", "pacote serv", "manut conta", "manutencao conta", "anuidade"]) {
            return Some((&["tarifa", "banc"], "despesas_financeiras", "o extrato descreve tarifa bancária", "Tarifas bancárias"));
        }
        if palavra("iof") {
            return Some((&["iof", "tarifa", "banc"], "despesas_financeiras", "o extrato descreve IOF", "IOF"));
        }
        if tem(&["juros"]) || palavra("mora") || (tem(&["encargo"]) && !motor::simples::e_folha(desc)) {
            return Some((&["juros", "financeir"], "despesas_financeiras", "o extrato descreve juros", "Juros e encargos"));
        }
    } else if tem(&["rendimento", "rend pago", "remuneracao", "rentab"]) {
        return Some((&["rendiment", "aplica", "financeir"], "receitas_financeiras", "o extrato descreve rendimento de aplicação", "Rendimentos de aplicações"));
    }
    None
}

/// Categoria por palavra-chave: a primeira cujo nome tem um dos trechos, senão a primeira do grupo.
fn categoria_por_palavra<'a>(cats: &'a [Categoria], tipo: &str, trechos: &[&str], grupo: &str) -> Option<&'a Categoria> {
    for t in trechos {
        if let Some(c) = cats.iter().find(|c| c.tipo == tipo && normalizar_texto(&c.nome).contains(t)) {
            return Some(c);
        }
    }
    cats.iter().find(|c| c.tipo == tipo && c.grupo == grupo)
}

/// Movimentos de transferência entre contas: crédito numa conta e débito de
/// mesmo valor noutra, a até 3 dias. Devolve os ids e os avisos.
pub fn transferencias(movs: &[(i64, String, String, i64, String)]) -> (HashSet<i64>, Vec<String>) {
    let mut usados = HashSet::new();
    let mut avisos = Vec::new();
    for (i, (id_c, data_c, tipo_c, cent_c, conta_c)) in movs.iter().enumerate() {
        if tipo_c != "credito" || usados.contains(id_c) {
            continue;
        }
        let par = movs.iter().enumerate().find(|(j, (id_d, data_d, tipo_d, cent_d, conta_d))| {
            *j != i
                && tipo_d == "debito"
                && cent_d == cent_c
                && conta_d != conta_c
                && !usados.contains(id_d)
                && match (NaiveDate::parse_from_str(data_c, "%Y-%m-%d"), NaiveDate::parse_from_str(data_d, "%Y-%m-%d")) {
                    (Ok(a), Ok(b)) => (a - b).num_days().abs() <= 3,
                    _ => false,
                }
        });
        if let Some((_, (id_d, data_d, _, _, conta_d))) = par {
            usados.insert(*id_c);
            usados.insert(*id_d);
            avisos.push(format!(
                "Transferência de {} de {conta_d} para {conta_c} ({} e {}): não é receita nem despesa; registre a transferência no ERP",
                reais(*cent_c),
                data_br(data_d),
                data_br(data_c)
            ));
        }
    }
    (usados, avisos)
}

/// id, data, tipo, valor em centavos, descrição, conta.
type MovimentoMes = (i64, String, String, i64, Option<String>, Option<String>);
/// Por contraparte: nome, total por mês (AAAA-MM → centavos), categoria mais frequente.
type Recorrencia = (String, HashMap<String, i64>, Option<i64>);

/// Os ajustes que o agente encontra no mês. `hoje` decide se o mês já acabou (provisões).
pub async fn candidatos(pool: &SqlitePool, cliente_id: i64, competencia: &str, hoje: NaiveDate) -> Result<Candidatos, ErroAjuste> {
    let fim = fim_do_mes(competencia).ok_or_else(|| invalido("competência inválida; use AAAA-MM"))?;
    let inicio = format!("{competencia}-01");
    let mut saida = Candidatos { competencia: competencia.to_string(), ..Default::default() };
    if let Some(b) = bloqueio(pool, cliente_id, competencia).await? {
        saida.bloqueio = Some(b);
        return Ok(saida);
    }
    let cats = categorias(pool, cliente_id).await?;
    let grupo_de = |id: Option<i64>| -> Option<String> { cats.iter().find(|c| Some(c.id) == id).map(|c| c.grupo.clone()) };

    // 1. movimentos do mês sem lançamento (a partir da data do saldo inicial da conta)
    let bancos = crate::contabil::bancos(pool, cliente_id).await?;
    let movs: Vec<MovimentoMes> = sqlx::query_as(
        "SELECT m.id, m.data, m.tipo, CAST(ROUND(m.valor * 100) AS INTEGER), m.descricao, cb.nome
         FROM movimentos_bancarios m LEFT JOIN contas_bancarias cb ON cb.id = m.conta_bancaria_id
         WHERE m.cliente_id = ? AND m.origem = 'banco' AND m.lancamento_id IS NULL AND m.data >= ? AND m.data < ? AND m.conta_bancaria_id IS NOT NULL
         ORDER BY m.data, m.id LIMIT 300",
    )
    .bind(cliente_id)
    .bind(&inicio)
    .bind(&fim)
    .fetch_all(pool)
    .await?;
    let movs: Vec<_> = movs
        .into_iter()
        .filter(|(_, data, _, _, _, conta)| {
            let final_ = bancos.nome(conta.as_deref().unwrap_or_default());
            let desde = bancos.contas.iter().find(|c| c.nome == final_).and_then(|c| c.data_saldo_inicial.clone()).unwrap_or_default();
            *data >= desde
        })
        .collect();
    let para_transf: Vec<(i64, String, String, i64, String)> =
        movs.iter().map(|(id, d, t, c, _, conta)| (*id, d.clone(), t.clone(), *c, bancos.nome(conta.as_deref().unwrap_or_default()).to_string())).collect();
    let (transf, avisos) = transferencias(&para_transf);
    saida.avisos.extend(avisos);
    let mut historico: Option<HashMap<(String, String), HashMap<i64, i64>>> = None;
    let chaves_movs: Vec<String> = movs.iter().filter_map(|m| m.4.as_deref().and_then(crate::higiene::chave_descricao)).collect();
    for (mid, data, tipo, cent, desc, conta) in movs {
        if transf.contains(&mid) {
            continue;
        }
        let conta_final = conta.as_deref().map(|c| bancos.nome(c).to_string());
        let descricao = texto(&desc, "Movimento do extrato");
        let tipo_l = if tipo == "credito" { "receita" } else { "despesa" };
        let cand = crate::higiene::candidatos_do_movimento(pool, cliente_id, mid, &data, &tipo, cent as f64 / 100.0, desc.as_deref()).await?;
        if let Some(c) = cand.first() {
            saida.itens.push(Candidato {
                ajuste: Ajuste::Conciliar { movimento_id: mid, lancamento_id: c.lancamento_id },
                chave: format!("conciliar:{mid}:{}", c.lancamento_id),
                especie: "conciliar",
                data: data.clone(),
                descricao: descricao.clone(),
                conta: conta_final,
                centavos: cent,
                efeito: 0,
                categoria: None,
                tipo_lancamento: None,
                motivo: format!(
                    "O lançamento \"{}\" de {} pago em {} parece ser este movimento: {} ({} pontos de 100)",
                    c.descricao.clone().unwrap_or_else(|| "sem descrição".into()),
                    formatar_reais(c.valor),
                    data_br(&c.data_pagamento),
                    c.motivos.join(", "),
                    c.pontos
                ),
                calculo: Vec::new(),
                pronto: c.pontos >= 80,
            });
            continue;
        }
        // categoria: histórico do cliente com descrição parecida; senão palavras-chave
        let chave = crate::higiene::chave_descricao(&descricao);
        if historico.is_none() {
            historico = Some(historico_por_descricao(pool, cliente_id, competencia, &chaves_movs).await?);
        }
        let por_hist = chave
            .as_ref()
            .and_then(|k| historico.as_ref().and_then(|h| h.get(&(tipo_l.to_string(), k.clone()))))
            .and_then(|h| crate::higiene::melhor(h).map(|m| (m, h.values().sum::<i64>())));
        let mut nova: Option<NovaCategoria> = None;
        let (cat, motivo_cat) = match por_hist {
            Some(((id, _, n), total)) => (cats.iter().find(|c| c.id == id), format!("{n} de {total} lançamentos com descrição \"{}…\" estão nesta categoria", chave.clone().unwrap_or_default())),
            None => match palavra_chave(&normalizar_texto(&descricao), tipo_l) {
                Some((trechos, grupo, motivo, nome)) => match categoria_por_palavra(&cats, tipo_l, trechos, grupo) {
                    Some(c) => (Some(c), motivo.to_string()),
                    None => {
                        nova = Some(NovaCategoria { nome: nome.to_string(), grupo: grupo.to_string() });
                        (None, format!("{motivo}; o cliente não tem conta para isso e o ajuste cria \"{nome}\""))
                    }
                },
                None => (None, "sem histórico nem palavra-chave para a categoria: escolha uma ou pergunte ao cliente".to_string()),
            },
        };
        let categoria_id = cat.map(|c| c.id);
        let grupo = grupo_de(categoria_id).or_else(|| nova.as_ref().map(|n| n.grupo.clone()));
        let pronto = categoria_id.is_some() || nova.is_some();
        let nome_cat = cat.map(|c| c.nome.clone()).or_else(|| nova.as_ref().map(|n| format!("{} (conta nova)", n.nome)));
        saida.itens.push(Candidato {
            ajuste: Ajuste::LancarMovimento { movimento_id: mid, categoria_id, nova_categoria: nova },
            chave: format!("lancar_movimento:{mid}"),
            especie: "lancar_movimento",
            data: data.clone(),
            descricao,
            conta: conta_final,
            centavos: cent,
            efeito: efeito(tipo_l, cent, grupo.as_deref()),
            categoria: nome_cat,
            tipo_lancamento: Some(tipo_l),
            motivo: format!("No extrato e não no livro. Categoria: {motivo_cat}"),
            calculo: Vec::new(),
            pronto,
        });
    }

    // 2. títulos pagos sem conta bancária cujo movimento está no extrato do mês
    let sem_conta: Vec<(i64, Option<String>, String, i64, i64, String)> = sqlx::query_as(
        "SELECT l.id, COALESCE(NULLIF(l.descricao, ''), m.descricao), m.data, CAST(ROUND(m.valor * 100) AS INTEGER), m.conta_bancaria_id, cb.nome
         FROM movimentos_bancarios m JOIN lancamentos l ON l.id = m.lancamento_id JOIN contas_bancarias cb ON cb.id = m.conta_bancaria_id
         WHERE m.cliente_id = ? AND l.conta_bancaria_id IS NULL AND l.status = 'quitado' AND m.data >= ? AND m.data < ?
         ORDER BY m.data LIMIT 100",
    )
    .bind(cliente_id)
    .bind(&inicio)
    .bind(&fim)
    .fetch_all(pool)
    .await?;
    for (lid, desc, data, cent, conta_id, _) in sem_conta {
        // a conta do livro, não a do extrato: mantém de pé a regra que une as duas
        let (conta_id, final_) = conta_do_livro(pool, cliente_id, conta_id).await?;
        saida.itens.push(Candidato {
            ajuste: Ajuste::DefinirConta { lancamento_id: lid, conta_bancaria_id: conta_id },
            chave: format!("definir_conta:{lid}"),
            especie: "definir_conta",
            data: data.clone(),
            descricao: texto(&desc, "sem descrição"),
            conta: Some(final_.clone()),
            centavos: cent,
            efeito: 0,
            categoria: None,
            tipo_lancamento: None,
            motivo: format!("O título está pago sem conta bancária; o movimento conciliado com ele está no extrato de {final_} em {}", data_br(&data)),
            calculo: Vec::new(),
            pronto: true,
        });
    }

    // 3. provisões: só com o mês encerrado e com dados no mês
    let encerrado = NaiveDate::parse_from_str(&fim, "%Y-%m-%d").is_ok_and(|f| hoje >= f);
    let n_mes: i64 = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM lancamentos WHERE cliente_id = ? AND data_competencia >= ? AND data_competencia < ? AND status <> 'cancelado')")
        .bind(cliente_id)
        .bind(&inicio)
        .bind(&fim)
        .fetch_one(pool)
        .await?;
    if encerrado && n_mes > 0 {
        let meses: Vec<String> = (1..=3).filter_map(|k| crate::util::somar_meses(competencia, -k)).collect();
        if meses.len() == 3 {
            let desde = format!("{}-01", meses[2]);
            let linhas: Vec<(i64, String, String, i64, Option<i64>)> = sqlx::query_as(
                "SELECT l.contraparte_id, cp.nome, substr(l.data_competencia, 1, 7), SUM(CAST(ROUND(l.valor * 100) AS INTEGER)),
                        (SELECT l2.categoria_id FROM lancamentos l2 WHERE l2.cliente_id = l.cliente_id AND l2.contraparte_id = l.contraparte_id
                           AND l2.tipo = 'despesa' AND l2.status <> 'cancelado' AND l2.categoria_id IS NOT NULL AND l2.data_competencia >= ?2 AND l2.data_competencia < ?3
                         GROUP BY l2.categoria_id ORDER BY COUNT(*) DESC, l2.categoria_id LIMIT 1)
                 FROM lancamentos l JOIN contrapartes cp ON cp.id = l.contraparte_id
                 WHERE l.cliente_id = ?1 AND l.tipo = 'despesa' AND l.status <> 'cancelado' AND l.data_competencia >= ?2 AND l.data_competencia < ?3
                 GROUP BY l.contraparte_id, cp.nome, substr(l.data_competencia, 1, 7)",
            )
            .bind(cliente_id)
            .bind(&desde)
            .bind(&fim)
            .fetch_all(pool)
            .await?;
            let mut por_cp: HashMap<i64, Recorrencia> = HashMap::new();
            for (cp, nome, mes, cent, cat) in linhas {
                let e = por_cp.entry(cp).or_insert_with(|| (nome, HashMap::new(), cat));
                e.1.insert(mes, cent);
            }
            let mut provs: Vec<Candidato> = Vec::new();
            for (cp, (nome, meses_cp, cat)) in por_cp {
                if meses_cp.contains_key(competencia) || !meses.iter().all(|m| meses_cp.get(m).is_some_and(|v| *v > 0)) {
                    continue;
                }
                let categoria_id = cat;
                let grupo = grupo_de(categoria_id);
                if grupo.as_deref() == Some("nao_operacional") {
                    continue;
                }
                let valores: Vec<i64> = meses.iter().rev().map(|m| meses_cp[m]).collect();
                let med = mediana(&valores);
                provs.push(Candidato {
                    ajuste: Ajuste::Provisionar { competencia: competencia.to_string(), contraparte_id: cp, centavos: med, categoria_id },
                    chave: format!("provisionar:{cp}:{competencia}"),
                    especie: "provisionar",
                    data: format!("{competencia}-01"),
                    descricao: format!("Provisão: {nome}"),
                    conta: None,
                    centavos: med,
                    efeito: efeito("despesa", med, grupo.as_deref()),
                    categoria: categoria_id.and_then(|id| cats.iter().find(|c| c.id == id).map(|c| c.nome.clone())),
                    tipo_lancamento: Some("despesa"),
                    motivo: format!("{nome} teve despesa nos 3 meses anteriores e nenhuma em {}. Confirme se a despesa aconteceu antes de aprovar", mes_br(competencia)),
                    calculo: meses.iter().rev().zip(&valores).map(|(m, v)| format!("{}: {}", mes_br(m), reais(*v))).chain([format!("Mediana: {}", reais(med))]).collect(),
                    pronto: true,
                });
            }
            provs.sort_by(|a, b| b.centavos.cmp(&a.centavos).then(a.chave.cmp(&b.chave)));
            provs.truncate(20);
            saida.itens.extend(provs);
        }
    }

    // 4. provisões do escritório cuja despesa real já chegou
    let estornos: Vec<(i64, String, i64, String, i64)> = sqlx::query_as(
        "SELECT p.id, p.descricao, CAST(ROUND(p.valor * 100) AS INTEGER), p.data_competencia,
                (SELECT SUM(CAST(ROUND(r.valor * 100) AS INTEGER)) FROM lancamentos r WHERE r.cliente_id = p.cliente_id AND r.contraparte_id = p.contraparte_id
                   AND r.tipo = 'despesa' AND r.status <> 'cancelado' AND r.fonte_id <> p.fonte_id AND substr(r.data_competencia, 1, 7) = ?2)
         FROM lancamentos p JOIN fontes f ON f.id = p.fonte_id AND f.tipo = 'ajuste'
         WHERE p.cliente_id = ?1 AND p.id_externo LIKE 'prov:%' AND p.status = 'aberto' AND substr(p.data_competencia, 1, 7) = ?2
           AND EXISTS (SELECT 1 FROM lancamentos r WHERE r.cliente_id = p.cliente_id AND r.contraparte_id = p.contraparte_id AND r.tipo = 'despesa'
                         AND r.status <> 'cancelado' AND r.fonte_id <> p.fonte_id AND substr(r.data_competencia, 1, 7) = ?2)",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    for (lid, desc, cent, data, real) in estornos {
        saida.itens.push(Candidato {
            ajuste: Ajuste::EstornarProvisao { lancamento_id: lid },
            chave: format!("estornar_provisao:{lid}"),
            especie: "estornar_provisao",
            data,
            descricao: desc,
            conta: None,
            centavos: cent,
            efeito: cent,
            categoria: None,
            tipo_lancamento: None,
            motivo: format!("A despesa real de {} entrou no livro em {}; sem o estorno ela conta duas vezes", reais(real), mes_br(competencia)),
            calculo: vec![format!("Provisão: {}", reais(cent)), format!("Despesa real: {}", reais(real)), format!("Diferença: {}", reais(real - cent))],
            pronto: true,
        });
    }
    Ok(saida)
}

/// Histórico de categorias por (tipo, chave da descrição), nos 12 meses até a competência.
async fn historico_por_descricao(
    pool: &SqlitePool,
    cliente_id: i64,
    competencia: &str,
    chaves: &[String],
) -> Result<HashMap<(String, String), HashMap<i64, i64>>, sqlx::Error> {
    let desde = crate::util::somar_meses(competencia, -12).map(|m| format!("{m}-01")).unwrap_or_default();
    crate::higiene::historico_por_chave(pool, cliente_id, chaves, Some(&desde)).await
}

// ---------- painel: candidatos + propostas + aplicados ----------

#[derive(Debug, Clone, Serialize)]
pub struct PropostaDoItem {
    pub id: i64,
    pub estado: String,
    pub erro: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ItemPainel {
    #[serde(flatten)]
    pub candidato: Candidato,
    pub proposta: Option<PropostaDoItem>,
    /// O que o cliente respondeu sobre este movimento no pedido (a última resposta que vale).
    pub resposta_cliente: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Aplicado {
    pub id: i64,
    pub especie: String,
    pub descricao: String,
    pub centavos: i64,
    pub lancamento_id: Option<i64>,
    pub aprovado_por: String,
    pub aprovado_em: String,
    pub desfeito_por: Option<String>,
    pub desfeito_em: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TotaisPainel {
    pub encontrados: usize,
    pub prontos: usize,
    pub pendentes: usize,
    /// Efeito no resultado dos ajustes ainda não aplicados (pendentes ou não propostos, sem os recusados).
    pub efeito_a_decidir: i64,
    pub aplicados: usize,
    /// Efeito no resultado do que já foi aplicado e não desfeito.
    pub efeito_aplicado: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Painel {
    pub competencia: String,
    pub itens: Vec<ItemPainel>,
    pub avisos: Vec<String>,
    pub bloqueio: Option<String>,
    pub aplicados: Vec<Aplicado>,
    pub categorias: Vec<Categoria>,
    pub totais: TotaisPainel,
}

/// Últimas propostas de ajuste do cliente, por chave (pendente, recusada ou que falhou).
pub async fn propostas_por_chave(pool: &SqlitePool, cliente_id: i64) -> Result<HashMap<String, PropostaDoItem>, sqlx::Error> {
    let linhas: Vec<(i64, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, estado, parametros, erro FROM acoes_propostas WHERE cliente_id = ? AND tipo = 'ajuste_contabil' AND estado IN ('pendente', 'recusada', 'falhou', 'executando') ORDER BY id",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    let mut m = HashMap::new();
    for (id, estado, p, erro) in linhas {
        let Ok(v) = serde_json::from_str::<Value>(&p) else { continue };
        let Ok(a) = serde_json::from_value::<Ajuste>(v["ajuste"].clone()) else { continue };
        m.insert(a.chave(), PropostaDoItem { id, estado, erro });
    }
    Ok(m)
}

pub async fn painel(pool: &SqlitePool, cliente_id: i64, competencia: &str, hoje: NaiveDate) -> Result<Painel, ErroAjuste> {
    let c = candidatos(pool, cliente_id, competencia, hoje).await?;
    let props = propostas_por_chave(pool, cliente_id).await?;
    let aplicados: Vec<Aplicado> = sqlx::query_as(
        "SELECT id, especie, descricao, centavos, lancamento_id, aprovado_por, aprovado_em, desfeito_por, desfeito_em
         FROM ajustes_contabeis WHERE cliente_id = ? AND competencia = ? ORDER BY id DESC",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    let mut itens: Vec<ItemPainel> = c.itens.into_iter().map(|cand| ItemPainel { proposta: props.get(&cand.chave).cloned(), candidato: cand, resposta_cliente: None }).collect();
    for it in &mut itens {
        if let Ajuste::LancarMovimento { movimento_id, .. } | Ajuste::Conciliar { movimento_id, .. } = &it.candidato.ajuste {
            it.resposta_cliente = resposta_do_cliente(pool, cliente_id, *movimento_id).await?;
        }
    }
    let categorias = categorias(pool, cliente_id).await?;
    // categoria escolhida na proposta pendente
    let pend = categorias_pendentes(pool, cliente_id).await?;
    for it in &mut itens {
        if let Some(Some(cat)) = pend.get(&it.candidato.chave) {
            if let Some(c) = categorias.iter().find(|c| c.id == *cat) {
                it.candidato.categoria = Some(c.nome.clone());
                let tipo = if it.candidato.especie == "provisionar" { "despesa".to_string() } else { c.tipo.clone() };
                it.candidato.efeito = efeito(&tipo, it.candidato.centavos, Some(&c.grupo));
            }
            if let Ok(a) = it.candidato.ajuste.com_categoria(Some(*cat)) {
                it.candidato.ajuste = a;
            }
        }
    }
    let ativos: Vec<&Aplicado> = aplicados.iter().filter(|a| a.desfeito_em.is_none()).collect();
    let totais = TotaisPainel {
        encontrados: itens.len(),
        prontos: itens.iter().filter(|i| i.candidato.pronto).count(),
        pendentes: itens.iter().filter(|i| i.proposta.as_ref().is_some_and(|p| p.estado == "pendente")).count(),
        efeito_a_decidir: itens.iter().filter(|i| i.proposta.as_ref().is_none_or(|p| p.estado != "recusada")).map(|i| i.candidato.efeito).sum(),
        aplicados: ativos.len(),
        efeito_aplicado: ativos.iter().map(|a| a.centavos).sum(),
    };
    Ok(Painel { competencia: c.competencia, itens, avisos: c.avisos, bloqueio: c.bloqueio, aplicados, categorias, totais })
}

/// Última resposta do cliente sobre um movimento do extrato (sem as que o escritório devolveu).
async fn resposta_do_cliente(pool: &SqlitePool, cliente_id: i64, movimento_id: i64) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT r.texto FROM pedido_respostas r
         WHERE r.cliente_id = ? AND r.tipo = 'movimento' AND r.ref_id = ? AND trim(r.texto) <> ''
           AND r.id > COALESCE((SELECT MAX(d.ate_resposta) FROM pedido_devolucoes d WHERE d.pedido_id = r.pedido_id AND d.tipo = r.tipo AND d.ref_id = r.ref_id), 0)
         ORDER BY r.id DESC LIMIT 1",
    )
    .bind(cliente_id)
    .bind(movimento_id)
    .fetch_optional(pool)
    .await
}

/// Categoria de cada proposta pendente (por chave).
async fn categorias_pendentes(pool: &SqlitePool, cliente_id: i64) -> Result<HashMap<String, Option<i64>>, sqlx::Error> {
    let linhas: Vec<String> = sqlx::query_scalar("SELECT parametros FROM acoes_propostas WHERE cliente_id = ? AND tipo = 'ajuste_contabil' AND estado = 'pendente'")
        .bind(cliente_id)
        .fetch_all(pool)
        .await?;
    Ok(linhas
        .into_iter()
        .filter_map(|p| serde_json::from_str::<Value>(&p).ok())
        .filter_map(|v| serde_json::from_value::<Ajuste>(v["ajuste"].clone()).ok())
        .filter(|a| matches!(a, Ajuste::LancarMovimento { .. } | Ajuste::Provisionar { .. }))
        .map(|a| (a.chave(), a.categoria()))
        .collect())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mediana_de_tres_e_de_dois() {
        assert_eq!(mediana(&[300, 100, 200]), 200);
        assert_eq!(mediana(&[100, 201]), 151);
        assert_eq!(mediana(&[]), 0);
    }

    #[test]
    fn efeito_no_resultado() {
        assert_eq!(efeito("despesa", 4990, Some("despesas_financeiras")), -4990);
        assert_eq!(efeito("receita", 1000, None), 1000);
        assert_eq!(efeito("despesa", 1000, Some("nao_operacional")), 0);
    }

    #[test]
    fn datas_da_provisao_seguem_a_ultima_despesa() {
        assert_eq!(datas_da_provisao("2026-11", Some(("2026-10-31", Some("2026-11-10")))), ("2026-11-30".into(), Some("2026-12-10".into())));
        assert_eq!(datas_da_provisao("2026-11", Some(("2026-10-05", None))), ("2026-11-05".into(), None));
        assert_eq!(datas_da_provisao("2026-11", None), ("2026-11-01".into(), None));
    }

    #[test]
    fn transferencia_entre_contas_nao_vira_ajuste() {
        let movs = vec![
            (1, "2026-11-10".to_string(), "debito".to_string(), 500000, "Itaú".to_string()),
            (2, "2026-11-11".to_string(), "credito".to_string(), 500000, "Nubank".to_string()),
            (3, "2026-11-11".to_string(), "debito".to_string(), 4990, "Itaú".to_string()),
            (4, "2026-11-20".to_string(), "credito".to_string(), 4990, "Itaú".to_string()),
        ];
        let (ids, avisos) = transferencias(&movs);
        assert_eq!(ids, HashSet::from([1, 2]));
        assert_eq!(avisos.len(), 1);
    }

    #[test]
    fn palavras_chave_do_extrato() {
        assert_eq!(palavra_chave("tarifa pacote servicos", "despesa").map(|p| p.1), Some("despesas_financeiras"));
        assert_eq!(palavra_chave("rendimento aplic automatica", "receita").map(|p| p.1), Some("receitas_financeiras"));
        assert!(palavra_chave("pix recebido joao", "receita").is_none());
        assert!(palavra_chave("tarifa", "receita").is_none());
        for d in ["cesta de servicos", "tar cesta b expresso", "encargos limite cheque", "mora de operacao"] {
            assert_eq!(palavra_chave(d, "despesa").map(|p| p.1), Some("despesas_financeiras"), "{d}");
        }
        for d in ["cesta basica funcionarios", "cestas de natal", "cesta natal", "auxilio moradia", "encargos sociais", "biofarma ltda"] {
            assert!(palavra_chave(d, "despesa").is_none(), "{d}");
        }
    }
}

#[cfg(test)]
mod testes_base {
    use super::*;

    async fn base() -> (SqlitePool, tempfile::TempDir, i64) {
        let (pool, d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        (pool, d, c)
    }

    fn hoje() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()
    }

    async fn papel_banco(pool: &SqlitePool, c: i64, comp: &str) -> crate::papeis::Papel {
        let papeis = crate::papeis::listar(pool, c, comp).await.unwrap().unwrap();
        papeis.into_iter().find(|p| p.tipo_suporte == "extrato").expect("banco com extrato")
    }

    #[tokio::test]
    async fn tarifa_e_conta_ajustadas_fecham_o_banco_e_podem_ser_desfeitas() {
        let (pool, _d, c) = base().await;
        let comp = "2026-11";
        let antes = papel_banco(&pool, c, comp).await;
        let r = candidatos(&pool, c, comp, hoje()).await.unwrap();
        let tarifa = r.itens.iter().find(|i| i.especie == "lancar_movimento" && i.descricao.contains("TARIFA")).expect("tarifa no extrato").clone();
        assert!(tarifa.pronto);
        assert_eq!((tarifa.centavos, tarifa.efeito), (4990, -4990));
        let conta = r.itens.iter().find(|i| i.especie == "definir_conta").expect("título sem conta").clone();
        // não identificados ficam para o escritório decidir
        assert!(r.itens.iter().filter(|i| i.especie == "lancar_movimento" && !i.descricao.contains("TARIFA")).all(|i| !i.pronto));

        let id_t = executar(&pool, c, &tarifa.ajuste, "Sofia", None).await.unwrap();
        executar(&pool, c, &conta.ajuste, "Sofia", None).await.unwrap();
        // a mesma aprovação não roda duas vezes
        assert!(matches!(executar(&pool, c, &tarifa.ajuste, "Sofia", None).await, Err(ErroAjuste::Invalido(_))));
        let cat: (String, String) = sqlx::query_as("SELECT nome, grupo_dre FROM categorias WHERE cliente_id = ? AND nome = 'Tarifas bancárias'").bind(c).fetch_one(&pool).await.unwrap();
        assert_eq!(cat.1, "despesas_financeiras");

        let depois = papel_banco(&pool, c, comp).await;
        assert_eq!(depois.nao_explicada, Some(0), "{depois:?}");
        // a tarifa sai do banco e o título de R$ 640 deixa o caixa sem conta e entra no banco
        assert_eq!(depois.saldo_contabil, antes.saldo_contabil - 4990 - conta.centavos);
        assert!(depois.qtd_itens_automaticos <= antes.qtd_itens_automaticos - 2, "{antes:?} {depois:?}");
        let r2 = candidatos(&pool, c, comp, hoje()).await.unwrap();
        assert!(r2.itens.iter().all(|i| i.chave != tarifa.chave && i.chave != conta.chave));
        // no mês anterior a tarifa já usa a conta criada
        let out = candidatos(&pool, c, "2026-10", hoje()).await.unwrap();
        let t_out = out.itens.iter().find(|i| i.descricao.contains("TARIFA")).unwrap();
        assert!(matches!(&t_out.ajuste, Ajuste::LancarMovimento { categoria_id: Some(_), nova_categoria: None, .. }), "{t_out:?}");

        let p = painel(&pool, c, comp, hoje()).await.unwrap();
        assert_eq!((p.totais.aplicados, p.totais.efeito_aplicado), (2, -4990));
        desfazer(&pool, c, id_t, "Marcos").await.unwrap();
        assert!(matches!(desfazer(&pool, c, id_t, "Marcos").await, Err(ErroAjuste::Invalido(_))));
        assert_eq!(papel_banco(&pool, c, comp).await.saldo_contabil, antes.saldo_contabil - conta.centavos);
        assert!(candidatos(&pool, c, comp, hoje()).await.unwrap().itens.iter().any(|i| i.chave == tarifa.chave));

        // o que o cliente respondeu no pedido aparece ao lado do movimento; a resposta devolvida, não
        let outro = r.itens.iter().find(|i| i.especie == "lancar_movimento" && !i.descricao.contains("TARIFA")).expect("movimento não identificado");
        let Ajuste::LancarMovimento { movimento_id, .. } = outro.ajuste else { unreachable!() };
        let item = serde_json::json!([{ "tipo": "movimento", "ref_id": movimento_id, "data": outro.data, "descricao": outro.descricao, "valor": 1.0 }]).to_string();
        let ped: i64 = sqlx::query_scalar("INSERT INTO pedidos_pendencia (cliente_id, status, assunto, corpo, itens) VALUES (?, 'respondido', 'a', 'b', ?) RETURNING id")
            .bind(c)
            .bind(item)
            .fetch_one(&pool)
            .await
            .unwrap();
        let resp = |t: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query("INSERT INTO pedido_respostas (pedido_id, cliente_id, tipo, ref_id, texto, canal) VALUES (?, ?, 'movimento', ?, ?, 'link')")
                    .bind(ped)
                    .bind(c)
                    .bind(movimento_id)
                    .bind(t)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        };
        let da_tela = |p: Painel| p.itens.into_iter().find(|i| i.candidato.chave == outro.chave).and_then(|i| i.resposta_cliente);
        resp("Foi venda no cartão").await;
        assert_eq!(da_tela(painel(&pool, c, comp, hoje()).await.unwrap()).as_deref(), Some("Foi venda no cartão"));
        crate::pedidos::devolver(&pool, c, ped, "movimento", &[movimento_id], "Foi um PIX enviado", "Sofia").await.unwrap();
        assert_eq!(da_tela(painel(&pool, c, comp, hoje()).await.unwrap()), None, "resposta devolvida não vale");
        resp("Conserto da vitrine").await;
        assert_eq!(da_tela(painel(&pool, c, comp, hoje()).await.unwrap()).as_deref(), Some("Conserto da vitrine"));

        // fechamento revisado: nada a ajustar
        sqlx::query("INSERT INTO fechamentos (cliente_id, competencia, gerado_por, metricas, explicacao, status) VALUES (?, ?, 'regras', '{}', '{}', 'revisado')
                     ON CONFLICT (cliente_id, competencia) DO UPDATE SET status = 'revisado'")
            .bind(c)
            .bind(comp)
            .execute(&pool)
            .await
            .unwrap();
        assert!(candidatos(&pool, c, comp, hoje()).await.unwrap().bloqueio.is_some());
        assert!(matches!(validar(&pool, c, &tarifa.ajuste).await, Err(ErroAjuste::Invalido(_))));
    }

    #[tokio::test]
    async fn despesa_recorrente_que_falta_vira_provisao_e_sai_quando_a_real_chega() {
        let (pool, _d, c) = base().await;
        let comp = "2026-11";
        // uma contraparte com despesa em todos os meses de ago a nov
        let cp: i64 = sqlx::query_scalar(
            "SELECT contraparte_id FROM lancamentos WHERE cliente_id = ? AND tipo = 'despesa' AND status <> 'cancelado' AND contraparte_id IS NOT NULL
               AND data_competencia >= '2026-08-01' AND data_competencia < '2026-12-01'
             GROUP BY contraparte_id HAVING COUNT(DISTINCT substr(data_competencia, 1, 7)) = 4 ORDER BY SUM(valor) DESC LIMIT 1",
        )
        .bind(c)
        .fetch_one(&pool)
        .await
        .unwrap();
        let mensais: Vec<i64> = sqlx::query_scalar(
            "SELECT SUM(CAST(ROUND(valor * 100) AS INTEGER)) FROM lancamentos WHERE cliente_id = ? AND contraparte_id = ? AND tipo = 'despesa' AND status <> 'cancelado'
               AND data_competencia >= '2026-08-01' AND data_competencia < '2026-11-01' GROUP BY substr(data_competencia, 1, 7)",
        )
        .bind(c)
        .bind(cp)
        .fetch_all(&pool)
        .await
        .unwrap();
        // a despesa de novembro "não veio"
        let nov: Vec<(i64, String)> = sqlx::query_as("SELECT id, status FROM lancamentos WHERE cliente_id = ? AND contraparte_id = ? AND tipo = 'despesa' AND substr(data_competencia, 1, 7) = ?")
            .bind(c)
            .bind(cp)
            .bind(comp)
            .fetch_all(&pool)
            .await
            .unwrap();
        for (id, _) in &nov {
            sqlx::query("UPDATE lancamentos SET status = 'cancelado' WHERE id = ?").bind(id).execute(&pool).await.unwrap();
        }
        // mês em andamento: não provisiona
        let cedo = candidatos(&pool, c, comp, NaiveDate::from_ymd_opt(2026, 11, 20).unwrap()).await.unwrap();
        assert!(cedo.itens.iter().all(|i| i.especie != "provisionar"));
        let r = candidatos(&pool, c, comp, hoje()).await.unwrap();
        let prov = r.itens.iter().find(|i| i.especie == "provisionar" && matches!(i.ajuste, Ajuste::Provisionar { contraparte_id, .. } if contraparte_id == cp)).expect("provisão").clone();
        assert_eq!(prov.centavos, mediana(&mensais));
        assert_eq!(prov.efeito, -prov.centavos);
        assert_eq!(prov.calculo.len(), 4);
        executar(&pool, c, &prov.ajuste, "Sofia", None).await.unwrap();
        let (status, venc): (String, Option<String>) =
            sqlx::query_as("SELECT status, data_vencimento FROM lancamentos WHERE cliente_id = ? AND id_externo = ?").bind(c).bind(format!("prov:{cp}:{comp}")).fetch_one(&pool).await.unwrap();
        assert_eq!(status, "aberto");
        let _ = venc;
        // provisionada: não propõe de novo
        assert!(candidatos(&pool, c, comp, hoje()).await.unwrap().itens.iter().all(|i| i.chave != prov.chave));
        // a despesa real chega: propõe estornar a provisão
        for (id, st) in &nov {
            sqlx::query("UPDATE lancamentos SET status = ? WHERE id = ?").bind(st).bind(id).execute(&pool).await.unwrap();
        }
        let r = candidatos(&pool, c, comp, hoje()).await.unwrap();
        let est = r.itens.iter().find(|i| i.especie == "estornar_provisao").expect("estorno").clone();
        assert_eq!(est.efeito, prov.centavos);
        executar(&pool, c, &est.ajuste, "Sofia", None).await.unwrap();
        let st: String = sqlx::query_scalar("SELECT status FROM lancamentos WHERE cliente_id = ? AND id_externo = ?").bind(c).bind(format!("prov:{cp}:{comp}")).fetch_one(&pool).await.unwrap();
        assert_eq!(st, "cancelado");
        assert!(candidatos(&pool, c, comp, hoje()).await.unwrap().itens.iter().all(|i| i.especie != "estornar_provisao"));
    }
}
