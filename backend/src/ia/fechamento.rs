//! Fechamento mensal explicado: métricas determinísticas (SQL) + explicação.
//! A explicação vem de UMA chamada ao Claude com saída estruturada; sem
//! credencial (ou se a chamada falhar), uma narrativa por regras garante que
//! o endpoint funcione offline.

use anthropic::types::beta::messages::{
    BetaEffortLevel, BetaFallbacksParam, BetaMessageParam, BetaOutputConfig, BetaThinkingConfigAdaptive, MessageCreateParams,
};
use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use dados::aprovacao::Pendencias;
use dados::metricas::MetricasFechamento;
pub use motor::explicacao::*;
use serde::Serialize;
use serde_json::json;
use sqlx::{Row, SqlitePool};

use super::regras::{self, Contexto, Quebra};
use super::{BETA_FALLBACK, Ia};
use crate::acesso::Usuario;
use crate::api::ErroApi;

#[derive(Debug, Clone, Serialize)]
pub struct Fechamento {
    pub id: i64,
    pub competencia: String,
    pub gerado_por: String,
    pub gerado_em: String,
    pub metricas: serde_json::Value,
    pub explicacao: serde_json::Value,
    /// Conferência dos números citados na explicação contra as métricas do motor.
    pub verificacao: Option<serde_json::Value>,
    /// "rascunho" (gerado pelo motor + IA) ou "revisado" (congelado pelo contador).
    pub status: String,
    pub revisado_por: Option<String>,
    pub revisado_em: Option<String>,
    pub nota_revisao: Option<String>,
    /// Rascunho cujos números já não batem com os lançamentos (um ajuste entrou
    /// ou uma fonte foi atualizada depois): precisa ser gerado de novo.
    pub desatualizado: bool,
    /// Mês aprovado: o que mudou na base depois (os números aprovados seguem congelados).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mudou_depois: Option<dados::metricas::MudouDepois>,
    /// Muda quando os números ou o texto mudam. A tela devolve ao aprovar: só se aprova o que se viu.
    pub versao: String,
    /// Mês aprovado que já foi reaberto: o resultado que estava aprovado antes desta aprovação.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correcao: Option<Correcao>,
}

/// O que a última reabertura desfez: "corrigido em 10/12: de R$ X para R$ Y".
#[derive(Debug, Clone, Serialize)]
pub struct Correcao {
    /// Resultado aprovado antes de reabrir.
    pub resultado_antes: f64,
    pub aprovado_antes_em: Option<String>,
    pub reaberto_em: String,
}

fn versao(metricas: &str, explicacao: &str) -> String {
    dados::util::sha256_hex(format!("{metricas}\n{explicacao}").as_bytes())[..16].to_string()
}

/// Compara, ao centavo, o que foi gravado no rascunho com o que o motor calcula agora.
async fn numeros_mudaram(pool: &SqlitePool, cliente_id: i64, competencia: &str, gravadas: &serde_json::Value) -> Result<bool, sqlx::Error> {
    let centavos = |v: f64| (v * 100.0).round() as i64;
    let valor = |v: &serde_json::Value| centavos(v.as_f64().unwrap_or(0.0));
    let mut velha: Vec<(String, i64)> = gravadas["dre"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| (l["grupo"].as_str().unwrap_or_default().to_string(), valor(&l["valor"])))
        .filter(|(_, v)| *v != 0)
        .collect();
    velha.sort();
    let agora = dados::metricas::numeros_do_mes(pool, cliente_id, competencia).await?;
    // o texto do fechamento compara a receita com as notas (corrigir o CNPJ do cliente muda as notas)
    if gravadas["notas_vs_receita"]["notas_saida"].as_f64().is_some_and(|v| centavos(v) != centavos(agora.notas_saida)) {
        return Ok(true);
    }
    // o extrato chegou (ou uma pendência foi resolvida) depois do rascunho: as conferências do texto ficaram velhas
    let q = dados::metricas::qualidade(pool, cliente_id, competencia).await?;
    let gravada = &gravadas["qualidade"];
    let inteiro = |c: &str| gravada[c].as_i64().unwrap_or(0);
    if gravada.is_object()
        && (inteiro("movimentos_nao_conciliados"), inteiro("sem_categoria"), inteiro("duplicidades_suspeitas"))
            != (q.movimentos_nao_conciliados, q.sem_categoria, q.duplicidades_suspeitas)
    {
        return Ok(true);
    }
    let mut nova: Vec<(String, i64)> = agora.dre.into_iter().map(|(g, v)| (g, centavos(v))).filter(|(_, v)| *v != 0).collect();
    nova.sort();
    Ok((valor(&gravadas["resultado"]), valor(&gravadas["caixa"]["entradas"]), valor(&gravadas["caixa"]["saidas"]), velha)
        != (centavos(agora.resultado), centavos(agora.entradas), centavos(agora.saidas), nova))
}

/// Lê o fechamento do mês anterior, se houver.
pub async fn memoria_do_mes_anterior(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<Memoria>, sqlx::Error> {
    let Some(anterior) = dados::util::competencia_anterior(competencia) else { return Ok(None) };
    let explicacao: Option<String> = sqlx::query_scalar("SELECT explicacao FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(&anterior)
        .fetch_optional(pool)
        .await?;
    let Some(e) = explicacao.and_then(|e| serde_json::from_str::<Explicacao>(&e).ok()) else { return Ok(None) };
    Ok(Some(Memoria {
        competencia: anterior,
        alertas: e.alertas.into_iter().map(|a| a.titulo).collect(),
        perguntas: e.perguntas_para_o_cliente,
    }))
}

/// Seção do pedido à IA com o que já foi dito no mês anterior.
fn secao_memoria(mem: &Memoria) -> String {
    let lista = |v: &[String]| if v.is_empty() { "(nenhum)".to_string() } else { v.iter().map(|x| format!("- {x}")).collect::<Vec<_>>().join("\n") };
    format!(
        "\n\nMemória do mês anterior ({}): o cliente já recebeu estes pontos. Não repita o mesmo texto. \
         Se um alerta continua valendo, diga que é recorrente e o que mudou de um mês para o outro, usando os números do JSON \
         (o JSON traz o valor do mês anterior em 'anterior'). Não refaça uma pergunta igual: retome-a dizendo que segue em aberto, \
         ou deixe-a de fora se os números mostram que foi resolvida.\nAlertas de {}:\n{}\nPerguntas de {}:\n{}",
        mem.mes(),
        mem.mes(),
        lista(&mem.alertas),
        mem.mes(),
        lista(&mem.perguntas)
    )
}

const INSTRUCAO: &str = "Você é um analista contábil sênior. Escreva a explicação do fechamento mensal de um cliente do escritório \
para o CONTADOR, em português do Brasil. Use SOMENTE os números do JSON de métricas fornecido — não invente nem recalcule valores \
que não estejam lá. Você não faz contas: se uma diferença ou variação não estiver no JSON, descreva-a em palavras sem citar \
o número. Percentuais no JSON são frações (0.12 = 12%); escreva-os como 12,0%. Dinheiro como R$ 1.234,56. \
Seja acionável: destaque o que mudou e por quê importa, gere alertas com severidade (alta | media | baixa) e ação sugerida, \
perguntas objetivas para enviar ao cliente e pendências de dados a resolver (categorias, conciliação, duplicidades, NF x receita).";

async fn explicar_com_ia(
    uso: (&SqlitePool, i64),
    ia: &Ia,
    (nome_cliente, regime): (&str, &str),
    m: &MetricasFechamento,
    memoria: Option<&Memoria>,
    anotacoes: &str,
    correcao: Option<&[Quebra]>,
) -> Result<(Explicacao, Option<i64>), String> {
    let metricas = serde_json::to_string_pretty(m).map_err(|e| e.to_string())?;
    let mut pedido = format!(
        "{INSTRUCAO}\n\nRegras conferidas em código antes de o texto aparecer:\n{}\n\nCliente: {nome_cliente} (regime: {regime}).\nCompetência: {}.\n\nMétricas (JSON):\n{metricas}",
        regras::para_prompt_do_fechamento(),
        m.competencia
    );
    if let Some(mem) = memoria {
        pedido.push_str(&secao_memoria(mem));
    }
    if !anotacoes.is_empty() {
        pedido.push_str(&format!(
            "\n\nAnotações do escritório (memória do escritório: fatos confirmados pelo contador, deste mês e de meses \
             anteriores). Use-as para explicar a causa em vez de perguntar de novo ao cliente; um item marcado \
             [não se repete] não deve virar alerta de tendência. Não cite números que estejam só nas anotações.\n{anotacoes}"
        ));
    }
    if let Some(quebras) = correcao {
        pedido.push_str(&format!(
            "\n\n{}\nAqui não há ferramentas nem calculadora: use só os números do JSON (arredondar para exibir é permitido) \
             ou descreva sem o número.",
            regras::pedido_de_correcao(quebras)
        ));
    }
    let params = MessageCreateParams::new(ia.modelo.clone(), [BetaMessageParam::user(pedido)], 16000)
        .thinking(BetaThinkingConfigAdaptive::new())
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low))
        .add_beta(BETA_FALLBACK)
        .fallbacks(BetaFallbacksParam::Default);
    let chamada = super::Chamada {
        origem: if correcao.is_some() { "fechamento_correcao" } else { "fechamento" },
        cliente: Some(uso.1),
        referencia: Some(format!("fechamento:{}", m.competencia)),
        ..Default::default()
    };
    let inicio = std::time::Instant::now();
    let resposta = match ia.cliente.beta().messages().parse::<Explicacao>(params).await {
        Ok(r) => r,
        Err(e) => {
            super::registrar(uso.0, &chamada, &ia.modelo, inicio, super::Desfecho { erro: Some(e.to_string()), ..Default::default() }).await;
            return Err(e.to_string());
        }
    };
    let desfecho = super::Desfecho {
        usage: Some(&resposta.message.usage),
        parada: resposta.message.stop_reason.as_ref().and_then(super::nome_parada),
        erro: resposta.parsed_output.as_ref().err().map(|e| e.to_string()),
        ..Default::default()
    };
    let registro = super::registrar(uso.0, &chamada, &ia.modelo, inicio, desfecho).await;
    resposta.parsed_output.map(|e| (e, registro)).map_err(|e| e.to_string())
}

/// Explicação da IA conferida (`motor::regras_ia`): uma segunda tentativa se quebrar
/// uma regra; se quebrar de novo, a explicação por regras (100% do motor) assume.
async fn explicar_conferido(
    uso: (&SqlitePool, i64),
    ia: &Ia,
    cliente: (&str, &str),
    m: &MetricasFechamento,
    memoria: Option<&Memoria>,
    anotacoes: &str,
    ctx: &Contexto,
) -> Result<Explicacao, String> {
    let (primeira, registro) = explicar_com_ia(uso, ia, cliente, m, memoria, anotacoes, None).await?;
    let c = regras::revisar_explicacao(&primeira, m, ctx);
    if c.regras.is_empty() {
        return Ok(primeira);
    }
    regras::marcar(uso.0, registro, &c.regras).await;
    let (segunda, registro) = explicar_com_ia(uso, ia, cliente, m, memoria, anotacoes, Some(&c.regras)).await?;
    let c2 = regras::revisar_explicacao(&segunda, m, ctx);
    if c2.regras.is_empty() {
        Ok(segunda)
    } else {
        regras::marcar(uso.0, registro, &c2.regras).await;
        Err(format!("a explicação quebrou de novo: {}", c2.regras.iter().map(|q| q.nome).collect::<Vec<_>>().join(", ")))
    }
}

/// Por que gerar ou aprovar não foi feito. As duas recusas que pedem confirmação levam
/// no corpo o que a tela precisa para perguntar.
#[derive(Debug)]
pub enum Recusa {
    Erro(ErroApi),
    /// Mês sem lançamento: só com `sem_movimento: true`.
    SemLancamento(String),
    /// Há itens por resolver: só com `confirmar_pendencias: true`.
    Pendencias(Pendencias),
}

impl Recusa {
    pub fn mensagem(&self) -> String {
        match self {
            Recusa::Erro(e) => e.mensagem.clone(),
            Recusa::SemLancamento(m) => m.clone(),
            Recusa::Pendencias(p) => format!("{} neste mês; confirme que viu a lista para aprovar assim mesmo", p.resumo()),
        }
    }
}

impl<E: Into<ErroApi>> From<E> for Recusa {
    fn from(e: E) -> Self {
        Recusa::Erro(e.into())
    }
}

impl IntoResponse for Recusa {
    fn into_response(self) -> Response {
        let mensagem = self.mensagem();
        let corpo = match self {
            Recusa::Erro(e) => return e.into_response(),
            Recusa::SemLancamento(_) => json!({"erro": mensagem, "sem_lancamento": true}),
            Recusa::Pendencias(p) => json!({"erro": mensagem, "pendencias": p}),
        };
        (StatusCode::CONFLICT, Json(corpo)).into_response()
    }
}

/// O que dizer quando o mês não tem lançamento, com o caminho para resolver.
async fn mensagem_sem_lancamento(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<String, sqlx::Error> {
    let (ini, fim) = dados::util::intervalo_mes(competencia).unwrap_or_default();
    let (n, centavos): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(CAST(ROUND(ABS(valor) * 100) AS INTEGER)), 0) FROM movimentos_bancarios
         WHERE cliente_id = ? AND origem = 'banco' AND lancamento_id IS NULL AND data >= ? AND data < ?",
    )
    .bind(cliente_id)
    .bind(ini)
    .bind(fim)
    .fetch_one(pool)
    .await?;
    let caminho = if n > 0 {
        format!(
            "O extrato tem {} sem lançamento, somando {}: lance em Ajustes do fechamento ou envie a planilha em Fontes de dados.",
            dados::util::qtd(n, "movimento", "movimentos"),
            dados::util::formatar_reais(centavos as f64 / 100.0)
        )
    } else {
        "Envie a planilha ou atualize a fonte do mês em Fontes de dados.".to_string()
    };
    Ok(format!(
        "Não há lançamento em {}. {caminho} Se a empresa ficou mesmo sem movimento, confirme para gerar o mês zerado.",
        competencia_por_extenso(competencia)
    ))
}

/// Gera (ou regera) o fechamento e grava. Um por cliente e competência.
/// Mês sem lançamento só com `sem_movimento` (o contador confirmou).
pub async fn gerar(
    pool: &SqlitePool,
    ia: Option<&Ia>,
    cliente_id: i64,
    competencia: &str,
    sem_movimento: bool,
) -> Result<Fechamento, Recusa> {
    if dados::util::parse_competencia(competencia).is_none() {
        return Err(ErroApi::requisicao("competência inválida; use AAAA-MM").into());
    }
    let cliente = dados::pipeline::obter_cliente(pool, cliente_id)
        .await?
        .ok_or_else(|| ErroApi::nao_encontrado("cliente não encontrado"))?;
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_optional(pool)
        .await?;
    let ja_revisado = || {
        Recusa::Erro(ErroApi {
            status: StatusCode::CONFLICT,
            mensagem: "este fechamento já foi revisado; reabra-o antes de gerar de novo".into(),
        })
    };
    if status.as_deref() == Some("revisado") {
        return Err(ja_revisado());
    }
    let vazio = dados::aprovacao::sem_lancamento(pool, cliente_id, competencia).await?;
    if vazio && !sem_movimento {
        return Err(Recusa::SemLancamento(mensagem_sem_lancamento(pool, cliente_id, competencia).await?));
    }
    let metricas = dados::metricas::fechamento(pool, cliente_id, competencia).await?;
    let regime = cliente.regime_tributario.clone().unwrap_or_else(|| "não informado".into());
    let memoria = memoria_do_mes_anterior(pool, cliente_id, competencia).await?;
    let mut notas = dados::memoria::do_mes(pool, cliente_id, competencia).await?;
    notas.extend(dados::memoria::anteriores(pool, cliente_id, competencia).await?.into_iter().take(10));
    let anotacoes = dados::memoria::para_ia(&notas);
    let lembranca = memoria.as_ref().map(secao_memoria).unwrap_or_default();
    let ctx = regras::do_fechamento(pool, cliente_id, &[&anotacoes, &lembranca]).await;
    let por_regras = || {
        let mut e = explicacao_por_regras(&cliente.nome, &metricas);
        if let Some(mem) = &memoria {
            aplicar_memoria(&mut e, mem);
        }
        e
    };

    // mês sem movimento não tem o que explicar: não gasta IA
    let (mut explicacao, gerado_por) = match ia.filter(|_| !vazio) {
        Some(ia) => match explicar_conferido((pool, cliente_id), ia, (&cliente.nome, &regime), &metricas, memoria.as_ref(), &anotacoes, &ctx).await {
            Ok(e) => (e, ia.modelo.clone()),
            Err(erro) => {
                tracing::warn!("explicação por IA falhou ({erro}); usando regras");
                (por_regras(), "regras".to_string())
            }
        },
        None => (por_regras(), "regras".to_string()),
    };
    garantir_sem_grupo(&mut explicacao, &metricas);
    if vazio {
        marcar_sem_movimento(&mut explicacao);
    }
    let metricas_json = serde_json::to_value(&metricas).unwrap_or_default();
    let explicacao_json = serde_json::to_value(&explicacao).unwrap_or_default();
    let verificacao = regras::revisar_explicacao(&explicacao, &metricas, &ctx);
    // a IA pode demorar: se o mês foi aprovado nesse meio-tempo, o número oficial não muda
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO fechamentos (cliente_id, competencia, gerado_por, metricas, explicacao, verificacao) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (cliente_id, competencia) DO UPDATE SET gerado_por = excluded.gerado_por,
            gerado_em = datetime('now'), metricas = excluded.metricas, explicacao = excluded.explicacao,
            verificacao = excluded.verificacao
         WHERE fechamentos.status = 'rascunho'
         RETURNING id",
    )
    .bind(cliente_id)
    .bind(competencia)
    .bind(&gerado_por)
    .bind(metricas_json.to_string())
    .bind(explicacao_json.to_string())
    .bind(serde_json::to_string(&verificacao).unwrap_or_default())
    .fetch_optional(pool)
    .await?;
    let id = id.ok_or_else(ja_revisado)?;
    Ok(listar(pool, cliente_id).await?.into_iter().find(|f| f.id == id).expect("acabou de ser gravado"))
}

/// Fechamentos do cliente, do mais recente. `so_revisados` = visão do cliente final.
pub async fn listar(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Fechamento>, sqlx::Error> {
    listar_filtrado(pool, cliente_id, false).await
}

pub async fn listar_filtrado(pool: &SqlitePool, cliente_id: i64, so_revisados: bool) -> Result<Vec<Fechamento>, sqlx::Error> {
    let linhas = sqlx::query(
        "SELECT id, competencia, gerado_por, gerado_em, metricas, explicacao, verificacao,
                status, revisado_por, revisado_em, nota_revisao FROM fechamentos
         WHERE cliente_id = ? AND (? = 0 OR status = 'revisado') ORDER BY competencia DESC, id DESC",
    )
    .bind(cliente_id)
    .bind(so_revisados)
    .fetch_all(pool)
    .await?;
    let mut fechamentos: Vec<Fechamento> = linhas
        .iter()
        .map(|r| Fechamento {
            id: r.get(0),
            competencia: r.get(1),
            gerado_por: r.get(2),
            gerado_em: r.get(3),
            metricas: serde_json::from_str(&r.get::<String, _>(4)).unwrap_or_default(),
            explicacao: serde_json::from_str(&r.get::<String, _>(5)).unwrap_or_default(),
            verificacao: r.get::<Option<String>, _>(6).and_then(|v| serde_json::from_str(&v).ok()),
            status: r.get(7),
            revisado_por: r.get(8),
            revisado_em: r.get(9),
            nota_revisao: r.get(10),
            desatualizado: false,
            mudou_depois: None,
            versao: versao(r.get(4), r.get(5)),
            correcao: None,
        })
        .collect();
    if fechamentos.iter().any(|f| f.status == "revisado") {
        // a última reabertura de cada mês, se foi antes da aprovação que vale agora
        let reaberturas: Vec<(String, f64, Option<String>, String)> = sqlx::query_as(
            "SELECT competencia, resultado, aprovado_em, reaberto_em FROM fechamento_reaberturas r
             WHERE cliente_id = ? AND id = (SELECT MAX(id) FROM fechamento_reaberturas x WHERE x.cliente_id = r.cliente_id AND x.competencia = r.competencia)",
        )
        .bind(cliente_id)
        .fetch_all(pool)
        .await?;
        for (comp, resultado_antes, aprovado_antes_em, reaberto_em) in reaberturas {
            if let Some(f) = fechamentos.iter_mut().find(|f| f.competencia == comp && f.status == "revisado" && f.revisado_em.as_deref().is_some_and(|e| e >= reaberto_em.as_str())) {
                f.correcao = Some(Correcao { resultado_antes, aprovado_antes_em, reaberto_em });
            }
        }
    }
    for f in fechamentos.iter_mut().filter(|f| f.status == "rascunho") {
        f.desatualizado = numeros_mudaram(pool, cliente_id, &f.competencia, &f.metricas).await?;
    }
    if fechamentos.iter().any(|f| f.status == "revisado") {
        let base = dados::metricas::base_por_mes(pool, cliente_id, None).await?;
        for f in fechamentos.iter_mut().filter(|f| f.status == "revisado") {
            f.mudou_depois = Some(base.get(&f.competencia).cloned().unwrap_or_default().mudou_depois(&f.metricas));
        }
    }
    Ok(fechamentos)
}

/// Quem aprova o mês.
pub struct Aprovacao<'a> {
    pub usuario: &'a Usuario,
    pub nota: Option<&'a str>,
    /// Viu o que falta e quer aprovar assim mesmo.
    pub confirmar_pendencias: bool,
    /// `versao` do rascunho que estava na tela. `None` = quem chamou não informou.
    pub vista: Option<&'a str>,
}

/// Marca o fechamento como revisado (congela) ou o reabre como rascunho. É o único lugar
/// que aprova um mês: com item por resolver, exige a confirmação e grava na auditoria o que faltava.
pub async fn definir_revisao(
    pool: &SqlitePool,
    cliente_id: i64,
    competencia: &str,
    aprovacao: Option<Aprovacao<'_>>,
) -> Result<Fechamento, Recusa> {
    let nao_gerado = || ErroApi::nao_encontrado("fechamento não encontrado; gere-o primeiro");
    let mut faltando = Pendencias::default();
    // o que vai ser conferido: a aprovação só vale para este rascunho
    let conferido: Option<(String, String)> = sqlx::query_as("SELECT metricas, explicacao FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_optional(pool)
        .await?;
    let (metricas, explicacao) = conferido.ok_or_else(nao_gerado)?;
    if let Some(a) = &aprovacao {
        if a.vista.is_some_and(|v| v != versao(&metricas, &explicacao)) {
            return Err(Recusa::Erro(ErroApi {
                status: StatusCode::CONFLICT,
                mensagem: "este fechamento mudou depois que você abriu a tela; recarregue a página e confira os números antes de aprovar".into(),
            }));
        }
        let atual = listar(pool, cliente_id).await?.into_iter().find(|f| f.competencia == competencia).ok_or_else(nao_gerado)?;
        // um rascunho com números velhos não pode virar o número oficial
        if atual.desatualizado {
            return Err(Recusa::Erro(ErroApi {
                status: StatusCode::CONFLICT,
                mensagem: "os lançamentos ou as notas mudaram depois deste rascunho; gere o fechamento de novo antes de revisar".into(),
            }));
        }
        faltando = dados::aprovacao::pendencias(pool, cliente_id, competencia, dados::agenda::agora()).await?;
        if !faltando.itens.is_empty() && !a.confirmar_pendencias {
            return Err(Recusa::Pendencias(faltando));
        }
    }
    // a aprovação e o registro do que faltava valem juntos
    let mut tx = pool.begin().await?;
    if let Some(a) = aprovacao.as_ref().filter(|_| !faltando.itens.is_empty()) {
        sqlx::query("INSERT INTO auditoria (escritorio_id, usuario_id, usuario_email, metodo, caminho, detalhe, cliente_id, status) VALUES (?, ?, ?, ?, ?, ?, ?, 200)")
            .bind(a.usuario.escritorio_id)
            .bind(a.usuario.id)
            .bind(&a.usuario.email)
            .bind(dados::aprovacao::ACAO_COM_PENDENCIAS)
            .bind(competencia)
            .bind(faltando.para_auditoria())
            .bind(cliente_id)
            .execute(&mut *tx)
            .await?;
    }
    let reabrindo = aprovacao.is_none();
    if reabrindo {
        // o número aprovado sai do fechamento: fica guardado para a próxima aprovação dizer o que mudou
        sqlx::query(
            "INSERT INTO fechamento_reaberturas (cliente_id, competencia, resultado, aprovado_por, aprovado_em, nota_revisao)
             SELECT cliente_id, competencia, COALESCE(json_extract(metricas, '$.resultado'), 0), revisado_por, revisado_em, nota_revisao
             FROM fechamentos WHERE cliente_id = ? AND competencia = ? AND status = 'revisado'",
        )
        .bind(cliente_id)
        .bind(competencia)
        .execute(&mut *tx)
        .await?;
    }
    let afetadas = match aprovacao {
        Some(a) => sqlx::query(
            "UPDATE fechamentos SET status = 'revisado', revisado_por = ?, revisado_em = datetime('now'), nota_revisao = ?
             WHERE cliente_id = ? AND competencia = ? AND metricas = ? AND explicacao = ?",
        )
        .bind(&a.usuario.nome)
        .bind(a.nota.map(str::trim).filter(|n| !n.is_empty()))
        .bind(cliente_id)
        .bind(competencia)
        .bind(metricas)
        .bind(explicacao)
        .execute(&mut *tx)
        .await?,
        None => sqlx::query(
            "UPDATE fechamentos SET status = 'rascunho', revisado_por = NULL, revisado_em = NULL, nota_revisao = NULL, minutos_revisao = NULL
             WHERE cliente_id = ? AND competencia = ?",
        )
        .bind(cliente_id)
        .bind(competencia)
        .execute(&mut *tx)
        .await?,
    };
    if afetadas.rows_affected() == 0 {
        return Err(Recusa::Erro(ErroApi {
            status: StatusCode::CONFLICT,
            mensagem: "o rascunho mudou enquanto era aprovado; confira os números de novo".into(),
        }));
    }
    if reabrindo {
        dados::avisos::fechamento_reaberto(&mut tx, cliente_id, competencia).await?;
    }
    tx.commit().await?;
    Ok(listar(pool, cliente_id)
        .await?
        .into_iter()
        .find(|f| f.competencia == competencia)
        .expect("acabou de ser atualizado"))
}
