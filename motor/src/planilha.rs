//! Leitura de planilha "de qualquer jeito".
//!
//! Divisão de trabalho:
//! 1. `ler`: o código abre o arquivo (xlsx, xls, ods, csv) e devolve as células como texto;
//! 2. `amostra`: um recorte numerado das abas, para a IA olhar;
//! 3. a IA devolve um `Mapeamento`: onde está o cabeçalho, qual coluna é data,
//!    valor, descrição, categoria, como sai o sinal, que linhas são totais, de
//!    que empresa é cada bloco. A IA NÃO lê valores nem soma nada;
//! 4. `aplicar`: o código percorre TODAS as linhas com o mapeamento, converte
//!    datas e valores e diz, linha a linha, o que entrou e o que foi descartado
//!    e por quê;
//! 5. a IA classifica as categorias nos grupos da DRE (com as regras de
//!    palavras-chave como reserva) e `montar` gera um livro por empresa.
//!
//! Conferência: soma das linhas lidas = soma do livro, ao centavo; linhas do
//! intervalo = lidas + descartadas.

use std::collections::{BTreeMap, HashMap};
#[cfg(feature = "xlsx")]
use std::io::Cursor;

#[cfg(feature = "xlsx")]
use calamine::{Data, Reader, open_workbook_auto_from_rs};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::classificar::{classificar, grupo_valido};
use crate::livro::{Empresa, Lancamento, Livro};
use crate::util::{decodificar_texto, normalizar_texto, parse_data, parse_valor};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Aba {
    pub nome: String,
    /// Células como texto; datas em AAAA-MM-DD; números com vírgula decimal, sem milhar.
    pub linhas: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Arquivo {
    pub nome: String,
    pub abas: Vec<Aba>,
}

#[cfg(feature = "xlsx")]
fn celula(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{}", *f as i64)
            } else {
                // vírgula decimal e sem milhar: "1234,56" não é confundido com 1.234 (mil)
                format!("{}", (f * 1e6).round() / 1e6).replace('.', ",")
            }
        }
        Data::Bool(b) => if *b { "VERDADEIRO" } else { "FALSO" }.into(),
        Data::DateTime(dt) => {
            // serial do Excel: dias desde 1899-12-30
            let n = dt.as_f64();
            chrono::NaiveDate::from_ymd_opt(1899, 12, 30)
                .and_then(|base| base.checked_add_signed(chrono::Duration::days(n.trunc() as i64)))
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_else(|| n.to_string())
        }
        Data::DateTimeIso(s) => s.get(..10).unwrap_or(s).to_string(),
        Data::DurationIso(s) => s.clone(),
        Data::Error(_) => String::new(),
    }
}

fn aparar(mut linhas: Vec<Vec<String>>) -> Vec<Vec<String>> {
    for l in linhas.iter_mut() {
        while l.last().is_some_and(|c| c.is_empty()) {
            l.pop();
        }
    }
    while linhas.last().is_some_and(|l| l.is_empty()) {
        linhas.pop();
    }
    linhas
}

/// Separador do CSV: o que aparece no maior número das primeiras linhas (títulos
/// e linhas soltas no topo não decidem sozinhos). Empate: `;` (padrão brasileiro).
fn farejar_delimitador(texto: &str) -> u8 {
    let amostra: Vec<&str> = texto.lines().filter(|l| !l.trim().is_empty()).take(30).collect();
    (*b";\t,|")
        .into_iter()
        .map(|d| {
            let contagens: Vec<usize> = amostra.iter().map(|l| l.matches(d as char).count()).collect();
            let linhas = contagens.iter().filter(|&&c| c > 0).count();
            (d, linhas, contagens.iter().sum::<usize>())
        })
        .max_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)).then((b.0 == b';').cmp(&(a.0 == b';'))))
        .filter(|x| x.1 > 0)
        .map(|x| x.0)
        .unwrap_or(b';')
}

/// Teto do conteúdo descompactado de um .xlsx/.ods (todas as partes do zip somadas).
#[cfg(feature = "xlsx")]
pub const MAX_DESCOMPACTADO: u64 = 200 * 1024 * 1024;
/// Teto de células por aba, contadas de A1 até a última usada (linhas x colunas).
/// 100 mil linhas com 20 colunas cabem.
pub const MAX_CELULAS_ABA: u64 = 2_000_000;
#[cfg(feature = "xlsx")]
const MAX_PARTES_ZIP: usize = 5_000;

#[cfg(feature = "xlsx")]
fn grande_demais(o_que: &str) -> String {
    format!("planilha grande demais ({o_que}); divida o arquivo ou exporte só o período que interessa")
}

/// Confere, antes de abrir, que a planilha cabe na memória: o conteúdo descompactado fica
/// abaixo de [`MAX_DESCOMPACTADO`] e cada aba, de A1 até a última célula usada, abaixo de
/// [`MAX_CELULAS_ABA`]. Vale para qualquer arquivo enviado.
#[cfg(feature = "xlsx")]
pub fn conferir_tamanho(bytes: &[u8]) -> Result<(), String> {
    use std::io::Read;
    if !bytes.starts_with(b"PK") {
        return Ok(());
    }
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("não consegui abrir a planilha: {e}"))?;
    if z.len() > MAX_PARTES_ZIP {
        return Err(grande_demais(&format!("{} partes dentro do arquivo", z.len())));
    }
    let mut total: u64 = 0;
    for i in 0..z.len() {
        let parte = z.by_index(i).map_err(|e| format!("não consegui abrir a planilha: {e}"))?;
        // lê de verdade (o tamanho declarado no zip pode mentir), até o que falta do teto
        let resto = MAX_DESCOMPACTADO - total;
        let lidos = std::io::copy(&mut parte.take(resto + 1), &mut std::io::sink()).map_err(|e| format!("planilha corrompida: {e}"))?;
        total += lidos;
        if total > MAX_DESCOMPACTADO {
            return Err(grande_demais(&format!("mais de {} MB descompactada", MAX_DESCOMPACTADO / 1024 / 1024)));
        }
    }
    // .xlsx e .xlsb: mede cada aba pelas células usadas, sem montar a grade
    let aba_grande = |nome: &str| grande_demais(&format!("a aba \"{nome}\" vai além de {MAX_CELULAS_ABA} células"));
    if let Ok(mut x) = calamine::open_workbook_from_rs::<calamine::Xlsx<_>, _>(Cursor::new(bytes)) {
        for nome in x.sheet_names() {
            let Ok(mut leitor) = x.worksheet_cells_reader(&nome) else { continue };
            let mut medida = Medida::default();
            while let Ok(Some(c)) = leitor.next_cell() {
                if !medida.celula(c.get_position()) {
                    return Err(aba_grande(&nome));
                }
            }
        }
    } else if let Ok(mut x) = calamine::open_workbook_from_rs::<calamine::Xlsb<_>, _>(Cursor::new(bytes)) {
        for nome in x.sheet_names() {
            let Ok(mut leitor) = x.worksheet_cells_reader(&nome) else { continue };
            let mut medida = Medida::default();
            while let Ok(Some(c)) = leitor.next_cell() {
                if !medida.celula(c.get_position()) {
                    return Err(aba_grande(&nome));
                }
            }
        }
    } else if let Ok(conteudo) = z.by_name("content.xml") {
        // .ods: as repetições de linha e coluna contam como as células que viram
        if let Some(nome) = medir_ods(std::io::BufReader::new(conteudo)) {
            return Err(aba_grande(&nome));
        }
    }
    Ok(())
}

/// Extensão usada de uma aba (de A1 até a última célula), medida célula a célula.
#[cfg(feature = "xlsx")]
#[derive(Default)]
struct Medida {
    linhas: u64,
    colunas: u64,
}

#[cfg(feature = "xlsx")]
impl Medida {
    /// Registra um bloco usado que termina em (linha, coluna), contadas a partir de 1.
    /// `false` quando a aba passa do teto.
    fn ate(&mut self, linha: u64, coluna: u64) -> bool {
        self.linhas = self.linhas.max(linha);
        self.colunas = self.colunas.max(coluna);
        self.linhas.saturating_mul(self.colunas) <= MAX_CELULAS_ABA
    }

    fn celula(&mut self, (l, c): (u32, u32)) -> bool {
        self.ate(l as u64 + 1, c as u64 + 1)
    }
}

/// Lê o `content.xml` de um .ods em fluxo e devolve o nome da primeira aba que passa do teto.
#[cfg(feature = "xlsx")]
fn medir_ods<R: std::io::BufRead>(fonte: R) -> Option<String> {
    use quick_xml::events::{BytesStart, Event};
    let repeticoes = |e: &BytesStart, atributo: &str| -> u64 {
        e.try_get_attribute(atributo)
            .ok()
            .flatten()
            .and_then(|a| a.value.trim().parse().ok())
            .unwrap_or(1)
    };
    let mut r = quick_xml::Reader::from_reader(fonte);
    let mut buf = Vec::new();
    let (mut aba, mut medida) = (String::new(), Medida::default());
    let (mut linha, mut rep_linha, mut coluna) = (0u64, 1u64, 0u64);
    loop {
        let (evento, vazio) = match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => (Some(e.into_owned()), false),
            Ok(Event::Empty(e)) => (Some(e.into_owned()), true),
            Ok(Event::End(e)) => {
                if e.local_name().as_ref() == "table-row" {
                    linha = linha.saturating_add(rep_linha);
                }
                (None, false)
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => (None, false),
        };
        buf.clear();
        let Some(e) = evento else { continue };
        match e.local_name().as_ref() {
            "table" => {
                aba = e.try_get_attribute("table:name").ok().flatten().map(|a| a.value.into_owned()).unwrap_or_default();
                (medida, linha) = (Medida::default(), 0);
            }
            "table-row" => {
                (rep_linha, coluna) = (repeticoes(&e, "table:number-rows-repeated"), 0);
                if vazio {
                    linha = linha.saturating_add(rep_linha);
                }
            }
            "table-cell" | "covered-table-cell" => {
                let rep = repeticoes(&e, "table:number-columns-repeated");
                let com_valor = !vazio || e.try_get_attribute("office:value-type").ok().flatten().is_some();
                coluna = coluna.saturating_add(rep);
                if com_valor && !medida.ate(linha.saturating_add(rep_linha), coluna) {
                    return Some(aba);
                }
            }
            _ => {}
        }
    }
}

/// A grade que a leitura monta (de A1 até a última célula) cabe no teto.
#[cfg(feature = "xlsx")]
pub fn conferir_grade<T: calamine::CellType>(nome: &str, range: &calamine::Range<T>) -> Result<(), String> {
    let Some((l, c)) = range.end() else { return Ok(()) };
    if (l as u64 + 1) * (c as u64 + 1) > MAX_CELULAS_ABA {
        return Err(grande_demais(&format!("a aba \"{nome}\" vai além de {MAX_CELULAS_ABA} células")));
    }
    Ok(())
}

/// Abre o arquivo e devolve todas as abas como texto.
pub fn ler(nome: &str, bytes: &[u8]) -> Result<Arquivo, String> {
    let ext = nome.rsplit('.').next().unwrap_or("").to_lowercase();
    let abas = match ext.as_str() {
        "csv" | "txt" | "tsv" => {
            let texto = decodificar_texto(bytes);
            let delim = farejar_delimitador(&texto);
            let mut r = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(delim).from_reader(texto.as_bytes());
            let mut linhas = Vec::new();
            for reg in r.records() {
                let reg = reg.map_err(|e| format!("CSV inválido: {e}"))?;
                linhas.push(reg.iter().map(|c| c.trim().to_string()).collect());
            }
            vec![Aba { nome: "Planilha".into(), linhas: aparar(linhas) }]
        }
        #[cfg(not(feature = "xlsx"))]
        _ => return Err("esta compilação do motor lê só CSV".into()),
        #[cfg(feature = "xlsx")]
        _ => {
            conferir_tamanho(bytes)?;
            let mut wb = open_workbook_auto_from_rs(Cursor::new(bytes.to_vec())).map_err(|e| format!("não consegui abrir a planilha: {e}"))?;
            let mut abas = Vec::new();
            for nome_aba in wb.sheet_names() {
                let Ok(range) = wb.worksheet_range(&nome_aba) else { continue };
                conferir_grade(&nome_aba, &range)?;
                // o range começa na primeira célula usada: recoloca as linhas/colunas vazias do início
                let (l0, c0) = range.start().map(|(l, c)| (l as usize, c as usize)).unwrap_or((0, 0));
                let mut linhas: Vec<Vec<String>> = vec![Vec::new(); l0];
                for linha in range.rows() {
                    let mut v = vec![String::new(); c0];
                    v.extend(linha.iter().map(celula));
                    linhas.push(v);
                }
                abas.push(Aba { nome: nome_aba, linhas: aparar(linhas) });
            }
            abas
        }
    };
    if abas.iter().all(|a| a.linhas.is_empty()) {
        return Err("a planilha está vazia".into());
    }
    Ok(Arquivo { nome: nome.to_string(), abas })
}

fn letra(col: usize) -> String {
    // 1 → A, 27 → AA
    let mut n = col;
    let mut s = Vec::new();
    while n > 0 {
        let r = (n - 1) % 26;
        s.push((b'A' + r as u8) as char);
        n = (n - 1) / 26;
    }
    s.iter().rev().collect()
}

fn linha_texto(i: usize, l: &[String]) -> Option<String> {
    let partes: Vec<String> = l
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.is_empty())
        .map(|(j, c)| {
            let c: String = c.chars().take(40).collect();
            format!("{}={c}", letra(j + 1))
        })
        .collect();
    (!partes.is_empty()).then(|| format!("L{}: {}", i + 1, partes.join(" | ")))
}

/// Recorte das abas para a IA entender a estrutura: começo, meio e fim de cada aba.
/// Linhas numeradas a partir de 1 e colunas em letras, como no Excel.
pub fn amostra(a: &Arquivo, por_aba: usize) -> String {
    let mut s = format!("Arquivo: {}\n", a.nome);
    for aba in &a.abas {
        let n = aba.linhas.len();
        let largura = aba.linhas.iter().map(Vec::len).max().unwrap_or(0);
        s.push_str(&format!("\n### Aba \"{}\" ({} linhas, até a coluna {})\n", aba.nome, n, letra(largura.max(1))));
        let inicio = por_aba.saturating_sub(10).min(n);
        let mut idx: Vec<usize> = (0..inicio).collect();
        if n > inicio {
            let meio = (inicio..n.saturating_sub(5)).step_by(((n.saturating_sub(5 + inicio)) / 5).max(1)).take(5);
            idx.extend(meio);
            idx.extend(n.saturating_sub(5).max(inicio)..n);
        }
        idx.dedup();
        let mut anterior = None;
        for i in idx {
            if anterior.is_some_and(|a: usize| i > a + 1) {
                s.push_str("...\n");
            }
            if let Some(t) = linha_texto(i, &aba.linhas[i]) {
                s.push_str(&t);
                s.push('\n');
            }
            anterior = Some(i);
        }
    }
    s
}

// ---------------------------------------------------------------- mapeamento

fn sim() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ColunaMes {
    pub coluna: String,
    /// AAAA-MM.
    pub competencia: String,
}

/// Como ler um bloco de uma aba. Colunas em letras ("A", "B"...), linhas a partir de 1.
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Tabela {
    pub aba: String,
    /// "lancamentos" (uma linha por movimento) ou "matriz_mensal" (linhas = contas, colunas = meses).
    pub formato: String,
    pub primeira_linha: usize,
    #[serde(default)]
    pub ultima_linha: Option<usize>,
    /// Nome da empresa do bloco, ou coluna que traz a empresa em cada linha.
    #[serde(default)]
    pub empresa: Option<String>,
    #[serde(default)]
    pub coluna_empresa: Option<String>,
    #[serde(default)]
    pub coluna_data: Option<String>,
    #[serde(default)]
    pub coluna_vencimento: Option<String>,
    #[serde(default)]
    pub coluna_pagamento: Option<String>,
    #[serde(default)]
    pub coluna_descricao: Option<String>,
    #[serde(default)]
    pub coluna_categoria: Option<String>,
    #[serde(default)]
    pub coluna_contraparte: Option<String>,
    #[serde(default)]
    pub coluna_status: Option<String>,
    #[serde(default)]
    pub coluna_valor: Option<String>,
    #[serde(default)]
    pub coluna_entrada: Option<String>,
    #[serde(default)]
    pub coluna_saida: Option<String>,
    #[serde(default)]
    pub coluna_tipo: Option<String>,
    /// Como saber se é receita ou despesa: "sinal" (negativo = despesa), "coluna_tipo",
    /// "entrada_saida" (duas colunas), "categoria" (decide a classificação), "receita" ou "despesa" (tudo de um tipo).
    #[serde(default)]
    pub sinal: String,
    #[serde(default)]
    pub valores_receita: Vec<String>,
    #[serde(default)]
    pub valores_despesa: Vec<String>,
    #[serde(default)]
    pub status_cancelado: Vec<String>,
    #[serde(default)]
    pub status_aberto: Vec<String>,
    /// Datas no formato mês/dia (planilhas em inglês).
    #[serde(default)]
    pub data_mes_primeiro: bool,
    /// Palavras que marcam linhas de total/subtotal/saldo (na descrição, categoria ou rótulo).
    #[serde(default)]
    pub ignorar_linhas: Vec<String>,
    /// Matriz mensal: coluna do rótulo (conta) e as colunas de cada mês.
    #[serde(default)]
    pub coluna_rotulo: Option<String>,
    #[serde(default)]
    pub colunas_meses: Vec<ColunaMes>,
    /// Matriz: valores de despesa vêm positivos (o tipo sai da classificação). Padrão: sim.
    #[serde(default = "sim")]
    pub matriz_tipo_pela_conta: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Mapeamento {
    pub tabelas: Vec<Tabela>,
    /// Nome da empresa quando a planilha toda é de uma só.
    #[serde(default)]
    pub empresa: Option<String>,
}

fn coluna(s: &str) -> Option<usize> {
    let t = s.trim().to_uppercase();
    if let Ok(n) = t.parse::<usize>() {
        return (n > 0).then_some(n - 1);
    }
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    Some(t.chars().fold(0usize, |acc, c| acc * 26 + (c as usize - 'A' as usize + 1)) - 1)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinhaLida {
    pub empresa: String,
    pub data: String,
    pub vencimento: Option<String>,
    pub pagamento: Option<String>,
    /// Centavos, positivos.
    pub centavos: i64,
    /// "receita", "despesa" ou None (decide a classificação da categoria).
    pub tipo: Option<String>,
    pub descricao: Option<String>,
    pub categoria: Option<String>,
    pub contraparte: Option<String>,
    pub status: String,
    /// Chave de classificação (categoria ou, sem ela, a descrição sem números).
    pub chave: String,
    pub local: String,
    pub bruto: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Descarte {
    pub local: String,
    pub motivo: String,
    pub conteudo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chave {
    pub chave: String,
    /// Nome legível para virar categoria (a categoria da planilha ou a descrição sem números).
    pub rotulo: String,
    /// Tipo pelo sinal/coluna, se houver: "receita", "despesa" ou "misto".
    pub tipo: Option<String>,
    pub exemplos: Vec<String>,
    pub qtd: i64,
    pub total: f64,
    /// Classificação das regras de palavras-chave (reserva se a IA não responder).
    pub sugestao_regra: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Leitura {
    pub linhas: Vec<LinhaLida>,
    pub descartes: Vec<Descarte>,
    pub chaves: Vec<Chave>,
    pub empresas: Vec<String>,
    /// Linhas percorridas no total (lidas + descartadas).
    pub percorridas: usize,
}

/// Chave da linha sem conta numa planilha que tem coluna de conta: fica sem categoria e vai
/// para o pedido ao cliente; não vira uma conta com o nome do histórico ("PIX enviado J Moreira").
pub const SEM_CONTA: &str = "sem conta na planilha";

fn chave_de(descricao: Option<&str>, categoria: Option<&str>, tem_coluna_conta: bool) -> String {
    match categoria.filter(|c| !c.trim().is_empty()) {
        Some(c) => c.split_whitespace().collect::<Vec<_>>().join(" "),
        None if tem_coluna_conta => SEM_CONTA.into(),
        None => {
            // descrição sem números, datas e códigos: "Venda de pães 1253" → "venda de paes"
            let n = normalizar_texto(descricao.unwrap_or(""));
            let s: Vec<&str> = n.split(' ').filter(|p| !p.chars().any(|c| c.is_ascii_digit()) && !e_mes(p)).collect();
            let s = s.join(" ");
            if s.is_empty() { "sem descricao".into() } else { s }
        }
    }
}

/// Nome de mês solto na descrição ("aluguel outubro"): não distingue a conta.
fn e_mes(p: &str) -> bool {
    const MESES: [&str; 24] = [
        "janeiro", "fevereiro", "marco", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro", "jan", "fev", "mar",
        "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
    ];
    MESES.contains(&p)
}

/// "Vendas balcão dia 12" → "Vendas balcão dia"; sem exemplo, a própria chave.
fn rotulo_de(chave: &str, exemplos: &[String]) -> String {
    let Some(e) = exemplos.first() else { return chave.to_string() };
    if normalizar_texto(e) == chave {
        return e.clone();
    }
    let partes: Vec<&str> = e
        .split_whitespace()
        .filter(|p| !p.chars().any(|c| c.is_ascii_digit()) && !e_mes(&normalizar_texto(p)))
        .collect();
    let r = partes.join(" ").trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    if normalizar_texto(&r) == chave { r } else { chave.to_string() }
}

fn e_total(t: &Tabela, textos: &[Option<&str>]) -> bool {
    if t.ignorar_linhas.is_empty() {
        return false;
    }
    textos.iter().flatten().any(|x| {
        let n = normalizar_texto(x);
        t.ignorar_linhas.iter().any(|p| {
            let p = normalizar_texto(p);
            !p.is_empty() && (n == p || n.starts_with(&format!("{p} ")))
        })
    })
}

fn data_iso(s: &str, mes_primeiro: bool) -> Option<String> {
    let s = s.trim();
    if mes_primeiro && s.len() >= 8 && s.as_bytes().get(2) == Some(&b'/') {
        let p: Vec<&str> = s.split('/').collect();
        if p.len() == 3 {
            return parse_data(&format!("{}/{}/{}", p[1], p[0], p[2])).map(|d| d.format("%Y-%m-%d").to_string());
        }
    }
    parse_data(s).map(|d| d.format("%Y-%m-%d").to_string())
}

fn contem(lista: &[String], v: &str) -> bool {
    let n = normalizar_texto(v);
    !n.is_empty() && lista.iter().any(|x| normalizar_texto(x) == n)
}

/// Percorre todas as linhas com o mapeamento. Erro só se o mapeamento é inutilizável.
pub fn aplicar(a: &Arquivo, m: &Mapeamento) -> Result<Leitura, String> {
    let mut linhas = Vec::new();
    let mut descartes = Vec::new();
    let mut percorridas = 0;
    if m.tabelas.is_empty() {
        return Err("o mapeamento não indicou nenhuma tabela".into());
    }
    for t in &m.tabelas {
        let aba = a.abas.iter().find(|x| x.nome == t.aba).or_else(|| (a.abas.len() == 1).then(|| &a.abas[0])).ok_or(format!("aba \"{}\" não existe", t.aba))?;
        let col = |c: &Option<String>| c.as_deref().and_then(coluna);
        let pega = |l: &[String], c: Option<usize>| c.and_then(|i| l.get(i)).map(|s| s.trim()).filter(|s| !s.is_empty()).map(str::to_string);
        let ini = t.primeira_linha.max(1) - 1;
        let fim = t.ultima_linha.unwrap_or(aba.linhas.len()).min(aba.linhas.len());
        // cabeçalho para o "bruto": linha anterior à primeira de dados
        let cab: Vec<String> = if ini > 0 { aba.linhas[ini - 1].clone() } else { vec![] };
        let empresa_fixa = t.empresa.clone().or(m.empresa.clone()).unwrap_or_else(|| "Empresa".into());
        // livro caixa com o mês numa linha separadora ("OUTUBRO/2026") e só o dia na coluna de data
        let mut mes_corrente: Option<String> = None;
        for i in ini..fim {
            let l = &aba.linhas[i];
            if l.iter().all(|c| c.is_empty()) {
                continue;
            }
            percorridas += 1;
            let preenchidas: Vec<&String> = l.iter().filter(|c| !c.trim().is_empty()).collect();
            if t.formato != "matriz_mensal"
                && preenchidas.len() == 1
                && let Some(mes) = competencia_de_rotulo(preenchidas[0])
            {
                mes_corrente = Some(mes);
                descartes.push(Descarte { local: format!("Aba {} · linha {}", aba.nome, i + 1), motivo: "separador de mês (vale para as linhas seguintes)".into(), conteudo: preenchidas[0].clone() });
                continue;
            }
            let local = format!("Aba {} · linha {}", aba.nome, i + 1);
            let conteudo = l.iter().filter(|c| !c.is_empty()).cloned().collect::<Vec<_>>().join(" | ");
            let mut bruto = Map::new();
            for (j, c) in l.iter().enumerate() {
                if c.is_empty() {
                    continue;
                }
                let nome = cab.get(j).filter(|h| !h.is_empty()).cloned().unwrap_or_else(|| format!("coluna {}", letra(j + 1)));
                bruto.insert(nome, Value::String(c.clone()));
            }
            let bruto = Value::Object(bruto);
            let empresa = pega(l, col(&t.coluna_empresa)).unwrap_or_else(|| empresa_fixa.clone());
            let descarta = |motivo: &str, descartes: &mut Vec<Descarte>| descartes.push(Descarte { local: local.clone(), motivo: motivo.into(), conteudo: conteudo.clone() });

            if t.formato == "matriz_mensal" {
                let rotulo = pega(l, col(&t.coluna_rotulo));
                let Some(rotulo) = rotulo else {
                    descarta("linha sem nome de conta", &mut descartes);
                    continue;
                };
                if e_total(t, &[Some(&rotulo)]) {
                    descarta("linha de total/subtotal", &mut descartes);
                    continue;
                }
                let mut alguma = false;
                for cm in &t.colunas_meses {
                    let Some(v) = pega(l, coluna(&cm.coluna)).and_then(|s| parse_valor(&s)) else { continue };
                    if v == 0.0 || crate::util::parse_competencia(&cm.competencia).is_none() {
                        continue;
                    }
                    alguma = true;
                    let tipo = if t.matriz_tipo_pela_conta && v > 0.0 { None } else if v < 0.0 { Some("despesa".into()) } else { Some("receita".into()) };
                    linhas.push(LinhaLida {
                        empresa: empresa.clone(),
                        data: format!("{}-01", cm.competencia),
                        vencimento: None,
                        pagamento: Some(format!("{}-01", cm.competencia)),
                        centavos: (v.abs() * 100.0).round() as i64,
                        tipo,
                        descricao: Some(rotulo.clone()),
                        categoria: Some(rotulo.clone()),
                        contraparte: None,
                        status: "quitado".into(),
                        chave: rotulo.clone(),
                        local: format!("{local}, coluna {}", cm.coluna),
                        bruto: bruto.clone(),
                    });
                }
                if !alguma {
                    descarta("nenhum valor nos meses", &mut descartes);
                }
                continue;
            }

            let descricao = pega(l, col(&t.coluna_descricao));
            let categoria = pega(l, col(&t.coluna_categoria));
            if e_total(t, &[descricao.as_deref(), categoria.as_deref(), l.iter().find(|c| !c.is_empty()).map(String::as_str)]) {
                descarta("linha de total, subtotal ou saldo", &mut descartes);
                continue;
            }
            let celula_data = pega(l, col(&t.coluna_data));
            let Some(data) = celula_data.as_deref().and_then(|s| data_iso(s, t.data_mes_primeiro)).or_else(|| dia_do_mes(celula_data.as_deref()?, mes_corrente.as_deref()?)) else {
                descarta("sem data reconhecível", &mut descartes);
                continue;
            };
            // valor e tipo
            let (valor, mut tipo): (Option<f64>, Option<String>) = match t.sinal.as_str() {
                "entrada_saida" => {
                    let e = pega(l, col(&t.coluna_entrada)).and_then(|s| parse_valor(&s)).filter(|v| *v != 0.0);
                    let s = pega(l, col(&t.coluna_saida)).and_then(|s| parse_valor(&s)).filter(|v| *v != 0.0);
                    match (e, s) {
                        (Some(e), None) => (Some(e), Some(if e >= 0.0 { "receita" } else { "despesa" }.into())),
                        (None, Some(s)) => (Some(s), Some(if s >= 0.0 { "despesa" } else { "receita" }.into())),
                        (Some(e), Some(s)) => (Some(e - s), Some(if e - s >= 0.0 { "receita" } else { "despesa" }.into())),
                        (None, None) => (None, None),
                    }
                }
                _ => {
                    let v = pega(l, col(&t.coluna_valor)).and_then(|s| parse_valor(&s));
                    let tipo = match t.sinal.as_str() {
                        "sinal" => v.map(|v| if v < 0.0 { "despesa" } else { "receita" }.to_string()),
                        "coluna_tipo" => pega(l, col(&t.coluna_tipo)).and_then(|x| {
                            if contem(&t.valores_receita, &x) {
                                Some("receita".into())
                            } else if contem(&t.valores_despesa, &x) {
                                Some("despesa".into())
                            } else {
                                None
                            }
                        }),
                        "receita" => Some("receita".into()),
                        "despesa" => Some("despesa".into()),
                        _ => None, // "categoria": decide a classificação
                    };
                    (v, tipo)
                }
            };
            let Some(valor) = valor.filter(|v| *v != 0.0) else {
                descarta("sem valor (vazio, zero ou não numérico)", &mut descartes);
                continue;
            };
            if t.sinal == "coluna_tipo" && tipo.is_none() {
                // tipo não reconhecido na coluna: tenta o sinal
                tipo = if valor < 0.0 { Some("despesa".into()) } else { None };
            }
            let status_txt = pega(l, col(&t.coluna_status));
            let pagamento = pega(l, col(&t.coluna_pagamento)).and_then(|s| data_iso(&s, t.data_mes_primeiro));
            let status = match status_txt.as_deref() {
                Some(s) if contem(&t.status_cancelado, s) => "cancelado",
                Some(s) if contem(&t.status_aberto, s) => "aberto",
                _ if t.coluna_pagamento.is_some() && pagamento.is_none() => "aberto",
                _ => "quitado",
            }
            .to_string();
            let pagamento = if status == "quitado" { pagamento.or(Some(data.clone())) } else { pagamento };
            linhas.push(LinhaLida {
                empresa,
                vencimento: pega(l, col(&t.coluna_vencimento)).and_then(|s| data_iso(&s, t.data_mes_primeiro)),
                pagamento,
                data,
                centavos: (valor.abs() * 100.0).round() as i64,
                tipo,
                chave: chave_de(descricao.as_deref(), categoria.as_deref(), t.coluna_categoria.is_some()),
                descricao,
                categoria,
                contraparte: pega(l, col(&t.coluna_contraparte)),
                status,
                local,
                bruto,
            });
        }
    }
    // a mesma conta escrita com outra caixa ou com espaço a mais ("farinha e insumos" e
    // "Farinha e Insumos ") é uma conta só: vale a grafia que apareceu primeiro
    let mut grafia: HashMap<String, String> = HashMap::new();
    for l in linhas.iter_mut() {
        let k = normalizar_texto(&l.chave);
        match grafia.get(&k) {
            Some(primeira) => l.chave = primeira.clone(),
            None => {
                grafia.insert(k, l.chave.clone());
            }
        }
    }
    // chaves para classificação
    let mut m_ch: BTreeMap<String, (Option<String>, Vec<String>, i64, i64)> = BTreeMap::new();
    // a linha sem conta não é uma conta a classificar: fica sem categoria
    for l in linhas.iter().filter(|l| l.chave != SEM_CONTA) {
        let e = m_ch.entry(l.chave.clone()).or_insert((l.tipo.clone(), vec![], 0, 0));
        if e.0 != l.tipo {
            e.0 = Some("misto".into());
        }
        if e.1.len() < 3
            && let Some(d) = &l.descricao
            && !e.1.contains(d)
        {
            e.1.push(d.chars().take(60).collect());
        }
        e.2 += 1;
        e.3 += l.centavos;
    }
    let mut chaves: Vec<Chave> = m_ch
        .into_iter()
        .map(|(chave, (tipo, exemplos, qtd, c))| {
            let t = match tipo.as_deref() {
                Some("receita") => "receita",
                Some("despesa") | Some("misto") => "despesa",
                _ => tipo_pela_regra(&chave),
            };
            let rotulo = rotulo_de(&chave, &exemplos);
            Chave { sugestao_regra: classificar(&chave, t).to_string(), rotulo, chave, tipo, exemplos, qtd, total: c as f64 / 100.0 }
        })
        .collect();
    chaves.sort_by(|a, b| b.total.total_cmp(&a.total));
    let mut empresas: Vec<String> = linhas.iter().map(|l| l.empresa.clone()).collect();
    empresas.sort();
    empresas.dedup();
    Ok(Leitura { linhas, descartes, chaves, empresas, percorridas })
}

/// Classificação de uma chave (vinda da IA ou corrigida pelo contador).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Classe {
    /// Nome de categoria limpo (quando a chave é uma descrição).
    #[serde(default)]
    pub categoria: Option<String>,
    pub grupo: String,
    /// "receita" ou "despesa".
    pub tipo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Montagem {
    pub empresa: String,
    pub livro: Livro,
    /// Σ das linhas lidas da empresa = Σ do livro (centavos), ao centavo.
    pub conferencia: Value,
}

/// Tipo pela regra de palavras-chave quando nada mais diz (conta de matriz, "categoria").
pub fn tipo_pela_regra(nome: &str) -> &'static str {
    let n = crate::util::normalizar_texto(nome);
    match classificar(nome, "receita") {
        "receita_bruta" => "receita",
        // "tarifas e juros bancários": juros pode ser dos dois lados; tarifa/IOF/multa/pago decide
        "receitas_financeiras"
            if ["tarifa", "iof", "multa", "bancari", "pago", "despesa", "taxa", "emprestimo", "financiamento"].iter().any(|t| n.contains(t)) =>
        {
            "despesa"
        }
        "receitas_financeiras" | "outras_receitas" => "receita",
        _ => "despesa",
    }
}

/// Gera um livro por empresa. Chave sem classe usa as regras de palavras-chave.
pub fn montar(leitura: &Leitura, classes: &HashMap<String, Classe>, primeiro_id: i64) -> Vec<Montagem> {
    let mut por_empresa: BTreeMap<String, Vec<&LinhaLida>> = BTreeMap::new();
    for l in &leitura.linhas {
        por_empresa.entry(l.empresa.clone()).or_default().push(l);
    }
    let rotulos: HashMap<&str, &str> = leitura.chaves.iter().map(|c| (c.chave.as_str(), c.rotulo.as_str())).collect();
    let mut id = primeiro_id;
    let mut out = Vec::new();
    for (empresa, ls) in por_empresa {
        let mut livro = Livro { empresa: Empresa { nome: empresa.clone(), ..Default::default() }, ..Default::default() };
        let (mut lidas_c, mut rec_c, mut desp_c) = (0i64, 0i64, 0i64);
        for l in ls {
            let sem_conta = l.chave == SEM_CONTA || l.chave == "sem descricao";
            let classe = classes.get(&l.chave).filter(|_| l.chave != SEM_CONTA).filter(|c| grupo_valido(&c.grupo) && (c.tipo == "receita" || c.tipo == "despesa"));
            let tipo = l.tipo.clone().filter(|t| t == "receita" || t == "despesa").or_else(|| classe.map(|c| c.tipo.clone())).unwrap_or_else(|| tipo_pela_regra(&l.chave).into());
            let categoria = l
                .categoria
                .clone()
                .or_else(|| classe.and_then(|c| c.categoria.clone()))
                .or_else(|| (!sem_conta).then(|| rotulos.get(l.chave.as_str()).copied().unwrap_or(&l.chave).to_string()));
            if let Some(cat) = &categoria {
                let grupo = match classe {
                    Some(c) => c.grupo.clone(),
                    None => classificar(cat, &tipo).to_string(),
                };
                let do_nome = livro.grupos.entry(cat.clone()).or_insert(grupo);
                // "Juros" recebidos e pagos: mesmo nome, duas contas. Nos outros casos, o lançamento
                // do lado contrário é estorno e fica na linha da conta.
                let deste_lado = classificar(cat, &tipo);
                if matches!(
                    (deste_lado, do_nome.as_str()),
                    ("receitas_financeiras", "despesas_financeiras") | ("despesas_financeiras", "receitas_financeiras") | ("outras_receitas", "outras_despesas") | ("outras_despesas", "outras_receitas")
                ) {
                    livro.grupos_do_tipo.entry(tipo.clone()).or_default().insert(cat.clone(), deste_lado.to_string());
                }
            }
            lidas_c += l.centavos;
            if tipo == "receita" { rec_c += l.centavos } else { desp_c += l.centavos }
            livro.lancamentos.push(Lancamento {
                id,
                tipo,
                data_competencia: l.data.clone(),
                data_vencimento: l.vencimento.clone(),
                data_pagamento: l.pagamento.clone(),
                centavos: l.centavos,
                centavos_pagos: None,
                status: l.status.clone(),
                descricao: l.descricao.clone(),
                categoria,
                contraparte: l.contraparte.clone(),
                fonte: String::new(),
                local: Some(l.local.clone()),
                bruto: Some(l.bruto.clone()),
                conta_bancaria: None,
            });
            id += 1;
        }
        let livro_c: i64 = livro.lancamentos.iter().map(|l| l.centavos).sum();
        out.push(Montagem {
            empresa,
            conferencia: json!({
                "linhas": livro.lancamentos.len(),
                "soma_lida": lidas_c as f64 / 100.0,
                "soma_no_livro": livro_c as f64 / 100.0,
                "entradas": rec_c as f64 / 100.0,
                "saidas": desp_c as f64 / 100.0,
                "confere": lidas_c == livro_c,
            }),
            livro,
        });
    }
    out
}

/// "Impressão digital" da ESTRUTURA do arquivo: nomes das abas e a linha de
/// cabeçalho de cada uma, sem números nem meses. O mesmo relatório do mês
/// seguinte (outros valores, outras datas, outro nome de arquivo) tem a mesma
/// impressão; um layout diferente tem outra. Serve para lembrar a leitura.
pub fn impressao(a: &Arquivo) -> String {
    let limpar = |s: &str| -> String {
        normalizar_texto(s)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty() && !p.chars().any(|c| c.is_ascii_digit()) && !e_mes(p))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut partes = Vec::new();
    for aba in a.abas.iter().filter(|x| x.linhas.len() >= 2) {
        let cab: &[String] = linha_do_cabecalho(aba).map(|i| aba.linhas[i].as_slice()).unwrap_or(&[]);
        let colunas: Vec<String> = cab.iter().map(|c| if celula_de_texto(c) { limpar(c) } else { String::new() }).collect();
        partes.push(format!("{}|{}", limpar(&aba.nome), colunas.join(";").trim_end_matches(';')));
    }
    // FNV-1a 64: estável entre servidor e navegador, sem dependência extra
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in partes.join("\n").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}


fn celula_de_texto(c: &str) -> bool {
    !c.trim().is_empty() && parse_valor(c).is_none() && parse_data(c).is_none() && competencia_de_rotulo(c).is_none()
}

/// Cabeçalho da aba (índice a partir de 0): a primeira linha, entre as 30 primeiras, com mais células de texto
/// (nem valor, nem data). É a mesma linha que entra na impressão da estrutura.
pub fn linha_do_cabecalho(aba: &Aba) -> Option<usize> {
    let mut cab = None;
    let mut melhor = 0;
    for (i, l) in aba.linhas.iter().take(30).enumerate() {
        let n = l.iter().filter(|c| celula_de_texto(c)).count();
        if n > melhor {
            melhor = n;
            cab = Some(i);
        }
    }
    cab
}

/// Linha com cara de lançamento: tem uma data e um valor.
fn parece_lancamento(l: &[String]) -> bool {
    l.iter().any(|c| parece_data(c)) && l.iter().any(|c| parece_valor(c))
}

/// Leitura lembrada aplicada a outro arquivo com a mesma estrutura: o cabeçalho pode estar em outra linha
/// (um arquivo com título, outro sem). Confere a posição do cabeçalho NESTE arquivo e acerta a primeira
/// linha de cada tabela de lançamentos: nunca começa no cabeçalho ou acima dele, e nunca pula linha com
/// cara de lançamento logo abaixo dele. Devolve o que mudou, para a prévia mostrar.
pub fn acertar_cabecalho(a: &Arquivo, m: &mut Mapeamento) -> Vec<String> {
    let mut mudou = Vec::new();
    for t in m.tabelas.iter_mut().filter(|t| t.formato == "lancamentos") {
        let Some(aba) = a.abas.iter().find(|x| x.nome == t.aba).or_else(|| (a.abas.len() == 1).then(|| &a.abas[0])) else { continue };
        let Some(cab) = linha_do_cabecalho(aba) else { continue };
        let certa = cab + 2; // a linha logo abaixo do cabeçalho, contando a partir de 1
        let pula_dado = t.primeira_linha > certa && aba.linhas.iter().take(t.primeira_linha - 1).skip(cab + 1).any(|l| parece_lancamento(l));
        if t.primeira_linha < certa || pula_dado {
            mudou.push(format!(
                "o cabeçalho deste arquivo está na linha {} e a leitura lembrada começava na linha {}: a leitura começa na linha {certa}",
                cab + 1,
                t.primeira_linha
            ));
            t.primeira_linha = certa;
        }
    }
    mudou
}

/// Linhas com cara de lançamento entre o cabeçalho e a primeira linha lida: sumiriam sem aviso, e a soma
/// "confere" só no que foi lido. Vira ponto para conferir (o selo verde não aparece).
pub fn linhas_puladas(a: &Arquivo, m: &Mapeamento) -> Vec<Suspeita> {
    let mut saida = Vec::new();
    for t in m.tabelas.iter().filter(|t| t.formato == "lancamentos") {
        let Some(aba) = a.abas.iter().find(|x| x.nome == t.aba).or_else(|| (a.abas.len() == 1).then(|| &a.abas[0])) else { continue };
        let Some(cab) = linha_do_cabecalho(aba) else { continue };
        let puladas: Vec<(usize, &Vec<String>)> =
            aba.linhas.iter().enumerate().take(t.primeira_linha.saturating_sub(1)).skip(cab + 1).filter(|(_, l)| parece_lancamento(l)).collect();
        if !puladas.is_empty() {
            saida.push(Suspeita {
                aba: aba.nome.clone(),
                tipo: "linhas_puladas".into(),
                mensagem: format!(
                    "{} com cara de lançamento entre o cabeçalho e a primeira linha lida ficaram de fora",
                    if puladas.len() == 1 { "1 linha".to_string() } else { format!("{} linhas", puladas.len()) }
                ),
                linhas: puladas.len(),
                exemplos: puladas.iter().take(3).map(|(i, l)| format!("linha {}: {}", i + 1, l.join(" | "))).collect(),
            });
        }
    }
    saida
}

// ---------- diagnóstico da leitura (código, sem IA) ----------

/// Sinal, achado em código, de que o mapeamento pode estar errado.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Suspeita {
    pub aba: String,
    /// "tabela_vazia" | "data_nao_lida" | "valor_nao_lido" | "muitos_descartes"
    pub tipo: String,
    pub mensagem: String,
    pub linhas: usize,
    pub exemplos: Vec<String>,
}

fn aba_do_local(local: &str) -> &str {
    local.strip_prefix("Aba ").and_then(|r| r.split(" · linha").next()).unwrap_or(local)
}

fn parece_data(c: &str) -> bool {
    data_iso(c, false).is_some() || data_iso(c, true).is_some()
}

/// Número que parece dinheiro (não data, não ano solto, não código longo).
fn parece_valor(c: &str) -> bool {
    let t = c.trim();
    !parece_data(t) && parse_valor(t).is_some_and(|v| v != 0.0) && (t.contains(',') || t.contains('.') || t.contains("R$") || t.len() <= 6) && !(t.len() == 4 && t.starts_with("20"))
}

/// Olha o resultado de `aplicar` e aponta onde o mapeamento provavelmente
/// errou: tabela que não gerou nada, linhas com data e valor descartadas por
/// "sem data" ou "sem valor", ou descarte demais numa aba. Serve para a IA
/// corrigir o próprio mapeamento e para o contador ver o que conferir.
pub fn diagnosticar(m: &Mapeamento, l: &Leitura) -> Vec<Suspeita> {
    let mut saida = Vec::new();
    let uma = m.tabelas.len() == 1;
    let mut lidas: HashMap<&str, usize> = HashMap::new();
    for x in &l.linhas {
        *lidas.entry(aba_do_local(&x.local)).or_default() += 1;
    }
    for t in &m.tabelas {
        let n = if uma { l.linhas.len() } else { lidas.get(t.aba.as_str()).copied().unwrap_or(0) };
        if n == 0 {
            saida.push(Suspeita {
                aba: t.aba.clone(),
                tipo: "tabela_vazia".into(),
                mensagem: format!("a tabela da aba \"{}\" não gerou nenhum lançamento", t.aba),
                linhas: 0,
                exemplos: vec![],
            });
        }
    }
    // valor pelo sinal e nenhum negativo: se a planilha separa entradas e saídas, a saída virou entrada
    for t in m.tabelas.iter().filter(|t| t.formato != "matriz_mensal" && t.sinal == "sinal") {
        let da_aba: Vec<&LinhaLida> = l.linhas.iter().filter(|x| uma || aba_do_local(&x.local) == t.aba).collect();
        if da_aba.len() >= 10 && da_aba.iter().all(|x| x.tipo.as_deref() == Some("receita")) {
            saida.push(Suspeita {
                aba: t.aba.clone(),
                tipo: "tudo_entrada".into(),
                mensagem: format!(
                    "todas as {} linhas viraram entrada (nenhum valor negativo): se a planilha tem uma coluna de saídas, ela não foi lida como saída",
                    da_aba.len()
                ),
                linhas: da_aba.len(),
                exemplos: vec![],
            });
        }
    }
    // descartes por aba e motivo
    let mut por_aba: BTreeMap<String, (Vec<&Descarte>, Vec<&Descarte>, usize)> = BTreeMap::new();
    for d in &l.descartes {
        let aba = aba_do_local(&d.local).to_string();
        let celulas: Vec<&str> = d.conteudo.split(" | ").collect();
        let tem_valor = celulas.iter().any(|c| parece_valor(c));
        let tem_data = celulas.iter().any(|c| parece_data(c));
        let e = por_aba.entry(aba).or_default();
        if d.motivo.starts_with("sem data") && tem_data && tem_valor {
            e.0.push(d);
        } else if d.motivo.starts_with("sem valor") && tem_valor && tem_data {
            e.1.push(d);
        }
        if !d.motivo.contains("total") && !d.motivo.contains("separador") {
            e.2 += 1;
        }
    }
    let exemplos = |v: &[&Descarte]| v.iter().take(3).map(|d| format!("{}: {}", d.local, d.conteudo)).collect::<Vec<_>>();
    for (aba, (sem_data, sem_valor, outros)) in por_aba {
        if sem_data.len() >= 2 {
            saida.push(Suspeita {
                aba: aba.clone(),
                tipo: "data_nao_lida".into(),
                mensagem: format!("{} linha(s) com data e valor foram descartadas por \"sem data\": a coluna de data (ou o formato dia/mês) pode estar errada", sem_data.len()),
                linhas: sem_data.len(),
                exemplos: exemplos(&sem_data),
            });
        }
        if sem_valor.len() >= 2 {
            saida.push(Suspeita {
                aba: aba.clone(),
                tipo: "valor_nao_lido".into(),
                mensagem: format!("{} linha(s) com data e valor foram descartadas por \"sem valor\": a coluna de valor (ou entrada/saída) pode estar errada", sem_valor.len()),
                linhas: sem_valor.len(),
                exemplos: exemplos(&sem_valor),
            });
        }
        let n = if uma { l.linhas.len() } else { lidas.get(aba.as_str()).copied().unwrap_or(0) };
        let ja_explicado = sem_data.len() + sem_valor.len();
        if n > 0 && outros >= 3 && outros * 10 >= (n + outros) * 3 && ja_explicado * 2 < outros {
            saida.push(Suspeita {
                aba: aba.clone(),
                tipo: "muitos_descartes".into(),
                mensagem: format!("{outros} de {} linha(s) da aba foram descartadas: confira a primeira linha de dados e as colunas", n + outros),
                linhas: outros,
                exemplos: vec![],
            });
        }
    }
    saida
}

/// Campos do mapeamento que uma dúvida pode trocar (o resto a IA não pergunta).
pub const CAMPOS_AJUSTAVEIS: &[&str] = &[
    "coluna_data", "coluna_vencimento", "coluna_pagamento", "coluna_descricao", "coluna_categoria", "coluna_contraparte",
    "coluna_status", "coluna_valor", "coluna_entrada", "coluna_saida", "coluna_tipo", "coluna_empresa",
    "sinal", "data_mes_primeiro", "primeira_linha", "ultima_linha", "empresa", "matriz_tipo_pela_conta",
];

/// Troca um campo de uma tabela do mapeamento, validando tipo e valor.
/// É assim que a resposta do contador a uma dúvida vira mapeamento.
pub fn ajustar(m: &Mapeamento, aba: &str, campo: &str, valor: &Value) -> Result<Mapeamento, String> {
    if !CAMPOS_AJUSTAVEIS.contains(&campo) {
        return Err(format!("o campo \"{campo}\" não pode ser ajustado"));
    }
    let i = m.tabelas.iter().position(|t| t.aba == aba).ok_or(format!("a aba \"{aba}\" não está no mapeamento"))?;
    let valido = match campo {
        "sinal" => valor.as_str().is_some_and(|v| ["sinal", "coluna_tipo", "entrada_saida", "categoria", "receita", "despesa"].contains(&v)),
        "data_mes_primeiro" | "matriz_tipo_pela_conta" => valor.is_boolean(),
        "primeira_linha" => valor.as_u64().is_some_and(|n| n >= 1),
        "ultima_linha" => valor.is_null() || valor.as_u64().is_some_and(|n| n >= 1),
        "empresa" => valor.is_null() || valor.as_str().is_some_and(|v| !v.trim().is_empty() && v.len() <= 120),
        _ => valor.is_null() || valor.as_str().is_some_and(|v| coluna(v).is_some()),
    };
    if !valido {
        return Err(format!("valor inválido para \"{campo}\": {valor}"));
    }
    let mut t = serde_json::to_value(&m.tabelas[i]).map_err(|e| e.to_string())?;
    t[campo] = valor.clone();
    let mut novo = m.clone();
    novo.tabelas[i] = serde_json::from_value(t).map_err(|e| e.to_string())?;
    Ok(novo)
}

/// Quanto pior, maior: tabela vazia pesa muito; o resto, pelas linhas suspeitas.
pub fn gravidade(s: &[Suspeita]) -> usize {
    s.iter().map(|x| if x.tipo == "tabela_vazia" { 1000 } else { x.linhas }).sum()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn arquivo(linhas: &[&[&str]]) -> Arquivo {
        Arquivo {
            nome: "teste.xlsx".into(),
            abas: vec![Aba { nome: "Caixa".into(), linhas: linhas.iter().map(|l| l.iter().map(|c| c.to_string()).collect()).collect() }],
        }
    }

    #[test]
    fn diagnostico_aponta_coluna_de_data_e_de_valor_erradas() {
        let a = arquivo(&[
            &["Data", "Venc.", "Histórico", "Valor"],
            &["01/11/2026", "", "Vendas balcão", "1.500,00"],
            &["02/11/2026", "", "Farinha", "-400,50"],
            &["03/11/2026", "10/11/2026", "Aluguel", "-2.000,00"],
            &["04/11/2026", "", "Energia", "-310,20"],
            &["", "", "Total", "-1.210,70"],
        ]);
        let base = Tabela {
            aba: "Caixa".into(),
            formato: "lancamentos".into(),
            primeira_linha: 2,
            coluna_data: Some("A".into()),
            coluna_descricao: Some("C".into()),
            coluna_valor: Some("D".into()),
            sinal: "sinal".into(),
            ignorar_linhas: vec!["total".into()],
            ..Default::default()
        };
        let certo = Mapeamento { empresa: None, tabelas: vec![base.clone()] };
        let l = aplicar(&a, &certo).unwrap();
        assert!(diagnosticar(&certo, &l).is_empty(), "{:?}", diagnosticar(&certo, &l));

        // data na coluna de vencimento (quase sempre vazia)
        let data_errada = Mapeamento { empresa: None, tabelas: vec![Tabela { coluna_data: Some("B".into()), ..base.clone() }] };
        let l = aplicar(&a, &data_errada).unwrap();
        let s = diagnosticar(&data_errada, &l);
        assert!(s.iter().any(|x| x.tipo == "data_nao_lida" && x.linhas == 3), "{s:?}");
        assert!(gravidade(&s) >= 3);

        // valor na coluna de histórico
        let valor_errado = Mapeamento { empresa: None, tabelas: vec![Tabela { coluna_valor: Some("C".into()), ..base.clone() }] };
        let l = aplicar(&a, &valor_errado).unwrap();
        let s = diagnosticar(&valor_errado, &l);
        assert!(s.iter().any(|x| x.tipo == "tabela_vazia"), "{s:?}");
        assert!(s.iter().any(|x| x.tipo == "valor_nao_lido" && x.linhas == 4), "{s:?}");
        assert!(gravidade(&s) >= 1000);
    }

    #[test]
    fn ajuste_de_campo_validado() {
        let m = Mapeamento { empresa: None, tabelas: vec![Tabela { aba: "Caixa".into(), formato: "lancamentos".into(), primeira_linha: 2, sinal: "sinal".into(), ..Default::default() }] };
        let n = ajustar(&m, "Caixa", "coluna_data", &json!("C")).unwrap();
        assert_eq!(n.tabelas[0].coluna_data.as_deref(), Some("C"));
        assert!(ajustar(&m, "Caixa", "data_mes_primeiro", &json!(true)).unwrap().tabelas[0].data_mes_primeiro);
        assert!(ajustar(&m, "Caixa", "sinal", &json!("qualquer")).is_err());
        assert!(ajustar(&m, "Caixa", "coluna_data", &json!("12!")).is_err());
        assert!(ajustar(&m, "Outra", "coluna_data", &json!("A")).is_err());
        assert!(ajustar(&m, "Caixa", "formato", &json!("matriz_mensal")).is_err());
    }

    #[test]
    fn colunas_em_letras() {
        assert_eq!(coluna("A"), Some(0));
        assert_eq!(coluna("c"), Some(2));
        assert_eq!(coluna("AA"), Some(26));
        assert_eq!(coluna("3"), Some(2));
        assert_eq!(letra(28), "AB");
    }

    #[test]
    fn livro_caixa_baguncado() {
        let a = arquivo(&[
            &["PADARIA PÃO DOURADO - CONTROLE"],
            &[],
            &["Data", "Histórico", "", "Entrada", "Saída"],
            &["01/11/2026", "Vendas balcão", "", "1.500,00", ""],
            &["02/11/2026", "Farinha Moinho Sul", "", "", "400,50"],
            &["02/11/2026", "Aluguel loja", "", "", "2000"],
            &["", "Subtotal", "", "1.500,00", "2.400,50"],
            &["xx", "linha quebrada", "", "10", ""],
            &["03/11/2026", "Venda 123 balcão", "", "(50,00)", ""],
        ]);
        let m = Mapeamento {
            empresa: Some("Padaria Pão Dourado".into()),
            tabelas: vec![Tabela {
                aba: "Caixa".into(),
                formato: "lancamentos".into(),
                primeira_linha: 4,
                coluna_data: Some("A".into()),
                coluna_descricao: Some("B".into()),
                coluna_entrada: Some("D".into()),
                coluna_saida: Some("E".into()),
                sinal: "entrada_saida".into(),
                ignorar_linhas: vec!["subtotal".into(), "total".into()],
                ..Default::default()
            }],
        };
        let l = aplicar(&a, &m).unwrap();
        assert_eq!(l.linhas.len(), 4);
        assert_eq!(l.descartes.len(), 2, "{:?}", l.descartes);
        assert_eq!(l.percorridas, 6);
        assert_eq!(l.linhas[3].tipo.as_deref(), Some("despesa"), "entrada negativa é saída");
        let classes: HashMap<String, Classe> =
            [("vendas balcao".to_string(), Classe { categoria: Some("Vendas no balcão".into()), grupo: "receita_bruta".into(), tipo: "receita".into() })].into();
        let ms = montar(&l, &classes, 1);
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].conferencia["confere"], json!(true));
        let livro = &ms[0].livro;
        let r = livro.resumo(Some("2026-11"), "2026-12-19");
        assert_eq!(r.receita, 1500.0);
        assert_eq!(r.despesa, 2450.5);
        assert!(livro.origem(1).unwrap().payload.is_some());
    }

    #[test]
    fn matriz_mensal() {
        let a = arquivo(&[
            &["Conta", "jan/26", "fev/26"],
            &["Faturamento", "10.000", "12.000"],
            &["Aluguel", "2.000", "2.000"],
            &["Total", "8.000", "10.000"],
        ]);
        let m = Mapeamento {
            empresa: Some("X".into()),
            tabelas: vec![Tabela {
                aba: "Caixa".into(),
                formato: "matriz_mensal".into(),
                primeira_linha: 2,
                coluna_rotulo: Some("A".into()),
                colunas_meses: vec![ColunaMes { coluna: "B".into(), competencia: "2026-01".into() }, ColunaMes { coluna: "C".into(), competencia: "2026-02".into() }],
                ignorar_linhas: vec!["total".into()],
                matriz_tipo_pela_conta: true,
                ..Default::default()
            }],
        };
        let l = aplicar(&a, &m).unwrap();
        assert_eq!(l.linhas.len(), 4);
        let ms = montar(&l, &HashMap::new(), 1);
        let r = ms[0].livro.resumo(Some("2026-02"), "2026-12-19");
        assert_eq!((r.receita, r.despesa), (12000.0, 2000.0), "regras: faturamento é receita, aluguel despesa");
        assert_eq!(tipo_pela_regra("Tarifas e juros bancários"), "despesa");
        assert_eq!(tipo_pela_regra("Juros recebidos"), "receita");
        assert_eq!(tipo_pela_regra("Juros de empréstimo"), "despesa");
        assert_eq!(tipo_pela_regra("Vendas de mercadorias"), "receita");
    }

    #[test]
    fn csv_com_ponto_e_virgula() {
        let a = ler("x.csv", "data;valor;descr\n05/11/2026;-30,00;tarifa\n".as_bytes()).unwrap();
        assert_eq!(a.abas[0].linhas[1], vec!["05/11/2026", "-30,00", "tarifa"]);
        assert!(amostra(&a, 40).contains("L2: A=05/11/2026 | B=-30,00 | C=tarifa"));
    }
}

// ---------------------------------------------------------------- proposta por regras

const MESES: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];

/// "jan/26", "janeiro 2026", "01/2026", "2026-01" → "2026-01".
/// "7" com o mês corrente "2026-10" → "2026-10-07" (só dia válido daquele mês).
fn dia_do_mes(celula: &str, mes: &str) -> Option<String> {
    let d: f64 = celula.trim().replace(',', ".").parse().ok()?;
    if d.fract() != 0.0 || !(1.0..=31.0).contains(&d) {
        return None;
    }
    let (a, m) = mes.split_once('-')?;
    let (a, m): (i32, u32) = (a.parse().ok()?, m.parse().ok()?);
    let ultimo = match m {
        2 if a % 4 == 0 && (a % 100 != 0 || a % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let d = d as u32;
    (d <= ultimo).then(|| format!("{mes}-{d:02}"))
}

pub fn competencia_de_rotulo(s: &str) -> Option<String> {
    let n = normalizar_texto(s);
    let partes: Vec<&str> = n.split(' ').collect();
    if partes.len() == 2 {
        let (a, b) = (partes[0], partes[1]);
        let mes = MESES.iter().position(|m| a.starts_with(m)).map(|i| i + 1).or_else(|| a.parse::<usize>().ok().filter(|m| (1..=12).contains(m)));
        let ano = b.parse::<i32>().ok().map(|y| if y < 100 { 2000 + y } else { y });
        if let (Some(m), Some(y)) = (mes, ano)
            && (1990..2100).contains(&y)
        {
            return Some(format!("{y:04}-{m:02}"));
        }
        // 2026 01
        if let (Ok(y), Ok(m)) = (a.parse::<i32>(), b.parse::<usize>())
            && (1990..2100).contains(&y)
            && (1..=12).contains(&m)
        {
            return Some(format!("{y:04}-{m:02}"));
        }
    }
    None
}

#[derive(Default, Clone, Copy)]
struct Perfil {
    datas: usize,
    numeros: usize,
    textos: usize,
}

fn perfil(linhas: &[Vec<String>], ini: usize, j: usize) -> Perfil {
    let mut p = Perfil::default();
    for l in linhas.iter().skip(ini).take(200) {
        let Some(c) = l.get(j).filter(|c| !c.is_empty()) else { continue };
        if data_iso(c, false).is_some() && (c.contains('/') || c.contains('-')) {
            p.datas += 1;
        } else if parse_valor(c).is_some() {
            p.numeros += 1;
        } else {
            p.textos += 1;
        }
    }
    p
}

fn tem_palavra(h: &str, chaves: &[&str]) -> bool {
    let h = format!(" {h} ");
    chaves.iter().any(|k| h.contains(&format!(" {k} ")) || h.contains(&format!(" {k}")))
}

/// Proposta de mapeamento por regras (cabeçalho por palavras-chave + tipo do conteúdo).
pub fn sugerir(a: &Arquivo) -> Mapeamento {
    let mut tabelas = Vec::new();
    let com_dados: Vec<&Aba> = a.abas.iter().filter(|x| x.linhas.len() >= 2).collect();
    for aba in &com_dados {
        let ls = &aba.linhas;
        // matriz mensal: linha com 3+ rótulos de mês
        if let Some((i, cols)) = ls.iter().take(30).enumerate().map(|(i, l)| (i, l.iter().enumerate().filter_map(|(j, c)| competencia_de_rotulo(c).map(|m| (j, m))).collect::<Vec<_>>())).find(|(_, v)| v.len() >= 3) {
            let rot = ls[i].iter().position(|c| !c.is_empty() && competencia_de_rotulo(c).is_none()).unwrap_or(0);
            tabelas.push(Tabela {
                aba: aba.nome.clone(),
                formato: "matriz_mensal".into(),
                primeira_linha: i + 2,
                empresa: (com_dados.len() > 1).then(|| aba.nome.clone()),
                coluna_rotulo: Some(letra(rot + 1)),
                colunas_meses: cols.into_iter().map(|(j, m)| ColunaMes { coluna: letra(j + 1), competencia: m }).collect(),
                ignorar_linhas: vec!["total".into(), "subtotal".into(), "resultado".into(), "lucro".into(), "saldo".into()],
                matriz_tipo_pela_conta: true,
                ..Default::default()
            });
            continue;
        }
        // cabeçalho: linha (até a 30ª) com mais palavras conhecidas
        let conhecidas = [
            "data", "dt", "vencimento", "historico", "descricao", "valor", "entrada", "saida", "entrou", "saiu", "credito", "debito", "categoria", "conta", "cliente", "fornecedor",
            "situacao", "status", "tipo", "c d", "d c", "favorecido", "pagamento", "lancamento", "natureza", "dia",
        ];
        let pontua = |l: &Vec<String>| l.iter().filter(|c| tem_palavra(&normalizar_texto(c), &conhecidas)).count();
        let Some((cab, _)) = ls.iter().take(30).enumerate().map(|(i, l)| (i, pontua(l))).filter(|(_, p)| *p >= 2).max_by_key(|(i, p)| (*p, usize::MAX - i)) else { continue };
        let h: Vec<String> = ls[cab].iter().map(|c| normalizar_texto(c)).collect();
        let achar = |chaves: &[&str], usadas: &[usize]| h.iter().enumerate().position(|(j, x)| !usadas.contains(&j) && !x.is_empty() && tem_palavra(x, chaves));
        let mut usadas = Vec::new();
        let mut t = Tabela {
            aba: aba.nome.clone(),
            formato: "lancamentos".into(),
            primeira_linha: cab + 2,
            empresa: (com_dados.len() > 1).then(|| aba.nome.clone()),
            ignorar_linhas: vec!["total".into(), "subtotal".into(), "saldo anterior".into(), "saldo final".into(), "soma".into()],
            ..Default::default()
        };
        let marca = |c: Option<usize>, usadas: &mut Vec<usize>| -> Option<String> {
            let c = c?;
            usadas.push(c);
            Some(letra(c + 1))
        };
        t.coluna_vencimento = marca(achar(&["vencimento", "venc"], &usadas), &mut usadas);
        t.coluna_pagamento = marca(achar(&["data pagamento", "pago em", "data baixa", "baixa"], &usadas), &mut usadas);
        t.coluna_data = marca(
            achar(&["data", "dt", "competencia", "emissao", "dia"], &usadas).or_else(|| (0..h.len()).find(|j| !usadas.contains(j) && perfil(ls, cab + 1, *j).datas > 0)),
            &mut usadas,
        );
        t.coluna_tipo = marca(achar(&["c d", "d c", "tipo", "natureza", "operacao"], &usadas), &mut usadas);
        t.coluna_status = marca(achar(&["situacao", "status"], &usadas), &mut usadas);
        // "Entrou" e "Saiu" valem como entrada e saída (muita gente escreve assim no livro caixa)
        t.coluna_entrada = marca(achar(&["entrada", "entradas", "entrou", "credito", "creditos", "recebimento"], &usadas), &mut usadas);
        t.coluna_saida = marca(achar(&["saida", "saidas", "saiu", "debito", "debitos"], &usadas), &mut usadas);
        t.coluna_categoria = marca(achar(&["categoria", "plano", "classificacao", "conta"], &usadas), &mut usadas);
        t.coluna_contraparte = marca(achar(&["cliente", "fornecedor", "favorecido", "contraparte", "pagador"], &usadas), &mut usadas);
        t.coluna_descricao = marca(achar(&["historico", "descricao", "descr", "memo", "lancamento", "observacao"], &usadas), &mut usadas);
        // sem coluna de data: contas a pagar/receber trazem só o vencimento (vira a competência)
        if t.coluna_data.is_none() {
            t.coluna_data = t.coluna_vencimento.take();
        }
        if t.coluna_entrada.is_none() || t.coluna_saida.is_none() {
            t.coluna_entrada = None;
            t.coluna_saida = None;
            t.coluna_valor = marca(
                achar(&["valor", "montante", "quantia"], &usadas)
                    .or_else(|| (0..h.len()).filter(|j| !usadas.contains(j)).max_by_key(|j| perfil(ls, cab + 1, *j).numeros)),
                &mut usadas,
            );
        }
        t.sinal = if t.coluna_entrada.is_some() {
            "entrada_saida".into()
        } else if t.coluna_tipo.is_some() {
            t.valores_receita = ["c", "credito", "entrada", "receita", "r", "e", "recebimento"].map(String::from).to_vec();
            t.valores_despesa = ["d", "debito", "saida", "despesa", "s", "p", "pagamento"].map(String::from).to_vec();
            "coluna_tipo".into()
        } else if let Some(tipo) = tipo_pelo_nome_da_aba(&aba.nome) {
            // "A receber" / "A pagar": a aba diz o tipo; os valores vêm todos positivos
            tipo.into()
        } else {
            "sinal".into()
        };
        if t.coluna_status.is_some() {
            t.status_cancelado = ["cancelado", "cancelada", "estornado", "estornada"].map(String::from).to_vec();
            t.status_aberto = ["em aberto", "aberto", "a pagar", "a receber", "pendente", "vencido"].map(String::from).to_vec();
        }
        tabelas.push(t);
    }
    // abas "A receber" e "A pagar" são da mesma empresa, não duas empresas
    let abas_sao_tipos = com_dados.len() > 1 && com_dados.iter().all(|x| tipo_pelo_nome_da_aba(&x.nome).is_some());
    if abas_sao_tipos {
        for t in tabelas.iter_mut() {
            t.empresa = None;
        }
    }
    let empresa = (com_dados.len() <= 1 || abas_sao_tipos).then(|| {
        com_dados.first().and_then(|aba| nome_no_titulo(&aba.linhas)).unwrap_or_else(|| nome_do_arquivo(&a.nome))
    });
    Mapeamento { empresa, tabelas }
}

/// "A receber", "Receitas", "Entradas" → receita; "A pagar", "Despesas", "Saídas" → despesa.
fn tipo_pelo_nome_da_aba(nome: &str) -> Option<&'static str> {
    let n = normalizar_texto(nome);
    let tem = |ks: &[&str]| ks.iter().any(|k| n == *k || n.starts_with(&format!("{k} ")) || n.ends_with(&format!(" {k}")));
    if tem(&["a receber", "receber", "receitas", "entradas", "recebimentos", "contas a receber"]) {
        Some("receita")
    } else if tem(&["a pagar", "pagar", "despesas", "saidas", "pagamentos", "contas a pagar"]) {
        Some("despesa")
    } else {
        None
    }
}

/// Nome da empresa escrito no topo da planilha ("Extrato - Padaria Pão LTDA", "Empresa: X ME").
fn nome_no_titulo(linhas: &[Vec<String>]) -> Option<String> {
    const SUFIXOS: [&str; 8] = ["ltda", "me", "mei", "epp", "eireli", "s a", "sa", "slu"];
    for l in linhas.iter().take(6) {
        for c in l.iter().filter(|c| !c.trim().is_empty()) {
            let n = normalizar_texto(c);
            let rotulado = ["empresa", "razao social", "cliente"].iter().find_map(|r| {
                let t = c.trim();
                let i = normalizar_texto(t).find(r)?;
                (i == 0).then(|| t.split_once(':').map(|(_, v)| v.trim().to_string())).flatten()
            });
            if let Some(v) = rotulado.filter(|v| !v.is_empty()) {
                return Some(v);
            }
            if let Some(v) = nome_ao_lado_do_assunto(c.trim()) {
                return Some(v);
            }
            if n.split(' ').next_back().is_some_and(|ult| SUFIXOS.contains(&ult)) || n.ends_with(" s a") {
                let t = c.trim();
                let v = t.rsplit_once(" - ").or_else(|| t.rsplit_once(" – ")).map(|(_, v)| v).unwrap_or(t);
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// "Studio X — contas a receber" / "Relatório financeiro - Academia Y": o assunto de um
/// lado do travessão, o nome do outro.
fn nome_ao_lado_do_assunto(t: &str) -> Option<String> {
    const ASSUNTOS: [&str; 14] = [
        "extrato", "contas a", "movimentacao", "movimento", "livro caixa", "controle de caixa", "fluxo de caixa", "relatorio", "dre", "resumo", "lancamentos",
        "caixa", "financeiro", "demonstrativo",
    ];
    for sep in [" — ", " – ", " - "] {
        let Some((a, b)) = t.split_once(sep) else { continue };
        let assunto = |x: &str| {
            let n = normalizar_texto(x);
            ASSUNTOS.iter().any(|k| n.starts_with(k) || n.contains(&format!(" {k}")))
        };
        let (a, b) = (a.trim(), b.trim());
        if assunto(b) && !assunto(a) && a.len() >= 3 {
            return Some(a.to_string());
        }
        if assunto(a) && !assunto(b) && b.len() >= 3 {
            return Some(b.to_string());
        }
    }
    None
}

/// "padaria-pao_2026.xlsx" → "Padaria Pao 2026".
fn nome_do_arquivo(nome: &str) -> String {
    let base = nome.rsplit_once('.').map(|(n, _)| n).unwrap_or(nome);
    base.split(|c: char| c == '-' || c == '_' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut cs = p.chars();
            cs.next().map(|f| f.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod testes_dois_lados {
    use super::*;

    /// Média 12 da P8: "Juros" recebidos e pagos são contas diferentes; devolução em Vendas segue nas Vendas.
    #[test]
    fn conta_de_mesmo_nome_tem_um_grupo_em_cada_lado() {
        let csv = "Data;Categoria;Entrada;Saída\n03/11/2026;Vendas;1.000,00;\n04/11/2026;Vendas;;100,00\n05/11/2026;Juros;30,00;\n06/11/2026;Juros;;50,00\n";
        let a = ler("padaria.csv", csv.as_bytes()).unwrap();
        let l = aplicar(&a, &sugerir(&a)).unwrap();
        assert_eq!(l.linhas.len(), 4, "{l:?}");
        // com e sem a classificação da IA (que responde uma conta por nome)
        let ia = HashMap::from([
            ("Juros".to_string(), Classe { categoria: None, grupo: "despesas_financeiras".into(), tipo: "despesa".into() }),
            ("Vendas".to_string(), Classe { categoria: None, grupo: "receita_bruta".into(), tipo: "receita".into() }),
        ]);
        for classes in [HashMap::new(), ia] {
            let livro = &montar(&l, &classes, 1)[0].livro;
            let dre: HashMap<String, f64> = livro.dre_mes("2026-11").into_iter().collect();
            assert_eq!((dre.get("receitas_financeiras"), dre.get("despesas_financeiras"), dre.get("receita_bruta")), (Some(&30.0), Some(&50.0), Some(&900.0)), "{dre:?}");
        }
    }

    /// Defeito 4 da jornada: o lançamento sem conta numa planilha que tem a coluna de conta virava uma
    /// conta com o nome do histórico ("PIX enviado J Moreira"). Fica sem categoria, para o pedido ao cliente.
    #[test]
    fn linha_sem_conta_fica_sem_categoria() {
        let csv = "Data;Histórico;Conta;Entrada;Saída\n03/11/2026;Vendas da 1a quinzena;Vendas balcão;1.000,00;\n25/11/2026;PIX enviado J Moreira;;;640,00\n26/11/2026;Pix enviado J Moreira;;;10,00\n";
        let a = ler("padaria.csv", csv.as_bytes()).unwrap();
        let l = aplicar(&a, &sugerir(&a)).unwrap();
        assert_eq!(l.linhas.len(), 3, "{l:?}");
        assert!(l.chaves.iter().all(|c| c.chave == "Vendas balcão"), "a linha sem conta não é conta a classificar: {:?}", l.chaves);
        // nem a IA, se responder algo para a chave, transforma a linha sem conta em conta
        let ia = HashMap::from([(SEM_CONTA.to_string(), Classe { categoria: Some("PIX enviado".into()), grupo: "despesas_operacionais".into(), tipo: "despesa".into() })]);
        for classes in [HashMap::new(), ia] {
            let livro = &montar(&l, &classes, 1)[0].livro;
            let pix: Vec<_> = livro.lancamentos.iter().filter(|x| x.descricao.as_deref().is_some_and(|d| d.to_lowercase().starts_with("pix"))).collect();
            assert_eq!(pix.len(), 2);
            assert!(pix.iter().all(|x| x.categoria.is_none() && x.tipo == "despesa"), "{pix:?}");
            assert!(!livro.grupos.keys().any(|k| k.to_lowercase().contains("moreira")), "{:?}", livro.grupos);
            let dre: HashMap<String, f64> = livro.dre_mes("2026-11").into_iter().collect();
            assert_eq!(dre.get("nao_classificado_despesa"), Some(&650.0), "{dre:?}");
        }
        // planilha sem coluna de conta: a descrição continua sendo a conta (como antes)
        let csv = "Data;Histórico;Valor\n03/11/2026;Aluguel loja;-500,00\n";
        let a = ler("b.csv", csv.as_bytes()).unwrap();
        let l = aplicar(&a, &sugerir(&a)).unwrap();
        assert_eq!(l.chaves.len(), 1);
        assert!(montar(&l, &HashMap::new(), 1)[0].livro.lancamentos[0].categoria.is_some());
    }
}

#[cfg(test)]
mod testes_sugerir {
    #[test]
    fn impressao_e_da_estrutura_nao_dos_valores() {
        let out = "Extrato outubro 2026 - Padaria Pão LTDA\n\nData;Histórico;Valor (R$)\n03/10/2026;VENDAS;1.234,50\n05/10/2026;ALUGUEL;-3.500,00\n";
        let nov = "Extrato novembro 2026 - Padaria Pão LTDA\n\nData;Histórico;Valor (R$)\n04/11/2026;VENDAS PIX;5.600,10\n";
        let outro = "Data;Descrição;Entrada;Saída\n04/11/2026;VENDAS;5.600,10;\n";
        let i = |t: &str, n: &str| impressao(&ler(n, t.as_bytes()).unwrap());
        assert_eq!(i(out, "extrato_out.csv"), i(nov, "extrato nov (2).csv"));
        assert_ne!(i(out, "a.csv"), i(outro, "a.csv"));
    }

    use super::*;

    #[test]
    fn csv_com_titulo_e_extrato_com_sinal() {
        let csv = "Extrato conta corrente - Padaria Pão LTDA\n\nData;Histórico;Valor (R$)\n03/10/2026;VENDAS CARTAO DEBITO;1.234,50\n05/10/2026;PAG ALUGUEL OUTUBRO;-3.500,00\n04/11/2026;VENDAS PIX;5.600,10\n;SALDO FINAL;3.334,60\n";
        let a = ler("padaria-pao.csv", csv.as_bytes()).unwrap();
        assert_eq!(a.abas[0].linhas[1], vec!["Data", "Histórico", "Valor (R$)"]);
        let m = sugerir(&a);
        let l = aplicar(&a, &m).unwrap();
        assert_eq!(l.linhas.len(), 3, "o saldo final fica de fora: {:?}", l.descartes);
        assert_eq!(m.empresa.as_deref(), Some("Padaria Pão LTDA"));
        assert_eq!(chave_de(Some("PAG ALUGUEL OUTUBRO/2026"), None, false), chave_de(Some("Pag aluguel novembro"), None, false));
        assert_eq!(nome_do_arquivo("padaria-pao_2026.xlsx"), "Padaria Pao 2026");
        let ms = montar(&l, &HashMap::new(), 1);
        let r = ms[0].livro.resumo(Some("2026-10"), "2026-12-19");
        assert_eq!((r.receita, r.despesa), (1234.5, 3500.0));
    }

    #[test]
    fn rotulos_de_mes() {
        assert_eq!(competencia_de_rotulo("jan/26").as_deref(), Some("2026-01"));
        assert_eq!(competencia_de_rotulo("Novembro 2026").as_deref(), Some("2026-11"));
        assert_eq!(competencia_de_rotulo("03/2026").as_deref(), Some("2026-03"));
        assert_eq!(competencia_de_rotulo("Conta"), None);
    }

    #[test]
    fn proposta_para_livro_caixa() {
        let a = Arquivo {
            nome: "Loja.xlsx".into(),
            abas: vec![Aba {
                nome: "Caixa".into(),
                linhas: [
                    vec!["CONTROLE"],
                    vec![],
                    vec!["Data", "Histórico", "Categoria", "Entrada", "Saída", "Saldo"],
                    vec!["01/11/2026", "Vendas", "Vendas", "100", "", "100"],
                    vec!["02/11/2026", "Luz", "Energia", "", "40", "60"],
                    vec!["", "TOTAL", "", "100", "40", ""],
                ]
                .iter()
                .map(|l| l.iter().map(|c| c.to_string()).collect())
                .collect(),
            }],
        };
        let m = sugerir(&a);
        let t = &m.tabelas[0];
        assert_eq!((t.primeira_linha, t.coluna_data.as_deref(), t.coluna_entrada.as_deref(), t.coluna_saida.as_deref()), (4, Some("A"), Some("D"), Some("E")));
        assert_eq!(t.coluna_descricao.as_deref(), Some("B"));
        assert_eq!(t.coluna_categoria.as_deref(), Some("C"));
        let l = aplicar(&a, &m).unwrap();
        assert_eq!((l.linhas.len(), l.descartes.len()), (2, 1));
    }

    fn aba(linhas: Vec<Vec<&str>>) -> Arquivo {
        Arquivo { nome: "Caixa.xlsx".into(), abas: vec![Aba { nome: "Caixa".into(), linhas: linhas.iter().map(|l| l.iter().map(|c| c.to_string()).collect()).collect() }] }
    }

    #[test]
    fn entrou_e_saiu_sao_entrada_e_saida() {
        let a = aba(vec![
            vec!["Data", "Histórico", "Conta", "Entrou", "Saiu"],
            vec!["01/11/2026", "Vendas", "Vendas", "100", ""],
            vec!["02/11/2026", "Luz", "Luz", "", "40"],
        ]);
        let m = sugerir(&a);
        let t = &m.tabelas[0];
        assert_eq!((t.sinal.as_str(), t.coluna_entrada.as_deref(), t.coluna_saida.as_deref()), ("entrada_saida", Some("D"), Some("E")));
        let l = aplicar(&a, &m).unwrap();
        assert_eq!(l.linhas.iter().map(|x| x.tipo.as_deref()).collect::<Vec<_>>(), vec![Some("receita"), Some("despesa")]);
    }

    #[test]
    fn tudo_virou_entrada_e_suspeito() {
        let mut linhas = vec![vec!["Data", "Histórico", "Valor"]];
        let datas: Vec<String> = (1..=12).map(|d| format!("{d:02}/11/2026")).collect();
        for d in &datas {
            linhas.push(vec![d.as_str(), "Compra", "10"]);
        }
        let a = aba(linhas);
        let m = sugerir(&a);
        let l = aplicar(&a, &m).unwrap();
        let s = diagnosticar(&m, &l);
        assert!(s.iter().any(|x| x.tipo == "tudo_entrada"), "{s:?}");
        assert!(gravidade(&s) > 0);
    }
}

#[cfg(test)]
mod testes_cabecalho {
    use super::*;

    fn csv(linhas: &[&str]) -> Arquivo {
        Arquivo {
            nome: "caixa.csv".into(),
            abas: vec![Aba { nome: "caixa".into(), linhas: linhas.iter().map(|l| l.split(';').map(String::from).collect()).collect() }],
        }
    }

    #[test]
    fn mesma_conta_com_outra_caixa_ou_espaco_e_uma_conta_so() {
        let a = csv(&["Data;Histórico;Conta;Entrada;Saída", "05/11/2026;Moinho;farinha e insumos;;100,00", "23/11/2026;Ovos;Farinha e  Insumos ;;50,00"]);
        let l = aplicar(&a, &sugerir(&a)).unwrap();
        let contas: Vec<(&str, f64)> = l.chaves.iter().map(|c| (c.chave.as_str(), c.total)).collect();
        assert_eq!(contas, vec![("farinha e insumos", 150.0)]);
    }

    #[test]
    fn leitura_lembrada_de_arquivo_com_titulo_nao_pula_a_primeira_venda_do_arquivo_sem_titulo() {
        let com_titulo = csv(&["MERCEARIA EXEMPLO LTDA - caixa", "Data;Histórico;Conta;Entrada;Saída", "30/11/2026;Vendas balcao;Vendas;48.915,70;", "08/11/2026;Ceasa;Hortifruti;;12.801,90"]);
        let sem_titulo = csv(&["Data;Histórico;Conta;Entrada;Saída", "30/11/2026;Vendas balcao;Vendas;48.915,70;", "08/11/2026;Ceasa;Hortifruti;;12.801,90"]);
        assert_eq!(impressao(&com_titulo), impressao(&sem_titulo), "mesma estrutura");
        let lembrada = sugerir(&com_titulo);
        assert_eq!(lembrada.tabelas[0].primeira_linha, 3);
        // sem acertar: a venda some e nada avisa além do ponto para conferir
        let errada = aplicar(&sem_titulo, &lembrada).unwrap();
        assert_eq!(errada.linhas.len(), 1);
        assert_eq!(linhas_puladas(&sem_titulo, &lembrada).len(), 1, "linha pulada vira ponto para conferir");
        let mut m = lembrada.clone();
        let mudou = acertar_cabecalho(&sem_titulo, &mut m);
        assert_eq!(mudou.len(), 1, "{mudou:?}");
        assert_eq!(m.tabelas[0].primeira_linha, 2);
        let certa = aplicar(&sem_titulo, &m).unwrap();
        assert_eq!(certa.linhas.len(), 2);
        assert!(certa.linhas.iter().any(|l| l.centavos == 4891570));
        assert!(linhas_puladas(&sem_titulo, &m).is_empty());
        // o caminho inverso: leitura de arquivo sem título num arquivo com título não lê o cabeçalho como dado
        let mut m2 = sugerir(&sem_titulo);
        acertar_cabecalho(&com_titulo, &mut m2);
        assert_eq!(m2.tabelas[0].primeira_linha, 3);
        // o mesmo arquivo: nada muda
        let mut m3 = sugerir(&com_titulo);
        assert!(acertar_cabecalho(&com_titulo, &mut m3).is_empty());
    }
}

#[cfg(all(test, feature = "xlsx"))]
mod testes_tamanho {
    use std::io::Write;

    use super::*;

    /// Parte extra dentro do zip: nome e quem escreve o conteúdo.
    type Extra<'a> = (&'a str, &'a dyn Fn(&mut dyn Write));

    /// Um .xlsx mínimo com uma aba e as células numéricas dadas (linha e coluna a partir de 1),
    /// e partes extras dentro do zip.
    fn xlsx(celulas: &[(u32, usize)], extras: &[Extra]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let op = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut parte = |nome: &str, texto: &str| {
            z.start_file(nome, op).unwrap();
            z.write_all(texto.as_bytes()).unwrap();
        };
        parte("[Content_Types].xml", r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#);
        parte("_rels/.rels", r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#);
        parte("xl/workbook.xml", r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Caixa" sheetId="1" r:id="rId1"/></sheets></workbook>"#);
        parte("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#);
        let linhas: String = celulas.iter().map(|(l, c)| format!(r#"<row r="{l}"><c r="{}{l}"><v>{l}</v></c></row>"#, letra(*c))).collect();
        parte("xl/worksheets/sheet1.xml", &format!(r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{linhas}</sheetData></worksheet>"#));
        for (nome, escrever) in extras {
            z.start_file(*nome, op).unwrap();
            escrever(&mut z);
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn planilha_normal_continua_abrindo() {
        let a = ler("caixa.xlsx", &xlsx(&[(1, 1), (2, 1), (300, 40)], &[])).unwrap();
        assert_eq!(a.abas[0].linhas.len(), 300);
        assert_eq!(a.abas[0].linhas[299][39], "300");
    }

    #[test]
    fn duas_celulas_distantes_nao_montam_uma_grade_gigante() {
        // A1 e a linha 2.500 na coluna 2.001: a grade passa do teto
        let e = ler("caixa.xlsx", &xlsx(&[(1, 1), (2_500, 2_001)], &[])).unwrap_err();
        assert!(e.contains("grande demais"), "{e}");
        // a célula solta lá no fim também é barrada (a grade começa em A1)
        let e = ler("caixa.xlsx", &xlsx(&[(1_048_576, 16_384)], &[])).unwrap_err();
        assert!(e.contains("grande demais"), "{e}");
    }

    /// Um .ods mínimo com o `content.xml` dado (só a aba).
    fn ods(tabela: &str) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let guardado = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        z.start_file("mimetype", guardado).unwrap();
        z.write_all(b"application/vnd.oasis.opendocument.spreadsheet").unwrap();
        let normal = zip::write::SimpleFileOptions::default();
        z.start_file("META-INF/manifest.xml", normal).unwrap();
        z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#).unwrap();
        z.start_file("content.xml", normal).unwrap();
        write!(z, r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2"><office:body><office:spreadsheet><table:table table:name="Caixa">{tabela}</table:table></office:spreadsheet></office:body></office:document-content>"#).unwrap();
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn ods_com_repeticoes_gigantes_e_recusado() {
        let celula = r#"<table:table-cell office:value-type="float" office:value="1"><text:p>1</text:p></table:table-cell>"#;
        // o que o LibreOffice grava no fim de toda aba (repetições vazias) não conta
        let normal = format!(
            r#"<table:table-row>{celula}{celula}<table:table-cell table:number-columns-repeated="16382"/></table:table-row><table:table-row table:number-rows-repeated="1048575"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>"#
        );
        let a = ler("caixa.ods", &ods(&normal)).unwrap();
        assert_eq!(a.abas[0].linhas, vec![vec!["1".to_string(), "1".to_string()]]);
        // poucos bytes que pedem milhões de células com valor
        let bomba = r#"<table:table-row table:number-rows-repeated="6000"><table:table-cell table:number-columns-repeated="16384" office:value-type="float" office:value="1"/></table:table-row>"#;
        let bytes = ods(bomba);
        assert!(bytes.len() < 4096, "{}", bytes.len());
        assert!(conferir_tamanho(&bytes).is_err(), "barrado antes de abrir, sem montar a grade");
        let e = ler("caixa.ods", &bytes).unwrap_err();
        assert!(e.contains("grande demais") && e.contains("Caixa"), "{e}");
        // uma célula só, longe de A1, também
        let longe = r#"<table:table-row table:number-rows-repeated="5000"><table:table-cell table:number-columns-repeated="1000"/></table:table-row><table:table-row><table:table-cell table:number-columns-repeated="999"/><table:table-cell office:value-type="float" office:value="1"/></table:table-row>"#;
        assert!(ler("caixa.ods", &ods(longe)).unwrap_err().contains("grande demais"));
    }

    #[test]
    fn conteudo_descompactado_grande_e_recusado() {
        // poucos KB compactados que passam de 200 MB descompactados
        let zeros = |w: &mut dyn Write| {
            let bloco = vec![b' '; 1 << 20];
            for _ in 0..=MAX_DESCOMPACTADO / (1 << 20) {
                w.write_all(&bloco).unwrap();
            }
        };
        let bytes = xlsx(&[(1, 1)], &[("xl/media/espaco.xml", &zeros)]);
        assert!(bytes.len() < 2 * 1024 * 1024, "{}", bytes.len());
        let e = ler("caixa.xlsx", &bytes).unwrap_err();
        assert!(e.contains("grande demais") && e.contains("200 MB"), "{e}");
    }
}
