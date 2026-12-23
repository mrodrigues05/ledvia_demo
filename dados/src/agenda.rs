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

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Utc};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::cofre::Cofre;
use crate::fontes::{self, Entrada};
use crate::pipeline;

const FORMATO: &str = "%Y-%m-%d %H:%M:%S";
/// Janela quente de cada sincronização agendada: 35 dias para trás (correções recentes no ERP)
/// e 13 semanas à frente (títulos a vencer, que alimentam o caixa das 13 semanas).
const JANELA_DIAS: i64 = 35;
const JANELA_FUTURA_DIAS: i64 = 91;
/// Cadastros (listas inteiras, sem filtro de data) no máximo uma vez a cada tanto.
const CADASTROS_A_CADA_HORAS: i64 = 24;
/// Um mês antigo varrido não volta a ser varrido antes disso.
const VARREDURA_A_CADA_HORAS: i64 = 24;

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
    let vencidas: Vec<(i64, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, agendamento, tipo, cadastros_em FROM fontes
         WHERE agendamento <> 'manual' AND status <> 'desativada'
           AND (proxima_execucao IS NULL OR proxima_execucao <= ?)
         ORDER BY proxima_execucao, id LIMIT 20",
    )
    .bind(texto(agora))
    .fetch_all(pool)
    .await?;
    let mut feitas = Vec::new();
    for (id, agendamento, tipo, cadastros_em) in vencidas {
        let Some(passo) = intervalo(&agendamento) else { continue };
        // reserva a fonte antes de executar: duas passadas não sincronizam a mesma fonte
        sqlx::query("UPDATE fontes SET proxima_execucao = ? WHERE id = ?")
            .bind(texto(agora + passo))
            .bind(id)
            .execute(pool)
            .await?;
        let hoje = agora.date();
        let cadastros = precisa_cadastros(cadastros_em.as_deref(), agora);
        let de = hoje - Duration::days(JANELA_DIAS);
        let entrada = Entrada::Periodo { de, ate: hoje + Duration::days(JANELA_FUTURA_DIAS), cadastros };
        let (status, erro) = match pipeline::ingerir(pool, cofre, id, entrada).await {
            Ok(i) => {
                if i.status == "sucesso" {
                    // título apontando para cadastro que ainda não temos: na próxima, traz os cadastros
                    let faltou = i.avisos.iter().any(|a| a.starts_with(pipeline::AVISO_REFERENCIA));
                    let marca = marca_de_cadastros(faltou, cadastros, cadastros_em.as_deref(), agora);
                    sqlx::query("UPDATE fontes SET cadastros_em = ? WHERE id = ?").bind(marca).bind(id).execute(pool).await?;
                }
                (i.status.clone(), i.erro.clone())
            }
            Err(e) => ("erro".to_string(), Some(e.to_string())),
        };
        if status == "sucesso" && fontes::filtra_titulos_por_vencimento(&tipo) {
            varrer_mes_antigo(pool, cofre, id, de, agora).await?;
        }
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

/// Nova marca de "cadastros trazidos em": referência faltando apaga a marca (a próxima traz).
fn marca_de_cadastros(faltou_referencia: bool, trouxe_cadastros: bool, anterior: Option<&str>, agora: NaiveDateTime) -> Option<String> {
    if faltou_referencia {
        None
    } else if trouxe_cadastros {
        Some(texto(agora))
    } else {
        anterior.map(String::from)
    }
}

fn precisa_cadastros(cadastros_em: Option<&str>, agora: NaiveDateTime) -> bool {
    match cadastros_em.and_then(|t| NaiveDateTime::parse_from_str(t, FORMATO).ok()) {
        None => true,
        Some(t) => agora - t >= Duration::hours(CADASTROS_A_CADA_HORAS) || t > agora,
    }
}

/// O mês mais antigo, antes da janela quente, que ainda tem título em aberto na Ledvia e não foi
/// varrido nas últimas horas. Um título antigo pago hoje no ERP tem o vencimento fora da janela
/// quente: sem a varredura, ficaria "aberto" para sempre.
pub async fn mes_para_varrer(pool: &SqlitePool, fonte_id: i64, antes_de: NaiveDate, agora: NaiveDateTime) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT m.mes FROM (
             SELECT DISTINCT substr(COALESCE(data_vencimento, data_competencia), 1, 7) AS mes FROM lancamentos
             WHERE fonte_id = ?1 AND status = 'aberto' AND COALESCE(data_vencimento, data_competencia) < ?2
         ) m
         LEFT JOIN varreduras v ON v.fonte_id = ?1 AND v.mes = m.mes
         WHERE v.varrido_em IS NULL OR v.varrido_em <= ?3 OR v.varrido_em > ?4
         ORDER BY m.mes LIMIT 1",
    )
    .bind(fonte_id)
    .bind(antes_de.to_string())
    .bind(texto(agora - Duration::hours(VARREDURA_A_CADA_HORAS)))
    .bind(texto(agora))
    .fetch_optional(pool)
    .await
}

async fn varrer_mes_antigo(pool: &SqlitePool, cofre: &Cofre, fonte_id: i64, antes_de: NaiveDate, agora: NaiveDateTime) -> Result<(), sqlx::Error> {
    let Some(mes) = mes_para_varrer(pool, fonte_id, antes_de, agora).await? else { return Ok(()) };
    let Some(inicio) = NaiveDate::parse_from_str(&format!("{mes}-01"), "%Y-%m-%d").ok() else { return Ok(()) };
    let fim = (inicio + Duration::days(32)).with_day(1).map(|d| d - Duration::days(1)).unwrap_or(inicio);
    let fim = fim.min(antes_de - Duration::days(1));
    let entrada = Entrada::Periodo { de: inicio, ate: fim, cadastros: false };
    match pipeline::ingerir(pool, cofre, fonte_id, entrada).await {
        Ok(i) if i.status == "sucesso" => {
            sqlx::query("INSERT INTO varreduras (fonte_id, mes, varrido_em) VALUES (?, ?, ?) ON CONFLICT (fonte_id, mes) DO UPDATE SET varrido_em = excluded.varrido_em")
                .bind(fonte_id)
                .bind(&mes)
                .bind(texto(agora))
                .execute(pool)
                .await?;
        }
        Ok(i) => tracing::warn!(fonte_id, mes, erro = ?i.erro, "varredura de mês antigo falhou"),
        Err(e) => tracing::warn!(fonte_id, mes, "varredura de mês antigo falhou: {e}"),
    }
    Ok(())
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
        "A sincronização automática da fonte \"{fonte}\" do cliente {cliente} falhou {}.\n\nErro: {}\n\n\
         O Ledvia tenta de novo com intervalos crescentes. Se for senha ou chave vencida, atualize a fonte em Fontes de dados.",
        if falhas == 1 { "1 vez".to_string() } else { format!("{falhas} vezes seguidas") },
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

    /// Conta Azul simulada: devolve os títulos a receber cujo vencimento cai no filtro pedido.
    struct ContaAzul(std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>);
    impl wiremock::Respond for ContaAzul {
        fn respond(&self, req: &wiremock::Request) -> wiremock::ResponseTemplate {
            let q: std::collections::HashMap<String, String> = req.url.query_pairs().into_owned().collect();
            let (de, ate) = (q.get("data_vencimento_de").cloned().unwrap_or_default(), q.get("data_vencimento_ate").cloned().unwrap_or_default());
            let itens: Vec<_> = self.0.lock().unwrap().iter().filter(|t| {
                let v = t["data_vencimento"].as_str().unwrap();
                v >= de.as_str() && v <= ate.as_str()
            }).cloned().collect();
            let n = itens.len();
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({"itens": itens, "itens_totais": n}))
        }
    }

    async fn pedidos(s: &wiremock::MockServer, caminho: &str) -> usize {
        s.received_requests().await.unwrap().iter().filter(|r| r.url.path() == caminho).count()
    }

    #[tokio::test]
    async fn agendada_traz_o_futuro_varre_abertos_antigos_e_cadastros_uma_vez_por_dia() {
        use serde_json::json;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let (pool, _d) = pipeline::testes::banco().await;
        let cofre = Cofre::com_chave(&[7; 32]);
        let s = MockServer::start().await;
        let titulo = |id: &str, venc: &str, st: &str| {
            json!({"id": id, "descricao": format!("Título {id}"), "total": 1000.0, "pago": if st == "ACQUITTED" { 1000.0 } else { 0.0 },
                   "data_vencimento": venc, "data_competencia": venc, "status": st})
        };
        let titulos = std::sync::Arc::new(std::sync::Mutex::new(vec![
            titulo("antigo", "2026-08-10", "PENDING"),
            titulo("recente", "2026-12-10", "PENDING"),
            titulo("futuro", "2027-02-15", "PENDING"),
        ]));
        Mock::given(method("GET")).and(path("/v1/financeiro/eventos-financeiros/contas-a-receber/buscar"))
            .respond_with(ContaAzul(titulos.clone())).mount(&s).await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"itens": [], "itens_totais": 0}))).mount(&s).await;
        let cli = pipeline::criar_cliente(&pool, "Agenda Ltda", None, None, None).await.unwrap();
        let cfg = json!({"client_id": "a", "client_secret": "b", "refresh_token": "r", "access_token": "t", "base_url": s.uri(),
                         "token_url": format!("{}/oauth2/token", s.uri())});
        let fonte = pipeline::criar_fonte(&pool, &cofre, cli.id, "conta_azul", "ERP", Some(&cfg)).await.unwrap();
        // carga inicial manual (agosto a dezembro), como na conexão do ERP
        pipeline::ingerir(&pool, &cofre, fonte.id, Entrada::Periodo {
            de: NaiveDate::from_ymd_opt(2026, 8, 1).unwrap(), ate: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(), cadastros: true,
        }).await.unwrap();
        sqlx::query("UPDATE fontes SET agendamento = 'horaria' WHERE id = ?").bind(fonte.id).execute(&pool).await.unwrap();
        let status = |ext: &'static str| { let pool = pool.clone(); async move {
            sqlx::query_scalar::<_, String>("SELECT status FROM lancamentos WHERE fonte_id = ? AND id_externo = ?")
                .bind(fonte.id).bind(format!("conta_receber:{ext}")).fetch_optional(&pool).await.unwrap().unwrap_or_else(|| "ausente".into())
        }};
        assert_eq!(status("futuro").await, "ausente");
        // no ERP: o título antigo foi pago hoje (vencimento fora da janela quente)
        titulos.lock().unwrap()[0] = titulo("antigo", "2026-08-10", "ACQUITTED");

        let cats_antes = pedidos(&s, "/v1/categorias").await;

        let agora = ler("2026-12-20 12:00:00").unwrap();
        let feitas = executar_pendentes(&pool, &cofre, agora).await.unwrap();
        assert_eq!(feitas.len(), 1);
        assert_eq!(feitas[0].status, "sucesso");
        assert_eq!(status("futuro").await, "aberto", "título a vencer em 2027 entrou (caixa das 13 semanas)");
        assert_eq!(status("antigo").await, "quitado", "a varredura de agosto pegou o pagamento");
        assert_eq!(pedidos(&s, "/v1/categorias").await, cats_antes + 1, "1ª agendada traz os cadastros");
        let varrido: String = sqlx::query_scalar("SELECT mes FROM varreduras WHERE fonte_id = ?").bind(fonte.id).fetch_one(&pool).await.unwrap();
        assert_eq!(varrido, "2026-08");

        // uma hora depois: sem cadastros, sem varredura (não há mais aberto antigo)
        let receber_antes = pedidos(&s, "/v1/financeiro/eventos-financeiros/contas-a-receber/buscar").await;
        sqlx::query("UPDATE fontes SET proxima_execucao = NULL WHERE id = ?").bind(fonte.id).execute(&pool).await.unwrap();
        let feitas = executar_pendentes(&pool, &cofre, agora + Duration::hours(1)).await.unwrap();
        assert_eq!(feitas[0].status, "sucesso");
        assert_eq!(pedidos(&s, "/v1/categorias").await, cats_antes + 1, "cadastros só uma vez por dia");
        assert_eq!(pedidos(&s, "/v1/financeiro/eventos-financeiros/contas-a-receber/buscar").await, receber_antes + 1, "só a janela quente");

        // 25 horas depois: cadastros de novo
        sqlx::query("UPDATE fontes SET proxima_execucao = NULL WHERE id = ?").bind(fonte.id).execute(&pool).await.unwrap();
        executar_pendentes(&pool, &cofre, agora + Duration::hours(25)).await.unwrap();
        assert_eq!(pedidos(&s, "/v1/categorias").await, cats_antes + 2);
    }

    #[tokio::test]
    async fn varre_o_mes_aberto_mais_antigo_e_espera_um_dia_para_repetir() {
        let (pool, _d) = pipeline::testes::banco().await;
        let cofre = Cofre::com_chave(&[7; 32]);
        let cli = pipeline::criar_cliente(&pool, "Varredura Ltda", None, None, None).await.unwrap();
        let fonte = pipeline::criar_fonte(&pool, &cofre, cli.id, "planilha", "P", None).await.unwrap();
        for (ext, venc, st) in [("a", "2026-03-05", "aberto"), ("b", "2026-05-05", "aberto"), ("c", "2026-01-05", "quitado"), ("d", "2026-12-05", "aberto")] {
            sqlx::query("INSERT INTO lancamentos (cliente_id, fonte_id, id_externo, tipo, descricao, valor, data_competencia, data_vencimento, status) VALUES (?, ?, ?, 'receita', 'x', 1, ?, ?, ?)")
                .bind(cli.id).bind(fonte.id).bind(ext).bind(venc).bind(venc).bind(st).execute(&pool).await.unwrap();
        }
        let agora = ler("2026-12-20 12:00:00").unwrap();
        let janela = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap();
        assert_eq!(mes_para_varrer(&pool, fonte.id, janela, agora).await.unwrap().as_deref(), Some("2026-03"), "quitado não conta; dentro da janela não conta");
        sqlx::query("INSERT INTO varreduras VALUES (?, '2026-03', '2026-12-20 11:00:00')").bind(fonte.id).execute(&pool).await.unwrap();
        assert_eq!(mes_para_varrer(&pool, fonte.id, janela, agora).await.unwrap().as_deref(), Some("2026-05"));
        sqlx::query("INSERT INTO varreduras VALUES (?, '2026-05', '2026-12-20 11:30:00')").bind(fonte.id).execute(&pool).await.unwrap();
        assert_eq!(mes_para_varrer(&pool, fonte.id, janela, agora).await.unwrap(), None, "tudo varrido há pouco");
        // um dia depois, março volta
        assert_eq!(mes_para_varrer(&pool, fonte.id, janela, agora + Duration::hours(24)).await.unwrap().as_deref(), Some("2026-03"));
        // relógio voltou para trás: varredura "no futuro" não trava o mês para sempre
        assert_eq!(mes_para_varrer(&pool, fonte.id, janela, ler("2026-12-19 00:00:00").unwrap()).await.unwrap().as_deref(), Some("2026-03"));
    }

    #[test]
    fn cadastros_uma_vez_por_dia() {
        let agora = ler("2026-12-20 12:00:00").unwrap();
        assert!(precisa_cadastros(None, agora));
        assert!(!precisa_cadastros(Some("2026-12-20 01:00:00"), agora));
        assert!(precisa_cadastros(Some("2026-12-19 11:00:00"), agora));
        assert!(precisa_cadastros(Some("2027-01-01 00:00:00"), agora), "marca no futuro (relógio) não trava");
        // título apontando para categoria que ainda não temos: a próxima sincronização traz os cadastros
        let m = marca_de_cadastros(true, false, Some("2026-12-20 01:00:00"), agora);
        assert!(precisa_cadastros(m.as_deref(), agora));
        assert_eq!(marca_de_cadastros(false, true, None, agora).as_deref(), Some("2026-12-20 12:00:00"));
        assert_eq!(marca_de_cadastros(false, false, Some("2026-12-20 01:00:00"), agora).as_deref(), Some("2026-12-20 01:00:00"));
    }
}
