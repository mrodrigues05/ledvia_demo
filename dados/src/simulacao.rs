//! Simulação "e se": parte da DRE real do mês e aplica ajustes (receita
//! +10%, custos −5%, despesa nova de R$ 3.000...). Quem calcula é o motor; a
//! IA só pode pedir a simulação e explicar o resultado.

use sqlx::SqlitePool;

pub use motor::simulacao::*;

/// Lê a DRE do mês e o DAS da base e entrega a conta ao motor (a mesma da página).
pub async fn simular(pool: &SqlitePool, cliente_id: i64, competencia: &str, cenario: &Cenario) -> Result<Simulacao, String> {
    if crate::util::parse_competencia(competencia).is_none() {
        return Err("competência inválida; use AAAA-MM".into());
    }
    // contribuição de cada grupo ao resultado (receita +, despesa −), em centavos
    let contrib = crate::recibo::contribuicoes(pool, cliente_id, competencia).await.map_err(|e| e.to_string())?;
    let das = crate::simples::estimar(pool, cliente_id, competencia, None).await.ok().map(|e| (e.das_estimado, e.aliquota_efetiva));
    motor::simulacao::simular(competencia, &contrib, cenario, das)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn cenarios_sobre_a_demo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let cl = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let comp = crate::metricas::resumo(&pool, cl, None).await.unwrap().competencia;
        let resumo = crate::metricas::resumo(&pool, cl, Some(comp.clone())).await.unwrap();

        // cenário vazio = DRE real
        let s = simular(&pool, cl, &comp, &Cenario::default()).await.unwrap();
        assert!((s.resultado_base - resumo.resultado).abs() < 0.005);
        assert_eq!(s.resultado_base, s.resultado_simulado);

        // +10% de receita, custos acompanhando: resultado sobe 10% da margem de contribuição
        let s = simular(&pool, cl, &comp, &Cenario { receita_pct: Some(0.10), ..Default::default() }).await.unwrap();
        let v = |g: &str| s.linhas.iter().find(|l| l.grupo == g).map(|l| l.base).unwrap_or(0.0);
        let esperado = s.resultado_base + 0.10 * (v("receita_bruta") - v("deducoes") - v("custos"));
        assert!((s.resultado_simulado - esperado).abs() < 0.03, "{} × {esperado}", s.resultado_simulado);

        // despesa nova de R$ 3.000 tira exatamente R$ 3.000
        let s = simular(&pool, cl, &comp, &Cenario { ajustes: vec![AjusteGrupo { grupo: "despesas_operacionais".into(), pct: None, valor: Some(3000.0) }], ..Default::default() }).await.unwrap();
        assert!((s.resultado_base - s.resultado_simulado - 3000.0).abs() < 0.005);

        // no ponto de equilíbrio o resultado é zero
        let base = simular(&pool, cl, &comp, &Cenario::default()).await.unwrap();
        let pe = base.ponto_equilibrio.expect("margem de contribuição positiva na demo");
        let rb = base.linhas.iter().find(|l| l.grupo == "receita_bruta").unwrap().base;
        let s = simular(&pool, cl, &comp, &Cenario { receita_pct: Some(pe / rb - 1.0), ..Default::default() }).await.unwrap();
        assert!(s.resultado_simulado.abs() < 1.0, "resultado no equilíbrio: {}", s.resultado_simulado);

        assert!(simular(&pool, cl, &comp, &Cenario { ajustes: vec![AjusteGrupo { grupo: "x".into(), ..Default::default() }], ..Default::default() }).await.is_err());
    }
}
