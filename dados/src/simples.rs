//! Estimativa do DAS do Simples Nacional, passo a passo.
//!
//! Tabelas da LC 123/2006 com a redação da LC 155/2016 (em vigor desde
//! 2018): alíquota efetiva = (RBT12 × alíquota nominal − parcela a deduzir)
//! ÷ RBT12; DAS = receita bruta do mês × alíquota efetiva. Fator R: folha de
//! 12 meses ÷ RBT12 ≥ 28% leva as atividades sujeitas ao fator R do Anexo V
//! para o Anexo III.
//!
//! É uma ESTIMATIVA para planejamento: não trata segregação de receitas
//! (ST, monofásicos, exportação, ISS retido), sublimite estadual de ICMS/ISS
//! (R$ 3,6 milhões) nem receitas de mais de um anexo. O valor oficial é o do
//! PGDAS-D.

use serde::Serialize;
use sqlx::SqlitePool;

use crate::util::{normalizar_texto, somar_meses};

/// (limite superior da faixa de RBT12, alíquota nominal, parcela a deduzir)
type Faixa = (f64, f64, f64);

pub const ANEXO_I: [Faixa; 6] = [
    (180_000.0, 0.04, 0.0),
    (360_000.0, 0.073, 5_940.0),
    (720_000.0, 0.095, 13_860.0),
    (1_800_000.0, 0.107, 22_500.0),
    (3_600_000.0, 0.143, 87_300.0),
    (4_800_000.0, 0.19, 378_000.0),
];
pub const ANEXO_II: [Faixa; 6] = [
    (180_000.0, 0.045, 0.0),
    (360_000.0, 0.078, 5_940.0),
    (720_000.0, 0.10, 13_860.0),
    (1_800_000.0, 0.112, 22_500.0),
    (3_600_000.0, 0.147, 85_500.0),
    (4_800_000.0, 0.30, 720_000.0),
];
pub const ANEXO_III: [Faixa; 6] = [
    (180_000.0, 0.06, 0.0),
    (360_000.0, 0.112, 9_360.0),
    (720_000.0, 0.135, 17_640.0),
    (1_800_000.0, 0.16, 35_640.0),
    (3_600_000.0, 0.21, 125_640.0),
    (4_800_000.0, 0.33, 648_000.0),
];
pub const ANEXO_IV: [Faixa; 6] = [
    (180_000.0, 0.045, 0.0),
    (360_000.0, 0.09, 8_100.0),
    (720_000.0, 0.102, 12_420.0),
    (1_800_000.0, 0.14, 39_780.0),
    (3_600_000.0, 0.22, 183_780.0),
    (4_800_000.0, 0.33, 828_000.0),
];
pub const ANEXO_V: [Faixa; 6] = [
    (180_000.0, 0.155, 0.0),
    (360_000.0, 0.18, 4_500.0),
    (720_000.0, 0.195, 9_900.0),
    (1_800_000.0, 0.205, 17_100.0),
    (3_600_000.0, 0.23, 62_100.0),
    (4_800_000.0, 0.305, 540_000.0),
];

pub const LIMITE_SIMPLES: f64 = 4_800_000.0;
pub const FATOR_R_MINIMO: f64 = 0.28;

pub fn tabela(anexo: &str) -> Option<&'static [Faixa; 6]> {
    Some(match anexo {
        "I" => &ANEXO_I,
        "II" => &ANEXO_II,
        "III" => &ANEXO_III,
        "IV" => &ANEXO_IV,
        "V" => &ANEXO_V,
        _ => return None,
    })
}

fn arred(v: f64, casas: i32) -> f64 {
    let f = 10f64.powi(casas);
    (v * f).round() / f
}

/// Alíquota efetiva pela tabela: (faixa 1..6, nominal, parcela, efetiva).
/// None acima do limite do Simples.
pub fn aliquota_efetiva(anexo: &str, rbt12: f64) -> Option<(usize, f64, f64, f64)> {
    let t = tabela(anexo)?;
    if rbt12 > LIMITE_SIMPLES {
        return None;
    }
    let (i, &(_, nominal, parcela)) = t.iter().enumerate().find(|(_, (lim, _, _))| rbt12 <= *lim)?;
    // na primeira faixa a efetiva é a nominal (inclusive com RBT12 = 0)
    let efetiva = if rbt12 <= 0.0 { nominal } else { (rbt12 * nominal - parcela) / rbt12 };
    Some((i + 1, nominal, parcela, arred(efetiva, 6)))
}

/// Categorias de despesa que contam como folha no fator R (salários,
/// pró-labore, encargos, férias, 13º, FGTS, INSS patronal).
pub fn e_folha(nome_categoria: &str) -> bool {
    let n = format!(" {} ", normalizar_texto(nome_categoria));
    [" salari", " folha", " pro labore", " prolabore", " pro-labore", " encargos", " fgts", " inss", " ferias", " 13 ", " decimo terceiro", " ordenado"]
        .iter()
        .any(|k| n.contains(k))
}

#[derive(Debug, Clone, Serialize)]
pub struct FatorR {
    pub folha_12m: f64,
    pub razao: f64,
    pub categorias_folha: Vec<String>,
    /// A folha veio informada pelo usuário (e não somada das categorias).
    pub informada: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EstimativaDas {
    pub competencia: String,
    pub estimativa: bool,
    pub anexo_configurado: String,
    pub anexo_aplicado: String,
    pub rbt12: f64,
    /// Meses com receita usados no RBT12 (menos de 12 = início de atividade, proporcionalizado).
    pub meses_base: i64,
    pub faixa: usize,
    pub aliquota_nominal: f64,
    pub parcela_deduzir: f64,
    pub aliquota_efetiva: f64,
    pub receita_mes: f64,
    pub das_estimado: f64,
    pub fator_r: Option<FatorR>,
    /// A conta inteira, em português, com os números.
    pub passos: Vec<String>,
    pub avisos: Vec<String>,
}

fn brl(v: f64) -> String {
    let neg = v < 0.0;
    let c = (v.abs() * 100.0).round() as i64;
    let (int, cent) = (c / 100, c % 100);
    let s = int.to_string();
    let mut com_pontos = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            com_pontos.push('.');
        }
        com_pontos.push(ch);
    }
    format!("{}R$ {com_pontos},{cent:02}", if neg { "−" } else { "" })
}

fn pct(v: f64, casas: usize) -> String {
    format!("{:.*}%", casas, v * 100.0).replace('.', ",")
}

#[derive(Debug, thiserror::Error)]
pub enum ErroSimples {
    #[error("{0}")]
    Invalido(String),
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// Receita bruta (grupo receita_bruta da DRE) por mês, em centavos, de `de` a `ate` inclusive.
async fn receita_bruta_meses(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.competencia, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0
           AND a.tipo = 'receita' AND c.grupo_dre = 'receita_bruta'
         GROUP BY a.competencia ORDER BY a.competencia",
    )
    .bind(cliente_id)
    .bind(de)
    .bind(ate)
    .fetch_all(pool)
    .await
}

/// Estima o DAS do mês. `folha_informada` substitui a folha somada das categorias.
pub async fn estimar(pool: &SqlitePool, cliente_id: i64, competencia: &str, folha_informada: Option<f64>) -> Result<EstimativaDas, ErroSimples> {
    let cfg: Option<(Option<String>, Option<String>, i64)> =
        sqlx::query_as("SELECT regime_tributario, anexo_simples, fator_r FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?;
    let Some((regime, anexo, sujeito_fator_r)) = cfg else { return Err(ErroSimples::Invalido("cliente não encontrado".into())) };
    let Some(anexo) = anexo else {
        return Err(ErroSimples::Invalido("informe o anexo do Simples Nacional da empresa (I a V) nos dados tributários do cliente".into()));
    };
    let mut avisos = vec!["Estimativa para planejamento: confira o valor oficial no PGDAS-D.".to_string()];
    if regime.as_deref().is_some_and(|r| r != "simples_nacional") {
        avisos.push(format!("O regime cadastrado é \"{}\", não Simples Nacional.", regime.unwrap_or_default()));
    }
    let (Some(ini12), Some(fim12)) = (somar_meses(competencia, -12), somar_meses(competencia, -1)) else {
        return Err(ErroSimples::Invalido("competência inválida; use AAAA-MM".into()));
    };
    let meses = receita_bruta_meses(pool, cliente_id, &ini12, &fim12).await?;
    let receita_mes_c: i64 = receita_bruta_meses(pool, cliente_id, competencia, competencia).await?.first().map(|(_, c)| *c).unwrap_or(0);
    let soma12_c: i64 = meses.iter().map(|(_, c)| c).sum();
    let meses_base = meses.len() as i64;
    let mut passos = Vec::new();
    // início de atividade (LC 123, art. 18, §§ 1º-2º): média dos meses × 12
    let rbt12 = if meses_base == 0 {
        avisos.push("Primeiro mês de atividade: o RBT12 usa a receita do próprio mês × 12.".into());
        receita_mes_c as f64 / 100.0 * 12.0
    } else if meses_base < 12 {
        let r = soma12_c as f64 / 100.0 / meses_base as f64 * 12.0;
        passos.push(format!("Há receita em só {meses_base} dos 12 meses anteriores: RBT12 proporcional = {} ÷ {meses_base} × 12 = {}.", brl(soma12_c as f64 / 100.0), brl(r)));
        r
    } else {
        soma12_c as f64 / 100.0
    };
    let rbt12 = arred(rbt12, 2);
    if meses_base >= 12 {
        passos.push(format!("RBT12 (receita bruta de {} a {}) = {}.", mes_br(&ini12), mes_br(&fim12), brl(rbt12)));
    }
    if rbt12 > LIMITE_SIMPLES {
        return Err(ErroSimples::Invalido(format!("RBT12 de {} passa do limite do Simples Nacional ({}).", brl(rbt12), brl(LIMITE_SIMPLES))));
    }
    if rbt12 > 3_600_000.0 {
        avisos.push("RBT12 acima do sublimite de R$ 3,6 milhões: ICMS e ISS passam a ser recolhidos fora do DAS (não tratado nesta estimativa).".into());
    }

    // fator R
    let mut aplicado = anexo.clone();
    let mut fator = None;
    if sujeito_fator_r == 1 {
        let (folha, categorias, informada) = match folha_informada {
            Some(f) => (f, vec![], true),
            None => {
                let linhas: Vec<(String, i64)> = sqlx::query_as(
                    "SELECT c.nome, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
                     WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0 AND a.tipo = 'despesa'
                     GROUP BY c.nome",
                )
                .bind(cliente_id)
                .bind(&ini12)
                .bind(&fim12)
                .fetch_all(pool)
                .await?;
                let folha: Vec<(String, i64)> = linhas.into_iter().filter(|(n, _)| e_folha(n)).collect();
                (folha.iter().map(|(_, c)| *c).sum::<i64>() as f64 / 100.0, folha.into_iter().map(|(n, _)| n).collect(), false)
            }
        };
        let razao = if rbt12 > 0.0 { arred(folha / rbt12, 4) } else { 0.0 };
        aplicado = if razao >= FATOR_R_MINIMO { "III".into() } else { "V".into() };
        passos.push(format!(
            "Fator R = folha de 12 meses ÷ RBT12 = {} ÷ {} = {} → {} 28%, então a atividade é tributada no Anexo {aplicado}.",
            brl(folha),
            brl(rbt12),
            pct(razao, 2),
            if razao >= FATOR_R_MINIMO { "igual ou acima de" } else { "abaixo de" }
        ));
        if !informada && categorias.is_empty() {
            avisos.push("Nenhuma categoria de folha encontrada (salários, pró-labore, encargos): informe a folha de 12 meses para um fator R correto.".into());
        }
        fator = Some(FatorR { folha_12m: arred(folha, 2), razao, categorias_folha: categorias, informada });
    }

    let Some((faixa, nominal, parcela, efetiva)) = aliquota_efetiva(&aplicado, rbt12) else {
        return Err(ErroSimples::Invalido(format!("anexo inválido: {aplicado}")));
    };
    passos.push(format!("Anexo {aplicado}, faixa {faixa}: alíquota nominal {} e parcela a deduzir {}.", pct(nominal, 2), brl(parcela)));
    if rbt12 > 0.0 {
        passos.push(format!(
            "Alíquota efetiva = ({} × {} − {}) ÷ {} = {}.",
            brl(rbt12),
            pct(nominal, 2),
            brl(parcela),
            brl(rbt12),
            pct(efetiva, 4)
        ));
    }
    let receita_mes = receita_mes_c as f64 / 100.0;
    let das = arred(receita_mes * efetiva, 2);
    passos.push(format!("DAS estimado = receita bruta de {} ({}) × {} = {}.", mes_br(competencia), brl(receita_mes), pct(efetiva, 4), brl(das)));
    Ok(EstimativaDas {
        competencia: competencia.to_string(),
        estimativa: true,
        anexo_configurado: anexo,
        anexo_aplicado: aplicado,
        rbt12,
        meses_base,
        faixa,
        aliquota_nominal: nominal,
        parcela_deduzir: parcela,
        aliquota_efetiva: efetiva,
        receita_mes,
        das_estimado: das,
        fator_r: fator,
        passos,
        avisos,
    })
}

fn mes_br(c: &str) -> String {
    crate::util::parse_competencia(c).map(|(a, m)| format!("{m:02}/{a}")).unwrap_or_else(|| c.to_string())
}

/// Grava o anexo do Simples e se a atividade está sujeita ao fator R.
pub async fn configurar(pool: &SqlitePool, cliente_id: i64, anexo: Option<&str>, fator_r: bool) -> Result<(), ErroSimples> {
    if anexo.is_some_and(|a| tabela(a).is_none()) {
        return Err(ErroSimples::Invalido("anexo deve ser I, II, III, IV ou V".into()));
    }
    sqlx::query("UPDATE clientes SET anexo_simples = ?, fator_r = ? WHERE id = ?").bind(anexo).bind(fator_r).bind(cliente_id).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tabelas_da_lc_155() {
        // exemplos conferidos à mão: (RBT12 × nominal − parcela) ÷ RBT12
        assert_eq!(aliquota_efetiva("I", 1_000_000.0), Some((4, 0.107, 22_500.0, 0.0845)));
        assert_eq!(aliquota_efetiva("I", 150_000.0).unwrap().3, 0.04);
        assert_eq!(aliquota_efetiva("III", 360_000.0).unwrap().3, 0.086);
        assert_eq!(aliquota_efetiva("III", 360_000.01).unwrap().0, 3);
        assert_eq!(aliquota_efetiva("V", 500_000.0).unwrap().3, 0.1752);
        assert_eq!(aliquota_efetiva("II", 0.0).unwrap().3, 0.045);
        assert!(aliquota_efetiva("I", 4_800_000.01).is_none());
        assert!(aliquota_efetiva("VI", 1.0).is_none());
        // continuidade: no limite das faixas 1 a 5 as duas fórmulas dão a mesma
        // efetiva (a 6ª salta de propósito: acima de R$ 3,6 mi ICMS/ISS saem do DAS)
        for anexo in ["I", "II", "III", "IV", "V"] {
            let t = tabela(anexo).unwrap();
            for w in t[..5].windows(2) {
                let lim = w[0].0;
                let a = (lim * w[0].1 - w[0].2) / lim;
                let b = (lim * w[1].1 - w[1].2) / lim;
                assert!((a - b).abs() < 1e-9, "anexo {anexo} no limite {lim}: {a} × {b}");
            }
        }
        assert!(e_folha("Salários e ordenados") && e_folha("Pró-labore") && e_folha("FGTS") && e_folha("13º salário"));
        assert!(!e_folha("Aluguel") && !e_folha("Energia elétrica"));
        assert_eq!(brl(1234567.8), "R$ 1.234.567,80");
    }

    #[tokio::test]
    async fn estimativa_sobre_a_demo() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let comp = crate::metricas::resumo(&pool, c, None).await.unwrap().competencia;
        // a demo já vem com o Anexo I na padaria (Simples Nacional)
        assert_eq!(estimar(&pool, c, &comp, None).await.unwrap().anexo_aplicado, "I");
        configurar(&pool, c, None, false).await.unwrap();
        assert!(estimar(&pool, c, &comp, None).await.is_err(), "sem anexo configurado");
        configurar(&pool, c, Some("III"), false).await.unwrap();
        let e = estimar(&pool, c, &comp, None).await.unwrap();
        let (_, _, _, ef) = aliquota_efetiva("III", e.rbt12).unwrap();
        assert_eq!(e.aliquota_efetiva, ef);
        assert!((e.das_estimado - arred(e.receita_mes * ef, 2)).abs() < 0.001);
        assert!(e.passos.last().unwrap().starts_with("DAS estimado"));
        // fator R com folha informada: 30% → Anexo III; 10% → Anexo V
        configurar(&pool, c, Some("V"), true).await.unwrap();
        let alta = estimar(&pool, c, &comp, Some(e.rbt12 * 0.30)).await.unwrap();
        assert_eq!(alta.anexo_aplicado, "III");
        let baixa = estimar(&pool, c, &comp, Some(e.rbt12 * 0.10)).await.unwrap();
        assert_eq!(baixa.anexo_aplicado, "V");
        assert!(baixa.das_estimado > alta.das_estimado);
        assert!(configurar(&pool, c, Some("VII"), false).await.is_err());
    }
}
