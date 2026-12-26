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

/// Mês de apuração escrito na descrição ("DAS 10/2026"), se houver.
fn mes_na_descricao(t: &str) -> Option<String> {
    let b = t.as_bytes();
    (0..b.len().saturating_sub(6)).find_map(|i| {
        let digito = |k: usize| b.get(k).is_some_and(u8::is_ascii_digit);
        let solto = (i == 0 || !matches!(b[i - 1], b'0'..=b'9' | b'/')) && !digito(i + 7);
        if !(solto && digito(i) && digito(i + 1) && b[i + 2] == b'/' && (3..7).all(|k| digito(i + k))) {
            return None;
        }
        let (m, a): (u32, i32) = (t[i..i + 2].parse().ok()?, t[i + 3..i + 7].parse().ok()?);
        ((1..=12).contains(&m) && (2018..2100).contains(&a)).then(|| format!("{a:04}-{m:02}"))
    })
}

/// DAS lançado por mês de apuração, em centavos.
async fn das_lancado(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<BTreeMap<String, i64>, sqlx::Error> {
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
    let mut por: BTreeMap<String, i64> = BTreeMap::new();
    for (mes, cat, desc, centavos) in linhas {
        if e_das(&cat, &desc) {
            *por.entry(mes_na_descricao(&desc).unwrap_or(mes)).or_default() += centavos;
        }
    }
    Ok(por)
}

/// (mês, CFOP, NCM, ICMS, PIS, serviço, ISS retido)
type Classe = (String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, i64);

/// Vendas por classificação fiscal em cada mês (só notas válidas que vieram com os itens).
async fn itens_por_mes(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<BTreeMap<String, Vec<VendaItem>>, sqlx::Error> {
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
        v.push(separar(&Insumos { estimativa: &estimativa, itens: lista, cnae: base.cnae.as_deref(), das_lancado_centavos: das.get(mes).copied() }));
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
