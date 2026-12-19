//! Sincronização agendada e saúde das fontes.
//!
//! Fontes de API (Omie, Conta Azul, Bling) podem sincronizar sozinhas de hora
//! em hora ou uma vez por dia. O agendador do back-end chama
//! [`executar_pendentes`] a cada minuto. Uma falha (senha expirada, ERP fora
//! do ar) não trava a fila: a fonte fica com o erro registrado e tenta de novo
//! com espera crescente (1 h, 2 h, 4 h... até 24 h).
//!
//! [`saude`] diz, para cada fonte, se os dados estão em dia, desatualizados ou
//! com erro, para o contador não confiar num número velho sem saber.

use chrono::{Duration, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::cofre::Cofre;
use crate::fontes::{self, Entrada};
use crate::pipeline;

const FORMATO: &str = "%Y-%m-%d %H:%M:%S";
/// Quantos dias para trás cada sincronização agendada busca (pega correções recentes no ERP).
const JANELA_DIAS: i64 = 35;

pub fn agora() -> NaiveDateTime {
    Utc::now().naive_utc()
}

fn texto(t: NaiveDateTime) -> String {
    t.format(FORMATO).to_string()
}

fn ler(t: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(t, FORMATO).ok()
}

pub fn intervalo(agendamento: &str) -> Option<Duration> {
    match agendamento {
        "horaria" => Some(Duration::hours(1)),
        "diaria" => Some(Duration::hours(24)),
        _ => None,
    }
}

/// Espera depois de `falhas` falhas seguidas: 1 h, 2 h, 4 h... no máximo 24 h.
pub fn espera_apos_falhas(falhas: i64) -> Duration {
    Duration::hours(2i64.saturating_pow(falhas.clamp(1, 6) as u32 - 1).min(24))
}

#[derive(Debug, thiserror::Error)]
pub enum ErroAgenda {
    #[error("{0}")]
    Invalido(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// Define a frequência de uma fonte. Só fontes de API podem ser agendadas.
pub async fn definir(pool: &SqlitePool, fonte_id: i64, agendamento: &str) -> Result<pipeline::Fonte, ErroAgenda> {
    let fonte = pipeline::obter_fonte(pool, fonte_id).await?.ok_or_else(|| ErroAgenda::Invalido("fonte não encontrada".into()))?;
    if !["manual", "horaria", "diaria"].contains(&agendamento) {
        return Err(ErroAgenda::Invalido("agendamento deve ser manual, horaria ou diaria".into()));
    }
    let modo = fontes::plugin(&fonte.tipo).map(|p| p.modo).unwrap_or("arquivo");
    if modo != "api" && agendamento != "manual" {
        return Err(ErroAgenda::Invalido("só fontes de API sincronizam sozinhas; arquivos são atualizados por envio".into()));
    }
    // a primeira execução agendada acontece na próxima passada do agendador
    let proxima = (agendamento != "manual").then(|| texto(agora()));
    sqlx::query("UPDATE fontes SET agendamento = ?, proxima_execucao = ? WHERE id = ?")
        .bind(agendamento)
        .bind(proxima)
        .bind(fonte_id)
        .execute(pool)
        .await?;
    Ok(pipeline::obter_fonte(pool, fonte_id).await?.expect("existe"))
}

#[derive(Debug, Clone, Serialize)]
pub struct Execucao {
    pub fonte_id: i64,
    pub status: String,
    pub erro: Option<String>,
    pub proxima_execucao: String,
}

/// Executa as fontes cuja hora chegou. Devolve o que foi feito.
pub async fn executar_pendentes(pool: &SqlitePool, cofre: &Cofre, agora: NaiveDateTime) -> Result<Vec<Execucao>, sqlx::Error> {
    let vencidas: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, agendamento FROM fontes
         WHERE agendamento <> 'manual' AND status <> 'desativada'
           AND (proxima_execucao IS NULL OR proxima_execucao <= ?)
         ORDER BY proxima_execucao, id LIMIT 20",
    )
    .bind(texto(agora))
    .fetch_all(pool)
    .await?;
    let mut feitas = Vec::new();
    for (id, agendamento) in vencidas {
        let Some(passo) = intervalo(&agendamento) else { continue };
        // reserva a fonte antes de executar: duas passadas não sincronizam a mesma fonte
        sqlx::query("UPDATE fontes SET proxima_execucao = ? WHERE id = ?")
            .bind(texto(agora + passo))
            .bind(id)
            .execute(pool)
            .await?;
        let hoje = agora.date();
        let entrada = Entrada::Periodo { de: hoje - Duration::days(JANELA_DIAS), ate: hoje };
        let (status, erro) = match pipeline::ingerir(pool, cofre, id, entrada).await {
            Ok(i) => (i.status.clone(), i.erro.clone()),
            Err(e) => ("erro".to_string(), Some(e.to_string())),
        };
        let proxima = if status == "sucesso" {
            agora + passo
        } else {
            let falhas: i64 = sqlx::query_scalar("SELECT falhas_seguidas FROM fontes WHERE id = ?").bind(id).fetch_one(pool).await?;
            agora + espera_apos_falhas(falhas.max(1))
        };
        sqlx::query("UPDATE fontes SET proxima_execucao = ? WHERE id = ?").bind(texto(proxima)).bind(id).execute(pool).await?;
        if status != "sucesso" {
            tracing::warn!(fonte_id = id, erro = ?erro, "sincronização agendada falhou");
            alertar_falha(pool, id, erro.as_deref()).await?;
        }
        feitas.push(Execucao { fonte_id: id, status, erro, proxima_execucao: texto(proxima) });
    }
    Ok(feitas)
}

/// Na 1ª e na 5ª falha seguida, avisa os sócios do escritório por e-mail
/// (sem repetir a cada tentativa: o reagendamento já espaça as novas tentativas).
async fn alertar_falha(pool: &SqlitePool, fonte_id: i64, erro: Option<&str>) -> Result<(), sqlx::Error> {
    let info: Option<(String, i64, String, Option<i64>)> = sqlx::query_as(
        "SELECT f.nome, f.falhas_seguidas, c.nome, c.escritorio_id FROM fontes f JOIN clientes c ON c.id = f.cliente_id WHERE f.id = ?",
    )
    .bind(fonte_id)
    .fetch_optional(pool)
    .await?;
    let Some((fonte, falhas, cliente, Some(escritorio))) = info else { return Ok(()) };
    if falhas != 1 && falhas != 5 {
        return Ok(());
    }
    let assunto = format!("Fonte com erro: {fonte} ({cliente})");
    let corpo = format!(
        "A sincronização automática da fonte \"{fonte}\" do cliente {cliente} falhou {} seguida(s).\n\nErro: {}\n\n\
         O Ledvia tenta de novo com intervalos crescentes. Se for senha ou chave vencida, atualize a fonte em Fontes de dados.",
        if falhas == 1 { "1 vez".to_string() } else { format!("{falhas} vezes") },
        erro.unwrap_or("sem detalhe")
    );
    crate::emails::alertar_socios(pool, escritorio, &assunto, &corpo).await?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SaudeFonte {
    pub fonte_id: i64,
    pub nome: String,
    pub tipo: String,
    /// em_dia | desatualizada | com_erro | sem_dados
    pub estado: &'static str,
    pub mensagem: String,
    pub ultima_ingestao: Option<String>,
    pub agendamento: String,
}

/// Regras de saúde (sem I/O, testáveis):
/// - com erro: a última execução falhou;
/// - sem dados: nunca sincronizou;
/// - API agendada: desatualizada se a última ingestão tem mais de 2 intervalos (mín. 3 h);
/// - API manual: desatualizada depois de 7 dias;
/// - arquivo: desatualizada depois de 35 dias (o extrato do mês não chegou).
pub fn classificar(f: &pipeline::Fonte, modo: &str, agora: NaiveDateTime) -> (&'static str, String) {
    if f.status == "erro" {
        let e = f.ultimo_erro.clone().unwrap_or_else(|| "erro na última sincronização".into());
        return ("com_erro", format!("A última sincronização falhou: {e}"));
    }
    let Some(ultima) = f.ultima_ingestao.as_deref().and_then(ler) else {
        return ("sem_dados", "Ainda não recebeu dados.".into());
    };
    let idade = agora - ultima;
    let limite = match (modo, intervalo(&f.agendamento)) {
        ("api", Some(i)) => (i * 2).max(Duration::hours(3)),
        ("api", None) => Duration::days(7),
        _ => Duration::days(35),
    };
    let horas = idade.num_hours();
    let quando = if horas < 1 {
        "há menos de 1 hora".to_string()
    } else if horas < 48 {
        format!("há {horas} h")
    } else {
        format!("há {} dias", idade.num_days())
    };
    if idade > limite {
        let dica = if modo == "api" {
            "Sincronize ou ative a sincronização automática."
        } else {
            "Peça ao cliente o arquivo mais recente."
        };
        ("desatualizada", format!("Última atualização {quando}. {dica}"))
    } else {
        ("em_dia", format!("Atualizada {quando}."))
    }
}

pub async fn saude(pool: &SqlitePool, cliente_id: i64, agora: NaiveDateTime) -> Result<Vec<SaudeFonte>, sqlx::Error> {
    Ok(pipeline::listar_fontes(pool, cliente_id)
        .await?
        .into_iter()
        .map(|f| {
            let modo = fontes::plugin(&f.tipo).map(|p| p.modo).unwrap_or("arquivo");
            let (estado, mensagem) = classificar(&f, modo, agora);
            SaudeFonte {
                fonte_id: f.id,
                nome: f.nome.clone(),
                tipo: f.tipo.clone(),
                estado,
                mensagem,
                ultima_ingestao: f.ultima_ingestao.clone(),
                agendamento: f.agendamento.clone(),
            }
        })
        .collect())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn fonte(status: &str, ultima: Option<&str>, agendamento: &str) -> pipeline::Fonte {
        pipeline::Fonte {
            id: 1,
            tipo: "omie".into(),
            nome: "Omie".into(),
            status: status.into(),
            ultima_ingestao: ultima.map(String::from),
            agendamento: agendamento.into(),
            proxima_execucao: None,
            ultimo_erro: Some("401 credencial inválida".into()),
        }
    }

    #[test]
    fn regras_de_saude() {
        let agora = ler("2026-12-19 12:00:00").unwrap();
        assert_eq!(classificar(&fonte("erro", Some("2026-12-19 11:00:00"), "horaria"), "api", agora).0, "com_erro");
        assert_eq!(classificar(&fonte("ativa", None, "manual"), "api", agora).0, "sem_dados");
        assert_eq!(classificar(&fonte("ativa", Some("2026-12-19 10:30:00"), "horaria"), "api", agora).0, "em_dia");
        assert_eq!(classificar(&fonte("ativa", Some("2026-12-19 08:00:00"), "horaria"), "api", agora).0, "desatualizada");
        assert_eq!(classificar(&fonte("ativa", Some("2026-12-18 01:00:00"), "diaria"), "api", agora).0, "em_dia");
        assert_eq!(classificar(&fonte("ativa", Some("2026-12-10 12:00:00"), "manual"), "api", agora).0, "desatualizada");
        assert_eq!(classificar(&fonte("ativa", Some("2026-11-20 12:00:00"), "manual"), "arquivo", agora).0, "em_dia");
        assert_eq!(classificar(&fonte("ativa", Some("2026-10-01 12:00:00"), "manual"), "arquivo", agora).0, "desatualizada");
    }

    #[test]
    fn espera_cresce_e_tem_teto() {
        assert_eq!(espera_apos_falhas(1), Duration::hours(1));
        assert_eq!(espera_apos_falhas(3), Duration::hours(4));
        assert_eq!(espera_apos_falhas(20), Duration::hours(24));
    }
}
