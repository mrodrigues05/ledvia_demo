//! Exclusões na origem: o lançamento que sumiu da fonte (apagado no ERP) sai das contas.
//!
//! Só vale para janelas que o conector declara completas (`Extracao::janelas_completas`):
//! se tudo de `conta_receber` com vencimento em novembro veio, o que estava gravado com
//! vencimento em novembro e não veio foi excluído. O lançamento não é apagado: vira
//! `cancelado`, com o registro em `exclusoes_origem` (reversível). A camada bruta guarda o
//! histórico.
//!
//! Freio: se sumir mais de `FRACAO_FREIO` do que havia na janela (e mais de `MINIMO_FREIO`
//! lançamentos), é mais provável falha da API ou filtro diferente do esperado do que
//! exclusão em massa. Nada muda; fica suspenso até alguém aplicar.

use std::collections::HashSet;

use serde::Serialize;
use sqlx::SqlitePool;

use crate::fontes::{CampoJanela, JanelaCompleta};

pub const FRACAO_FREIO: f64 = 0.3;
pub const MINIMO_FREIO: usize = 5;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Resumo {
    pub canceladas: i64,
    pub canceladas_centavos: i64,
    pub suspensas: i64,
    pub suspensas_centavos: i64,
    pub voltaram: i64,
}

impl Resumo {
    /// Avisos para a ingestão, com o valor.
    pub fn avisos(&self) -> Vec<String> {
        let brl = |c: i64| motor::simples::brl(c as f64 / 100.0);
        let mut v = Vec::new();
        if self.canceladas > 0 {
            v.push(format!(
                "{} ({}) {} no sistema de origem e {} das contas (dá para desfazer em Fontes)",
                crate::util::qtd(self.canceladas, "lançamento", "lançamentos"),
                brl(self.canceladas_centavos),
                if self.canceladas == 1 { "foi excluído" } else { "foram excluídos" },
                if self.canceladas == 1 { "saiu" } else { "saíram" },
            ));
        }
        if self.suspensas > 0 {
            v.push(format!(
                "{} ({}) do período não {} da fonte, mais de {:.0}% do que havia: parece falha da fonte, não exclusão. Nada foi alterado; confira em Fontes",
                crate::util::qtd(self.suspensas, "lançamento", "lançamentos"),
                brl(self.suspensas_centavos),
                if self.suspensas == 1 { "veio" } else { "vieram" },
                FRACAO_FREIO * 100.0,
            ));
        }
        if self.voltaram > 0 {
            v.push(format!(
                "{} dado como excluído reapareceu na fonte e voltou para as contas",
                crate::util::qtd(self.voltaram, "lançamento", "lançamentos"),
            ));
        }
        v
    }
}

/// Decide se as ausências são aplicadas ou suspensas (função pura, testada à parte).
pub fn aplicar_ou_suspender(ausentes: usize, existentes_na_janela: usize) -> bool {
    !(ausentes > MINIMO_FREIO && ausentes as f64 > FRACAO_FREIO * existentes_na_janela as f64)
}

/// Compara o que veio com o que estava gravado nas janelas completas. Chamada pelo
/// pipeline logo depois de gravar a camada bruta, antes de padronizar.
pub async fn detectar(
    pool: &SqlitePool,
    ingestao_id: i64,
    fonte_id: i64,
    cliente_id: i64,
    janelas: &[JanelaCompleta],
    presentes: &HashSet<(String, String)>,
) -> Result<Resumo, sqlx::Error> {
    let mut resumo = Resumo::default();
    let mut tx = pool.begin().await?;

    // o que estava dado como excluído e veio de novo: volta (o upsert restaura o status)
    let ativas: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, entidade, id_externo FROM exclusoes_origem WHERE fonte_id = ? AND voltou_em IS NULL AND desfeita_em IS NULL",
    )
    .bind(fonte_id)
    .fetch_all(&mut *tx)
    .await?;
    for (id, ent, ext) in ativas {
        if presentes.contains(&(ent, ext)) {
            sqlx::query("UPDATE exclusoes_origem SET voltou_em = datetime('now') WHERE id = ?").bind(id).execute(&mut *tx).await?;
            resumo.voltaram += 1;
        }
    }

    for j in janelas {
        let coluna = match j.campo {
            CampoJanela::Vencimento => "l.data_vencimento",
            CampoJanela::Competencia => "l.data_competencia",
        };
        // `coluna` vem do enum acima, nunca de entrada externa
        let na_janela: Vec<(i64, String, String, String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT l.id, r.entidade, r.id_externo, l.status, CAST(ROUND(l.valor * 100) AS INTEGER)
             FROM lancamentos l JOIN registros_brutos r ON r.id = l.bruto_id
             WHERE l.fonte_id = ?1 AND l.status <> 'cancelado'
               AND r.entidade IN (SELECT value FROM json_each(?2))
               AND {coluna} IS NOT NULL AND substr({coluna}, 1, 10) BETWEEN ?3 AND ?4
               AND NOT EXISTS (SELECT 1 FROM exclusoes_origem x WHERE x.lancamento_id = l.id AND x.voltou_em IS NULL)"
        )))
        .bind(fonte_id)
        .bind(serde_json::to_string(&j.entidades).unwrap_or_default())
        .bind(&j.de)
        .bind(&j.ate)
        .fetch_all(&mut *tx)
        .await?;
        let ausentes: Vec<&(i64, String, String, String, i64)> =
            na_janela.iter().filter(|(_, ent, ext, ..)| !presentes.contains(&(ent.clone(), ext.clone()))).collect();
        if ausentes.is_empty() {
            continue;
        }
        let aplicar = aplicar_ou_suspender(ausentes.len(), na_janela.len());
        for (lanc, ent, ext, status, centavos) in ausentes {
            sqlx::query(
                "INSERT INTO exclusoes_origem (cliente_id, fonte_id, ingestao_id, lancamento_id, entidade, id_externo, status_anterior, centavos, aplicada)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(cliente_id)
            .bind(fonte_id)
            .bind(ingestao_id)
            .bind(lanc)
            .bind(ent)
            .bind(ext)
            .bind(status)
            .bind(centavos)
            .bind(aplicar as i64)
            .execute(&mut *tx)
            .await?;
            if aplicar {
                sqlx::query("UPDATE lancamentos SET status = 'cancelado' WHERE id = ?").bind(lanc).execute(&mut *tx).await?;
                resumo.canceladas += 1;
                resumo.canceladas_centavos += centavos;
            } else {
                resumo.suspensas += 1;
                resumo.suspensas_centavos += centavos;
            }
        }
    }
    tx.commit().await?;
    if resumo.suspensas > 0
        && let Err(e) = crate::saude_dados::alertar_suspensas(pool, cliente_id, ingestao_id, resumo.suspensas, resumo.suspensas_centavos).await
    {
        tracing::warn!(cliente_id, erro = %e, "alerta de exclusões suspensas falhou");
    }
    Ok(resumo)
}

#[derive(Debug, Clone, Serialize)]
pub struct Exclusao {
    pub id: i64,
    pub fonte_id: i64,
    pub fonte: String,
    pub ingestao_id: Option<i64>,
    pub lancamento_id: i64,
    pub descricao: Option<String>,
    pub tipo: String,
    pub data_vencimento: Option<String>,
    pub valor: f64,
    pub status_anterior: String,
    /// cancelada | suspensa | voltou | desfeita
    pub situacao: String,
    pub criado_em: String,
}

/// (lançamento, status anterior, aplicada, voltou_em, desfeita_em)
type LinhaDesfazer = (i64, String, i64, Option<String>, Option<String>);

type LinhaExclusao = (i64, i64, String, Option<i64>, i64, Option<String>, String, Option<String>, i64, String, i64, Option<String>, Option<String>, String);

/// As exclusões do cliente, mais recentes primeiro (até 500).
pub async fn listar(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Exclusao>, sqlx::Error> {
    let linhas: Vec<LinhaExclusao> = sqlx::query_as(
        "SELECT x.id, x.fonte_id, f.nome, x.ingestao_id, x.lancamento_id, l.descricao, l.tipo, l.data_vencimento, x.centavos,
                x.status_anterior, x.aplicada, x.voltou_em, x.desfeita_em, x.criado_em
         FROM exclusoes_origem x JOIN lancamentos l ON l.id = x.lancamento_id JOIN fontes f ON f.id = x.fonte_id
         WHERE x.cliente_id = ? ORDER BY x.id DESC LIMIT 500",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    Ok(linhas
        .into_iter()
        .map(|(id, fonte_id, fonte, ingestao_id, lancamento_id, descricao, tipo, data_vencimento, centavos, status_anterior, aplicada, voltou, desfeita, criado_em)| Exclusao {
            id,
            fonte_id,
            fonte,
            ingestao_id,
            lancamento_id,
            descricao,
            tipo,
            data_vencimento,
            valor: centavos as f64 / 100.0,
            status_anterior,
            situacao: if voltou.is_some() {
                "voltou"
            } else if desfeita.is_some() {
                "desfeita"
            } else if aplicada == 1 {
                "cancelada"
            } else {
                "suspensa"
            }
            .into(),
            criado_em,
        })
        .collect())
}

#[derive(Debug, thiserror::Error)]
pub enum ErroExclusao {
    #[error("exclusão não encontrada")]
    NaoEncontrada,
    #[error("{0}")]
    Estado(&'static str),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// "Não foi excluído": devolve o status anterior e não cancela de novo nas próximas sincronizações.
pub async fn desfazer(pool: &SqlitePool, cliente_id: i64, id: i64, por: &str) -> Result<(), ErroExclusao> {
    let mut tx = pool.begin().await?;
    let linha: Option<LinhaDesfazer> = sqlx::query_as(
        "SELECT lancamento_id, status_anterior, aplicada, voltou_em, desfeita_em FROM exclusoes_origem WHERE id = ? AND cliente_id = ?",
    )
    .bind(id)
    .bind(cliente_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((lanc, anterior, aplicada, voltou, desfeita)) = linha else { return Err(ErroExclusao::NaoEncontrada) };
    if voltou.is_some() || desfeita.is_some() {
        return Err(ErroExclusao::Estado("esta exclusão já foi desfeita ou o lançamento já voltou"));
    }
    if aplicada == 1 {
        sqlx::query("UPDATE lancamentos SET status = ? WHERE id = ? AND status = 'cancelado'").bind(&anterior).bind(lanc).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE exclusoes_origem SET desfeita_em = datetime('now'), desfeita_por = ? WHERE id = ?").bind(por).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Aplica as suspensas de uma leitura (o escritório conferiu: foram mesmo excluídos).
pub async fn aplicar_suspensas(pool: &SqlitePool, cliente_id: i64, ingestao_id: i64) -> Result<i64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let ids: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT id, lancamento_id FROM exclusoes_origem
         WHERE cliente_id = ? AND ingestao_id = ? AND aplicada = 0 AND voltou_em IS NULL AND desfeita_em IS NULL",
    )
    .bind(cliente_id)
    .bind(ingestao_id)
    .fetch_all(&mut *tx)
    .await?;
    for (id, lanc) in &ids {
        sqlx::query("UPDATE lancamentos SET status = 'cancelado' WHERE id = ?").bind(lanc).execute(&mut *tx).await?;
        sqlx::query("UPDATE exclusoes_origem SET aplicada = 1 WHERE id = ?").bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(ids.len() as i64)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn freio_contra_falha_da_fonte() {
        assert!(aplicar_ou_suspender(1, 2)); // pouco: aplica mesmo sendo metade
        assert!(aplicar_ou_suspender(5, 6));
        assert!(aplicar_ou_suspender(6, 100));
        assert!(!aplicar_ou_suspender(31, 100));
        assert!(!aplicar_ou_suspender(100, 100)); // a fonte devolveu nada
    }

    use crate::cofre::Cofre;
    use crate::fontes::Entrada;
    use crate::pipeline;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn titulo(id: &str, venc: &str, total: f64) -> serde_json::Value {
        json!({"id": id, "descricao": format!("Título {id}"), "total": total, "data_vencimento": venc,
               "data_competencia": venc, "status": "PENDING"})
    }

    /// Conta Azul simulada devolvendo estes títulos a receber; o resto vazio.
    async fn servir(s: &MockServer, receber: Vec<serde_json::Value>) {
        s.reset().await;
        let n = receber.len();
        Mock::given(method("GET")).and(path("/v1/financeiro/eventos-financeiros/contas-a-receber/buscar"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"itens": receber, "itens_totais": n})))
            .mount(s).await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"itens": [], "itens_totais": 0})))
            .mount(s).await;
    }

    async fn status(pool: &SqlitePool, fonte: i64, ext: &str) -> String {
        sqlx::query_scalar("SELECT l.status FROM lancamentos l JOIN registros_brutos r ON r.id = l.bruto_id WHERE l.fonte_id = ? AND r.id_externo = ?")
            .bind(fonte).bind(ext).fetch_one(pool).await.unwrap()
    }

    #[tokio::test]
    async fn excluido_no_erp_sai_das_contas_volta_se_reaparecer_e_freia_falha_em_massa() {
        let (pool, _d) = pipeline::testes::banco().await;
        let cofre = Cofre::com_chave(&[7; 32]);
        let s = MockServer::start().await;
        let cli = pipeline::criar_cliente(&pool, "Exclusões Ltda", None, None, None).await.unwrap();
        let cfg = json!({"client_id": "a", "client_secret": "b", "refresh_token": "r", "access_token": "t", "base_url": s.uri(),
                         "token_url": format!("{}/oauth2/token", s.uri())});
        let fonte = pipeline::criar_fonte(&pool, &cofre, cli.id, "conta_azul", "ERP", Some(&cfg)).await.unwrap();
        let nov = || Entrada::Periodo {
            de: chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            ate: chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
            cadastros: true,
        };
        let receita = |pool: SqlitePool| async move {
            let c: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(centavos), 0) FROM agregado_mensal WHERE cliente_id = ? AND tipo = 'receita'")
                .bind(cli.id).fetch_one(&pool).await.unwrap();
            c
        };

        // 1ª sincronização: 10 títulos de R$ 100
        let dez: Vec<_> = (1..=10).map(|i| titulo(&format!("t{i}"), "2026-11-10", 100.0)).collect();
        servir(&s, dez.clone()).await;
        let i1 = pipeline::ingerir(&pool, &cofre, fonte.id, nov()).await.unwrap();
        assert_eq!(i1.status, "sucesso", "{:?}", i1.erro);
        assert_eq!(receita(pool.clone()).await, 100_000);

        // 2ª: t3 foi apagado no ERP → cancelado, sai da receita, registrado
        servir(&s, dez.iter().filter(|t| t["id"] != "t3").cloned().collect()).await;
        let i2 = pipeline::ingerir(&pool, &cofre, fonte.id, nov()).await.unwrap();
        assert!(i2.avisos.iter().any(|a| a.contains("1 lançamento (R$ 100,00) foi excluído")), "{:?}", i2.avisos);
        assert_eq!(status(&pool, fonte.id, "t3").await, "cancelado");
        assert_eq!(receita(pool.clone()).await, 90_000);
        let lista = listar(&pool, cli.id).await.unwrap();
        assert_eq!((lista.len(), lista[0].situacao.as_str(), lista[0].valor), (1, "cancelada", 100.0));

        // reprocessar a camada bruta não ressuscita o excluído
        pipeline::reprocessar(&pool, fonte.id).await.unwrap();
        assert_eq!(status(&pool, fonte.id, "t3").await, "cancelado");

        // título fora da janela consultada não é tocado
        servir(&s, vec![]).await;
        let dez_ = Entrada::Periodo {
            de: chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            ate: chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            cadastros: true,
        };
        pipeline::ingerir(&pool, &cofre, fonte.id, dez_).await.unwrap();
        assert_eq!(receita(pool.clone()).await, 90_000);

        // 3ª: t3 reaparece → volta
        servir(&s, dez.clone()).await;
        let i3 = pipeline::ingerir(&pool, &cofre, fonte.id, nov()).await.unwrap();
        assert!(i3.avisos.iter().any(|a| a.contains("reapareceu")), "{:?}", i3.avisos);
        assert_eq!(status(&pool, fonte.id, "t3").await, "aberto");
        assert_eq!(receita(pool.clone()).await, 100_000);

        // 4ª: a API devolve vazio (falha) → nada muda, fica suspenso
        servir(&s, vec![]).await;
        let i4 = pipeline::ingerir(&pool, &cofre, fonte.id, nov()).await.unwrap();
        assert!(i4.avisos.iter().any(|a| a.contains("Nada foi alterado")), "{:?}", i4.avisos);
        assert_eq!(receita(pool.clone()).await, 100_000);
        let suspensas = listar(&pool, cli.id).await.unwrap().into_iter().filter(|e| e.situacao == "suspensa").count();
        assert_eq!(suspensas, 10);

        // o escritório confere e aplica as suspensas
        assert_eq!(aplicar_suspensas(&pool, cli.id, i4.id).await.unwrap(), 10);
        assert_eq!(receita(pool.clone()).await, 0);

        // e desfaz uma: volta com o status anterior e não é cancelada de novo
        let uma = listar(&pool, cli.id).await.unwrap().into_iter().find(|e| e.situacao == "cancelada").unwrap();
        desfazer(&pool, cli.id, uma.id, "teste").await.unwrap();
        assert_eq!(receita(pool.clone()).await, 10_000);
        assert!(desfazer(&pool, cli.id, uma.id, "teste").await.is_err());
    }
}
