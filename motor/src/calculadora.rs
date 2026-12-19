//! Calculadora do motor. A IA não faz contas: quando precisa de um número que
//! nenhuma ferramenta devolveu pronto (uma soma, uma diferença, uma variação),
//! ela envia a expressão para cá e o Rust calcula.
//!
//! Gramática (sem variáveis, sem efeitos colaterais):
//!   expr   := termo (('+' | '-') termo)*
//!   termo  := fator (('*' | '/') fator)*
//!   fator  := ('-' | '+') fator | numero | funcao '(' args ')' | '(' expr ')'
//!   funcoes: soma, media, min, max, abs, arred(x, casas),
//!            variacao(atual, base) = (atual - base) / |base|,
//!            participacao(parte, todo) = parte / todo
//! Números no formato 1234.56 (ponto decimal, sem separador de milhar).

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Resultado {
    pub rotulo: String,
    pub expressao: String,
    pub valor: Option<f64>,
    pub erro: Option<String>,
}

const MAX_TAMANHO: usize = 2000;
const MAX_PROFUNDIDADE: usize = 64;

pub fn avaliar(expressao: &str) -> Result<f64, String> {
    if expressao.len() > MAX_TAMANHO {
        return Err(format!("expressão longa demais (máx. {MAX_TAMANHO} caracteres)"));
    }
    let tokens = tokenizar(expressao)?;
    let mut p = Parser { t: tokens, i: 0, prof: 0 };
    let v = p.expr()?;
    if p.i < p.t.len() {
        return Err(format!("símbolo inesperado: {:?}", p.t[p.i]));
    }
    if !v.is_finite() {
        return Err("resultado não é um número finito (divisão por zero?)".into());
    }
    Ok(v)
}

/// Avalia várias expressões rotuladas; cada uma falha sozinha.
pub fn avaliar_lote(itens: &[(String, String)]) -> Vec<Resultado> {
    itens
        .iter()
        .map(|(rotulo, expressao)| match avaliar(expressao) {
            Ok(v) => Resultado { rotulo: rotulo.clone(), expressao: expressao.clone(), valor: Some(arredondar(v, 10)), erro: None },
            Err(e) => Resultado { rotulo: rotulo.clone(), expressao: expressao.clone(), valor: None, erro: Some(e) },
        })
        .collect()
}

fn arredondar(v: f64, casas: i32) -> f64 {
    let f = 10f64.powi(casas);
    (v * f).round() / f
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    Nome(String),
    Op(char),
}

fn tokenizar(s: &str) -> Result<Vec<Token>, String> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || ch == '.' {
            let ini = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') {
                i += 1;
                if i < c.len() && (c[i] == '-' || c[i] == '+') {
                    i += 1;
                }
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let txt: String = c[ini..i].iter().collect();
            out.push(Token::Num(txt.parse().map_err(|_| format!("número inválido: {txt}"))?));
        } else if ch.is_alphabetic() || ch == '_' {
            let ini = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Token::Nome(c[ini..i].iter().collect::<String>().to_lowercase()));
        } else if "+-*/(),".contains(ch) {
            out.push(Token::Op(ch));
            i += 1;
        } else {
            return Err(format!("caractere não permitido: '{ch}' (use números com ponto decimal e + - * / ( ))"));
        }
    }
    Ok(out)
}

struct Parser {
    t: Vec<Token>,
    i: usize,
    prof: usize,
}

impl Parser {
    fn ver(&self) -> Option<&Token> {
        self.t.get(self.i)
    }
    fn op(&mut self, o: char) -> bool {
        if self.ver() == Some(&Token::Op(o)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Result<f64, String> {
        self.prof += 1;
        if self.prof > MAX_PROFUNDIDADE {
            return Err("expressão aninhada demais".into());
        }
        let mut v = self.termo()?;
        loop {
            if self.op('+') {
                v += self.termo()?;
            } else if self.op('-') {
                v -= self.termo()?;
            } else {
                break;
            }
        }
        self.prof -= 1;
        Ok(v)
    }
    fn termo(&mut self) -> Result<f64, String> {
        let mut v = self.fator()?;
        loop {
            if self.op('*') {
                v *= self.fator()?;
            } else if self.op('/') {
                let d = self.fator()?;
                if d == 0.0 {
                    return Err("divisão por zero".into());
                }
                v /= d;
            } else {
                break;
            }
        }
        Ok(v)
    }
    fn fator(&mut self) -> Result<f64, String> {
        self.prof += 1;
        if self.prof > MAX_PROFUNDIDADE {
            return Err("expressão aninhada demais".into());
        }
        let r = if self.op('-') {
            self.fator().map(|v| -v)
        } else if self.op('+') {
            self.fator()
        } else {
            match self.ver().cloned() {
                Some(Token::Num(n)) => {
                    self.i += 1;
                    Ok(n)
                }
                Some(Token::Op('(')) => {
                    self.i += 1;
                    let v = self.expr()?;
                    if !self.op(')') {
                        return Err("faltou fechar parêntese".into());
                    }
                    Ok(v)
                }
                Some(Token::Nome(f)) => {
                    self.i += 1;
                    if !self.op('(') {
                        return Err(format!("esperado '(' depois de {f}"));
                    }
                    let mut args = Vec::new();
                    if !self.op(')') {
                        loop {
                            args.push(self.expr()?);
                            if self.op(')') {
                                break;
                            }
                            if !self.op(',') {
                                return Err(format!("esperado ',' ou ')' nos argumentos de {f}"));
                            }
                        }
                    }
                    funcao(&f, &args)
                }
                outro => Err(format!("esperado número, função ou '(' e veio {outro:?}")),
            }
        };
        self.prof -= 1;
        r
    }
}

fn funcao(nome: &str, a: &[f64]) -> Result<f64, String> {
    let exige = |n: usize| if a.len() == n { Ok(()) } else { Err(format!("{nome} recebe {n} argumento(s)")) };
    let nao_vazio = || if a.is_empty() { Err(format!("{nome} precisa de ao menos 1 argumento")) } else { Ok(()) };
    match nome {
        "soma" => {
            nao_vazio()?;
            Ok(a.iter().sum())
        }
        "media" => {
            nao_vazio()?;
            Ok(a.iter().sum::<f64>() / a.len() as f64)
        }
        "min" => {
            nao_vazio()?;
            Ok(a.iter().cloned().fold(f64::INFINITY, f64::min))
        }
        "max" => {
            nao_vazio()?;
            Ok(a.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
        }
        "abs" => {
            exige(1)?;
            Ok(a[0].abs())
        }
        "arred" => {
            exige(2)?;
            if !(0.0..=10.0).contains(&a[1]) || a[1].fract() != 0.0 {
                return Err("arred(x, casas): casas inteiro de 0 a 10".into());
            }
            Ok(arredondar(a[0], a[1] as i32))
        }
        "variacao" => {
            exige(2)?;
            if a[1] == 0.0 {
                return Err("variacao(atual, base) com base zero".into());
            }
            Ok((a[0] - a[1]) / a[1].abs())
        }
        "participacao" => {
            exige(2)?;
            if a[1] == 0.0 {
                return Err("participacao(parte, todo) com todo zero".into());
            }
            Ok(a[0] / a[1])
        }
        _ => Err(format!("função desconhecida: {nome} (use soma, media, min, max, abs, arred, variacao, participacao)")),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn aritmetica_e_precedencia() {
        assert_eq!(avaliar("1 + 2 * 3").unwrap(), 7.0);
        assert_eq!(avaliar("(1 + 2) * 3").unwrap(), 9.0);
        assert_eq!(avaliar("-2 * -3").unwrap(), 6.0);
        assert_eq!(avaliar("10 / 4").unwrap(), 2.5);
        assert!((avaliar("455849.83 - 469149.12").unwrap() + 13299.29).abs() < 1e-6);
    }

    #[test]
    fn funcoes() {
        assert_eq!(avaliar("soma(1, 2, 3)").unwrap(), 6.0);
        assert_eq!(avaliar("media(2, 4)").unwrap(), 3.0);
        assert_eq!(avaliar("arred(2.345, 2)").unwrap(), 2.35);
        assert_eq!(avaliar("variacao(110, 100)").unwrap(), 0.1);
        assert_eq!(avaliar("variacao(-90, -100)").unwrap(), 0.1);
        assert_eq!(avaliar("participacao(25, 200)").unwrap(), 0.125);
        assert_eq!(avaliar("max(1, abs(-5), 3)").unwrap(), 5.0);
    }

    #[test]
    fn erros_claros() {
        assert!(avaliar("1 / 0").unwrap_err().contains("zero"));
        assert!(avaliar("1,234.5").is_err());
        assert!(avaliar("R$ 10").unwrap_err().contains("não permitido"));
        assert!(avaliar("foo(1)").unwrap_err().contains("desconhecida"));
        assert!(avaliar("(1 + 2").unwrap_err().contains("parêntese"));
        assert!(avaliar(&"(".repeat(200)).is_err());
    }

    #[test]
    fn lote_isola_falhas() {
        let r = avaliar_lote(&[("a".into(), "1+1".into()), ("b".into(), "1/0".into())]);
        assert_eq!(r[0].valor, Some(2.0));
        assert!(r[1].erro.is_some());
    }
}
