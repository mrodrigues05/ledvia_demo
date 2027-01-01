//! Memória do PGDAS-D do mês e rascunho da DEFIS do ano (demanda L6): lê a base e entrega a conta
//! ao motor (`motor::pgdas`). Aqui só tem consulta; o Excel e o PDF ficam em `relatorio::pgdas`.

use std::collections::{BTreeMap, BTreeSet};

use motor::pgdas::{Defis, InsumosDefis, Insumos, MesDefis, Memoria, defis as montar_defis, memoria as montar_memoria};
use motor::segregacao::{Insumos as InsumosSeparacao, separar};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::segregacao::itens_por_mes;
use crate::simples::{Base, ErroSimples, e_folha};
use crate::util::normalizar_texto;

/// Quem é a empresa e se o período está aprovado: vai no topo da tela e dos arquivos.
#[derive(Debug, Clone, Serialize)]
pub struct Cabecalho {
    pub cliente: String,
    pub cnpj: Option<String>,
    pub escritorio: String,
    /// Quem aprovou e quando; `None` = prévia.
    pub aprovado: Option<(String, String)>,
    pub previa: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocumentoMemoria {
    #[serde(flatten)]
    pub cabecalho: Cabecalho,
    #[serde(flatten)]
    pub memoria: Memoria,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocumentoDefis {
    #[serde(flatten)]
    pub cabecalho: Cabecalho,
    #[serde(flatten)]
    pub defis: Defis,
}

/// nome, cnpj, regime, escritório, tem folha
type LinhaCliente = (String, Option<String>, Option<String>, Option<i64>, i64);

/// Nome, CNPJ, escritório e regime. Só Simples Nacional (ou regime não informado) tem PGDAS-D.
async fn cliente(pool: &SqlitePool, cliente_id: i64) -> Result<(String, Option<String>, String, bool), ErroSimples> {
    let linha: Option<LinhaCliente> =
        sqlx::query_as("SELECT nome, cnpj, regime_tributario, escritorio_id, tem_folha FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?;
    let Some((nome, cnpj, regime, escritorio, tem_folha)) = linha else { return Err(ErroSimples::Invalido("cliente não encontrado".into())) };
    if let Some(r) = regime.filter(|r| r != "simples_nacional") {
        return Err(ErroSimples::Invalido(format!("o PGDAS-D e a DEFIS são do Simples Nacional; o regime cadastrado é \"{r}\"")));
    }
    let escritorio = match escritorio {
        Some(e) => crate::marca::obter(pool, e).await?.nome,
        None => "Escritório".into(),
    };
    Ok((nome, cnpj, escritorio, tem_folha != 0))
}

/// Meses aprovados (status revisado) entre `de` e `ate`: competência → (quem, quando).
async fn aprovados(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<BTreeMap<String, (String, String)>, sqlx::Error> {
    let v: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT competencia, revisado_por, revisado_em FROM fechamentos WHERE cliente_id = ? AND competencia >= ? AND competencia <= ? AND status = 'revisado'",
    )
    .bind(cliente_id)
    .bind(de)
    .bind(ate)
    .fetch_all(pool)
    .await?;
    Ok(v.into_iter().map(|(c, p, e)| (c, (p.unwrap_or_default(), e.unwrap_or_default()))).collect())
}

/// A memória do PGDAS-D da competência (AAAA-MM).
pub async fn memoria(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<DocumentoMemoria, ErroSimples> {
    let (nome, cnpj, escritorio, _) = cliente(pool, cliente_id).await?;
    let base = Base::ler(pool, cliente_id, competencia, competencia).await?;
    let est = base.estimar(competencia, None)?;
    let itens = itens_por_mes(pool, cliente_id, competencia, competencia).await?;
    let separacao = itens.get(competencia).map(|lista| {
        separar(&InsumosSeparacao { estimativa: &est, itens: lista, cnae: base.cnae.as_deref(), das_lancado_centavos: None, das_sem_mes_centavos: None })
    });
    let ano = competencia.get(..4).unwrap_or_default();
    let (meses_rbt12, folha, do_ano) = (base.meses_do_rbt12(competencia), base.folha_por_mes(competencia), base.meses_anteriores(&format!("{ano}-01"), competencia));
    let memoria = montar_memoria(&Insumos { estimativa: &est, separacao: separacao.as_ref(), meses_rbt12: &meses_rbt12, folha_meses: &folha, meses_do_ano: &do_ano });
    let aprovado = aprovados(pool, cliente_id, competencia, competencia).await?.remove(competencia);
    Ok(DocumentoMemoria { cabecalho: Cabecalho { cliente: nome, cnpj, escritorio, previa: aprovado.is_none(), aprovado }, memoria })
}

/// O rascunho da DEFIS do ano (AAAA).
pub async fn defis(pool: &SqlitePool, cliente_id: i64, ano: i32) -> Result<DocumentoDefis, ErroSimples> {
    if !(2018..=2100).contains(&ano) {
        return Err(ErroSimples::Invalido("ano inválido; use AAAA".into()));
    }
    let (nome, cnpj, escritorio, tem_folha) = cliente(pool, cliente_id).await?;
    let (de, ate) = (format!("{ano}-01"), format!("{ano}-12"));
    let base = Base::ler(pool, cliente_id, &de, &ate).await?;
    let itens = itens_por_mes(pool, cliente_id, &de, &ate).await?;
    let ok = aprovados(pool, cliente_id, &de, &ate).await?;
    // a DRE do ano por linha, a folha (com ou sem fator R) e a distribuição de lucros, numa leitura
    let linhas: Vec<(String, String, String, Option<String>, i64)> = sqlx::query_as(
        "SELECT a.competencia, a.tipo, COALESCE(c.nome, ''), c.grupo_dre, SUM(a.centavos) FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0
         GROUP BY a.competencia, a.tipo, c.nome, c.grupo_dre",
    )
    .bind(cliente_id)
    .bind(&de)
    .bind(&ate)
    .fetch_all(pool)
    .await?;
    let (mut resultado, mut despesas, mut distribuido) = (0i64, 0i64, None::<i64>);
    let mut folha: BTreeMap<String, i64> = BTreeMap::new();
    for (mes, tipo, categoria, grupo, c) in &linhas {
        let grupo = match grupo.as_deref() {
            None | Some("nao_classificado") => format!("nao_classificado_{tipo}"),
            Some(g) => g.to_string(),
        };
        if grupo == "nao_operacional" {
            if tipo == "despesa" && normalizar_texto(categoria).contains("distribuicao de lucro") {
                *distribuido.get_or_insert(0) += c;
            }
            continue;
        }
        let sinal = motor::classificar::sinal_da_linha(&grupo);
        resultado += sinal * c;
        if sinal < 0 {
            despesas += c;
        }
        if tipo == "despesa" && e_folha(categoria) {
            *folha.entry(mes.clone()).or_default() += c;
        }
    }
    let mut meses = Vec::with_capacity(12);
    for m in 1..=12 {
        let mes = format!("{ano}-{m:02}");
        let (vendas, devolucoes) = base.vendas_do_mes(&mes);
        let memoria = match base.estimar(&mes, None) {
            Ok(est) => {
                let sep = itens.get(&mes).map(|lista| separar(&InsumosSeparacao { estimativa: &est, itens: lista, cnae: base.cnae.as_deref(), das_lancado_centavos: None, das_sem_mes_centavos: None }));
                Some(montar_memoria(&Insumos { estimativa: &est, separacao: sep.as_ref(), meses_rbt12: &[], folha_meses: &[], meses_do_ano: &[] }))
            }
            // sem anexo não há conta nenhuma; um mês acima do limite só fica sem o DAS
            Err(e) if base.anexo.is_none() => return Err(e),
            Err(_) => None,
        };
        meses.push(MesDefis::de(&mes, vendas, devolucoes, folha.get(&mes).copied().unwrap_or(0), memoria.as_ref(), ok.contains_key(&mes)));
    }
    let defis = montar_defis(&InsumosDefis { ano, meses: &meses, resultado_centavos: resultado, despesas_centavos: despesas, distribuido_centavos: distribuido, tem_folha });
    let todos: BTreeSet<&String> = ok.keys().collect();
    let aprovado = (todos.len() == 12).then(|| ok.values().max_by(|a, b| a.1.cmp(&b.1)).cloned()).flatten();
    Ok(DocumentoDefis { cabecalho: Cabecalho { cliente: nome, cnpj, escritorio, previa: aprovado.is_none(), aprovado }, defis })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn memoria_e_defis_da_demo_batem_com_o_das_da_tela() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let ids: Vec<i64> = crate::demo::carregar_demo(&pool, &cofre).await.unwrap().iter().map(|c| c.id).collect();
        let mut achou = false;
        for id in ids {
            let regime: Option<String> = sqlx::query_scalar("SELECT regime_tributario FROM clientes WHERE id = ?").bind(id).fetch_one(&pool).await.unwrap();
            if regime.as_deref().is_some_and(|r| r != "simples_nacional") {
                assert!(memoria(&pool, id, "2026-11").await.is_err(), "fora do Simples não tem PGDAS-D");
                continue;
            }
            let Ok(d) = memoria(&pool, id, "2026-11").await else { continue };
            achou = true;
            let est = crate::simples::estimar(&pool, id, "2026-11", None).await.unwrap();
            assert_eq!(d.memoria.das_estimado_centavos, (est.das_estimado * 100.0).round() as i64);
            assert!(d.memoria.arredondamento_centavos.abs() <= 16, "{}: só arredondamento", d.cabecalho.cliente);
            assert_eq!(d.memoria.por_tributo.iter().map(|t| t.centavos).sum::<i64>(), d.memoria.das_centavos);
            let f = defis(&pool, id, 2026).await.unwrap();
            assert_eq!(f.defis.meses.len(), 12);
            let nov = f.defis.meses.iter().find(|m| m.mes == "2026-11").unwrap();
            assert_eq!(nov.das_centavos, Some(d.memoria.das_centavos), "a DEFIS soma a mesma memória");
            assert!(f.cabecalho.previa || f.defis.meses_aprovados == 12);
        }
        assert!(achou, "a demo tem cliente do Simples");
    }
}
