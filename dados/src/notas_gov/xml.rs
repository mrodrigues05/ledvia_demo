//! Leitura mínima das respostas do governo: elementos pelo nome local (com ou sem prefixo),
//! sem aninhamento do mesmo nome. A nota em si é lida pelo leitor de XML de sempre
//! (`fontes::notas_xml`); aqui só o envelope da distribuição e o resumo da NF-e.

/// Nome local da tag que começa em `s` (logo depois de `<` ou `</`).
fn nome_local(s: &str) -> &str {
    let fim = s.find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(s.len());
    let nome = &s[..fim];
    nome.rsplit_once(':').map_or(nome, |(_, n)| n)
}

/// (atributos, conteúdo) de cada elemento `nome`, em ordem.
pub fn elementos<'a>(xml: &'a str, nome: &str) -> Vec<(&'a str, &'a str)> {
    let mut saida = Vec::new();
    let mut i = 0;
    while let Some(p) = xml[i..].find('<').map(|p| p + i) {
        let resto = &xml[p + 1..];
        if resto.starts_with('/') || resto.starts_with('?') || resto.starts_with('!') || nome_local(resto) != nome {
            i = p + 1;
            continue;
        }
        let Some(fim_tag) = resto.find('>') else { break };
        let tag = &resto[..fim_tag];
        let attrs = tag.find(char::is_whitespace).map_or("", |e| tag[e..].trim_end_matches('/'));
        let corpo_ini = p + 1 + fim_tag + 1;
        if tag.ends_with('/') {
            saida.push((attrs, ""));
            i = corpo_ini;
            continue;
        }
        // o fechamento com o mesmo nome local
        let mut j = corpo_ini;
        let mut achou = None;
        while let Some(q) = xml[j..].find("</").map(|q| q + j) {
            if nome_local(&xml[q + 2..]) == nome {
                achou = Some(q);
                break;
            }
            j = q + 2;
        }
        let Some(q) = achou else { break };
        saida.push((attrs, &xml[corpo_ini..q]));
        i = q + 2;
    }
    saida
}

/// Texto do primeiro elemento `nome`, sem entidades; vazio se não houver.
pub fn texto(xml: &str, nome: &str) -> String {
    elementos(xml, nome).first().map(|(_, c)| desescapar(c.trim())).unwrap_or_default()
}

/// Valor do atributo `nome` dentro do trecho de atributos.
pub fn atributo(attrs: &str, nome: &str) -> String {
    let mut resto = attrs;
    while let Some(p) = resto.find(nome) {
        let antes_ok = p == 0 || resto[..p].ends_with(char::is_whitespace);
        let depois = resto[p + nome.len()..].trim_start();
        if antes_ok && let Some(v) = depois.strip_prefix('=') {
            let v = v.trim_start();
            if let Some(aspa) = v.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let v = &v[1..];
                return desescapar(&v[..v.find(aspa).unwrap_or(v.len())]);
            }
        }
        resto = &resto[p + nome.len()..];
    }
    String::new()
}

pub fn desescapar(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut saida = String::with_capacity(s.len());
    let mut resto = s;
    while let Some(p) = resto.find('&') {
        saida.push_str(&resto[..p]);
        let depois = &resto[p + 1..];
        let Some(f) = depois.find(';').filter(|f| *f <= 10) else {
            saida.push('&');
            resto = depois;
            continue;
        };
        let ent = &depois[..f];
        let c = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                saida.push(c);
                resto = &depois[f + 1..];
            }
            None => {
                saida.push('&');
                resto = depois;
            }
        }
    }
    saida.push_str(resto);
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acha_com_prefixo_atributos_e_vazios() {
        let x = "<a:raiz><b:item n=\"1\" s='x &amp; y'>um</b:item><itemOutro>não</itemOutro><item n=\"2\"/><item>três &lt;3&gt;</item></a:raiz>";
        let e = elementos(x, "item");
        assert_eq!(e.len(), 3);
        assert_eq!(atributo(e[0].0, "n"), "1");
        assert_eq!(atributo(e[0].0, "s"), "x & y");
        assert_eq!(atributo(e[1].0, "n"), "2");
        assert_eq!(e[1].1, "");
        assert_eq!(texto(x, "item"), "um");
        assert_eq!(desescapar(e[2].1), "três <3>");
        assert_eq!(texto(x, "nada"), "");
        assert_eq!(desescapar("a &#233; &#xE9; & b"), "a é é & b");
    }
}
