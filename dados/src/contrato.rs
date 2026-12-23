//! Contrato dos conectores em produção. Os conectores leem campos pelo nome que a API usa hoje,
//! e vários têm padrão silencioso: se o ERP renomear o campo de situação, todo título vira
//! "aberto"; se renomear a categoria, tudo entra sem categoria. Nada disso dá erro.
//!
//! A cada envio de uma fonte de API, medimos quanto de cada campo importante veio preenchido
//! ([`Perfil`]) e comparamos com os envios anteriores da mesma fonte. Um campo que vinha cheio e
//! agora vem vazio é quebra de contrato: o envio não é aplicado (os dados de antes ficam), a
//! fonte fica com erro explicando o campo e os sócios são avisados. A camada bruta guarda o
//! envio: depois de ajustar o conector, o reprocessamento aplica. Se a mudança for legítima, o
//! escritório aceita e a referência recomeça (`fontes.contrato_desde`).
//!
//! Os testes de contrato dos conectores (respostas no formato de cada ERP e a leitura esperada)
//! ficam em `dados/tests/contratos`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::modelo::Padronizado;

/// Envio pequeno demais não diz nada.
pub const MIN_TITULOS: i64 = 20;
/// Quantos envios anteriores formam a referência (mediana), e o mínimo para comparar.
const REFERENCIA: i64 = 5;
const MIN_REFERENCIA: usize = 2;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Perfil {
    /// Registros recebidos e quantos a leitura não conseguiu normalizar.
    pub registros: i64,
    pub falhas: i64,
    pub titulos: i64,
    /// Fração (0 a 1) dos títulos com cada campo.
    pub campos: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Quebra {
    pub campo: String,
    pub antes: f64,
    pub agora: f64,
}

/// Nome do campo para a mensagem.
fn rotulo(campo: &str) -> &str {
    match campo {
        "lidos" => "registros lidos sem erro",
        "categoria" => "categoria",
        "vencimento" => "data de vencimento",
        "contraparte" => "cliente/fornecedor",
        "conta" => "conta bancária",
        "documento" => "número do documento",
        "situacao" => "situação diferente de \"aberto\" (pago, cancelado)",
        "pagamento_dos_quitados" => "data de pagamento dos títulos pagos",
        outro => outro,
    }
}

pub fn perfil(registros: usize, falhas: usize, itens: &[(i64, Padronizado)]) -> Perfil {
    let titulos: Vec<_> = itens
        .iter()
        .filter_map(|(_, p)| match p {
            Padronizado::Lancamento(l) => Some(l),
            _ => None,
        })
        .collect();
    let n = titulos.len() as f64;
    let fracao = |k: usize, de: f64| if de > 0.0 { (k as f64 / de * 1000.0).round() / 1000.0 } else { 0.0 };
    let conta = |f: &dyn Fn(&&crate::modelo::Lancamento) -> bool| titulos.iter().filter(|l| f(l)).count();
    let mut campos = BTreeMap::new();
    campos.insert("lidos".into(), fracao(registros.saturating_sub(falhas), registros as f64));
    if n > 0.0 {
        campos.insert("categoria".into(), fracao(conta(&|l| l.categoria.is_some()), n));
        campos.insert("vencimento".into(), fracao(conta(&|l| l.data_vencimento.is_some()), n));
        campos.insert("contraparte".into(), fracao(conta(&|l| l.contraparte.is_some()), n));
        campos.insert("conta".into(), fracao(conta(&|l| l.conta_bancaria.is_some()), n));
        campos.insert("documento".into(), fracao(conta(&|l| l.documento.is_some()), n));
        campos.insert("situacao".into(), fracao(conta(&|l| l.status != "aberto"), n));
        let quitados = conta(&|l| l.status == "quitado");
        if quitados > 0 {
            campos.insert("pagamento_dos_quitados".into(), fracao(conta(&|l| l.status == "quitado" && l.data_pagamento.is_some()), quitados as f64));
        }
    }
    Perfil { registros: registros as i64, falhas: falhas as i64, titulos: titulos.len() as i64, campos }
}

fn mediana(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let m = v.len() / 2;
    if v.len() % 2 == 1 { v[m] } else { (v[m - 1] + v[m]) / 2.0 }
}

/// Campos que vinham cheios (mediana dos envios anteriores) e agora vêm vazios.
pub fn quebras(atual: &Perfil, anteriores: &[Perfil]) -> Vec<Quebra> {
    let validos: Vec<&Perfil> = anteriores.iter().filter(|p| p.titulos >= MIN_TITULOS).collect();
    if atual.titulos < MIN_TITULOS || validos.len() < MIN_REFERENCIA {
        return vec![];
    }
    let mut out = Vec::new();
    for (campo, &agora) in &atual.campos {
        let valores: Vec<f64> = validos.iter().filter_map(|p| p.campos.get(campo).copied()).collect();
        if valores.len() < MIN_REFERENCIA {
            continue;
        }
        let antes = mediana(valores);
        // situação: parte dos títulos sempre está em aberto; quebra é sumir de vez
        let quebrou = match campo.as_str() {
            "situacao" => antes >= 0.3 && agora == 0.0,
            "lidos" => antes >= 0.95 && agora <= 0.5,
            _ => antes >= 0.8 && agora <= 0.1,
        };
        if quebrou {
            out.push(Quebra { campo: campo.clone(), antes, agora });
        }
    }
    out
}

pub fn mensagem(q: &[Quebra]) -> String {
    let itens: Vec<String> = q
        .iter()
        .map(|q| format!("{} vinha em {:.0}% dos títulos e agora em {:.0}%", rotulo(&q.campo), q.antes * 100.0, q.agora * 100.0))
        .collect();
    format!(
        "A API do ERP parece ter mudado: {}. Nada foi alterado: os dados de antes continuam valendo e o envio ficou guardado. \
         Se a mudança for esperada, aceite em Fontes de dados.",
        itens.join("; ")
    )
}

/// Perfis dos últimos envios bem-sucedidos da fonte, desde a última mudança aceita.
pub async fn referencia(pool: &SqlitePool, fonte_id: i64) -> Result<Vec<Perfil>, sqlx::Error> {
    let linhas: Vec<String> = sqlx::query_scalar(
        "SELECT i.perfil FROM ingestoes i JOIN fontes f ON f.id = i.fonte_id
         WHERE i.fonte_id = ? AND i.status = 'sucesso' AND i.perfil IS NOT NULL
           AND (f.contrato_desde IS NULL OR i.iniciada_em >= f.contrato_desde)
         ORDER BY i.id DESC LIMIT ?",
    )
    .bind(fonte_id)
    .bind(REFERENCIA)
    .fetch_all(pool)
    .await?;
    Ok(linhas.iter().filter_map(|t| serde_json::from_str(t).ok()).collect())
}

/// O escritório confirma que a mudança é esperada: a referência recomeça daqui.
pub async fn aceitar_mudanca(pool: &SqlitePool, fonte_id: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("UPDATE fontes SET contrato_desde = datetime('now') WHERE id = ?").bind(fonte_id).execute(pool).await?;
    Ok(r.rows_affected() == 1)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p(titulos: i64, campos: &[(&str, f64)]) -> Perfil {
        Perfil { registros: titulos, falhas: 0, titulos, campos: campos.iter().map(|(k, v)| (k.to_string(), *v)).collect() }
    }

    #[test]
    fn quebra_so_quando_o_campo_que_vinha_cheio_some() {
        let antes = vec![p(100, &[("categoria", 0.97), ("situacao", 0.55)]), p(80, &[("categoria", 0.95), ("situacao", 0.6)]), p(90, &[("categoria", 1.0), ("situacao", 0.4)])];
        // categoria sumiu, situação toda "aberto"
        let q = quebras(&p(120, &[("categoria", 0.0), ("situacao", 0.0)]), &antes);
        assert_eq!(q.iter().map(|q| q.campo.as_str()).collect::<Vec<_>>(), vec!["categoria", "situacao"]);
        assert!(mensagem(&q).contains("categoria vinha em 97% dos títulos e agora em 0%"));
        // variação normal: menos pagos, algumas sem categoria
        assert!(quebras(&p(120, &[("categoria", 0.7), ("situacao", 0.1)]), &antes).is_empty());
        // envio pequeno, ou sem referência suficiente: não julga
        assert!(quebras(&p(10, &[("categoria", 0.0)]), &antes).is_empty());
        assert!(quebras(&p(120, &[("categoria", 0.0)]), &antes[..1]).is_empty());
        // campo que nunca veio cheio não vira quebra
        let sem = vec![p(100, &[("documento", 0.2)]), p(100, &[("documento", 0.1)])];
        assert!(quebras(&p(100, &[("documento", 0.0)]), &sem).is_empty());
    }

    #[test]
    fn perfil_conta_os_campos_dos_titulos() {
        use crate::modelo::Lancamento;
        let l = |cat: Option<&str>, st: &str, pag: Option<&str>| {
            (1, Padronizado::Lancamento(Lancamento {
                id_externo: "x".into(), tipo: "receita".into(), descricao: None, valor: 1.0, valor_pago: None,
                data_competencia: "2026-12-01".into(), data_vencimento: Some("2026-12-10".into()), data_pagamento: pag.map(String::from),
                status: st.into(), categoria: cat.map(String::from), conta_bancaria: None, contraparte: None, documento: None,
            }))
        };
        let itens = vec![l(Some("c"), "quitado", Some("2026-12-10")), l(None, "aberto", None), l(Some("c"), "quitado", None), l(Some("c"), "aberto", None)];
        let pf = perfil(5, 1, &itens);
        assert_eq!(pf.titulos, 4);
        assert_eq!(pf.campos["lidos"], 0.8);
        assert_eq!(pf.campos["categoria"], 0.75);
        assert_eq!(pf.campos["situacao"], 0.5);
        assert_eq!(pf.campos["pagamento_dos_quitados"], 0.5);
        assert_eq!(pf.campos["vencimento"], 1.0);
    }

    #[tokio::test]
    async fn api_que_muda_o_campo_para_antes_de_aplicar_e_o_escritorio_aceita() {
        use crate::cofre::Cofre;
        use crate::fontes::Entrada;
        use crate::pipeline;
        use chrono::NaiveDate;
        use serde_json::json;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let (pool, _d) = pipeline::testes::banco().await;
        let cofre = Cofre::com_chave(&[7; 32]);
        let s = MockServer::start().await;
        let titulos = |campo_status: &str| -> serde_json::Value {
            (0..25)
                .map(|i| json!({"id": format!("t{i}"), "total": 100.0 + i as f64, "data_vencimento": "2026-12-10", "data_competencia": "2026-12-01",
                                "categorias": [{"id": "c1"}], campo_status: if i % 2 == 0 { "ACQUITTED" } else { "PENDING" }}))
                .collect()
        };
        let servir = |itens: serde_json::Value| {
            let s = &s;
            async move {
                s.reset().await;
                Mock::given(method("GET")).and(path("/v1/financeiro/eventos-financeiros/contas-a-receber/buscar"))
                    .respond_with(ResponseTemplate::new(200).set_body_json(json!({"itens": itens, "itens_totais": 25}))).mount(s).await;
                Mock::given(method("GET")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"itens": [], "itens_totais": 0}))).mount(s).await;
            }
        };
        let cli = pipeline::criar_cliente(&pool, "Contrato Ltda", None, None, None).await.unwrap();
        let cfg = json!({"client_id": "a", "client_secret": "b", "refresh_token": "r", "access_token": "t", "base_url": s.uri(),
                         "token_url": format!("{}/oauth2/token", s.uri())});
        let fonte = pipeline::criar_fonte(&pool, &cofre, cli.id, "conta_azul", "ERP", Some(&cfg)).await.unwrap();
        let periodo = || Entrada::Periodo { de: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(), ate: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(), cadastros: true };
        let quitados = || async {
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM lancamentos WHERE fonte_id = ? AND status = 'quitado'").bind(fonte.id).fetch_one(&pool).await.unwrap()
        };

        servir(titulos("status")).await;
        for _ in 0..2 {
            assert_eq!(pipeline::ingerir(&pool, &cofre, fonte.id, periodo()).await.unwrap().status, "sucesso");
        }
        assert_eq!(quitados().await, 13);

        // o ERP renomeia o campo de situação: sem o freio, todo título viraria "aberto"
        servir(titulos("situacao_titulo")).await;
        let i = pipeline::ingerir(&pool, &cofre, fonte.id, periodo()).await.unwrap();
        assert_eq!(i.status, "erro");
        let erro = i.erro.unwrap();
        assert!(erro.starts_with("A API do ERP parece ter mudado"), "{erro}");
        assert!(erro.contains("situação"), "{erro}");
        assert_eq!(quitados().await, 13, "nada foi aplicado");
        let (st, ultimo): (String, Option<String>) = sqlx::query_as("SELECT status, ultimo_erro FROM fontes WHERE id = ?").bind(fonte.id).fetch_one(&pool).await.unwrap();
        assert_eq!(st, "erro");
        assert_eq!(ultimo.as_deref(), Some(erro.as_str()));

        // o escritório confirma que é esperado: aplica o que está na camada bruta e a referência recomeça
        sqlx::query("UPDATE ingestoes SET iniciada_em = datetime('now', '-1 minute') WHERE fonte_id = ?").bind(fonte.id).execute(&pool).await.unwrap();
        assert!(aceitar_mudanca(&pool, fonte.id).await.unwrap());
        assert_eq!(pipeline::reprocessar(&pool, fonte.id).await.unwrap().status, "sucesso");
        assert_eq!(quitados().await, 0);
        assert_eq!(referencia(&pool, fonte.id).await.unwrap().len(), 1, "só o envio aceito conta");
        // e a próxima sincronização igual não é barrada
        assert_eq!(pipeline::ingerir(&pool, &cofre, fonte.id, periodo()).await.unwrap().status, "sucesso");
    }
}
