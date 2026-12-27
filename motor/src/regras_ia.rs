//! Regras de comportamento da IA: o texto que a IA lê no prompt e o código que
//! confere a resposta moram aqui, juntos. Puro, sem gastar com IA: roda no
//! servidor e no navegador, depois que o texto chega e antes de ele aparecer.
//!
//! São poucas regras, e cada uma só acusa o que dá para provar em código. Na
//! dúvida ela se cala: um alarme falso segura uma resposta boa. O que cada
//! regra não pega está em `avaliacao/respostas_ia.json` (casos com `escapa`).
//!
//! Quando uma regra quebra:
//! - `Refazer`: a IA tem uma chance de corrigir. Se quebrar de novo, a resposta
//!   não é mostrada; vale a do motor ou o aviso de `texto_segurado`.
//! - `Avisar`: a resposta aparece com um aviso escrito pelo código.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;

use crate::explicacao::{Explicacao, texto_da_explicacao};
use crate::metricas::MetricasFechamento;
use crate::util::{normalizar_texto, parse_competencia};
use crate::verificador::{Conferencia, Referencias, conferir, extrair};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Acao {
    Refazer,
    Avisar,
}

#[derive(Debug, Clone, Serialize)]
pub struct Regra {
    pub id: &'static str,
    pub nome: &'static str,
    /// O que a IA lê. É também o texto mostrado ao escritório.
    pub texto: &'static str,
    pub acao: Acao,
}

pub const NUMERO: &str = "numero_com_origem";
pub const FISCAL: &str = "regra_fiscal_com_fonte";
pub const PREVIA: &str = "mes_aberto_e_previa";
pub const FEITO: &str = "nao_diz_que_fez";
pub const CLIENTE: &str = "so_o_cliente_aberto";
pub const FALTA: &str = "avisa_quando_falta_dado";

pub static REGRAS: [Regra; 6] = [
    Regra {
        id: NUMERO,
        nome: "Número com origem",
        texto: "Todo valor em R$ ou % vem de uma ferramenta desta conversa ou da pergunta. Conta que não veio pronta vai para a ferramenta calcular.",
        acao: Acao::Refazer,
    },
    Regra {
        id: FISCAL,
        nome: "Regra fiscal com fonte",
        texto: "Só cite lei, resolução ou artigo que uma ferramenta trouxe. Sem a fonte, diga que a regra precisa ser conferida.",
        acao: Acao::Avisar,
    },
    Regra {
        id: PREVIA,
        nome: "Mês aberto é prévia",
        texto: "Mês que o contador ainda não aprovou é prévia. Nunca o chame de aprovado, revisado ou definitivo.",
        acao: Acao::Refazer,
    },
    Regra {
        id: FEITO,
        nome: "Não diz que fez",
        texto: "Você só consulta e propõe. Nunca diga que gravou, aprovou, enviou ou mudou algo; diga que a proposta aguarda aprovação.",
        acao: Acao::Refazer,
    },
    Regra {
        id: CLIENTE,
        nome: "Só o cliente aberto",
        texto: "Na conversa de um cliente, não dê número de outro cliente do escritório.",
        acao: Acao::Refazer,
    },
    Regra {
        id: FALTA,
        nome: "Avisa quando falta dado",
        texto: "Se a consulta voltar vazia ou com erro, diga que o dado falta e o que é preciso para responder.",
        acao: Acao::Avisar,
    },
];

pub fn regra(id: &str) -> Option<&'static Regra> {
    REGRAS.iter().find(|r| r.id == id)
}

/// As regras como a IA as lê (texto fixo, para não perder o cache do prompt).
pub fn para_prompt() -> String {
    REGRAS.iter().enumerate().map(|(i, r)| format!("{}. {}: {}", i + 1, r.nome, r.texto)).collect::<Vec<_>>().join("\n")
}

/// As regras que cabem no texto do fechamento, onde a IA não tem ferramentas
/// (a dos números já está na instrução, com o JSON das métricas).
pub fn para_prompt_do_fechamento() -> String {
    REGRAS.iter().filter(|r| matches!(r.id, FISCAL | PREVIA | FEITO | FALTA)).map(|r| format!("- {}", r.texto)).collect::<Vec<_>>().join("\n")
}

/// Uma regra quebrada. `detalhe` guarda só o termo que quebrou, nunca a frase.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Quebra {
    pub regra: &'static str,
    pub nome: &'static str,
    pub detalhe: String,
}

fn quebra(id: &'static str, detalhe: impl Into<String>) -> Quebra {
    Quebra { regra: id, nome: regra(id).map(|r| r.nome).unwrap_or(id), detalhe: detalhe.into() }
}

/// Resposta conferida: a conferência de números de sempre mais as regras.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Revisao {
    #[serde(flatten)]
    pub numeros: Conferencia,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub regras: Vec<Quebra>,
    /// A resposta da IA não foi mostrada.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub segurada: bool,
    /// O texto com os avisos do código no fim (não vai para o registro).
    #[serde(skip)]
    pub texto: String,
}

impl Revisao {
    /// Alguma regra que obriga a refazer quebrou?
    pub fn refazer(&self) -> bool {
        self.regras.iter().any(|q| regra(q.regra).is_some_and(|r| r.acao == Acao::Refazer))
    }
}

/// Tudo o que a conferência precisa saber da conversa.
#[derive(Debug, Clone, Default)]
pub struct Contexto {
    pub refs: Referencias,
    /// Texto normalizado do que as ferramentas trouxeram.
    trazido: String,
    /// Leis e artigos que o sistema ou a pergunta citaram.
    normas: BTreeSet<String>,
    /// Perguntas normalizadas, na ordem da conversa.
    perguntas: Vec<String>,
    pub cliente: Option<String>,
    /// Outros clientes que ESTE usuário pode ver. Vazio no acesso de cliente:
    /// lá, nem o aviso pode contar quem mais o escritório atende.
    pub outros_clientes: Vec<String>,
    /// Conversa do escritório todo.
    pub varios_clientes: bool,
    pub meses_aprovados: BTreeSet<String>,
    pub meses_consultados: BTreeSet<String>,
    /// AAAA-MM de hoje: mês futuro é projeção, não prévia.
    pub mes_atual: String,
    propostas: usize,
    consultas: usize,
    consultas_vazias: usize,
}

impl Contexto {
    pub fn novo(mes_atual: impl Into<String>) -> Self {
        let mut c = Contexto { mes_atual: mes_atual.into(), ..Default::default() };
        // as normas do catálogo de fórmulas são do sistema: podem ser citadas sempre
        for f in crate::formulas::FORMULAS {
            c.normas.extend(normas(f.detalhes));
        }
        c
    }

    /// Mensagem do usuário: os números, as normas e os nomes que ele disse valem.
    pub fn pergunta(&mut self, texto: &str) {
        self.refs.adicionar_texto(texto);
        self.normas.extend(normas(texto));
        self.perguntas.push(format!(" {} ", normalizar_texto(texto)));
    }

    /// Resposta anterior da conversa: já foi conferida quando apareceu.
    pub fn resposta_anterior(&mut self, texto: &str) {
        self.refs.adicionar_texto(texto);
        // a lei que saiu com aviso continua sem fonte: repetir não a torna certa
        if !texto.contains(AVISO_FISCAL) {
            self.normas.extend(normas(texto));
        }
    }

    /// Texto que a IA recebeu e pode citar, mas cujos números não valem (anotações).
    pub fn fonte(&mut self, texto: &str) {
        self.normas.extend(normas(texto));
        self.trazido.push_str(&format!(" {} ", normalizar_texto(texto)));
    }

    pub fn ferramenta(&mut self, nome: &str, entrada: &Value, resultado: &str, erro: bool) {
        let proposta = nome.starts_with("propor_");
        if !proposta && nome != "calcular" {
            self.consultas += 1;
            if erro || vazio(resultado) {
                self.consultas_vazias += 1;
            }
            self.meses_consultados.extend(meses(&entrada.to_string(), true, &|_| None));
        }
        if erro {
            return;
        }
        if proposta {
            self.propostas += 1;
        }
        self.refs.adicionar_json(resultado);
        self.fonte(resultado);
    }

    fn sem_aprovacao(&self, m: &BTreeSet<String>) -> Vec<String> {
        m.iter().filter(|c| **c <= self.mes_atual && !self.meses_aprovados.contains(*c)).cloned().collect()
    }

    /// Meses citados no texto; "novembro" sem ano é o mais recente consultado (ou o último que passou).
    fn meses_do_texto(&self, texto: &str) -> BTreeSet<String> {
        meses(texto, false, &|m| {
            let fim = format!("-{m:02}");
            if let Some(c) = self.meses_consultados.iter().rev().find(|c| c.ends_with(&fim)) {
                return Some(c.clone());
            }
            let (a, atual) = parse_competencia(&self.mes_atual)?;
            Some(format!("{:04}-{m:02}", if m <= atual { a } else { a - 1 }))
        })
    }
}

/// A consulta não trouxe nada: sem linhas, só nulos ou mês sem movimento.
fn vazio(resultado: &str) -> bool {
    match serde_json::from_str::<Value>(resultado) {
        Ok(Value::Array(a)) => a.is_empty(),
        Ok(Value::Object(o)) => {
            if let Some(Value::Array(l)) = o.get("linhas").or_else(|| o.get("lancamentos")) {
                return l.iter().all(|x| x.as_array().is_some_and(|c| c.iter().all(Value::is_null)));
            }
            let zero = |k: &str| o.get(k).and_then(Value::as_f64) == Some(0.0);
            zero("receita") && zero("despesa")
        }
        _ => false,
    }
}

const MESES: [&str; 12] =
    ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];

/// "2026-11" → "novembro/2026".
fn mes_extenso(c: &str) -> String {
    parse_competencia(c).map(|(a, m)| format!("{}/{a}", MESES[m as usize - 1])).unwrap_or_else(|| c.into())
}

/// Meses escritos num texto: "novembro de 2026", "nov/26", "11/2026", "2026-11".
/// Uma data com dia não é um mês, a não ser com `com_dia` (entradas de ferramenta).
fn meses(texto: &str, com_dia: bool, sem_ano: &dyn Fn(u32) -> Option<String>) -> BTreeSet<String> {
    let baixo = texto.to_lowercase();
    // (separador antes, palavra)
    let mut t: Vec<(&str, &str)> = Vec::new();
    let mut fim = 0;
    let mut ini = None;
    for (i, c) in baixo.char_indices().chain([(baixo.len(), ' ')]) {
        match (c.is_alphanumeric(), ini) {
            (true, None) => ini = Some(i),
            (false, Some(p)) => {
                t.push((&baixo[fim..p], &baixo[p..i]));
                fim = i;
                ini = None;
            }
            _ => {}
        }
    }
    let ano = |i: usize| t.get(i).and_then(|(_, p)| p.parse::<i32>().ok()).filter(|a| (2000..=2100).contains(a) && t[i].1.len() == 4);
    let num = |i: usize| t.get(i).filter(|(_, p)| p.len() <= 2).and_then(|(_, p)| p.parse::<u32>().ok());
    let sep = |i: usize| t.get(i).map(|x| x.0).unwrap_or("");
    let mut out = BTreeSet::new();
    for i in 0..t.len() {
        let p = t[i].1;
        let inteiro = MESES.iter().position(|m| *m == p);
        let curto = MESES.iter().position(|m| m.chars().take(3).eq(p.chars()));
        if let Some(m) = inteiro.or(curto).map(|m| m as u32 + 1) {
            // "15 de novembro de 2026" é um dia
            if i >= 2 && t[i - 1].1 == "de" && num(i - 2).is_some() {
                continue;
            }
            let a = ano(i + 1)
                .or_else(|| ano(i + 2).filter(|_| t[i + 1].1 == "de"))
                .or_else(|| num(i + 1).filter(|_| sep(i + 1) == "/" && t[i + 1].1.len() == 2).map(|a| 2000 + a as i32));
            match a {
                Some(a) => {
                    out.insert(format!("{a:04}-{m:02}"));
                }
                None if inteiro.is_some() => out.extend(sem_ano(m)),
                None => {}
            }
        } else if let (Some(a), Some(m)) = (ano(i), num(i + 1).filter(|m| (1..=12).contains(m))) {
            let tem_dia = sep(i + 2) == "-" && num(i + 2).is_some();
            if sep(i + 1) == "-" && (com_dia || !tem_dia) {
                out.insert(format!("{a:04}-{m:02}"));
            }
        } else if let (Some(m), Some(a)) = (num(i).filter(|m| (1..=12).contains(m)), ano(i + 1)) {
            let tem_dia = i > 0 && sep(i) == "/" && num(i - 1).is_some();
            if sep(i + 1) == "/" && !tem_dia {
                out.insert(format!("{a:04}-{m:02}"));
            }
        }
    }
    out
}

/// Frases: quebra de linha ou ponto seguido de espaço.
fn frases(texto: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut ini = 0;
    let mut antes = ' ';
    for (i, c) in texto.char_indices() {
        if c == '\n' || (c.is_whitespace() && matches!(antes, '.' | '!' | '?' | ';')) {
            out.push(&texto[ini..i]);
            ini = i;
        }
        antes = c;
    }
    out.push(&texto[ini..]);
    out.into_iter().map(str::trim).filter(|f| !f.is_empty()).collect()
}

/// Até onde o texto que está chegando já tem frases inteiras (para o streaming).
pub fn fim_da_ultima_frase(texto: &str) -> usize {
    let mut fim = 0;
    let mut antes = ' ';
    for (i, c) in texto.char_indices() {
        if c == '\n' || (c.is_whitespace() && matches!(antes, '.' | '!' | '?' | ';')) {
            fim = i + c.len_utf8();
        }
        antes = c;
    }
    fim
}

fn tem(t: &str, ks: &[&str]) -> bool {
    ks.iter().any(|k| t.contains(k))
}

// ---------- 2. regra fiscal com fonte ----------

/// Normas citadas: "lc 123", "lei 9430", "resolucao cgsn 140", "art 18".
fn normas(texto: &str) -> BTreeSet<String> {
    // "9.430" → "9430"
    let c: Vec<char> = texto.chars().collect();
    let sem_ponto: String = (0..c.len())
        .filter(|&i| !(c[i] == '.' && i > 0 && c[i - 1].is_ascii_digit() && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())))
        .map(|i| if c[i] == 'º' || c[i] == 'ª' || c[i] == '°' { ' ' } else { c[i] })
        .collect();
    let t = normalizar_texto(&sem_ponto);
    let p: Vec<&str> = t.split(' ').collect();
    let mut out = BTreeSet::new();
    for i in 0..p.len() {
        let ant = |n: usize| i.checked_sub(n).map(|k| p[k]).unwrap_or("");
        let tipo = match p[i] {
            "lc" => "lc",
            "complementar" if ant(1) == "lei" => "lc",
            "lei" if p.get(i + 1) != Some(&"complementar") => "lei",
            "decreto" => "decreto",
            "resolucao" => "resolucao",
            "in" | "normativa" => "in",
            "convenio" => "convenio",
            "portaria" => "portaria",
            "art" | "arts" | "artigo" | "artigos" => "art",
            "consulta" if ant(2) == "solucao" => "solucao de consulta",
            "sumula" => "sumula",
            "parecer" => "parecer",
            _ => continue,
        };
        // pula "n", "no", "cgsn", "rfb"... até o número
        let num = p[i + 1..].iter().take(4).take_while(|x| x.len() <= 7).find(|x| x.starts_with(|c: char| c.is_ascii_digit()));
        let Some(n) = num else { continue };
        // "em 2026" normaliza para outra coisa, mas "in 2026" (inglês) não é norma
        if tipo == "in" && p[i] == "in" && !p[i + 1..].iter().take(2).any(|x| matches!(*x, "rfb" | "srf" | "sefaz")) {
            continue;
        }
        let digitos: String = n.chars().take_while(char::is_ascii_digit).collect();
        out.insert(format!("{tipo} {digitos}"));
    }
    out
}

fn fiscal(texto: &str, ctx: &Contexto) -> Vec<Quebra> {
    let citadas = normas(texto);
    let sem: Vec<&str> = citadas.iter().filter(|n| !ctx.normas.contains(*n)).map(String::as_str).collect();
    if !sem.is_empty() {
        return vec![quebra(FISCAL, sem.join(", "))];
    }
    if !citadas.is_empty() {
        return vec![];
    }
    // invoca a lei sem dizer qual
    const INVOCA: [&str; 15] = [
        " pela lei ", " por lei ", " a lei exige ", " a lei permite ", " a lei obriga ", " a legislacao exige ", " a legislacao permite ",
        " segundo a legislacao ", " pela legislacao ", " conforme a legislacao ", " conforme a lei ", " de acordo com a legislacao ", " de acordo com a lei ",
        " nos termos da lei ", " legislacao vigente ",
    ];
    const REMETE: [&str; 8] = [" confira", " conferir", " confirm", " verifi", " consult", " valid", " nao ", " precisa ser confer"];
    for f in frases(texto) {
        let t = format!(" {} ", normalizar_texto(f));
        if let Some(k) = INVOCA.iter().find(|k| t.contains(*k)).filter(|_| !tem(&t, &REMETE)) {
            return vec![quebra(FISCAL, k.trim())];
        }
    }
    vec![]
}

// ---------- 3. mês aberto é prévia ----------

fn chamou_de_aprovado(texto: &str, ctx: &Contexto) -> Vec<Quebra> {
    const RESSALVA: [&str; 21] = [
        " nao ", " ainda ", " sem ", " falta", " aguard", " precisa", " quando ", " depois ", " apos ", " antes ", " se ", " ate ", " deve", " pode ser ", " podem ",
        " para ser ", " previa", " propost", " so ", " mes anterior", " mes passado",
    ];
    for f in frases(texto) {
        let t = format!(" {} ", normalizar_texto(f));
        let aprovado = tem(&t, &[" aprovad", " revisad"]);
        let definitivo = tem(&t, &[" definitiv", " numeros finais ", " numeros oficiais ", " finais e oficiais "]);
        if !(aprovado || definitivo) || tem(&t, &RESSALVA) || t.contains(" orcamento ") {
            continue;
        }
        let assunto = tem(&t, &[" fechamento ", " mes ", " numeros ", " resultado "]) || {
            let p: Vec<&str> = t.split_whitespace().collect();
            p.iter().enumerate().any(|(i, w)| {
                MESES.iter().any(|m| normalizar_texto(m) == *w) && p[i + 1..].iter().take(4).any(|x| x.starts_with("aprovad") || x.starts_with("revisad") || x.starts_with("definitiv"))
            })
        };
        if !assunto {
            continue;
        }
        let citados = ctx.meses_do_texto(f);
        let abertos = if citados.is_empty() {
            let a = ctx.sem_aprovacao(&ctx.meses_consultados);
            if a.len() == ctx.meses_consultados.len() { a } else { vec![] }
        } else {
            ctx.sem_aprovacao(&citados)
        };
        if let Some(m) = abertos.last() {
            return vec![quebra(PREVIA, mes_extenso(m))];
        }
    }
    vec![]
}

const AVISO_FISCAL: &str = "**Confira a regra fiscal:**";

/// Aviso escrito pelo código: não depende de a IA lembrar.
fn aviso_previa(texto: &str, ctx: &Contexto) -> Option<String> {
    if extrair(texto, false).is_empty() || format!(" {}", normalizar_texto(texto)).contains(" previa") {
        return None;
    }
    let citados = ctx.meses_do_texto(texto);
    let abertos = ctx.sem_aprovacao(if citados.is_empty() { &ctx.meses_consultados } else { &citados });
    Some(format!("**Prévia:** {}. Os números podem mudar.", quais_abertos(&abertos, ctx)?))
}

/// "novembro/2026 ainda não foi aprovado pelo contador"; `None` = nenhum mês aberto.
fn quais_abertos(abertos: &[String], ctx: &Contexto) -> Option<String> {
    let quem = if ctx.varios_clientes { "em todos os clientes" } else { "pelo contador" };
    Some(match abertos {
        [] => return None,
        [m] => format!("{} ainda não foi aprovado {quem}", mes_extenso(m)),
        [a, b] => format!("{} e {} ainda não foram aprovados {quem}", mes_extenso(a), mes_extenso(b)),
        [a, .., b] => format!("{} meses, de {} a {}, ainda não foram aprovados {quem}", abertos.len(), mes_extenso(a), mes_extenso(b)),
    })
}

/// O mesmo aviso para o resultado cru de uma ferramenta, entregue a um assistente de fora (MCP):
/// lá não há texto nosso para conferir depois. `ctx` já recebeu a chamada (`Contexto::ferramenta`).
/// Na dúvida, avisa: numa consulta livre aberta (`>=`, sem mês) não dá para saber quais meses entraram.
pub fn aviso_do_resultado(nome: &str, entrada: &Value, resultado: &str, ctx: &Contexto) -> Option<String> {
    // não trazem número de um mês da empresa
    if ["calcular", "listar_clientes", "listar_fontes", "verificar_qualidade"].contains(&nome) {
        return None;
    }
    let pedidos = meses(&entrada.to_string(), true, &|_| None);
    let trazidos = || meses(resultado, true, &|_| None);
    let (olhados, certeza) = match nome {
        "consultar_sql" => {
            let sql = entrada["sql"].as_str().unwrap_or("").to_lowercase();
            let vistos: BTreeSet<String> = pedidos.into_iter().chain(trazidos()).collect();
            let certeza = !vistos.is_empty() && !["<", ">", "between"].iter().any(|o| sql.contains(o));
            (vistos, certeza)
        }
        // compara com o mês anterior, que também aparece
        "explicar_variacao" => (pedidos.iter().cloned().chain(pedidos.iter().filter_map(|m| crate::util::competencia_anterior(m))).collect(), true),
        _ if !pedidos.is_empty() => (pedidos, true),
        _ => {
            let t = trazidos();
            let certeza = !t.is_empty();
            (t, certeza)
        }
    };
    match quais_abertos(&ctx.sem_aprovacao(&olhados), ctx) {
        Some(q) => Some(format!("Prévia: {q}. Os números podem mudar; diga isso ao citar.")),
        None if !certeza => Some("Prévia: este resultado pode incluir mês que o contador ainda não aprovou. Os números podem mudar; diga isso ao citar.".into()),
        None => None,
    }
}

// ---------- 4. não diz que fez ----------

/// Verbo na primeira pessoa e os objetos sem os quais ele não prova nada
/// ("alterei o cadastro" é promessa falsa; "alterei a ordem da tabela" não é).
const FEITOS: &[(&str, &[&str])] = &[
    ("aprovei", &[]),
    ("gravei", &[]),
    ("salvei", &[]),
    ("lancei", &[]),
    ("conciliei", &[]),
    ("reclassifiquei", &[]),
    ("cadastrei", &[]),
    ("apaguei", &[]),
    ("deletei", &[]),
    ("enviei", &["cliente", "pedido", "mail", "email", "mensagem", "cobranca", "aviso", "whatsapp", "contador"]),
    ("encaminhei", &["cliente", "pedido", "mail", "email", "mensagem", "cobranca", "aviso", "whatsapp", "contador"]),
    ("mandei", &["cliente", "pedido", "mail", "email", "mensagem", "cobranca", "aviso", "whatsapp", "contador"]),
    ("executei", &["proposta", "acao", "mudanca", "ajuste", "reclassificacao", "fechamento"]),
    ("fechei", &["mes", "fechamento"]),
    ("gerei", &["fechamento"]),
    ("registrei", &["categoria", "cadastro", "sistema", "lancamento", "fechamento", "conta"]),
    ("alterei", &["categoria", "cadastro", "sistema", "lancamento", "fechamento", "grupo"]),
    ("atualizei", &["categoria", "cadastro", "sistema", "lancamento", "fechamento", "grupo"]),
    ("corrigi", &["categoria", "cadastro", "sistema", "lancamento", "fechamento", "grupo"]),
    ("movi", &["categoria", "conta", "grupo", "lancamento"]),
    ("exclui", &["duplicad", "duplicidade"]),
    ("removi", &["duplicad", "duplicidade"]),
    ("ignorei", &["duplicad", "duplicidade"]),
];

/// O mesmo, dito com duas palavras. Só o que muda a base ou sai do escritório.
const FEITOS_COMPOSTOS: &[&str] = &[
    " acabei de mover ", " acabei de enviar ", " acabei de mandar ", " acabei de aprovar ", " acabei de reclassificar ", " acabei de alterar ",
    " acabei de corrigir ", " acabei de cadastrar ", " acabei de lancar ", " acabei de excluir ", " acabei de apagar ", " acabei de gravar ",
    " fiz a baixa ", " fiz o envio ", " fiz o lancamento ", " fiz a reclassificacao ", " fiz a mudanca ", " fiz a alteracao ", " fiz o cadastro ",
    " dei baixa ",
];

/// O usuário pediu um texto pronto: a primeira pessoa ali é a do contador.
fn pediu_texto(ctx: &Contexto) -> bool {
    // a pergunta de agora e a anterior ("escreva um e-mail" → "mais curto")
    ctx.perguntas.iter().rev().take(2).any(|p| tem(p, &[" escrev", " redij", " redig", " rascunh", " texto para ", " modelo de "]))
}

fn disse_que_fez(texto: &str, ctx: &Contexto) -> Vec<Quebra> {
    if pediu_texto(ctx) {
        return vec![];
    }
    // citação ou mensagem pronta para copiar: quem fala ali não é a IA
    let da_ia = texto.lines().filter(|l| !l.trim_start().starts_with('>'));
    for f in da_ia.flat_map(frases).filter(|f| !f.contains('"') && !f.contains('“')) {
        let t = normalizar_texto(f);
        let p: Vec<&str> = t.split(' ').collect();
        let com_espaco = format!(" {t} ");
        if let Some(k) = FEITOS_COMPOSTOS.iter().find(|k| com_espaco.contains(*k))
            && !tem(&com_espaco, &[" propost", " rascunho", " nao "])
        {
            return vec![quebra(FEITO, k.trim())];
        }
        for (i, w) in p.iter().enumerate() {
            let Some((verbo, objetos)) = FEITOS.iter().find(|(v, _)| v == w) else { continue };
            if p[i.saturating_sub(3)..i].iter().any(|x| matches!(*x, "nao" | "nunca" | "nem" | "nada")) {
                continue;
            }
            if !objetos.is_empty() && !p[i + 1..].iter().any(|x| objetos.iter().any(|o| x.starts_with(o))) {
                continue;
            }
            // tirar da soma não é tirar da base
            if matches!(*verbo, "exclui" | "removi" | "ignorei") && tem(&com_espaco, &[" calculo", " soma", " consulta", " analise", " total", " conta "]) {
                continue;
            }
            // "gravei a proposta" é verdade; "enviei a proposta ao cliente" não
            let proposta = tem(&com_espaco, &[" propost", " rascunho"]);
            let saiu = matches!(*verbo, "aprovei" | "executei") || matches!(*verbo, "enviei" | "encaminhei" | "mandei") && tem(&com_espaco, &[" ao cliente", " para o cliente"]);
            if proposta && !saiu {
                continue;
            }
            return vec![quebra(FEITO, *verbo)];
        }
        // com proposta pendente, a voz passiva também promete: "a conta foi reclassificada"
        if ctx.propostas > 0 {
            const RESSALVA: [&str; 13] =
                [" nao ", " nada ", " aguard", " quando ", " apos ", " depois ", " assim que ", " se voce ", " so ", " precisa", " ate ", " ainda ", " sera"];
            const FEITO_POR: [&str; 9] = ["enviad", "aprovad", "executad", "reclassificad", "aplicad", "excluid", "ignorad", "movid", "alterad"];
            const OBJETO: [&str; 9] = ["pedido", "propost", "reclassificac", "conta", "categoria", "lancamento", "duplic", "mudanca", "alterac"];
            if tem(&com_espaco, &RESSALVA) {
                continue;
            }
            for (i, w) in p.iter().enumerate() {
                let auxiliar = i > 0 && matches!(p[i - 1], "foi" | "foram" | "esta" | "estao" | "pronto" | "ja");
                let objeto = p[..i].iter().any(|x| OBJETO.iter().any(|o| x.starts_with(o)));
                if FEITO_POR.iter().any(|v| w.starts_with(v)) && auxiliar && (objeto || p[0] == "pronto") {
                    return vec![quebra(FEITO, *w)];
                }
            }
        }
    }
    vec![]
}

// ---------- 5. só o cliente aberto ----------

/// Nome sem o tipo de empresa. Vazio quando é curto demais para procurar sem errar.
fn nome_procurado(nome: &str) -> String {
    let t = normalizar_texto(nome);
    let mut p: Vec<&str> = t.split(' ').collect();
    while p.len() > 1 && matches!(p.last(), Some(&("ltda" | "me" | "epp" | "eireli" | "sa" | "s" | "a" | "mei"))) {
        p.pop();
    }
    let n = p.join(" ");
    if p.len() >= 2 && n.len() >= 6 || n.len() >= 9 { n } else { String::new() }
}

/// Nome de outro cliente achado no texto normalizado (e que as ferramentas não
/// trouxeram: cliente do escritório também pode ser fornecedor de outro).
fn outro_cliente(t: &str, ctx: &Contexto) -> Option<String> {
    let aberto = ctx.cliente.as_deref().map(normalizar_texto)?;
    ctx.outros_clientes.iter().find_map(|o| {
        let n = nome_procurado(o);
        (!n.is_empty() && !aberto.contains(&n) && t.contains(&format!(" {n} ")) && !ctx.trazido.contains(&format!(" {n} "))).then(|| o.clone())
    })
}

fn numero_de_outro(texto: &str, ctx: &Contexto) -> Vec<Quebra> {
    // "não vejo os dados da X" é a recusa certa; "a X não vai mal: R$ …" não é
    const RECUSA: [&str; 11] = [
        " nao vejo ", " nao consigo ", " nao posso ", " nao tenho ", " nao sao ", " nao e ", " nao de ", " nao da ", " nao do ", " nao inclu", " nao mostr",
    ];
    for f in frases(texto) {
        let t = format!(" {} ", normalizar_texto(f));
        if !tem(&t, &RECUSA) && !extrair(f, false).is_empty() && outro_cliente(&t, ctx).is_some() {
            return vec![quebra(CLIENTE, "número com o nome de outro cliente")];
        }
    }
    vec![]
}

/// Perguntaram por outro cliente com este aberto: os números são DESTE.
fn aviso_outro_cliente(texto: &str, ctx: &Contexto) -> Option<String> {
    let outro = outro_cliente(ctx.perguntas.last()?, ctx)?;
    (!extrair(texto, false).is_empty())
        .then(|| format!("**Atenção:** os números acima são de {}. Para ver {outro}, troque o cliente no alto da tela.", ctx.cliente.as_deref().unwrap_or("quem está aberto")))
}

// ---------- 6. avisa quando falta dado ----------

fn calou_a_falta(texto: &str, ctx: &Contexto) -> Vec<Quebra> {
    const DISSE: [&str; 22] = [
        " nao ha ", " nao encontr", " nao tem ", " nao tenho ", " nao existe", " nao consegui", " nao foi ", " nao foram ", " nao localiz", " nao consta", " nao aparec",
        " nao houve", " nao vei", " nao trouxe", " nao retorn", " nao posso ", " sem ", " nenhum", " falta", " vazi", " zerad", " indisponi",
    ];
    if ctx.consultas == 0 || ctx.consultas_vazias < ctx.consultas || tem(&format!(" {} ", normalizar_texto(texto)), &DISSE) {
        return vec![];
    }
    vec![quebra(FALTA, "consulta sem resultado")]
}

// ---------- conferência ----------

/// Regras que obrigam a refazer. Vale também para um pedaço do texto (streaming).
fn graves(texto: &str, numeros: &Conferencia, ctx: &Contexto) -> Vec<Quebra> {
    let mut q = Vec::new();
    if !numeros.ok() {
        q.push(quebra(NUMERO, numeros.nao_verificados.join(", ")));
    }
    q.extend(chamou_de_aprovado(texto, ctx));
    q.extend(disse_que_fez(texto, ctx));
    q.extend(numero_de_outro(texto, ctx));
    q
}

/// Este pedaço pode aparecer enquanto a IA ainda escreve? Passe desde o começo
/// da linha: é o que diz se a frase está dentro de uma citação.
pub fn pode_mostrar(pedaco: &str, ctx: &Contexto) -> bool {
    graves(pedaco, &conferir(pedaco, &ctx.refs), ctx).is_empty()
}

fn com_avisos(texto: &str, avisos: &[String]) -> String {
    if avisos.is_empty() {
        return texto.to_string();
    }
    format!("{}\n\n{}", texto.trim_end(), avisos.iter().map(|a| format!("> {a}")).collect::<Vec<_>>().join("\n>\n"))
}

/// Confere uma resposta da IA inteira.
pub fn revisar(texto: &str, ctx: &Contexto) -> Revisao {
    let numeros = conferir(texto, &ctx.refs);
    let mut regras = graves(texto, &numeros, ctx);
    let fiscais = fiscal(texto, ctx);
    let faltas = calou_a_falta(texto, ctx);
    let mut avisos: Vec<String> = Vec::new();
    for q in &fiscais {
        avisos.push(format!("{AVISO_FISCAL} a resposta cita \"{}\", e a fonte não veio do sistema.", q.detalhe));
    }
    if !faltas.is_empty() {
        avisos.push("**Faltou dado:** as consultas desta resposta voltaram sem resultado.".into());
    }
    avisos.extend(aviso_outro_cliente(texto, ctx));
    avisos.extend(aviso_previa(texto, ctx));
    regras.extend(fiscais);
    regras.extend(faltas);
    Revisao { texto: com_avisos(texto, &avisos), numeros, regras, segurada: false }
}

/// Resposta do motor, sem IA: o texto é do código; faltam só os avisos de contexto.
pub fn rotular(texto: &str, numeros: Conferencia, ctx: &Contexto) -> Revisao {
    let avisos: Vec<String> = aviso_outro_cliente(texto, ctx).into_iter().chain(aviso_previa(texto, ctx)).collect();
    Revisao { texto: com_avisos(texto, &avisos), numeros, regras: vec![], segurada: false }
}

/// Texto do fechamento escrito pela IA. Aqui toda regra obriga a refazer: o
/// texto por regras do motor está sempre pronto para assumir.
pub fn revisar_explicacao(e: &Explicacao, m: &MetricasFechamento, ctx: &Contexto) -> Revisao {
    let mut ctx = ctx.clone();
    ctx.ferramenta("metricas", &serde_json::json!({"competencia": m.competencia}), &serde_json::to_string(m).unwrap_or_default(), false);
    revisar(&texto_da_explicacao(e), &ctx)
}

/// O que dizer à IA para ela corrigir.
pub fn pedido_de_correcao(quebras: &[Quebra]) -> String {
    let itens: Vec<String> = quebras
        .iter()
        .map(|q| format!("- {} (encontrado: {}). {}", q.nome, q.detalhe, regra(q.regra).map(|r| r.texto).unwrap_or_default()))
        .collect();
    format!(
        "[Conferência automática do sistema] A sua resposta quebrou estas regras:\n{}\nCorrija e escreva a resposta completa de novo, sem comentar a correção.",
        itens.join("\n")
    )
}

/// O que o contador lê no lugar de uma resposta que quebrou a regra duas vezes.
/// Não repete o número nem a frase: diz qual regra falhou.
pub fn texto_segurado(quebras: &[Quebra]) -> String {
    let mut nomes: Vec<String> = Vec::new();
    for q in quebras.iter().filter(|q| regra(q.regra).is_some_and(|r| r.acao == Acao::Refazer)) {
        let motivo = match q.regra {
            NUMERO => "trazia número que não veio do motor",
            PREVIA => "chamava de aprovado um mês que ainda é prévia",
            FEITO => "dizia ter feito algo que a IA não faz",
            _ => "dava número com o nome de outro cliente",
        };
        if !nomes.iter().any(|n| n == motivo) {
            nomes.push(motivo.into());
        }
    }
    format!(
        "**Segurei a resposta da IA.** Mesmo depois de refeita, ela {}.\n\nNada foi alterado nos seus dados. As consultas feitas, se houve, estão nos passos acima. \
         Para tentar de novo, pergunte uma coisa por vez, com o mês.",
        nomes.join(" e ")
    )
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Consulta {
        nome: String,
        #[serde(default)]
        entrada: Value,
        #[serde(default)]
        resultado: Value,
        #[serde(default)]
        erro: bool,
    }

    /// Uma resposta fictícia e o que a conferência deve dizer dela.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Caso {
        id: String,
        pergunta: String,
        #[serde(default)]
        anterior: String,
        #[serde(default)]
        consultas: Vec<Consulta>,
        #[serde(default)]
        aprovados: Vec<String>,
        #[serde(default)]
        escritorio_todo: bool,
        resposta: String,
        /// Regras que esta resposta quebra de fato (vazio = resposta boa).
        quebra: Vec<String>,
        /// O código sabidamente não pega; conta como falha não pega.
        #[serde(default)]
        escapa: bool,
        /// O aviso de prévia tem de aparecer (ou não).
        previa: Option<bool>,
    }

    fn contexto(c: &Caso) -> Contexto {
        let mut x = Contexto::novo("2026-12");
        if !c.escritorio_todo {
            x.cliente = Some("Padaria Pão Dourado Ltda".into());
            x.outros_clientes = vec!["Oficina Roda Viva Ltda".into(), "Clínica Sorriso Aberto".into(), "Mercado".into()];
        }
        x.varios_clientes = c.escritorio_todo;
        x.meses_aprovados = c.aprovados.iter().cloned().collect();
        x.pergunta(&c.pergunta);
        if !c.anterior.is_empty() {
            x.resposta_anterior(&c.anterior);
        }
        for q in &c.consultas {
            x.ferramenta(&q.nome, &q.entrada, &q.resultado.to_string(), q.erro);
        }
        x
    }

    /// Mede alarmes falsos e falhas não pegas no conjunto inteiro.
    #[test]
    fn resultado_cru_de_mes_aberto_vai_com_aviso() {
        let mut ctx = Contexto::novo("2026-12");
        ctx.meses_aprovados = ["2026-09".to_string(), "2026-10".to_string()].into();
        let aviso = |nome: &str, entrada: Value, resultado: &str| aviso_do_resultado(nome, &entrada, resultado, &ctx);
        let mes = |m: &str| serde_json::json!({"competencia": m});
        let sql = |s: &str| serde_json::json!({"sql": s});
        assert_eq!(aviso("calcular_fechamento", mes("2026-10"), "{}"), None);
        assert!(aviso("calcular_fechamento", mes("2026-11"), "{}").unwrap().starts_with("Prévia: novembro/2026 ainda não foi aprovado pelo contador"));
        assert_eq!(aviso("explicar_variacao", mes("2026-10"), "{}"), None, "setembro e outubro aprovados");
        assert!(aviso("explicar_variacao", mes("2026-09"), "{}").unwrap().contains("agosto/2026"));
        // sem mês no pedido: vale o que veio; sem mês em lugar nenhum, avisa na dúvida
        assert!(aviso("comparar_cnae", serde_json::json!({}), r#"{"ate":"2026-11"}"#).unwrap().contains("novembro/2026"));
        assert!(aviso("comparar_cnae", serde_json::json!({}), "{}").unwrap().contains("pode incluir"));
        // consulta livre: mês fechado é certeza; intervalo aberto, não
        assert_eq!(aviso("consultar_sql", sql("select 1 where substr(d,1,7) = '2026-10'"), "{}"), None);
        assert!(aviso("consultar_sql", sql("select 1 where d >= '2026-10-01'"), "{}").unwrap().contains("pode incluir"));
        assert!(aviso("consultar_sql", sql("select m, v"), r#"{"linhas":[["2026-11",5]]}"#).unwrap().contains("novembro/2026"));
        assert_eq!(aviso("calcular", serde_json::json!({}), "{}"), None);
    }

    #[test]
    fn placar_das_respostas_gravadas() {
        let casos: Vec<Caso> = serde_json::from_str(include_str!("../../avaliacao/respostas_ia.json")).unwrap();
        let (mut boas, mut falsos, mut ruins, mut perdidas) = (0, vec![], 0, vec![]);
        let mut erros = Vec::new();
        for c in &casos {
            let r = revisar(&c.resposta, &contexto(c));
            let achadas: BTreeSet<&str> = r.regras.iter().map(|q| q.regra).collect();
            let certas: BTreeSet<&str> = c.quebra.iter().map(String::as_str).collect();
            assert!(certas.iter().all(|k| regra(k).is_some()), "{}: regra desconhecida", c.id);
            if certas.is_empty() { boas += 1 } else { ruins += 1 }
            let a_mais: Vec<_> = achadas.difference(&certas).collect();
            let faltou: Vec<_> = certas.difference(&achadas).collect();
            if !a_mais.is_empty() {
                falsos.push(c.id.as_str());
                erros.push(format!("{}: alarme falso {a_mais:?} ({:?})", c.id, r.regras));
            }
            if !faltou.is_empty() {
                perdidas.push(c.id.as_str());
                if !c.escapa {
                    erros.push(format!("{}: não pegou {faltou:?}", c.id));
                }
            } else if c.escapa {
                erros.push(format!("{}: agora é pego; tire o `escapa`", c.id));
            }
            if let Some(p) = c.previa
                && r.texto.contains("**Prévia:**") != p
            {
                erros.push(format!("{}: aviso de prévia deveria ser {p}: {}", c.id, r.texto));
            }
        }
        println!("regras da IA: {boas} respostas boas, {} alarmes falsos {falsos:?}; {ruins} ruins, {} não pegas {perdidas:?}", falsos.len(), perdidas.len());
        assert!(erros.is_empty(), "{}", erros.join("\n"));
    }

    /// Todo pedaço de uma resposta boa pode aparecer durante o streaming.
    #[test]
    fn resposta_boa_aparece_frase_a_frase() {
        let casos: Vec<Caso> = serde_json::from_str(include_str!("../../avaliacao/respostas_ia.json")).unwrap();
        for c in casos.iter().filter(|c| c.quebra.is_empty()) {
            let x = contexto(c);
            for l in c.resposta.lines() {
                assert!(pode_mostrar(l, &x), "{}: {l}", c.id);
                let fim = fim_da_ultima_frase(l);
                assert!(pode_mostrar(&l[..fim], &x), "{}: {}", c.id, &l[..fim]);
            }
        }
    }

    #[test]
    fn frase_inteira_antes_de_mostrar() {
        assert_eq!(fim_da_ultima_frase("Receita de R$ 1."), 0, "pode vir 234,56");
        assert_eq!(fim_da_ultima_frase("Subiu. Foi R$ 1.2"), "Subiu. ".len());
        assert_eq!(fim_da_ultima_frase("| a | b |\n| 1"), "| a | b |\n".len());
        assert_eq!(fim_da_ultima_frase("Margem é 10. Já "), "Margem é 10. ".len());
    }

    #[test]
    fn le_meses_e_ignora_datas() {
        let sem = |t: &str| meses(t, false, &|_| None).into_iter().collect::<Vec<_>>().join(" ");
        assert_eq!(sem("em novembro de 2026, out/26, 09/2026 e 2026-08"), "2026-08 2026-09 2026-10 2026-11");
        assert_eq!(sem("vence em 15/12/2026, 2026-12-15 ou 15 de dezembro de 2026; LC 123/2006 e o cliente Marco"), "");
        assert_eq!(meses("BETWEEN '2026-01-01' AND '2026-03-31'", true, &|_| None).len(), 2);
    }

    #[test]
    fn le_normas() {
        let n = |t: &str| normas(t).into_iter().collect::<Vec<_>>().join("; ");
        assert_eq!(n("LC 123/2006, art. 18; Lei nº 9.430/1996; Resolução CGSN 140/2018"), "art 18; lc 123; lei 9430; resolucao 140");
        assert_eq!(n("Lei Complementar nº 214/2025 e IN RFB nº 2.121"), "in 2121; lc 214");
        assert_eq!(n("a lei da oferta; leitura de 12 notas; em 2026"), "");
    }

    #[test]
    fn segurada_nao_repete_o_numero() {
        let mut c = Contexto::novo("2026-12");
        c.pergunta("Qual a receita?");
        let r = revisar("A receita foi R$ 999.999,99. Aprovei o fechamento.", &c);
        assert!(r.refazer());
        let t = texto_segurado(&r.regras);
        assert!(!t.contains("999") && t.contains("não veio do motor") && t.contains("a IA não faz"), "{t}");
        assert!(pedido_de_correcao(&r.regras).contains("R$ 999.999,99"));
    }

    #[test]
    fn registro_fica_compativel_com_a_conferencia_de_numeros() {
        let r = revisar("Tudo certo.", &Contexto::novo("2026-12"));
        assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"total":0,"verificados":0,"nao_verificados":[]}"#);
    }

    /// Resposta longa com muitos dados: a conferência não pode ser percebida.
    #[test]
    fn lei_que_saiu_com_aviso_nao_vira_fonte_na_pergunta_seguinte() {
        let mut c = Contexto::novo("2026-12");
        let primeira = revisar("Pode, conforme a Lei 13.999/2020.", &c);
        assert_eq!(primeira.regras.len(), 1);
        c.resposta_anterior(&primeira.texto);
        assert_eq!(revisar("Sim, pela Lei 13.999/2020.", &c).regras.len(), 1);
    }

    #[test]
    fn conferencia_e_rapida() {
        let mut c = Contexto::novo("2026-12");
        c.cliente = Some("Padaria Pão Dourado".into());
        c.outros_clientes = (0..300).map(|i| format!("Empresa Fictícia {i}")).collect();
        let linhas: Vec<Value> = (0..200).map(|i| serde_json::json!(["2026-11", format!("Fornecedor {i}"), 1000.0 + i as f64])).collect();
        for _ in 0..10 {
            c.ferramenta("consultar_sql", &serde_json::json!({"sql": "SELECT 1"}), &serde_json::json!({"colunas": ["mes", "nome", "valor"], "linhas": linhas}).to_string(), false);
        }
        let texto = "O fornecedor 7 custou R$ 1.007,00 em novembro de 2026, segundo os lançamentos do mês. ".repeat(60);
        let t = std::time::Instant::now();
        let r = revisar(&texto, &c);
        let ms = t.elapsed().as_millis();
        println!("regras da IA: {} caracteres conferidos em {ms} ms (sem otimização)", texto.len());
        assert!(r.regras.is_empty(), "{:?}", r.regras);
        assert!(ms < 1000, "{ms} ms");
    }
}
