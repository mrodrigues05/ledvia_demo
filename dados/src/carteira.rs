//! Carteira do escritório: todos os clientes numa tela, ordenados por quem
//! precisa de atenção primeiro. Cada sinal é uma regra fixa sobre números do
//! motor (nada de IA aqui): o contador vê por que um cliente está no topo.

use chrono::NaiveDateTime;
use serde::Serialize;
use sqlx::SqlitePool;

use crate::util::formatar_reais;

/// Margem abaixo da qual o mês pede atenção (fração).
pub const MARGEM_BAIXA: f64 = 0.05;
/// Vencidos a receber acima desta fração da receita do mês: atenção; acima de `VENCIDO_CRITICO`, crítico.
pub const VENCIDO_ATENCAO: f64 = 0.10;
pub const VENCIDO_CRITICO: f64 = 0.30;

#[derive(Debug, Clone, Serialize)]
pub struct Sinal {
    /// "critico" | "atencao"
    pub tom: &'static str,
    pub texto: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinhaCarteira {
    pub cliente_id: i64,
    pub nome: String,
    pub competencia: String,
    pub receita: f64,
    pub resultado: f64,
    pub margem: f64,
    pub a_receber_vencido: f64,
    pub a_pagar_vencido: f64,
    /// Status do fechamento da competência: "revisado" | "rascunho" | null (não gerado).
    pub fechamento: Option<String>,
    pub fontes_com_problema: usize,
    pub sinais: Vec<Sinal>,
    /// 3 por sinal crítico + 1 por atenção; ordena a carteira.
    pub prioridade: i64,
}

/// Regras da carteira, sem I/O (testáveis).
#[allow(clippy::too_many_arguments)]
pub fn sinais(
    competencia: &str,
    receita: f64,
    resultado: f64,
    margem: f64,
    vencido: f64,
    fechamento: Option<&str>,
    fontes: &[(&str, String)],
    pendencias: i64,
) -> Vec<Sinal> {
    let mut v = Vec::new();
    let mes = crate::util::parse_competencia(competencia).map(|(a, m)| format!("{m:02}/{a}")).unwrap_or_default();
    if resultado < 0.0 {
        v.push(Sinal { tom: "critico", texto: format!("Prejuízo de {} em {mes}", formatar_reais(-resultado)) });
    } else if receita > 0.0 && margem < MARGEM_BAIXA {
        v.push(Sinal { tom: "atencao", texto: format!("Margem de {:.1}% em {mes}", margem * 100.0).replace('.', ",") });
    }
    if receita > 0.0 && vencido / receita > VENCIDO_ATENCAO {
        let tom = if vencido / receita > VENCIDO_CRITICO { "critico" } else { "atencao" };
        v.push(Sinal { tom, texto: format!("{} a receber vencido", formatar_reais(vencido)) });
    }
    for (estado, nome) in fontes {
        match *estado {
            "com_erro" => v.push(Sinal { tom: "critico", texto: format!("Fonte com erro: {nome}") }),
            "desatualizada" => v.push(Sinal { tom: "atencao", texto: format!("Fonte desatualizada: {nome}") }),
            _ => {}
        }
    }
    match fechamento {
        None => v.push(Sinal { tom: "atencao", texto: format!("Fechamento de {mes} não gerado") }),
        Some("rascunho") => v.push(Sinal { tom: "atencao", texto: format!("Fechamento de {mes} aguardando revisão") }),
        _ => {}
    }
    if pendencias > 0 {
        v.push(Sinal { tom: "atencao", texto: format!("{pendencias} pendências de dados (sem categoria ou não conciliados)") });
    }
    v.sort_by_key(|s| if s.tom == "critico" { 0 } else { 1 });
    v
}

/// Carteira dos clientes informados, da maior prioridade para a menor.
pub async fn carteira(pool: &SqlitePool, clientes: &[i64], agora: NaiveDateTime) -> Result<Vec<LinhaCarteira>, sqlx::Error> {
    let mut linhas = Vec::with_capacity(clientes.len());
    for &id in clientes {
        let Some(cli) = crate::pipeline::obter_cliente(pool, id).await? else { continue };
        let r = crate::metricas::resumo(pool, id, None).await?;
        let fechamento: Option<String> = sqlx::query_scalar("SELECT status FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
            .bind(id)
            .bind(&r.competencia)
            .fetch_optional(pool)
            .await?;
        let saude = crate::agenda::saude(pool, id, agora).await?;
        let fontes: Vec<(&str, String)> = saude.iter().map(|s| (s.estado, s.nome.clone())).collect();
        let pendencias = r.qualidade.sem_categoria + r.qualidade.movimentos_nao_conciliados;
        let s = sinais(&r.competencia, r.receita, r.resultado, r.margem, r.a_receber_vencido, fechamento.as_deref(), &fontes, pendencias);
        let prioridade = s.iter().map(|x| if x.tom == "critico" { 3 } else { 1 }).sum();
        linhas.push(LinhaCarteira {
            cliente_id: id,
            nome: cli.nome,
            competencia: r.competencia,
            receita: r.receita,
            resultado: r.resultado,
            margem: r.margem,
            a_receber_vencido: r.a_receber_vencido,
            a_pagar_vencido: r.a_pagar_vencido,
            fechamento,
            fontes_com_problema: saude.iter().filter(|f| f.estado == "com_erro" || f.estado == "desatualizada").count(),
            sinais: s,
            prioridade,
        });
    }
    linhas.sort_by(|a, b| b.prioridade.cmp(&a.prioridade).then_with(|| a.nome.cmp(&b.nome)));
    Ok(linhas)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn regras_dos_sinais() {
        let s = sinais("2026-11", 100.0, -10.0, -0.1, 40.0, None, &[("com_erro", "Omie".into())], 2);
        assert_eq!(s.iter().filter(|x| x.tom == "critico").count(), 3, "{s:?}");
        assert!(s[0].tom == "critico");
        assert!(s.iter().any(|x| x.texto.contains("não gerado")));
        let ok = sinais("2026-11", 100.0, 20.0, 0.2, 5.0, Some("revisado"), &[("em_dia", "x".into())], 0);
        assert!(ok.is_empty(), "{ok:?}");
        let margem = sinais("2026-11", 100.0, 3.0, 0.03, 0.0, Some("rascunho"), &[], 0);
        assert_eq!(margem.len(), 2);
        assert!(margem[0].texto.starts_with("Margem de 3,0%"));
    }

    #[tokio::test]
    async fn carteira_da_demo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let ids: Vec<i64> = clientes.iter().map(|c| c.id).collect();
        let c = carteira(&pool, &ids, crate::agenda::agora()).await.unwrap();
        assert_eq!(c.len(), 3);
        assert!(c.windows(2).all(|w| w[0].prioridade >= w[1].prioridade));
        assert!(c.iter().all(|l| l.sinais.iter().any(|s| s.texto.contains("não gerado"))));
        assert!(carteira(&pool, &[], crate::agenda::agora()).await.unwrap().is_empty());
    }
}
