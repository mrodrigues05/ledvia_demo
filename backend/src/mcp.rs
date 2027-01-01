//! Ledvia como servidor MCP (Model Context Protocol, transporte Streamable HTTP).
//!
//! `POST /mcp` recebe JSON-RPC 2.0 e responde em JSON. O Claude Code (ou outro
//! cliente MCP) passa a usar as mesmas ferramentas do assistente da Ledvia,
//! e as contas continuam no motor: a IA do outro lado lê os números, não os
//! calcula. Só leitura nesta versão (as ferramentas `propor_*` ficam de fora).
//! Autenticação: `Authorization: Bearer ldv_…` (chave pessoal, ver `tokens_api`).

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::AppEstado;
use crate::acesso::{self, Usuario};
use crate::api::ErroApi;
use crate::ia;

/// Versões do protocolo aceitas (a primeira é a preferida).
const VERSOES: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCOES: &str = "Ledvia: dados contábeis e financeiros dos clientes de um escritório de contabilidade brasileiro. \
Todo número que estas ferramentas devolvem foi calculado em código pelo motor da Ledvia, com a conta à mostra: \
cite os valores como vieram e não refaça contas de cabeça; para qualquer soma, diferença, média ou percentual que \
não veio pronto, use a ferramenta `calcular`. Quando o resultado trouxer `aviso_previa`, o mês ainda não foi aprovado \
pelo contador: diga que é prévia ao citar os números. Comece por `listar_clientes` para saber os ids. Percentuais vêm em \
fração (0.12 = 12%). Valores em reais.";

fn titulo(nome: &str) -> &'static str {
    match nome {
        "listar_clientes" => "Clientes da carteira",
        "consultar_sql" => "Consulta SQL (somente leitura)",
        "calcular_fechamento" => "Métricas do fechamento mensal",
        "analisar_fpa" => "FP&A: orçado x realizado e projeção",
        "calcular" => "Calculadora do motor",
        "prever_caixa" => "Caixa das próximas 13 semanas",
        "explicar_variacao" => "Por que o resultado mudou",
        "verificar_qualidade" => "Qualidade dos dados",
        "listar_fontes" => "Fontes de dados conectadas",
        "comparar_notas" => "Notas fiscais x receita",
        "estimar_das" => "Estimativa do DAS (Simples Nacional)",
        "simular_cenario" => "Simulação \"e se\"",
        "comparar_cnae" => "Comparação com empresas do mesmo CNAE",
        _ => "Ferramenta da Ledvia",
    }
}

/// As ferramentas do servidor: `listar_clientes` + as de leitura do assistente.
pub fn ferramentas() -> Vec<Value> {
    let anotar = |nome: &str| json!({"title": titulo(nome), "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false});
    let mut lista = vec![json!({
        "name": "listar_clientes",
        "title": titulo("listar_clientes"),
        "description": "Lista os clientes (empresas) que você pode consultar, com id, nome, CNPJ, regime tributário, segmento e \
                        o último mês com dados. Use os ids nas outras ferramentas (cliente_id).",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
        "annotations": anotar("listar_clientes"),
    })];
    for f in ia::agente::ferramentas_disponiveis() {
        let v = serde_json::to_value(&f).unwrap_or_default();
        let Some(nome) = v["name"].as_str() else { continue };
        lista.push(json!({
            "name": nome,
            "title": titulo(nome),
            "description": v["description"],
            "inputSchema": v["input_schema"],
            "annotations": anotar(nome),
        }));
    }
    lista
}

fn rpc_ok(id: Value, resultado: Value) -> Response {
    Json(json!({"jsonrpc": "2.0", "id": id, "result": resultado})).into_response()
}

fn rpc_erro(status: StatusCode, id: Value, codigo: i64, mensagem: &str) -> Response {
    (status, Json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": codigo, "message": mensagem}}))).into_response()
}

fn nao_autorizado(mensagem: &str) -> Response {
    let mut r = (StatusCode::UNAUTHORIZED, Json(json!({"erro": mensagem}))).into_response();
    r.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer realm=\"ledvia\""));
    r
}

/// Proteção contra DNS rebinding: com cabeçalho Origin, o host tem de ser o do pedido.
fn origem_ok(h: &HeaderMap) -> bool {
    let Some(origem) = h.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else { return true };
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    let sem_esquema = origem.split_once("://").map_or(origem, |(_, r)| r);
    !host.is_empty() && sem_esquema.trim_end_matches('/') == host
}

/// GET/DELETE /mcp: este servidor não abre fluxo SSE nem guarda sessão.
pub async fn sem_fluxo() -> Response {
    let mut r = (StatusCode::METHOD_NOT_ALLOWED, Json(json!({"erro": "use POST com JSON-RPC"}))).into_response();
    r.headers_mut().insert(header::ALLOW, HeaderValue::from_static("POST"));
    r
}

/// POST /mcp
pub async fn receber(State(e): State<AppEstado>, cab: HeaderMap, corpo: Bytes) -> Response {
    if !origem_ok(&cab) {
        return (StatusCode::FORBIDDEN, Json(json!({"erro": "origem não permitida"}))).into_response();
    }
    let auth = cab.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    let Some(chave) = crate::tokens_api::chave_do_cabecalho(auth) else {
        return nao_autorizado("envie Authorization: Bearer ldv_… (crie a chave em Minha conta)");
    };
    let u = match acesso::usuario_do_token_api(&e.pool, &chave).await {
        Ok(Some(u)) => u,
        Ok(None) => return nao_autorizado("chave inválida, revogada ou vencida; crie outra em Minha conta"),
        Err(err) => return ErroApi::from(err).into_response(),
    };
    if u.e_socio() && !u.segundo_fator && crate::contas::exigir_2fa_socio() {
        return (StatusCode::FORBIDDEN, Json(json!({"erro": "ative o segundo fator para usar chaves de acesso"}))).into_response();
    }
    let Ok(msg) = serde_json::from_slice::<Value>(&corpo) else {
        return rpc_erro(StatusCode::BAD_REQUEST, Value::Null, -32700, "JSON inválido");
    };
    if !msg.is_object() {
        return rpc_erro(StatusCode::BAD_REQUEST, Value::Null, -32600, "envie uma mensagem JSON-RPC por pedido (sem lotes)");
    }
    let metodo = msg.get("method").and_then(Value::as_str);
    let id = msg.get("id").cloned().filter(|i| !i.is_null());
    let (Some(metodo), Some(id)) = (metodo, id) else {
        // notificações (sem id) e respostas do cliente: aceitas, sem corpo
        if metodo.is_some() || msg.get("result").is_some() || msg.get("error").is_some() {
            return StatusCode::ACCEPTED.into_response();
        }
        return rpc_erro(StatusCode::BAD_REQUEST, Value::Null, -32600, "pedido JSON-RPC inválido");
    };
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    match metodo {
        "initialize" => rpc_ok(id, inicializar(&params)),
        "ping" => rpc_ok(id, json!({})),
        "tools/list" => rpc_ok(id, json!({"tools": ferramentas()})),
        "tools/call" => match chamar_ferramenta(&e, &u, &params).await {
            Ok(r) => rpc_ok(id, r),
            Err(m) => rpc_erro(StatusCode::OK, id, -32602, &m),
        },
        outro => rpc_erro(StatusCode::OK, id, -32601, &format!("método não suportado: {outro}")),
    }
}

fn inicializar(params: &Value) -> Value {
    let pedida = params["protocolVersion"].as_str().unwrap_or("");
    let versao = VERSOES.iter().find(|v| **v == pedida).copied().unwrap_or(VERSOES[0]);
    json!({
        "protocolVersion": versao,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "ledvia", "title": "Ledvia", "version": env!("CARGO_PKG_VERSION")},
        "instructions": INSTRUCOES,
    })
}

async fn chamar_ferramenta(e: &AppEstado, u: &Usuario, params: &Value) -> Result<Value, String> {
    let nome = params["name"].as_str().ok_or("informe name")?;
    let entrada = params.get("arguments").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
    let permitidos = acesso::clientes_visiveis(&e.pool, u).await.map_err(|err| format!("erro ao ler os clientes: {err}"))?;
    // o escritório vê a própria memória (anotações); as ferramentas `propor_*` não estão na lista acima
    let proponente = (!u.e_cliente()).then(|| ia::Proponente { escritorio_id: u.escritorio_id, nome: u.nome.clone(), referencia: Some("mcp".into()) });
    let escopo = ia::Escopo { cliente: u.cliente_id, permitidos, proponente };

    let (texto, erro) = if nome == "listar_clientes" {
        match listar_clientes(e, &escopo).await {
            Ok(v) => (v.to_string(), false),
            Err(m) => (m, true),
        }
    } else {
        let conhecidas: Vec<String> = ia::agente::ferramentas_disponiveis().into_iter().map(|f| f.name).collect();
        if !conhecidas.iter().any(|n| n == nome) {
            return Err(format!("ferramenta desconhecida: {nome}"));
        }
        let x = ia::ferramentas::executar(&e.pool, &e.pool_leitura, &escopo, nome, &entrada).await;
        let aviso = if x.erro { None } else { aviso_previa(e, &escopo, nome, &entrada, &x.para_modelo).await };
        (com_aviso(x.para_modelo, aviso.as_deref()), x.erro)
    };
    let cliente = entrada["cliente_id"].as_i64().or(u.cliente_id);
    let status = if erro { StatusCode::UNPROCESSABLE_ENTITY } else { StatusCode::OK };
    acesso::auditar(&e.pool, u, &Method::POST, &format!("/mcp/{nome}"), cliente.filter(|c| escopo.permitidos.contains(c)), status).await;
    Ok(json!({"content": [{"type": "text", "text": texto}], "isError": erro}))
}

/// Mês que o contador não aprovou é prévia também aqui: o assistente de fora não passa pela
/// conferência das respostas da Ledvia, então o aviso vai junto do número.
async fn aviso_previa(e: &AppEstado, escopo: &ia::Escopo, nome: &str, entrada: &Value, resultado: &str) -> Option<String> {
    let mut conversa = ia::regras::Conversa::nova(&e.pool, escopo).await;
    conversa.ferramenta(nome, entrada, resultado, false);
    ia::regras::aviso_do_resultado(nome, entrada, resultado, &conversa.ctx)
}

/// O aviso como primeiro campo do JSON. Emendado no texto: reler e regravar mexeria nos decimais.
fn com_aviso(texto: String, aviso: Option<&str>) -> String {
    let Some(aviso) = aviso else { return texto };
    let campo = format!("\"aviso_previa\":{}", Value::from(aviso));
    match texto.strip_prefix('{') {
        Some("}") => format!("{{{campo}}}"),
        Some(resto) => format!("{{{campo},{resto}"),
        None => format!("{aviso}\n{texto}"),
    }
}

async fn listar_clientes(e: &AppEstado, escopo: &ia::Escopo) -> Result<Value, String> {
    let todos = dados::pipeline::listar_clientes(&e.pool).await.map_err(|err| err.to_string())?;
    let mut lista = Vec::new();
    for c in todos.into_iter().filter(|c| escopo.clientes_sql().contains(&c.id)) {
        let ultimo = dados::metricas::ultima_competencia(&e.pool, c.id).await.ok().flatten();
        lista.push(json!({
            "cliente_id": c.id, "nome": c.nome, "cnpj": c.cnpj, "regime_tributario": c.regime_tributario,
            "segmento": c.segmento, "ultimo_mes_com_dados": ultimo,
        }));
    }
    Ok(json!({"clientes": lista, "total": lista.len()}))
}
