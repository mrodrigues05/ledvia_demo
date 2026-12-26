//! O que ainda falta num mês na hora de aprovar: receita ou despesa em conta sem
//! grupo da DRE, itens pendentes do checklist e mês sem nenhum lançamento, com o
//! valor em R$. É um aviso: quem decide é o contador, que confirma de forma
//! explícita. A confirmação e a lista ficam na auditoria.

use chrono::NaiveDateTime;
use serde::Serialize;
use sqlx::SqlitePool;

use crate::checklist::{self, ErroChecklist};
use crate::util::{formatar_reais, intervalo_mes, qtd};

/// Ação gravada na auditoria quando o mês é aprovado com itens por resolver.
pub const ACAO_COM_PENDENCIAS: &str = "APROVADO COM PENDÊNCIAS";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Pendencia {
    /// sem_lancamento | sem_grupo | checklist
    pub origem: &'static str,
    pub titulo: String,
    pub detalhe: String,
    /// R$ em jogo, em centavos (0 = item sem valor calculado).
    pub centavos: i64,
    /// Onde resolver, na tela.
    pub link: &'static str,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Pendencias {
    pub itens: Vec<Pendencia>,
    /// Soma dos itens, em centavos.
    pub centavos: i64,
}

fn reais(c: i64) -> String {
    formatar_reais(c as f64 / 100.0)
}

impl Pendencias {
    fn nova(itens: Vec<Pendencia>) -> Self {
        let centavos = itens.iter().map(|i| i.centavos).sum();
        Pendencias { itens, centavos }
    }

    /// "falta resolver 6 itens (R$ 36.226,00 em jogo)".
    pub fn resumo(&self) -> String {
        let valor = if self.centavos > 0 { format!(" ({} em jogo)", reais(self.centavos)) } else { String::new() };
        format!("falta resolver {}{valor}", qtd(self.itens.len(), "item", "itens"))
    }

    /// Texto da auditoria: o mês, o resumo e cada item com o seu valor.
    pub fn para_auditoria(&self, competencia: &str) -> String {
        let itens: Vec<String> = self.itens.iter().map(|i| if i.centavos > 0 { format!("{} ({})", i.titulo, reais(i.centavos)) } else { i.titulo.clone() }).collect();
        format!("{competencia}: {}: {}", self.resumo(), itens.join("; "))
    }
}

/// O mês do cliente não tem lançamento valendo (cancelado não conta)?
pub async fn sem_lancamento(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<bool, sqlx::Error> {
    let (ini, fim) = intervalo_mes(competencia).unwrap_or_default();
    let tem: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM lancamentos WHERE cliente_id = ? AND status <> 'cancelado' AND data_competencia >= ? AND data_competencia < ?)",
    )
    .bind(cliente_id)
    .bind(ini)
    .bind(fim)
    .fetch_one(pool)
    .await?;
    Ok(!tem)
}

/// Receita e despesa do mês fora das linhas da DRE: o mesmo valor de "Receitas (Despesas) não classificadas".
async fn sem_grupo(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<Pendencia>, sqlx::Error> {
    let linhas: Vec<(String, String, i64, bool)> = sqlx::query_as(
        "SELECT a.tipo, COALESCE(c.nome, 'lançamentos sem categoria'), SUM(a.centavos), c.id IS NOT NULL FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia = ? AND a.qtd > 0 AND COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'
         GROUP BY a.tipo, a.categoria_id ORDER BY ABS(SUM(a.centavos)) DESC, 2",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    let mut itens = Vec::new();
    for (tipo, titulo, efeito) in [
        ("receita", "Receita sem grupo da DRE", "não entra na receita bruta nem no imposto estimado"),
        ("despesa", "Despesa sem grupo da DRE", "não aparece em custos nem em despesas"),
    ] {
        let contas: Vec<_> = linhas.iter().filter(|(t, ..)| t == tipo).collect();
        let centavos = contas.iter().map(|(_, _, c, _)| c).sum::<i64>().abs();
        if centavos == 0 {
            continue;
        }
        let mut nomes: Vec<String> = contas.iter().take(3).map(|(_, n, ..)| n.clone()).collect();
        if contas.len() > 3 {
            nomes.push(format!("e mais {}", contas.len() - 3));
        }
        // a conta se classifica no plano de contas; o lançamento sem conta, em Saúde dos dados
        let link = if contas.iter().any(|(.., tem_conta)| *tem_conta) { "/plano-contas" } else { "/saude-dados" };
        itens.push(Pendencia { origem: "sem_grupo", titulo: titulo.into(), detalhe: format!("{}: {efeito}", nomes.join(", ")), centavos, link });
    }
    Ok(itens)
}

/// Tudo o que falta no mês para aprovar sem ressalva.
pub async fn pendencias(pool: &SqlitePool, cliente_id: i64, competencia: &str, agora: NaiveDateTime) -> Result<Pendencias, ErroChecklist> {
    let mut itens = Vec::new();
    if sem_lancamento(pool, cliente_id, competencia).await? {
        itens.push(Pendencia {
            origem: "sem_lancamento",
            titulo: "Mês sem nenhum lançamento".into(),
            detalhe: "o fechamento sai zerado; confirme com o cliente que a empresa ficou sem movimento".into(),
            centavos: 0,
            link: "/fontes",
        });
    }
    let sem_grupo = sem_grupo(pool, cliente_id, competencia).await?;
    // os dois itens do checklist que olham o mesmo dinheiro não entram de novo na soma
    let repetidos: &[&str] = if sem_grupo.is_empty() { &[] } else { &["plano_contas", "categorias"] };
    itens.extend(sem_grupo);
    for i in checklist::obter(pool, cliente_id, competencia, agora).await?.itens {
        // "revisado e liberado" é a própria aprovação
        let chave = i.automatica.as_deref().unwrap_or_default();
        if i.situacao != "pendente" || chave == "fechamento_revisado" || repetidos.contains(&chave) {
            continue;
        }
        let (detalhe, centavos, link) = match i.verificacao {
            Some(v) => (v.detalhe, v.centavos, v.link),
            None => (i.descricao.unwrap_or_default(), 0, "/checklist"),
        };
        itens.push(Pendencia { origem: "checklist", titulo: i.titulo, detalhe, centavos, link });
    }
    Ok(Pendencias::nova(itens))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn soma_e_textos() {
        let p = |titulo: &str, centavos| Pendencia { origem: "checklist", titulo: titulo.into(), detalhe: String::new(), centavos, link: "/checklist" };
        let v = Pendencias::nova(vec![p("Receita sem grupo da DRE", 6_029_632), p("Conferir folha", 0)]);
        assert_eq!(v.centavos, 6_029_632);
        assert_eq!(v.resumo(), "falta resolver 2 itens (R$ 60.296,32 em jogo)");
        assert_eq!(
            v.para_auditoria("2026-11"),
            "2026-11: falta resolver 2 itens (R$ 60.296,32 em jogo): Receita sem grupo da DRE (R$ 60.296,32); Conferir folha"
        );
        assert_eq!(Pendencias::nova(vec![p("Conferir folha", 0)]).resumo(), "falta resolver 1 item");
    }
}
