//! DAS com as receitas separadas: lê as notas item a item, a receita e o DAS lançado, mês a
//! mês, e entrega a conta ao motor (`motor::segregacao`). Aqui só tem consulta.

use std::collections::{BTreeMap, HashMap};

use motor::segregacao::{Historico, Insumos, MESES_RECUPERAVEIS, Separacao, VendaItem, historico, separar};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::simples::{Base, ErroSimples};
use crate::util::{de_json_em_lote, normalizar_texto, somar_meses};

#[derive(Debug, Clone, Serialize)]
pub struct Painel {
    /// O mês pedido. `None` quando não há nota com itens nesse mês.
    pub mes: Option<Separacao>,
    pub historico: Historico,
}

impl Painel {
    /// Para a IA explicar: a conta do mês e os totais, sem a lista de meses.
    pub fn para_ia(mut self) -> Painel {
        self.historico.meses.clear();
        self
    }
}

/// A despesa é a guia do Simples? "DAS - Simples Nacional", "DAS do mês"; parcelamento não.
fn e_das(categoria: &str, descricao: &str) -> bool {
    let (c, d) = (normalizar_texto(categoria), normalizar_texto(descricao));
    let guia = |t: &str| t.contains("simples nacional") || t == "das" || t.starts_with("das ") || t.starts_with("guia das") || t.contains("pgdas");
    let outra = |t: &str| t.contains("parcel") || t.contains("honorario") || t.contains("consultoria");
    (guia(&c) || guia(&d)) && !outra(&c) && !outra(&d)
}

const MESES: [&str; 12] = ["janeiro", "fevereiro", "marco", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];

/// O texto antes da data diz que ela é de pagamento ou vencimento ("pago em", "venc.")?
fn e_data_de_pagamento(antes: &str) -> bool {
    let n = normalizar_texto(antes);
    n.split(' ')
        .rev()
        .find(|p| !matches!(*p, "em" | "no" | "dia" | "de" | "ate"))
        .is_some_and(|p| ["pag", "pgto", "venc", "quit"].iter().any(|x| p.starts_with(x)))
}

/// Mês de apuração escrito na descrição ("DAS 10/2026", "DAS outubro de 2026"), se houver um só.
fn mes_na_descricao(t: &str) -> Option<String> {
    let mut achados: Vec<String> = Vec::new();
    let mut achou = |a: i32, m: u32| {
        if (1..=12).contains(&m) && (2018..2100).contains(&a) {
            achados.push(format!("{a:04}-{m:02}"));
        }
    };
    let b = t.as_bytes();
    for i in 0..b.len().saturating_sub(6) {
        let digito = |k: usize| b.get(k).is_some_and(u8::is_ascii_digit);
        let solto = (i == 0 || !matches!(b[i - 1], b'0'..=b'9' | b'/')) && !digito(i + 7);
        if solto && digito(i) && digito(i + 1) && b[i + 2] == b'/' && (3..7).all(|k| digito(i + k)) && !e_data_de_pagamento(&t[..i]) {
            achou(t[i + 3..i + 7].parse().unwrap_or(0), t[i..i + 2].parse().unwrap_or(0));
        }
    }
    let n = normalizar_texto(t);
    let p: Vec<&str> = n.split(' ').collect();
    for (i, palavra) in p.iter().enumerate() {
        let Some(m) = MESES.iter().position(|m| m == palavra || (palavra.len() == 3 && m.starts_with(palavra))) else { continue };
        let ano = p[i + 1..].iter().find(|x| **x != "de").filter(|x| x.len() == 4).and_then(|x| x.parse().ok());
        if let Some(a) = ano
            && !e_data_de_pagamento(&p[..i].join(" "))
        {
            achou(a, m as u32 + 1);
        }
    }
    achados.sort();
    achados.dedup();
    match achados.as_slice() {
        [um] => Some(um.clone()),
        _ => None,
    }
}

/// O DAS lançado de um mês, em centavos.
#[derive(Debug, Default, Clone, Copy)]
struct Lancado {
    /// Guias com o mês de apuração na descrição.
    do_mes: Option<i64>,
    /// Guias sem o mês, pelo mês do lançamento: podem ser do mês anterior.
    sem_mes: Option<i64>,
}

/// DAS lançado por mês de apuração (ou do lançamento, quando a descrição não diz o mês).
async fn das_lancado(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<BTreeMap<String, Lancado>, sqlx::Error> {
    // a guia de um mês pode ter sido lançada no mês seguinte, com o mês escrito na descrição
    let fim = somar_meses(ate, 2).unwrap_or_else(|| ate.to_string());
    let lote: Option<String> = sqlx::query_scalar(
        "SELECT json_group_array(json_array(substr(l.data_competencia, 1, 7), COALESCE(c.nome, ''), COALESCE(l.descricao, ''), CAST(ROUND(l.valor * 100) AS INTEGER)))
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id
         WHERE l.cliente_id = ? AND l.data_competencia >= ? AND l.data_competencia < ? AND l.tipo = 'despesa' AND l.status <> 'cancelado'
           AND (c.nome LIKE '%das%' OR c.nome LIKE '%simples%' OR l.descricao LIKE '%das%' OR l.descricao LIKE '%simples%')",
    )
    .bind(cliente_id)
    .bind(format!("{de}-01"))
    .bind(format!("{fim}-01"))
    .fetch_one(pool)
    .await?;
    let linhas: Vec<(String, String, String, i64)> = de_json_em_lote(lote)?;
    let mut por: BTreeMap<String, Lancado> = BTreeMap::new();
    for (mes, cat, desc, centavos) in linhas {
        if e_das(&cat, &desc) {
            match mes_na_descricao(&desc) {
                Some(m) => *por.entry(m).or_default().do_mes.get_or_insert(0) += centavos,
                None => *por.entry(mes).or_default().sem_mes.get_or_insert(0) += centavos,
            }
        }
    }
    Ok(por)
}

/// (mês, CFOP, NCM, ICMS, PIS, serviço, ISS retido)
type Classe = (String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, i64);

/// Vendas por classificação fiscal em cada mês (só notas válidas que vieram com os itens).
pub(crate) async fn itens_por_mes(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<BTreeMap<String, Vec<VendaItem>>, sqlx::Error> {
    // itens em lote e soma aqui: com 120 mil itens, o GROUP BY de sete textos do SQLite levava 340 ms
    let lote: Option<String> = sqlx::query_scalar(
        "SELECT json_group_array(json_array(json_array(substr(n.data_emissao, 1, 7), i.cfop, i.ncm, i.icms, i.pis, i.servico, i.iss_retido), i.centavos))
         FROM vw_notas_validas n JOIN notas_itens i ON i.nota_id = n.id
         WHERE n.cliente_id = ? AND n.data_emissao >= ? AND n.data_emissao < ?",
    )
    .bind(cliente_id)
    .bind(format!("{de}-01"))
    .bind(format!("{}-01", somar_meses(ate, 1).unwrap_or_else(|| ate.to_string())))
    .fetch_one(pool)
    .await?;
    let mut soma: HashMap<Classe, i64> = HashMap::new();
    for (classe, centavos) in de_json_em_lote::<(Classe, i64)>(lote)? {
        *soma.entry(classe).or_default() += centavos;
    }
    let mut linhas: Vec<(Classe, i64)> = soma.into_iter().collect();
    linhas.sort_unstable();
    let mut por: BTreeMap<String, Vec<VendaItem>> = BTreeMap::new();
    for ((mes, cfop, ncm, icms, pis, servico, iss_retido), centavos) in linhas {
        let cfop = cfop.unwrap_or_default();
        por.entry(mes).or_default().push(VendaItem {
            // NFS-e não tem CFOP; na nota conjugada o serviço usa o x.933
            servico: servico.is_some() || cfop.is_empty() || cfop.ends_with("933"),
            cfop,
            ncm: ncm.unwrap_or_default(),
            icms: icms.unwrap_or_default(),
            pis: pis.unwrap_or_default(),
            iss_retido: iss_retido != 0,
            centavos,
        });
    }
    Ok(por)
}

/// Cada mês com nota nos cinco anos até `ate`, separado. `None` = nenhuma nota com itens.
async fn meses(pool: &SqlitePool, cliente_id: i64, ate: &str) -> Result<Option<Vec<Separacao>>, ErroSimples> {
    let de = somar_meses(ate, 1 - MESES_RECUPERAVEIS).ok_or_else(|| ErroSimples::Invalido("competência inválida; use AAAA-MM".into()))?;
    let itens = itens_por_mes(pool, cliente_id, &de, ate).await?;
    let Some(primeiro) = itens.keys().next() else { return Ok(None) };
    let base = Base::ler(pool, cliente_id, primeiro, ate).await?;
    let das = das_lancado(pool, cliente_id, primeiro, ate).await?;
    let mut v = Vec::new();
    for (mes, lista) in &itens {
        let estimativa = match base.estimar(mes, None) {
            Ok(e) => e,
            // sem anexo a conta não existe; um mês acima do limite do Simples só fica de fora
            Err(e) if base.anexo.is_none() => return Err(e),
            Err(_) => continue,
        };
        let l = das.get(mes).copied().unwrap_or_default();
        v.push(separar(&Insumos {
            estimativa: &estimativa,
            itens: lista,
            cnae: base.cnae.as_deref(),
            das_lancado_centavos: l.do_mes,
            das_sem_mes_centavos: l.sem_mes,
        }));
    }
    Ok(Some(v))
}

/// O mês e os cinco anos até ele. `None` = o cliente não tem nota com itens.
pub async fn painel(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<Painel>, ErroSimples> {
    let Some(v) = meses(pool, cliente_id, competencia).await? else { return Ok(None) };
    let historico = historico(&v);
    Ok(Some(Painel { mes: v.into_iter().find(|s| s.competencia == competencia), historico }))
}

/// Só o histórico, para as oportunidades. Cliente sem anexo configurado = `None`.
pub async fn historico_ate(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<Historico>, sqlx::Error> {
    match meses(pool, cliente_id, competencia).await {
        Ok(v) => Ok(v.map(|v| historico(&v))),
        Err(ErroSimples::Invalido(_)) => Ok(None),
        Err(ErroSimples::Banco(e)) => Err(e),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acha_a_guia_e_o_mes() {
        assert!(e_das("DAS - Simples Nacional", "DAS do mês") && e_das("Impostos", "Guia DAS 10/2026") && e_das("Simples Nacional", "pagamento"));
        assert!(!e_das("Impostos", "Parcelamento Simples Nacional 3/60") && !e_das("Despesas gerais", "pagamento das contas") && !e_das("Vendas", "taxa das maquininhas"));
        assert_eq!(mes_na_descricao("DAS 10/2026").as_deref(), Some("2026-10"));
        assert_eq!(mes_na_descricao("pago em 20/11/2026"), None);
        assert_eq!(mes_na_descricao("parcela 13/2026"), None);
        assert_eq!(mes_na_descricao("ref. março 03/2025 - açúcar").as_deref(), Some("2025-03"));
    }

    #[test]
    fn mes_da_guia_por_extenso_e_o_que_nao_e_mes_de_apuracao() {
        for (t, m) in [
            ("DAS outubro/2026", Some("2026-10")),
            ("DAS out/2026", Some("2026-10")),
            ("Simples Nacional - março de 2026", Some("2026-03")),
            ("DAS 09/2026 e 10/2026", None),
            ("DAS vencimento 11/2026", None),
            ("DAS pago em 11/2026", None),
            ("DAS 10/2026 pago em 11/2026", Some("2026-10")),
            ("DAS - Simples Nacional", None),
            ("DAS do mês", None),
        ] {
            assert_eq!(mes_na_descricao(t).as_deref(), m, "{t}");
        }
    }

    /// Anexo I, RBT12 de R$ 1.000.000 em outubro e em novembro, 30% da venda com ST e monofásico.
    async fn cliente_que_ja_separa(pool: &SqlitePool, descricao: &str) {
        sqlx::query("INSERT INTO clientes (id, nome, regime_tributario, anexo_simples) VALUES (1, 'Mercado', 'simples_nacional', 'I')").execute(pool).await.unwrap();
        sqlx::query("INSERT INTO fontes (id, cliente_id, tipo, nome) VALUES (1, 1, 'omie', 'ERP')").execute(pool).await.unwrap();
        sqlx::query("INSERT INTO categorias (id, cliente_id, nome, tipo, grupo_dre, fonte_id, id_externo) VALUES (1, 1, 'Vendas', 'receita', 'receita_bruta', 1, 'v'), (2, 1, 'Impostos', 'despesa', 'deducoes', 1, 'i')")
            .execute(pool).await.unwrap();
        // out/2025 repete a venda de out/2026, para o RBT12 ser o mesmo nos dois meses
        let mut vendas = vec![("2025-10".to_string(), 120_000.0), ("2026-10".to_string(), 120_000.0), ("2026-11".to_string(), 100_000.0)];
        vendas.extend((1..=11).map(|k| (somar_meses("2025-10", k).unwrap(), 80_000.0)));
        let lancar = |tipo: &'static str, desc: String, valor: f64, data: String, cat: i64| {
            sqlx::query("INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, data_competencia, status, categoria_id, fonte_id, id_externo) VALUES (1, ?, ?, ?, ?, 'quitado', ?, 1, ?)")
                .bind(tipo).bind(desc).bind(valor).bind(data.clone()).bind(cat).bind(format!("{tipo}{data}")).execute(pool)
        };
        for (m, v) in &vendas {
            lancar("receita", "venda".into(), *v, format!("{m}-10"), 1).await.unwrap();
        }
        lancar("despesa", descricao.into(), 8_649.42, "2026-11-20".into(), 2).await.unwrap();
        for (id, mes, total) in [(1, "2026-10", 12_000_000), (2, "2026-11", 10_000_000)] {
            sqlx::query("INSERT INTO notas_fiscais (id, cliente_id, tipo, data_emissao, valor_total, situacao, chave, fonte_id, id_externo) VALUES (?, 1, 'saida', ?, ?, 'autorizada', ?, 1, ?)")
                .bind(id).bind(format!("{mes}-10")).bind(total as f64 / 100.0).bind(format!("ch{id}")).bind(format!("n{id}")).execute(pool).await.unwrap();
            for (cfop, ncm, icms, pis, c) in [("5405", "22021000", "500", "04", total * 3 / 10), ("5102", "19059090", "102", "49", total * 7 / 10)] {
                sqlx::query("INSERT INTO notas_itens (nota_id, cliente_id, cfop, ncm, icms, pis, iss_retido, centavos) VALUES (?, 1, ?, ?, ?, ?, 0, ?)")
                    .bind(id).bind(cfop).bind(ncm).bind(icms).bind(pis).bind(c).execute(pool).await.unwrap();
            }
        }
    }

    #[tokio::test]
    async fn guia_sem_o_mes_fica_a_conferir() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        cliente_que_ja_separa(&pool, "DAS - Simples Nacional").await;
        let p = painel(&pool, 1, "2026-11").await.unwrap().unwrap();
        let m = p.mes.unwrap();
        assert_eq!((m.separado_centavos, m.lancado_centavos), (720_785, Some(864_942)));
        assert_eq!((m.situacao.as_str(), m.a_mais_centavos, p.historico.a_mais_centavos), ("guia_sem_mes", 0, 0));
        assert_eq!(p.historico.meses_guia_sem_mes, 1);
        assert!(crate::oportunidades::do_cliente(&pool, 1, Some("2026-11")).await.unwrap().iter().all(|o| o.oportunidade.tipo != "das_a_mais"));
    }

    #[tokio::test]
    async fn guia_com_o_mes_e_comparada_com_o_mes_dela() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        cliente_que_ja_separa(&pool, "DAS outubro/2026").await;
        let p = painel(&pool, 1, "2026-10").await.unwrap().unwrap();
        let m = p.mes.unwrap();
        assert_eq!((m.separado_centavos, m.situacao.as_str(), m.a_mais_centavos), (864_942, "ja_separado", 0));
        // novembro ficou sem guia
        let m = painel(&pool, 1, "2026-11").await.unwrap().unwrap().mes.unwrap();
        assert_eq!(m.situacao, "sem_das_lancado");
    }

    #[tokio::test]
    async fn padaria_da_demo_tem_das_a_recuperar() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let (padaria, servico) = (clientes[0].id, clientes[1].id);
        let p = painel(&pool, padaria, "2026-11").await.unwrap().unwrap();
        let m = p.mes.unwrap();
        // a separação parte da mesma estimativa do cartão do DAS
        let e = crate::simples::estimar(&pool, padaria, "2026-11", None).await.unwrap();
        assert_eq!(m.receita_centavos, (e.receita_mes * 100.0).round() as i64);
        assert!((m.cheio_centavos - (e.das_estimado * 100.0).round() as i64).abs() <= m.classes.len() as i64);
        assert!(m.classes.iter().any(|c| c.rotulo == "Revenda com ICMS-ST e PIS/Cofins já recolhidos" && c.fora_centavos > 0), "{m:?}");
        assert_eq!(p.historico.meses.len(), 11);
        assert!(p.historico.a_mais_centavos > 0);
        let o = crate::oportunidades::do_cliente(&pool, padaria, Some("2026-11")).await.unwrap();
        let o = o.iter().find(|o| o.oportunidade.tipo == "das_a_mais").unwrap();
        assert_eq!(o.oportunidade.valor_centavos, p.historico.a_mais_centavos);
        // empresa sem nota com itens
        assert!(painel(&pool, servico, "2026-11").await.unwrap().is_none());
    }
}
