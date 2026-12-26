//! Plugin `nfe_xml`: XML de notas fiscais, soltos, em lote ou num .zip.
//!
//! Lê NF-e e NFC-e, NFS-e (padrão nacional, ABRASF 1.0 e 2.x, São Paulo e Bauru, IPM e
//! respostas SOAP com o XML escapado) e os eventos de cancelamento e substituição. DPS e RPS sem
//! a nota, CT-e e MDF-e são reconhecidos e ficam de fora, com aviso.
//!
//! As regras são as mesmas da calculadora pública (`site/decisao-de-marco/notas.js`); o teste
//! `scripts/site/acervo-xml` compara as duas leituras nota a nota sobre XML reais.
//!
//! O que é venda e o que é compra para o cliente sai do CFOP de cada item (`motor::fiscal`), e
//! quem é o cliente sai do CNPJ dele (matriz e filiais têm a mesma raiz).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicU64, Ordering};

use motor::fiscal::{Operacao, operacao};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Entrada, ErroFonte, Extracao, Extrator};
use crate::modelo::{Contexto, Contraparte, ItemNota, NotaCancelada, NotaFiscal, Padronizado, RegistroBruto};
use crate::util::{chave_fiscal, decodificar_texto, doc_fiscal, e_cnpj, iso, parse_data, parse_valor, qtd};

/// Limites de um .zip: além disso é engano ou ataque (arquivo que incha ao abrir).
const MAX_ARQUIVOS: usize = 60_000;
const MAX_POR_ARQUIVO: u64 = 20 * 1024 * 1024;
const MAX_TOTAL: u64 = 700 * 1024 * 1024;
/// Níveis de elementos aceitos (uma NF-e dentro de SOAP não passa de 20).
const MAX_NIVEIS: usize = 200;

pub struct ExtratorNotas;

#[async_trait::async_trait]
impl Extrator for ExtratorNotas {
    async fn extrair(&mut self, entrada: &Entrada) -> Result<Extracao, ErroFonte> {
        let arquivos = match entrada {
            Entrada::Arquivo { nome, bytes } => vec![(nome.clone(), bytes.clone())],
            Entrada::Arquivos { arquivos } => arquivos.clone(),
            _ => return Err(ErroFonte::Entrada("as notas fiscais precisam de arquivos XML ou .zip".into())),
        };
        // abrir e ler milhares de XML ocupa o processador: fora do laço do servidor
        tokio::task::spawn_blocking(move || extrair_notas(arquivos))
            .await
            .map_err(|e| ErroFonte::Arquivo(format!("falha ao ler os arquivos: {e}")))?
    }
}

// ---------- o que sai de cada XML ----------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Parte {
    pub doc: String,
    pub nome: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cfop: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ncm: String,
    /// CSOSN (Simples) ou CST do ICMS.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icms: String,
    /// CST do PIS.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pis: String,
    /// Código do serviço (NFS-e).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub servico: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub iss_retido: bool,
    pub centavos: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Nota {
    /// nfe | nfce | nfse
    pub modelo: String,
    /// nacional | abrasf | sp | ipm (NFS-e)
    #[serde(default)]
    pub leiaute: String,
    /// Chave de acesso; NFS-e sem ela: `nfse:<CNPJ do prestador>:<número>`.
    pub id: String,
    pub chave: Option<String>,
    pub numero: String,
    #[serde(default)]
    pub serie: String,
    /// AAAA-MM-DD
    pub data: Option<String>,
    #[serde(default)]
    pub entrada: bool,
    #[serde(default)]
    pub c_stat: String,
    #[serde(default)]
    pub homologacao: bool,
    #[serde(default)]
    pub cancelada: bool,
    #[serde(default)]
    pub substituida: bool,
    pub emit: Parte,
    pub dest: Parte,
    /// Total da nota; `None` = o XML não traz o valor.
    pub total: Option<i64>,
    pub tributos: Option<i64>,
    pub itens: Vec<Item>,
    /// A soma dos itens bate com o bloco de totais (a Sefaz recusa quando não bate).
    pub confere: Option<bool>,
}

/// Leitura de um XML.
#[derive(Debug, Default, PartialEq)]
pub struct Lido {
    pub notas: Vec<Nota>,
    /// (id da nota, "cancelada" | "substituida")
    pub canceladas: Vec<(String, &'static str)>,
    /// Documento reconhecido que não entra na conta.
    pub nao_conta: Option<&'static str>,
    pub desconhecido: bool,
    pub erro: bool,
}

// ---------- árvore do XML ----------
// Os elementos ficam num vetor na ordem do documento, então os descendentes de um elemento são
// o trecho seguinte até `fim`: procurar é varrer, sem recursão nem cópia de nome.

struct No<'a> {
    nome: &'a str,
    atributos: &'a str,
    texto: Cow<'a, str>,
    fim: usize,
}

pub struct Arvore<'a>(Vec<No<'a>>);

/// Monta a árvore; `None` = XML incompleto ou malformado. Prefixos de namespace caem.
fn arvore(xml: &str) -> Option<Arvore<'_>> {
    let mut nos = vec![No { nome: "#doc", atributos: "", texto: Cow::Borrowed(""), fim: 0 }];
    let mut pilha = vec![0usize];
    let mut i = 0;
    while let Some(p) = xml[i..].find('<') {
        let lt = i + p;
        let topo = *pilha.last()?;
        if p > 0 {
            juntar(&mut nos[topo].texto, Cow::Borrowed(&xml[i..lt]));
        }
        let resto = &xml[lt..];
        if resto.starts_with("<?") {
            i = lt + resto.find("?>")? + 2;
        } else if resto.starts_with("<!--") {
            i = lt + resto.find("-->")? + 3;
        } else if let Some(c) = resto.strip_prefix("<![CDATA[") {
            let f = c.find("]]>")?;
            juntar(&mut nos[topo].texto, Cow::Owned(c[..f].replace('&', "&amp;")));
            i = lt + 9 + f + 3;
        } else if resto.starts_with("<!") {
            i = lt + resto.find('>')? + 1;
        } else if resto.starts_with("</") {
            if pilha.len() < 2 {
                return None;
            }
            pilha.pop();
            nos[topo].fim = nos.len();
            i = lt + resto.find('>')? + 1;
        } else {
            // o '>' dentro de um valor entre aspas não fecha o elemento
            let mut aspas = 0u8;
            let j = resto.bytes().skip(1).position(|c| {
                if aspas != 0 {
                    if c == aspas {
                        aspas = 0;
                    }
                    false
                } else if c == b'"' || c == b'\'' {
                    aspas = c;
                    false
                } else {
                    c == b'>'
                }
            })? + 1;
            let vazio = resto.as_bytes()[j - 1] == b'/' && j > 1;
            let corpo = &resto[1..if vazio { j - 1 } else { j }];
            let n = corpo.find(|c: char| c <= ' ').unwrap_or(corpo.len());
            let nome = corpo[..n].split_once(':').map_or(&corpo[..n], |(_, l)| l);
            if nome.is_empty() || pilha.len() > MAX_NIVEIS {
                return None;
            }
            nos.push(No { nome, atributos: &corpo[n..], texto: Cow::Borrowed(""), fim: nos.len() + 1 });
            if !vazio {
                pilha.push(nos.len() - 1);
            }
            i = lt + j + 1;
        }
    }
    if pilha.len() != 1 || nos.len() < 2 {
        return None;
    }
    nos[0].fim = nos.len();
    Some(Arvore(nos))
}

fn juntar<'a>(t: &mut Cow<'a, str>, mais: Cow<'a, str>) {
    if t.is_empty() { *t = mais } else { t.to_mut().push_str(&mais) }
}

fn desentidade(t: &str) -> Cow<'_, str> {
    if !t.contains('&') {
        return Cow::Borrowed(t);
    }
    let mut s = String::with_capacity(t.len());
    let mut resto = t;
    while let Some(p) = resto.find('&') {
        s.push_str(&resto[..p]);
        resto = &resto[p..];
        let c = resto.find(';').filter(|f| *f <= 10).and_then(|f| {
            let e = &resto[1..f];
            let c = match e {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => e.strip_prefix('#').and_then(|n| match n.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok(),
                    None => n.parse().ok(),
                }).and_then(char::from_u32),
            };
            c.map(|c| (c, f))
        });
        match c {
            Some((c, f)) => {
                s.push(c);
                resto = &resto[f + 1..];
            }
            None => {
                s.push('&');
                resto = &resto[1..];
            }
        }
    }
    s.push_str(resto);
    Cow::Owned(s)
}

impl Arvore<'_> {
    /// Todos os descendentes com esse nome, na ordem do documento.
    fn todos<'n>(&'n self, no: usize, nome: &'n str) -> impl Iterator<Item = usize> + 'n {
        (no + 1..self.0[no].fim).filter(move |&i| self.0[i].nome == nome)
    }
    /// O primeiro descendente com o primeiro nome que existir.
    fn um(&self, no: usize, nomes: &[&str]) -> Option<usize> {
        nomes.iter().find_map(|n| self.todos(no, n).next())
    }
    fn filhos(&self, no: usize) -> impl Iterator<Item = usize> + '_ {
        let (mut i, fim) = (no + 1, self.0[no].fim);
        std::iter::from_fn(move || {
            (i < fim).then(|| {
                let atual = i;
                i = self.0[i].fim;
                atual
            })
        })
    }
    /// Filho direto: campo com o mesmo nome em outro nível não confunde.
    fn filho(&self, no: usize, nomes: &[&str]) -> Option<usize> {
        self.filhos(no).find(|&f| nomes.contains(&self.0[f].nome))
    }
    fn texto(&self, no: usize) -> String {
        let n = &self.0[no];
        if n.fim == no + 1 {
            return desentidade(&n.texto).trim().to_string();
        }
        let t: String = self.0[no..n.fim].iter().map(|x| x.texto.as_ref()).collect();
        desentidade(&t).trim().to_string()
    }
    fn txt(&self, no: usize, nomes: &[&str]) -> String {
        self.um(no, nomes).map(|e| self.texto(e)).unwrap_or_default()
    }
    fn txt_filho(&self, no: usize, nomes: &[&str]) -> String {
        self.filho(no, nomes).map(|e| self.texto(e)).unwrap_or_default()
    }
    fn atributo(&self, no: usize, nome: &str) -> String {
        let mut resto = self.0[no].atributos;
        while let Some(p) = resto.find('=') {
            let chave = resto[..p].trim().rsplit(char::is_whitespace).next().unwrap_or("");
            let v = resto[p + 1..].trim_start();
            let Some(asp) = v.chars().next().filter(|c| matches!(c, '"' | '\'')) else { break };
            let Some(f) = v[1..].find(asp) else { break };
            if chave == nome {
                return desentidade(&v[1..1 + f]).into_owned();
            }
            resto = &v[f + 2..];
        }
        String::new()
    }
    /// O primeiro documento preenchido: há leiaute com `<Cpf>123</Cpf><Cnpj></Cnpj>`.
    fn doc(&self, no: usize) -> String {
        DOCS.iter().map(|d| doc_fiscal(&self.txt(no, &[d]))).find(|d| !d.is_empty()).unwrap_or_default()
    }
    fn parte(&self, no: Option<usize>) -> Parte {
        no.map(|n| Parte { doc: self.doc(n), nome: self.txt(n, NOMES) }).unwrap_or_default()
    }
}

const DOCS: &[&str] = &["CNPJ", "Cnpj", "CPF", "Cpf"];
const NOMES: &[&str] = &["xNome", "RazaoSocial", "NomeRazaoSocial"];

fn digitos(t: &str) -> String {
    t.chars().filter(char::is_ascii_digit).collect()
}

/// Decimal do XML ("1234.50") em centavos.
fn centavos(t: &str) -> i64 {
    t.trim().parse::<f64>().ok().filter(|v| v.is_finite()).map_or(0, |v| (v * 100.0).round() as i64)
}

/// Valor de NFS-e: decimal do XML ou, em leiaute municipal, "1.500,00".
fn centavos_nfse(t: &str) -> i64 {
    let t = t.trim();
    let decimal = !t.is_empty() && t.trim_start_matches('-').split('.').count() <= 2 && t.trim_start_matches('-').chars().all(|c| c.is_ascii_digit() || c == '.');
    if decimal { centavos(t) } else { parse_valor(t).map_or(0, |v| (v * 100.0).round() as i64) }
}

/// "000123" e "123" são a mesma nota.
fn numero_nota(t: &str) -> String {
    let d = digitos(t);
    let s = d.trim_start_matches('0');
    if s.is_empty() && !d.is_empty() { "0".into() } else { s.into() }
}

fn data_iso(t: &str) -> Option<String> {
    parse_data(t.trim().get(..10)?).map(iso)
}

// ---------- NF-e e NFC-e ----------

fn ler_nfe(a: &Arvore, inf: usize) -> Nota {
    let ide = a.um(inf, &["ide"]).unwrap_or(inf);
    let chave = chave_fiscal(&a.atributo(inf, "Id"));
    let prot = a.todos(0, "infProt").find(|&p| chave.is_empty() || chave_fiscal(&a.txt(p, &["chNFe"])) == chave);
    let (mut soma, mut itens) = (0i64, Vec::new());
    for det in a.todos(inf, "det") {
        let Some(p) = a.um(det, &["prod"]) else { continue };
        let v = |k: &str| centavos(&a.txt(p, &[k]));
        let valor = v("vProd") - v("vDesc") + v("vFrete") + v("vSeg") + v("vOutro");
        // indTot=0 (serviço da nota conjugada) não compõe o total de produtos, mas é venda pelo CFOP
        if a.txt(p, &["indTot"]) != "0" {
            soma += valor;
        }
        let imposto = |grupo: &str, campos: &[&str]| a.um(det, &[grupo]).map(|g| a.txt(g, campos)).unwrap_or_default();
        itens.push(Item {
            cfop: digitos(&a.txt(p, &["CFOP"])),
            ncm: digitos(&a.txt(p, &["NCM"])),
            icms: imposto("ICMS", &["CSOSN", "CST"]),
            pis: imposto("PIS", &["CST"]),
            servico: a.um(det, &["ISSQN"]).map(|i| a.txt(i, &["cListServ"])).unwrap_or_default(),
            iss_retido: a.um(det, &["ISSQN"]).is_some_and(|i| centavos(&a.txt(i, &["vISSRet"])) > 0),
            centavos: valor,
        });
    }
    let tot = a.um(inf, &["ICMSTot"]);
    let confere = tot.filter(|_| !itens.is_empty()).map(|t| {
        let v = |k: &str| centavos(&a.txt(t, &[k]));
        (soma - (v("vProd") - v("vDesc") + v("vFrete") + v("vSeg") + v("vOutro"))).abs() <= 1
    });
    let campo_total = |k: &str| tot.and_then(|t| a.um(t, &[k])).map(|e| centavos(&a.texto(e)));
    let numero = numero_nota(&a.txt(ide, &["nNF"]));
    let serie = a.txt(ide, &["serie"]);
    let emit = a.parte(a.um(inf, &["emit"]));
    let modelo = if a.txt(ide, &["mod"]) == "65" { "nfce" } else { "nfe" };
    Nota {
        id: if chave.is_empty() { format!("{}-{serie}-{numero}", emit.doc) } else { chave.clone() },
        chave: (!chave.is_empty()).then_some(chave),
        modelo: modelo.into(),
        numero,
        serie,
        data: data_iso(&a.txt(ide, &["dhEmi", "dEmi"])),
        entrada: a.txt(ide, &["tpNF"]) == "0",
        c_stat: prot.map(|p| a.txt(p, &["cStat"])).unwrap_or_default(),
        homologacao: a.txt(ide, &["tpAmb"]) == "2",
        emit,
        dest: a.parte(a.um(inf, &["dest"])),
        total: campo_total("vNF"),
        tributos: campo_total("vTotTrib"),
        itens,
        confere,
        ..Default::default()
    }
}

// ---------- NFS-e ----------

/// Chave nacional (50 posições) quando a prefeitura informa: a mesma nota baixada no portal
/// nacional e no da prefeitura não conta duas vezes.
fn id_nfse(nacional: &str, doc: &str, numero: &str) -> (String, Option<String>) {
    let k = chave_fiscal(nacional);
    if k.len() == 50 {
        (format!("nfse:{k}"), Some(k))
    } else if !doc.is_empty() && !numero.is_empty() {
        (format!("nfse:{doc}:{numero}"), None)
    } else {
        (String::new(), None)
    }
}

fn nota_servico(leiaute: &str, (id, chave): (String, Option<String>), numero: String, valor: Option<i64>, servico: String, iss_retido: bool) -> Nota {
    Nota {
        modelo: "nfse".into(),
        leiaute: leiaute.into(),
        id,
        chave,
        numero,
        total: valor,
        itens: valor.map(|c| Item { servico, iss_retido, centavos: c, ..Default::default() }).into_iter().collect(),
        ..Default::default()
    }
}

/// Padrão nacional ou ABRASF. Pedido sem a nota (DPS, RPS) não é nota: `None`. As notas que esta
/// substitui vão para `canceladas`.
fn ler_nfse(a: &Arvore, el: usize, canceladas: &mut Vec<(String, &'static str)>) -> Option<Nota> {
    let inf = a.um(el, &["infNFSe", "InfNfse"]).filter(|&i| a.filhos(i).next().is_some())?;
    // o prestador fica em lugares diferentes conforme a versão: o primeiro que tiver o dado
    let mut emit = Parte::default();
    for c in ["prest", "PrestadorServico", "Prestador", "IdentificacaoPrestador", "emit"].iter().filter_map(|n| a.um(el, &[n])) {
        if emit.doc.is_empty() {
            emit.doc = a.doc(c);
        }
        if emit.nome.is_empty() {
            emit.nome = a.txt(c, NOMES);
        }
    }
    let k = chave_fiscal(&a.um(el, &["infNFSe"]).map(|i| a.atributo(i, "Id")).unwrap_or_default());
    let numero = numero_nota(&a.txt_filho(inf, &["nNFSe", "Numero"]));
    let substitui = chave_fiscal(&a.txt(el, &["chSubstda"]));
    if !substitui.is_empty() {
        canceladas.push((format!("nfse:{substitui}"), "substituida"));
    }
    let antiga = numero_nota(&a.txt_filho(inf, &["NfseSubstituida"]));
    if !emit.doc.is_empty() && !antiga.is_empty() && antiga != "0" {
        canceladas.push((format!("nfse:{}:{antiga}", emit.doc), "substituida"));
    }
    let id = if k.is_empty() { id_nfse("", &emit.doc, &numero) } else { (format!("nfse:{k}"), Some(k)) };
    // sem o campo do valor do serviço a nota não entra como venda de R$ 0: fica de fora, com aviso
    let valor = a.um(el, &["vServ", "ValorServicos"]).map(|v| centavos_nfse(&a.texto(v)) - centavos_nfse(&a.txt(el, &["vDescIncond", "DescontoIncondicionado"])));
    let servico = digitos(&a.txt(el, &["cTribNac", "ItemListaServico"]));
    // nacional: 1 = não retido, 2 e 3 = retido (tomador, intermediário); ABRASF: 1 = sim, 2 = não
    let retido = match a.txt(el, &["tpRetISSQN"]).as_str() {
        "" => matches!(a.txt(el, &["IssRetido"]).to_lowercase().as_str(), "1" | "s" | "sim" | "true"),
        t => t != "1",
    };
    let data = a.txt_filho(inf, &["DataEmissao"]);
    let mut n = nota_servico(if a.0[inf].nome == "infNFSe" { "nacional" } else { "abrasf" }, id, numero, valor, servico, retido);
    n.data = data_iso(&if data.is_empty() { a.txt(el, &["dhEmi", "DataEmissao", "dCompet", "Competencia"]) } else { data });
    // DescricaoCancelamento preenchida: o jeito do provedor Centi marcar a cancelada
    n.cancelada = a.um(el, &["NfseCancelamento", "CancelamentoNfse"]).is_some() || !a.txt_filho(inf, &["DescricaoCancelamento"]).is_empty();
    n.substituida = a.um(el, &["NfseSubstituicao"]).is_some();
    n.homologacao = a.txt(el, &["tpAmb"]) == "2";
    n.dest = a.parte(a.um(el, &["toma", "TomadorServico", "Tomador", "IdentificacaoTomador"]));
    n.emit = emit;
    Some(n)
}

/// São Paulo (e leiautes parecidos, como Bauru): NFe com ChaveNFe.
fn ler_nfse_sp(a: &Arvore, nf: usize) -> Nota {
    let parte = |doc: &str, nome: &str| Parte { doc: a.um(nf, &[doc]).map(|d| a.doc(d)).unwrap_or_default(), nome: a.txt(nf, &[nome]) };
    let emit = parte("CPFCNPJPrestador", "RazaoSocialPrestador");
    let numero = numero_nota(&a.txt(nf, &["NumeroNFe"]));
    let valor = a.um(nf, &["ValorServicos"]).map(|v| centavos_nfse(&a.texto(v)));
    let mut n = nota_servico(
        "sp",
        id_nfse(&a.txt(nf, &["ChaveNotaNacional"]), &emit.doc, &numero),
        numero,
        valor,
        digitos(&a.txt(nf, &["CodigoServico"])),
        matches!(a.txt(nf, &["ISSRetido"]).to_lowercase().as_str(), "true" | "1" | "s"),
    );
    n.data = data_iso(&a.txt(nf, &["DataEmissaoNFe", "DataEmissao"]));
    n.cancelada = a.txt(nf, &["StatusNFe"]).to_lowercase().starts_with('c');
    n.dest = parte("CPFCNPJTomador", "RazaoSocialTomador");
    n.emit = emit;
    n
}

/// Leiaute IPM (várias cidades do Sul): nfse > nf, prestador, tomador.
fn ler_nfse_ipm(a: &Arvore, r: usize, nf: usize) -> Nota {
    let parte = |n: &str| {
        a.filho(r, &[n]).map(|p| Parte { doc: doc_fiscal(&a.txt_filho(p, &["cpfcnpj"])), nome: a.txt_filho(p, &["nome_razao_social"]) }).unwrap_or_default()
    };
    let emit = parte("prestador");
    let numero = numero_nota(&a.txt_filho(nf, &["numero_nfse"]));
    let valor = a.filho(nf, &["valor_total"]).map(|v| centavos_nfse(&a.texto(v)) - centavos_nfse(&a.txt_filho(nf, &["valor_desconto"])));
    let mut n = nota_servico("ipm", id_nfse(&a.txt_filho(nf, &["chave_acesso_nfse_nacional"]), &emit.doc, &numero), numero, valor, digitos(&a.txt(r, &["codigo_item_lista_servico"])), false);
    let situacao = a.txt_filho(nf, &["situacao_descricao_nfse"]).to_lowercase();
    let codigo = a.txt_filho(nf, &["situacao_codigo_nfse"]);
    n.data = data_iso(&a.txt_filho(nf, &["data_nfse"]));
    n.cancelada = situacao.contains("cancel") || situacao.contains("substitu") || (situacao.is_empty() && !matches!(codigo.as_str(), "" | "1"));
    n.dest = parte("tomador");
    n.emit = emit;
    n
}

/// Um XML: notas, notas canceladas, um documento que não entra na conta ou nada reconhecido.
pub fn ler_xml(xml: &str) -> Lido {
    ler(xml, false)
}

fn ler(xml: &str, dentro: bool) -> Lido {
    let Some(a) = arvore(xml) else { return Lido { erro: true, ..Default::default() } };
    let mut l = Lido::default();
    // só a NF-e com ide: o CT-e também tem infNFe, com a chave das notas que transporta
    l.notas.extend(a.todos(0, "infNFe").filter(|&i| a.filho(i, &["ide"]).is_some()).map(|i| ler_nfe(&a, i)));
    if l.notas.is_empty() {
        // cancelamento (110111) e cancelamento por substituição da NFC-e (110112)
        for ev in a.todos(0, "infEvento") {
            match a.txt(ev, &["tpEvento"]).as_str() {
                "110111" => l.canceladas.push((chave_fiscal(&a.txt(ev, &["chNFe"])), "cancelada")),
                "110112" => l.canceladas.push((chave_fiscal(&a.txt(ev, &["chNFe"])), "substituida")),
                _ => {}
            }
        }
        l.canceladas.extend(a.todos(0, "infCanc").map(|c| (chave_fiscal(&a.txt(c, &["chNFe"])), "cancelada")));
        // NFS-e nacional: cancelamento (101101) e cancelamento por substituição (105102)
        let ch = chave_fiscal(&a.txt(0, &["chNFSe"]));
        if !ch.is_empty() {
            if a.um(0, &["e101101"]).is_some() {
                l.canceladas.push((format!("nfse:{ch}"), "cancelada"));
            } else if a.um(0, &["e105102"]).is_some() {
                l.canceladas.push((format!("nfse:{ch}"), "substituida"));
            }
        }
        l.canceladas.retain(|(k, _)| !k.is_empty());
        if l.canceladas.is_empty() {
            // outro evento (carta de correção, ciência): reconhecido, sem efeito na conta
            if a.um(0, &["infEvento", "infPedReg"]).is_some() {
                return l;
            }
            let mut blocos: Vec<usize> = a.todos(0, "CompNfse").chain(a.todos(0, "ComplNfse")).collect();
            if blocos.is_empty() {
                blocos = a.todos(0, "Nfse").chain(a.todos(0, "NFSe")).filter(|&e| a.um(e, &["InfNfse", "infNFSe"]).is_some()).collect();
            }
            if blocos.is_empty() {
                blocos.push(0);
            }
            for b in blocos {
                l.notas.extend(ler_nfse(&a, b, &mut l.canceladas));
            }
            if l.notas.is_empty() {
                l.notas.extend(a.todos(0, "NFe").filter(|&n| a.filho(n, &["ChaveNFe"]).is_some()).map(|n| ler_nfse_sp(&a, n)));
            }
            if l.notas.is_empty() {
                l.notas.extend(a.todos(0, "nfse").filter_map(|r| a.filho(r, &["nf"]).filter(|&nf| a.filho(nf, &["numero_nfse"]).is_some()).map(|nf| ler_nfse_ipm(&a, r, nf))));
            }
        }
    }
    if !l.notas.is_empty() || !l.canceladas.is_empty() {
        return l;
    }
    if !dentro {
        // resposta SOAP de prefeitura com o XML da nota escapado dentro de um campo
        for i in 1..a.0.len() {
            if a.0[i].fim != i + 1 {
                continue;
            }
            let t = a.texto(i);
            if t.starts_with('<') && t.len() > 40 {
                let r = ler(&t, true);
                if r.nao_conta.is_some() {
                    return r;
                }
                l.notas.extend(r.notas);
                l.canceladas.extend(r.canceladas);
            }
        }
        if !l.notas.is_empty() || !l.canceladas.is_empty() {
            return l;
        }
    }
    l.nao_conta = if a.um(0, &["infCte"]).is_some() {
        Some("CT-e")
    } else if a.um(0, &["infMDFe"]).is_some() {
        Some("MDF-e")
    } else if a.um(0, &["infDPS", "InfDeclaracaoPrestacaoServico", "InfRps", "RPS", "Rps"]).is_some() {
        Some("pedido de NFS-e sem a nota emitida (DPS ou RPS)")
    } else if a.um(0, &["Nota"]).is_some() && a.um(0, &["NumeroNota"]).is_some() {
        Some("NFS-e no leiaute antigo da DSF, sem o CNPJ do prestador")
    } else {
        None
    };
    l.desconhecido = l.nao_conta.is_none();
    l
}

// ---------- arquivos ----------

fn extensao(nome: &str) -> String {
    nome.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

/// Um XML a ler: solto, ou a posição dele dentro de um .zip.
struct Trabalho {
    nome: String,
    pacote: usize,
    entrada: Option<usize>,
}

fn abrir_zip<'b>(nome: &str, bytes: &'b [u8]) -> Result<zip::ZipArchive<Cursor<&'b [u8]>>, ErroFonte> {
    zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| ErroFonte::Arquivo(format!("{nome}: .zip inválido ({e})")))
}

/// Tira um arquivo do .zip. O tamanho declarado pode mentir: o limite vale para o que sai de fato.
fn tirar(z: &mut zip::ZipArchive<Cursor<&[u8]>>, i: usize, limite: u64, total: &AtomicU64) -> Result<Vec<u8>, String> {
    let entrada = z.by_index(i).map_err(|e| format!("não consegui abrir um arquivo do .zip ({e}); se tem senha, envie sem senha"))?;
    let mut b = Vec::with_capacity(entrada.size().min(1 << 20) as usize);
    entrada.take(limite + 1).read_to_end(&mut b).map_err(|e| format!("arquivo corrompido no .zip ({e})"))?;
    if b.len() as u64 > limite || total.fetch_add(b.len() as u64, Ordering::Relaxed) + b.len() as u64 > MAX_TOTAL {
        return Err("o conteúdo do .zip é grande demais; divida em partes".into());
    }
    Ok(b)
}

/// Lista os XML dos arquivos e dos .zip (com um nível de .zip dentro de .zip).
fn listar(pacotes: &mut Vec<(String, Vec<u8>)>, ignorados: &mut BTreeMap<String, usize>, total: &AtomicU64) -> Result<Vec<Trabalho>, ErroFonte> {
    let externos = pacotes.len();
    let mut lista = Vec::new();
    let mut p = 0;
    while p < pacotes.len() {
        let nome = pacotes[p].0.clone();
        let mut internos = Vec::new();
        match extensao(&nome).as_str() {
            "xml" => lista.push(Trabalho { nome, pacote: p, entrada: None }),
            "zip" => {
                let mut z = abrir_zip(&nome, &pacotes[p].1)?;
                for i in 0..z.len() {
                    let caminho = match z.by_index_raw(i) {
                        Ok(e) if !e.is_dir() => String::from_utf8_lossy(e.name_raw()).into_owned(),
                        Ok(_) => continue,
                        Err(e) => return Err(ErroFonte::Arquivo(format!("{nome}: arquivo corrompido no .zip ({e})"))),
                    };
                    // cópias de sistema do macOS
                    if caminho.starts_with("__MACOSX") {
                        continue;
                    }
                    let interno = caminho.rsplit(['/', '\\']).next().unwrap_or_default().to_string();
                    match extensao(&interno).as_str() {
                        "xml" => lista.push(Trabalho { nome: interno, pacote: p, entrada: Some(i) }),
                        "zip" if p < externos => internos.push((interno, tirar(&mut z, i, MAX_TOTAL, total).map_err(|e| ErroFonte::Arquivo(format!("{nome}: {e}")))?)),
                        e => *ignorados.entry(e.to_string()).or_default() += 1,
                    }
                }
            }
            e => *ignorados.entry(e.to_string()).or_default() += 1,
        }
        pacotes.extend(internos);
        if lista.len() > MAX_ARQUIVOS {
            return Err(ErroFonte::Arquivo(format!("mais de {MAX_ARQUIVOS} arquivos num envio só; divida em partes")));
        }
        p += 1;
    }
    Ok(lista)
}

/// Lê uma parte da lista. Cada XML sai do .zip, é lido e descartado: a memória não cresce com o lote.
fn ler_parte(pacotes: &[(String, Vec<u8>)], lista: &[Trabalho], total: &AtomicU64) -> Result<Vec<Lido>, ErroFonte> {
    let mut aberto: Option<(usize, zip::ZipArchive<Cursor<&[u8]>>)> = None;
    lista
        .iter()
        .map(|t| {
            let (nome, bytes) = &pacotes[t.pacote];
            let Some(i) = t.entrada else { return Ok(ler_xml(&decodificar_texto(bytes))) };
            if aberto.as_ref().is_none_or(|(p, _)| *p != t.pacote) {
                aberto = Some((t.pacote, abrir_zip(nome, bytes)?));
            }
            let z = &mut aberto.as_mut().expect("aberto acima").1;
            let b = tirar(z, i, MAX_POR_ARQUIVO, total).map_err(|e| ErroFonte::Arquivo(format!("{nome}: {e}")))?;
            Ok(ler_xml(&decodificar_texto(&b)))
        })
        .collect()
}

/// Lê tudo na ordem dos arquivos, em paralelo quando são muitos.
fn ler_todos(pacotes: &[(String, Vec<u8>)], lista: &[Trabalho], total: &AtomicU64) -> Result<Vec<Lido>, ErroFonte> {
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
    if lista.len() < 200 || n < 2 {
        return ler_parte(pacotes, lista, total);
    }
    std::thread::scope(|s| {
        let partes: Vec<_> = lista.chunks(lista.len().div_ceil(n)).map(|c| s.spawn(move || ler_parte(pacotes, c, total))).collect();
        let mut tudo = Vec::with_capacity(lista.len());
        for p in partes {
            tudo.extend(p.join().map_err(|_| ErroFonte::Arquivo("falha ao ler os arquivos".into()))??);
        }
        Ok(tudo)
    })
}

fn amostra(nomes: &[&str]) -> String {
    let mut t = nomes.iter().take(3).copied().collect::<Vec<_>>().join(", ");
    if nomes.len() > 3 {
        t.push_str(&format!(" e mais {}", nomes.len() - 3));
    }
    t
}

pub fn extrair_notas(mut pacotes: Vec<(String, Vec<u8>)>) -> Result<Extracao, ErroFonte> {
    let (mut ignorados, total) = (BTreeMap::new(), AtomicU64::new(0));
    let arquivos = listar(&mut pacotes, &mut ignorados, &total)?;
    if arquivos.is_empty() {
        return Err(ErroFonte::Arquivo("nenhum arquivo XML no envio".into()));
    }
    let lidos = ler_todos(&pacotes, &arquivos, &total)?;
    drop(pacotes);
    let mut ext = Extracao::default();
    let (mut com_erro, mut desconhecidos, mut sem_id, mut nao_soma) = (vec![], vec![], vec![], vec![]);
    let mut nao_contam: BTreeMap<&str, usize> = BTreeMap::new();
    for (Trabalho { nome, .. }, l) in arquivos.iter().zip(lidos) {
        if l.erro {
            com_erro.push(nome.as_str());
        }
        if l.desconhecido {
            desconhecidos.push(nome.as_str());
        }
        if let Some(t) = l.nao_conta {
            *nao_contam.entry(t).or_default() += 1;
        }
        for (nota, motivo) in l.canceladas {
            ext.registros.push(RegistroBruto { entidade: "cancelamento_nota".into(), id_externo: format!("cancelamento:{nota}"), payload: json!({"nota": nota, "motivo": motivo}) });
        }
        for n in l.notas {
            if n.id.is_empty() {
                sem_id.push(nome.as_str());
                continue;
            }
            if n.confere == Some(false) {
                nao_soma.push(nome.as_str());
            }
            ext.registros.push(RegistroBruto {
                entidade: if n.modelo == "nfse" { "nfse" } else { "nfe" }.into(),
                id_externo: n.id.clone(),
                payload: json!({"arquivo": nome, "nota": n}),
            });
        }
    }
    let aviso = |n: usize, um: &str, varios: &str, nomes: &[&str]| (n > 0).then(|| format!("{}: {}", qtd(n as i64, um, varios), amostra(nomes)));
    ext.avisos.extend(aviso(com_erro.len(), "arquivo não abriu (XML incompleto)", "arquivos não abriram (XML incompleto)", &com_erro));
    ext.avisos.extend(aviso(desconhecidos.len(), "arquivo não é uma nota que eu reconheça", "arquivos não são notas que eu reconheça", &desconhecidos));
    ext.avisos.extend(aviso(sem_id.len(), "nota sem chave nem número com CNPJ do emitente ficou de fora", "notas sem chave nem número com CNPJ do emitente ficaram de fora", &sem_id));
    ext.avisos.extend(aviso(nao_soma.len(), "nota com itens que não somam o total: confira", "notas com itens que não somam o total: confira", &nao_soma));
    ext.avisos.extend(nao_contam.iter().map(|(t, n)| format!("{} de fora: {t}", qtd(*n as i64, "arquivo", "arquivos"))));
    ext.avisos.extend(ignorados.iter().map(|(e, n)| format!("{} .{e} no envio de notas: não foi lido (envie na área de arquivos)", qtd(*n as i64, "arquivo", "arquivos"))));
    if ext.registros.is_empty() && nao_contam.is_empty() && desconhecidos.len() + com_erro.len() + sem_id.len() == arquivos.len() {
        return Err(ErroFonte::Arquivo(format!("nenhuma nota fiscal encontrada: {}", ext.avisos.join("; "))));
    }
    Ok(ext)
}

// ---------- para o modelo padronizado ----------

/// Mesma empresa: matriz e filiais têm a mesma raiz de CNPJ (8 posições); CPF compara inteiro.
fn mesma_empresa(a: &str, b: &str) -> bool {
    !a.is_empty() && if e_cnpj(a) && e_cnpj(b) { a[..8] == b[..8] } else { a == b }
}

/// Registro gravado antes da leitura por itens: só os totais da NF-e.
fn nota_antiga(c: &serde_json::Value) -> Option<Nota> {
    let s = |k: &str| c.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let parte = |p: &str| Parte { doc: doc_fiscal(&s(&format!("{p}_documento"))), nome: s(&format!("{p}_nome")) };
    let chave = chave_fiscal(&s("chave"));
    Some(Nota {
        modelo: if s("modelo") == "65" { "nfce" } else { "nfe" }.into(),
        id: chave.clone(),
        chave: Some(chave),
        numero: s("numero"),
        serie: s("serie"),
        data: data_iso(&s("data_emissao")),
        entrada: s("tp_nf") == "0",
        c_stat: s("c_stat"),
        emit: parte("emit"),
        dest: parte("dest"),
        total: Some(centavos(&s("valor_total"))),
        tributos: Some(centavos(&s("valor_tributos"))).filter(|v| *v != 0),
        ..Default::default()
    })
}

pub fn normalizar(r: &RegistroBruto, ctx: &Contexto) -> Result<Vec<Padronizado>, String> {
    if r.entidade == "cancelamento_nota" {
        let s = |k: &str| r.payload.get(k).and_then(|v| v.as_str()).map(str::to_string);
        return Ok(vec![Padronizado::NotaCancelada(NotaCancelada {
            nota: s("nota").ok_or("cancelamento sem a chave da nota")?,
            motivo: s("motivo").unwrap_or_else(|| "cancelada".into()),
        })]);
    }
    let n: Nota = match r.payload.get("nota") {
        Some(n) => serde_json::from_value(n.clone()).map_err(|e| format!("nota {}: {e}", r.id_externo))?,
        None => r.payload.get("campos").and_then(nota_antiga).ok_or("nota sem campos")?,
    };
    let data = n.data.clone().ok_or_else(|| format!("nota {} sem data de emissão", n.numero))?;
    let cliente = ctx.cliente_cnpj.as_deref().map(doc_fiscal).filter(|c| !c.is_empty());
    let (e_emit, e_dest) = match &cliente {
        Some(c) if n.emit.doc == *c => (true, mesma_empresa(&n.dest.doc, c)),
        // nota de outra filial para esta: o cliente cadastrado é quem recebe
        Some(c) if n.dest.doc == *c => (false, true),
        Some(c) => (mesma_empresa(&n.emit.doc, c), mesma_empresa(&n.dest.doc, c)),
        // sem CNPJ no cadastro: a nota de saída é da empresa, a de entrada é de quem a enviou
        None => (!n.entrada, n.entrada),
    };
    let da_empresa = e_emit || e_dest;

    // cada item: quem vende e quem compra, conforme o CFOP visto pelo emitente
    let (mut venda, mut compra, mut itens) = (0i64, 0i64, Vec::new());
    for i in &n.itens {
        let (vende_emit, sinal) = if n.modelo == "nfse" {
            (true, 1)
        } else {
            match operacao(&i.cfop) {
                (Operacao::Venda, true) => (true, 1),
                (Operacao::Devolucao, true) => (false, -1),
                (Operacao::Compra, false) => (false, 1),
                (Operacao::Devolucao, false) => (true, -1),
                _ => continue,
            }
        };
        let v = sinal * i.centavos;
        if if vende_emit { e_emit } else { e_dest && !e_emit } {
            venda += v;
            itens.push(ItemNota { cfop: vazio(&i.cfop), ncm: vazio(&i.ncm), icms: vazio(&i.icms), pis: vazio(&i.pis), servico: vazio(&i.servico), iss_retido: i.iss_retido, centavos: v });
        }
        if if vende_emit { e_dest && !e_emit } else { e_emit } {
            compra += v;
        }
    }
    let situacao = if n.substituida {
        "substituida"
    } else if n.cancelada || matches!(n.c_stat.as_str(), "101" | "135" | "151" | "155") {
        "cancelada"
    } else if n.homologacao {
        "homologacao"
    } else if !matches!(n.c_stat.as_str(), "" | "100" | "150") {
        "nao_autorizada"
    } else if n.total.is_none() && n.itens.is_empty() {
        "sem_valor"
    } else if !da_empresa {
        "de_terceiros"
    } else {
        "autorizada"
    };
    let outro = if e_emit { &n.dest } else { &n.emit };
    let mut saida = Vec::new();
    let contraparte = (!outro.doc.is_empty() || !outro.nome.is_empty()).then(|| {
        let id = format!("doc:{}", if outro.doc.is_empty() { &outro.nome } else { &outro.doc });
        saida.push(Padronizado::Contraparte(Contraparte {
            id_externo: id.clone(),
            nome: if outro.nome.is_empty() { outro.doc.clone() } else { outro.nome.clone() },
            documento: vazio(&outro.doc),
        }));
        id
    });
    let soma_itens: i64 = n.itens.iter().map(|i| i.centavos).sum();
    // nota sem item ou sem CFOP (exemplo, resumo): não dá para saber a operação; vale o total pelo tipo
    let por_item = n.modelo == "nfse" && !n.itens.is_empty() || n.itens.iter().any(|i| !i.cfop.is_empty());
    saida.push(Padronizado::NotaFiscal(NotaFiscal {
        id_externo: r.id_externo.clone(),
        chave: n.chave.clone(),
        numero: vazio(&n.numero),
        serie: vazio(&n.serie),
        modelo: Some(n.modelo.clone()),
        tipo: if e_emit { "saida" } else { "entrada" }.into(),
        data_emissao: data,
        valor_total: n.total.unwrap_or(soma_itens) as f64 / 100.0,
        valor_impostos: n.tributos.map(|t| t as f64 / 100.0),
        situacao: Some(situacao.into()),
        contraparte,
        venda_centavos: por_item.then_some(venda),
        compra_centavos: por_item.then_some(compra),
        itens: agrupar(itens),
    }));
    Ok(saida)
}

fn vazio(t: &str) -> Option<String> {
    (!t.is_empty()).then(|| t.to_string())
}

/// Itens com a mesma classificação fiscal viram uma linha.
fn agrupar(itens: Vec<ItemNota>) -> Vec<ItemNota> {
    let mut v: Vec<ItemNota> = Vec::with_capacity(itens.len().min(8));
    for i in itens {
        match v.iter_mut().find(|x| (&x.cfop, &x.ncm, &x.icms, &x.pis, &x.servico, x.iss_retido) == (&i.cfop, &i.ncm, &i.icms, &i.pis, &i.servico, i.iss_retido)) {
            Some(x) => x.centavos += i.centavos,
            None => v.push(i),
        }
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::Write;

    // empresas fictícias; as raízes de A são da matriz e da filial
    const A: &str = "90000001000138";
    const A2: &str = "90000001000219";
    const B: &str = "90000002000182";
    const C: &str = "90000003000127";

    fn det(cfop: &str, v: &str, extra: &str) -> String {
        format!(
            "<det nItem=\"1\"><prod><cProd>1</cProd><NCM>22021000</NCM><CFOP>{cfop}</CFOP><vProd>{v}</vProd>{extra}</prod>\
             <imposto><ICMS><ICMSSN500><orig>0</orig><CSOSN>500</CSOSN></ICMSSN500></ICMS><IPI><IPINT><CST>53</CST></IPINT></IPI><PIS><PISNT><CST>04</CST></PISNT></PIS></imposto></det>"
        )
    }
    fn chave(emit: &str, n: u32) -> String {
        format!("352611{emit}55001{n:09}1000000010")
    }
    fn nfe(emit: &str, dest: &str, n: u32, itens: &str, total: &str) -> String {
        let ch = chave(emit, n);
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><nfeProc xmlns=\"http://www.portalfiscal.inf.br/nfe\"><NFe><infNFe Id=\"NFe{ch}\" versao=\"4.00\">\
             <ide><mod>55</mod><serie>1</serie><nNF>{n}</nNF><dhEmi>2026-11-03T10:00:00-03:00</dhEmi><tpNF>1</tpNF><tpAmb>1</tpAmb></ide>\
             <emit><CNPJ>{emit}</CNPJ><xNome>Emitente &amp; Filhos</xNome></emit><dest><CNPJ>{dest}</CNPJ><xNome>Comprador</xNome></dest>{itens}\
             <total><ICMSTot><vProd>{total}</vProd><vDesc>0</vDesc><vNF>{total}</vNF></ICMSTot></total></infNFe></NFe>\
             <protNFe><infProt><chNFe>{ch}</chNFe><cStat>100</cStat></infProt></protNFe></nfeProc>"
        )
    }
    fn cancelamento(ch: &str) -> String {
        format!("<procEventoNFe><evento><infEvento Id=\"ID1\"><chNFe>{ch}</chNFe><tpEvento>110111</tpEvento></infEvento></evento></procEventoNFe>")
    }
    fn nfse_nacional(ch: &str, prest: &str, toma: &str, valor: &str) -> String {
        format!(
            "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\"><infNFSe Id=\"NFS{ch}\"><nNFSe>15</nNFSe><cStat>100</cStat><emit><CNPJ>{prest}</CNPJ><xNome>PRESTADOR</xNome></emit>\
             <DPS><infDPS><tpAmb>1</tpAmb><dhEmi>2026-11-05T08:00:00-03:00</dhEmi><prest><CNPJ>{prest}</CNPJ></prest><toma><CNPJ>{toma}</CNPJ><xNome>TOMADOR</xNome></toma>\
             <serv><cServ><cTribNac>140101</cTribNac></cServ></serv><valores><vServPrest><vServ>{valor}</vServ></vServPrest><trib><tribMun><tpRetISSQN>2</tpRetISSQN></tribMun></trib></valores></infDPS></DPS></infNFSe></NFSe>"
        )
    }

    /// Notas padronizadas de um XML para o cliente `cnpj`.
    fn notas(xml: &str, cnpj: Option<&str>) -> Vec<NotaFiscal> {
        let e = extrair_notas(vec![("n.xml".into(), xml.as_bytes().to_vec())]).unwrap();
        let ctx = Contexto { cliente_cnpj: cnpj.map(str::to_string) };
        e.registros
            .iter()
            .flat_map(|r| normalizar(r, &ctx).unwrap())
            .filter_map(|p| match p {
                Padronizado::NotaFiscal(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn venda_e_compra_saem_do_cfop() {
        // venda, desconto e frete no item; remessa (5910) não conta
        let itens = det("5405", "100.00", "<vFrete>5.00</vFrete><vDesc>10.00</vDesc>") + &det("5102", "50.00", "") + &det("5910", "30.00", "");
        let xml = nfe(A, B, 1, &itens, "180.00");
        let v = &notas(&xml, Some(A))[0];
        assert_eq!((v.tipo.as_str(), v.venda_centavos, v.compra_centavos, v.situacao.as_deref()), ("saida", Some(14_500), Some(0), Some("autorizada")));
        assert_eq!(v.itens.len(), 2);
        let i = &v.itens[0];
        assert_eq!((i.cfop.as_deref(), i.ncm.as_deref(), i.icms.as_deref(), i.pis.as_deref(), i.centavos), (Some("5405"), Some("22021000"), Some("500"), Some("04"), 9_500));
        // do lado de quem comprou, a mesma nota é compra
        let c = &notas(&xml, Some(B))[0];
        assert_eq!((c.tipo.as_str(), c.venda_centavos, c.compra_centavos, c.itens.len()), ("entrada", Some(0), Some(14_500), 0));
        // e de quem não está nela não é nada
        let o = &notas(&xml, Some(C))[0];
        assert_eq!((o.situacao.as_deref(), o.venda_centavos, o.compra_centavos), (Some("de_terceiros"), Some(0), Some(0)));
        // filial emitindo: a venda é da empresa
        assert_eq!(notas(&nfe(A2, B, 2, &itens, "180.00"), Some(A))[0].venda_centavos, Some(14_500));
        // transferência da matriz para a filial não é venda nem compra
        let t = &notas(&nfe(A, A2, 3, &det("5152", "80.00", ""), "80.00"), Some(A))[0];
        assert_eq!((t.venda_centavos, t.compra_centavos), (Some(0), Some(0)));
    }

    #[test]
    fn nota_sem_cfop_vale_o_total() {
        let n = &notas(&nfe(A, B, 1, &det("", "50.00", ""), "50.00"), Some(A))[0];
        assert_eq!((n.valor_total, n.venda_centavos, n.itens.len()), (50.0, None, 0));
    }

    #[test]
    fn devolucao_abate() {
        // quem comprou de A devolve (5202 emitida pelo comprador): abate a venda de A
        let dev = nfe(B, A, 9, &det("5202", "40.00", ""), "40.00");
        assert_eq!(notas(&dev, Some(A))[0].venda_centavos, Some(-4_000));
        assert_eq!(notas(&dev, Some(B))[0].compra_centavos, Some(-4_000));
        // a própria A emite a entrada da devolução (1202)
        let ent = nfe(A, B, 10, &det("1202", "40.00", ""), "40.00").replace("<tpNF>1", "<tpNF>0");
        assert_eq!(notas(&ent, Some(A))[0].venda_centavos, Some(-4_000));
    }

    #[test]
    fn situacoes_que_nao_contam() {
        let base = nfe(A, B, 1, &det("5102", "50.00", ""), "50.00");
        let sit = |x: String| notas(&x, Some(A))[0].situacao.clone().unwrap();
        assert_eq!(sit(base.replace("<tpAmb>1", "<tpAmb>2")), "homologacao");
        assert_eq!(sit(base.replace("<cStat>100", "<cStat>302")), "nao_autorizada");
        assert_eq!(sit(base.replace("<cStat>100", "<cStat>101")), "cancelada");
        assert_eq!(sit(base.replace("<cStat>100", "<cStat>150")), "autorizada");
        assert_eq!(sit(base), "autorizada");
    }

    #[test]
    fn nfse_nacional_abrasf_e_soap() {
        let ch = "1".repeat(50);
        let n = &notas(&nfse_nacional(&ch, A, B, "1500.00"), Some(A))[0];
        assert_eq!((n.id_externo.as_str(), n.modelo.as_deref(), n.numero.as_deref(), n.venda_centavos), (format!("nfse:{ch}").as_str(), Some("nfse"), Some("15"), Some(150_000)));
        assert_eq!((n.itens[0].servico.as_deref(), n.itens[0].iss_retido, n.data_emissao.as_str()), (Some("140101"), true, "2026-11-05"));
        // o tomador vê a compra
        assert_eq!(notas(&nfse_nacional(&ch, A, B, "1500.00"), Some(B))[0].compra_centavos, Some(150_000));

        let abrasf = format!(
            "<CompNfse><Nfse><InfNfse><Numero>000042</Numero><DataEmissao>2026-11-07T00:00:00</DataEmissao>\
             <DeclaracaoPrestacaoServico><InfDeclaracaoPrestacaoServico><Servico><Valores><ValorServicos>1.500,00</ValorServicos><DescontoIncondicionado>100.00</DescontoIncondicionado></Valores>\
             <IssRetido>2</IssRetido><ItemListaServico>17.01</ItemListaServico></Servico><Prestador><CpfCnpj><Cnpj>{A}</Cnpj></CpfCnpj></Prestador>\
             <Tomador><RazaoSocial>TOMADOR</RazaoSocial></Tomador></InfDeclaracaoPrestacaoServico></DeclaracaoPrestacaoServico></InfNfse></Nfse></CompNfse>"
        );
        let n = &notas(&abrasf, Some(A))[0];
        assert_eq!((n.id_externo.clone(), n.venda_centavos, n.itens[0].iss_retido, n.itens[0].servico.as_deref()), (format!("nfse:{A}:42"), Some(140_000), false, Some("1701")));
        // a mesma nota escapada dentro de uma resposta SOAP
        let soap = format!("<Envelope><Body><Resp><return>{}</return></Resp></Body></Envelope>", abrasf.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
        assert_eq!(notas(&soap, Some(A))[0].venda_centavos, Some(140_000));
        assert_eq!(notas(&format!("<R><x><![CDATA[{abrasf}]]></x></R>"), Some(A))[0].numero.as_deref(), Some("42"));
        // pedido sem a nota não é nota
        let l = ler_xml("<DPS><infDPS><prest><CNPJ>1</CNPJ></prest></infDPS></DPS>");
        assert!(l.notas.is_empty() && l.nao_conta.is_some() && !l.desconhecido);
    }

    #[test]
    fn eventos_e_xml_ruim() {
        assert_eq!(ler_xml(&cancelamento(&chave(A, 1))).canceladas, vec![(chave(A, 1), "cancelada")]);
        let ch = "2".repeat(50);
        let ev = format!("<evento><infEvento><pedRegEvento><infPedReg><chNFSe>{ch}</chNFSe><e105102><xDesc/></e105102></infPedReg></pedRegEvento></infEvento></evento>");
        assert_eq!(ler_xml(&ev).canceladas, vec![(format!("nfse:{ch}"), "substituida")]);
        // carta de correção: reconhecida, sem efeito
        assert_eq!(ler_xml("<e><infEvento><chNFe>1</chNFe><tpEvento>110110</tpEvento></infEvento></e>"), Lido::default());
        for x in ["", "texto", "<a>", "<a></a></b>", "</a>", "<a b=\"<", "<>", "<![CDATA[", "<!--", "<?", "é<é", "<a/", "&#xFFFFFFFF;<a/>"] {
            let l = ler_xml(x);
            assert!(l.erro || l.desconhecido, "{x:?}: {l:?}");
        }
        // fundo demais não derruba o servidor
        assert!(ler_xml(&"<a>".repeat(100_000)).erro);
        assert!(ler_xml("<a>1 &lt; 2 &amp;&#65; &nada;</a>").desconhecido);
        assert_eq!(desentidade("1 &lt; 2 &amp;&#65;&#x42; &nada; &"), "1 < 2 &AB &nada; &");
    }

    fn zip_de(arquivos: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let op = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (n, b) in arquivos {
            z.start_file(*n, op).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn zip_com_pastas_zip_dentro_e_lixo() {
        let n1 = nfe(A, B, 1, &det("5102", "50.00", ""), "50.00");
        let n2 = nfe(A, B, 2, &det("5102", "60.00", ""), "60.00");
        let dentro = zip_de(&[("2026/n2.xml", n2.as_bytes())]);
        let z = zip_de(&[("nov/n1.XML", n1.as_bytes()), ("__MACOSX/nov/._n1.xml", b"lixo"), ("nov/danfe.pdf", b"%PDF"), ("mais.zip", &dentro), ("ruim.xml", b"<a><b>")]);
        let e = extrair_notas(vec![("nov.zip".into(), z.clone())]).unwrap();
        let mut ids: Vec<&str> = e.registros.iter().map(|r| r.id_externo.as_str()).collect();
        ids.sort();
        assert_eq!(ids, [chave(A, 1), chave(A, 2)]);
        assert!(e.avisos.iter().any(|a| a.contains("1 arquivo não abriu") && a.contains("ruim.xml")), "{:?}", e.avisos);
        assert!(e.avisos.iter().any(|a| a.contains(".pdf")), "{:?}", e.avisos);
        // sem nenhuma nota, com senha ou quebrado: erro que diz o motivo
        assert!(extrair_notas(vec![("x.zip".into(), zip_de(&[("a.pdf", b"x")]))]).is_err());
        assert!(extrair_notas(vec![("x.zip".into(), z[..z.len() / 2].to_vec())]).is_err());
        assert!(extrair_notas(vec![("x.xml".into(), b"isto nao e xml".to_vec())]).is_err());
    }

    #[test]
    fn zip_que_incha_e_recusado() {
        let grande = vec![b' '; MAX_POR_ARQUIVO as usize + 10];
        let e = extrair_notas(vec![("b.zip".into(), zip_de(&[("a.xml", &grande)]))]);
        assert!(matches!(e, Err(ErroFonte::Arquivo(m)) if m.contains("grande demais")));
    }

    #[test]
    fn muitos_arquivos_mantem_a_ordem() {
        let xs: Vec<String> = (0..450).map(|i| nfe(A, B, i, &det("5102", "50.00", ""), "50.00")).collect();
        let nomes: Vec<String> = (0..450).map(|i| format!("{i}.xml")).collect();
        let arqs: Vec<(&str, &[u8])> = nomes.iter().zip(&xs).map(|(n, x)| (n.as_str(), x.as_bytes())).collect();
        let e = extrair_notas(vec![("m.zip".into(), zip_de(&arqs))]).unwrap();
        assert_eq!(e.registros.len(), 450);
        assert!(e.registros.iter().enumerate().all(|(i, r)| r.id_externo == chave(A, i as u32)));
    }

    #[test]
    fn registro_antigo_continua_valendo_o_total() {
        let r = RegistroBruto {
            entidade: "nfe".into(),
            id_externo: chave(A, 1),
            payload: json!({"arquivo": "n.xml", "campos": {"chave": chave(A, 1), "numero": "1", "serie": "1", "modelo": "55", "data_emissao": "2026-11-03T10:00:00-03:00", "tp_nf": "1",
                "emit_documento": A, "emit_nome": "A", "dest_documento": B, "dest_nome": "B", "valor_total": "100.00", "c_stat": "100"}}),
        };
        let ps = normalizar(&r, &Contexto { cliente_cnpj: Some(A.into()) }).unwrap();
        let Some(Padronizado::NotaFiscal(n)) = ps.last() else { panic!("{ps:?}") };
        assert_eq!((n.tipo.as_str(), n.valor_total, n.venda_centavos, n.situacao.as_deref()), ("saida", 100.0, None, Some("autorizada")));
    }
}
