//! Verificador de números: confere se cada valor que a IA escreveu veio do
//! motor. A IA não faz contas; ela só pode citar números que uma ferramenta
//! devolveu (inclusive a calculadora) ou que o próprio usuário informou.
//!
//! O que é conferido: valores com R$, percentuais e números com separador de
//! milhar ou casas decimais (1.234 / 12,5). Inteiros pequenos sem unidade
//! ("3 meses", "12 lançamentos"), anos e datas ficam de fora.
//!
//! Tolerância: metade da última casa exibida. "R$ 35,8 mil" confere com
//! 35.762,87 (tolerância de R$ 50); "12,7%" confere com a fração 0,1268.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Citado {
    /// Como aparece no texto.
    pub texto: String,
    /// Valor absoluto em unidade natural (reais; para percentuais, pontos percentuais).
    pub valor: f64,
    pub tolerancia: f64,
    pub percentual: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Conferencia {
    pub total: usize,
    pub verificados: usize,
    pub nao_verificados: Vec<String>,
}

impl Conferencia {
    pub fn ok(&self) -> bool {
        self.nao_verificados.is_empty()
    }
}

/// Números de referência: tudo o que as ferramentas devolveram e o que o usuário disse.
#[derive(Debug, Clone, Default)]
pub struct Referencias {
    valores: Vec<f64>,
}

impl Referencias {
    pub fn adicionar_json(&mut self, texto_json: &str) {
        match serde_json::from_str::<Value>(texto_json) {
            Ok(v) => self.percorrer(&v),
            Err(_) => self.adicionar_texto(texto_json),
        }
    }

    /// Números escritos em texto (insights do motor, mensagens do usuário).
    pub fn adicionar_texto(&mut self, texto: &str) {
        for c in extrair(texto, true) {
            self.valores.push(if c.percentual { c.valor / 100.0 } else { c.valor });
        }
    }

    pub fn adicionar(&mut self, v: f64) {
        if v.is_finite() {
            self.valores.push(v.abs());
        }
    }

    fn percorrer(&mut self, v: &Value) {
        match v {
            Value::Number(n) => {
                if let Some(f) = n.as_f64() {
                    self.adicionar(f);
                }
            }
            Value::String(s) => self.adicionar_texto(s),
            Value::Array(a) => a.iter().for_each(|x| self.percorrer(x)),
            Value::Object(o) => {
                for (k, x) in o {
                    self.percorrer(x);
                    if em_centavos(k) {
                        self.adicionar_centavos(x);
                    }
                }
                // resultado de consulta: a coluna diz se o valor está em centavos
                if let (Some(Value::Array(cols)), Some(Value::Array(linhas))) = (o.get("colunas"), o.get("linhas")) {
                    for (i, _) in cols.iter().enumerate().filter(|(_, c)| c.as_str().is_some_and(em_centavos)) {
                        linhas.iter().filter_map(|l| l.get(i)).for_each(|x| self.adicionar_centavos(x));
                    }
                }
            }
            _ => {}
        }
    }

    /// Campo em centavos: em reais o número é 100 vezes menor, e é assim que o texto o mostra.
    fn adicionar_centavos(&mut self, v: &Value) {
        match v {
            Value::Number(n) => {
                if let Some(f) = n.as_f64() {
                    self.adicionar(f / 100.0);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| self.adicionar_centavos(x)),
            _ => {}
        }
    }

    pub fn len(&self) -> usize {
        self.valores.len()
    }

    pub fn is_empty(&self) -> bool {
        self.valores.is_empty()
    }

    fn confere(&self, c: &Citado) -> bool {
        let tol = c.tolerancia + 1e-9;
        self.valores.iter().any(|r| {
            let r = r.abs();
            if c.percentual {
                // fração (0,127 → 12,7%) ou número já em pontos percentuais
                (c.valor - r * 100.0).abs() <= tol || (c.valor - r).abs() <= tol
            } else {
                (c.valor - r).abs() <= tol
            }
        })
    }
}

fn em_centavos(nome: &str) -> bool {
    nome.contains("centavos")
}

/// Confere o texto da IA contra as referências.
pub fn conferir(texto: &str, refs: &Referencias) -> Conferencia {
    let citados = extrair(texto, false);
    let mut nao = Vec::new();
    for c in &citados {
        if !refs.confere(c) && !nao.contains(&c.texto) {
            nao.push(c.texto.clone());
        }
    }
    let nao_verificados_total = citados.iter().filter(|c| nao.contains(&c.texto)).count();
    Conferencia { total: citados.len(), verificados: citados.len() - nao_verificados_total, nao_verificados: nao }
}

/// Um CNPJ com pontuação (numérico ou alfanumérico) começa em `i`.
fn cnpj_escrito(c: &[char], i: usize) -> bool {
    const FORMA: &[u8] = b"AA.AAA.AAA/AAAA-99";
    c.len() >= i + FORMA.len()
        && (i == 0 || !c[i - 1].is_alphanumeric())
        && c.get(i + FORMA.len()).is_none_or(|d| !d.is_alphanumeric())
        && FORMA.iter().zip(&c[i..]).all(|(f, x)| match f {
            b'A' => x.is_ascii_alphanumeric(),
            b'9' => x.is_ascii_digit(),
            f => *x == char::from(*f),
        })
}

/// Extrai números citados. `todos` = inclui inteiros sem unidade (para referências).
pub fn extrair(texto: &str, todos: bool) -> Vec<Citado> {
    let c: Vec<char> = texto.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        // "00.000.000/E08G-12": o pedaço em dígitos de um CNPJ com letras não é um valor
        if cnpj_escrito(&c, i) {
            i += 18;
            continue;
        }
        if !c[i].is_ascii_digit() || (i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_')) {
            i += 1;
            continue;
        }
        let ini = i;
        // corpo: dígitos, '.', ',' (com dígito em seguida)
        let mut fim = i;
        while fim < c.len() && (c[fim].is_ascii_digit() || ((c[fim] == '.' || c[fim] == ',') && c.get(fim + 1).is_some_and(|d| d.is_ascii_digit()))) {
            fim += 1;
        }
        let corpo: String = c[ini..fim].iter().collect();
        i = fim;

        // datas, competências e horários: 2026-11, 15/11/2026, 10:30
        let antes = if ini > 0 { Some(c[ini - 1]) } else { None };
        let depois = c.get(fim).copied();
        let parte_de_data = matches!(antes, Some('/') | Some('-') | Some(':')) && ini >= 2 && c[ini - 2].is_ascii_digit()
            || matches!(depois, Some('/') | Some(':')) && c.get(fim + 1).is_some_and(|d| d.is_ascii_digit())
            || depois == Some('-') && c.get(fim + 1).is_some_and(|d| d.is_ascii_digit());
        if parte_de_data {
            continue;
        }

        let Some((valor_base, casas, formatado)) = interpretar(&corpo) else { continue };

        // prefixo R$ (pode haver espaço ou sinal entre "R$" e o número)
        let ini_reais = (ini.saturating_sub(5)..ini).rev().find(|&k| c[k] == 'R' && c.get(k + 1) == Some(&'$'));
        let reais = ini_reais.is_some();

        // sufixos: " mil", " milhão/milhões", " mi", "%"
        let resto: String = c[fim..(fim + 12).min(c.len())].iter().collect();
        let resto_min = resto.to_lowercase();
        let (escala, mut consumido) = if let Some(r) = resto_min.strip_prefix(' ') {
            if r.starts_with("milhões") || r.starts_with("milhoes") || r.starts_with("milhão") || r.starts_with("milhao") {
                (1e6, 1 + r.chars().take_while(|ch| ch.is_alphabetic()).count())
            } else if r.starts_with("mil") && !r[3..].starts_with(|ch: char| ch.is_alphabetic()) {
                (1e3, 4)
            } else if r.starts_with("mi") && !r[2..].starts_with(|ch: char| ch.is_alphabetic()) {
                (1e6, 3)
            } else {
                (1.0, 0)
            }
        } else {
            (1.0, 0)
        };
        let resto_pos: String = c[(fim + consumido).min(c.len())..].iter().take(2).collect();
        let percentual = resto_pos.starts_with('%') || resto_pos.starts_with(" %");
        if percentual {
            consumido += if resto_pos.starts_with('%') { 1 } else { 2 };
        }
        // "p.p." (pontos percentuais) conta como percentual
        let pp = resto_pos.starts_with(" p") && c[(fim + consumido).min(c.len())..].iter().take(5).collect::<String>().starts_with(" p.p");

        let relevante = reais || percentual || pp || formatado || escala > 1.0;
        let eh_ano = !formatado && (1900.0..=2100.0).contains(&valor_base) && corpo.len() == 4;
        if (!relevante && !todos) || (eh_ano && !reais) {
            continue;
        }
        let fim_txt = (fim + consumido).min(c.len());
        let texto_citado: String = c[ini_reais.unwrap_or(ini)..fim_txt].iter().collect::<String>().trim().to_string();
        out.push(Citado {
            texto: texto_citado,
            valor: valor_base * escala,
            tolerancia: 0.5 * 10f64.powi(-(casas as i32)) * escala,
            percentual: percentual || pp,
        });
    }
    out
}

/// Interpreta "1.234,56", "12,5", "35", "1.234" (pt-BR). Devolve (valor, casas decimais, tinha separador).
fn interpretar(corpo: &str) -> Option<(f64, usize, bool)> {
    let tem_virgula = corpo.contains(',');
    let (inteira, dec) = match corpo.rsplit_once(',') {
        Some((a, b)) if tem_virgula => (a.to_string(), b.to_string()),
        _ => (corpo.to_string(), String::new()),
    };
    // pontos na parte inteira: separador de milhar em pt-BR se grupos de 3;
    // senão (ex.: "2.5" em texto em inglês), trata como decimal
    let grupos: Vec<&str> = inteira.split('.').collect();
    let (inteira, dec) = if grupos.len() > 1 && !tem_virgula && grupos[1..].iter().any(|g| g.len() != 3) {
        if grupos.len() != 2 {
            return None;
        }
        (grupos[0].to_string(), grupos[1].to_string())
    } else {
        (grupos.concat(), dec)
    };
    if dec.contains('.') || dec.contains(',') {
        return None;
    }
    let num = if dec.is_empty() { inteira.clone() } else { format!("{inteira}.{dec}") };
    let v: f64 = num.parse().ok()?;
    Some((v, dec.len(), corpo.contains('.') || corpo.contains(',')))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn refs(json: &str) -> Referencias {
        let mut r = Referencias::default();
        r.adicionar_json(json);
        r
    }

    #[test]
    fn cnpj_com_letras_nao_vira_valor() {
        assert!(extrair("A filial 00.000.000/E08G-12 e a 12.ABC.345/01DE-35 venderam", false).is_empty());
        let v = extrair("CNPJ 00.000.000/E08G-12: vendeu R$ 1.500,00.", false);
        assert_eq!(v.iter().map(|c| c.valor).collect::<Vec<_>>(), vec![1500.0]);
    }

    #[test]
    fn extrai_formatos_brasileiros() {
        let c = extrair("Receita de R$ 455.849,83, queda de 12,7% e R$ 35,8 mil abaixo; -R$ 1.000 no caixa.", false);
        let v: Vec<(f64, bool)> = c.iter().map(|x| (x.valor, x.percentual)).collect();
        assert_eq!(v.len(), 4, "{c:?}");
        assert!((v[0].0 - 455849.83).abs() < 1e-6);
        assert_eq!(v[1], (12.7, true));
        assert!((v[2].0 - 35800.0).abs() < 1e-6);
        assert_eq!(v[3].0, 1000.0);
        assert_eq!(c[2].tolerancia, 50.0);
    }

    #[test]
    fn ignora_datas_anos_e_contagens() {
        let c = extrair("Em 2026-11 (15/11/2026), nos últimos 3 meses, 12 lançamentos, em 2026, às 10:30.", false);
        assert!(c.is_empty(), "{c:?}");
    }

    #[test]
    fn confere_contra_resultados_do_motor() {
        let r = refs(r#"{"receita": 455849.83, "margem": -0.0292, "desvio_resultado": -35762.87,
                       "texto": "Custos: R$ 299.137,97 (+12,7%)"}"#);
        let ok = conferir("Receita R$ 455.849,83, margem -2,9%, R$ 35,8 mil abaixo, custos R$ 299.137,97 (+12,7%).", &r);
        assert!(ok.ok(), "{ok:?}");
        assert_eq!(ok.total, 5);
        let ruim = conferir("A receita foi R$ 460.000,00 e cresceu 15%.", &r);
        assert_eq!(ruim.nao_verificados, vec!["R$ 460.000,00".to_string(), "15%".to_string()]);
        assert_eq!(ruim.verificados, 0);
    }

    #[test]
    fn campo_em_centavos_vale_em_reais() {
        let r = refs(r#"{"resumo": {"notas_centavos": 3505050}, "colunas": ["mes", "venda_centavos"], "linhas": [["2026-11", 1234567]], "qtd": 98700}"#);
        assert!(conferir("Notas de R$ 35.050,50; vendas de R$ 12.345,67.", &r).ok());
        // campo que não é de centavos não ganha essa folga
        assert!(!conferir("Foram R$ 987,00.", &r).ok());
    }

    #[test]
    fn numero_dito_pelo_usuario_vale() {
        let mut r = Referencias::default();
        r.adicionar_texto("E se eu vender R$ 50.000 a mais?");
        assert!(conferir("Com R$ 50.000 a mais...", &r).ok());
    }
}
