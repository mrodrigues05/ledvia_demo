//! Desfazer a importação de um arquivo de planilha num cliente (por exemplo, a planilha de outro
//! cliente gravada por engano).
//!
//! Sai só o que veio daquele arquivo: os lançamentos cuja versão atual na camada bruta é desse
//! arquivo e que nenhum outro arquivo também traz. Junto saem o que dependia deles: os agregados
//! mensais (pelos gatilhos), as conciliações com o extrato (o movimento volta a "sem conciliar"),
//! as duplicidades decididas (o outro lado volta ao que era), as categorias do plano que só eles
//! usavam e a classificação que a IA aprendeu só desse arquivo.
//!
//! Não mexe em silêncio no que o contador já decidiu: lançamento editado à mão só sai com
//! confirmação explícita, e mês aprovado continua com o número aprovado até ser reaberto.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

#[derive(Debug, Clone, Serialize)]
pub struct Editado {
    pub id: i64,
    pub data: String,
    pub descricao: String,
    pub valor: f64,
    pub tipo: String,
    /// O que foi feito à mão.
    pub motivo: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MesAfetado {
    pub competencia: String,
    pub lancamentos: i64,
    pub entradas: f64,
    pub saidas: f64,
    /// O mês tem fechamento aprovado: o número aprovado só muda reabrindo.
    pub aprovado: bool,
}

/// O que sai se a importação for desfeita. Nada é apagado para montar isto.
#[derive(Debug, Clone, Serialize)]
pub struct PreviaDesfazer {
    pub arquivo_id: i64,
    pub arquivo: String,
    /// Lançamentos que saem (os editados à mão estão em `editados` e só saem se confirmados).
    pub lancamentos: i64,
    /// Soma do que sai e conta na DRE (cancelados e editados à mão não entram).
    pub entradas: f64,
    pub saidas: f64,
    /// Efeito no resultado: entradas − saídas que deixam de contar.
    pub resultado: f64,
    /// Também estão em outro arquivo enviado: ficam.
    pub ficam: i64,
    pub meses: Vec<MesAfetado>,
    pub aprovados: Vec<String>,
    pub editados: Vec<Editado>,
    pub conciliacoes: i64,
    pub duplicidades: i64,
    /// Categorias do plano de contas que só estes lançamentos usavam.
    pub categorias: Vec<String>,
    /// Lançamentos de envios anteriores que este envio tirou da base (desfazer não os traz de volta).
    pub removidos_pelo_envio: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Confirmacao {
    /// Quantos lançamentos a prévia mostrou: se mudou, é preciso ver de novo.
    pub lancamentos: i64,
    /// Apagar também os lançamentos editados à mão.
    #[serde(default)]
    pub apagar_editados: bool,
    /// Ciente de que há mês aprovado entre os afetados.
    #[serde(default)]
    pub ciente_aprovados: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Desfeito {
    pub previa: PreviaDesfazer,
    pub apagados: i64,
    /// Editados à mão que ficaram (sem a confirmação).
    pub editados_mantidos: i64,
    pub categorias_apagadas: i64,
    pub classes_esquecidas: i64,
    /// Fontes que só esse arquivo alimentava e saíram da lista.
    pub fontes_apagadas: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum ErroDesfazer {
    #[error("{0}")]
    Conflito(String),
    #[error("arquivo não encontrado neste cliente")]
    NaoEncontrado,
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// (id, fonte, id_externo, data, tipo, descrição, valor, status, categoria_manual, conta_manual, categoria)
type Linha = (i64, i64, String, String, String, Option<String>, f64, String, i64, i64, Option<i64>);

struct Levantamento {
    previa: PreviaDesfazer,
    /// Saem sem perguntar.
    sai: Vec<i64>,
    /// Ficam, com a versão bruta de outro arquivo: (lançamento, bruto).
    fica: Vec<(i64, i64)>,
    categorias: Vec<i64>,
    fontes: HashSet<i64>,
    escritorio_id: i64,
}

fn centavos(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

async fn levantar(pool: &SqlitePool, cliente_id: i64, arquivo_id: i64) -> Result<Levantamento, ErroDesfazer> {
    let arquivo: Option<(String, i64)> = sqlx::query_as(
        "SELECT a.nome, a.escritorio_id FROM arquivos_enviados a JOIN arquivo_clientes ac ON ac.arquivo_id = a.id
         JOIN clientes c ON c.id = ac.cliente_id AND c.escritorio_id = a.escritorio_id
         WHERE a.id = ? AND ac.cliente_id = ?",
    )
    .bind(arquivo_id)
    .bind(cliente_id)
    .fetch_optional(pool)
    .await?;
    let (arquivo, escritorio_id) = arquivo.ok_or(ErroDesfazer::NaoEncontrado)?;
    let linhas: Vec<Linha> = sqlx::query_as(
        "SELECT l.id, l.fonte_id, l.id_externo, l.data_competencia, l.tipo, l.descricao, l.valor, l.status, l.categoria_manual, l.conta_manual, l.categoria_id
         FROM lancamentos l JOIN registros_brutos r ON r.id = l.bruto_id
         WHERE l.cliente_id = ? AND r.cliente_id = ? AND json_extract(r.payload, '$.arquivo_id') = ?
         ORDER BY l.data_competencia, l.id",
    )
    .bind(cliente_id)
    .bind(cliente_id)
    .bind(arquivo_id)
    .fetch_all(pool)
    .await?;
    let aprovados_do_cliente: HashSet<String> =
        sqlx::query_scalar("SELECT competencia FROM fechamentos WHERE cliente_id = ? AND status = 'revisado'").bind(cliente_id).fetch_all(pool).await?.into_iter().collect();

    let (mut sai, mut fica, mut editados) = (Vec::new(), Vec::new(), Vec::new());
    let mut meses: BTreeMap<String, (i64, i64, i64)> = BTreeMap::new();
    let (mut entradas, mut saidas) = (0i64, 0i64);
    let mut cats: HashSet<i64> = HashSet::new();
    let mut meses_editados: std::collections::BTreeSet<String> = Default::default();
    let mut fontes = HashSet::new();
    for (id, fonte, ext, data, tipo, descricao, valor, status, cat_manual, conta_manual, categoria) in linhas {
        // o mesmo lançamento também veio de outro arquivo: fica, com a versão desse outro
        let outro: Option<i64> = sqlx::query_scalar(
            "SELECT MAX(id) FROM registros_brutos WHERE fonte_id = ? AND id_externo = ? AND COALESCE(json_extract(payload, '$.arquivo_id'), -1) <> ?",
        )
        .bind(fonte)
        .bind(&ext)
        .bind(arquivo_id)
        .fetch_one(pool)
        .await?;
        fontes.insert(fonte);
        if let Some(b) = outro {
            fica.push((id, b));
            continue;
        }
        let ajuste: Option<String> = sqlx::query_scalar("SELECT descricao FROM ajustes_contabeis WHERE lancamento_id = ? AND desfeito_em IS NULL ORDER BY id DESC LIMIT 1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
        let mut motivos = Vec::new();
        if cat_manual == 1 {
            motivos.push("categoria trocada à mão".to_string());
        }
        if conta_manual == 1 {
            motivos.push("conta bancária escolhida à mão".to_string());
        }
        if let Some(a) = ajuste {
            motivos.push(format!("ajuste aprovado: {a}"));
        }
        if let Some(c) = categoria {
            cats.insert(c);
        }
        let descricao = descricao.unwrap_or_else(|| "sem descrição".into());
        let comp: String = data.chars().take(7).collect();
        if !motivos.is_empty() {
            meses_editados.insert(comp);
            editados.push(Editado { id, data, descricao, valor, tipo, motivo: motivos.join("; ") });
            continue;
        }
        sai.push(id);
        if status != "cancelado" {
            let m = meses.entry(comp).or_default();
            m.0 += 1;
            if tipo == "receita" {
                m.1 += centavos(valor);
                entradas += centavos(valor);
            } else {
                m.2 += centavos(valor);
                saidas += centavos(valor);
            }
        }
    }
    let todos: Vec<i64> = sai.iter().copied().chain(editados.iter().map(|e| e.id)).collect();
    let lista = serde_json::to_string(&todos).unwrap_or_else(|_| "[]".into());
    let conciliacoes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM movimentos_bancarios WHERE lancamento_id IN (SELECT value FROM json_each(?))").bind(&lista).fetch_one(pool).await?;
    let duplicidades: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM duplicidades WHERE lancamento_id IN (SELECT value FROM json_each(?1)) OR outro_id IN (SELECT value FROM json_each(?1))")
        .bind(&lista)
        .fetch_one(pool)
        .await?;
    // categorias que só estes lançamentos usavam (a decisão do contador no plano de contas fica)
    let cats_json = serde_json::to_string(&cats.into_iter().collect::<Vec<_>>()).unwrap_or_else(|_| "[]".into());
    let categorias: Vec<(i64, String)> = sqlx::query_as(
        "SELECT c.id, c.nome FROM categorias c WHERE c.id IN (SELECT value FROM json_each(?1)) AND c.grupo_dre_manual = 0
           AND NOT EXISTS (SELECT 1 FROM lancamentos l WHERE l.categoria_id = c.id AND l.id NOT IN (SELECT value FROM json_each(?2)))
         ORDER BY c.nome",
    )
    .bind(&cats_json)
    .bind(&lista)
    .fetch_all(pool)
    .await?;
    let removidos_pelo_envio: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(COALESCE(json_extract(i.padronizados, '$.removidos'), 0)), 0) FROM ingestoes i
         WHERE i.id IN (SELECT DISTINCT r.ingestao_id FROM registros_brutos r WHERE r.cliente_id = ? AND json_extract(r.payload, '$.arquivo_id') = ?)",
    )
    .bind(cliente_id)
    .bind(arquivo_id)
    .fetch_one(pool)
    .await?;
    let meses: Vec<MesAfetado> = meses
        .into_iter()
        .map(|(c, (n, e, s))| MesAfetado { aprovado: aprovados_do_cliente.contains(&c), competencia: c, lancamentos: n, entradas: e as f64 / 100.0, saidas: s as f64 / 100.0 })
        .collect();
    let aprovados: Vec<String> = meses
        .iter()
        .map(|m| m.competencia.clone())
        .chain(meses_editados)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter(|c| aprovados_do_cliente.contains(c))
        .collect();
    Ok(Levantamento {
        previa: PreviaDesfazer {
            arquivo_id,
            arquivo,
            lancamentos: sai.len() as i64,
            entradas: entradas as f64 / 100.0,
            saidas: saidas as f64 / 100.0,
            resultado: (entradas - saidas) as f64 / 100.0,
            ficam: fica.len() as i64,
            meses,
            aprovados,
            editados,
            conciliacoes,
            duplicidades,
            categorias: categorias.iter().map(|c| c.1.clone()).collect(),
            removidos_pelo_envio,
        },
        sai,
        fica,
        categorias: categorias.into_iter().map(|c| c.0).collect(),
        fontes,
        escritorio_id,
    })
}

/// O que sai se desfizer. Nada muda na base.
pub async fn previa(pool: &SqlitePool, cliente_id: i64, arquivo_id: i64) -> Result<PreviaDesfazer, ErroDesfazer> {
    Ok(levantar(pool, cliente_id, arquivo_id).await?.previa)
}

/// Desfaz a importação, numa transação só. Recusa se a prévia mudou, se há mês aprovado sem `ciente_aprovados`
/// ou se não há nada para tirar.
pub async fn desfazer(pool: &SqlitePool, cliente_id: i64, arquivo_id: i64, c: &Confirmacao) -> Result<Desfeito, ErroDesfazer> {
    let lev = levantar(pool, cliente_id, arquivo_id).await?;
    let p = &lev.previa;
    if p.lancamentos + p.editados.len() as i64 != c.lancamentos {
        return Err(ErroDesfazer::Conflito(format!(
            "o que sai mudou desde a prévia (agora são {} lançamentos); veja de novo antes de desfazer",
            p.lancamentos + p.editados.len() as i64
        )));
    }
    if !p.aprovados.is_empty() && !c.ciente_aprovados {
        return Err(ErroDesfazer::Conflito(format!(
            "{} já {} aprovado: confirme que viu que o número aprovado só muda reabrindo o mês",
            p.aprovados.join(", "),
            if p.aprovados.len() == 1 { "está" } else { "estão" }
        )));
    }
    let mut apagar = lev.sai.clone();
    let mantidos = if c.apagar_editados {
        apagar.extend(p.editados.iter().map(|e| e.id));
        0
    } else {
        p.editados.len() as i64
    };
    let lista = serde_json::to_string(&apagar).unwrap_or_else(|_| "[]".into());
    let mut tx = pool.begin().await?;
    for (l, b) in &lev.fica {
        sqlx::query("UPDATE lancamentos SET bruto_id = ? WHERE id = ?").bind(b).bind(l).execute(&mut *tx).await?;
    }
    // duplicidade decidida contra um lançamento que sai: o outro lado volta a contar
    sqlx::query(
        "UPDATE lancamentos SET status = COALESCE((SELECT d.status_anterior FROM duplicidades d WHERE d.lancamento_id = lancamentos.id
                AND d.decisao = 'ignorar' AND d.outro_id IN (SELECT value FROM json_each(?1)) LIMIT 1), 'quitado')
         WHERE status = 'cancelado' AND id NOT IN (SELECT value FROM json_each(?1))
           AND id IN (SELECT d.lancamento_id FROM duplicidades d WHERE d.decisao = 'ignorar' AND d.outro_id IN (SELECT value FROM json_each(?1)))",
    )
    .bind(&lista)
    .execute(&mut *tx)
    .await?;
    // agregados mensais saem pelos gatilhos; conciliação e duplicidades, pelas chaves estrangeiras
    let apagados = sqlx::query("DELETE FROM lancamentos WHERE cliente_id = ? AND id IN (SELECT value FROM json_each(?))")
        .bind(cliente_id)
        .bind(&lista)
        .execute(&mut *tx)
        .await?
        .rows_affected() as i64;
    let mut categorias_apagadas = 0;
    for cat in &lev.categorias {
        categorias_apagadas += sqlx::query("DELETE FROM categorias WHERE id = ? AND NOT EXISTS (SELECT 1 FROM lancamentos WHERE categoria_id = ?)")
            .bind(cat)
            .bind(cat)
            .execute(&mut *tx)
            .await?
            .rows_affected() as i64;
    }
    // contrapartes que ninguém mais usa, da mesma fonte
    sqlx::query(
        "DELETE FROM contrapartes WHERE cliente_id = ?1 AND bruto_id IN (SELECT id FROM registros_brutos WHERE cliente_id = ?1 AND json_extract(payload, '$.arquivo_id') = ?2)
           AND NOT EXISTS (SELECT 1 FROM lancamentos l WHERE l.contraparte_id = contrapartes.id)
           AND NOT EXISTS (SELECT 1 FROM notas_fiscais n WHERE n.contraparte_id = contrapartes.id)",
    )
    .bind(cliente_id)
    .bind(arquivo_id)
    .execute(&mut *tx)
    .await?;
    // a camada bruta desse arquivo sai (reprocessar não traz de volta); a de quem ficou, fica
    sqlx::query(
        "DELETE FROM registros_brutos WHERE cliente_id = ? AND json_extract(payload, '$.arquivo_id') = ?
           AND id NOT IN (SELECT bruto_id FROM lancamentos WHERE bruto_id IS NOT NULL AND cliente_id = ?)",
    )
    .bind(cliente_id)
    .bind(arquivo_id)
    .bind(cliente_id)
    .execute(&mut *tx)
    .await?;
    // a fonte que só esse arquivo alimentava sai da lista de fontes do cliente (o registro fica na auditoria)
    let mut fontes_apagadas = 0;
    for f in &lev.fontes {
        fontes_apagadas += sqlx::query(
            "DELETE FROM fontes WHERE id = ?1 AND tipo = 'planilha_lida'
               AND NOT EXISTS (SELECT 1 FROM registros_brutos WHERE fonte_id = ?1) AND NOT EXISTS (SELECT 1 FROM lancamentos WHERE fonte_id = ?1)",
        )
        .bind(f)
        .execute(&mut *tx)
        .await?
        .rows_affected() as i64;
    }
    let mut classes_esquecidas = 0;
    if mantidos == 0 {
        sqlx::query("DELETE FROM arquivo_clientes WHERE arquivo_id = ? AND cliente_id = ?").bind(arquivo_id).bind(cliente_id).execute(&mut *tx).await?;
        // classificação que a IA aprendeu só deste arquivo, se ele não alimenta mais nenhum cliente
        let ainda_usado: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM arquivo_clientes WHERE arquivo_id = ?)").bind(arquivo_id).fetch_one(&mut *tx).await?;
        if !ainda_usado {
            classes_esquecidas = sqlx::query(
                "DELETE FROM classes_memorizadas WHERE escritorio_id = ?1 AND origem = 'ia'
                   AND chave IN (SELECT json_extract(c.value, '$.chave') FROM importacoes i, json_each(i.previa, '$.contas') c
                                 WHERE i.escritorio_id = ?1 AND i.arquivo_id = ?2 AND i.estado = 'concluida' AND json_extract(c.value, '$.origem') = 'ia')
                   AND chave NOT IN (SELECT json_extract(c.value, '$.chave') FROM importacoes i, json_each(i.previa, '$.contas') c
                                     WHERE i.escritorio_id = ?1 AND i.arquivo_id <> ?2 AND i.estado = 'concluida')",
            )
            .bind(lev.escritorio_id)
            .bind(arquivo_id)
            .execute(&mut *tx)
            .await?
            .rows_affected() as i64;
        }
    }
    tx.commit().await?;
    if let Err(e) = crate::conferencia::rodar(pool, cliente_id).await {
        tracing::warn!(cliente_id, erro = %e, "conferência depois de desfazer a importação");
    }
    Ok(Desfeito { previa: lev.previa, apagados, editados_mantidos: mantidos, categorias_apagadas, classes_esquecidas, fontes_apagadas })
}
