//! Fechamento mensal explicado: métricas determinísticas (SQL) + explicação.
//! A explicação vem de UMA chamada ao Claude com saída estruturada; sem
//! credencial (ou se a chamada falhar), uma narrativa por regras garante que
//! o endpoint funcione offline.

use anthropic::types::beta::messages::{
    BetaEffortLevel, BetaFallbacksParam, BetaMessageParam, BetaOutputConfig, BetaThinkingConfigAdaptive, MessageCreateParams,
};
use dados::metricas::MetricasFechamento;
use dados::util::formatar_reais;
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

use super::{BETA_FALLBACK, Ia};

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Severidade {
    Alta,
    Media,
    Baixa,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Destaque {
    pub titulo: String,
    pub explicacao: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Alerta {
    pub severidade: Severidade,
    pub titulo: String,
    pub detalhe: String,
    pub acao_sugerida: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Explicacao {
    /// Dois a quatro parágrafos curtos para o contador.
    pub resumo_executivo: String,
    pub destaques: Vec<Destaque>,
    pub alertas: Vec<Alerta>,
    pub perguntas_para_o_cliente: Vec<String>,
    pub pendencias: Vec<String>,
}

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
}

/// Todo o texto da explicação, para a conferência de números.
pub fn texto_da_explicacao(e: &Explicacao) -> String {
    let mut t = vec![e.resumo_executivo.clone()];
    t.extend(e.destaques.iter().flat_map(|d| [d.titulo.clone(), d.explicacao.clone()]));
    t.extend(e.alertas.iter().flat_map(|a| [a.titulo.clone(), a.detalhe.clone(), a.acao_sugerida.clone()]));
    t.extend(e.perguntas_para_o_cliente.iter().cloned());
    t.extend(e.pendencias.iter().cloned());
    t.join("\n")
}

/// Confere a explicação contra as métricas (os únicos números que ela pode citar).
pub fn conferir_explicacao(e: &Explicacao, m: &MetricasFechamento) -> super::verificador::Conferencia {
    let mut refs = super::verificador::Referencias::default();
    refs.adicionar_json(&serde_json::to_string(m).unwrap_or_default());
    super::verificador::conferir(&texto_da_explicacao(e), &refs)
}

fn pct(f: f64) -> String {
    format!("{:.1}%", f * 100.0).replace('.', ",")
}

/// "2026-11" → "novembro de 2026".
fn competencia_por_extenso(c: &str) -> String {
    const MESES: [&str; 12] = [
        "janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro",
        "dezembro",
    ];
    match c.split_once('-').and_then(|(a, m)| Some((a, m.parse::<usize>().ok()?))) {
        Some((ano, mes)) if (1..=12).contains(&mes) => format!("{} de {ano}", MESES[mes - 1]),
        _ => c.to_string(),
    }
}

/// O que o fechamento do mês anterior já disse: base da memória entre meses.
/// Só títulos e perguntas (sem os números do mês passado, que não estão nas
/// métricas de agora e não poderiam ser citados).
#[derive(Debug, Clone, Default)]
pub struct Memoria {
    pub competencia: String,
    pub alertas: Vec<String>,
    pub perguntas: Vec<String>,
}

impl Memoria {
    fn mes(&self) -> String {
        competencia_por_extenso(&self.competencia)
    }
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

/// Modo regras: marca o que é recorrente em vez de repetir igual ao mês passado.
pub fn aplicar_memoria(e: &mut Explicacao, mem: &Memoria) {
    let mes = mem.mes();
    for a in &mut e.alertas {
        if mem.alertas.iter().any(|t| t == &a.titulo) {
            a.detalhe.push_str(&format!(" Ponto recorrente: já apontado no fechamento de {mes}."));
        }
    }
    for p in &mut e.perguntas_para_o_cliente {
        if mem.perguntas.iter().any(|q| q == p) {
            *p = format!("Retomando a pergunta de {mes}: {p}");
        }
    }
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

/// Narrativa determinística a partir das métricas (modo offline).
pub fn explicacao_por_regras(nome_cliente: &str, m: &MetricasFechamento) -> Explicacao {
    let mut destaques = Vec::new();
    let mut alertas = Vec::new();
    let mut perguntas = Vec::new();
    let mut pendencias = Vec::new();

    let receita_bruta = m.dre.iter().find(|l| l.grupo == "receita_bruta");
    let var_receita = receita_bruta.and_then(|l| l.variacao_pct);
    let mut resumo = format!(
        "Em {}, {} teve receita de {} e despesas de {}, com {} de {} (margem de {}).",
        competencia_por_extenso(&m.competencia),
        nome_cliente,
        formatar_reais(m.receita),
        formatar_reais(m.despesa),
        if m.resultado >= 0.0 { "lucro" } else { "prejuízo" },
        formatar_reais(m.resultado.abs()),
        pct(m.margem)
    );
    if let Some(v) = var_receita {
        resumo.push_str(&format!(
            " A receita bruta {} {} em relação ao mês anterior.",
            if v >= 0.0 { "cresceu" } else { "caiu" },
            pct(v.abs())
        ));
    }
    resumo.push_str(&format!(
        " No caixa, entraram {} e saíram {} (saldo de {}).",
        formatar_reais(m.caixa.entradas),
        formatar_reais(m.caixa.saidas),
        formatar_reais(m.caixa.saldo)
    ));

    destaques.push(crate::ia::fechamento::Destaque {
        titulo: "Resultado do mês".into(),
        explicacao: format!("Resultado de {} com margem de {}.", formatar_reais(m.resultado), pct(m.margem)),
    });
    if m.resultado < 0.0 {
        alertas.push(Alerta {
            severidade: Severidade::Alta,
            titulo: "Prejuízo no mês".into(),
            detalhe: format!("As despesas superaram a receita em {}.", formatar_reais(-m.resultado)),
            acao_sugerida: "Revisar com o cliente as maiores despesas e a política de preços.".into(),
        });
    }
    for d in &m.maiores_despesas {
        if let Some(v) = d.variacao_pct
            && v >= 0.5 && d.valor - d.anterior >= 1000.0 {
                alertas.push(Alerta {
                    severidade: if v >= 1.0 { Severidade::Alta } else { Severidade::Media },
                    titulo: format!("Aumento em {}", d.categoria),
                    detalhe: format!(
                        "{} passou de {} para {} (+{}).",
                        d.categoria,
                        formatar_reais(d.anterior),
                        formatar_reais(d.valor),
                        pct(v)
                    ),
                    acao_sugerida: "Confirmar se é gasto pontual, reclassificação ou erro de lançamento.".into(),
                });
                perguntas.push(format!(
                    "O que explica o aumento de {} em {} neste mês?",
                    pct(v),
                    d.categoria
                ));
            }
    }
    // concentração relevante só para clientes identificados (não "consumidor final")
    let identificado = |c: &str| !dados::util::normalizar_texto(c).starts_with("consumidor") && !c.starts_with("Sem cliente");
    if let Some(top) = m.concentracao_receita.iter().find(|c| identificado(&c.contraparte)) {
        if top.participacao >= 0.4 {
            alertas.push(Alerta {
                severidade: Severidade::Media,
                titulo: "Receita concentrada".into(),
                detalhe: format!("{} respondeu por {} da receita do mês.", top.contraparte, pct(top.participacao)),
                acao_sugerida: "Avaliar o risco de dependência e as condições comerciais com esse cliente.".into(),
            });
        }
        destaques.push(Destaque {
            titulo: "Principal cliente".into(),
            explicacao: format!("{}: {} ({} da receita).", top.contraparte, formatar_reais(top.valor), pct(top.participacao)),
        });
    }
    if m.a_receber_vencido.qtd > 0 {
        alertas.push(Alerta {
            severidade: if m.a_receber_vencido.valor > m.receita * 0.1 { Severidade::Alta } else { Severidade::Media },
            titulo: "Recebíveis vencidos".into(),
            detalhe: format!(
                "{} títulos a receber vencidos no fim do mês, somando {}.",
                m.a_receber_vencido.qtd,
                formatar_reais(m.a_receber_vencido.valor)
            ),
            acao_sugerida: "Acionar a cobrança e avaliar provisão para perdas.".into(),
        });
        perguntas.push("Os recebíveis vencidos já foram cobrados? Há previsão de recebimento?".into());
    }
    if m.a_pagar_vencido.qtd > 0 {
        alertas.push(Alerta {
            severidade: Severidade::Media,
            titulo: "Contas a pagar vencidas".into(),
            detalhe: format!(
                "{} títulos a pagar vencidos ({}).",
                m.a_pagar_vencido.qtd,
                formatar_reais(m.a_pagar_vencido.valor)
            ),
            acao_sugerida: "Confirmar se foram pagos e não baixados, ou renegociar para evitar multa e juros.".into(),
        });
    }
    let nvr = &m.notas_vs_receita;
    if nvr.notas_saida > 0.0 && nvr.diferenca.abs() >= 100.0 {
        alertas.push(Alerta {
            severidade: Severidade::Alta,
            titulo: "NF de saída diferente da receita lançada".into(),
            detalhe: format!(
                "Notas emitidas somam {} e a receita bruta lançada, {} (diferença de {}).",
                formatar_reais(nvr.notas_saida),
                formatar_reais(nvr.receita_lancada),
                formatar_reais(nvr.diferenca)
            ),
            acao_sugerida: "Conferir notas sem lançamento financeiro (ou receitas sem nota) antes da apuração dos impostos.".into(),
        });
        perguntas.push("Há notas fiscais emitidas neste mês que ainda não foram lançadas no financeiro?".into());
    }
    let q = &m.qualidade;
    if q.sem_categoria > 0 {
        pendencias.push(format!("Classificar {} lançamentos sem categoria.", q.sem_categoria));
    }
    if q.movimentos_nao_conciliados > 0 {
        pendencias.push(format!("Conciliar {} movimentos bancários sem lançamento.", q.movimentos_nao_conciliados));
        perguntas.push("Pode enviar os comprovantes dos movimentos bancários não identificados?".into());
    }
    if q.duplicidades_suspeitas > 0 {
        pendencias.push(if q.duplicidades_suspeitas == 1 {
            "Verificar 1 possível lançamento duplicado.".to_string()
        } else {
            format!("Verificar {} possíveis lançamentos duplicados.", q.duplicidades_suspeitas)
        });
    }
    if pendencias.is_empty() {
        pendencias.push("Nenhuma pendência de qualidade de dados identificada.".into());
    }
    Explicacao { resumo_executivo: resumo, destaques, alertas, perguntas_para_o_cliente: perguntas, pendencias }
}

const INSTRUCAO: &str = "Você é um analista contábil sênior. Escreva a explicação do fechamento mensal de um cliente do escritório \
para o CONTADOR, em português do Brasil. Use SOMENTE os números do JSON de métricas fornecido — não invente nem recalcule valores \
que não estejam lá. Você não faz contas: se uma diferença ou variação não estiver no JSON, descreva-a em palavras sem citar \
o número. Um verificador automático confere cada número do texto contra o JSON. Percentuais no JSON são frações (0.12 = 12%); escreva-os como 12,0%. Dinheiro como R$ 1.234,56. \
Seja acionável: destaque o que mudou e por quê importa, gere alertas com severidade (alta | media | baixa) e ação sugerida, \
perguntas objetivas para enviar ao cliente e pendências de dados a resolver (categorias, conciliação, duplicidades, NF x receita).";

async fn explicar_com_ia(
    uso: (&SqlitePool, i64),
    ia: &Ia,
    nome_cliente: &str,
    regime: &str,
    m: &MetricasFechamento,
    memoria: Option<&Memoria>,
    correcao: Option<&[String]>,
) -> Result<Explicacao, String> {
    let metricas = serde_json::to_string_pretty(m).map_err(|e| e.to_string())?;
    let mut pedido = format!(
        "{INSTRUCAO}\n\nCliente: {nome_cliente} (regime: {regime}).\nCompetência: {}.\n\nMétricas (JSON):\n{metricas}",
        m.competencia
    );
    if let Some(mem) = memoria {
        pedido.push_str(&secao_memoria(mem));
    }
    if let Some(numeros) = correcao {
        pedido.push_str(&format!(
            "\n\nATENÇÃO: numa versão anterior você citou números que não estão no JSON ({}). Não faça contas: use só os \
             números do JSON (arredondar para exibir é permitido) ou descreva sem o número.",
            numeros.join(", ")
        ));
    }
    let params = MessageCreateParams::new(ia.modelo.clone(), [BetaMessageParam::user(pedido)], 16000)
        .thinking(BetaThinkingConfigAdaptive::new())
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low))
        .add_beta(BETA_FALLBACK)
        .fallbacks(BetaFallbacksParam::Default);
    let resposta = ia.cliente.beta().messages().parse::<Explicacao>(params).await.map_err(|e| e.to_string())?;
    let origem = if correcao.is_some() { "fechamento_correcao" } else { "fechamento" };
    super::registrar_uso(uso.0, Some(uso.1), None, origem, &ia.modelo, &resposta.message.usage).await;
    resposta.parsed_output.map_err(|e| e.to_string())
}

/// Explicação da IA conferida: uma segunda tentativa se citar número sem origem;
/// se ainda assim não conferir, a explicação por regras (100% do motor) assume.
async fn explicar_conferido(
    uso: (&SqlitePool, i64),
    ia: &Ia,
    nome_cliente: &str,
    regime: &str,
    m: &MetricasFechamento,
    memoria: Option<&Memoria>,
) -> Result<Explicacao, String> {
    let primeira = explicar_com_ia(uso, ia, nome_cliente, regime, m, memoria, None).await?;
    let c = conferir_explicacao(&primeira, m);
    if c.ok() {
        return Ok(primeira);
    }
    let segunda = explicar_com_ia(uso, ia, nome_cliente, regime, m, memoria, Some(&c.nao_verificados)).await?;
    let c2 = conferir_explicacao(&segunda, m);
    if c2.ok() {
        Ok(segunda)
    } else {
        Err(format!("a explicação citou números sem origem no motor: {}", c2.nao_verificados.join(", ")))
    }
}

/// Gera (ou regera) o fechamento e grava. Um por cliente e competência.
pub async fn gerar(
    pool: &SqlitePool,
    ia: Option<&Ia>,
    cliente_id: i64,
    competencia: &str,
) -> Result<Fechamento, crate::api::ErroApi> {
    use crate::api::ErroApi;
    if dados::util::parse_competencia(competencia).is_none() {
        return Err(ErroApi::requisicao("competência inválida; use AAAA-MM"));
    }
    let cliente = dados::pipeline::obter_cliente(pool, cliente_id)
        .await?
        .ok_or_else(|| ErroApi::nao_encontrado("cliente não encontrado"))?;
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_optional(pool)
        .await?;
    if status.as_deref() == Some("revisado") {
        return Err(ErroApi {
            status: axum::http::StatusCode::CONFLICT,
            mensagem: "este fechamento já foi revisado; reabra-o antes de gerar de novo".into(),
        });
    }
    let metricas = dados::metricas::fechamento(pool, cliente_id, competencia).await?;
    let regime = cliente.regime_tributario.clone().unwrap_or_else(|| "não informado".into());
    let memoria = memoria_do_mes_anterior(pool, cliente_id, competencia).await?;
    let por_regras = || {
        let mut e = explicacao_por_regras(&cliente.nome, &metricas);
        if let Some(mem) = &memoria {
            aplicar_memoria(&mut e, mem);
        }
        e
    };

    let (explicacao, gerado_por) = match ia {
        Some(ia) => match explicar_conferido((pool, cliente_id), ia, &cliente.nome, &regime, &metricas, memoria.as_ref()).await {
            Ok(e) => (e, ia.modelo.clone()),
            Err(erro) => {
                tracing::warn!("explicação por IA falhou ({erro}); usando regras");
                (por_regras(), "regras".to_string())
            }
        },
        None => (por_regras(), "regras".to_string()),
    };
    let metricas_json = serde_json::to_value(&metricas).unwrap_or_default();
    let explicacao_json = serde_json::to_value(&explicacao).unwrap_or_default();
    let verificacao = conferir_explicacao(&explicacao, &metricas);
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO fechamentos (cliente_id, competencia, gerado_por, metricas, explicacao, verificacao) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (cliente_id, competencia) DO UPDATE SET gerado_por = excluded.gerado_por,
            gerado_em = datetime('now'), metricas = excluded.metricas, explicacao = excluded.explicacao,
            verificacao = excluded.verificacao
         RETURNING id",
    )
    .bind(cliente_id)
    .bind(competencia)
    .bind(&gerado_por)
    .bind(metricas_json.to_string())
    .bind(explicacao_json.to_string())
    .bind(serde_json::to_string(&verificacao).unwrap_or_default())
    .fetch_one(pool)
    .await?;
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
    Ok(linhas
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
        })
        .collect())
}

/// Marca o fechamento como revisado (congela) ou o reabre como rascunho.
pub async fn definir_revisao(
    pool: &SqlitePool,
    cliente_id: i64,
    competencia: &str,
    revisor: Option<(&str, Option<&str>)>,
) -> Result<Fechamento, crate::api::ErroApi> {
    let afetadas = match revisor {
        Some((nome, nota)) => sqlx::query(
            "UPDATE fechamentos SET status = 'revisado', revisado_por = ?, revisado_em = datetime('now'), nota_revisao = ?
             WHERE cliente_id = ? AND competencia = ?",
        )
        .bind(nome)
        .bind(nota.map(str::trim).filter(|n| !n.is_empty()))
        .bind(cliente_id)
        .bind(competencia)
        .execute(pool)
        .await?,
        None => sqlx::query(
            "UPDATE fechamentos SET status = 'rascunho', revisado_por = NULL, revisado_em = NULL, nota_revisao = NULL
             WHERE cliente_id = ? AND competencia = ?",
        )
        .bind(cliente_id)
        .bind(competencia)
        .execute(pool)
        .await?,
    };
    if afetadas.rows_affected() == 0 {
        return Err(crate::api::ErroApi::nao_encontrado("fechamento não encontrado; gere-o primeiro"));
    }
    Ok(listar(pool, cliente_id)
        .await?
        .into_iter()
        .find(|f| f.competencia == competencia)
        .expect("acabou de ser atualizado"))
}
