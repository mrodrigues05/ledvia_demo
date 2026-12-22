//! Comparação com empresas do mesmo CNAE (benchmark), calculada em código.
//!
//! Cada empresa entra com os totais da DRE de uma janela de 12 meses. Os
//! indicadores são razões de somas (não média de razões). O grupo é o nível de
//! CNAE mais específico com pelo menos [`MINIMO_EMPRESAS`] outras empresas:
//! subclasse (7 dígitos) → classe (5) → grupo (3) → divisão (2).
//!
//! Privacidade: só saem mediana e quartis, nunca valores de uma empresa do grupo.
//! Empresas de fora da carteira (outros escritórios da rede ou base de referência)
//! só entram se forem pelo menos [`MINIMO_EMPRESAS`]: assim o escritório não
//! consegue deduzir os números de uma empresa alheia a partir das suas.
//!
//! O valor em reais é quanto a empresa ganharia por mês se o indicador estivesse
//! na mediana do grupo: (diferença em pontos) × receita média mensal. É uma
//! comparação, não uma meta: empresas do mesmo CNAE têm portes e modelos diferentes.

use serde::{Deserialize, Serialize};

use crate::simples::{arred, brl, pct};

pub const MINIMO_EMPRESAS: usize = 5;
pub const MINIMO_MESES: u32 = 6;
/// Diferença mínima (por mês) para virar destaque e oportunidade.
pub const IMPACTO_MINIMO_MENSAL: f64 = 300.0;

/// Totais da DRE de uma empresa na janela, em centavos.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Totais {
    pub receita_bruta: i64,
    pub deducoes: i64,
    pub custos: i64,
    pub despesas_operacionais: i64,
    pub despesas_financeiras: i64,
    /// Todas as receitas menos todas as despesas (sem o não operacional).
    pub resultado: i64,
    pub meses: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origem {
    /// Outra empresa da carteira do próprio escritório.
    Carteira,
    /// Empresa de outro escritório que participa da rede (anônima).
    Rede,
    /// Base de referência (ex.: dados de demonstração).
    Referencia,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Amostra {
    pub origem: Origem,
    pub cnae: String,
    pub totais: Totais,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Composicao {
    pub carteira: usize,
    pub rede: usize,
    pub referencia: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Indicador {
    pub chave: String,
    pub rotulo: String,
    /// Fração (0.12 = 12%).
    pub empresa: f64,
    pub mediana: f64,
    pub p25: f64,
    pub p75: f64,
    /// "maior" ou "menor": qual lado é melhor.
    pub melhor_quando: String,
    /// Fração das empresas do grupo que a empresa supera (0 a 1).
    pub supera: f64,
    /// Ganho por mês se estivesse na mediana (só quando está pior que ela).
    pub impacto_mensal: Option<f64>,
    pub frase: String,
    pub passos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Benchmark {
    /// subclasse | classe | grupo | divisao; `None` sem grupo com empresas suficientes.
    pub nivel: Option<String>,
    /// CNAE do grupo, formatado (ex.: "10.91-1").
    pub codigo: Option<String>,
    pub empresas: usize,
    pub composicao: Composicao,
    pub receita_media_mensal: f64,
    pub meses: u32,
    pub indicadores: Vec<Indicador>,
    pub resumo: String,
    pub premissas: Vec<String>,
}

/// Só os dígitos; `None` se não tiver 7.
pub fn normalizar_cnae(s: &str) -> Option<String> {
    let d: String = s.chars().filter(char::is_ascii_digit).collect();
    (d.len() == 7).then_some(d)
}

/// "1091102" → "1091-1/02".
pub fn formatar_cnae(c: &str) -> String {
    if c.len() == 7 { format!("{}-{}/{}", &c[..4], &c[4..5], &c[5..]) } else { c.to_string() }
}

const NIVEIS: &[(&str, usize)] = &[("subclasse", 7), ("classe", 5), ("grupo", 3), ("divisao", 2)];

fn codigo_do_nivel(c: &str, n: usize) -> String {
    match n {
        7 => formatar_cnae(c),
        5 => format!("{}.{}-{}", &c[..2], &c[2..4], &c[4..5]),
        3 => format!("{}.{}", &c[..2], &c[2..3]),
        _ => c[..2].to_string(),
    }
}

pub fn rotulo_nivel(nivel: &str) -> &'static str {
    match nivel {
        "subclasse" => "mesma subclasse CNAE",
        "classe" => "mesma classe CNAE",
        "grupo" => "mesmo grupo CNAE",
        _ => "mesma divisão CNAE",
    }
}

struct Def {
    chave: &'static str,
    rotulo: &'static str,
    maior_melhor: bool,
    valor: fn(&Totais) -> f64,
}

fn razao(a: i64, t: &Totais) -> f64 {
    a as f64 / t.receita_bruta as f64
}

const DEFS: &[Def] = &[
    Def { chave: "margem_bruta", rotulo: "Margem bruta", maior_melhor: true, valor: |t| razao(t.receita_bruta - t.deducoes - t.custos, t) },
    Def { chave: "despesas_operacionais", rotulo: "Despesas operacionais", maior_melhor: false, valor: |t| razao(t.despesas_operacionais, t) },
    Def { chave: "despesas_financeiras", rotulo: "Despesas financeiras", maior_melhor: false, valor: |t| razao(t.despesas_financeiras, t) },
    Def { chave: "margem_liquida", rotulo: "Margem líquida", maior_melhor: true, valor: |t| razao(t.resultado, t) },
];

fn valida(t: &Totais) -> bool {
    t.receita_bruta > 0 && t.meses >= MINIMO_MESES
}

/// Quantil com interpolação linear (o mesmo das planilhas).
fn quantil(ordenados: &[f64], q: f64) -> f64 {
    let pos = q * (ordenados.len() - 1) as f64;
    let (i, f) = (pos.floor() as usize, pos.fract());
    if i + 1 < ordenados.len() { ordenados[i] + f * (ordenados[i + 1] - ordenados[i]) } else { ordenados[i] }
}

/// Escolhe o grupo: o nível mais específico com empresas suficientes.
fn escolher<'a>(cnae: &str, amostras: &'a [Amostra]) -> Option<(&'static str, usize, Vec<&'a Amostra>)> {
    for (nivel, n) in NIVEIS {
        let mesmos: Vec<&Amostra> = amostras.iter().filter(|a| valida(&a.totais) && a.cnae.len() == 7 && a.cnae[..*n] == cnae[..*n]).collect();
        let carteira: Vec<&Amostra> = mesmos.iter().copied().filter(|a| a.origem == Origem::Carteira).collect();
        let fora: Vec<&Amostra> = mesmos.iter().copied().filter(|a| a.origem != Origem::Carteira).collect();
        // de fora da carteira: todas ou nenhuma (menos de 5 permitiria deduzir uma empresa alheia)
        let grupo = if fora.len() >= MINIMO_EMPRESAS { mesmos } else { carteira };
        if grupo.len() >= MINIMO_EMPRESAS {
            return Some((nivel, *n, grupo));
        }
    }
    None
}

/// Compara a empresa com o grupo do mesmo CNAE. `amostras` não deve conter a própria empresa.
pub fn comparar(empresa: &Totais, cnae: &str, amostras: &[Amostra]) -> Benchmark {
    let premissas = vec![
        "Indicadores sobre a receita bruta dos últimos 12 meses (razão das somas, não média de meses).".to_string(),
        format!("Grupo: o nível de CNAE mais específico com pelo menos {MINIMO_EMPRESAS} outras empresas com {MINIMO_MESES} meses ou mais de dados."),
        "Só mediana e quartis do grupo aparecem; nenhuma empresa é identificada.".to_string(),
        "É comparação, não meta: porte, região e modelo de negócio mudam os números. Use para perguntar, não para concluir.".to_string(),
    ];
    let vazio = |resumo: String| Benchmark {
        nivel: None,
        codigo: None,
        empresas: 0,
        composicao: Composicao::default(),
        receita_media_mensal: 0.0,
        meses: empresa.meses,
        indicadores: vec![],
        resumo,
        premissas: premissas.clone(),
    };
    let Some(cnae) = normalizar_cnae(cnae) else {
        return vazio("Informe o CNAE principal da empresa (7 dígitos, como 1091-1/02) para comparar com empresas do mesmo ramo.".into());
    };
    if !valida(empresa) {
        return vazio(format!("A empresa precisa de pelo menos {MINIMO_MESES} meses com receita para a comparação."));
    }
    let Some((nivel, n, grupo)) = escolher(&cnae, amostras) else {
        return vazio(format!(
            "Ainda não há {MINIMO_EMPRESAS} empresas da divisão CNAE {} com dados suficientes para comparar. Com mais clientes do ramo (ou participando da rede de comparação), a comparação aparece.",
            &cnae[..2]
        ));
    };
    let composicao = Composicao {
        carteira: grupo.iter().filter(|a| a.origem == Origem::Carteira).count(),
        rede: grupo.iter().filter(|a| a.origem == Origem::Rede).count(),
        referencia: grupo.iter().filter(|a| a.origem == Origem::Referencia).count(),
    };
    let receita_mensal = arred(empresa.receita_bruta as f64 / 100.0 / empresa.meses as f64, 2);
    let mut indicadores = Vec::new();
    for d in DEFS {
        let mut valores: Vec<f64> = grupo.iter().map(|a| (d.valor)(&a.totais)).collect();
        valores.sort_by(f64::total_cmp);
        let v = arred((d.valor)(empresa), 4);
        let (med, p25, p75) = (arred(quantil(&valores, 0.5), 4), arred(quantil(&valores, 0.25), 4), arred(quantil(&valores, 0.75), 4));
        let pior = |x: f64| if d.maior_melhor { x < v } else { x > v };
        let supera = arred(valores.iter().filter(|x| pior(**x)).count() as f64 / valores.len() as f64, 4);
        let gap = if d.maior_melhor { med - v } else { v - med };
        let impacto = (gap > 0.0).then(|| arred(gap * receita_mensal, 2));
        let mut passos = vec![
            format!("{} da empresa nos últimos {} meses = {}.", d.rotulo, empresa.meses, pct(v, 1)),
            format!("Grupo ({} empresas): mediana {}; metade entre {} e {}.", valores.len(), pct(med, 1), pct(p25.min(p75), 1), pct(p25.max(p75), 1)),
        ];
        let frase = match impacto {
            Some(i) => {
                passos.push(format!("Receita média mensal = {}.", brl(receita_mensal)));
                passos.push(format!("Na mediana: ({} − {}) × {} = {} por mês.", pct(v.max(med), 2), pct(v.min(med), 2), brl(receita_mensal), brl(i)));
                let lado = if d.maior_melhor { "abaixo" } else { "acima" };
                format!("{}: {} da receita, {lado} da mediana do grupo ({}). Na mediana, seriam {} a mais no resultado por mês.", d.rotulo, pct(v, 1), pct(med, 1), brl(i))
            }
            None => format!("{}: {} da receita; melhor que {} do grupo (mediana {}).", d.rotulo, pct(v, 1), pct(supera, 0), pct(med, 1)),
        };
        indicadores.push(Indicador {
            chave: d.chave.into(),
            rotulo: d.rotulo.into(),
            empresa: v,
            mediana: med,
            p25,
            p75,
            melhor_quando: if d.maior_melhor { "maior" } else { "menor" }.into(),
            supera,
            impacto_mensal: impacto,
            frase,
            passos,
        });
    }
    // destaque: o maior ganho possível entre as despesas e a margem bruta (a líquida é a soma delas)
    let destaque = indicadores
        .iter()
        .filter(|i| i.chave != "margem_liquida")
        .filter_map(|i| i.impacto_mensal.filter(|v| *v >= IMPACTO_MINIMO_MENSAL).map(|v| (i, v)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let codigo = codigo_do_nivel(&cnae, n);
    let resumo = match destaque {
        Some((i, v)) => format!(
            "Comparada a {} empresas da {} ({codigo}), o ponto que mais pesa é {}: {} contra {} na mediana, cerca de {} por mês.",
            grupo.len(),
            rotulo_nivel(nivel),
            i.rotulo.to_lowercase(),
            pct(i.empresa, 1),
            pct(i.mediana, 1),
            brl(v)
        ),
        None => format!("Comparada a {} empresas da {} ({codigo}), a empresa está na mediana ou melhor nos principais indicadores.", grupo.len(), rotulo_nivel(nivel)),
    };
    Benchmark {
        nivel: Some(nivel.into()),
        codigo: Some(codigo),
        empresas: grupo.len(),
        composicao,
        receita_media_mensal: receita_mensal,
        meses: empresa.meses,
        indicadores,
        resumo,
        premissas,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Receita 100.000/mês por 12 meses, com custos e despesas em % da receita.
    fn t(custos: f64, desp: f64) -> Totais {
        let r = 120_000_000_i64;
        let c = (r as f64 * custos) as i64;
        let d = (r as f64 * desp) as i64;
        Totais { receita_bruta: r, deducoes: 0, custos: c, despesas_operacionais: d, despesas_financeiras: 0, resultado: r - c - d, meses: 12 }
    }
    fn a(origem: Origem, cnae: &str, custos: f64, desp: f64) -> Amostra {
        Amostra { origem, cnae: cnae.into(), totais: t(custos, desp) }
    }

    #[test]
    fn compara_com_a_mediana_e_mostra_o_valor_em_reais() {
        let pares: Vec<Amostra> = [0.28, 0.30, 0.32, 0.34, 0.36].iter().map(|d| a(Origem::Carteira, "1091102", 0.40, *d)).collect();
        let b = comparar(&t(0.40, 0.40), "1091-1/02", &pares);
        assert_eq!((b.nivel.as_deref(), b.empresas), (Some("subclasse"), 5));
        let d = b.indicadores.iter().find(|i| i.chave == "despesas_operacionais").unwrap();
        assert_eq!((d.empresa, d.mediana, d.p25, d.p75, d.supera), (0.40, 0.32, 0.30, 0.34, 0.0));
        // (40% − 32%) × 100.000 = 8.000 por mês
        assert_eq!(d.impacto_mensal, Some(8000.0));
        assert!(b.resumo.contains("despesas operacionais") && b.resumo.contains("R$ 8.000,00"), "{}", b.resumo);
        let m = b.indicadores.iter().find(|i| i.chave == "margem_bruta").unwrap();
        assert_eq!(m.impacto_mensal, None, "margem bruta igual à do grupo");
    }

    #[test]
    fn sobe_de_nivel_e_protege_empresas_de_fora() {
        // 2 da carteira na subclasse, 3 em outra subclasse da mesma classe: só na classe há 5
        let mut pares: Vec<Amostra> = (0..2).map(|_| a(Origem::Carteira, "1091102", 0.4, 0.3)).collect();
        pares.extend((0..3).map(|_| a(Origem::Carteira, "1091101", 0.4, 0.3)));
        let b = comparar(&t(0.4, 0.3), "1091102", &pares);
        assert_eq!((b.nivel.as_deref(), b.codigo.as_deref()), (Some("classe"), Some("10.91-1")));
        // 4 da rede não entram (menos de 5): sem grupo
        let rede: Vec<Amostra> = (0..4).map(|_| a(Origem::Rede, "4639701", 0.8, 0.1)).collect();
        let b = comparar(&t(0.8, 0.1), "4639701", &rede);
        assert!(b.nivel.is_none() && b.indicadores.is_empty());
        // com 5 da rede + 1 da carteira, entram todas
        let mut rede: Vec<Amostra> = (0..5).map(|_| a(Origem::Rede, "4639701", 0.8, 0.1)).collect();
        rede.push(a(Origem::Carteira, "4639701", 0.8, 0.1));
        let b = comparar(&t(0.8, 0.1), "4639701", &rede);
        assert_eq!(b.composicao, Composicao { carteira: 1, rede: 5, referencia: 0 });
        // CNAE inválido e poucos meses
        assert!(comparar(&t(0.4, 0.3), "109", &pares).resumo.contains("Informe o CNAE"));
        let curta = Totais { meses: 3, ..t(0.4, 0.3) };
        assert!(comparar(&curta, "1091102", &pares).nivel.is_none());
    }
}
