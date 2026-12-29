//! Contabilidade em partidas dobradas de um cliente: monta o livro e o
//! contexto a partir da base e entrega ao motor (`motor::contabil`), que gera
//! o diário, o balancete e o razão. Nada de contabilidade é gravado: tudo
//! sai dos títulos atuais, então nunca fica fora de sincronia com a DRE.
//!
//! Para ser rápido com centenas de milhares de títulos:
//! - o balancete sai do **resumo** (`agregado_contabil`, mantido por gatilhos):
//!   uma linha por tipo × categoria × conta bancária × mês de competência ×
//!   mês de pagamento × situação. As regras são as mesmas; só os dias dentro
//!   do mês se perdem, e o balancete é por mês;
//! - o razão e o diário leem o **detalhe só do período** (recorte), com o saldo
//!   anterior tirado do resumo.

use std::collections::HashMap;

use motor::contabil::{ContaBancaria, Contabilidade, Contexto};
use motor::livro::{Empresa, Lancamento, Livro};
use sqlx::SqlitePool;

pub struct Base {
    pub livro: Livro,
    pub contabilidade: Contabilidade,
    /// Só no resumo: a chave de cada linha (tipo|categoria|conta|competência|pagamento|situação),
    /// na posição `-id - 1` do lançamento que ela virou. Liga o resumo aos títulos.
    pub chaves: Vec<String>,
}

impl Base {
    /// Chaves das linhas do resumo cujos lançamentos mexem na conta no período;
    /// `None` se nada mexe (nem a abertura, que não vem de título).
    pub fn chaves_da_conta(&self, codigo: &str, de: &str, ate: &str) -> Result<Option<Vec<String>>, String> {
        let (origens, sem_titulo) = self.contabilidade.origens_da_conta(codigo, de, ate)?;
        if origens.is_empty() && !sem_titulo {
            return Ok(None);
        }
        Ok(Some(origens.into_iter().filter_map(|id| self.chaves.get((-id - 1) as usize).cloned()).collect()))
    }
}

/// Contas bancárias como a contabilidade as vê.
#[derive(Debug, Clone, Default)]
pub struct Bancos {
    /// Uma por conta real, na ordem do cadastro mais antigo, com o saldo inicial.
    pub contas: Vec<ContaBancaria>,
    /// Nome cadastrado → nome da conta na contabilidade (só os que mudam).
    pub apelidos: HashMap<String, String>,
}

impl Bancos {
    pub fn nome<'a>(&'a self, n: &'a str) -> &'a str {
        self.apelidos.get(n).map(String::as_str).unwrap_or(n)
    }
}

/// A mesma conta real costuma chegar com dois nomes: "Itaú" no ERP e
/// "Banco 341 c/c 22113-4" no extrato OFX. Mesmo nome é a mesma conta; e uma
/// conta do extrato cujos movimentos conciliados (pelo menos 3, e 80% ou mais)
/// caem em títulos de outra conta é essa outra conta. O saldo inicial é o do
/// cadastro mais antigo que tem saldo ou data.
pub async fn bancos(pool: &SqlitePool, cliente_id: i64) -> Result<Bancos, sqlx::Error> {
    let cadastro: Vec<(i64, String, f64, Option<String>)> =
        sqlx::query_as("SELECT id, nome, saldo_inicial, data_saldo_inicial FROM contas_bancarias WHERE cliente_id = ? ORDER BY id").bind(cliente_id).fetch_all(pool).await?;
    if cadastro.is_empty() {
        return Ok(Bancos::default());
    }
    let pares: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "WITH conc AS (
           SELECT cm.nome AS extrato, cl.nome AS livro FROM movimentos_bancarios m
           JOIN contas_bancarias cm ON cm.id = m.conta_bancaria_id
           JOIN lancamentos l ON l.id = m.lancamento_id
           JOIN contas_bancarias cl ON cl.id = l.conta_bancaria_id
           WHERE m.cliente_id = ?)
         SELECT extrato, livro, COUNT(*), (SELECT COUNT(*) FROM conc c2 WHERE c2.extrato = conc.extrato) FROM conc
         WHERE extrato <> livro GROUP BY extrato, livro ORDER BY extrato, 3 DESC",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    let mut apelidos: HashMap<String, String> = HashMap::new();
    for (extrato, livro, n, total) in pares {
        if apelidos.contains_key(&extrato) || n < 3 || n * 5 < total * 4 {
            continue;
        }
        apelidos.insert(extrato, livro);
    }
    // sem cadeias: quem é destino não vira apelido de outro
    let destinos: Vec<String> = apelidos.values().cloned().collect();
    apelidos.retain(|k, _| !destinos.contains(k));
    let mut contas: Vec<ContaBancaria> = Vec::new();
    for (_, nome, saldo, data) in &cadastro {
        let final_ = apelidos.get(nome).unwrap_or(nome);
        let centavos = (saldo * 100.0).round() as i64;
        match contas.iter_mut().find(|c| &c.nome == final_) {
            Some(c) => {
                if c.saldo_inicial == 0 && c.data_saldo_inicial.is_none() && (centavos != 0 || data.is_some()) {
                    c.saldo_inicial = centavos;
                    c.data_saldo_inicial = data.clone();
                }
            }
            None => contas.push(ContaBancaria { nome: final_.clone(), saldo_inicial: centavos, data_saldo_inicial: data.clone() }),
        }
    }
    Ok(Bancos { contas, apelidos })
}

fn aplicar_apelidos(lancamentos: &mut [Lancamento], b: &Bancos) {
    if b.apelidos.is_empty() {
        return;
    }
    for l in lancamentos {
        if let Some(n) = l.conta_bancaria.as_ref().and_then(|n| b.apelidos.get(n)) {
            l.conta_bancaria = Some(n.clone());
        }
    }
}

/// Livro sem títulos (empresa e grupos da DRE) e o contexto contábil.
async fn contexto(pool: &SqlitePool, cliente_id: i64) -> Result<Option<(Livro, Contexto, Bancos)>, sqlx::Error> {
    let cli: Option<(String, Option<String>, Option<String>, i64)> =
        sqlx::query_as("SELECT nome, regime_tributario, anexo_simples, fator_r FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?;
    let Some((nome, regime, anexo, fator_r)) = cli else { return Ok(None) };
    let grupos_do_tipo = crate::livro::grupos_do_tipo(pool, cliente_id).await?;
    // ordem estável: a categoria (nome) mais antiga primeiro; novas vão para o fim do grupo
    let categorias: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT nome, tipo, MIN(id) FROM categorias WHERE cliente_id = ? GROUP BY nome, tipo ORDER BY 3").bind(cliente_id).fetch_all(pool).await?;
    let mut ordem: HashMap<String, i64> = HashMap::new();
    for (nome, _, id) in &categorias {
        let e = ordem.entry(nome.clone()).or_insert(*id);
        *e = (*e).min(*id);
    }
    let bancos = bancos(pool, cliente_id).await?;
    let livro = Livro { empresa: Empresa { nome, regime_tributario: regime, anexo_simples: anexo, fator_r: fator_r == 1, ..Default::default() }, grupos_do_tipo, ..Default::default() };
    let ctx = Contexto {
        ordem_categorias: ordem,
        contas_bancarias: bancos.contas.clone(),
        categorias: categorias.into_iter().map(|(n, t, _)| (n, t)).collect(),
    };
    Ok(Some((livro, ctx, bancos)))
}

type LinhaResumo = (String, i64, Option<String>, i64, Option<String>, String, String, String, i64, i64, i64, i64, i64);

/// Contabilidade pelo resumo: para o balancete e o saldo anterior do razão.
pub async fn resumo(pool: &SqlitePool, cliente_id: i64) -> Result<Option<Base>, sqlx::Error> {
    let Some((mut livro, ctx, bancos)) = contexto(pool, cliente_id).await? else { return Ok(None) };
    let linhas: Vec<LinhaResumo> = sqlx::query_as(
        "SELECT a.tipo, a.categoria_id, c.nome, a.conta_bancaria_id, cb.nome, a.competencia, a.pagamento, a.status, a.centavos, a.pagos, a.qtd,
                a.centavos_menos, a.pagos_menos
         FROM agregado_contabil a
         LEFT JOIN categorias c ON c.id = a.categoria_id
         LEFT JOIN contas_bancarias cb ON cb.id = a.conta_bancaria_id
         WHERE a.cliente_id = ? AND a.qtd > 0",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    let mut pagos_sem_data = 0;
    let mut chaves = Vec::with_capacity(linhas.len());
    livro.lancamentos = Vec::with_capacity(linhas.len());
    for (tipo, cat_id, categoria, conta_id, conta, comp, pag, status, centavos, pagos, qtd, centavos_menos, pagos_menos) in linhas {
        if status == "quitado" && pag.is_empty() {
            pagos_sem_data += qtd;
        }
        let chave = format!("{tipo}|{cat_id}|{conta_id}|{comp}|{pag}|{status}");
        // juros e descontos título a título: os pagos a menos numa linha, os demais noutra
        let mut partes = vec![(centavos - centavos_menos, pagos - pagos_menos)];
        if centavos_menos != 0 || pagos_menos != 0 {
            partes.retain(|p| *p != (0, 0));
            partes.push((centavos_menos, pagos_menos));
        }
        for (centavos, pagos) in partes {
            chaves.push(chave.clone());
            livro.lancamentos.push(Lancamento {
                id: -(livro.lancamentos.len() as i64) - 1,
                tipo: tipo.clone(),
                data_competencia: format!("{comp}-01"),
                data_vencimento: None,
                data_pagamento: (!pag.is_empty()).then(|| format!("{pag}-01")),
                centavos,
                centavos_pagos: Some(pagos),
                status: status.clone(),
                descricao: None,
                categoria: categoria.clone(),
                contraparte: None,
                fonte: String::new(),
                local: None,
                bruto: None,
                conta_bancaria: conta.clone(),
            });
        }
    }
    aplicar_apelidos(&mut livro.lancamentos, &bancos);
    let mut contabilidade = Contabilidade::gerar(&livro, &ctx);
    contabilidade.pagos_sem_data = pagos_sem_data;
    Ok(Some(Base { livro, contabilidade, chaves }))
}

type LinhaTitulo = (i64, String, String, Option<String>, Option<String>, f64, Option<f64>, String, Option<String>, Option<String>, Option<String>, Option<String>);

/// Títulos com competência ou pagamento em [ini, fim) (fim exclusivo), ou todos;
/// com `chaves`, só os das linhas do resumo indicadas.
async fn titulos(pool: &SqlitePool, cliente_id: i64, periodo: Option<(&str, &str)>, chaves: Option<&[String]>) -> Result<Vec<Lancamento>, sqlx::Error> {
    let (ini, fim) = periodo.unwrap_or(("", "9999"));
    let chaves = chaves.map(|c| serde_json::to_string(c).unwrap_or_else(|_| "[]".into()));
    // leitura em lote (uma linha JSON): ~10x mais rápida que linha a linha no sqlx
    let linhas: Vec<LinhaTitulo> = crate::util::de_json_em_lote(sqlx::query_scalar(
        "SELECT json_group_array(json_array(l.id, l.tipo, l.data_competencia, l.data_vencimento, l.data_pagamento, l.valor,
                l.valor_pago, l.status, l.descricao, c.nome, cp.nome, cb.nome))
         FROM lancamentos l
         LEFT JOIN categorias c ON c.id = l.categoria_id
         LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id
         LEFT JOIN contas_bancarias cb ON cb.id = l.conta_bancaria_id
         WHERE l.cliente_id = ?1 AND l.status <> 'cancelado'
           AND ((l.data_competencia >= ?2 AND l.data_competencia < ?3) OR (l.data_pagamento >= ?2 AND l.data_pagamento < ?3))
           AND (?4 IS NULL OR l.tipo || '|' || COALESCE(l.categoria_id, 0) || '|' || COALESCE(l.conta_bancaria_id, 0) || '|'
                || substr(l.data_competencia, 1, 7) || '|' || COALESCE(substr(l.data_pagamento, 1, 7), '') || '|' || l.status
                IN (SELECT value FROM json_each(?4)))",
    )
    .bind(cliente_id)
    .bind(ini)
    .bind(fim)
    .bind(chaves)
    .fetch_one(pool)
    .await?)?;
    let centavos = |v: f64| (v * 100.0).round() as i64;
    Ok(linhas
        .into_iter()
        .map(|(id, tipo, comp, venc, pag, valor, pago, status, descricao, categoria, contraparte, conta)| Lancamento {
            id,
            tipo,
            data_competencia: comp,
            data_vencimento: venc,
            data_pagamento: pag,
            centavos: centavos(valor),
            centavos_pagos: pago.map(centavos),
            status,
            descricao,
            categoria,
            contraparte,
            fonte: String::new(),
            local: None,
            bruto: None,
            conta_bancaria: conta,
        })
        .collect())
}

/// Contabilidade só dos títulos que mexem no período (competência ou
/// pagamento entre `de` e `ate`): para as linhas do razão e o diário.
pub async fn recorte(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<Option<Base>, sqlx::Error> {
    recorte_filtrado(pool, cliente_id, de, ate, None).await
}

/// Como `recorte`, só com os títulos das linhas do resumo indicadas (`Base::chaves_da_conta`).
pub async fn recorte_filtrado(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str, chaves: Option<&[String]>) -> Result<Option<Base>, sqlx::Error> {
    let Some((mut livro, ctx, bancos)) = contexto(pool, cliente_id).await? else { return Ok(None) };
    let (Some(ini), Some(fim)) = (Some(format!("{de}-01")), crate::util::somar_meses(ate, 1).map(|m| format!("{m}-01"))) else { return Ok(None) };
    livro.lancamentos = titulos(pool, cliente_id, Some((&ini, &fim)), chaves).await?;
    aplicar_apelidos(&mut livro.lancamentos, &bancos);
    let contabilidade = Contabilidade::gerar(&livro, &ctx);
    Ok(Some(Base { livro, contabilidade, chaves: Vec::new() }))
}

/// Razão de uma conta, rápido mesmo em clientes grandes: saldo e totais pelo
/// resumo; as linhas mês a mês, lendo só os títulos que mexem na conta, até
/// encher `limite`. `Ok(Err(..))`: conta ou período inválido.
pub async fn razao(pool: &SqlitePool, cliente_id: i64, conta: &str, de: &str, ate: &str, limite: usize) -> Result<Option<Result<motor::contabil::Razao, String>>, sqlx::Error> {
    let Some(resumo) = resumo(pool, cliente_id).await? else { return Ok(None) };
    let mut r = match resumo.contabilidade.razao(conta, de, ate, 0) {
        Ok(r) => r,
        Err(e) => return Ok(Some(Err(e))),
    };
    r.total_linhas = 0;
    let mut mes = de.to_string();
    while mes.as_str() <= ate {
        if r.linhas.len() >= limite {
            r.linhas_completas = false;
            break;
        }
        let chaves = match resumo.chaves_da_conta(conta, &mes, &mes) {
            Ok(c) => c,
            Err(e) => return Ok(Some(Err(e))),
        };
        if let Some(chaves) = chaves {
            let anterior = resumo.contabilidade.saldo_antes(conta, &mes).unwrap_or(0);
            if let Some(rec) = recorte_filtrado(pool, cliente_id, &mes, &mes, Some(&chaves)).await?
                && let Ok(m) = rec.contabilidade.razao_recorte(conta, &mes, &mes, limite - r.linhas.len(), anterior)
            {
                r.total_linhas += m.total_linhas;
                r.linhas.extend(m.linhas);
            }
        }
        let Some(prox) = crate::util::somar_meses(&mes, 1) else { break };
        mes = prox;
    }
    Ok(Some(Ok(r)))
}

/// Linhas do resumo que não batem com a soma direta dos títulos (vazio = consistente).
pub async fn divergencias(pool: &SqlitePool, cliente_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "WITH direto AS (
            SELECT tipo, COALESCE(categoria_id, 0) AS categoria_id, COALESCE(conta_bancaria_id, 0) AS conta_bancaria_id,
                   substr(data_competencia, 1, 7) AS competencia, COALESCE(substr(data_pagamento, 1, 7), '') AS pagamento, status,
                   SUM(CAST(ROUND(valor * 100) AS INTEGER)) AS centavos,
                   SUM(CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER)) AS pagos, COUNT(*) AS qtd,
                   SUM(CASE WHEN CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) < CAST(ROUND(valor * 100) AS INTEGER) THEN CAST(ROUND(valor * 100) AS INTEGER) ELSE 0 END) AS centavos_menos,
                   SUM(CASE WHEN CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) < CAST(ROUND(valor * 100) AS INTEGER) THEN CAST(ROUND(valor_pago * 100) AS INTEGER) ELSE 0 END) AS pagos_menos
            FROM lancamentos WHERE cliente_id = ?1 AND status <> 'cancelado' GROUP BY 1, 2, 3, 4, 5, 6),
         agregado AS (SELECT tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status, centavos, pagos, qtd, centavos_menos, pagos_menos
                      FROM agregado_contabil WHERE cliente_id = ?1 AND qtd > 0),
         chaves AS (SELECT tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status FROM direto
                    UNION SELECT tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status FROM agregado)
         SELECT COUNT(*) FROM chaves k
         LEFT JOIN direto d USING (tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status)
         LEFT JOIN agregado a USING (tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status)
         WHERE COALESCE(a.centavos, 0) <> COALESCE(d.centavos, 0) OR COALESCE(a.pagos, 0) <> COALESCE(d.pagos, 0)
            OR COALESCE(a.qtd, 0) <> COALESCE(d.qtd, 0) OR COALESCE(a.centavos_menos, 0) <> COALESCE(d.centavos_menos, 0)
            OR COALESCE(a.pagos_menos, 0) <> COALESCE(d.pagos_menos, 0)",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Contabilidade de todos os títulos, sem resumo: a referência dos testes.
    async fn completa(pool: &SqlitePool, cliente_id: i64) -> Base {
        let (mut livro, ctx, bancos) = contexto(pool, cliente_id).await.unwrap().unwrap();
        livro.lancamentos = titulos(pool, cliente_id, None, None).await.unwrap();
        aplicar_apelidos(&mut livro.lancamentos, &bancos);
        let contabilidade = Contabilidade::gerar(&livro, &ctx);
        Base { livro, contabilidade, chaves: Vec::new() }
    }

    const DE_CONTA: [&str; 5] = ["Partidas dobradas", "Ativo = passivo", "Resultado bate", "Clientes =", "Fornecedores ="];

    /// Em todos os meses de todas as empresas da demo: as conferências de
    /// conta fecham, e o balancete pelo resumo é idêntico ao do detalhe.
    #[tokio::test]
    async fn demo_fecha_e_resumo_igual_ao_detalhe() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        for c in &clientes {
            assert_eq!(divergencias(&pool, c.id).await.unwrap(), 0);
            let cheia = completa(&pool, c.id).await;
            let res = resumo(&pool, c.id).await.unwrap().unwrap();
            let comps = cheia.livro.competencias();
            assert!(!comps.is_empty());
            let mut periodos: Vec<(String, String)> = comps.iter().map(|m| (m.clone(), m.clone())).collect();
            periodos.push((comps[0].clone(), comps.last().unwrap().clone()));
            for (de, ate) in &periodos {
                let a = cheia.contabilidade.balancete(de, ate, &cheia.livro).unwrap();
                let b = res.contabilidade.balancete(de, ate, &res.livro).unwrap();
                for cf in a.conferencias.iter().filter(|cf| DE_CONTA.iter().any(|p| cf.nome.starts_with(p))) {
                    assert!(cf.ok, "{} {de}..{ate}: {} — {}", c.nome, cf.nome, cf.detalhe);
                }
                assert_eq!(a.linhas, b.linhas, "{} {de}..{ate}: resumo diferente do detalhe", c.nome);
                assert_eq!(a.conferencias, b.conferencias, "{} {de}..{ate}", c.nome);
            }
            // razão pelo recorte do período = razão da base inteira
            let ultimo = comps.last().unwrap();
            let rec = recorte(&pool, c.id, ultimo, ultimo).await.unwrap().unwrap();
            let b = res.contabilidade.balancete(ultimo, ultimo, &res.livro).unwrap();
            for l in b.linhas.iter().filter(|l| !l.sintetica) {
                let cheio = cheia.contabilidade.razao(&l.codigo, ultimo, ultimo, 10_000).unwrap();
                let anterior = res.contabilidade.saldo_antes(&l.codigo, ultimo).unwrap();
                // conta criada só quando usada (sem conta bancária): sem título no mês, só o saldo
                let r = match rec.contabilidade.conta(&l.codigo) {
                    Some(_) => rec.contabilidade.razao_recorte(&l.codigo, ultimo, ultimo, 10_000, anterior).unwrap(),
                    None => res.contabilidade.razao(&l.codigo, ultimo, ultimo, 0).unwrap(),
                };
                assert_eq!((r.saldo_anterior, r.debitos, r.creditos, r.saldo_final), (cheio.saldo_anterior, cheio.debitos, cheio.creditos, cheio.saldo_final), "{} {}", c.nome, l.codigo);
                assert_eq!(r.saldo_final, l.saldo_final, "{} {}", c.nome, l.codigo);
                assert_eq!(r.total_linhas, cheio.total_linhas, "{} {}", c.nome, l.codigo);
            }
            assert!(b.linhas.iter().any(|l| l.codigo.starts_with("1.1.1.01.0")), "{}: sem conta bancária no balancete", c.nome);
            // o razão da API (resumo + títulos da conta, mês a mês) = razão da base inteira,
            // linha a linha, num mês e em todo o período, em contas analíticas e sintéticas
            let primeiro = &comps[0];
            for (de, ate) in [(ultimo, ultimo), (primeiro, ultimo)] {
                let todas = res.contabilidade.balancete(de, ate, &res.livro).unwrap();
                for l in &todas.linhas {
                    let cheio = cheia.contabilidade.razao(&l.codigo, de, ate, 100_000).unwrap();
                    let r = razao(&pool, c.id, &l.codigo, de, ate, 100_000).await.unwrap().unwrap().unwrap();
                    let chave = |r: &motor::contabil::Razao| {
                        (r.saldo_anterior, r.debitos, r.creditos, r.saldo_final, r.total_linhas, r.linhas.iter().map(|x| (x.data.clone(), x.historico.clone(), x.contrapartida.clone(), x.debito, x.credito, x.saldo)).collect::<Vec<_>>())
                    };
                    assert_eq!(chave(&r), chave(&cheio), "{} {} {de}..{ate}", c.nome, l.codigo);
                    assert!(r.linhas_completas);
                }
            }
            // página cheia: para de ler e avisa
            let r = razao(&pool, c.id, "1", primeiro, ultimo, 5).await.unwrap().unwrap().unwrap();
            assert_eq!(r.linhas.len(), 5);
            assert!(!r.linhas_completas || r.total_linhas == 5);
        }
    }

    /// Os gatilhos mantêm o resumo certo quando um título muda, é baixado ou some.
    #[tokio::test]
    async fn resumo_acompanha_alteracoes() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM lancamentos WHERE cliente_id = ? ORDER BY id LIMIT 4").bind(c).fetch_all(&pool).await.unwrap();
        sqlx::query("UPDATE lancamentos SET status = 'aberto', data_pagamento = NULL, valor_pago = NULL WHERE id = ?").bind(ids[0]).execute(&pool).await.unwrap();
        sqlx::query("UPDATE lancamentos SET status = 'quitado', data_pagamento = '2026-12-31', valor_pago = valor + 1.23 WHERE id = ?").bind(ids[1]).execute(&pool).await.unwrap();
        sqlx::query("UPDATE lancamentos SET status = 'cancelado' WHERE id = ?").bind(ids[2]).execute(&pool).await.unwrap();
        sqlx::query("DELETE FROM lancamentos WHERE id = ?").bind(ids[3]).execute(&pool).await.unwrap();
        sqlx::query("UPDATE lancamentos SET conta_bancaria_id = NULL WHERE id IN (SELECT id FROM lancamentos WHERE cliente_id = ? AND status = 'quitado' LIMIT 3)")
            .bind(c)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(divergencias(&pool, c).await.unwrap(), 0);
        // e o balancete continua igual ao do detalhe
        let cheia = completa(&pool, c).await;
        let res = resumo(&pool, c).await.unwrap().unwrap();
        let comps = cheia.livro.competencias();
        let (de, ate) = (&comps[0], comps.last().unwrap());
        assert_eq!(cheia.contabilidade.balancete(de, ate, &cheia.livro).unwrap().linhas, res.contabilidade.balancete(de, ate, &res.livro).unwrap().linhas);
    }

    /// Dois títulos na mesma linha do resumo (mesma conta, banco e mês), um pago a mais e outro
    /// a menos: juros e descontos ficam título a título, não só o líquido (demanda M5).
    #[tokio::test]
    async fn juros_e_descontos_titulo_a_titulo_no_resumo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        for tipo in ["receita", "despesa"] {
            let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM lancamentos WHERE cliente_id = ? AND tipo = ? AND status = 'quitado' AND conta_bancaria_id IS NOT NULL ORDER BY id LIMIT 2")
                .bind(c)
                .bind(tipo)
                .fetch_all(&pool)
                .await
                .unwrap();
            sqlx::query(
                "UPDATE lancamentos SET (categoria_id, conta_bancaria_id, data_competencia, data_pagamento) =
                    (SELECT categoria_id, conta_bancaria_id, '2020-01-10', '2020-01-15' FROM lancamentos WHERE id = ?1),
                    valor = 100, valor_pago = CASE WHEN id = ?1 THEN 121.23 ELSE 72.43 END WHERE id IN (?1, ?2)",
            )
            .bind(ids[0])
            .bind(ids[1])
            .execute(&pool)
            .await
            .unwrap();
        }
        assert_eq!(divergencias(&pool, c).await.unwrap(), 0);
        let cheia = completa(&pool, c).await;
        let res = resumo(&pool, c).await.unwrap().unwrap();
        let a = cheia.contabilidade.balancete("2020-01", "2020-01", &cheia.livro).unwrap();
        let b = res.contabilidade.balancete("2020-01", "2020-01", &res.livro).unwrap();
        assert_eq!(a.linhas, b.linhas);
        let mov = |codigo: &str| b.linhas.iter().find(|l| l.codigo == codigo).map(|l| (l.debitos, l.creditos)).unwrap();
        assert_eq!(mov(motor::contabil::JUROS_RECEBIDOS), (0.0, 21.23));
        assert_eq!(mov(motor::contabil::DESCONTOS_CONCEDIDOS), (27.57, 0.0));
        assert_eq!(mov(motor::contabil::JUROS_PAGOS), (21.23, 0.0));
        assert_eq!(mov(motor::contabil::DESCONTOS_OBTIDOS), (0.0, 27.57));
    }
}

#[cfg(test)]
mod medir {
    /// CONTABIL_DB=caminho.db CONTABIL_CLIENTE=5 cargo test --release -p dados medir_etapas -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn medir_etapas() {
        let url = format!("sqlite://{}", std::env::var("CONTABIL_DB").unwrap());
        let cli: i64 = std::env::var("CONTABIL_CLIENTE").unwrap().parse().unwrap();
        let pool = crate::conectar(&url).await.unwrap();
        for _ in 0..2 {
            let t = std::time::Instant::now();
            let base = super::resumo(&pool, cli).await.unwrap().unwrap();
            println!("resumo: {:?} ({} linhas de resumo)", t.elapsed(), base.livro.lancamentos.len());
            let t = std::time::Instant::now();
            let comps = base.livro.competencias();
            let b = base.contabilidade.balancete(comps.last().unwrap(), comps.last().unwrap(), &base.livro).unwrap();
            println!("balancete: {:?} ({} linhas)", t.elapsed(), b.linhas.len());
            let t = std::time::Instant::now();
            let r = super::recorte(&pool, cli, comps.last().unwrap(), comps.last().unwrap()).await.unwrap().unwrap();
            println!("recorte de um mês: {:?} ({} títulos)", t.elapsed(), r.livro.lancamentos.len());
        }
    }
}
