//! Acha o nome e o CNPJ de uma empresa num texto livre do escritório.
//!
//! Compara sem maiúsculas, acentos e pontuação, por palavra inteira. Quando outra empresa do
//! escritório tem um nome maior que contém este ("Padaria Sol" e "Padaria Sol Filial"), o trecho
//! é da outra e não conta.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;

pub const TROCA: &str = "[empresa excluída]";

/// Texto normalizado e, para cada caractere, onde ele estava no original.
fn normalizar(texto: &str) -> (Vec<char>, Vec<Range<usize>>) {
    let (mut saida, mut onde) = (Vec::with_capacity(texto.len()), Vec::with_capacity(texto.len()));
    for (i, c) in texto.char_indices() {
        let fim = i + c.len_utf8();
        if c.is_alphanumeric() {
            for base in c.nfd().filter(|b| b.is_alphanumeric()).flat_map(char::to_lowercase) {
                saida.push(base);
                onde.push(i..fim);
            }
        } else if !unicode_normalization::char::is_combining_mark(c) && saida.last().is_some_and(|u| *u != ' ') {
            saida.push(' ');
            onde.push(i..fim);
        }
    }
    if saida.last() == Some(&' ') {
        saida.pop();
        onde.pop();
    }
    (saida, onde)
}

fn chave(texto: &str) -> Vec<char> {
    normalizar(texto).0
}

fn posicoes(texto: &[char], alvo: &[char], palavra_inteira: bool) -> Vec<Range<usize>> {
    if alvo.is_empty() || texto.len() < alvo.len() {
        return vec![];
    }
    let livre = |c: Option<&char>| c.is_none_or(|c| *c == ' ');
    (0..=texto.len() - alvo.len())
        .filter(|&i| {
            texto[i..].starts_with(alvo) && (!palavra_inteira || (livre(i.checked_sub(1).and_then(|p| texto.get(p))) && livre(texto.get(i + alvo.len()))))
        })
        .map(|i| i..i + alvo.len())
        .collect()
}

/// Terminações que as pessoas não escrevem quando citam a empresa.
const FORMAS: &[&str] = &["ltda", "me", "epp", "mei", "eireli", "sa", "s", "a"];

pub struct Procurada {
    /// Nome e CNPJ formatado, por palavra inteira.
    termos: Vec<Vec<char>>,
    /// CNPJ só com letras e números: vale também dentro de outro código (chave da nota).
    documentos: Vec<Vec<char>>,
    /// Nomes de outras empresas que contêm um dos termos.
    de_outras: Vec<Vec<char>>,
}

impl Procurada {
    pub fn nova(nomes: &[String], documentos: &[String], outras: &[String]) -> Self {
        let mut termos: Vec<Vec<char>> = Vec::new();
        for n in nomes {
            let inteiro = chave(n);
            let texto: String = inteiro.iter().collect();
            let mut palavras: Vec<&str> = texto.split(' ').collect();
            while palavras.last().is_some_and(|p| FORMAS.contains(p)) {
                palavras.pop();
            }
            // uma palavra só ("Sol") é comum demais para valer sem a forma da empresa
            if palavras.len() >= 2 {
                termos.push(palavras.join(" ").chars().collect());
            }
            termos.push(inteiro);
        }
        let mut docs = Vec::new();
        for d in documentos {
            let limpo: Vec<char> = d.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
            if limpo.len() < 11 {
                continue;
            }
            termos.push(chave(&crate::util::formatar_documento(&limpo.iter().collect::<String>().to_uppercase())));
            docs.push(limpo);
        }
        termos.retain(|t| t.len() >= 3);
        termos.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        termos.dedup();
        let de_outras = outras.iter().map(|n| chave(n)).filter(|o| termos.iter().any(|t| o.len() > t.len() && !posicoes(o, t, true).is_empty())).collect();
        Procurada { termos, documentos: docs, de_outras }
    }

    /// Trechos do texto original que citam a empresa, na ordem e sem sobreposição.
    fn trechos(&self, texto: &str) -> Vec<Range<usize>> {
        let (n, onde) = normalizar(texto);
        let alheios: Vec<Range<usize>> = self.de_outras.iter().flat_map(|o| posicoes(&n, o, true)).collect();
        let mut achados: Vec<Range<usize>> = self
            .termos
            .iter()
            .flat_map(|t| posicoes(&n, t, true))
            .filter(|p| !alheios.iter().any(|a| a.start <= p.start && p.end <= a.end && a.len() > p.len()))
            .chain(self.documentos.iter().flat_map(|d| posicoes(&n, d, false)))
            .map(|p| onde[p.start].start..onde[p.end - 1].end)
            .collect();
        achados.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
        let mut saida: Vec<Range<usize>> = Vec::new();
        for r in achados {
            match saida.last_mut() {
                Some(u) if r.start < u.end => u.end = u.end.max(r.end),
                _ => saida.push(r),
            }
        }
        saida
    }

    pub fn cita(&self, texto: &str) -> bool {
        !self.trechos(texto).is_empty()
    }

    /// O texto sem a empresa; `None` = não cita. Num JSON, a troca fica dentro da mesma frase:
    /// só saem letras, números e o que está entre eles.
    pub fn sem(&self, texto: &str) -> Option<String> {
        let trechos = self.trechos(texto);
        if trechos.is_empty() {
            return None;
        }
        let (mut saida, mut ate) = (String::with_capacity(texto.len()), 0);
        for r in trechos {
            saida.push_str(&texto[ate..r.start]);
            saida.push_str(TROCA);
            ate = r.end;
        }
        saida.push_str(&texto[ate..]);
        Some(saida)
    }

    /// Padrões de LIKE que todo texto que cita a empresa satisfaz: o banco descarta o resto sem
    /// trazer as linhas. `_` no lugar das letras que podem ter acento.
    pub fn filtros(&self) -> Vec<String> {
        let mut f: Vec<String> = self
            .termos
            .iter()
            .filter_map(|t| t.split(|c| *c == ' ').max_by_key(|p| p.len()))
            .chain(self.documentos.iter().map(Vec::as_slice))
            .map(|p| format!("%{}%", p.iter().map(|c| if !c.is_ascii() || "aeioucny".contains(*c) { '_' } else { *c }).collect::<String>()))
            .collect();
        f.sort();
        f.dedup();
        f
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p(nomes: &[&str], docs: &[&str], outras: &[&str]) -> Procurada {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        Procurada::nova(&v(nomes), &v(docs), &v(outras))
    }

    #[test]
    fn acha_o_nome_e_o_cnpj_de_qualquer_jeito_escrito() {
        let x = p(&["Padaria São João Ltda"], &["90000002000182"], &[]);
        assert_eq!(x.sem("A PADARIA SAO  JOÃO vendeu mais").unwrap(), "A [empresa excluída] vendeu mais");
        assert_eq!(x.sem("Padaria São João Ltda.").unwrap(), "[empresa excluída].");
        assert_eq!(x.sem("CNPJ 90.000.002/0001-82 ok").unwrap(), "CNPJ [empresa excluída] ok");
        assert!(x.cita("nota 35261190000002000182550010000000011000000010"), "CNPJ dentro da chave da nota");
        assert!(!x.cita("a padaria vendeu mais"), "só parte do nome não basta");
        assert_eq!(x.sem("sem nada"), None);
        // decomposto (NFD) e dentro de um JSON com aspas
        assert!(x.cita("Padaria Sa\u{303}o Joa\u{303}o"));
        let j = serde_json::json!({"nome": "Padaria \"São João\" Ltda", "x": 1}).to_string();
        let limpo: serde_json::Value = serde_json::from_str(&x.sem(&j).unwrap()).unwrap();
        assert_eq!(limpo, serde_json::json!({"nome": "[empresa excluída]", "x": 1}));
    }

    #[test]
    fn nao_confunde_com_outra_empresa_nem_com_palavra_comum() {
        let x = p(&["Padaria Sol"], &[], &["Padaria Sol Filial", "Mercado Lua"]);
        assert!(!x.cita("gerar para a Padaria Sol Filial"));
        assert_eq!(x.sem("Padaria Sol Filial e Padaria Sol").unwrap(), "Padaria Sol Filial e [empresa excluída]");
        let sol = p(&["Sol Ltda"], &[], &[]);
        assert!(sol.cita("a Sol Ltda") && !sol.cita("dia de sol, consolidado"));
    }

    #[test]
    fn cnpj_com_letras() {
        let x = p(&[], &["12ABC34501DE35"], &[]);
        assert!(x.cita("12.ABC.345/01DE-35") && x.cita("cnpj 12abc34501de35"));
    }

    #[tokio::test]
    async fn o_filtro_do_banco_nunca_perde_uma_citacao() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let x = p(&["Café Ñandú & Cia Ltda", "Açougue Boi Bom ME"], &["90000002000182", "12ABC34501DE35"], &[]);
        for texto in ["CAFÉ ÑANDÚ & CIA", "cafe nandu cia ltda", "açougue boi bom", "ACOUGUE BOI BOM", "90.000.002/0001-82", "x90000002000182y", "12.abc.345/01de-35"] {
            assert!(x.cita(texto), "{texto}");
            let mut passou = false;
            for f in x.filtros() {
                passou |= sqlx::query_scalar::<_, bool>("SELECT ? LIKE ?").bind(texto).bind(f).fetch_one(&pool).await.unwrap();
            }
            assert!(passou, "{texto}: {:?}", x.filtros());
        }
    }
}
