//! Testes de contrato dos conectores de ERP.
//!
//! `tests/contratos/<erp>.json` guarda respostas no formato de cada API. O teste sobe um servidor
//! simulado com elas, roda o conector de verdade (paginação, filtros, autenticação) e compara a
//! leitura inteira, já padronizada, com `tests/contratos/<erp>.esperado.json`.
//!
//! - Mudou o conector e a leitura mudou: o teste falha mostrando a diferença. Se a mudança for a
//!   intenção, regrave com `ATUALIZAR_CONTRATOS=1 cargo test -p dados --test contratos` e revise o
//!   diff do `.esperado.json` no commit.
//! - Chegou resposta real de uma conta (anonimizada): troque o `<erp>.json` e confira o que mudou.
//!
//! O segundo teste confere a outra ponta: se o ERP renomear um campo que a leitura usa, o perfil
//! do envio (`dados::contrato`) acusa, e a sincronização em produção para antes de aplicar.

use std::path::PathBuf;

use chrono::NaiveDate;
use dados::contrato::{perfil, quebras};
use dados::fontes::{self, Entrada};
use dados::modelo::{Contexto, Padronizado};
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ERPS: [&str; 3] = ["conta_azul", "bling", "omie"];

fn pasta() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/contratos")
}

fn ler(nome: &str) -> Value {
    let caminho = pasta().join(nome);
    serde_json::from_str(&std::fs::read_to_string(&caminho).unwrap_or_else(|e| panic!("{}: {e}", caminho.display()))).unwrap()
}

fn config(tipo: &str, base: &str) -> Value {
    match tipo {
        "omie" => json!({"app_key": "k", "app_secret": "s", "base_url": base}),
        // token ainda válido: o contrato aqui é o dos dados (a renovação tem teste próprio)
        _ => json!({"client_id": "a", "client_secret": "b", "refresh_token": "r", "access_token": "t",
                    "base_url": base, "token_url": format!("{base}/oauth/token")}),
    }
}

/// Sobe o servidor com as respostas (o mesmo caminho pode ter uma resposta por página: a
/// primeira serve a página 1, e as seguintes devolvem lista vazia).
async fn servidor(respostas: &Value) -> MockServer {
    let s = MockServer::start().await;
    for r in respostas.as_array().unwrap() {
        let m = r["metodo"].as_str().unwrap();
        let c = r["caminho"].as_str().unwrap();
        Mock::given(method(m)).and(path(c)).respond_with(ResponseTemplate::new(200).set_body_json(r["corpo"].clone())).up_to_n_times(1).mount(&s).await;
        // página seguinte (Bling pagina até vir vazio)
        let mut vazio = r["corpo"].clone();
        for lista in vazio.as_object_mut().unwrap().values_mut() {
            if lista.is_array() {
                *lista = json!([]);
            }
        }
        Mock::given(method(m)).and(path(c)).respond_with(ResponseTemplate::new(200).set_body_json(vazio)).mount(&s).await;
    }
    s
}

async fn ler_erp(tipo: &str, respostas: &Value, cadastros: bool) -> (Vec<(String, Padronizado)>, Vec<String>) {
    let s = servidor(respostas).await;
    let mut ext = fontes::criar_extrator(tipo, config(tipo, &s.uri())).unwrap();
    let entrada = Entrada::Periodo {
        de: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
        ate: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
        cadastros,
    };
    let extracao = ext.extrair(&entrada).await.unwrap_or_else(|e| panic!("{tipo}: extração falhou: {e}"));
    let ctx = Contexto { cliente_cnpj: Some("11222333000181".into()) };
    let mut itens = Vec::new();
    let mut erros = Vec::new();
    for r in &extracao.registros {
        match fontes::normalizar(tipo, r, &ctx) {
            Ok(ps) => itens.extend(ps.into_iter().map(|p| (format!("{}:{}", r.entidade, r.id_externo), p))),
            Err(e) => erros.push(format!("{}:{} → {e}", r.entidade, r.id_externo)),
        }
    }
    (itens, erros)
}

#[tokio::test]
async fn leitura_de_cada_erp_bate_com_o_esperado() {
    let atualizar = std::env::var("ATUALIZAR_CONTRATOS").is_ok();
    let mut falhas = Vec::new();
    for tipo in ERPS {
        let fixture = ler(&format!("{tipo}.json"));
        let (itens, erros) = ler_erp(tipo, &fixture["respostas"], true).await;
        assert!(erros.is_empty(), "{tipo}: registros que não leram: {erros:#?}");
        let obtido: Vec<Value> = itens.iter().map(|(origem, p)| json!({"origem": origem, "lido": p})).collect();
        let obtido = Value::Array(obtido);
        let arquivo = pasta().join(format!("{tipo}.esperado.json"));
        if atualizar {
            std::fs::write(&arquivo, serde_json::to_string_pretty(&obtido).unwrap() + "\n").unwrap();
            continue;
        }
        let esperado = ler(&format!("{tipo}.esperado.json"));
        if obtido != esperado {
            let (a, b) = (esperado.as_array().unwrap(), obtido.as_array().unwrap());
            let primeira = (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i)).unwrap();
            falhas.push(format!(
                "{tipo}: a leitura mudou (esperado {} itens, veio {}). Primeira diferença, item {primeira}:\n  esperado: {}\n  veio:     {}",
                a.len(), b.len(),
                a.get(primeira).map(|v| v.to_string()).unwrap_or("—".into()),
                b.get(primeira).map(|v| v.to_string()).unwrap_or("—".into()),
            ));
        }
    }
    assert!(falhas.is_empty(), "{}\n\nSe for a intenção: ATUALIZAR_CONTRATOS=1 cargo test -p dados --test contratos", falhas.join("\n\n"));
}

/// Renomeia uma chave em todos os itens das respostas de um caminho.
fn renomear(respostas: &Value, caminho: &str, de: &str, para: &str) -> Value {
    let mut r = respostas.clone();
    for resp in r.as_array_mut().unwrap() {
        if resp["caminho"] != caminho {
            continue;
        }
        for lista in resp["corpo"].as_object_mut().unwrap().values_mut() {
            for item in lista.as_array_mut().into_iter().flatten() {
                if let Some(o) = item.as_object_mut()
                    && let Some(v) = o.remove(de)
                {
                    o.insert(para.into(), v);
                }
            }
        }
    }
    r
}

/// Só os títulos a receber (o campo renomeado foi só nesse caminho, então cai de vez no perfil).
fn so_receber_lido(itens: Vec<(String, Padronizado)>) -> Vec<(String, Padronizado)> {
    itens.into_iter().filter(|(origem, _)| origem.starts_with("conta_receber:")).collect()
}

#[tokio::test]
async fn campo_renomeado_no_erp_e_acusado_pelo_contrato() {
    // (erp, caminho, campo na API, campo do perfil que deve cair)
    let casos = [
        ("conta_azul", "/v1/financeiro/eventos-financeiros/contas-a-receber/buscar", "status", "situacao"),
        ("conta_azul", "/v1/financeiro/eventos-financeiros/contas-a-receber/buscar", "categorias", "categoria"),
        ("bling", "/contas/receber", "situacao", "situacao"),
        ("bling", "/contas/receber", "categoria", "categoria"),
        ("omie", "/financas/contareceber/", "status_titulo", "situacao"),
        ("omie", "/financas/contareceber/", "codigo_categoria", "categoria"),
    ];
    for (tipo, caminho, campo, no_perfil) in casos {
        let fixture = ler(&format!("{tipo}.json"));
        let respostas = &fixture["respostas"];
        let normal = so_receber_lido(ler_erp(tipo, respostas, false).await.0);
        let mudado = so_receber_lido(ler_erp(tipo, &renomear(respostas, caminho, campo, &format!("{campo}_v2")), false).await.0);
        let sem_origem = |v: Vec<(String, Padronizado)>| v.into_iter().map(|(_, p)| (0, p)).collect::<Vec<_>>();
        // o fixture é pequeno: o perfil é uma fração, então o tamanho só precisa passar do mínimo
        let mut antes = perfil(2, 0, &sem_origem(normal));
        let mut agora = perfil(2, 0, &sem_origem(mudado));
        antes.titulos = 100;
        agora.titulos = 100;
        let q = quebras(&agora, &[antes.clone(), antes]);
        assert!(
            q.iter().any(|q| q.campo == no_perfil),
            "{tipo}: renomear '{campo}' devia acusar '{no_perfil}', acusou {q:?}"
        );
    }
}
