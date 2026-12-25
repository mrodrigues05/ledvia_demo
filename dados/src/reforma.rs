//! Simulador da reforma tributária: lê receita e compras da base e entrega a
//! conta ao motor (`motor::reforma`).

use sqlx::SqlitePool;

pub use motor::reforma::*;

use crate::simples::{e_folha, estimar, janela_12m, ErroSimples};

/// Receita bruta de 12 meses (meses `de` a `ate`, AAAA-MM) por tipo de comprador
/// (`motor::reforma::comprador`: CNPJ ou forma jurídica no nome).
pub async fn vendas_por_comprador(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<VendasPorComprador, sqlx::Error> {
    let ate_excl = crate::util::somar_meses(ate, 1).unwrap_or_default();
    let linhas: Vec<(Option<String>, Option<String>, i64)> = sqlx::query_as(
        "SELECT cp.nome, cp.documento, SUM(CAST(ROUND(l.valor * 100) AS INTEGER))
         FROM lancamentos l JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id
         WHERE l.cliente_id = ? AND l.tipo = 'receita' AND l.status <> 'cancelado' AND c.grupo_dre = 'receita_bruta'
           AND l.data_competencia >= ? AND l.data_competencia < ?
         GROUP BY l.contraparte_id",
    )
    .bind(cliente_id)
    .bind(format!("{de}-01"))
    .bind(format!("{ate_excl}-01"))
    .fetch_all(pool)
    .await?;
    let mut v = VendasPorComprador::default();
    for (nome, doc, centavos) in linhas {
        let reais = centavos as f64 / 100.0;
        match comprador(nome.as_deref(), doc.as_deref()) {
            Comprador::Empresa => v.empresas += reais,
            Comprador::SemCredito => v.sem_credito += reais,
            Comprador::Desconhecido => v.desconhecidas += reais,
        }
    }
    Ok(v)
}

fn premissa_b2b(v: &VendasPorComprador) -> String {
    let (min, est, max) = v.faixa();
    if v.empresas + v.sem_credito <= 0.0 {
        return format!("Vendas a empresas em {} da receita: os compradores não têm CNPJ nem forma jurídica no nome; informe a parte real.", crate::simples::pct(est, 0));
    }
    format!(
        "Vendas a empresas estimadas em {} pelos compradores com CNPJ ou forma jurídica no nome (Ltda, ME, S.A.); entre {} e {} conforme os sem identificação. Informe a parte real para afinar.",
        crate::simples::pct(est, 0),
        crate::simples::pct(min, 0),
        crate::simples::pct(max, 0)
    )
}

/// Uma linha da decisão do semestre: o cliente do Simples e o que a conta indica.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LinhaDecisao {
    pub cliente_id: i64,
    pub cliente: String,
    pub competencia: String,
    pub anexo: Option<String>,
    pub rbt12: Option<f64>,
    pub vendas: Option<VendasPorComprador>,
    pub decisao: Option<Decisao>,
    /// Por que não deu para simular (sem receita, acima do limite).
    pub motivo: Option<String>,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct TotaisDecisao {
    pub clientes_simples: usize,
    pub optar_por_fora: usize,
    pub avaliar_com_clientes: usize,
    pub ficar_no_das: usize,
    pub confirmar_vendas: usize,
    pub sem_dados: usize,
    /// Soma da economia no semestre de quem tem "optar por fora".
    pub economia_semestre: f64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DecisaoCarteira {
    pub janela: Janela,
    pub parametros: Parametros,
    pub itens: Vec<LinhaDecisao>,
    pub totais: TotaisDecisao,
    pub premissas: Vec<String>,
}

/// A decisão da próxima janela para cada cliente do Simples entre `clientes`: três
/// simulações por cliente (vendas a empresas mínima, estimada e máxima).
pub async fn decisao_carteira(pool: &SqlitePool, clientes: &[i64], hoje: chrono::NaiveDate) -> Result<DecisaoCarteira, ErroSimples> {
    let janela = proxima_janela(hoje);
    let parametros = Parametros::default();
    let simples: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, nome FROM clientes WHERE regime_tributario = 'simples_nacional' AND id IN (SELECT value FROM json_each(?)) ORDER BY nome",
    )
    .bind(serde_json::to_string(clientes).unwrap_or_default())
    .fetch_all(pool)
    .await?;
    let mut itens = Vec::new();
    for (id, nome) in simples {
        let competencia = crate::metricas::competencia_padrao(pool, id).await?;
        let mut linha = LinhaDecisao { cliente_id: id, cliente: nome, competencia: competencia.clone(), anexo: None, rbt12: None, vendas: None, decisao: None, motivo: None };
        match preparar(pool, id, &competencia).await.and_then(|p| {
            let (bmin, best, bmax) = p.vendas.faixa();
            let sims = (
                simular_preparado(&p, Some(bmin), parametros)?,
                simular_preparado(&p, Some(best), parametros)?,
                simular_preparado(&p, Some(bmax), parametros)?,
            );
            Ok((p, sims))
        }) {
            Ok((p, (a, b, c))) => {
                linha.anexo = Some(b.anexo.clone());
                linha.rbt12 = Some(p.estimativa.rbt12);
                linha.decisao = Some(decidir(&p.vendas, &a, &b, &c, &janela));
                linha.vendas = Some(p.vendas);
            }
            Err(ErroSimples::Invalido(m)) => linha.motivo = Some(m),
            Err(e) => return Err(e),
        }
        itens.push(linha);
    }
    let ordem = |l: &LinhaDecisao| match l.decisao.as_ref().map(|d| d.indicacao.as_str()) {
        Some("optar_por_fora") => 0,
        Some("confirmar_vendas") => 1,
        Some("avaliar_com_clientes") => 2,
        Some(_) => 3,
        None => 4,
    };
    itens.sort_by(|a, b| {
        ordem(a).cmp(&ordem(b)).then_with(|| {
            let v = |l: &LinhaDecisao| l.decisao.as_ref().map(|d| d.economia_semestre.abs().max(d.credito_extra_semestre)).unwrap_or(0.0);
            v(b).total_cmp(&v(a))
        })
    });
    let mut t = TotaisDecisao { clientes_simples: itens.len(), ..Default::default() };
    for l in &itens {
        match l.decisao.as_ref().map(|d| d.indicacao.as_str()) {
            Some("optar_por_fora") => {
                t.optar_por_fora += 1;
                t.economia_semestre += l.decisao.as_ref().map(|d| d.economia_semestre).unwrap_or(0.0);
            }
            Some("avaliar_com_clientes") => t.avaliar_com_clientes += 1,
            Some("ficar_no_das") => t.ficar_no_das += 1,
            Some(_) => t.confirmar_vendas += 1,
            None => t.sem_dados += 1,
        }
    }
    t.economia_semestre = crate::simples::arred(t.economia_semestre, 2);
    let premissas = vec![
        format!("CBS {} e IBS {} em {} (LC 214/2025; referência da CBS em 10,5%, fixada pelo Senado em dez/2026).", crate::simples::pct(parametros.cbs, 2), crate::simples::pct(parametros.ibs, 2), parametros.ano),
        "Cada cliente no último mês fechado: receita e compras dos próximos 12 meses iguais às dos últimos 12; o semestre é metade do ano.".into(),
        "Vendas a empresas: compradores com CNPJ ou forma jurídica no nome (Ltda, ME, EPP, S.A., Eireli); consumidor final, CPF e condomínio não tomam crédito (o condomínio pode optar por ser contribuinte: conferir); os demais entram como faixa.".into(),
        "Se o cliente já optou na janela anterior, conferir no Portal do Simples se a opção continua valendo.".into(),
        "Calendário das janelas do CGSN e alíquotas a conferir a cada semestre; recomendar só depois de um especialista tributário revisar.".into(),
    ];
    Ok(DecisaoCarteira { janela, parametros, itens, totais: t, premissas })
}

/// O que a simulação precisa de um cliente, lido da base uma vez.
pub struct Preparo {
    pub nome: String,
    pub estimativa: crate::simples::EstimativaDas,
    /// Compras com crédito de 12 meses (anualizadas no início de atividade), em reais.
    pub compras: f64,
    pub vendas: VendasPorComprador,
}

/// Lê receita, compras com crédito e vendas por comprador dos 12 meses anteriores à competência.
pub async fn preparar(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Preparo, ErroSimples> {
    let e = estimar(pool, cliente_id, competencia, None).await?;
    let nome: String = sqlx::query_scalar("SELECT nome FROM clientes WHERE id = ?").bind(cliente_id).fetch_one(pool).await?;
    let Some((ini12, fim12)) = janela_12m(competencia) else {
        return Err(ErroSimples::Invalido("competência inválida; use AAAA-MM".into()));
    };
    // compras com crédito: custos e despesas operacionais/outras, sem folha
    // (impostos, despesas financeiras e folha não geram crédito de IBS/CBS)
    let linhas: Vec<(String, i64)> = sqlx::query_as(
        "SELECT c.nome, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0 AND a.tipo = 'despesa'
           AND c.grupo_dre IN ('custos', 'despesas_operacionais', 'outras_despesas')
         GROUP BY c.nome",
    )
    .bind(cliente_id)
    .bind(&ini12)
    .bind(&fim12)
    .fetch_all(pool)
    .await?;
    let compras_c: i64 = linhas.iter().filter(|(n, _)| !e_folha(n)).map(|(_, c)| c.abs()).sum();
    let mut compras = compras_c as f64 / 100.0;
    if e.meses_base > 0 && e.meses_base < 12 {
        compras = compras / e.meses_base as f64 * 12.0; // como o RBT12 proporcional
    }
    let vendas = vendas_por_comprador(pool, cliente_id, &ini12, &fim12).await?;
    Ok(Preparo { nome, estimativa: e, compras, vendas })
}

/// Simula com o que foi lido; sem `fracao_b2b`, usa a parte estimada pelos compradores.
pub fn simular_preparado(p: &Preparo, fracao_b2b: Option<f64>, parametros: Parametros) -> Result<Simulacao, ErroSimples> {
    let e = &p.estimativa;
    let (_, estimada, _) = p.vendas.faixa();
    let mut s = simular(&Insumos {
        empresa: &p.nome,
        anexo: &e.anexo_aplicado,
        rbt12: e.rbt12,
        compras_creditaveis: p.compras,
        fracao_b2b: fracao_b2b.unwrap_or(estimada),
        parametros,
    })
    .map_err(ErroSimples::Invalido)?;
    s.premissas.insert(0, format!("Compras com crédito = custos e despesas sem folha, impostos e financeiras de 12 meses: {}.", crate::simples::brl(p.compras)));
    if fracao_b2b.is_none() {
        s.premissas.insert(0, premissa_b2b(&p.vendas));
    }
    if e.meses_base > 0 && e.meses_base < 12 {
        s.premissas.insert(0, format!("Só {} meses com receita: receita e compras anualizadas (média × 12).", e.meses_base));
    }
    Ok(s)
}

/// Simula ficar no DAS × recolher IBS/CBS por fora com os 12 meses anteriores à competência.
pub async fn simular_cliente(
    pool: &SqlitePool,
    cliente_id: i64,
    competencia: &str,
    fracao_b2b: Option<f64>,
    parametros: Parametros,
) -> Result<Simulacao, ErroSimples> {
    simular_preparado(&preparar(pool, cliente_id, competencia).await?, fracao_b2b, parametros)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn simula_a_padaria_com_conta_e_lei() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let padaria = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        crate::simples::configurar(&pool, padaria, Some("I"), false).await.unwrap();
        let comp = crate::metricas::competencia_padrao(&pool, padaria).await.unwrap();
        let s = simular_cliente(&pool, padaria, &comp, None, Parametros::default()).await.unwrap();
        assert_eq!(s.anexo, "I");
        assert!(s.dentro.custo_empresa > 0.0 && s.por_fora.custo_empresa > 0.0);
        // vendas a empresas estimadas pelos compradores (Ltda, ME), com a faixa dos sem identificação
        assert!(s.premissas.iter().any(|p| p.starts_with("Vendas a empresas estimadas em")), "{:?}", s.premissas);
        assert!(s.fracao_b2b > 0.2 && s.fracao_b2b < 0.6, "{}", s.fracao_b2b);
        assert!(s.premissas.iter().any(|p| p.starts_with("Compras com crédito")));
        assert!(!s.legislacao.is_empty());
        let s2 = simular_cliente(&pool, padaria, &comp, Some(1.0), Parametros::default()).await.unwrap();
        assert!(s2.credito_extra > s.credito_extra);
        assert!(!s2.premissas.iter().any(|p| p.starts_with("Vendas a empresas")));
    }

    #[tokio::test]
    async fn decisao_de_marco_so_com_os_clientes_do_simples() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let ids: Vec<i64> = crate::demo::carregar_demo(&pool, &cofre).await.unwrap().iter().map(|c| c.id).collect();
        let simples: Vec<i64> = sqlx::query_scalar("SELECT id FROM clientes WHERE regime_tributario = 'simples_nacional'").fetch_all(&pool).await.unwrap();
        assert!(!simples.is_empty() && simples.len() < ids.len());
        let hoje = chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let d = decisao_carteira(&pool, &ids, hoje).await.unwrap();
        assert_eq!(d.janela.abre, "2027-03-01");
        assert_eq!(d.itens.len(), simples.len());
        assert_eq!(d.totais.clientes_simples, simples.len());
        let t = &d.totais;
        assert_eq!(t.optar_por_fora + t.avaliar_com_clientes + t.ficar_no_das + t.confirmar_vendas + t.sem_dados, t.clientes_simples);
        for l in &d.itens {
            let dec = l.decisao.as_ref().unwrap_or_else(|| panic!("{}: {:?}", l.cliente, l.motivo));
            assert!(dec.b2b_minima <= dec.b2b_estimada && dec.b2b_estimada <= dec.b2b_maxima);
            // o semestre é metade da conta anual do simulador, com a parte estimada
            let s = simular_cliente(&pool, l.cliente_id, &l.competencia, None, Parametros::default()).await.unwrap();
            assert!((dec.economia_semestre + s.custo_extra / 2.0).abs() < 0.01);
            assert!((dec.credito_extra_semestre - s.credito_extra / 2.0).abs() < 0.01);
        }
        // só os clientes pedidos entram
        let d1 = decisao_carteira(&pool, &simples[..1], hoje).await.unwrap();
        assert_eq!(d1.itens.len(), 1);
    }
}
