//! Conferência de qualidade dos dados: roda depois de cada leitura e mostra, com o valor
//! em reais e a conta, o que parece errado na base do cliente. Tudo calculado em código;
//! nada muda nos dados sem alguém aceitar.
//!
//! Regras:
//! - `extrato_nao_fecha`: o saldo que o banco informa no OFX (LEDGERBAL) contra saldo
//!   inicial + movimentos até a mesma data. Sem saldo inicial, sugere o implícito.
//! - `datas_absurdas`: competência antes de 2000 ou mais de um ano no futuro.
//! - `valor_fora_do_padrao`: lançamento do mês 10 vezes acima da mediana da conta nos 12
//!   meses anteriores (zero a mais digitado, unidade trocada).
//! - `mes_incompleto`: a fonte trouxe muito menos lançamentos no mês do que costuma.
//! - `nota_sem_receita`, `receita_de_nota_cancelada`: as notas fiscais contra a receita
//!   lançada nos últimos três meses.
//! - `totais_divergentes`: o total mensal guardado não bate com a soma dos lançamentos.
//! - `linhas_fora_da_leitura`: linhas da última planilha gravada que tinham valor e ficaram
//!   de fora (data que não existe, valor ilegível). Não entraram na base: só a conferência lembra.
//! - `lancamentos_repetidos`: pares de possíveis duplicados ainda sem decisão.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

/// Valor mínimo (R$) para apontar um lançamento fora do padrão.
pub const MINIMO_FORA_DO_PADRAO: i64 = 100_000;
/// Quantas vezes a mediana da conta.
pub const VEZES_A_MEDIANA: i64 = 10;
/// Mês com menos que esta fração da mediana de lançamentos da fonte.
pub const FRACAO_MES_INCOMPLETO: f64 = 0.4;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Achado {
    pub regra: String,
    /// alta | media | info
    pub gravidade: String,
    pub titulo: String,
    pub mensagem: String,
    /// Quanto está em jogo, em centavos (sempre positivo).
    pub centavos: i64,
    /// A conta, passo a passo.
    pub conta: Vec<String>,
    /// Ação que a tela pode oferecer (ex.: aplicar o saldo inicial sugerido).
    pub acao: Option<Value>,
    /// Meses de que o achado fala (AAAA-MM). Vazio: vale para qualquer mês (extrato, datas impossíveis).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meses: Vec<String>,
}

impl Achado {
    /// O achado é deste mês (ou não é de mês nenhum).
    pub fn do_mes(&self, competencia: &str) -> bool {
        self.meses.is_empty() || self.meses.iter().any(|m| m == competencia)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Conferencia {
    pub calculado_em: Option<String>,
    pub achados: Vec<Achado>,
}

fn brl(c: i64) -> String {
    motor::simples::brl(c as f64 / 100.0)
}

fn mediana(v: &mut [i64]) -> Option<i64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let m = v.len() / 2;
    Some(if v.len().is_multiple_of(2) { (v[m - 1] + v[m]) / 2 } else { v[m] })
}

fn dmy(iso: &str) -> String {
    motor::util::parse_data(iso).map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_else(|| iso.to_string())
}

/// Decisão do extrato (pura): diferença entre o que o banco informa e o que a base soma.
pub fn conferir_extrato(conta: &str, banco_centavos: i64, data: &str, inicial: Option<i64>, movimentos_centavos: i64, conta_id: i64) -> Option<Achado> {
    match inicial {
        None => {
            let implicito = banco_centavos - movimentos_centavos;
            Some(Achado {
                regra: "extrato_nao_fecha".into(),
                gravidade: "media".into(),
                titulo: format!("{conta}: falta o saldo inicial"),
                mensagem: format!(
                    "O banco informa saldo de {} em {}. Sem o saldo inicial, a Ledvia soma só os movimentos ({}) e o caixa parte do número errado. Saldo inicial que fecha com o banco: {}.",
                    brl(banco_centavos), dmy(data), brl(movimentos_centavos), brl(implicito)
                ),
                centavos: implicito.abs(),
                conta: vec![
                    format!("Saldo informado pelo banco no extrato (LEDGERBAL) em {}: {}", dmy(data), brl(banco_centavos)),
                    format!("Movimentos do extrato gravados até essa data: {}", brl(movimentos_centavos)),
                    format!("Saldo inicial = {} − {} = {}", brl(banco_centavos), brl(movimentos_centavos), brl(implicito)),
                ],
                acao: Some(json!({"tipo": "saldo_inicial", "conta_bancaria_id": conta_id, "valor": implicito as f64 / 100.0})),
                meses: vec![],
            })
        }
        Some(ini) => {
            let calculado = ini + movimentos_centavos;
            let dif = banco_centavos - calculado;
            if dif == 0 {
                return None;
            }
            Some(Achado {
                regra: "extrato_nao_fecha".into(),
                gravidade: "alta".into(),
                titulo: format!("{conta}: extrato não fecha"),
                mensagem: format!(
                    "O banco informa {} em {}, a base soma {}: {} de diferença. Falta movimento (extrato incompleto) ou há movimento em duplicidade.",
                    brl(banco_centavos), dmy(data), brl(calculado), brl(dif.abs())
                ),
                centavos: dif.abs(),
                conta: vec![
                    format!("Saldo inicial gravado: {}", brl(ini)),
                    format!("Movimentos até {}: {}", dmy(data), brl(movimentos_centavos)),
                    format!("Saldo pela base = {} + {} = {}", brl(ini), brl(movimentos_centavos), brl(calculado)),
                    format!("Saldo informado pelo banco: {}", brl(banco_centavos)),
                    format!("Diferença = {} − {} = {}", brl(banco_centavos), brl(calculado), brl(dif)),
                ],
                acao: None,
                meses: vec![],
            })
        }
    }
}

async fn extratos(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Achado>, sqlx::Error> {
    // a última versão do registro da conta no OFX traz o saldo informado pelo banco
    let contas: Vec<(i64, String, f64, Option<String>, String)> = sqlx::query_as(
        "SELECT c.id, c.nome, c.saldo_inicial, c.data_saldo_inicial, r.payload
         FROM contas_bancarias c JOIN registros_brutos r ON r.id = c.bruto_id
         WHERE c.cliente_id = ? AND r.entidade = 'conta_ofx'",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    let mut v = Vec::new();
    for (id, nome, ini, data_ini, payload) in contas {
        let p: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
        let (Some(bal), Some(dt)) = (p.get("saldo_balamt").and_then(|x| x.as_str()), p.get("saldo_dtasof").and_then(|x| x.as_str())) else { continue };
        let (Some(bal), Some(data)) = (motor::util::parse_valor(bal), motor::util::parse_data(dt.get(..8).unwrap_or(dt))) else { continue };
        let data = motor::util::iso(data);
        let movs: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(CASE WHEN tipo = 'credito' THEN 1 ELSE -1 END * CAST(ROUND(valor * 100) AS INTEGER)), 0)
             FROM movimentos_bancarios WHERE conta_bancaria_id = ? AND origem = 'banco' AND substr(data, 1, 10) <= ?",
        )
        .bind(id)
        .bind(&data)
        .fetch_one(pool)
        .await?;
        // saldo inicial "informado": tem data, ou é diferente de zero
        let inicial = (data_ini.is_some() || ini != 0.0).then(|| (ini * 100.0).round() as i64);
        v.extend(conferir_extrato(&nome, (bal * 100.0).round() as i64, &data, inicial, movs, id));
    }
    Ok(v)
}

async fn datas_absurdas(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Achado>, sqlx::Error> {
    let (n, c, menor, maior): (i64, i64, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(CAST(ROUND(valor * 100) AS INTEGER)), 0), MIN(data_competencia), MAX(data_competencia)
         FROM lancamentos WHERE cliente_id = ? AND status <> 'cancelado'
           AND (data_competencia < '2000-01-01' OR data_competencia > date('now', '+1 year'))",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await?;
    if n == 0 {
        return Ok(vec![]);
    }
    Ok(vec![Achado {
        regra: "datas_absurdas".into(),
        gravidade: "alta".into(),
        titulo: format!("{} com data impossível", crate::util::qtd(n, "lançamento", "lançamentos")),
        mensagem: format!(
            "{} somando {} têm competência antes de 2000 ou mais de um ano à frente (de {} a {}). Ficam fora dos meses certos: confira a coluna de data na origem.",
            crate::util::qtd(n, "lançamento", "lançamentos"),
            brl(c),
            menor.as_deref().map(dmy).unwrap_or_default(),
            maior.as_deref().map(dmy).unwrap_or_default()
        ),
        centavos: c,
        conta: vec![format!("Lançamentos com competência < 01/01/2000 ou > hoje + 1 ano: {n}, total {}", brl(c))],
        acao: None,
        meses: vec![],
    }])
}

/// (excesso, conta, descrição, data, centavos, mediana, maior, quantos)
type ForaDoPadrao = (i64, String, Option<String>, String, i64, i64, i64, usize);

async fn fora_do_padrao(pool: &SqlitePool, cliente_id: i64, comp: &str) -> Result<Vec<Achado>, sqlx::Error> {
    let Some(inicio) = crate::util::somar_meses(comp, -12) else { return Ok(vec![]) };
    let candidatos: Vec<(i64, i64, String, Option<String>, String, i64)> = crate::util::de_json_em_lote(
        sqlx::query_scalar(
            "SELECT json_group_array(json_array(l.id, l.categoria_id, c.nome, l.descricao, l.data_competencia, CAST(ROUND(l.valor * 100) AS INTEGER)))
             FROM lancamentos l JOIN categorias c ON c.id = l.categoria_id
             WHERE l.cliente_id = ?1 AND l.status <> 'cancelado' AND substr(l.data_competencia, 1, 7) = ?2
               AND CAST(ROUND(l.valor * 100) AS INTEGER) >= ?3",
        )
        .bind(cliente_id)
        .bind(comp)
        .bind(MINIMO_FORA_DO_PADRAO)
        .fetch_one(pool)
        .await?,
    )?;
    if candidatos.is_empty() {
        return Ok(vec![]);
    }
    let cats: Vec<i64> = {
        let mut c: Vec<i64> = candidatos.iter().map(|x| x.1).collect();
        c.sort_unstable();
        c.dedup();
        c
    };
    let historico: Vec<(i64, String)> = sqlx::query_as(
        "SELECT categoria_id, json_group_array(CAST(ROUND(valor * 100) AS INTEGER)) FROM lancamentos
         WHERE cliente_id = ?1 AND status <> 'cancelado' AND categoria_id IN (SELECT value FROM json_each(?2))
           AND data_competencia >= ?3 AND data_competencia < ?4
         GROUP BY categoria_id",
    )
    .bind(cliente_id)
    .bind(serde_json::to_string(&cats).unwrap_or_default())
    .bind(format!("{inicio}-01"))
    .bind(format!("{comp}-01"))
    .fetch_all(pool)
    .await?;
    // (mediana, maior, quantos) da conta nos 12 meses anteriores
    let historicos: std::collections::HashMap<i64, (i64, i64, usize)> = historico
        .into_iter()
        .filter_map(|(cat, j)| {
            let mut v: Vec<i64> = serde_json::from_str(&j).ok()?;
            let n = v.len();
            let maior = v.iter().copied().max().unwrap_or(0);
            (n >= 6).then(|| (cat, (mediana(&mut v).unwrap_or(0), maior, n)))
        })
        .collect();
    let mut fora: Vec<ForaDoPadrao> = candidatos
        .into_iter()
        .filter_map(|(_, cat, nome, desc, data, c)| {
            let (m, maior, n) = *historicos.get(&cat)?;
            fora_do_padrao_puro(c, m, maior).then_some((c - m, nome, desc, data, c, m, maior, n))
        })
        .collect();
    fora.sort_by_key(|x| std::cmp::Reverse(x.0));
    Ok(fora
        .into_iter()
        .take(5)
        .map(|(excesso, conta, desc, data, c, m, maior, n)| Achado {
            regra: "valor_fora_do_padrao".into(),
            gravidade: "media".into(),
            titulo: format!("{conta}: {} fora do padrão", brl(c)),
            mensagem: format!(
                "{} em {}, {} — {} vezes a mediana da conta nos 12 meses anteriores ({}). Zero a mais ou valor de outro lançamento?",
                desc.unwrap_or_else(|| "Lançamento".into()),
                dmy(&data),
                brl(c),
                c / m.max(1),
                brl(m)
            ),
            centavos: excesso,
            conta: vec![
                format!("Mediana de {conta} nos 12 meses antes de {}: {} ({})", motor::simples::mes_br(comp), brl(m), crate::util::qtd(n, "lançamento", "lançamentos")),
                format!("Maior valor da conta no período: {}", brl(maior)),
                format!("Este lançamento: {} (mais de {}× a mediana e mais do dobro do maior)", brl(c), VEZES_A_MEDIANA),
                format!("Acima do padrão: {} − {} = {}", brl(c), brl(m), brl(excesso)),
            ],
            acao: None,
            meses: vec![comp.to_string()],
        })
        .collect())
}

/// Fora do padrão (pura): mais de `VEZES_A_MEDIANA` × a mediana **e** mais do dobro do
/// maior valor já visto na conta. Conta de valor muito variável (vendas) não dispara à toa.
pub fn fora_do_padrao_puro(centavos: i64, mediana: i64, maior: i64) -> bool {
    centavos >= MINIMO_FORA_DO_PADRAO && mediana > 0 && centavos > VEZES_A_MEDIANA * mediana && centavos > 2 * maior
}

/// Mês incompleto de uma fonte (pura): `meses` = (competência, qtd, centavos) dos 6 meses
/// anteriores; `atual` = o mês conferido.
pub fn conferir_mes(fonte: &str, comp: &str, meses: &[(i64, i64)], atual: (i64, i64)) -> Option<Achado> {
    if meses.len() < 3 {
        return None;
    }
    let mut qtds: Vec<i64> = meses.iter().map(|m| m.0).collect();
    let mut somas: Vec<i64> = meses.iter().map(|m| m.1).collect();
    let (mq, ms) = (mediana(&mut qtds)?, mediana(&mut somas)?);
    if mq < 10 || (atual.0 as f64) >= FRACAO_MES_INCOMPLETO * mq as f64 {
        return None;
    }
    let falta = (ms - atual.1).max(0);
    let mes = motor::simples::mes_br(comp);
    Some(Achado {
        regra: "mes_incompleto".into(),
        gravidade: "alta".into(),
        titulo: format!("{fonte}: {mes} parece incompleto"),
        mensagem: format!(
            "{mes} veio com {} ({}); nos meses anteriores a mediana foi de {} ({}). Faltam cerca de {} para o normal: parte do envio pode não ter chegado.",
            crate::util::qtd(atual.0, "lançamento", "lançamentos"),
            brl(atual.1),
            crate::util::qtd(mq, "lançamento", "lançamentos"),
            brl(ms),
            brl(falta)
        ),
        centavos: falta,
        conta: vec![
            format!("Lançamentos da fonte nos {} meses anteriores com dados: mediana de {mq}, mediana de {}", meses.len(), brl(ms)),
            format!("{mes}: {}, {} (menos de {:.0}% da mediana)", crate::util::qtd(atual.0, "lançamento", "lançamentos"), brl(atual.1), FRACAO_MES_INCOMPLETO * 100.0),
            format!("Falta para o normal: {} − {} = {}", brl(ms), brl(atual.1), brl(falta)),
        ],
        acao: None,
        meses: vec![comp.to_string()],
    })
}

async fn meses_incompletos(pool: &SqlitePool, cliente_id: i64, comp: &str) -> Result<Vec<Achado>, sqlx::Error> {
    let Some(inicio) = crate::util::somar_meses(comp, -6) else { return Ok(vec![]) };
    let linhas: Vec<(i64, String, String, i64, i64)> = sqlx::query_as(
        "SELECT l.fonte_id, f.nome, substr(l.data_competencia, 1, 7), COUNT(*), SUM(CAST(ROUND(l.valor * 100) AS INTEGER))
         FROM lancamentos l JOIN fontes f ON f.id = l.fonte_id
         WHERE l.cliente_id = ?1 AND l.status <> 'cancelado' AND l.data_competencia >= ?2 AND l.data_competencia < ?3
         GROUP BY 1, 2, 3 ORDER BY 1, 3",
    )
    .bind(cliente_id)
    .bind(format!("{inicio}-01"))
    .bind(format!("{}-01", crate::util::somar_meses(comp, 1).unwrap_or_default()))
    .fetch_all(pool)
    .await?;
    let mut v = Vec::new();
    let mut i = 0;
    while i < linhas.len() {
        let fonte = linhas[i].0;
        let nome = linhas[i].1.clone();
        let mut anteriores = Vec::new();
        let mut atual = (0, 0);
        while i < linhas.len() && linhas[i].0 == fonte {
            if linhas[i].2 == comp {
                atual = (linhas[i].3, linhas[i].4);
            } else {
                anteriores.push((linhas[i].3, linhas[i].4));
            }
            i += 1;
        }
        v.extend(conferir_mes(&nome, comp, &anteriores, atual));
    }
    Ok(v)
}

async fn totais(pool: &SqlitePool, cliente_id: i64, comp: &str) -> Result<Vec<Achado>, sqlx::Error> {
    let desde = crate::util::somar_meses(comp, -12);
    let div = crate::agregado::divergencias_desde(pool, Some(cliente_id), desde.as_deref()).await?;
    if div.is_empty() {
        return Ok(vec![]);
    }
    let dif: i64 = div.iter().map(|d| ((d.4 - d.5) * 100.0).round().abs() as i64).sum();
    let meses: Vec<String> = {
        let mut m: Vec<String> = div.iter().map(|d| motor::simples::mes_br(&d.1)).collect();
        m.dedup();
        m
    };
    let mut comps: Vec<String> = div.iter().map(|d| d.1.clone()).collect();
    comps.dedup();
    Ok(vec![Achado {
        regra: "totais_divergentes".into(),
        gravidade: "alta".into(),
        titulo: "Totais mensais fora de sincronia".into(),
        mensagem: format!(
            "O total guardado por mês não bate com a soma dos lançamentos em {} ({} de diferença). Peça ao suporte para reconstruir os totais.",
            meses.join(", "),
            brl(dif)
        ),
        centavos: dif,
        conta: div.iter().take(5).map(|d| format!("{} {}: guardado {}, soma direta {}", d.1, d.2, brl((d.4 * 100.0) as i64), brl((d.5 * 100.0) as i64))).collect(),
        acao: None,
        meses: comps,
    }])
}

/// Notas × receita em três meses até `comp`: o que foi faturado e não lançado, e a receita de
/// nota cancelada que continua lançada. Só para quem envia notas e lança receita.
async fn notas(pool: &SqlitePool, cliente_id: i64, comp: &str) -> Result<Vec<Achado>, sqlx::Error> {
    let Some(r) = crate::notas::trimestre(pool, cliente_id, comp).await? else { return Ok(vec![]) };
    let c = &r.resumo;
    let mut v = Vec::new();
    let meses = |ids: &mut dyn Iterator<Item = &i64>| -> Vec<String> {
        ids.map(|id| crate::util::competencia_de(r.notas[id].data)).collect::<std::collections::BTreeSet<_>>().into_iter().collect()
    };
    let linha = |id: &i64| {
        let n = &r.notas[id];
        let quem = n.nome.as_deref().map(|q| format!(" para {q}")).unwrap_or_default();
        format!("Nota {} de {}{quem}: {}", n.numero.as_deref().unwrap_or("sem número"), n.data.format("%d/%m/%Y"), brl(n.centavos))
    };
    let com_total = |mut linhas: Vec<String>, qtd: usize, total: i64| {
        if qtd > linhas.len() {
            linhas.push(format!("mais {}", crate::util::qtd((qtd - linhas.len()) as i64, "nota", "notas")));
        }
        linhas.push(format!("Total: {}", brl(total)));
        linhas
    };
    if c.sem_lancamento_centavos > 0 {
        let n = c.sem_lancamento.len();
        v.push(Achado {
            regra: "nota_sem_receita".into(),
            gravidade: "media".into(),
            titulo: format!("{} sem receita lançada", crate::util::qtd(n as i64, "nota emitida", "notas emitidas")),
            mensagem: format!("{} faturados nos últimos três meses não aparecem na receita. O resultado e o imposto estimado saem menores que o real.", brl(c.sem_lancamento_centavos)),
            centavos: c.sem_lancamento_centavos,
            conta: com_total(c.sem_lancamento.iter().take(5).map(linha).collect(), n, c.sem_lancamento_centavos),
            acao: None,
            meses: meses(&mut c.sem_lancamento.iter()),
        });
    }
    if c.canceladas_lancadas_centavos > 0 {
        let n = c.canceladas_lancadas.len();
        v.push(Achado {
            regra: "receita_de_nota_cancelada".into(),
            gravidade: "media".into(),
            titulo: format!("Receita de {} ainda lançada", crate::util::qtd(n as i64, "nota cancelada", "notas canceladas")),
            mensagem: format!("{} de vendas canceladas continuam na receita e entram na conta do imposto.", brl(c.canceladas_lancadas_centavos)),
            centavos: c.canceladas_lancadas_centavos,
            conta: com_total(c.canceladas_lancadas.iter().take(5).map(|l| linha(&l.notas[0])).collect(), n, c.canceladas_lancadas_centavos),
            acao: None,
            meses: meses(&mut c.canceladas_lancadas.iter().map(|l| &l.notas[0])),
        });
    }
    Ok(v)
}

/// Valor de uma célula de linha descartada, em centavos (ignora datas e texto).
fn valor_da_celula(c: &str) -> Option<i64> {
    let c = c.trim();
    if c.contains('/') || !c.chars().any(|x| x.is_ascii_digit()) || c.chars().any(|x| x.is_alphabetic() && !"RS$rs".contains(x)) {
        return None;
    }
    motor::util::parse_valor(c).map(|v| (v.abs() * 100.0).round() as i64).filter(|v| *v > 0)
}

/// Linhas com valor que a última planilha gravada para o cliente deixou de fora.
async fn linhas_fora(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Achado>, sqlx::Error> {
    let r: Option<(String, String)> = sqlx::query_as(
        "SELECT nome, resultado FROM importacoes i
         WHERE resultado IS NOT NULL AND estado IN ('gravando', 'concluida')
           AND EXISTS (SELECT 1 FROM json_each(i.resultado, '$.empresas') e WHERE json_extract(e.value, '$.cliente_id') = ?)
         ORDER BY i.id DESC LIMIT 1",
    )
    .bind(cliente_id)
    .fetch_optional(pool)
    .await?;
    let Some((arquivo, resultado)) = r else { return Ok(vec![]) };
    let v: Value = serde_json::from_str(&resultado).unwrap_or(Value::Null);
    let fora: Vec<(String, String, String, i64)> = v["descartes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let motivo = d["motivo"].as_str()?;
            if motivo.contains("total") || motivo.contains("separador") {
                return None;
            }
            let conteudo = d["conteudo"].as_str()?.to_string();
            let c = conteudo.split(" | ").filter_map(valor_da_celula).max()?;
            Some((d["local"].as_str().unwrap_or_default().to_string(), motivo.to_string(), conteudo, c))
        })
        .collect();
    Ok(linhas_fora_puro(&arquivo, &fora).into_iter().collect())
}

/// Achado das linhas que ficaram de fora (puro): (local, motivo, conteúdo, centavos).
pub fn linhas_fora_puro(arquivo: &str, fora: &[(String, String, String, i64)]) -> Option<Achado> {
    if fora.is_empty() {
        return None;
    }
    let total: i64 = fora.iter().map(|x| x.3).sum();
    let mut conta: Vec<String> = fora.iter().take(10).map(|(local, motivo, conteudo, c)| format!("{local}: {conteudo} ({motivo}) · {}", brl(*c))).collect();
    if fora.len() > 10 {
        conta.push(format!("e mais {}", crate::util::qtd(fora.len() - 10, "linha", "linhas")));
    }
    conta.push(format!("Total fora da base: {}", brl(total)));
    Some(Achado {
        regra: "linhas_fora_da_leitura".into(),
        gravidade: "media".into(),
        titulo: format!("{} da planilha {} de fora", crate::util::qtd(fora.len(), "linha", "linhas"), if fora.len() == 1 { "ficou" } else { "ficaram" }),
        mensagem: format!(
            "{arquivo}: {} com valor não {} na base ({}). Corrija na planilha e envie de novo, ou lance à mão. Exemplo: {}.",
            crate::util::qtd(fora.len(), "linha", "linhas"),
            if fora.len() == 1 { "entrou" } else { "entraram" },
            brl(total),
            fora[0].2
        ),
        centavos: total,
        conta,
        acao: None,
        meses: vec![],
    })
}

/// Possíveis duplicados sem decisão (na mesma fonte ou entre fontes).
async fn repetidos(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Achado>, sqlx::Error> {
    let pares = crate::duplicidades::listar(pool, cliente_id, 50).await?;
    if pares.is_empty() {
        return Ok(vec![]);
    }
    let total: i64 = pares.iter().map(|p| (p.a.valor.abs() * 100.0).round() as i64).sum();
    let conta = pares
        .iter()
        .take(10)
        .map(|p| format!("{} · {} · {}{}", dmy(&p.a.data), p.a.descricao.clone().unwrap_or_else(|| "sem histórico".into()), brl((p.a.valor.abs() * 100.0).round() as i64), if p.mesma_fonte { " (duas vezes na mesma fonte)" } else { " (em duas fontes)" }))
        .collect();
    Ok(vec![Achado {
        regra: "lancamentos_repetidos".into(),
        gravidade: "media".into(),
        titulo: format!("{} sem decisão", crate::util::qtd(pares.len(), "possível duplicado", "possíveis duplicados")),
        mensagem: format!("Somam {} que podem estar contados duas vezes. Decida cada par em Possíveis duplicidades, logo abaixo.", brl(total)),
        centavos: total,
        conta,
        acao: None,
        meses: vec![],
    }])
}

/// Roda todas as regras e grava o resultado (substitui o anterior do cliente).
pub async fn rodar(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Achado>, sqlx::Error> {
    let comp = crate::metricas::competencia_padrao(pool, cliente_id).await?;
    let mut achados = Vec::new();
    achados.extend(totais(pool, cliente_id, &comp).await?);
    achados.extend(extratos(pool, cliente_id).await?);
    achados.extend(datas_absurdas(pool, cliente_id).await?);
    achados.extend(meses_incompletos(pool, cliente_id, &comp).await?);
    achados.extend(fora_do_padrao(pool, cliente_id, &comp).await?);
    achados.extend(notas(pool, cliente_id, &comp).await?);
    achados.extend(linhas_fora(pool, cliente_id).await?);
    achados.extend(repetidos(pool, cliente_id).await?);
    let peso = |g: &str| match g {
        "alta" => 0,
        "media" => 1,
        _ => 2,
    };
    achados.sort_by(|a, b| peso(&a.gravidade).cmp(&peso(&b.gravidade)).then(b.centavos.cmp(&a.centavos)));
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM conferencias_dados WHERE cliente_id = ?").bind(cliente_id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO conferencias_dados (cliente_id, achados) VALUES (?, ?)")
        .bind(cliente_id)
        .bind(serde_json::to_string(&achados).unwrap_or_default())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    // alerta aos sócios (achados altos novos); falha no alerta não derruba a conferência
    if let Err(e) = crate::saude_dados::alertar_conferencia(pool, cliente_id, &achados).await {
        tracing::warn!(cliente_id, erro = %e, "alerta da conferência falhou");
    }
    Ok(achados)
}

/// O último resultado gravado (sem recalcular).
pub async fn ultima(pool: &SqlitePool, cliente_id: i64) -> Result<Conferencia, sqlx::Error> {
    let linha: Option<(String, String)> = sqlx::query_as("SELECT calculado_em, achados FROM conferencias_dados WHERE cliente_id = ?")
        .bind(cliente_id)
        .fetch_optional(pool)
        .await?;
    Ok(match linha {
        Some((em, j)) => Conferencia { calculado_em: Some(em), achados: serde_json::from_str(&j).unwrap_or_default() },
        None => Conferencia { calculado_em: None, achados: vec![] },
    })
}

/// Aplica o saldo inicial de uma conta (a sugestão do extrato, ou um valor informado).
/// O saldo da conta é saldo inicial + todos os movimentos gravados.
pub async fn definir_saldo_inicial(pool: &SqlitePool, cliente_id: i64, conta_id: i64, valor: f64, data: Option<&str>) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "UPDATE contas_bancarias SET saldo_inicial = ?1,
            -- sem data informada: véspera do primeiro movimento (o saldo é o de antes do extrato)
            data_saldo_inicial = COALESCE(?2,
                (SELECT date(MIN(substr(data, 1, 10)), '-1 day') FROM movimentos_bancarios WHERE conta_bancaria_id = ?3 AND origem = 'banco'), date('now'))
         WHERE id = ?3 AND cliente_id = ?4",
    )
    .bind(crate::util::arred2(valor))
    .bind(data)
    .bind(conta_id)
    .bind(cliente_id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn extrato_sem_saldo_inicial_sugere_o_que_fecha() {
        let a = conferir_extrato("Banco 1", 1_500_000, "2026-11-30", None, 400_000, 7).unwrap();
        assert_eq!(a.acao.unwrap()["valor"], 11_000.0);
        assert!(a.mensagem.contains("R$ 11.000,00"), "{}", a.mensagem);
    }

    #[test]
    fn extrato_fecha_ou_mostra_a_diferenca() {
        assert!(conferir_extrato("B", 1_500_000, "2026-11-30", Some(1_100_000), 400_000, 7).is_none());
        let a = conferir_extrato("B", 1_500_000, "2026-11-30", Some(1_100_000), 380_000, 7).unwrap();
        assert_eq!((a.gravidade.as_str(), a.centavos), ("alta", 20_000));
    }

    #[test]
    fn linha_fora_da_leitura_fica_visivel_com_o_valor() {
        assert_eq!(valor_da_celula("273.85"), Some(27_385));
        assert_eq!(valor_da_celula("R$ 1.180,00"), Some(118_000));
        assert_eq!(valor_da_celula("31/02/2026"), None);
        assert_eq!(valor_da_celula("Caixas para panetone"), None);
        let fora = vec![("Aba Caixa · linha 40".to_string(), "sem data reconhecível".to_string(), "31/02/2026 | Caixas para panetone | 273.85".to_string(), 27_385)];
        let a = linhas_fora_puro("livro.xlsx", &fora).unwrap();
        assert_eq!((a.regra.as_str(), a.centavos), ("linhas_fora_da_leitura", 27_385));
        assert!(a.mensagem.contains("Caixas para panetone") && a.titulo.starts_with("1 linha"));
        assert!(linhas_fora_puro("livro.xlsx", &[]).is_none());
    }

    #[test]
    fn fora_do_padrao_exige_mediana_e_maior() {
        assert!(fora_do_padrao_puro(1_500_000, 100_000, 300_000)); // R$ 15 mil numa conta de R$ 1 mil, maior R$ 3 mil
        assert!(!fora_do_padrao_puro(1_500_000, 100_000, 1_200_000)); // já houve R$ 12 mil: venda grande, não erro
        assert!(!fora_do_padrao_puro(90_000, 1_000, 2_000)); // abaixo de R$ 1.000
    }

    #[test]
    fn mes_incompleto_so_com_historico() {
        let normal = [(60, 6_000_000), (55, 5_500_000), (62, 6_100_000)];
        let a = conferir_mes("ERP", "2026-11", &normal, (12, 1_000_000)).unwrap();
        assert_eq!(a.centavos, 5_000_000);
        assert!(conferir_mes("ERP", "2026-11", &normal, (40, 4_000_000)).is_none());
        assert!(conferir_mes("ERP", "2026-11", &normal[..2], (0, 0)).is_none()); // histórico curto
        assert!(conferir_mes("ERP", "2026-11", &[(5, 1), (6, 1), (4, 1)], (0, 0)).is_none()); // fonte pequena
    }

    #[tokio::test]
    async fn demo_sem_alarme_falso_e_extrato_com_saldo_inicial() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        for c in &clientes {
            let a = rodar(&pool, c.id).await.unwrap();
            for x in &a {
                eprintln!("{} | {} | {} | {} | {}", c.nome, x.regra, x.gravidade, x.titulo, x.mensagem);
            }
            assert!(!a.iter().any(|x| x.regra == "totais_divergentes" || x.regra == "datas_absurdas"), "{}: {a:?}", c.nome);
            assert_eq!(ultima(&pool, c.id).await.unwrap().achados, a);
        }
    }

    fn ofx(trns: &[(&str, &str, &str)], saldo: &str) -> crate::fontes::Entrada {
        let t: String = trns
            .iter()
            .map(|(id, data, valor)| format!("<STMTTRN><TRNTYPE>OTHER</TRNTYPE><DTPOSTED>{data}120000</DTPOSTED><TRNAMT>{valor}</TRNAMT><FITID>{id}</FITID><MEMO>M{id}</MEMO></STMTTRN>"))
            .collect();
        let x = format!(
            "<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS><BANKACCTFROM><BANKID>341</BANKID><ACCTID>777</ACCTID></BANKACCTFROM>
             <BANKTRANLIST>{t}</BANKTRANLIST><LEDGERBAL><BALAMT>{saldo}</BALAMT><DTASOF>20261130</DTASOF></LEDGERBAL>
             <AVAILBAL><BALAMT>1.00</BALAMT><DTASOF>20261130</DTASOF></AVAILBAL></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>"
        );
        crate::fontes::Entrada::Arquivo { nome: "extrato.ofx".into(), bytes: x.into_bytes() }
    }

    #[tokio::test]
    async fn extrato_sugere_saldo_inicial_e_reimportar_nao_zera() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let cli = crate::pipeline::criar_cliente(&pool, "Banco Ltda", None, None, None).await.unwrap();
        let f = crate::pipeline::fonte_de_arquivo(&pool, &cofre, cli.id, "ofx", "Extrato").await.unwrap();
        // banco diz R$ 10.000 em 30/11; movimentos somam +R$ 1.500 → saldo inicial R$ 8.500
        let movs = [("a", "20261105", "2000.00"), ("b", "20261110", "-500.00")];
        crate::pipeline::ingerir(&pool, &cofre, f.id, ofx(&movs, "10000.00")).await.unwrap();
        let a = ultima(&pool, cli.id).await.unwrap().achados;
        let ext = a.iter().find(|x| x.regra == "extrato_nao_fecha").expect("sugere saldo inicial");
        let acao = ext.acao.clone().unwrap();
        assert_eq!(acao["valor"], 8_500.0, "{}", ext.mensagem);
        let conta = acao["conta_bancaria_id"].as_i64().unwrap();
        assert!(definir_saldo_inicial(&pool, cli.id, conta, 8_500.0, Some("2026-10-31")).await.unwrap());
        assert!(rodar(&pool, cli.id).await.unwrap().iter().all(|x| x.regra != "extrato_nao_fecha"));

        // novo extrato com um movimento a menos do que o banco considera: não fecha por R$ 300
        let mais = [("a", "20261105", "2000.00"), ("b", "20261110", "-500.00"), ("c", "20261120", "-300.00")];
        crate::pipeline::ingerir(&pool, &cofre, f.id, ofx(&mais[..2], "9700.00")).await.unwrap();
        let a = ultima(&pool, cli.id).await.unwrap().achados;
        let x = a.iter().find(|x| x.regra == "extrato_nao_fecha").expect("extrato não fecha");
        assert_eq!((x.gravidade.as_str(), x.centavos), ("alta", 30_000), "{}", x.mensagem);
        // e reimportar não zerou o saldo inicial informado
        let ini: f64 = sqlx::query_scalar("SELECT saldo_inicial FROM contas_bancarias WHERE id = ?").bind(conta).fetch_one(&pool).await.unwrap();
        assert_eq!(ini, 8_500.0);
        // com o movimento que faltava, fecha
        crate::pipeline::ingerir(&pool, &cofre, f.id, ofx(&mais, "9700.00")).await.unwrap();
        assert!(ultima(&pool, cli.id).await.unwrap().achados.iter().all(|x| x.regra != "extrato_nao_fecha"));
    }
}
