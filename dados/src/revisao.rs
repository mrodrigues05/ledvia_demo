//! O topo do rascunho em três linhas: o que o sistema decidiu sozinho, o que supôs e o que
//! olhar primeiro. Só lê o que já está gravado; cada valor é de um item só, sem totais,
//! porque o mesmo dinheiro pode aparecer em mais de um lugar.

use chrono::NaiveDateTime;
use serde::Serialize;
use sqlx::SqlitePool;

use crate::aprovacao::{self, Pendencias};
use crate::checklist::ErroChecklist;
use crate::util::{formatar_reais, intervalo_mes, qtd};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Parte {
    pub texto: String,
    /// R$ do item, em centavos (0 = é uma contagem, sem valor).
    pub centavos: i64,
    /// Onde está o item, na tela.
    pub link: &'static str,
}

/// Uma linha do resumo. Sem partes, `detalhe` diz que não há nada.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Linha {
    pub partes: Vec<Parte>,
    pub detalhe: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Resumo {
    pub decidi: Linha,
    pub supus: Linha,
    pub olhe: Linha,
}

fn linha(partes: Vec<Parte>, detalhe: String, vazia: &str) -> Linha {
    let detalhe = if partes.is_empty() { vazia.to_string() } else { detalhe };
    Linha { partes, detalhe }
}

/// (lançamentos do mês, os que estão em conta com o grupo dado pelo nome). A conta de planilha
/// importada fica de fora: alguém da equipe conferiu antes de gravar.
/// (lançamentos do mês, classificados pelo nome da conta, classificados na leitura da planilha).
/// Na leitura, o grupo vem das palavras-chave, da memória ou da IA, e o contador o vê antes de gravar.
async fn classificados(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<(i64, i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT COALESCE(SUM(a.qtd), 0),
                COALESCE(SUM(CASE WHEN c.grupo_dre_manual = 0 AND c.grupo_dre <> 'nao_classificado' AND f.tipo <> 'planilha_lida' THEN a.qtd END), 0),
                COALESCE(SUM(CASE WHEN c.grupo_dre_manual = 0 AND c.grupo_dre <> 'nao_classificado' AND f.tipo = 'planilha_lida' THEN a.qtd END), 0)
         FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id LEFT JOIN fontes f ON f.id = c.fonte_id
         WHERE a.cliente_id = ? AND a.competencia = ? AND a.qtd > 0",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_one(pool)
    .await
}

/// (movimentos do extrato no mês, os ligados pela regra de `pipeline::conciliar`: mesmo valor e
/// até 3 dias). O que saiu de um ajuste aprovado não conta: foi uma pessoa que decidiu.
async fn conciliados(pool: &SqlitePool, cliente_id: i64, ini: &str, fim: &str) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(l.id IS NOT NULL), 0)
         FROM movimentos_bancarios m
         LEFT JOIN lancamentos l ON l.id = m.lancamento_id AND l.status = 'quitado'
              AND ABS(COALESCE(l.valor_pago, l.valor) - m.valor) <= 0.011 AND ABS(julianday(l.data_pagamento) - julianday(m.data)) <= 3
              AND m.id NOT IN (SELECT movimento_id FROM ajustes_contabeis WHERE cliente_id = ?1 AND movimento_id IS NOT NULL AND desfeito_em IS NULL)
         WHERE m.cliente_id = ?1 AND m.origem = 'banco' AND m.data >= ?2 AND m.data < ?3",
    )
    .bind(cliente_id)
    .bind(ini)
    .bind(fim)
    .fetch_one(pool)
    .await
}

/// (quantas, centavos) das provisões do mês que ainda valem: o valor é a mediana dos meses anteriores ou o que o escritório informou.
async fn provisoes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(CAST(ROUND(l.valor * 100) AS INTEGER)), 0) FROM lancamentos l
         WHERE l.status = 'aberto' AND l.id IN (SELECT lancamento_id FROM ajustes_contabeis
               WHERE cliente_id = ? AND competencia = ? AND especie = 'provisionar' AND desfeito_em IS NULL)",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_one(pool)
    .await
}

/// Contas do mês com o grupo dado só pelo nome e que nenhum mês aprovado tem, da maior para a
/// menor: (nome, grupo, centavos). Aprovado o mês, a conta deixa de ser suposição.
async fn contas_sem_mes_aprovado(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Vec<(String, String, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT c.nome, c.grupo_dre, ABS(SUM(a.centavos)) AS v
         FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id JOIN fontes f ON f.id = c.fonte_id
         WHERE a.cliente_id = ?1 AND a.competencia = ?2 AND a.qtd > 0
           AND c.grupo_dre_manual = 0 AND c.grupo_dre <> 'nao_classificado' AND f.tipo <> 'planilha_lida'
           AND (c.nome, c.tipo) NOT IN (
               SELECT c2.nome, c2.tipo FROM fechamentos r
               JOIN agregado_mensal a2 ON a2.cliente_id = r.cliente_id AND a2.competencia = r.competencia AND a2.qtd > 0
               JOIN categorias c2 ON c2.id = a2.categoria_id
               WHERE r.cliente_id = ?1 AND r.status = 'revisado' AND r.competencia <> ?2)
         GROUP BY c.nome, c.tipo, c.grupo_dre HAVING v > 0 ORDER BY v DESC, 1",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await
}

/// O maior valor que pede decisão; empate fica com o que vem antes (conta sem grupo, depois checklist).
fn olhe(p: &Pendencias, notas: Option<Parte>) -> Linha {
    let com_valor = p.itens.iter().filter_map(|i| {
        let m = i.maior.as_ref()?;
        // o detalhe explica a pendência inteira: só acompanha o valor quando os dois são o mesmo, e sem repetir
        let repete = m.titulo == i.detalhe || i.detalhe.contains(&formatar_reais(m.centavos as f64 / 100.0));
        let detalhe = if m.centavos == i.centavos && !repete { i.detalhe.clone() } else { String::new() };
        Some((Parte { texto: m.titulo.clone(), centavos: m.centavos, link: m.link }, detalhe))
    });
    // a nota sem receita é consequência da receita sem grupo: não disputa com ela
    let sem_grupo = p.itens.iter().any(|i| i.origem == "sem_grupo");
    let notas = notas.filter(|_| !sem_grupo).map(|n| (n, "o resultado e o imposto estimado saem menores que o real".to_string()));
    let maior = com_valor.chain(notas).reduce(|a, b| if b.0.centavos > a.0.centavos { b } else { a });
    match maior {
        Some((parte, detalhe)) => Linha { partes: vec![parte], detalhe },
        None => match p.itens.first() {
            Some(i) => {
                let mais = match p.itens.len() - 1 {
                    0 => String::new(),
                    n => format!(" e mais {}", qtd(n, "item", "itens")),
                };
                Linha { partes: vec![Parte { texto: i.titulo.clone(), centavos: 0, link: i.link }], detalhe: format!("sem valor calculado{mais}") }
            }
            None => linha(vec![], String::new(), "Nada por resolver neste mês."),
        },
    }
}

/// As três linhas do rascunho do mês.
pub async fn resumo(pool: &SqlitePool, cliente_id: i64, competencia: &str, agora: NaiveDateTime) -> Result<Resumo, ErroChecklist> {
    let (ini, fim) = intervalo_mes(competencia).unwrap_or_default();
    let (total, pelo_nome, na_leitura) = classificados(pool, cliente_id, competencia).await?;
    let (movimentos, ligados) = conciliados(pool, cliente_id, &ini, &fim).await?;
    // as duas leituras demoradas, juntas
    let (notas, pendencias) = tokio::try_join!(
        async { crate::notas::comparar_mes(pool, cliente_id, competencia).await.map_err(ErroChecklist::from) },
        aprovacao::pendencias(pool, cliente_id, competencia, agora),
    )?;

    let n = |v: i64| motor::util::milhar(&v.to_string());
    let mut decidi = Vec::new();
    let mut parte = |n: i64, texto: String, link| {
        if n > 0 {
            decidi.push(Parte { texto, centavos: 0, link });
        }
    };
    parte(pelo_nome, format!("{} de {} classificados pelo nome", n(pelo_nome), qtd(total, "lançamento", "lançamentos")), "/plano-contas");
    parte(na_leitura, format!("{} de {} classificados na leitura da planilha (grupos vistos antes de gravar)", n(na_leitura), qtd(total, "lançamento", "lançamentos")), "/plano-contas");
    parte(ligados, format!("{} de {} do extrato conciliados", n(ligados), qtd(movimentos, "movimento", "movimentos")), "/fontes");
    if let Some(c) = &notas {
        parte(c.casadas as i64, format!("{} de {} com receita", n(c.casadas as i64), qtd(c.notas, "nota", "notas")), "/notas");
    }

    let mut supus = Vec::new();
    let mut detalhe = String::new();
    let contas = contas_sem_mes_aprovado(pool, cliente_id, competencia).await?;
    if let Some((nome, grupo, centavos)) = contas.first() {
        supus.push(Parte { texto: format!("{nome} em {}, só pelo nome da conta", crate::plano_contas::rotulo(grupo)), centavos: *centavos, link: "/plano-contas" });
        detalhe = match contas.len() {
            1 => "conta sem mês aprovado".into(),
            n => format!("a maior de {n} contas sem mês aprovado"),
        };
    }
    let (n, centavos) = provisoes(pool, cliente_id, competencia).await?;
    if n > 0 {
        supus.push(Parte { texto: format!("{} por estimativa, sem o documento", qtd(n, "despesa provisionada", "despesas provisionadas")), centavos, link: "/ajustes" });
    }

    let sem_receita = notas.filter(|n| n.sem_lancamento_centavos > 0).map(|n| Parte {
        texto: format!("{} sem receita lançada", qtd(n.sem_lancamento.len(), "nota de venda", "notas de venda")),
        centavos: n.sem_lancamento_centavos,
        link: "/notas",
    });
    Ok(Resumo {
        decidi: linha(decidi, String::new(), "Nada foi classificado nem conciliado por regra neste mês."),
        supus: linha(supus, detalhe, "Nada entrou por estimativa nem em conta que você ainda não aprovou."),
        olhe: olhe(&pendencias, sem_receita),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::aprovacao::Pendencia;
    use crate::checklist::Maior;

    fn pend(origem: &'static str, titulo: &str, centavos: i64, maior: Option<i64>) -> Pendencia {
        let maior = maior.map(|c| Maior { titulo: format!("maior de {titulo}"), centavos: c, link: "/ajustes" });
        Pendencia { origem, titulo: titulo.into(), detalhe: "detalhe".into(), centavos, link: "/checklist", maior }
    }
    fn nota(centavos: i64) -> Option<Parte> {
        Some(Parte { texto: "notas".into(), centavos, link: "/notas" })
    }

    #[test]
    fn olhe_escolhe_um_item_e_nao_soma() {
        // o extrato soma 900 nos dois lados, mas o maior lado é 500; a receita sem grupo vale 600
        let p = |itens| Pendencias { itens };
        let l = olhe(&p(vec![pend("checklist", "extrato", 900, Some(500)), pend("sem_grupo", "receita", 600, Some(600))]), nota(10_000));
        assert_eq!((l.partes.len(), l.partes[0].centavos, l.partes[0].texto.as_str()), (1, 600, "maior de receita"), "nota sem receita não disputa com receita sem grupo");
        assert_eq!(l.detalhe, "detalhe");
        let l = olhe(&p(vec![pend("checklist", "extrato", 900, Some(500))]), None);
        assert_eq!((l.partes[0].centavos, l.detalhe.as_str()), (500, ""), "o detalhe fala da soma: não acompanha");
        assert_eq!(olhe(&p(vec![pend("checklist", "extrato", 900, Some(500))]), nota(700)).partes[0].link, "/notas");
        // sem valor: o primeiro item; sem item: diz que não há
        let l = olhe(&p(vec![pend("checklist", "folha", 0, None), pend("checklist", "guias", 0, None)]), None);
        assert_eq!((l.partes[0].texto.as_str(), l.partes[0].centavos, l.detalhe.as_str()), ("folha", 0, "sem valor calculado e mais 1 item"));
        let l = olhe(&p(vec![]), None);
        assert_eq!((l.partes.len(), l.detalhe.as_str()), (0, "Nada por resolver neste mês."));
    }

    #[tokio::test]
    async fn conta_classificada_na_leitura_da_planilha_aparece() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let c = clientes[0].id;
        // tudo veio de uma planilha lida: nada "pelo nome", mas também não "nada por regra"
        sqlx::query("UPDATE fontes SET tipo = 'planilha_lida' WHERE cliente_id = ?").bind(c).execute(&pool).await.unwrap();
        let agora = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap().and_hms_opt(10, 0, 0).unwrap();
        let r = resumo(&pool, c, "2026-11", agora).await.unwrap();
        let textos: Vec<&str> = r.decidi.partes.iter().map(|p| p.texto.as_str()).collect();
        assert!(textos.iter().any(|t| t.contains("classificados na leitura da planilha")), "{textos:?}");
        assert!(!textos.iter().any(|t| t.contains("pelo nome")), "{textos:?}");
    }

    #[tokio::test]
    async fn resumo_do_mes_na_demo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('E') RETURNING id").fetch_one(&pool).await.unwrap();
        sqlx::query("UPDATE clientes SET escritorio_id = ?").bind(esc).execute(&pool).await.unwrap();
        let agora = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap().and_hms_opt(10, 0, 0).unwrap();
        let ver = async |id: i64| resumo(&pool, id, "2026-11", agora).await.unwrap();
        let texto = |l: &Linha, link: &str| l.partes.iter().find(|p| p.link == link).map(|p| p.texto.clone()).unwrap_or_default();
        let c = clientes[0].id;

        // os números são os da base: refaz cada contagem por outro caminho
        let conta = async |sql: &'static str| sqlx::query_scalar::<_, i64>(sql).bind(c).fetch_one(&pool).await.unwrap();
        let total = conta("SELECT COUNT(*) FROM lancamentos WHERE cliente_id = ? AND status <> 'cancelado' AND data_competencia LIKE '2026-11%'").await;
        let com_grupo = conta("SELECT COUNT(*) FROM vw_lancamentos WHERE cliente_id = ? AND status <> 'cancelado' AND competencia = '2026-11' AND grupo_dre <> 'nao_classificado'").await;
        let movs = conta("SELECT COUNT(*) FROM movimentos_bancarios WHERE cliente_id = ? AND data LIKE '2026-11%'").await;
        let ligados = conta("SELECT COUNT(lancamento_id) FROM movimentos_bancarios WHERE cliente_id = ? AND data LIKE '2026-11%'").await;
        let a = ver(c).await;
        assert_eq!(texto(&a.decidi, "/plano-contas"), format!("{com_grupo} de {total} lançamentos classificados pelo nome"));
        assert_eq!(texto(&a.decidi, "/fontes"), format!("{ligados} de {movs} movimentos do extrato conciliados"));
        assert!(texto(&a.decidi, "/notas").contains("com receita"));
        let maior = conta("SELECT CAST(ROUND(SUM(valor) * 100) AS INTEGER) FROM vw_lancamentos WHERE cliente_id = ? AND status <> 'cancelado' AND competencia = '2026-11' AND categoria IS NOT NULL GROUP BY categoria ORDER BY 1 DESC LIMIT 1").await;
        assert_eq!((a.supus.partes.len(), a.supus.partes[0].centavos), (1, maior), "{:?}", a.supus);
        assert!(a.olhe.partes.len() == 1 && a.olhe.partes[0].centavos > 0, "{:?}", a.olhe);

        // o contador escolhe o grupo da maior conta: deixa de ser decisão e suposição do sistema
        let (conta_id, usos): (i64, i64) = sqlx::query_as("SELECT c.id, COUNT(*) FROM lancamentos l JOIN categorias c ON c.id = l.categoria_id WHERE l.cliente_id = ? AND l.status <> 'cancelado' AND l.data_competencia LIKE '2026-11%' GROUP BY c.nome ORDER BY SUM(l.valor) DESC LIMIT 1")
            .bind(c).fetch_one(&pool).await.unwrap();
        crate::plano_contas::reclassificar(&pool, c, conta_id, Some("receita_bruta")).await.unwrap();
        // e liga um movimento por um ajuste aprovado
        sqlx::query("INSERT INTO ajustes_contabeis (cliente_id, competencia, especie, descricao, movimento_id, aprovado_por) SELECT cliente_id, '2026-11', 'conciliar', 'x', id, 'ana' FROM movimentos_bancarios WHERE cliente_id = ? AND lancamento_id IS NOT NULL AND data LIKE '2026-11%' LIMIT 1")
            .bind(c).execute(&pool).await.unwrap();
        let b = ver(c).await;
        assert!(texto(&b.decidi, "/plano-contas").starts_with(&format!("{} de {total} ", com_grupo - usos)), "{:?}", b.decidi);
        assert!(texto(&b.decidi, "/fontes").starts_with(&format!("{} de {movs} ", ligados - 1)), "{:?}", b.decidi);
        assert!(b.supus.partes[0].centavos < maior);

        // outubro aprovado confirma as contas que ele tem; aprovar o próprio mês não confirma nada
        let aprovar = async |mes: &str| sqlx::query("INSERT INTO fechamentos (cliente_id, competencia, gerado_por, metricas, explicacao, status) VALUES (?, ?, 'regras', '{}', '{}', 'revisado')").bind(c).bind(mes).execute(&pool).await.unwrap();
        aprovar("2026-11").await;
        assert_eq!(ver(c).await.supus, b.supus);
        aprovar("2026-10").await;
        let d = ver(c).await;
        assert!(d.supus.partes.is_empty() || d.supus.detalhe != b.supus.detalhe, "{:?}", d.supus);

        sqlx::query("DELETE FROM fechamentos WHERE cliente_id = ? AND competencia = '2026-11'").bind(c).execute(&pool).await.unwrap();

        // a provisão aprovada aparece com o valor, sem somar com nada
        let contraparte: i64 = sqlx::query_scalar("SELECT id FROM contrapartes p WHERE cliente_id = ? AND NOT EXISTS (SELECT 1 FROM lancamentos l WHERE l.contraparte_id = p.id AND l.tipo = 'despesa' AND l.data_competencia LIKE '2026-11%') LIMIT 1").bind(c).fetch_one(&pool).await.unwrap();
        let ajuste = crate::ajustes::Ajuste::Provisionar { competencia: "2026-11".into(), contraparte_id: contraparte, centavos: 123_456, categoria_id: None };
        let id = crate::ajustes::executar(&pool, c, &ajuste, "ana", None).await.unwrap();
        let prov = async || ver(c).await.supus.partes.into_iter().find(|p| p.link == "/ajustes");
        assert_eq!(prov().await.unwrap(), Parte { texto: "1 despesa provisionada por estimativa, sem o documento".into(), centavos: 123_456, link: "/ajustes" });
        crate::ajustes::desfazer(&pool, c, id, "ana").await.unwrap();
        assert_eq!(prov().await, None);

        // mês sem nada: as linhas dizem que não há, e a terceira aponta o mês vazio
        let vazio = resumo(&pool, c, "2031-01", agora).await.unwrap();
        assert!(vazio.decidi.partes.is_empty() && vazio.supus.partes.is_empty() && !vazio.decidi.detalhe.is_empty());
        assert!(!vazio.olhe.partes.is_empty());
    }
}
