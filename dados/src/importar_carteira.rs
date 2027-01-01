//! Migração da carteira (demanda L9): a lista de clientes que o sistema contábil anterior exporta
//! (Domínio, Questor, Alterdata, Contmatic) ou a planilha do próprio escritório entra de uma vez, e o
//! escritório começa sem digitar cliente.
//!
//! Não temos o layout oficial de nenhum desses sistemas, e a leitura não finge que tem: ela acha a
//! linha de cabeçalho e lê cada coluna pelo nome, com os nomes mais comuns (sinônimos: "Razão
//! Social", "Nome Empresarial", "CNPJ/CPF", "Tributação"...). O escritório confere e acerta na
//! prévia, e o mapeamento conferido fica lembrado para o próximo arquivo com o mesmo cabeçalho.
//!
//! Antes de gravar, a prévia diz linha a linha o que entra, o que já existe (mesmo CNPJ: atualizar
//! ou pular, escolha do escritório), o que tem erro (CNPJ ou CPF com dígito verificador errado,
//! inclusive o CNPJ alfanumérico; regime que não se sabe qual é) e o que fica faltando no cadastro
//! de cada cliente. A gravação é uma transação só e fica registrada para ser desfeita.
//!
//! Nada aqui é IA nem conta: é leitura de cadastro, por regra fixa.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::SqlitePool;

use crate::util::{cnpj_confere, doc_fiscal, e_cnpj, formatar_documento, normalizar_texto, parse_data};
use motor::planilha::{self, Arquivo};

#[derive(Debug, thiserror::Error)]
pub enum ErroCarteira {
    #[error("{0}")]
    Invalido(String),
    /// A carteira mudou entre a prévia e a gravação: é preciso conferir de novo.
    #[error("{0}")]
    Mudou(String),
    #[error("{0}")]
    NaoEncontrado(String),
    #[error("erro de banco de dados: {0}")]
    Banco(#[from] sqlx::Error),
}

/// Mais que isso, o arquivo provavelmente não é uma lista de clientes (ou é para dividir).
pub const MAX_LINHAS: usize = 20_000;

// ---------- campos e sinônimos de cabeçalho ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Campo {
    Codigo,
    Nome,
    Fantasia,
    Documento,
    InscricaoEstadual,
    InscricaoMunicipal,
    Regime,
    Anexo,
    FatorR,
    Cnae,
    Segmento,
    MunicipioUf,
    Municipio,
    Uf,
    Abertura,
    Folha,
    Situacao,
    Responsavel,
    Email,
    Telefone,
}

pub struct DefCampo {
    pub campo: Campo,
    pub rotulo: &'static str,
    /// Já normalizados (`normalizar_texto`). Os de até 3 letras só valem como a palavra inteira ou a primeira.
    sinonimos: &'static [&'static str],
}

/// Na ordem de prioridade: o título que contém dois sinônimos fica com o primeiro campo desta lista
/// ("E-mail do responsável" é e-mail; "Data de início de atividade" é abertura, não segmento).
pub const CAMPOS: &[DefCampo] = &[
    DefCampo { campo: Campo::Email, rotulo: "E-mail do responsável", sinonimos: &["e mail", "email", "correio eletronico"] },
    DefCampo { campo: Campo::Telefone, rotulo: "Telefone do responsável", sinonimos: &["telefone", "fone", "celular", "whatsapp", "tel", "contato telefonico"] },
    DefCampo { campo: Campo::Fantasia, rotulo: "Nome fantasia", sinonimos: &["nome fantasia", "fantasia"] },
    DefCampo { campo: Campo::Cnae, rotulo: "CNAE", sinonimos: &["cnae", "cnae principal", "cnae fiscal", "atividade economica"] },
    DefCampo {
        campo: Campo::Abertura,
        rotulo: "Data de abertura",
        sinonimos: &[
            "data de abertura", "abertura", "inicio de atividade", "inicio das atividades", "inicio atividades", "inicio atividade",
            "data de inicio", "data inicio", "data de constituicao", "constituicao", "inicio",
        ],
    },
    DefCampo { campo: Campo::InscricaoEstadual, rotulo: "Inscrição estadual", sinonimos: &["inscricao estadual", "insc estadual", "ie", "i e"] },
    DefCampo { campo: Campo::InscricaoMunicipal, rotulo: "Inscrição municipal", sinonimos: &["inscricao municipal", "insc municipal", "im", "i m", "ccm"] },
    DefCampo { campo: Campo::MunicipioUf, rotulo: "Município/UF", sinonimos: &["municipio uf", "cidade uf", "municipio estado", "cidade estado"] },
    DefCampo { campo: Campo::Municipio, rotulo: "Município", sinonimos: &["municipio", "cidade"] },
    DefCampo { campo: Campo::Uf, rotulo: "UF", sinonimos: &["uf", "estado"] },
    DefCampo {
        campo: Campo::Documento,
        rotulo: "CNPJ/CPF",
        sinonimos: &["cnpj cpf", "cpf cnpj", "cnpj ou cpf", "cnpj", "cpf", "inscricao federal", "documento", "numero de inscricao", "n inscricao"],
    },
    DefCampo { campo: Campo::Situacao, rotulo: "Situação (ativa ou baixada)", sinonimos: &["situacao", "situacao cadastral", "status"] },
    DefCampo {
        campo: Campo::Regime,
        rotulo: "Regime tributário",
        sinonimos: &["regime tributario", "regime", "tributacao", "forma de tributacao", "regime de tributacao", "enquadramento tributario", "regime federal"],
    },
    DefCampo { campo: Campo::FatorR, rotulo: "Fator R", sinonimos: &["fator r"] },
    DefCampo { campo: Campo::Anexo, rotulo: "Anexo do Simples", sinonimos: &["anexo", "anexo do simples", "anexo simples"] },
    DefCampo {
        campo: Campo::Folha,
        rotulo: "Tem folha (empregados)",
        sinonimos: &["folha", "tem folha", "possui folha", "folha de pagamento", "empregados", "funcionarios", "qtd empregados", "n empregados"],
    },
    DefCampo {
        campo: Campo::Codigo,
        rotulo: "Código no sistema anterior",
        sinonimos: &["codigo", "cod", "cod empresa", "codigo da empresa", "codigo empresa", "n empresa", "id"],
    },
    DefCampo {
        campo: Campo::Responsavel,
        rotulo: "Responsável",
        sinonimos: &["responsavel", "nome do responsavel", "socio responsavel", "socio administrador", "socio", "administrador", "contato"],
    },
    DefCampo { campo: Campo::Segmento, rotulo: "Segmento", sinonimos: &["segmento", "ramo", "ramo de atividade", "atividade"] },
    DefCampo {
        campo: Campo::Nome,
        rotulo: "Razão social",
        sinonimos: &["razao social", "nome empresarial", "nome", "empresa", "cliente", "denominacao", "denominacao social", "nome da empresa", "nome do cliente"],
    },
];

fn rotulo(c: Campo) -> &'static str {
    CAMPOS.iter().find(|d| d.campo == c).map(|d| d.rotulo).unwrap_or("")
}

/// Campo que o título sugere e a força: 2 = é um sinônimo; 1 = contém um.
pub fn campo_do_titulo(titulo: &str) -> Option<(Campo, u8)> {
    let t = normalizar_texto(titulo);
    if t.is_empty() {
        return None;
    }
    if let Some(d) = CAMPOS.iter().find(|d| d.sinonimos.contains(&t.as_str())) {
        return Some((d.campo, 2));
    }
    let palavras: Vec<&str> = t.split(' ').collect();
    CAMPOS
        .iter()
        .find(|d| {
            d.sinonimos.iter().any(|s| {
                let sp: Vec<&str> = s.split(' ').collect();
                if s.len() <= 3 { palavras.starts_with(&sp) } else { palavras.windows(sp.len()).any(|j| j == sp.as_slice()) }
            })
        })
        .map(|d| (d.campo, 1))
}

/// Coluna de cada campo pelo título. Dois títulos para o mesmo campo: fica o que é sinônimo exato
/// e, empatados, o mais curto ("CNPJ" ganha de "CPF do sócio").
fn sugerir(cab: &[String]) -> BTreeMap<Campo, usize> {
    let mut melhor: BTreeMap<Campo, (u8, usize, usize)> = BTreeMap::new();
    for (i, t) in cab.iter().enumerate() {
        let Some((c, forca)) = campo_do_titulo(t) else { continue };
        let palavras = normalizar_texto(t).split(' ').count();
        let ganha = match melhor.get(&c) {
            None => true,
            Some(&(f, p, _)) => forca > f || (forca == f && palavras < p),
        };
        if ganha {
            melhor.insert(c, (forca, palavras, i));
        }
    }
    melhor.into_iter().map(|(c, (_, _, i))| (c, i)).collect()
}

/// Aba e linha do cabeçalho (índices a partir de 0): a que mais tem títulos conhecidos, entre as 30
/// primeiras linhas de cada aba, com o nome ou o CNPJ entre eles.
fn achar_cabecalho(a: &Arquivo) -> Option<(usize, usize)> {
    let mut achado = None;
    let mut melhor = 1;
    for (ia, aba) in a.abas.iter().enumerate() {
        for (il, l) in aba.linhas.iter().take(30).enumerate() {
            let m = sugerir(l);
            let tem_chave = [Campo::Nome, Campo::Fantasia, Campo::Documento].iter().any(|c| m.contains_key(c));
            if tem_chave && m.len() > melhor {
                melhor = m.len();
                achado = Some((ia, il));
            }
        }
    }
    achado
}

/// Impressão da estrutura: os títulos do cabeçalho, normalizados (FNV-1a, como a da planilha).
fn impressao(cab: &[String]) -> String {
    let texto = cab.iter().map(|c| normalizar_texto(c)).collect::<Vec<_>>().join(";");
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in texto.trim_end_matches(';').bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

// ---------- leitura de cada valor ----------

const UFS: [&str; 27] = [
    "AC", "AL", "AM", "AP", "BA", "CE", "DF", "ES", "GO", "MA", "MG", "MS", "MT", "PA", "PB", "PE", "PI", "PR", "RJ", "RN", "RO", "RR", "RS", "SC", "SE", "SP", "TO",
];

pub const REGIMES: [(&str, &str); 4] = [("simples_nacional", "Simples Nacional"), ("lucro_presumido", "Lucro Presumido"), ("lucro_real", "Lucro Real"), ("mei", "MEI")];

fn rotulo_regime(r: &str) -> &str {
    REGIMES.iter().find(|(c, _)| *c == r).map(|(_, n)| *n).unwrap_or(r)
}

/// O regime pelo nome que os sistemas costumam usar. `None` = não se sabe (o escritório escolhe).
pub fn ler_regime(v: &str) -> Option<&'static str> {
    let n = normalizar_texto(v);
    let p: Vec<&str> = n.split(' ').collect();
    let tem = |x: &str| p.contains(&x);
    if n.is_empty() || n.contains("nao optante") || tem("excluida") || tem("excluido") {
        return None;
    }
    if tem("mei") || tem("simei") || n.contains("microempreendedor") {
        Some("mei")
    } else if tem("simples") || n == "sn" {
        Some("simples_nacional")
    } else if tem("presumido") || n == "lp" {
        Some("lucro_presumido")
    } else if tem("real") || n == "lr" {
        Some("lucro_real")
    } else {
        None
    }
}

/// Anexo do Simples ("III", "Anexo 3", "V - fator R") e o fator R, quando o texto diz.
fn ler_anexo(v: &str) -> Result<(Option<&'static str>, Option<bool>), String> {
    let n = normalizar_texto(v);
    if n.is_empty() {
        return Ok((None, None));
    }
    let mut fator = n.contains("fator r").then_some(true);
    let achados: Vec<&'static str> = n
        .split(' ')
        .filter_map(|t| match t {
            "i" | "1" => Some("I"),
            "ii" | "2" => Some("II"),
            "iii" | "3" => Some("III"),
            "iv" | "4" => Some("IV"),
            "v" | "5" => Some("V"),
            _ => None,
        })
        .collect();
    // "III ou V": é a atividade do fator R
    if achados.contains(&"III") && achados.contains(&"V") {
        fator = Some(true);
    }
    match achados.first() {
        Some(a) => Ok((Some(a), fator)),
        None => Err(format!("anexo \"{}\" não entendido (use I, II, III, IV ou V); ficou em branco", v.trim())),
    }
}

fn ler_sim_nao(v: &str) -> Option<bool> {
    let n = normalizar_texto(v);
    match n.as_str() {
        "s" | "sim" | "x" | "true" | "verdadeiro" | "yes" | "y" | "possui" | "tem" => Some(true),
        "n" | "nao" | "false" | "falso" | "no" | "nao possui" | "nao tem" | "-" => Some(false),
        // folha pelo número de empregados
        _ => n.parse::<u32>().ok().map(|q| q > 0),
    }
}

fn inativa(v: &str) -> bool {
    let n = normalizar_texto(v);
    ["inativ", "baixad", "encerrad", "paralisad", "suspens", "extint", "cancelad", "desativad", "inapt"].iter().any(|p| n.contains(p))
}

pub fn cpf_confere(d: &str) -> bool {
    let v: Vec<u32> = d.bytes().filter(u8::is_ascii_digit).map(|b| u32::from(b - b'0')).collect();
    if v.len() != 11 || d.len() != 11 || v.iter().all(|&x| x == v[0]) {
        return false;
    }
    let dv = |n: usize| {
        let s: u32 = (0..n).map(|i| v[i] * (n as u32 + 1 - i as u32)).sum();
        match (s * 10) % 11 {
            10 => 0,
            r => r,
        }
    };
    dv(9) == v[9] && dv(10) == v[10]
}

/// O documento lido: sem pontuação e conferido. `Ok(None)` = não informado; `Ok((doc, aviso))`.
fn ler_documento(v: &str) -> Result<Option<(String, Option<String>)>, String> {
    let d = doc_fiscal(v);
    if d.is_empty() {
        return Ok(None);
    }
    let mostrado = v.trim();
    let repetido = d.bytes().all(|b| b == d.as_bytes()[0]);
    if e_cnpj(&d) {
        return if cnpj_confere(&d) && !repetido {
            Ok(Some((d, None)))
        } else {
            Err(format!("CNPJ {} com dígito verificador errado", formatar_documento(&d)))
        };
    }
    if !d.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("\"{mostrado}\" não é CNPJ nem CPF"));
    }
    let zeros = Some("a planilha tinha tirado os zeros do começo do número; foram recolocados".to_string());
    match d.len() {
        11 if cpf_confere(&d) => Ok(Some((d, None))),
        11 => Err(format!("CPF {} com dígito verificador errado", formatar_documento(&d))),
        12 | 13 => {
            let c = format!("{d:0>14}");
            if cnpj_confere(&c) { Ok(Some((c, zeros))) } else { Err(format!("CNPJ {} com dígito verificador errado (ou faltando número)", mostrado)) }
        }
        9 | 10 => {
            let c = format!("{d:0>11}");
            if cpf_confere(&c) { Ok(Some((c, zeros))) } else { Err(format!("documento {mostrado} com dígito verificador errado (ou faltando número)")) }
        }
        n => Err(format!("documento {mostrado} com {n} dígitos: o CNPJ tem 14 e o CPF, 11")),
    }
}

fn texto(v: &str, max: usize) -> Option<String> {
    let t = v.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then(|| t.chars().take(max).collect())
}

// ---------- mapeamento, prévia e plano ----------

/// Colunas escolhidas e os nomes de regime do arquivo que o escritório disse o que são.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Mapeamento {
    #[serde(default)]
    pub colunas: BTreeMap<Campo, usize>,
    /// Nome de regime do arquivo (normalizado) → regime da Ledvia; vazio = entra sem regime (pendência).
    #[serde(default)]
    pub regimes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Existentes {
    Atualizar,
    #[default]
    Pular,
}

/// O que o escritório escolheu na prévia. Sem mapeamento: o lembrado, ou o dos títulos.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Pedido {
    #[serde(default)]
    pub mapeamento: Option<Mapeamento>,
    #[serde(default)]
    pub existentes: Existentes,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Acao {
    Novo,
    Atualizar,
    /// Já existe e o arquivo não traz nada diferente.
    Igual,
    /// Já existe e o escritório escolheu não mexer.
    Pular,
    Erro,
    /// Empresa baixada ou linha sem empresa (título, total, rodapé).
    Ignorar,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinhaPrevia {
    /// Número da linha na planilha (a primeira é 1).
    pub linha: usize,
    pub acao: Acao,
    pub nome: String,
    pub documento: Option<String>,
    pub regime: Option<String>,
    /// O cliente que já existe com o mesmo CNPJ (ou, sem CNPJ, o mesmo nome).
    pub cliente_id: Option<i64>,
    /// "regime: não informado → Simples Nacional" (só em quem já existe).
    pub mudancas: Vec<String>,
    pub erros: Vec<String>,
    pub avisos: Vec<String>,
    /// O que fica faltando no cadastro depois de importar.
    pub falta: Vec<String>,
    /// Coluna do cadastro → valor a gravar (no novo, tudo; no que existe, só o que muda).
    #[serde(skip)]
    valores: Map<String, Value>,
    #[serde(skip)]
    antes: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ColunaArquivo {
    pub indice: usize,
    pub titulo: String,
    pub campo: Option<Campo>,
    /// Até 3 valores diferentes, para conferir.
    pub exemplos: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CampoInfo {
    pub campo: Campo,
    pub rotulo: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ValorRegime {
    /// Como está no arquivo (a primeira vez).
    pub valor: String,
    /// A chave do mapeamento (normalizada).
    pub chave: String,
    pub linhas: usize,
    pub regime: Option<String>,
    /// "lido" (pelo nome), "escolhido" (pelo escritório) ou "desconhecido".
    pub origem: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Totais {
    pub linhas: usize,
    pub novos: usize,
    pub atualizar: usize,
    pub iguais: usize,
    pub pular: usize,
    pub erros: usize,
    pub ignoradas: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResumoPendencia {
    pub item: String,
    pub clientes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Lembrada {
    pub exemplo: Option<String>,
    pub usos: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Previa {
    pub arquivo: String,
    pub aba: String,
    /// Linha do cabeçalho na planilha (a primeira é 1).
    pub linha_cabecalho: usize,
    pub impressao: String,
    /// A estrutura já foi conferida antes: as colunas vieram da memória.
    pub lembrada: Option<Lembrada>,
    pub colunas: Vec<ColunaArquivo>,
    pub campos: Vec<CampoInfo>,
    pub mapeamento: Mapeamento,
    pub regimes: Vec<ValorRegime>,
    pub existentes: Existentes,
    pub totais: Totais,
    pub pendencias: Vec<ResumoPendencia>,
    pub avisos: Vec<String>,
    pub linhas: Vec<LinhaPrevia>,
}

/// Colunas de `clientes` que a importação grava.
const COLUNAS: [&str; 17] = [
    "nome",
    "cnpj",
    "regime_tributario",
    "anexo_simples",
    "fator_r",
    "cnae",
    "segmento",
    "data_abertura",
    "tem_folha",
    "inscricao_estadual",
    "inscricao_municipal",
    "municipio",
    "uf",
    "codigo_origem",
    "responsavel_nome",
    "responsavel_email",
    "responsavel_telefone",
];

fn rotulo_coluna(c: &str) -> &str {
    match c {
        "nome" => "nome",
        "cnpj" => "CNPJ",
        "regime_tributario" => "regime",
        "anexo_simples" => "anexo do Simples",
        "fator_r" => "fator R",
        "cnae" => "CNAE",
        "segmento" => "segmento",
        "data_abertura" => "data de abertura",
        "tem_folha" => "folha",
        "inscricao_estadual" => "inscrição estadual",
        "inscricao_municipal" => "inscrição municipal",
        "municipio" => "município",
        "uf" => "UF",
        "codigo_origem" => "código no sistema anterior",
        "responsavel_nome" => "responsável",
        "responsavel_email" => "e-mail do responsável",
        "responsavel_telefone" => "telefone do responsável",
        outro => outro,
    }
}

fn mostrar(coluna: &str, v: &Value) -> String {
    match (coluna, v) {
        (_, Value::Null) => "não informado".into(),
        ("fator_r" | "tem_folha", v) => if v.as_i64() == Some(1) { "sim" } else { "não" }.into(),
        ("regime_tributario", Value::String(s)) => rotulo_regime(s).into(),
        ("cnae", Value::String(s)) => motor::benchmark::formatar_cnae(s),
        ("cnpj", Value::String(s)) => formatar_documento(s),
        ("data_abertura", Value::String(s)) => match (s.get(..4), s.get(5..7), s.get(8..10)) {
            (Some(a), Some(m), Some(d)) => format!("{d}/{m}/{a}"),
            _ => s.clone(),
        },
        (_, Value::String(s)) => s.clone(),
        (_, outro) => outro.to_string(),
    }
}

/// Um cliente que já está na carteira do escritório.
#[derive(Debug, Clone)]
struct Existente {
    id: i64,
    valores: Map<String, Value>,
    /// Tem mês aprovado: trocar regime ou data de abertura muda conta feita na hora.
    aprovado: bool,
    /// Tem nota lida: dar CNPJ a ele relê as notas (isso é no cadastro, com a prévia do efeito).
    notas: bool,
}

#[derive(Debug, Default)]
struct Base {
    clientes: Vec<Existente>,
    por_doc: HashMap<String, usize>,
    por_nome: HashMap<String, usize>,
}

fn chave_nome(n: &str) -> String {
    normalizar_texto(n)
}

async fn carregar_base(ex: impl sqlx::SqliteExecutor<'_>, escritorio_id: i64) -> Result<Base, sqlx::Error> {
    let objeto = COLUNAS.iter().chain(["atividade_mei"].iter()).map(|c| format!("'{c}', c.{c}")).collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT c.id, json_object({objeto}),
                EXISTS (SELECT 1 FROM fechamentos f WHERE f.cliente_id = c.id AND f.status = 'revisado'),
                EXISTS (SELECT 1 FROM notas_fiscais n WHERE n.cliente_id = c.id)
         FROM clientes c WHERE c.escritorio_id = ? ORDER BY c.id"
    );
    let linhas: Vec<(i64, String, bool, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(escritorio_id).fetch_all(ex).await?;
    let mut base = Base::default();
    for (id, json, aprovado, notas) in linhas {
        let valores: Map<String, Value> = serde_json::from_str(&json).unwrap_or_default();
        let i = base.clientes.len();
        if let Some(Value::String(d)) = valores.get("cnpj") {
            base.por_doc.entry(d.clone()).or_insert(i);
        }
        if let Some(Value::String(n)) = valores.get("nome") {
            base.por_nome.entry(chave_nome(n)).or_insert(i);
        }
        base.clientes.push(Existente { id, valores, aprovado, notas });
    }
    Ok(base)
}

/// O que falta no cadastro para o resto do sistema calcular sem perguntar. `fator_r_informado` =
/// alguém já disse se a atividade tem fator R (o banco não sabe; a planilha sabe).
pub fn faltas(v: &Map<String, Value>, fator_r_informado: bool) -> Vec<String> {
    let vazio = |c: &str| v.get(c).is_none_or(|x| x.is_null() || x.as_str() == Some(""));
    let regime = v.get("regime_tributario").and_then(Value::as_str).unwrap_or("");
    let anexo = v.get("anexo_simples").and_then(Value::as_str).unwrap_or("");
    let fator = v.get("fator_r").and_then(Value::as_i64) == Some(1);
    let mut f = Vec::new();
    if vazio("cnpj") {
        f.push("CNPJ");
    }
    if regime.is_empty() {
        f.push("regime");
    }
    if regime == "simples_nacional" {
        if anexo.is_empty() {
            f.push("anexo do Simples");
        } else if matches!(anexo, "III" | "V") && !fator && !fator_r_informado {
            f.push("fator R");
        }
    }
    if regime == "mei" && vazio("atividade_mei") {
        f.push("atividade do MEI");
    }
    if matches!(regime, "simples_nacional" | "mei") && vazio("data_abertura") {
        f.push("data de abertura");
    }
    if vazio("cnae") {
        f.push("CNAE");
    }
    f.into_iter().map(String::from).collect()
}

/// Lê o arquivo e acha o cabeçalho.
pub fn abrir(nome: &str, bytes: &[u8]) -> Result<Arquivo, ErroCarteira> {
    planilha::ler(nome, bytes).map_err(|e| ErroCarteira::Invalido(format!("não consegui ler o arquivo: {e}")))
}

fn validar_mapeamento(m: &Mapeamento, largura: usize) -> Result<(), ErroCarteira> {
    let mut usadas = HashSet::new();
    for (c, &i) in &m.colunas {
        if i >= largura {
            return Err(ErroCarteira::Invalido(format!("a coluna escolhida para {} não existe neste arquivo", rotulo(*c))));
        }
        if !usadas.insert(i) {
            return Err(ErroCarteira::Invalido(format!("a mesma coluna foi escolhida para dois campos (um deles é {})", rotulo(*c))));
        }
    }
    for r in m.regimes.values() {
        if !r.is_empty() && !REGIMES.iter().any(|(c, _)| c == r) {
            return Err(ErroCarteira::Invalido(format!("regime \"{r}\" não existe; use simples_nacional, lucro_presumido, lucro_real ou mei")));
        }
    }
    Ok(())
}

/// Lê uma linha da planilha para as colunas do cadastro. `Err` = a linha não entra.
struct Lida {
    valores: Map<String, Value>,
    nome: String,
    doc: Option<String>,
    regime_bruto: Option<(String, String)>,
    fator_r_informado: bool,
    avisos: Vec<String>,
    erros: Vec<String>,
    inativa: bool,
}

fn ler_linha(l: &[String], m: &Mapeamento) -> Lida {
    let cel = |c: Campo| m.colunas.get(&c).and_then(|&i| l.get(i)).map(|s| s.trim()).filter(|s| !s.is_empty());
    let mut v = Map::new();
    let mut avisos = Vec::new();
    let mut erros = Vec::new();
    fn poe(v: &mut Map<String, Value>, col: &str, valor: Option<String>) {
        if let Some(x) = valor {
            v.insert(col.into(), Value::String(x));
        }
    }
    let nome = cel(Campo::Nome).and_then(|n| texto(n, 200)).or_else(|| cel(Campo::Fantasia).and_then(|n| texto(n, 200))).unwrap_or_default();
    if nome.is_empty() {
        erros.push("sem nome (razão social)".to_string());
    } else {
        poe(&mut v, "nome", Some(nome.clone()));
    }
    let mut doc = None;
    if let Some(d) = cel(Campo::Documento) {
        match ler_documento(d) {
            Ok(Some((d, aviso))) => {
                avisos.extend(aviso);
                doc = Some(d.clone());
                poe(&mut v, "cnpj", Some(d));
            }
            Ok(None) => {}
            Err(e) => erros.push(e),
        }
    }
    let regime_bruto = cel(Campo::Regime).map(|r| (r.to_string(), normalizar_texto(r))).filter(|(_, k)| !k.is_empty());
    let mut fator_r_informado = false;
    if let Some(a) = cel(Campo::Anexo) {
        match ler_anexo(a) {
            Ok((anexo, fator)) => {
                poe(&mut v, "anexo_simples", anexo.map(String::from));
                if let Some(f) = fator {
                    fator_r_informado = true;
                    v.insert("fator_r".into(), Value::from(i64::from(f)));
                }
            }
            Err(e) => avisos.push(e),
        }
    }
    if let Some(f) = cel(Campo::FatorR) {
        match ler_sim_nao(f) {
            Some(b) => {
                fator_r_informado = true;
                v.insert("fator_r".into(), Value::from(i64::from(b)));
            }
            None => avisos.push(format!("fator R \"{f}\" não entendido (use sim ou não); ficou em branco")),
        }
    }
    if let Some(c) = cel(Campo::Cnae) {
        match motor::benchmark::normalizar_cnae(c) {
            Some(c) => poe(&mut v, "cnae", Some(c)),
            None => avisos.push(format!("CNAE \"{c}\" não tem 7 dígitos; ficou em branco")),
        }
    }
    if let Some(d) = cel(Campo::Abertura) {
        let lida = parse_data(d).map(|x| x.format("%Y-%m-%d").to_string());
        match lida.as_deref().map(crate::cadastro::validar_data) {
            Some(Ok(Some(x))) => poe(&mut v, "data_abertura", Some(x)),
            _ => avisos.push(format!("data de abertura \"{d}\" não entendida; ficou em branco")),
        }
    }
    if let Some(f) = cel(Campo::Folha) {
        match ler_sim_nao(f) {
            Some(b) => {
                v.insert("tem_folha".into(), Value::from(i64::from(b)));
            }
            None => avisos.push(format!("folha \"{f}\" não entendida (use sim, não ou o número de empregados)")),
        }
    }
    poe(&mut v, "segmento", cel(Campo::Segmento).and_then(|s| texto(s, 80)));
    poe(&mut v, "inscricao_estadual", cel(Campo::InscricaoEstadual).and_then(|s| texto(s, 30)));
    poe(&mut v, "inscricao_municipal", cel(Campo::InscricaoMunicipal).and_then(|s| texto(s, 30)));
    poe(&mut v, "codigo_origem", cel(Campo::Codigo).and_then(|s| texto(s, 30)));
    poe(&mut v, "responsavel_nome", cel(Campo::Responsavel).and_then(|s| texto(s, 120)));
    // município e UF: juntos ("Campinas/SP", "Campinas - SP") ou separados
    let mut municipio = cel(Campo::Municipio).and_then(|s| texto(s, 80));
    let mut uf = cel(Campo::Uf).map(str::to_uppercase);
    if let Some(mu) = cel(Campo::MunicipioUf) {
        let (cidade, estado) = match mu.rsplit_once(['/', '-']) {
            Some((c, e)) if UFS.contains(&e.trim().to_uppercase().as_str()) => (c.trim(), Some(e.trim().to_uppercase())),
            _ => (mu, None),
        };
        municipio = municipio.or_else(|| texto(cidade, 80));
        uf = uf.or(estado);
    }
    poe(&mut v, "municipio", municipio);
    if let Some(u) = uf {
        if UFS.contains(&u.as_str()) {
            poe(&mut v, "uf", Some(u));
        } else {
            avisos.push(format!("UF \"{u}\" não existe; ficou em branco"));
        }
    }
    if let Some(e) = cel(Campo::Email) {
        let e = e.to_lowercase();
        let ok = !e.contains(char::is_whitespace) && e.split_once('@').is_some_and(|(a, d)| !a.is_empty() && d.contains('.') && !d.contains('@'));
        if ok {
            poe(&mut v, "responsavel_email", Some(e));
        } else {
            avisos.push(format!("e-mail \"{e}\" não parece um e-mail; ficou em branco"));
        }
    }
    if let Some(t) = cel(Campo::Telefone) {
        let d: String = t.chars().filter(char::is_ascii_digit).collect();
        if (10..=13).contains(&d.len()) {
            poe(&mut v, "responsavel_telefone", Some(d));
        } else {
            avisos.push(format!("telefone \"{t}\" sem DDD ou com dígitos a mais; ficou em branco"));
        }
    }
    let inativa = cel(Campo::Situacao).is_some_and(inativa);
    Lida { valores: v, nome, doc, regime_bruto, fator_r_informado, avisos, erros, inativa }
}

/// O plano completo: o que cada linha faz. Não grava nada.
fn planejar(arq: &Arquivo, pedido: &Pedido, lembrada: Option<(Mapeamento, Lembrada)>, base: &Base) -> Result<Previa, ErroCarteira> {
    let Some((ia, ic)) = achar_cabecalho(arq) else {
        return Err(ErroCarteira::Invalido(
            "não achei a linha de títulos: o arquivo precisa de uma linha com os nomes das colunas, como Razão Social e CNPJ".into(),
        ));
    };
    let aba = &arq.abas[ia];
    let cab = &aba.linhas[ic];
    let dados = &aba.linhas[ic + 1..];
    if dados.len() > MAX_LINHAS {
        return Err(ErroCarteira::Invalido(format!("o arquivo tem {} linhas; divida em arquivos de até {MAX_LINHAS}", dados.len())));
    }
    let largura = aba.linhas.iter().map(Vec::len).max().unwrap_or(0);
    let imp = impressao(cab);
    let sugerido = sugerir(cab);
    let (mapeamento, lembrada) = match (&pedido.mapeamento, lembrada) {
        (Some(m), l) => (m.clone(), l.map(|x| x.1)),
        (None, Some((m, l))) if validar_mapeamento(&m, largura).is_ok() => (m, Some(l)),
        _ => (Mapeamento { colunas: sugerido, regimes: BTreeMap::new() }, None),
    };
    validar_mapeamento(&mapeamento, largura)?;

    let cab_norm: Vec<String> = cab.iter().map(|c| normalizar_texto(c)).collect();
    let mut linhas = Vec::with_capacity(dados.len());
    let mut regimes: BTreeMap<String, ValorRegime> = BTreeMap::new();
    let mut vistos_doc: HashMap<String, usize> = HashMap::new();
    let mut vistos_nome: HashMap<String, usize> = HashMap::new();
    let mut reivindicados: HashMap<i64, usize> = HashMap::new();
    let mut totais = Totais::default();
    let mut pend: BTreeMap<String, usize> = BTreeMap::new();
    for (k, l) in dados.iter().enumerate() {
        let numero = ia_linha(ic, k);
        if l.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        // cabeçalho repetido (relatório com quebra de página)
        if l.iter().map(|c| normalizar_texto(c)).collect::<Vec<_>>() == cab_norm {
            continue;
        }
        totais.linhas += 1;
        let mut lida = ler_linha(l, &mapeamento);
        let mut linha = LinhaPrevia {
            linha: numero,
            acao: Acao::Novo,
            nome: lida.nome.clone(),
            documento: lida.doc.as_deref().map(formatar_documento),
            regime: None,
            cliente_id: None,
            mudancas: Vec::new(),
            erros: Vec::new(),
            avisos: std::mem::take(&mut lida.avisos),
            falta: Vec::new(),
            valores: Map::new(),
            antes: Map::new(),
        };
        // linha sem empresa: título, total ou rodapé
        if lida.nome.is_empty() && lida.doc.is_none() && lida.erros.len() <= 1 {
            linha.acao = Acao::Ignorar;
            linha.nome = l.iter().find(|c| !c.trim().is_empty()).cloned().unwrap_or_default().chars().take(80).collect();
            linha.avisos = vec!["linha sem nome nem CNPJ (título, total ou rodapé)".into()];
            totais.ignoradas += 1;
            linhas.push(linha);
            continue;
        }
        if lida.inativa {
            linha.acao = Acao::Ignorar;
            linha.avisos.insert(0, "empresa baixada ou inativa no sistema anterior".into());
            totais.ignoradas += 1;
            linhas.push(linha);
            continue;
        }
        let mut erros = lida.erros;
        // regime
        if let Some((bruto, chave)) = &lida.regime_bruto {
            let escolhido = mapeamento.regimes.get(chave);
            let (regime, origem) = match escolhido {
                Some(r) => ((!r.is_empty()).then(|| r.clone()), "escolhido"),
                None => match ler_regime(bruto) {
                    Some(r) => (Some(r.to_string()), "lido"),
                    None => (None, "desconhecido"),
                },
            };
            let item = regimes.entry(chave.clone()).or_insert_with(|| ValorRegime { valor: bruto.clone(), chave: chave.clone(), linhas: 0, regime: regime.clone(), origem });
            item.linhas += 1;
            if origem == "desconhecido" {
                erros.push(format!("regime \"{bruto}\" desconhecido: diga qual é em \"Nomes de regime\""));
            }
            if let Some(r) = regime {
                lida.valores.insert("regime_tributario".into(), Value::String(r.clone()));
                linha.regime = Some(r);
            }
        }
        // repetido no próprio arquivo
        if let Some(d) = &lida.doc {
            if let Some(&antes) = vistos_doc.get(d) {
                erros.push(format!("mesmo CNPJ/CPF da linha {antes}"));
            } else {
                vistos_doc.insert(d.clone(), numero);
            }
        } else if !lida.nome.is_empty() {
            let n = chave_nome(&lida.nome);
            if let Some(&antes) = vistos_nome.get(&n) {
                erros.push(format!("mesmo nome da linha {antes}, e sem CNPJ para diferenciar"));
            } else {
                vistos_nome.insert(n, numero);
            }
        }
        // já existe? pelo CNPJ; sem ele (no arquivo ou no cadastro), pelo nome
        let existente = match &lida.doc {
            Some(d) => base.por_doc.get(d).or_else(|| {
                base.por_nome.get(&chave_nome(&lida.nome)).filter(|&&i| base.clientes[i].valores.get("cnpj").is_none_or(Value::is_null))
            }),
            None => base.por_nome.get(&chave_nome(&lida.nome)),
        }
        .map(|&i| &base.clientes[i]);
        // duas linhas com CNPJs diferentes e o mesmo nome de um cliente sem CNPJ: não dá para saber qual é ele
        if erros.is_empty()
            && let Some(e) = existente
            && let Some(antes) = reivindicados.insert(e.id, numero)
        {
            erros.push(format!("é o mesmo cliente da linha {antes} (pelo nome); confira o CNPJ"));
        }
        if !erros.is_empty() {
            linha.acao = Acao::Erro;
            linha.erros = erros;
            totais.erros += 1;
            linhas.push(linha);
            continue;
        }
        match existente {
            None => {
                linha.falta = faltas(&lida.valores, lida.fator_r_informado);
                linha.valores = lida.valores;
                totais.novos += 1;
            }
            Some(e) => {
                linha.cliente_id = Some(e.id);
                let mut depois = e.valores.clone();
                for (col, novo) in &lida.valores {
                    let atual = e.valores.get(col).unwrap_or(&Value::Null);
                    if atual == novo {
                        continue;
                    }
                    if e.aprovado && matches!(col.as_str(), "regime_tributario" | "data_abertura") {
                        linha.avisos.push(format!(
                            "{} diferente do cadastro ({} → {}), mas há mês aprovado: troque no cadastro do cliente, que mostra o efeito",
                            rotulo_coluna(col),
                            mostrar(col, atual),
                            mostrar(col, novo)
                        ));
                        continue;
                    }
                    if e.notas && col == "cnpj" {
                        linha.avisos.push("o cliente já tem notas lidas: informe o CNPJ no cadastro dele, que relê as notas".into());
                        continue;
                    }
                    linha.mudancas.push(format!("{}: {} → {}", rotulo_coluna(col), mostrar(col, atual), mostrar(col, novo)));
                    linha.antes.insert(col.clone(), atual.clone());
                    linha.valores.insert(col.clone(), novo.clone());
                    depois.insert(col.clone(), novo.clone());
                }
                let fator_informado = lida.fator_r_informado || e.valores.get("fator_r").and_then(Value::as_i64) == Some(1);
                match pedido.existentes {
                    Existentes::Pular => {
                        linha.acao = Acao::Pular;
                        linha.falta = faltas(&e.valores, true);
                        linha.valores.clear();
                        linha.antes.clear();
                        totais.pular += 1;
                    }
                    Existentes::Atualizar if linha.valores.is_empty() => {
                        linha.acao = Acao::Igual;
                        linha.falta = faltas(&depois, fator_informado);
                        totais.iguais += 1;
                    }
                    Existentes::Atualizar => {
                        linha.acao = Acao::Atualizar;
                        linha.falta = faltas(&depois, fator_informado);
                        totais.atualizar += 1;
                    }
                }
            }
        }
        for f in &linha.falta {
            *pend.entry(f.clone()).or_default() += 1;
        }
        linhas.push(linha);
    }

    let mut avisos = Vec::new();
    if !mapeamento.colunas.contains_key(&Campo::Nome) && !mapeamento.colunas.contains_key(&Campo::Fantasia) {
        avisos.push("Escolha a coluna com o nome (razão social) do cliente: sem ela, nenhuma linha entra.".into());
    }
    if !mapeamento.colunas.contains_key(&Campo::Documento) {
        avisos.push("Sem coluna de CNPJ/CPF: quem já existe é achado só pelo nome, e o CNPJ de cada cliente vira pendência.".into());
    }
    if !mapeamento.colunas.contains_key(&Campo::Regime) {
        avisos.push("Sem coluna de regime: o regime de cada cliente vira pendência.".into());
    }
    let colunas = (0..largura)
        .map(|i| {
            let mut exemplos: Vec<String> = Vec::new();
            for l in dados {
                // o próprio título, quando o cabeçalho se repete, não é exemplo
                if let Some(c) = l.get(i).map(|c| c.trim()).filter(|c| !c.is_empty() && normalizar_texto(c) != cab_norm.get(i).map_or("", |t| t.as_str()))
                    && !exemplos.iter().any(|e| e == c)
                {
                    exemplos.push(c.chars().take(60).collect());
                    if exemplos.len() == 3 {
                        break;
                    }
                }
            }
            let campo = mapeamento.colunas.iter().find(|&(_, &j)| j == i).map(|(c, _)| *c);
            ColunaArquivo { indice: i, titulo: cab.get(i).cloned().unwrap_or_default(), campo, exemplos }
        })
        .collect();
    let ordem = ["CNPJ", "regime", "anexo do Simples", "fator R", "atividade do MEI", "data de abertura", "CNAE"];
    let mut pendencias: Vec<ResumoPendencia> = pend.into_iter().map(|(item, clientes)| ResumoPendencia { item, clientes }).collect();
    pendencias.sort_by_key(|p| ordem.iter().position(|o| *o == p.item).unwrap_or(99));
    Ok(Previa {
        arquivo: arq.nome.clone(),
        aba: aba.nome.clone(),
        linha_cabecalho: ic + 1,
        impressao: imp,
        lembrada,
        colunas,
        campos: CAMPOS.iter().map(|d| CampoInfo { campo: d.campo, rotulo: d.rotulo }).collect(),
        mapeamento,
        regimes: regimes.into_values().collect(),
        existentes: pedido.existentes,
        totais,
        pendencias,
        avisos,
        linhas,
    })
}

/// Linha da planilha (1 = a primeira) do k-ésimo dado depois do cabeçalho `ic`.
fn ia_linha(ic: usize, k: usize) -> usize {
    ic + k + 2
}

// ---------- memória da estrutura ----------

async fn buscar_leitura(ex: impl sqlx::SqliteExecutor<'_>, escritorio_id: i64, impressao: &str) -> Result<Option<(Mapeamento, Lembrada)>, sqlx::Error> {
    let r: Option<(String, Option<String>, i64)> = sqlx::query_as("SELECT mapeamento, exemplo, usos FROM carteira_leituras WHERE escritorio_id = ? AND impressao = ?")
        .bind(escritorio_id)
        .bind(impressao)
        .fetch_optional(ex)
        .await?;
    Ok(r.and_then(|(m, exemplo, usos)| serde_json::from_str(&m).ok().map(|m| (m, Lembrada { exemplo, usos }))))
}

fn impressao_do_arquivo(arq: &Arquivo) -> Option<String> {
    achar_cabecalho(arq).map(|(a, l)| impressao(&arq.abas[a].linhas[l]))
}

/// A prévia: nada é gravado.
pub async fn previa(pool: &SqlitePool, escritorio_id: i64, arq: &Arquivo, pedido: &Pedido) -> Result<Previa, ErroCarteira> {
    let lembrada = match impressao_do_arquivo(arq) {
        Some(i) if pedido.mapeamento.is_none() => buscar_leitura(pool, escritorio_id, &i).await?,
        Some(i) => buscar_leitura(pool, escritorio_id, &i).await?.map(|(_, l)| (Mapeamento::default(), l)),
        None => None,
    };
    let base = carregar_base(pool, escritorio_id).await?;
    planejar(arq, pedido, lembrada, &base)
}

// ---------- gravação ----------

/// Quantos a prévia mostrou: se a carteira mudou desde então, é preciso conferir de novo.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct Esperado {
    pub novos: usize,
    pub atualizar: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendenciaCliente {
    pub cliente_id: i64,
    pub nome: String,
    pub documento: Option<String>,
    pub falta: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Importado {
    pub importacao_id: i64,
    pub criados: usize,
    pub atualizados: usize,
    /// Já existiam e ficaram como estavam (pulados ou iguais).
    pub mantidos: usize,
    pub erros: usize,
    pub ignoradas: usize,
    /// Clientes desta importação com cadastro a completar.
    pub pendencias: Vec<PendenciaCliente>,
}

fn bind_valor<'q>(q: sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>, v: &Value) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments> {
    match v {
        Value::String(s) => q.bind(s.clone()),
        Value::Number(n) => q.bind(n.as_i64()),
        Value::Bool(b) => q.bind(i64::from(*b)),
        _ => q.bind(None::<String>),
    }
}

fn so_colunas(v: &Map<String, Value>) -> Vec<(&'static str, &Value)> {
    COLUNAS.iter().filter_map(|c| v.get(*c).map(|x| (*c, x))).collect()
}

/// Grava a importação numa transação só e lembra a estrutura do arquivo.
pub async fn importar(pool: &SqlitePool, escritorio_id: i64, usuario_id: Option<i64>, arq: &Arquivo, pedido: &Pedido, esperado: Esperado) -> Result<Importado, ErroCarteira> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let imp = impressao_do_arquivo(arq);
    let lembrada = match &imp {
        Some(i) if pedido.mapeamento.is_none() => buscar_leitura(&mut *tx, escritorio_id, i).await?,
        _ => None,
    };
    let base = carregar_base(&mut *tx, escritorio_id).await?;
    let plano = planejar(arq, pedido, lembrada, &base)?;
    if plano.totais.novos != esperado.novos || plano.totais.atualizar != esperado.atualizar {
        return Err(ErroCarteira::Mudou(format!(
            "a carteira mudou desde a prévia (agora: {} novos e {} para atualizar); confira de novo",
            plano.totais.novos, plano.totais.atualizar
        )));
    }
    if plano.totais.novos + plano.totais.atualizar == 0 {
        return Err(ErroCarteira::Invalido("nada para importar: nenhum cliente novo e nada para atualizar".into()));
    }
    let id: i64 = sqlx::query_scalar("INSERT INTO carteira_importacoes (escritorio_id, usuario_id, arquivo, criados, atualizados) VALUES (?, ?, ?, ?, ?) RETURNING id")
        .bind(escritorio_id)
        .bind(usuario_id)
        .bind(&arq.nome)
        .bind(plano.totais.novos as i64)
        .bind(plano.totais.atualizar as i64)
        .fetch_one(&mut *tx)
        .await?;
    let mut ids: Vec<(i64, &LinhaPrevia)> = Vec::new();
    for l in plano.linhas.iter().filter(|l| matches!(l.acao, Acao::Novo | Acao::Atualizar)) {
        let cols = so_colunas(&l.valores);
        let cliente = if l.acao == Acao::Novo {
            let nomes = cols.iter().map(|(c, _)| *c).collect::<Vec<_>>().join(", ");
            let marcas = vec!["?"; cols.len()].join(", ");
            let sql = format!("INSERT INTO clientes (escritorio_id, {nomes}) VALUES (?, {marcas}) RETURNING id");
            let mut q = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(escritorio_id);
            for (_, v) in &cols {
                q = bind_valor(q, v);
            }
            let c: i64 = sqlx::Row::get(&q.fetch_one(&mut *tx).await?, 0);
            sqlx::query("INSERT INTO carteira_importacao_clientes (importacao_id, cliente_id, acao) VALUES (?, ?, 'criado')").bind(id).bind(c).execute(&mut *tx).await?;
            c
        } else {
            let c = l.cliente_id.expect("atualizar tem cliente");
            let sets = cols.iter().map(|(c, _)| format!("{c} = ?")).collect::<Vec<_>>().join(", ");
            let mut q = sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE clientes SET {sets} WHERE id = ? AND escritorio_id = ?")));
            for (_, v) in &cols {
                q = bind_valor(q, v);
            }
            q.bind(c).bind(escritorio_id).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO carteira_importacao_clientes (importacao_id, cliente_id, acao, antes, depois) VALUES (?, ?, 'atualizado', ?, ?)")
                .bind(id)
                .bind(c)
                .bind(Value::Object(l.antes.clone()).to_string())
                .bind(Value::Object(l.valores.clone()).to_string())
                .execute(&mut *tx)
                .await?;
            c
        };
        ids.push((cliente, l));
    }
    if let Some(i) = &imp {
        sqlx::query(
            "INSERT INTO carteira_leituras (escritorio_id, impressao, mapeamento, exemplo, usos, usada_em) VALUES (?, ?, ?, ?, 1, datetime('now'))
             ON CONFLICT (escritorio_id, impressao) DO UPDATE SET mapeamento = excluded.mapeamento, exemplo = excluded.exemplo, usos = usos + 1, usada_em = excluded.usada_em",
        )
        .bind(escritorio_id)
        .bind(i)
        .bind(serde_json::to_string(&plano.mapeamento).unwrap_or_else(|_| "{}".into()))
        .bind(&arq.nome)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    let pendencias = ids
        .iter()
        .filter(|(_, l)| !l.falta.is_empty())
        .map(|(c, l)| PendenciaCliente { cliente_id: *c, nome: l.nome.clone(), documento: l.documento.clone(), falta: l.falta.clone() })
        .collect();
    Ok(Importado {
        importacao_id: id,
        criados: plano.totais.novos,
        atualizados: plano.totais.atualizar,
        mantidos: plano.totais.pular + plano.totais.iguais,
        erros: plano.totais.erros,
        ignoradas: plano.totais.ignoradas,
        pendencias,
    })
}

// ---------- desfazer ----------

/// Tabelas em que o trabalho do escritório sobre o cliente aparece: cliente criado pela importação
/// que já tem algo nelas não é apagado ao desfazer (seria perder trabalho em silêncio).
const TRABALHO: [&str; 16] = [
    "fontes",
    "lancamentos",
    "notas_fiscais",
    "fechamentos",
    "guias",
    "usuarios",
    "pedidos_pendencia",
    "anotacoes",
    "ajustes_contabeis",
    "papeis_trabalho",
    "checklist_itens",
    "dominio_contas",
    "oportunidades_decisoes",
    "orcamentos",
    "certificados_cliente",
    "conversas",
];

#[derive(Debug, Clone, Serialize)]
pub struct Mantido {
    pub cliente_id: i64,
    pub nome: String,
    pub motivo: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Desfeito {
    pub importacao_id: i64,
    /// Clientes criados pela importação que saíram.
    pub apagados: usize,
    /// Clientes que já existiam e voltaram ao que eram (no todo ou em parte).
    pub restaurados: usize,
    /// O que ficou, e por quê.
    pub mantidos: Vec<Mantido>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ImportacaoResumida {
    pub id: i64,
    pub arquivo: String,
    pub criados: i64,
    pub atualizados: i64,
    pub criada_em: String,
    pub desfeita_em: Option<String>,
    pub por: Option<String>,
}

/// As últimas importações do escritório (a mais recente primeiro).
pub async fn listar(pool: &SqlitePool, escritorio_id: i64) -> Result<Vec<ImportacaoResumida>, sqlx::Error> {
    sqlx::query_as(
        "SELECT i.id, i.arquivo, i.criados, i.atualizados, i.criada_em, i.desfeita_em, u.nome AS por
         FROM carteira_importacoes i LEFT JOIN usuarios u ON u.id = i.usuario_id
         WHERE i.escritorio_id = ? ORDER BY i.id DESC LIMIT 20",
    )
    .bind(escritorio_id)
    .fetch_all(pool)
    .await
}

/// Desfaz a importação: apaga os clientes que ela criou (menos os que já receberam trabalho) e volta
/// os campos que ela trocou (menos os que alguém mudou depois).
pub async fn desfazer(pool: &SqlitePool, escritorio_id: i64, importacao_id: i64) -> Result<Desfeito, ErroCarteira> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let r: Option<Option<String>> = sqlx::query_scalar("SELECT desfeita_em FROM carteira_importacoes WHERE id = ? AND escritorio_id = ?")
        .bind(importacao_id)
        .bind(escritorio_id)
        .fetch_optional(&mut *tx)
        .await?;
    match r {
        None => return Err(ErroCarteira::NaoEncontrado("importação não encontrada".into())),
        Some(Some(_)) => return Err(ErroCarteira::Invalido("esta importação já foi desfeita".into())),
        Some(None) => {}
    }
    let mut em_uso: HashMap<i64, &str> = HashMap::new();
    for t in TRABALHO {
        let sql = format!(
            "SELECT DISTINCT t.cliente_id FROM {t} t JOIN carteira_importacao_clientes k ON k.cliente_id = t.cliente_id
             WHERE k.importacao_id = ? AND k.acao = 'criado'"
        );
        let ids: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(importacao_id).fetch_all(&mut *tx).await?;
        for i in ids {
            em_uso.entry(i).or_insert(t);
        }
    }
    // cliente, ação, antes, depois, nome
    type Registro = (i64, String, Option<String>, Option<String>, String);
    let registros: Vec<Registro> = sqlx::query_as(
        "SELECT k.cliente_id, k.acao, k.antes, k.depois, c.nome FROM carteira_importacao_clientes k JOIN clientes c ON c.id = k.cliente_id
         WHERE k.importacao_id = ? ORDER BY k.cliente_id",
    )
    .bind(importacao_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut d = Desfeito { importacao_id, apagados: 0, restaurados: 0, mantidos: Vec::new() };
    let objeto = COLUNAS.iter().map(|c| format!("'{c}', {c}")).collect::<Vec<_>>().join(", ");
    for (cliente, acao, antes, depois, nome) in registros {
        if acao == "criado" {
            if let Some(t) = em_uso.get(&cliente) {
                d.mantidos.push(Mantido { cliente_id: cliente, nome, motivo: format!("já tem trabalho depois da importação ({})", motivo_trabalho(t)) });
                continue;
            }
            sqlx::query("DELETE FROM clientes WHERE id = ? AND escritorio_id = ?").bind(cliente).bind(escritorio_id).execute(&mut *tx).await?;
            d.apagados += 1;
            continue;
        }
        let antes: Map<String, Value> = antes.and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default();
        let depois: Map<String, Value> = depois.and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default();
        let atual: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT json_object({objeto}) FROM clientes WHERE id = ?"))).bind(cliente).fetch_one(&mut *tx).await?;
        let atual: Map<String, Value> = serde_json::from_str(&atual).unwrap_or_default();
        let mut voltar = Map::new();
        let mut mexidos = Vec::new();
        for (col, v) in &depois {
            if atual.get(col).unwrap_or(&Value::Null) == v {
                voltar.insert(col.clone(), antes.get(col).cloned().unwrap_or(Value::Null));
            } else {
                mexidos.push(rotulo_coluna(col));
            }
        }
        let cols = so_colunas(&voltar);
        if !cols.is_empty() {
            let sets = cols.iter().map(|(c, _)| format!("{c} = ?")).collect::<Vec<_>>().join(", ");
            let mut q = sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE clientes SET {sets} WHERE id = ? AND escritorio_id = ?")));
            for (c, v) in &cols {
                // fator R e folha não aceitam vazio: o "não informado" deles é 0
                q = if matches!(*c, "fator_r" | "tem_folha") && v.is_null() { q.bind(0_i64) } else { bind_valor(q, v) };
            }
            q.bind(cliente).bind(escritorio_id).execute(&mut *tx).await?;
            d.restaurados += 1;
        }
        if !mexidos.is_empty() {
            d.mantidos.push(Mantido { cliente_id: cliente, nome, motivo: format!("mudado depois da importação, ficou como está: {}", mexidos.join(", ")) });
        }
    }
    sqlx::query("UPDATE carteira_importacoes SET desfeita_em = datetime('now') WHERE id = ?").bind(importacao_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(d)
}

fn motivo_trabalho(t: &str) -> &'static str {
    match t {
        "fontes" | "lancamentos" | "notas_fiscais" => "dados enviados",
        "fechamentos" => "fechamento",
        "guias" => "guia enviada",
        "usuarios" => "acesso do cliente",
        "pedidos_pendencia" => "pedido ao cliente",
        "certificados_cliente" => "certificado digital",
        "conversas" => "conversa no assistente",
        _ => "trabalho da equipe",
    }
}

// ---------- pendências de cadastro da carteira ----------

/// Clientes do escritório com cadastro a completar, na ordem do nome.
pub async fn pendencias(pool: &SqlitePool, escritorio_id: i64) -> Result<Vec<PendenciaCliente>, sqlx::Error> {
    let base = carregar_base(pool, escritorio_id).await?;
    let mut r: Vec<PendenciaCliente> = base
        .clientes
        .iter()
        .filter_map(|c| {
            let falta = faltas(&c.valores, true);
            (!falta.is_empty()).then(|| PendenciaCliente {
                cliente_id: c.id,
                nome: c.valores.get("nome").and_then(Value::as_str).unwrap_or_default().to_string(),
                documento: c.valores.get("cnpj").and_then(Value::as_str).map(formatar_documento),
                falta,
            })
        })
        .collect();
    r.sort_by_key(|p| normalizar_texto(&p.nome));
    Ok(r)
}

#[cfg(test)]
mod testes;
