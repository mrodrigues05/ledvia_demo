//! Pipeline de ingestão: extrair → gravar bruto (versionado por hash) →
//! normalizar → gravar padronizado (uma transação, cadastros primeiro) →
//! classificar categorias na DRE → conciliar banco → finalizar.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;
use sqlx::{Row, Sqlite, SqlitePool, Transaction};

use crate::classificar::classificar;
use crate::cofre::Cofre;
use crate::fontes::{self, Entrada};
use crate::modelo::{Contexto, Padronizado, RegistroBruto};
use crate::util::hash_json;

const MAX_AVISOS: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum ErroPipeline {
    #[error("{0}")]
    NaoEncontrado(String),
    #[error("{0}")]
    Invalido(String),
    #[error("erro de banco de dados: {0}")]
    Banco(#[from] sqlx::Error),
    #[error(transparent)]
    Cofre(#[from] crate::cofre::ErroCofre),
}

// ---------- cadastro de clientes e fontes ----------

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Cliente {
    pub id: i64,
    pub nome: String,
    pub cnpj: Option<String>,
    pub regime_tributario: Option<String>,
    pub segmento: Option<String>,
    /// AAAA-MM-DD. Opcional: o RBT12 do 1º ano de atividade usa a média desde ela.
    pub data_abertura: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Fonte {
    pub id: i64,
    pub tipo: String,
    pub nome: String,
    pub status: String,
    pub ultima_ingestao: Option<String>,
    /// manual | horaria | diaria (só fontes de API)
    pub agendamento: String,
    pub proxima_execucao: Option<String>,
    pub ultimo_erro: Option<String>,
}

pub async fn listar_clientes(pool: &SqlitePool) -> Result<Vec<Cliente>, sqlx::Error> {
    sqlx::query_as("SELECT id, nome, cnpj, regime_tributario, segmento, data_abertura FROM clientes ORDER BY nome")
        .fetch_all(pool)
        .await
}

pub async fn obter_cliente(pool: impl sqlx::SqliteExecutor<'_>, id: i64) -> Result<Option<Cliente>, sqlx::Error> {
    sqlx::query_as("SELECT id, nome, cnpj, regime_tributario, segmento, data_abertura FROM clientes WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

// a criação e a edição (`cadastro`) conferem os campos com a mesma regra

pub(crate) fn validar_nome(nome: &str) -> Result<String, ErroPipeline> {
    match nome.trim() {
        "" => Err(ErroPipeline::Invalido("o nome do cliente é obrigatório".into())),
        n => Ok(n.to_string()),
    }
}

/// Sem pontuação e em maiúsculas (o CNPJ pode ter letras). Vazio = sem CNPJ. O dígito verificador
/// que não bate é aviso na tela, não recusa.
pub(crate) fn validar_cnpj(cnpj: Option<&str>) -> Result<Option<String>, ErroPipeline> {
    let Some(digitado) = cnpj.filter(|c| !c.trim().is_empty()) else { return Ok(None) };
    match crate::util::doc_fiscal(digitado) {
        c if c.is_empty() => Err(ErroPipeline::Invalido("o CNPJ informado não tem número nenhum".into())),
        c => Ok(Some(c)),
    }
}

pub(crate) fn validar_regime(regime: Option<&str>) -> Result<Option<String>, ErroPipeline> {
    match regime.map(str::trim).filter(|r| !r.is_empty()) {
        None => Ok(None),
        Some(r @ ("simples_nacional" | "lucro_presumido" | "lucro_real" | "mei")) => Ok(Some(r.to_string())),
        Some(_) => Err(ErroPipeline::Invalido("regime inválido; use simples_nacional, lucro_presumido, lucro_real ou mei".into())),
    }
}

pub async fn criar_cliente(
    pool: &SqlitePool,
    nome: &str,
    cnpj: Option<&str>,
    regime: Option<&str>,
    segmento: Option<&str>,
) -> Result<Cliente, ErroPipeline> {
    let (nome, cnpj, regime) = (validar_nome(nome)?, validar_cnpj(cnpj)?, validar_regime(regime)?);
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO clientes (nome, cnpj, regime_tributario, segmento) VALUES (?, ?, ?, ?) RETURNING id",
    )
    .bind(&nome)
    .bind(&cnpj)
    .bind(&regime)
    .bind(segmento)
    .fetch_one(pool)
    .await?;
    Ok(obter_cliente(pool, id).await?.expect("acabou de ser criado"))
}

pub async fn listar_fontes(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Fonte>, sqlx::Error> {
    sqlx::query_as("SELECT id, tipo, nome, status, ultima_ingestao, agendamento, proxima_execucao, ultimo_erro FROM fontes WHERE cliente_id = ? AND tipo <> 'ajuste' ORDER BY id")
        .bind(cliente_id)
        .fetch_all(pool)
        .await
}

pub async fn obter_fonte(pool: &SqlitePool, id: i64) -> Result<Option<Fonte>, sqlx::Error> {
    sqlx::query_as("SELECT id, tipo, nome, status, ultima_ingestao, agendamento, proxima_execucao, ultimo_erro FROM fontes WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// Cria uma fonte; a configuração (credenciais) é cifrada antes de gravar.
pub async fn criar_fonte(
    pool: &SqlitePool,
    cofre: &Cofre,
    cliente_id: i64,
    tipo: &str,
    nome: &str,
    config: Option<&Value>,
) -> Result<Fonte, ErroPipeline> {
    let plugin = fontes::plugin(tipo).ok_or_else(|| ErroPipeline::Invalido(format!("tipo de fonte desconhecido: {tipo}")))?;
    if obter_cliente(pool, cliente_id).await?.is_none() {
        return Err(ErroPipeline::NaoEncontrado(format!("cliente {cliente_id} não encontrado")));
    }
    let config = config.cloned().unwrap_or(Value::Object(Default::default()));
    for campo in &plugin.campos_config {
        let preenchido = config.get(campo.nome).and_then(|v| v.as_str()).is_some_and(|s| !s.trim().is_empty());
        if !preenchido {
            return Err(ErroPipeline::Invalido(format!("o campo '{}' é obrigatório para {}", campo.rotulo, plugin.nome)));
        }
    }
    let nome = if nome.trim().is_empty() { plugin.nome } else { nome.trim() };
    let cifrada = cofre.cifrar(&config);
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO fontes (cliente_id, tipo, nome, config_cifrada) VALUES (?, ?, ?, ?) RETURNING id",
    )
    .bind(cliente_id)
    .bind(tipo)
    .bind(nome)
    .bind(cifrada)
    .fetch_one(pool)
    .await?;
    Ok(obter_fonte(pool, id).await?.expect("acabou de ser criada"))
}

/// Fonte de arquivo de um tipo para o cliente (cria se não existir).
pub async fn fonte_de_arquivo(
    pool: &SqlitePool,
    cofre: &Cofre,
    cliente_id: i64,
    tipo: &str,
    nome: &str,
) -> Result<Fonte, ErroPipeline> {
    let existente: Option<i64> =
        sqlx::query_scalar("SELECT id FROM fontes WHERE cliente_id = ? AND tipo = ? AND nome = ? ORDER BY id LIMIT 1")
            .bind(cliente_id)
            .bind(tipo)
            .bind(nome)
            .fetch_optional(pool)
            .await?;
    match existente {
        Some(id) => Ok(obter_fonte(pool, id).await?.expect("existe")),
        None => criar_fonte(pool, cofre, cliente_id, tipo, nome, None).await,
    }
}

/// Fonte de planilha lida pela ESTRUTURA (impressão dos cabeçalhos): o mesmo
/// relatório com outro nome de arquivo cai na mesma fonte (cria se não existir).
pub async fn fonte_por_estrutura(
    pool: &SqlitePool,
    cofre: &Cofre,
    cliente_id: i64,
    tipo: &str,
    nome: &str,
    chave: &str,
) -> Result<Fonte, ErroPipeline> {
    let existente: Option<i64> =
        sqlx::query_scalar("SELECT id FROM fontes WHERE cliente_id = ? AND tipo = ? AND chave_estrutura = ? ORDER BY id LIMIT 1")
            .bind(cliente_id)
            .bind(tipo)
            .bind(chave)
            .fetch_optional(pool)
            .await?;
    if let Some(id) = existente {
        return Ok(obter_fonte(pool, id).await?.expect("existe"));
    }
    let f = criar_fonte(pool, cofre, cliente_id, tipo, nome, None).await?;
    sqlx::query("UPDATE fontes SET chave_estrutura = ? WHERE id = ?").bind(chave).bind(f.id).execute(pool).await?;
    Ok(f)
}

// ---------- ingestões ----------

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct Ingestao {
    pub id: i64,
    pub fonte_id: i64,
    pub fonte_nome: String,
    pub fonte_tipo: String,
    pub status: String,
    pub descricao: Option<String>,
    pub brutos_novos: i64,
    pub brutos_iguais: i64,
    pub padronizados: BTreeMap<String, i64>,
    pub avisos: Vec<String>,
    pub erro: Option<String>,
    pub iniciada_em: String,
}

const SQL_INGESTAO: &str = "SELECT i.id, i.fonte_id, f.nome AS fonte_nome, f.tipo AS fonte_tipo, i.status, i.descricao,
       i.brutos_novos, i.brutos_iguais, i.padronizados, i.avisos, i.erro, i.iniciada_em
FROM ingestoes i JOIN fontes f ON f.id = i.fonte_id";

fn ingestao_da_linha(r: &sqlx::sqlite::SqliteRow) -> Ingestao {
    let padronizados: Option<String> = r.get("padronizados");
    let avisos: Option<String> = r.get("avisos");
    Ingestao {
        id: r.get("id"),
        fonte_id: r.get("fonte_id"),
        fonte_nome: r.get("fonte_nome"),
        fonte_tipo: r.get("fonte_tipo"),
        status: r.get("status"),
        descricao: r.get("descricao"),
        brutos_novos: r.get("brutos_novos"),
        brutos_iguais: r.get("brutos_iguais"),
        padronizados: padronizados.and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_default(),
        avisos: avisos.and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default(),
        erro: r.get("erro"),
        iniciada_em: r.get("iniciada_em"),
    }
}

pub async fn obter_ingestao(pool: &SqlitePool, id: i64) -> Result<Ingestao, sqlx::Error> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!("{SQL_INGESTAO} WHERE i.id = ?"))).bind(id).fetch_one(pool).await?;
    Ok(ingestao_da_linha(&r))
}

pub async fn listar_ingestoes(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Ingestao>, sqlx::Error> {
    let linhas = sqlx::query(sqlx::AssertSqlSafe(format!("{SQL_INGESTAO} WHERE i.cliente_id = ? ORDER BY i.id DESC LIMIT 200")))
        .bind(cliente_id)
        .fetch_all(pool)
        .await?;
    Ok(linhas.iter().map(ingestao_da_linha).collect())
}

struct DadosFonte {
    cliente_id: i64,
    tipo: String,
    config_cifrada: Option<String>,
    cliente_cnpj: Option<String>,
}

/// Tipo de fonte cuja leitura depende do CNPJ do cliente (quem vende e quem compra na nota).
pub(crate) const FONTE_LIDA_PELO_CNPJ: &str = "nfe_xml";

async fn carregar_fonte(pool: impl sqlx::SqliteExecutor<'_>, fonte_id: i64) -> Result<DadosFonte, ErroPipeline> {
    let r = sqlx::query(
        "SELECT f.cliente_id, f.tipo, f.config_cifrada, c.cnpj FROM fontes f JOIN clientes c ON c.id = f.cliente_id WHERE f.id = ?",
    )
    .bind(fonte_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| ErroPipeline::NaoEncontrado(format!("fonte {fonte_id} não encontrada")))?;
    Ok(DadosFonte {
        cliente_id: r.get(0),
        tipo: r.get(1),
        config_cifrada: r.get(2),
        cliente_cnpj: r.get(3),
    })
}

async fn iniciar_ingestao(pool: &SqlitePool, fonte_id: i64, cliente_id: i64, descricao: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ingestoes (fonte_id, cliente_id, status, descricao) VALUES (?, ?, 'executando', ?) RETURNING id",
    )
    .bind(fonte_id)
    .bind(cliente_id)
    .bind(descricao)
    .fetch_one(pool)
    .await
}

async fn registrar_erro(pool: &SqlitePool, ingestao_id: i64, fonte_id: i64, erro: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE ingestoes SET status = 'erro', erro = ?, finalizada_em = datetime('now') WHERE id = ?")
        .bind(erro)
        .bind(ingestao_id)
        .execute(pool)
        .await?;
    sqlx::query("UPDATE fontes SET status = 'erro', ultimo_erro = ?, falhas_seguidas = falhas_seguidas + 1 WHERE id = ?")
        .bind(erro)
        .bind(fonte_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Ingestão completa de uma fonte. Erro do extrator (rede, credencial,
/// arquivo inválido) não vira `Err`: a ingestão é registrada com status
/// "erro" e devolvida, para a interface mostrar o motivo.
pub async fn ingerir(pool: &SqlitePool, cofre: &Cofre, fonte_id: i64, entrada: Entrada) -> Result<Ingestao, ErroPipeline> {
    let fonte = carregar_fonte(pool, fonte_id).await?;
    let ingestao_id = iniciar_ingestao(pool, fonte_id, fonte.cliente_id, &entrada.descricao()).await?;
    // o CNPJ só depois de a leitura constar: `cadastro::editar` não o troca com leitura em andamento
    let fonte = carregar_fonte(pool, fonte_id).await?;

    let config = match &fonte.config_cifrada {
        Some(c) => match cofre.decifrar(c) {
            Ok(v) => v,
            Err(e) => {
                registrar_erro(pool, ingestao_id, fonte_id, &e.to_string()).await?;
                return Ok(obter_ingestao(pool, ingestao_id).await?);
            }
        },
        None => Value::Object(Default::default()),
    };
    let extracao = match fontes::criar_extrator(&fonte.tipo, config) {
        Ok(mut extrator) => extrator.extrair(&entrada).await,
        Err(e) => Err(e),
    };
    let extracao = match extracao {
        Ok(e) => e,
        Err(e) => {
            tracing::warn!(fonte_id, erro = %e, "falha na extração");
            registrar_erro(pool, ingestao_id, fonte_id, &e.to_string()).await?;
            return Ok(obter_ingestao(pool, ingestao_id).await?);
        }
    };
    if let Some(nova) = &extracao.config_atualizada {
        sqlx::query("UPDATE fontes SET config_cifrada = ? WHERE id = ?")
            .bind(cofre.cifrar(nova))
            .bind(fonte_id)
            .execute(pool)
            .await?;
    }

    // camada 1: bruto, versionado por hash
    let mut tx = pool.begin().await?;
    let (mut novos, mut iguais) = (0i64, 0i64);
    let mut com_bruto: Vec<(i64, RegistroBruto)> = Vec::with_capacity(extracao.registros.len());
    for reg in extracao.registros {
        let hash = hash_json(&reg.payload);
        let res = sqlx::query(
            "INSERT OR IGNORE INTO registros_brutos (ingestao_id, fonte_id, cliente_id, entidade, id_externo, payload, hash)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(ingestao_id)
        .bind(fonte_id)
        .bind(fonte.cliente_id)
        .bind(&reg.entidade)
        .bind(&reg.id_externo)
        .bind(reg.payload.to_string())
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
        let bruto_id = if res.rows_affected() == 1 {
            novos += 1;
            res.last_insert_rowid()
        } else {
            iguais += 1;
            sqlx::query_scalar(
                "SELECT id FROM registros_brutos WHERE fonte_id = ? AND entidade = ? AND id_externo = ? AND hash = ?",
            )
            .bind(fonte_id)
            .bind(&reg.entidade)
            .bind(&reg.id_externo)
            .bind(&hash)
            .fetch_one(&mut *tx)
            .await?
        };
        com_bruto.push((bruto_id, reg));
    }
    tx.commit().await?;
    sqlx::query("UPDATE ingestoes SET brutos_novos = ?, brutos_iguais = ? WHERE id = ?")
        .bind(novos)
        .bind(iguais)
        .bind(ingestao_id)
        .execute(pool)
        .await?;

    let mut avisos = extracao.avisos;
    let lote = normalizar_lote(&fonte, &com_bruto, &mut avisos);
    // contrato do conector (fontes de API): campo que vinha cheio e agora vem vazio → nada é
    // aplicado, nem exclusões; o envio fica na camada bruta para reprocessar
    if eh_api(&fonte) {
        let quebras = crate::contrato::quebras(&lote.perfil(), &crate::contrato::referencia(pool, fonte_id).await?);
        if !quebras.is_empty() {
            let mut registro = serde_json::to_value(lote.perfil()).unwrap_or_default();
            registro["quebras"] = serde_json::to_value(&quebras).unwrap_or_default();
            sqlx::query("UPDATE ingestoes SET perfil = ? WHERE id = ?").bind(registro.to_string()).bind(ingestao_id).execute(pool).await?;
            tracing::warn!(fonte_id, ?quebras, "contrato do conector quebrado: envio não aplicado");
            registrar_erro(pool, ingestao_id, fonte_id, &crate::contrato::mensagem(&quebras)).await?;
            return Ok(obter_ingestao(pool, ingestao_id).await?);
        }
    }
    // exclusões na origem: o que estava numa janela que a fonte devolveu inteira e não veio
    if !extracao.janelas_completas.is_empty() {
        let presentes: HashSet<(String, String)> = com_bruto.iter().map(|(_, r)| (r.entidade.clone(), r.id_externo.clone())).collect();
        let r = crate::exclusoes::detectar(pool, ingestao_id, fonte_id, fonte.cliente_id, &extracao.janelas_completas, &presentes).await?;
        avisos.extend(r.avisos());
    }
    let mut removidos = 0i64;
    if let Some(comps) = &extracao.substituir_competencias {
        removidos = remover_ausentes(pool, fonte_id, comps, &com_bruto).await?;
        if removidos > 0 {
            avisos.push(format!("{} que não estão mais no arquivo {} dos meses enviados (o histórico fica na camada bruta)", crate::util::qtd(removidos, "lançamento", "lançamentos"), if removidos == 1 { "foi removido" } else { "foram removidos" }));
        }
    }
    let r = processar(pool, ingestao_id, fonte_id, &fonte, lote, avisos, removidos).await?;
    // chave das descrições novas agora, na importação, e não na primeira tela que pedir
    if let Err(e) = crate::higiene::preencher_chaves(pool, fonte.cliente_id).await {
        tracing::warn!(fonte_id, erro = %e, "chaves de descrição não preenchidas; serão na próxima leitura");
    }
    Ok(r)
}

/// Envio que substitui meses: remove os lançamentos da fonte nesses meses
/// que não vieram no envio (linha apagada ou alterada na planilha).
async fn remover_ausentes(pool: &SqlitePool, fonte_id: i64, comps: &[String], registros: &[(i64, RegistroBruto)]) -> Result<i64, sqlx::Error> {
    let presentes: HashSet<&str> = registros.iter().map(|(_, r)| r.id_externo.as_str()).collect();
    let alvo: HashSet<&str> = comps.iter().map(String::as_str).collect();
    let existentes: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, id_externo, substr(data_competencia, 1, 7) FROM lancamentos WHERE fonte_id = ?").bind(fonte_id).fetch_all(pool).await?;
    let mut tx = pool.begin().await?;
    let mut n = 0;
    for (id, ext, comp) in existentes {
        if alvo.contains(comp.as_str()) && !presentes.contains(ext.as_str()) {
            sqlx::query("DELETE FROM lancamentos WHERE id = ?").bind(id).execute(&mut *tx).await?;
            n += 1;
        }
    }
    tx.commit().await?;
    Ok(n)
}

/// Reprocessa uma fonte a partir da última versão de cada registro bruto,
/// sem chamar a fonte (útil quando o normalizador ou o classificador mudam).
pub async fn reprocessar(pool: &SqlitePool, fonte_id: i64) -> Result<Ingestao, ErroPipeline> {
    let fonte = carregar_fonte(pool, fonte_id).await?;
    let ingestao_id = iniciar_ingestao(pool, fonte_id, fonte.cliente_id, "Reprocessamento da camada bruta").await?;
    let fonte = carregar_fonte(pool, fonte_id).await?;
    let regs = ultimos_brutos(pool, fonte_id).await?;
    let n = regs.len() as i64;
    sqlx::query("UPDATE ingestoes SET brutos_iguais = ? WHERE id = ?").bind(n).bind(ingestao_id).execute(pool).await?;
    let mut avisos = vec![];
    let lote = normalizar_lote(&fonte, &regs, &mut avisos);
    processar(pool, ingestao_id, fonte_id, &fonte, lote, avisos, 0).await
}

/// Relê as notas do cliente com o CNPJ que está no cadastro agora, dentro da transação de quem o
/// trocou: a camada padronizada nunca fica com metade das notas no CNPJ antigo.
pub(crate) async fn reler_pelo_cnpj(tx: &mut Transaction<'_, Sqlite>, cliente_id: i64) -> Result<(), sqlx::Error> {
    let fontes: Vec<i64> = sqlx::query_scalar("SELECT id FROM fontes WHERE cliente_id = ? AND tipo = ? ORDER BY id")
        .bind(cliente_id)
        .bind(FONTE_LIDA_PELO_CNPJ)
        .fetch_all(&mut **tx)
        .await?;
    let cliente_cnpj: Option<String> = sqlx::query_scalar("SELECT cnpj FROM clientes WHERE id = ?").bind(cliente_id).fetch_one(&mut **tx).await?;
    for fonte_id in fontes {
        let fonte = DadosFonte { cliente_id, tipo: FONTE_LIDA_PELO_CNPJ.into(), config_cifrada: None, cliente_cnpj: cliente_cnpj.clone() };
        let regs = ultimos_brutos(&mut **tx, fonte_id).await?;
        let mut itens = normalizar_lote(&fonte, &regs, &mut vec![]).itens;
        itens.sort_by_key(|(_, p)| p.ordem());
        gravar_padronizados(tx, fonte_id, cliente_id, &itens, &mut vec![]).await?;
    }
    Ok(())
}

/// A última versão de cada registro bruto da fonte.
async fn ultimos_brutos(pool: impl sqlx::SqliteExecutor<'_>, fonte_id: i64) -> Result<Vec<(i64, RegistroBruto)>, sqlx::Error> {
    let linhas = sqlx::query(
        "SELECT r.id, r.entidade, r.id_externo, r.payload FROM registros_brutos r
         WHERE r.fonte_id = ? AND r.id = (SELECT MAX(r2.id) FROM registros_brutos r2
               WHERE r2.fonte_id = r.fonte_id AND r2.entidade = r.entidade AND r2.id_externo = r.id_externo)
         ORDER BY r.id",
    )
    .bind(fonte_id)
    .fetch_all(pool)
    .await?;
    let mut regs = Vec::with_capacity(linhas.len());
    for l in linhas {
        let payload: String = l.get(3);
        regs.push((
            l.get::<i64, _>(0),
            RegistroBruto {
                entidade: l.get(1),
                id_externo: l.get(2),
                payload: serde_json::from_str(&payload).unwrap_or(Value::Null),
            },
        ));
    }
    Ok(regs)
}

/// Registros de um envio já normalizados.
struct Lote {
    registros: usize,
    falhas: usize,
    itens: Vec<(i64, Padronizado)>,
}

impl Lote {
    fn perfil(&self) -> crate::contrato::Perfil {
        crate::contrato::perfil(self.registros, self.falhas, &self.itens)
    }
}

fn eh_api(fonte: &DadosFonte) -> bool {
    fontes::plugin(&fonte.tipo).is_some_and(|p| p.modo == "api")
}

/// Lançamento de conta corrente do ERP: complemento da leitura. Uma mudança no formato dele vira
/// aviso, mas não entra no contrato do conector (que seguraria também os títulos).
fn do_extrato(r: &RegistroBruto) -> bool {
    r.entidade == fontes::omie::LANCAMENTO_CC
}

/// Normaliza cada registro bruto; o que não normaliza vira aviso.
fn normalizar_lote(fonte: &DadosFonte, registros: &[(i64, RegistroBruto)], avisos: &mut Vec<String>) -> Lote {
    let ctx = Contexto { cliente_cnpj: fonte.cliente_cnpj.clone() };
    let mut itens: Vec<(i64, Padronizado)> = Vec::new();
    let mut falhas = 0usize;
    for (bruto_id, reg) in registros {
        match fontes::normalizar(&fonte.tipo, reg, &ctx) {
            Ok(ps) => itens.extend(ps.into_iter().map(|p| (*bruto_id, p))),
            Err(e) => {
                falhas += usize::from(!do_extrato(reg));
                if avisos.len() < MAX_AVISOS {
                    avisos.push(e);
                }
            }
        }
    }
    if falhas > 0 && avisos.len() >= MAX_AVISOS {
        avisos.push(format!("{falhas} registros não puderam ser normalizados no total"));
    }
    Lote { registros: registros.iter().filter(|(_, r)| !do_extrato(r)).count(), falhas, itens }
}

/// Grava a camada padronizada, concilia e finaliza a ingestão.
async fn processar(
    pool: &SqlitePool,
    ingestao_id: i64,
    fonte_id: i64,
    fonte: &DadosFonte,
    lote: Lote,
    mut avisos: Vec<String>,
    removidos: i64,
) -> Result<Ingestao, ErroPipeline> {
    // perfil do envio aplicado: vira referência do contrato do conector
    let perfil = eh_api(fonte).then(|| lote.perfil());
    let mut itens = lote.itens;
    // cadastros primeiro (ordenação estável mantém a ordem original dentro do tipo)
    itens.sort_by_key(|(_, p)| p.ordem());

    let mut tx = pool.begin().await?;
    let resultado = gravar_padronizados(&mut tx, fonte_id, fonte.cliente_id, &itens, &mut avisos).await;
    let contagem = match resultado {
        Ok(c) => {
            tx.commit().await?;
            c
        }
        Err(e) => {
            tx.rollback().await.ok();
            registrar_erro(pool, ingestao_id, fonte_id, &format!("falha ao gravar dados padronizados: {e}")).await?;
            return Ok(obter_ingestao(pool, ingestao_id).await?);
        }
    };
    if itens.iter().any(|(_, p)| matches!(p, Padronizado::NotaFiscal(_))) {
        let mut brutos: Vec<i64> = itens.iter().filter(|(_, p)| matches!(p, Padronizado::NotaFiscal(_))).map(|(b, _)| *b).collect();
        brutos.dedup();
        avisos.extend(crate::notas::avisos_do_envio(pool, fonte_id, &brutos).await?);
    }
    let conciliados = conciliar(pool, fonte.cliente_id).await?;
    // conferência de qualidade: falha aqui não derruba a leitura (fica no log)
    if let Err(e) = crate::conferencia::rodar(pool, fonte.cliente_id).await {
        tracing::warn!(cliente_id = fonte.cliente_id, erro = %e, "conferência de qualidade falhou");
    }

    let mut padronizados = contagem;
    if conciliados > 0 {
        padronizados.insert("conciliacoes".into(), conciliados);
    }
    if removidos > 0 {
        padronizados.insert("removidos".into(), removidos);
    }
    sqlx::query(
        "UPDATE ingestoes SET status = 'sucesso', finalizada_em = datetime('now'), padronizados = ?, avisos = ?, perfil = ? WHERE id = ?",
    )
    .bind(serde_json::to_string(&padronizados).unwrap_or_default())
    .bind(serde_json::to_string(&avisos).unwrap_or_default())
    .bind(perfil.map(|p| serde_json::to_string(&p).unwrap_or_default()))
    .bind(ingestao_id)
    .execute(pool)
    .await?;
    sqlx::query("UPDATE fontes SET status = 'ativa', ultima_ingestao = datetime('now'), ultimo_erro = NULL, falhas_seguidas = 0 WHERE id = ?")
        .bind(fonte_id)
        .execute(pool)
        .await?;
    Ok(obter_ingestao(pool, ingestao_id).await?)
}

/// Começo do aviso de referência que não existe (o agendador usa para trazer os cadastros).
pub const AVISO_REFERENCIA: &str = "referência não encontrada";

/// Resolve uma referência por id_externo: primeiro no lote atual, depois no banco.
async fn resolver(
    tx: &mut Transaction<'_, Sqlite>,
    mapa: &HashMap<(&'static str, String), i64>,
    tabela: &'static str,
    fonte_id: i64,
    id_externo: Option<&String>,
    avisos: &mut Vec<String>,
    avisados: &mut HashSet<(&'static str, String)>,
) -> Result<Option<i64>, sqlx::Error> {
    let Some(id) = id_externo else { return Ok(None) };
    if let Some(v) = mapa.get(&(tabela, id.clone())) {
        return Ok(Some(*v));
    }
    // `tabela` vem de uma lista fixa interna, nunca de entrada externa.
    let achado: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT id FROM {tabela} WHERE fonte_id = ? AND id_externo = ?")))
        .bind(fonte_id)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    if achado.is_none() && avisados.insert((tabela, id.clone())) && avisos.len() < MAX_AVISOS {
        avisos.push(format!("{AVISO_REFERENCIA} em {tabela}: '{id}' (o registro foi gravado sem o vínculo)"));
    }
    Ok(achado)
}

fn id_externo_de(item: &Padronizado) -> &String {
    match item {
        Padronizado::Categoria(c) => &c.id_externo,
        Padronizado::ContaBancaria(c) => &c.id_externo,
        Padronizado::Contraparte(c) => &c.id_externo,
        Padronizado::Lancamento(l) => &l.id_externo,
        Padronizado::Movimento(m) => &m.id_externo,
        Padronizado::NotaFiscal(n) => &n.id_externo,
        Padronizado::NotaCancelada(n) => &n.nota,
    }
}

async fn gravar_padronizados(
    tx: &mut Transaction<'_, Sqlite>,
    fonte_id: i64,
    cliente_id: i64,
    itens: &[(i64, Padronizado)],
    avisos: &mut Vec<String>,
) -> Result<BTreeMap<String, i64>, sqlx::Error> {
    let mut mapa: HashMap<(&'static str, String), i64> = HashMap::new();
    let mut tocados: HashSet<(&'static str, i64)> = HashSet::new();
    let mut avisados = HashSet::new();
    for (bruto_id, item) in itens {
        let tabela = item.tabela();
        let chave = (tabela, id_externo_de(item).clone());
        // cadastros repetidos no mesmo lote (ex.: a mesma categoria em várias linhas)
        if item.ordem() <= 2
            && let Some(id) = mapa.get(&chave) {
                tocados.insert((tabela, *id));
                continue;
            }
        let id: i64 = match item {
            Padronizado::Categoria(c) => {
                sqlx::query_scalar(
                    "INSERT INTO categorias (cliente_id, nome, tipo, grupo_dre, fonte_id, id_externo, bruto_id)
                     VALUES (?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT (fonte_id, id_externo) DO UPDATE SET
                        nome = excluded.nome, tipo = excluded.tipo, bruto_id = excluded.bruto_id,
                        grupo_dre = CASE WHEN categorias.grupo_dre_manual = 1 THEN categorias.grupo_dre ELSE excluded.grupo_dre END
                     RETURNING id",
                )
                .bind(cliente_id)
                .bind(&c.nome)
                .bind(&c.tipo)
                .bind(c.grupo_sugerido.as_deref().filter(|g| crate::classificar::grupo_valido(g)).unwrap_or_else(|| classificar(&c.nome, &c.tipo)))
                .bind(fonte_id)
                .bind(&c.id_externo)
                .bind(bruto_id)
                .fetch_one(&mut **tx)
                .await?
            }
            Padronizado::ContaBancaria(c) => {
                sqlx::query_scalar(
                    "INSERT INTO contas_bancarias (cliente_id, nome, banco, agencia, numero, saldo_inicial, data_saldo_inicial, fonte_id, id_externo, bruto_id)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT (fonte_id, id_externo) DO UPDATE SET
                        nome = excluded.nome, banco = excluded.banco, agencia = excluded.agencia, numero = excluded.numero,
                        -- fonte sem saldo inicial (OFX, ERPs que não informam) não zera o que já estava gravado
                        saldo_inicial = CASE WHEN excluded.data_saldo_inicial IS NULL THEN contas_bancarias.saldo_inicial ELSE excluded.saldo_inicial END,
                        data_saldo_inicial = COALESCE(excluded.data_saldo_inicial, contas_bancarias.data_saldo_inicial),
                        bruto_id = excluded.bruto_id
                     RETURNING id",
                )
                .bind(cliente_id)
                .bind(&c.nome)
                .bind(&c.banco)
                .bind(&c.agencia)
                .bind(&c.numero)
                .bind(c.saldo_inicial)
                .bind(&c.data_saldo_inicial)
                .bind(fonte_id)
                .bind(&c.id_externo)
                .bind(bruto_id)
                .fetch_one(&mut **tx)
                .await?
            }
            Padronizado::Contraparte(c) => {
                sqlx::query_scalar(
                    "INSERT INTO contrapartes (cliente_id, nome, documento, fonte_id, id_externo, bruto_id)
                     VALUES (?, ?, ?, ?, ?, ?)
                     ON CONFLICT (fonte_id, id_externo) DO UPDATE SET
                        nome = excluded.nome, documento = COALESCE(excluded.documento, contrapartes.documento), bruto_id = excluded.bruto_id
                     RETURNING id",
                )
                .bind(cliente_id)
                .bind(&c.nome)
                .bind(&c.documento)
                .bind(fonte_id)
                .bind(&c.id_externo)
                .bind(bruto_id)
                .fetch_one(&mut **tx)
                .await?
            }
            Padronizado::Lancamento(l) => {
                let categoria = resolver(tx, &mapa, "categorias", fonte_id, l.categoria.as_ref(), avisos, &mut avisados).await?;
                let conta = resolver(tx, &mapa, "contas_bancarias", fonte_id, l.conta_bancaria.as_ref(), avisos, &mut avisados).await?;
                let contraparte = resolver(tx, &mapa, "contrapartes", fonte_id, l.contraparte.as_ref(), avisos, &mut avisados).await?;
                sqlx::query_scalar(
                    "INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, valor_pago, data_competencia, data_vencimento,
                        data_pagamento, status, categoria_id, conta_bancaria_id, contraparte_id, documento, fonte_id, id_externo, bruto_id)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT (fonte_id, id_externo) DO UPDATE SET
                        tipo = excluded.tipo, descricao = excluded.descricao, valor = excluded.valor, valor_pago = excluded.valor_pago,
                        data_competencia = excluded.data_competencia, data_vencimento = excluded.data_vencimento,
                        data_pagamento = excluded.data_pagamento,
                        status = CASE WHEN EXISTS (SELECT 1 FROM duplicidades d WHERE d.lancamento_id = lancamentos.id AND d.decisao = 'ignorar')
                                      THEN 'cancelado'
                                      -- excluído na origem: reprocessar a camada bruta não o traz de volta
                                      WHEN EXISTS (SELECT 1 FROM exclusoes_origem x WHERE x.lancamento_id = lancamentos.id
                                                   AND x.aplicada = 1 AND x.voltou_em IS NULL AND x.desfeita_em IS NULL)
                                      THEN 'cancelado' ELSE excluded.status END,
                        categoria_id = CASE WHEN lancamentos.categoria_manual = 1 THEN lancamentos.categoria_id ELSE excluded.categoria_id END,
                        conta_bancaria_id = CASE WHEN lancamentos.conta_manual = 1 THEN lancamentos.conta_bancaria_id ELSE excluded.conta_bancaria_id END,
                        contraparte_id = excluded.contraparte_id,
                        documento = excluded.documento, bruto_id = excluded.bruto_id
                     RETURNING id",
                )
                .bind(cliente_id)
                .bind(&l.tipo)
                .bind(&l.descricao)
                // grava sempre em centavos exatos (o agregado soma CAST(ROUND(valor*100)))
                .bind(crate::util::arred2(l.valor))
                .bind(l.valor_pago.map(crate::util::arred2))
                .bind(&l.data_competencia)
                .bind(&l.data_vencimento)
                .bind(&l.data_pagamento)
                .bind(&l.status)
                .bind(categoria)
                .bind(conta)
                .bind(contraparte)
                .bind(&l.documento)
                .bind(fonte_id)
                .bind(&l.id_externo)
                .bind(bruto_id)
                .fetch_one(&mut **tx)
                .await?
            }
            Padronizado::Movimento(m) => {
                let conta = resolver(tx, &mapa, "contas_bancarias", fonte_id, m.conta_bancaria.as_ref(), avisos, &mut avisados).await?;
                // a conciliação (lancamento_id) é preservada no update
                sqlx::query_scalar(
                    "INSERT INTO movimentos_bancarios (cliente_id, conta_bancaria_id, data, tipo, valor, descricao, origem, fonte_id, id_externo, bruto_id)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT (fonte_id, id_externo) DO UPDATE SET
                        conta_bancaria_id = excluded.conta_bancaria_id, data = excluded.data, tipo = excluded.tipo,
                        valor = excluded.valor, descricao = excluded.descricao, origem = excluded.origem, bruto_id = excluded.bruto_id
                     RETURNING id",
                )
                .bind(cliente_id)
                .bind(conta)
                .bind(&m.data)
                .bind(&m.tipo)
                .bind(crate::util::arred2(m.valor))
                .bind(&m.descricao)
                .bind(&m.origem)
                .bind(fonte_id)
                .bind(&m.id_externo)
                .bind(bruto_id)
                .fetch_one(&mut **tx)
                .await?
            }
            Padronizado::NotaFiscal(n) => {
                let contraparte = resolver(tx, &mapa, "contrapartes", fonte_id, n.contraparte.as_ref(), avisos, &mut avisados).await?;
                let id: i64 = sqlx::query_scalar(
                    "INSERT INTO notas_fiscais (cliente_id, chave, numero, serie, modelo, tipo, data_emissao, valor_total, valor_impostos,
                        situacao, contraparte_id, venda_centavos, compra_centavos, fonte_id, id_externo, bruto_id)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT (fonte_id, id_externo) DO UPDATE SET
                        chave = excluded.chave, numero = excluded.numero, serie = excluded.serie, modelo = excluded.modelo,
                        tipo = excluded.tipo, data_emissao = excluded.data_emissao, valor_total = excluded.valor_total,
                        valor_impostos = excluded.valor_impostos, situacao = excluded.situacao,
                        contraparte_id = excluded.contraparte_id, bruto_id = excluded.bruto_id,
                        venda_centavos = excluded.venda_centavos, compra_centavos = excluded.compra_centavos
                     RETURNING id",
                )
                .bind(cliente_id)
                .bind(&n.chave)
                .bind(&n.numero)
                .bind(&n.serie)
                .bind(&n.modelo)
                .bind(&n.tipo)
                .bind(&n.data_emissao)
                .bind(n.valor_total)
                .bind(n.valor_impostos)
                .bind(&n.situacao)
                .bind(contraparte)
                .bind(n.venda_centavos)
                .bind(n.compra_centavos)
                .bind(fonte_id)
                .bind(&n.id_externo)
                .bind(bruto_id)
                .fetch_one(&mut **tx)
                .await?;
                sqlx::query("DELETE FROM notas_itens WHERE nota_id = ?").bind(id).execute(&mut **tx).await?;
                for i in &n.itens {
                    sqlx::query("INSERT INTO notas_itens (nota_id, cliente_id, cfop, ncm, icms, pis, servico, iss_retido, centavos) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
                        .bind(id)
                        .bind(cliente_id)
                        .bind(&i.cfop)
                        .bind(&i.ncm)
                        .bind(&i.icms)
                        .bind(&i.pis)
                        .bind(&i.servico)
                        .bind(i.iss_retido)
                        .bind(i.centavos)
                        .execute(&mut **tx)
                        .await?;
                }
                id
            }
            Padronizado::NotaCancelada(c) => {
                // o mesmo aviso em dois arquivos (evento e nota substituta) fica uma vez
                sqlx::query_scalar(
                    "INSERT INTO notas_canceladas (cliente_id, fonte_id, nota, motivo) VALUES (?, ?, ?, ?)
                     ON CONFLICT (cliente_id, nota) DO UPDATE SET motivo = excluded.motivo RETURNING id",
                )
                .bind(cliente_id)
                .bind(fonte_id)
                .bind(&c.nota)
                .bind(&c.motivo)
                .fetch_one(&mut **tx)
                .await?
            }
        };
        mapa.insert(chave, id);
        tocados.insert((tabela, id));
    }
    // o cancelamento vale em qualquer ordem: a nota pode ter vindo antes, agora ou de outra fonte
    if itens.iter().any(|(_, p)| p.ordem() >= 5) {
        sqlx::query(
            "UPDATE notas_fiscais SET situacao = (SELECT c.motivo FROM notas_canceladas c
                 WHERE c.cliente_id = ?1 AND c.nota IN (notas_fiscais.id_externo, notas_fiscais.chave) LIMIT 1)
             WHERE cliente_id = ?1 AND COALESCE(situacao, 'autorizada') = 'autorizada'
               AND EXISTS (SELECT 1 FROM notas_canceladas c WHERE c.cliente_id = ?1 AND c.nota IN (notas_fiscais.id_externo, notas_fiscais.chave))",
        )
        .bind(cliente_id)
        .execute(&mut **tx)
        .await?;
    }
    let mut contagem = BTreeMap::new();
    for (tabela, _) in tocados {
        *contagem.entry(tabela.to_string()).or_insert(0) += 1;
    }
    // o resumo da sincronização não chama de "movimento bancário" o que foi lançado no ERP
    if itens.iter().any(|(_, p)| matches!(p, Padronizado::Movimento(m) if m.origem == "erp"))
        && let Some(n) = contagem.remove("movimentos_bancarios")
    {
        contagem.insert("movimentos_erp".into(), n);
    }
    Ok(contagem)
}

/// Conciliação bancária automática do cliente: liga cada movimento ainda não
/// conciliado a um lançamento quitado de mesmo sentido (crédito↔receita,
/// débito↔despesa), mesmo valor (±0,01) e pagamento a até 3 dias do
/// movimento. Cada lançamento é usado uma única vez. Só entra movimento do banco: o que foi
/// lançado no ERP bateria sempre com o título do próprio ERP. Retorna quantos ligou.
pub async fn conciliar(pool: &SqlitePool, cliente_id: i64) -> Result<i64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let movimentos: Vec<(i64, String, f64, String)> = sqlx::query_as(
        "SELECT id, tipo, valor, data FROM movimentos_bancarios
         WHERE cliente_id = ? AND origem = 'banco' AND lancamento_id IS NULL ORDER BY data, id",
    )
    .bind(cliente_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut ligados = 0;
    for (mov_id, tipo, valor, data) in movimentos {
        let tipo_lanc = if tipo == "credito" { "receita" } else { "despesa" };
        let lanc: Option<i64> = sqlx::query_scalar(
            "SELECT l.id FROM lancamentos l
             WHERE l.cliente_id = ? AND l.status = 'quitado' AND l.tipo = ? AND l.data_pagamento IS NOT NULL
               AND ABS(COALESCE(l.valor_pago, l.valor) - ?) <= 0.011
               AND ABS(julianday(l.data_pagamento) - julianday(?)) <= 3
               AND NOT EXISTS (SELECT 1 FROM movimentos_bancarios m2 WHERE m2.lancamento_id = l.id)
               AND NOT EXISTS (SELECT 1 FROM conciliacoes_rejeitadas r WHERE r.movimento_id = ? AND r.lancamento_id = l.id)
             ORDER BY ABS(julianday(l.data_pagamento) - julianday(?)), l.id
             LIMIT 1",
        )
        .bind(cliente_id)
        .bind(tipo_lanc)
        .bind(valor)
        .bind(&data)
        .bind(mov_id)
        .bind(&data)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(l) = lanc {
            sqlx::query("UPDATE movimentos_bancarios SET lancamento_id = ? WHERE id = ?")
                .bind(l)
                .bind(mov_id)
                .execute(&mut *tx)
                .await?;
            ligados += 1;
        }
    }
    tx.commit().await?;
    Ok(ligados)
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    pub(crate) async fn banco() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
        (crate::conectar(&url).await.unwrap(), dir)
    }

    fn arquivo(nome: &str, conteudo: &str) -> Entrada {
        Entrada::Arquivo { nome: nome.into(), bytes: conteudo.as_bytes().to_vec() }
    }

    async fn contar(pool: &SqlitePool, tabela: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {tabela}"))).fetch_one(pool).await.unwrap()
    }

    #[tokio::test]
    async fn ingestao_idempotente() {
        let (pool, _d) = banco().await;
        let cofre = Cofre::com_chave(&[1; 32]);
        let cli = criar_cliente(&pool, "Teste Ltda", Some("12.345.678/0001-90"), None, None).await.unwrap();
        let fonte = fonte_de_arquivo(&pool, &cofre, cli.id, "planilha", "Planilha").await.unwrap();
        let csv = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/exemplos/lancamentos_modelo.csv")).unwrap();

        let i1 = ingerir(&pool, &cofre, fonte.id, arquivo("l.csv", &csv)).await.unwrap();
        assert_eq!(i1.status, "sucesso", "{:?}", i1.erro);
        assert_eq!(i1.brutos_novos, 7);
        assert_eq!(i1.brutos_iguais, 0);
        assert_eq!(i1.padronizados["lancamentos"], 7);
        let lanc = contar(&pool, "lancamentos").await;
        let cats = contar(&pool, "categorias").await;

        let i2 = ingerir(&pool, &cofre, fonte.id, arquivo("l.csv", &csv)).await.unwrap();
        assert_eq!(i2.brutos_novos, 0);
        assert_eq!(i2.brutos_iguais, 7);
        assert_eq!(contar(&pool, "lancamentos").await, lanc);
        assert_eq!(contar(&pool, "categorias").await, cats);
        assert_eq!(contar(&pool, "registros_brutos").await, 7);

        let grupo: String = sqlx::query_scalar("SELECT grupo_dre FROM categorias WHERE nome = 'Aluguel'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(grupo, "despesas_operacionais");

        let r = reprocessar(&pool, fonte.id).await.unwrap();
        assert_eq!(r.status, "sucesso", "{:?}", r.erro);
        assert_eq!(contar(&pool, "lancamentos").await, lanc);
        assert_eq!(listar_ingestoes(&pool, cli.id).await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn classificacao_manual_nao_e_sobrescrita() {
        let (pool, _d) = banco().await;
        let cofre = Cofre::com_chave(&[1; 32]);
        let cli = criar_cliente(&pool, "Teste", None, None, None).await.unwrap();
        let fonte = fonte_de_arquivo(&pool, &cofre, cli.id, "planilha", "P").await.unwrap();
        let csv = "Data;Descrição;Valor;Categoria\n01/11/2026;Aluguel;-100,00;Aluguel\n";
        ingerir(&pool, &cofre, fonte.id, arquivo("a.csv", csv)).await.unwrap();
        sqlx::query("UPDATE categorias SET grupo_dre = 'custos', grupo_dre_manual = 1").execute(&pool).await.unwrap();
        let csv2 = "Data;Descrição;Valor;Categoria\n02/11/2026;Aluguel dez;-100,00;Aluguel\n";
        ingerir(&pool, &cofre, fonte.id, arquivo("b.csv", csv2)).await.unwrap();
        let grupo: String = sqlx::query_scalar("SELECT grupo_dre FROM categorias").fetch_one(&pool).await.unwrap();
        assert_eq!(grupo, "custos");
        reprocessar(&pool, fonte.id).await.unwrap();
        let grupo: String = sqlx::query_scalar("SELECT grupo_dre FROM categorias").fetch_one(&pool).await.unwrap();
        assert_eq!(grupo, "custos");
    }

    #[tokio::test]
    async fn conciliacao_planilha_com_ofx() {
        let (pool, _d) = banco().await;
        let cofre = Cofre::com_chave(&[1; 32]);
        let cli = criar_cliente(&pool, "Padaria", Some("12345678000190"), None, None).await.unwrap();
        let planilha = fonte_de_arquivo(&pool, &cofre, cli.id, "planilha", "P").await.unwrap();
        let ofx = fonte_de_arquivo(&pool, &cofre, cli.id, "ofx", "Extrato").await.unwrap();
        let csv = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/exemplos/lancamentos_modelo.csv")).unwrap();
        ingerir(&pool, &cofre, planilha.id, arquivo("l.csv", &csv)).await.unwrap();
        let extrato = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/exemplos/extrato_exemplo.ofx")).unwrap();
        let i = ingerir(&pool, &cofre, ofx.id, arquivo("e.ofx", &extrato)).await.unwrap();
        assert_eq!(i.status, "sucesso", "{:?}", i.erro);
        assert_eq!(i.padronizados["movimentos_bancarios"], 4);
        // venda 4.850, aluguel 3.200 e folha 8.400 conciliam; a tarifa não
        assert_eq!(i.padronizados.get("conciliacoes"), Some(&3));
        let sem: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM movimentos_bancarios WHERE lancamento_id IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(sem, 1);
        let i2 = ingerir(&pool, &cofre, ofx.id, arquivo("e.ofx", &extrato)).await.unwrap();
        assert_eq!(i2.brutos_iguais, 5);
        assert_eq!(contar(&pool, "movimentos_bancarios").await, 4);
        let ligados: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM movimentos_bancarios WHERE lancamento_id IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(ligados, 3);
    }

    #[tokio::test]
    async fn nfe_e_erro_de_arquivo() {
        let (pool, _d) = banco().await;
        let cofre = Cofre::com_chave(&[1; 32]);
        let cli = criar_cliente(&pool, "Padaria", Some("12345678000190"), None, None).await.unwrap();
        let f = fonte_de_arquivo(&pool, &cofre, cli.id, "nfe_xml", "NF-e").await.unwrap();
        let xml = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/exemplos/nfe_exemplo.xml")).unwrap();
        let i = ingerir(&pool, &cofre, f.id, arquivo("n.xml", &xml)).await.unwrap();
        assert_eq!(i.padronizados["notas_fiscais"], 1);
        let tipo: String = sqlx::query_scalar("SELECT tipo FROM notas_fiscais").fetch_one(&pool).await.unwrap();
        assert_eq!(tipo, "saida");

        let ruim = ingerir(&pool, &cofre, f.id, arquivo("x.xml", "isto não é xml")).await.unwrap();
        assert_eq!(ruim.status, "erro");
        assert!(ruim.erro.is_some());
        assert_eq!(obter_fonte(&pool, f.id).await.unwrap().unwrap().status, "erro");
    }

    #[tokio::test]
    async fn fonte_api_exige_campos_e_cifra_config() {
        let (pool, _d) = banco().await;
        let cofre = Cofre::com_chave(&[1; 32]);
        let cli = criar_cliente(&pool, "X", None, None, None).await.unwrap();
        assert!(criar_fonte(&pool, &cofre, cli.id, "omie", "Omie", Some(&serde_json::json!({"app_key": "k"}))).await.is_err());
        let f = criar_fonte(&pool, &cofre, cli.id, "omie", "Omie", Some(&serde_json::json!({"app_key": "k", "app_secret": "segredo"})))
            .await
            .unwrap();
        let cifrada: String =
            sqlx::query_scalar("SELECT config_cifrada FROM fontes WHERE id = ?").bind(f.id).fetch_one(&pool).await.unwrap();
        assert!(!cifrada.contains("segredo"));
        assert_eq!(cofre.decifrar(&cifrada).unwrap()["app_secret"], "segredo");
    }
}
