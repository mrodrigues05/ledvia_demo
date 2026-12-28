//! Agente do assistente: laço manual de ferramentas sobre a Messages API
//! (o SDK Rust não tem tool runner), transmitido ao front-end como SSE.

use anthropic::types::beta::messages::{
    BetaCacheControl, BetaContentBlock, BetaMessage, BetaEffortLevel, BetaFallbacksParam, BetaMessageParam, BetaOutputConfig,
    BetaStopReason, BetaTextBlockParam, BetaThinkingConfigAdaptive, BetaTool, BetaToolResultBlockParam, MessageCreateParams,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tokio::sync::mpsc;

use super::ferramentas::{
    self, AnalisarFpa, Calcular, CalcularFechamento, CompararNotas, ConsultarSql, EstimarDas, ListarFontes, ProporGerarFechamento, ProporIgnorarDuplicidade,
    CompararCnae, ExplicarVariacao, PreverCaixa, ProporPedidoAoCliente, ProporReclassificacao, SimularCenario, VerificarQualidade,
};
use super::regras::{self, Conversa, Revisao};
use super::verificador::{self, Conferencia, Referencias};
use super::{BETA_FALLBACK, Escopo, Ia, limpar_antes_do_fallback, prompt::PROMPT_SISTEMA};

const MAX_ITERACOES: usize = 10;

#[derive(Debug, Clone, Deserialize)]
pub struct MensagemChat {
    pub role: String,
    pub content: String,
}

/// Evento SSE: nome (`passo`, `resposta`, `erro`, `fim`) + dados JSON.
#[derive(Debug, Clone)]
pub struct Evento {
    pub nome: &'static str,
    pub dados: Value,
}

pub fn evento(nome: &'static str, dados: Value) -> Evento {
    Evento { nome, dados }
}

/// Ferramentas que só PROPÕEM (gravam uma proposta pendente); para usuários do escritório.
fn ferramentas_de_proposta() -> Vec<BetaTool> {
    const AVISO: &str = " Não executa nada: grava uma proposta que o contador aprova ou recusa na tela. Use quando o usuário pedir \
                         a ação ou quando os dados mostrarem claramente que ela é necessária; antes, confira os ids com consultar_sql.";
    vec![
        BetaTool::strict_for_type::<ProporReclassificacao>("propor_reclassificacao")
            .description(format!("Propõe mover uma conta (categoria) do cliente para outro grupo da DRE.{AVISO}")),
        BetaTool::strict_for_type::<ProporPedidoAoCliente>("propor_pedido_ao_cliente")
            .description(format!("Propõe um pedido de pendência ao cliente (documentos, explicações). Fica em rascunho.{AVISO}")),
        BetaTool::strict_for_type::<ProporIgnorarDuplicidade>("propor_ignorar_duplicidade")
            .description(format!("Propõe tirar dos cálculos um lançamento duplicado de outro (reversível).{AVISO}")),
        BetaTool::strict_for_type::<ProporGerarFechamento>("propor_gerar_fechamento")
            .description(format!("Propõe gerar o rascunho do fechamento de um mês.{AVISO}")),
    ]
}

pub(crate) fn ferramentas_disponiveis() -> Vec<BetaTool> {
    vec![
        BetaTool::strict_for_type::<ConsultarSql>("consultar_sql").description(
            "Executa UMA consulta SQL somente leitura (SELECT/WITH, dialeto SQLite) nas tabelas e views do dicionário de dados \
             e devolve colunas e linhas (máx. 200). Na conversa de um cliente, o filtro por cliente é aplicado automaticamente.",
        ),
        BetaTool::strict_for_type::<CalcularFechamento>("calcular_fechamento").description(
            "Calcula as métricas oficiais e determinísticas do fechamento mensal de um cliente: DRE por grupo com mês anterior e \
             variação, resultado e margem, caixa, vencidos a receber/pagar no fim do mês, maiores despesas, concentração de receita, \
             NF de saída x receita lançada e indicadores de qualidade. Percentuais em fração (0.12 = 12%).",
        ),
        BetaTool::strict_for_type::<AnalisarFpa>("analisar_fpa").description(
            "Leitura de FP&A determinística de um cliente para um mês: orçado x realizado por grupo da DRE (orçamento carregado ou, \
             sem ele, média dos 3 meses anteriores), desvios favoráveis/desfavoráveis, projeção de receita, despesa, resultado e caixa \
             para os 3 meses seguintes (com faixa de incerteza), ponto de equilíbrio, margens, prazos médios, runway e insights. \
             Percentuais em fração (0.12 = 12%).",
        ),
        BetaTool::strict_for_type::<Calcular>("calcular").description(
            "Calculadora do motor. Você não faz contas: toda soma, diferença, divisão, média, variação ou participação que não veio \
             pronta de outra ferramenta deve ser enviada aqui, com os números copiados dos resultados (ponto decimal, sem separador \
             de milhar). Devolve o valor de cada conta, calculado em Rust.",
        ),
        BetaTool::strict_for_type::<PreverCaixa>("prever_caixa").description(
            "Caixa das próximas 13 semanas, calculado pelo motor: saldo de partida do extrato, títulos a receber (com o atraso \
             típico de cada cliente) e a pagar, contas mensais e frequentes do histórico. Devolve entradas, saídas e saldo por \
             semana, a falta no pior momento, recebíveis duvidosos, alavancas e as premissas. Use para 'vai faltar caixa?', \
             'previsão de caixa', capital de giro; cite os números como vieram e explique as premissas.",
        ),
        BetaTool::strict_for_type::<CompararCnae>("comparar_cnae").description(
            "Compara a empresa com empresas do mesmo CNAE nos últimos 12 meses, calculado pelo motor: margem bruta, despesas \
             operacionais, despesas financeiras e margem líquida sobre a receita, contra a mediana e os quartis do grupo, e quanto \
             a empresa ganharia por mês se estivesse na mediana. Nenhuma empresa do grupo é identificada. Use para 'estou gastando \
             muito?', 'como estou frente ao mercado/concorrentes', 'margem normal do setor'; cite os números como vieram, diga \
             o tamanho do grupo e lembre que é comparação, não meta. Sem CNAE informado, peça ao escritório para cadastrar.",
        ),
        BetaTool::strict_for_type::<ExplicarVariacao>("explicar_variacao").description(
            "Por que o resultado mudou do mês anterior para este: a variação decomposta em causas, em reais, calculadas pelo \
             motor (número de vendas e valor médio por venda só quando a receita vem venda a venda; receita lançada por semana, \
             quinzena ou mês aparece só como receita maior ou menor, e então não fale em valor por venda; clientes que mais pesaram; custos que acompanharam a receita e o que \
             saiu da proporção; contas de despesa e receita que mais mexeram). A soma das causas é igual à variação, ao centavo. \
             Para o escritório traz também a memória do escritório: anotações do contador sobre o mês (fatos confirmados, \
             como 'troca do forno, não se repete'), as anotações anteriores das mesmas contas e o resultado sem o que não se \
             repete (sem_nao_recorrentes). Use as anotações como contexto e cite-as; não invente motivo que não esteja nelas. \
             Use sempre que o usuário perguntar por que algo subiu ou caiu; explique as causas e sugira o que fazer.",
        ),
        BetaTool::strict_for_type::<VerificarQualidade>("verificar_qualidade").description(
            "Lista problemas de qualidade dos dados: lançamentos sem categoria, movimentos bancários não conciliados, duplicidades \
             suspeitas, títulos quitados sem conta bancária e títulos vencidos, com quantidades, valores e exemplos.",
        ),
        BetaTool::strict_for_type::<ListarFontes>("listar_fontes").description(
            "Lista as fontes de dados conectadas (ERPs, planilhas, extratos, NF-e), status, última ingestão e volume em cada camada.",
        ),
        BetaTool::strict_for_type::<CompararNotas>("comparar_notas").description(
            "Notas fiscais x receita lançada no mês, ligadas nota a nota em código: notas emitidas sem receita, receita sem nota, \
             receita de nota cancelada, valores diferentes e a conta que explica a diferença (valores em centavos). Use quando \
             perguntarem sobre notas, faturamento que falta ou diferença entre notas e receita; não refaça a comparação por SQL.",
        ),
        BetaTool::strict_for_type::<EstimarDas>("estimar_das").description(
            "Estimativa determinística do DAS do Simples Nacional (LC 155/2016) de um mês: RBT12 (12 meses anteriores; de 01/2027 em diante, os 12 anteriores ao mês anterior), faixa, \
             alíquota nominal, parcela a deduzir, alíquota efetiva, fator R (Anexo III x V) e a conta passo a passo, com avisos. \
             É estimativa gerencial a partir da receita lançada, não substitui o PGDAS-D. Quando há notas com itens, \
             `receitas_separadas` traz (em centavos) o que as notas mostram já recolhido antes (ICMS-ST, PIS/Cofins monofásicos, \
             ISS retido), o DAS com as receitas separadas e quanto pode ter sido pago a mais: diga sempre que precisa ser \
             conferido no PGDAS-D por um contador.",
        ),
        BetaTool::strict_for_type::<SimularCenario>("simular_cenario").description(
            "Simulação \"e se\" calculada pelo motor sobre a DRE real do mês: variação de receita (custos variáveis acompanham por \
             padrão) e ajustes por grupo, devolvendo DRE base x simulada, resultado, margem, ponto de equilíbrio e DAS base x simulado. \
             Use sempre que o usuário perguntar o que acontece se algo mudar; nunca projete de cabeça.",
        ),
    ]
}

/// Contexto anexado à primeira mensagem do usuário (fora do prompt de sistema,
/// que fica estável para o cache).
async fn contexto_conversa(pool: &SqlitePool, escopo: &Escopo) -> String {
    let hoje = chrono::Local::now().date_naive();
    match escopo.cliente {
        Some(id) => {
            let cli = dados::pipeline::obter_cliente(pool, id).await.ok().flatten();
            let ultima = dados::metricas::ultima_competencia(pool, id).await.ok().flatten();
            match cli {
                Some(c) => format!(
                    "[Contexto] Conversa sobre o cliente id={} \"{}\" (CNPJ {}, regime {}, segmento {}). \
                     Último mês com dados: {}. Data de hoje: {}.",
                    c.id,
                    c.nome,
                    c.cnpj.unwrap_or_else(|| "-".into()),
                    c.regime_tributario.unwrap_or_else(|| "-".into()),
                    c.segmento.unwrap_or_else(|| "-".into()),
                    ultima.unwrap_or_else(|| "nenhum".into()),
                    hoje
                ),
                None => format!("[Contexto] Cliente id={id} não encontrado. Data de hoje: {hoje}."),
            }
        }
        None => {
            let clientes: Vec<_> = dados::pipeline::listar_clientes(pool)
                .await
                .unwrap_or_default()
                .into_iter()
                .filter(|c| escopo.permitidos.contains(&c.id))
                .collect();
            let lista: Vec<String> = clientes.iter().map(|c| format!("id={} {}", c.id, c.nome)).collect();
            format!(
                "[Contexto] Conversa do escritório todo (sem cliente selecionado). Clientes: {}. Data de hoje: {hoje}.",
                if lista.is_empty() { "nenhum cadastrado".into() } else { lista.join("; ") }
            )
        }
    }
}

async fn registrar_conversa(pool: &SqlitePool, cliente_id: Option<i64>, pergunta: &str, modelo: &str) -> Option<i64> {
    sqlx::query_scalar("INSERT INTO conversas (cliente_id, pergunta, modelo) VALUES (?, ?, ?) RETURNING id")
        .bind(cliente_id)
        .bind(pergunta)
        .bind(modelo)
        .fetch_one(pool)
        .await
        .map_err(|e| tracing::warn!("auditoria: {e}"))
        .ok()
}

async fn finalizar_conversa(pool: &SqlitePool, conversa: Option<i64>, resposta: Option<&str>, erro: Option<&str>) {
    finalizar_conversa_verificada(pool, conversa, resposta, erro, None).await
}

async fn finalizar_conversa_verificada(
    pool: &SqlitePool,
    conversa: Option<i64>,
    resposta: Option<&str>,
    erro: Option<&str>,
    verificacao: Option<&Revisao>,
) {
    if let Some(id) = conversa {
        let _ = sqlx::query("UPDATE conversas SET resposta = ?, erro = ?, verificacao = ?, finalizada_em = datetime('now') WHERE id = ?")
            .bind(resposta)
            .bind(erro)
            .bind(verificacao.and_then(|v| serde_json::to_string(v).ok()))
            .bind(id)
            .execute(pool)
            .await;
    }
}

/// Resposta escrita pelo motor: recebe os mesmos avisos de contexto da IA (mês em prévia).
async fn rotular(pool: &SqlitePool, escopo: &Escopo, pergunta: &str, competencia: Option<&str>, texto: &str, numeros: Conferencia) -> Revisao {
    let mut c = Conversa::nova(pool, escopo).await;
    c.ctx.pergunta(pergunta);
    c.ctx.meses_consultados.extend(competencia.map(str::to_string));
    regras::rotular(texto, numeros, &c.ctx)
}

/// Sem IA: "por que o resultado mudou?" respondido pelo motor (`motor::causas`).
async fn resposta_por_que(pool: &SqlitePool, escopo: &Escopo, cliente_id: i64, pergunta: &str, tx: &mpsc::Sender<Evento>) -> bool {
    let inicio = std::time::Instant::now();
    let Ok(padrao) = dados::metricas::competencia_padrao(pool, cliente_id).await else { return false };
    let Some(comp) = motor::respostas::entender_por_que(pergunta, &padrao) else { return false };
    let Ok(Some(p)) = dados::causas::por_que_mudou(pool, cliente_id, &comp).await else { return false };
    let (texto, calculados) = motor::respostas::responder_por_que(&p);
    let mut refs = Referencias::default();
    refs.adicionar_json(&serde_json::to_string(&p).unwrap_or_default());
    refs.adicionar_json(&serde_json::to_string(&calculados).unwrap_or_default());
    let r = rotular(pool, escopo, pergunta, Some(&comp), &texto, verificador::conferir(&texto, &refs)).await;
    let conversa = registrar_conversa(pool, Some(cliente_id), pergunta, "motor").await;
    finalizar_conversa_verificada(pool, conversa, Some(&r.texto), None, Some(&r)).await;
    let ms = inicio.elapsed().as_millis();
    let _ = tx
        .send(evento(
            "passo",
            json!({"ferramenta": "explicar_variacao", "entrada": {"competencia": comp}, "resumo": format!("sem IA, em {ms} ms"),
                   "colunas": ["causa", "efeito no resultado"], "linhas": p.causas.iter().map(|c| json!([c.titulo, c.efeito])).collect::<Vec<_>>()}),
        ))
        .await;
    let _ = tx.send(evento("verificacao", serde_json::to_value(&r).unwrap_or_default())).await;
    let _ = tx.send(evento("resposta", json!({"texto": r.texto, "origem": "motor", "ms": ms}))).await;
    true
}

/// Sem IA: "vai faltar caixa?" respondido pelo motor (`motor::caixa`).
async fn resposta_caixa(pool: &SqlitePool, escopo: &Escopo, cliente_id: i64, pergunta: &str, tx: &mpsc::Sender<Evento>) -> bool {
    let inicio = std::time::Instant::now();
    if !motor::respostas::entender_caixa(pergunta) {
        return false;
    }
    let Ok(Some(p)) = dados::caixa::previsao(pool, cliente_id).await else { return false };
    let (texto, calculados) = motor::respostas::responder_caixa(&p);
    let mut refs = Referencias::default();
    refs.adicionar_json(&serde_json::to_string(&p).unwrap_or_default());
    refs.adicionar_json(&serde_json::to_string(&calculados).unwrap_or_default());
    let r = rotular(pool, escopo, pergunta, None, &texto, verificador::conferir(&texto, &refs)).await;
    let conversa = registrar_conversa(pool, Some(cliente_id), pergunta, "motor").await;
    finalizar_conversa_verificada(pool, conversa, Some(&r.texto), None, Some(&r)).await;
    let ms = inicio.elapsed().as_millis();
    let _ = tx
        .send(evento(
            "passo",
            json!({"ferramenta": "prever_caixa", "entrada": {}, "resumo": format!("sem IA, em {ms} ms"),
                   "colunas": ["semana", "entradas", "saídas", "saldo no fim"],
                   "linhas": p.semanas.iter().map(|w| json!([w.inicio, w.entradas, w.saidas, w.saldo_final])).collect::<Vec<_>>()}),
        ))
        .await;
    let _ = tx.send(evento("verificacao", serde_json::to_value(&r).unwrap_or_default())).await;
    let _ = tx.send(evento("resposta", json!({"texto": r.texto, "origem": "motor", "ms": ms}))).await;
    true
}

/// O passo que mostra ao contador que a conferência achou uma regra quebrada.
fn passo_da_conferencia(r: &Revisao, desfecho: &str) -> Value {
    let nomes: Vec<&str> = r.regras.iter().map(|q| q.nome).collect();
    json!({"ferramenta": "conferir_resposta", "entrada": {}, "resumo": format!("regra quebrada: {}; {desfecho}", nomes.join(", "))})
}

/// Chama a IA transmitindo o texto enquanto ele é escrito (evento `parcial`).
/// O texto sai por frase inteira, já conferida: a conferência leva milissegundos e
/// um número sem origem nem chega a aparecer. Na primeira frase que quebra uma
/// regra a transmissão para, e a resposta completa decide (corrigir ou segurar).
/// Continua rascunho: a tela o troca pela `resposta`, e um `passo` o descarta.
async fn transmitir(ia: &Ia, params: &MessageCreateParams, ctx: &regras::Contexto, tx: &mpsc::Sender<Evento>) -> Result<BetaMessage, String> {
    let mut fluxo = ia.cliente.beta().messages().create_stream(params).accumulate().await.map_err(|e| e.to_string())?;
    let (mut texto, mut mostrado, mut parou) = (String::new(), 0, false);
    // a frase nova é conferida desde o começo da linha dela
    let liberado = |texto: &str, de: usize, ate: usize| {
        let linha = texto[..de].rfind('\n').map_or(0, |p| p + 1);
        regras::pode_mostrar(&texto[linha..ate], ctx)
    };
    while let Some(ev) = fluxo.try_next().await.map_err(|e| e.to_string())? {
        let Some(t) = ev.text_delta().filter(|t| !t.is_empty() && !parou) else { continue };
        texto.push_str(t);
        let fim = mostrado + regras::fim_da_ultima_frase(&texto[mostrado..]);
        if fim == mostrado {
            continue;
        }
        if liberado(&texto, mostrado, fim) {
            let _ = tx.send(evento("parcial", json!({"texto": &texto[mostrado..fim]}))).await;
            mostrado = fim;
        } else {
            parou = true;
        }
    }
    if !parou && mostrado < texto.len() && liberado(&texto, mostrado, texto.len()) {
        let _ = tx.send(evento("parcial", json!({"texto": &texto[mostrado..]}))).await;
    }
    fluxo.final_message().await.map_err(|e| e.to_string())
}

/// Responde pelo motor, sem IA, quando a pergunta pede um indicador de um mês
/// (`motor::respostas`). Devolve `false` para seguir com a IA.
async fn resposta_direta(pool: &SqlitePool, escopo: &Escopo, cliente_id: i64, pergunta: &str, tx: &mpsc::Sender<Evento>) -> bool {
    let inicio = std::time::Instant::now();
    let Ok(padrao) = dados::metricas::competencia_padrao(pool, cliente_id).await else { return false };
    let Some(p) = motor::respostas::entender(pergunta, &padrao) else { return false };
    let Ok(m) = dados::metricas::fechamento(pool, cliente_id, &p.competencia).await else { return false };
    let anterior = match dados::util::somar_meses(&p.competencia, -1) {
        Some(c) => dados::metricas::fechamento(pool, cliente_id, &c).await.ok(),
        None => None,
    };
    let r = motor::respostas::responder(&p, &m, anterior.as_ref());
    let mut refs = Referencias::default();
    refs.adicionar_json(&serde_json::to_string(&m).unwrap_or_default());
    if let Some(a) = &anterior {
        refs.adicionar_json(&serde_json::to_string(a).unwrap_or_default());
    }
    refs.adicionar_json(&serde_json::to_string(&r.calculados).unwrap_or_default());
    let r = rotular(pool, escopo, pergunta, Some(&p.competencia), &r.texto, verificador::conferir(&r.texto, &refs)).await;
    let conversa = registrar_conversa(pool, Some(cliente_id), pergunta, "motor").await;
    finalizar_conversa_verificada(pool, conversa, Some(&r.texto), None, Some(&r)).await;
    let ms = inicio.elapsed().as_millis();
    let _ = tx
        .send(evento(
            "passo",
            json!({"ferramenta": "resposta_direta", "entrada": {"indicador": p.indicador, "competencia": p.competencia}, "resumo": format!("sem IA, em {ms} ms")}),
        ))
        .await;
    let _ = tx.send(evento("verificacao", serde_json::to_value(&r).unwrap_or_default())).await;
    let _ = tx.send(evento("resposta", json!({"texto": r.texto, "origem": "motor", "ms": ms}))).await;
    true
}

/// Executa o agente e envia os eventos no canal. Sempre termina com `fim`.
pub async fn conversar(
    ia: Option<Ia>,
    pool: SqlitePool,
    pool_leitura: SqlitePool,
    escopo: Escopo,
    mensagens: Vec<MensagemChat>,
    tx: mpsc::Sender<Evento>,
) {
    let resultado = conversar_interno(ia, &pool, &pool_leitura, &escopo, mensagens, &tx).await;
    if let Err(msg) = resultado {
        let _ = tx.send(evento("erro", json!({"mensagem": msg}))).await;
    }
    let _ = tx.send(evento("fim", json!({}))).await;
}

async fn conversar_interno(
    ia: Option<Ia>,
    pool: &SqlitePool,
    pool_leitura: &SqlitePool,
    escopo: &Escopo,
    mensagens: Vec<MensagemChat>,
    tx: &mpsc::Sender<Evento>,
) -> Result<(), String> {
    let mensagens: Vec<MensagemChat> = mensagens.into_iter().filter(|m| !m.content.trim().is_empty()).collect();
    let Some(ultima) = mensagens.last().filter(|m| m.role == "user") else {
        return Err("envie ao menos uma mensagem do usuário (a última deve ser do usuário)".into());
    };
    let pergunta = ultima.content.clone();
    // pergunta direta sobre um número do mês: o motor responde na hora, sem IA
    if let Some(id) = escopo.cliente
        && resposta_direta(pool, escopo, id, &pergunta, tx).await
    {
        return Ok(());
    }
    let Some(ia) = ia else {
        // sem IA, o motor ainda explica "por que o resultado mudou" com as causas
        if let Some(id) = escopo.cliente
            && (resposta_por_que(pool, escopo, id, &pergunta, tx).await || resposta_caixa(pool, escopo, id, &pergunta, tx).await)
        {
            return Ok(());
        }
        return Err("O assistente de IA não está configurado. Defina a variável de ambiente ANTHROPIC_API_KEY \
                    (ou faça login com `ant auth login`) e reinicie o back-end. Sem IA, o motor responde \
                    perguntas diretas como \"qual foi a receita de outubro?\"; painel, fontes e fechamento \
                    continuam funcionando."
            .into());
    };
    let conversa = registrar_conversa(pool, escopo.cliente, &pergunta, &ia.modelo).await;

    let contexto = contexto_conversa(pool, escopo).await;
    // o que a IA pode citar: o que as ferramentas devolverem, o que o usuário disse e o
    // que já foi respondido (e conferido) nesta conversa
    let mut conferida = Conversa::nova(pool, escopo).await;
    for m in &mensagens {
        if m.role == "user" { conferida.ctx.pergunta(&m.content) } else { conferida.ctx.resposta_anterior(&m.content) }
    }
    let mut revisou = false;
    let mut historico: Vec<BetaMessageParam> = Vec::new();
    for (i, m) in mensagens.iter().enumerate() {
        let texto = if i == 0 { format!("{contexto}\n\n{}", m.content) } else { m.content.clone() };
        historico.push(if m.role == "assistant" { BetaMessageParam::assistant(texto) } else { BetaMessageParam::user(texto) });
    }

    let sistema = BetaTextBlockParam::new(PROMPT_SISTEMA.as_str()).cache_control(BetaCacheControl::ephemeral());
    let mut params = MessageCreateParams::new(ia.modelo.clone(), historico, 16000)
        .system(vec![sistema])
        // cache do histórico: a cada passo de ferramenta o pedido repete toda a conversa;
        // com a marca no último bloco, o servidor relê o que já viu (mais rápido e mais barato)
        .cache_control(BetaCacheControl::ephemeral())
        .thinking(BetaThinkingConfigAdaptive::new())
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Medium))
        .add_beta(BETA_FALLBACK)
        .fallbacks(BetaFallbacksParam::Default);
    for f in ferramentas_disponiveis() {
        params = params.add_tool(f);
    }
    // propostas: só para o escritório (o acesso de cliente não vê essas ferramentas)
    let mut escopo = escopo.clone();
    if let Some(p) = escopo.proponente.as_mut() {
        p.referencia = conversa.map(|c| format!("conversa:{c}"));
        for f in ferramentas_de_proposta() {
            params = params.add_tool(f);
        }
    }
    let escopo = &escopo;

    let chamada = super::Chamada {
        origem: "chat",
        cliente: escopo.cliente,
        cliente_ref: escopo.permitidos.first().copied(),
        escritorio: None,
        referencia: conversa.map(|c| format!("conversa:{c}")),
    };
    for _ in 0..MAX_ITERACOES {
        let inicio = std::time::Instant::now();
        let mut resposta = match transmitir(&ia, &params, &conferida.ctx, tx).await {
            Ok(r) => r,
            Err(e) => {
                let msg = format!("Falha ao chamar a IA: {e}");
                tracing::error!("{msg}");
                super::registrar(pool, &chamada, &ia.modelo, inicio, super::Desfecho { erro: Some(e.clone()), ..Default::default() }).await;
                finalizar_conversa(pool, conversa, None, Some(&msg)).await;
                return Err(msg);
            }
        };
        let desfecho = super::Desfecho {
            usage: Some(&resposta.usage),
            parada: resposta.stop_reason.as_ref().and_then(super::nome_parada),
            ferramentas: resposta.tool_uses().map(|t| t.name.clone()).collect(),
            erro: None,
        };
        let registro = super::registrar(pool, &chamada, &ia.modelo, inicio, desfecho).await;
        limpar_antes_do_fallback(&mut resposta);
        // a API rejeita blocos de texto vazios numa requisição
        resposta.content.retain(|b| !matches!(b, BetaContentBlock::Text(t) if t.text.is_empty()));

        match &resposta.stop_reason {
            Some(BetaStopReason::ToolUse) => {
                let chamadas: Vec<_> = resposta.tool_uses().cloned().collect();
                let mut resultados: Vec<BetaToolResultBlockParam> = Vec::new();
                for chamada in chamadas {
                    let ex = ferramentas::executar(pool, pool_leitura, escopo, &chamada.name, &chamada.input).await;
                    if let Some(c) = conversa {
                        let _ = sqlx::query(
                            "INSERT INTO perguntas (conversa_id, ferramenta, entrada, sql_executado, resumo, erro) VALUES (?, ?, ?, ?, ?, ?)",
                        )
                        .bind(c)
                        .bind(&chamada.name)
                        .bind(chamada.input.to_string())
                        .bind(&ex.sql_executado)
                        .bind(&ex.resumo)
                        .bind(ex.erro.then_some(&ex.para_modelo))
                        .execute(pool)
                        .await;
                    }
                    conferida.ferramenta(&chamada.name, &chamada.input, &ex.para_modelo, ex.erro);
                    let _ = tx.send(evento("passo", ex.passo.clone())).await;
                    resultados.push(if ex.erro { chamada.error_result(ex.para_modelo) } else { chamada.result(ex.para_modelo) });
                }
                params = params.add_message(resposta).add_message(BetaMessageParam::user(resultados));
            }
            Some(BetaStopReason::PauseTurn) => params = params.add_message(resposta),
            Some(BetaStopReason::EndTurn) | Some(BetaStopReason::StopSequence) => {
                let texto = resposta.text();
                let mut r = regras::revisar(&texto, &conferida.ctx);
                regras::marcar(pool, registro, &r.regras).await;
                if r.refazer() && !revisou {
                    // Uma chance de corrigir: a resposta quebrou uma regra (`motor::regras_ia`).
                    revisou = true;
                    let _ = tx.send(evento("passo", passo_da_conferencia(&r, "pedindo correção"))).await;
                    let aviso = regras::pedido_de_correcao(&r.regras);
                    params = params.add_message(resposta).add_message(BetaMessageParam::user(aviso));
                    continue;
                }
                if r.refazer() {
                    // Quebrou de novo: não chega ao contador. Fica no registro e a tela diz por quê.
                    r.segurada = true;
                    r.texto = regras::texto_segurado(&r.regras);
                    let _ = tx.send(evento("passo", passo_da_conferencia(&r, "resposta da IA segurada"))).await;
                    finalizar_conversa_verificada(pool, conversa, Some(&r.texto), None, Some(&r)).await;
                    if let Some(id) = escopo.cliente
                        && (resposta_por_que(pool, escopo, id, &pergunta, tx).await || resposta_caixa(pool, escopo, id, &pergunta, tx).await)
                    {
                        return Ok(());
                    }
                } else {
                    finalizar_conversa_verificada(pool, conversa, Some(&r.texto), None, Some(&r)).await;
                }
                let _ = tx.send(evento("verificacao", serde_json::to_value(&r).unwrap_or_default())).await;
                let _ = tx.send(evento("resposta", json!({"texto": r.texto}))).await;
                return Ok(());
            }
            Some(BetaStopReason::Refusal) => {
                let msg = "A IA não pôde responder a esta pergunta. Reformule com foco nos dados contábeis do cliente.";
                finalizar_conversa(pool, conversa, None, Some(msg)).await;
                return Err(msg.into());
            }
            Some(BetaStopReason::MaxTokens) => {
                let msg = "A resposta ficou longa demais e foi interrompida. Tente uma pergunta mais específica.";
                finalizar_conversa(pool, conversa, None, Some(msg)).await;
                return Err(msg.into());
            }
            outro => {
                let msg = format!("A IA parou de forma inesperada ({outro:?}).");
                finalizar_conversa(pool, conversa, None, Some(&msg)).await;
                return Err(msg);
            }
        }
    }
    let msg = format!("O agente não chegou a uma resposta em {MAX_ITERACOES} passos. Tente dividir a pergunta.");
    finalizar_conversa(pool, conversa, None, Some(&msg)).await;
    Err(msg)
}
