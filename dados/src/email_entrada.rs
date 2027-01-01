//! Extrato por e-mail encaminhado (demanda L5).
//!
//! Cada cliente tem um endereço de recebimento próprio, `extrato+<token>@<domínio>`. O token é
//! longo e aleatório (é ele que diz de quem é o extrato) e o escritório troca quando quiser. Um
//! serviço de entrada de e-mail, ou um script de IMAP, entrega a mensagem crua (MIME) na rota
//! pública, com um segredo compartilhado. Aqui ficam:
//! - a leitura do MIME, sem dependência nova (cabeçalhos dobrados, multipart, base64,
//!   quoted-printable, nomes RFC 2047 e RFC 2231, mensagem encaminhada como anexo);
//! - a triagem dos anexos: só OFX, CSV, XLSX e PDF, com o conteúdo batendo com a extensão;
//! - o endereço, os remetentes aprovados e o registro de cada mensagem.
//!
//! A importação de cada anexo é a mesma do envio pela tela (no backend). Remetente desconhecido,
//! ou mensagem que o provedor marcou com falha de SPF, DKIM ou DMARC, não importa nada: fica em
//! quarentena até o escritório aprovar.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

use base64::Engine;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

/// Corpo cru aceito na rota (o base64 dos anexos ocupa 4/3 do arquivo).
pub const MAX_MENSAGEM: usize = 40 * 1024 * 1024;
/// Cada anexo, já decodificado.
pub const MAX_ANEXO: usize = 10 * 1024 * 1024;
/// Anexos lidos por mensagem; os outros são recusados.
pub const MAX_ANEXOS: usize = 10;
const MAX_PARTES: usize = 100;
const MAX_PROFUNDIDADE: usize = 6;
/// XLSX é um .zip: o que ele diz ter por dentro não pode passar disto (bomba de compressão).
const MAX_XLSX_ABERTO: u64 = 80 * 1024 * 1024;
const MAX_XLSX_ITENS: usize = 2_000;
const MAX_NOME: usize = 150;

// ---------- leitura do MIME ----------

#[derive(Debug, Clone, Default)]
pub struct Mensagem {
    /// E-mail do `From`, em minúsculas.
    pub remetente: Option<String>,
    pub assunto: String,
    pub message_id: Option<String>,
    /// To, Cc, Delivered-To, X-Original-To e Envelope-To.
    pub destinatarios: Vec<String>,
    /// O provedor disse que SPF, DKIM ou DMARC falhou (`Authentication-Results`).
    pub autenticacao_falhou: Option<String>,
    pub anexos: Vec<Anexo>,
    /// Partes além dos limites de quantidade ou de profundidade (não lidas).
    pub partes_ignoradas: usize,
}

#[derive(Debug, Clone)]
pub struct Anexo {
    /// Nome como veio, já decodificado (pode ter caminho: a triagem recusa).
    pub nome: String,
    pub tipo_mime: String,
    /// Vazio quando `grande_demais`.
    pub bytes: Vec<u8>,
    pub tamanho: usize,
    pub grande_demais: bool,
}

fn separar(bruto: &[u8]) -> (&[u8], &[u8]) {
    let crlf = bruto.windows(4).position(|w| w == b"\r\n\r\n").map(|p| (p, p + 4));
    let lf = bruto.windows(2).position(|w| w == b"\n\n").map(|p| (p, p + 2));
    match (crlf, lf) {
        (Some(a), Some(b)) => {
            let (fim, corpo) = if a.0 <= b.0 { a } else { b };
            (&bruto[..fim], &bruto[corpo..])
        }
        (Some((fim, corpo)), None) | (None, Some((fim, corpo))) => (&bruto[..fim], &bruto[corpo..]),
        (None, None) => (bruto, &[]),
    }
}

/// Cabeçalhos (nome em minúsculas, valor), com as linhas dobradas juntadas.
fn cabecalhos(h: &[u8]) -> Vec<(String, String)> {
    let texto = String::from_utf8_lossy(h);
    let mut saida: Vec<(String, String)> = Vec::new();
    for linha in texto.split('\n') {
        let linha = linha.strip_suffix('\r').unwrap_or(linha);
        if linha.starts_with([' ', '\t']) {
            if let Some((_, v)) = saida.last_mut() {
                v.push(' ');
                v.push_str(linha.trim());
            }
        } else if let Some((n, v)) = linha.split_once(':') {
            saida.push((n.trim().to_lowercase(), v.trim().to_string()));
        }
    }
    saida
}

fn cab<'a>(cs: &'a [(String, String)], nome: &str) -> Option<&'a str> {
    cs.iter().find(|(n, _)| n == nome).map(|(_, v)| v.as_str())
}

/// Divide por `sep` fora de aspas.
fn dividir(v: &str, sep: char) -> Vec<String> {
    let (mut partes, mut atual, mut aspas, mut escape) = (Vec::new(), String::new(), false, false);
    for c in v.chars() {
        if escape {
            atual.push(c);
            escape = false;
        } else if c == '\\' && aspas {
            atual.push(c);
            escape = true;
        } else if c == '"' {
            aspas = !aspas;
            atual.push(c);
        } else if c == sep && !aspas {
            partes.push(std::mem::take(&mut atual));
        } else {
            atual.push(c);
        }
    }
    partes.push(atual);
    partes
}

fn desaspar(v: &str) -> String {
    let v = v.trim();
    match v.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        Some(dentro) => {
            let mut s = String::new();
            let mut escape = false;
            for c in dentro.chars() {
                if escape || c != '\\' {
                    s.push(c);
                    escape = false;
                } else {
                    escape = true;
                }
            }
            s
        }
        None => v.to_string(),
    }
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

fn porcento(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut saida = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (b.get(i + 1).and_then(|x| hex(*x)), b.get(i + 2).and_then(|x| hex(*x)))
        {
            saida.push(h * 16 + l);
            i += 3;
            continue;
        }
        saida.push(b[i]);
        i += 1;
    }
    saida
}

/// Texto no conjunto de caracteres dado: UTF-8 ou Latin-1 (o resto vira UTF-8 com troca).
fn no_charset(charset: Option<&str>, bytes: &[u8]) -> String {
    let cs = charset.unwrap_or("utf-8").trim().to_lowercase();
    let cs = cs.split('*').next().unwrap_or("");
    if matches!(cs, "iso-8859-1" | "latin1" | "iso8859-1" | "windows-1252" | "cp1252" | "iso-8859-15") {
        bytes.iter().map(|b| *b as char).collect()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Valor principal (minúsculo) e parâmetros de um cabeçalho como `Content-Type`, com os
/// parâmetros RFC 2231 (`filename*=utf-8''...` e continuações `*0`, `*1`).
fn parametros(v: &str) -> (String, HashMap<String, String>) {
    let partes = dividir(v, ';');
    let principal = partes.first().map(|p| p.trim().to_lowercase()).unwrap_or_default();
    let mut simples = HashMap::new();
    let mut pedacos: BTreeMap<String, BTreeMap<usize, (bool, String)>> = BTreeMap::new();
    for p in partes.iter().skip(1).take(50) {
        let Some((k, val)) = p.split_once('=') else { continue };
        let k = k.trim().to_lowercase();
        let val = desaspar(val);
        let (nome, indice, codificado) = match k.strip_suffix('*') {
            Some(base) => match base.rsplit_once('*').and_then(|(n, i)| i.parse::<usize>().ok().map(|i| (n.to_string(), i))) {
                Some((n, i)) => (n, Some(i), true),
                None => (base.to_string(), Some(0), true),
            },
            None => match k.rsplit_once('*').and_then(|(n, i)| i.parse::<usize>().ok().map(|i| (n.to_string(), i))) {
                Some((n, i)) => (n, Some(i), false),
                None => (k.clone(), None, false),
            },
        };
        match indice {
            Some(i) => {
                pedacos.entry(nome).or_default().insert(i, (codificado, val));
            }
            None => {
                simples.insert(nome, val);
            }
        }
    }
    for (nome, ps) in pedacos {
        let mut bytes = Vec::new();
        let mut charset = None;
        for (i, (codificado, val)) in ps {
            if !codificado {
                bytes.extend_from_slice(val.as_bytes());
                continue;
            }
            let mut s = val.as_str();
            if i == 0
                && let Some((cs, resto)) = s.split_once('\'')
                && let Some((_, resto)) = resto.split_once('\'')
            {
                charset = Some(cs.to_string());
                s = resto;
            }
            bytes.extend(porcento(s));
        }
        simples.insert(nome, no_charset(charset.as_deref(), &bytes));
    }
    (principal, simples)
}

fn base64_tolerante(texto: &[u8]) -> Vec<u8> {
    let limpo: Vec<u8> = texto.iter().copied().filter(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/').collect();
    let motor = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::GeneralPurposeConfig::new()
            .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    // um caractere sobrando no fim não forma byte: sai
    let n = limpo.len() - limpo.len() % 4 + if limpo.len() % 4 >= 2 { limpo.len() % 4 } else { 0 };
    motor.decode(&limpo[..n]).unwrap_or_default()
}

fn quoted_printable(entrada: &[u8], sublinhado_e_espaco: bool) -> Vec<u8> {
    let mut s = Vec::with_capacity(entrada.len());
    let mut i = 0;
    while i < entrada.len() {
        let b = entrada[i];
        if b == b'=' {
            if entrada.get(i + 1) == Some(&b'\r') && entrada.get(i + 2) == Some(&b'\n') {
                i += 3;
                continue;
            }
            if entrada.get(i + 1) == Some(&b'\n') {
                i += 2;
                continue;
            }
            if let (Some(h), Some(l)) = (entrada.get(i + 1).and_then(|x| hex(*x)), entrada.get(i + 2).and_then(|x| hex(*x))) {
                s.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        s.push(if sublinhado_e_espaco && b == b'_' { b' ' } else { b });
        i += 1;
    }
    s
}

/// Palavras codificadas RFC 2047 (`=?utf-8?B?...?=`) no assunto e no nome do anexo.
pub fn palavras_codificadas(s: &str) -> String {
    let mut saida = String::new();
    let mut resto = s;
    let mut anterior_codificada = false;
    while let Some(i) = resto.find("=?") {
        let antes = &resto[..i];
        let depois = &resto[i + 2..];
        let lida = (|| {
            let (cs, r) = depois.split_once('?')?;
            let (cod, r) = r.split_once('?')?;
            let fim = r.find("?=")?;
            Some((cs, cod, &r[..fim], &r[fim + 2..]))
        })();
        match lida {
            Some((cs, cod, txt, r)) if cod.eq_ignore_ascii_case("b") || cod.eq_ignore_ascii_case("q") => {
                // espaço entre duas palavras codificadas não conta (RFC 2047, 6.2)
                if !(anterior_codificada && antes.trim().is_empty()) {
                    saida.push_str(antes);
                }
                let bytes = if cod.eq_ignore_ascii_case("b") { base64_tolerante(txt.as_bytes()) } else { quoted_printable(txt.as_bytes(), true) };
                saida.push_str(&no_charset(Some(cs), &bytes));
                resto = r;
                anterior_codificada = true;
            }
            _ => {
                saida.push_str(antes);
                saida.push_str("=?");
                resto = depois;
                anterior_codificada = false;
            }
        }
    }
    saida.push_str(resto);
    saida
}

/// Endereços de e-mail de um cabeçalho (`"Ana" <ana@x.com>, b@y.com`), em minúsculas.
pub fn enderecos(v: &str) -> Vec<String> {
    dividir(v, ',')
        .into_iter()
        .flat_map(|p| dividir(&p, ';'))
        .filter_map(|p| {
            let e = match (p.rfind('<'), p.rfind('>')) {
                (Some(a), Some(b)) if a < b => p[a + 1..b].to_string(),
                _ => p.split_whitespace().find(|x| x.contains('@')).unwrap_or("").to_string(),
            };
            let e = e.trim().trim_matches(|c| c == '"' || c == '\'').to_lowercase();
            (e.contains('@') && !e.contains(char::is_whitespace) && e.len() <= 254).then_some(e)
        })
        .collect()
}

fn decodificar(codificacao: &str, corpo: &[u8]) -> Vec<u8> {
    match codificacao {
        "base64" => base64_tolerante(corpo),
        "quoted-printable" => quoted_printable(corpo, false),
        _ => corpo.to_vec(),
    }
}

/// Partes de um corpo multipart. Uma linha `--fronteira` abre parte; `--fronteira--` fecha.
fn partes_multipart<'a>(corpo: &'a [u8], fronteira: &str) -> Vec<&'a [u8]> {
    let delim = format!("--{fronteira}");
    let mut partes = Vec::new();
    let mut inicio: Option<usize> = None;
    let mut pos = 0;
    while pos < corpo.len() {
        let fim_linha = corpo[pos..].iter().position(|&b| b == b'\n').map(|p| pos + p).unwrap_or(corpo.len());
        let linha = &corpo[pos..fim_linha];
        let linha = linha.strip_suffix(b"\r").unwrap_or(linha);
        if let Some(resto) = linha.strip_prefix(delim.as_bytes()) {
            let ultima = resto.starts_with(b"--");
            if ultima || resto.iter().all(|b| b.is_ascii_whitespace()) {
                if let Some(ini) = inicio {
                    // a quebra de linha antes da fronteira é dela, não da parte
                    let mut f = pos;
                    if f > ini && corpo[f - 1] == b'\n' {
                        f -= 1;
                        if f > ini && corpo[f - 1] == b'\r' {
                            f -= 1;
                        }
                    }
                    partes.push(&corpo[ini..f]);
                    if partes.len() >= MAX_PARTES {
                        return partes;
                    }
                }
                if ultima {
                    return partes;
                }
                inicio = Some((fim_linha + 1).min(corpo.len()));
            }
        }
        pos = fim_linha + 1;
    }
    if let Some(ini) = inicio.filter(|i| *i < corpo.len()) {
        partes.push(&corpo[ini..]);
    }
    partes
}

fn percorrer(bruto: &[u8], prof: usize, m: &mut Mensagem, lidas: &mut usize) {
    if prof > MAX_PROFUNDIDADE || *lidas >= MAX_PARTES {
        m.partes_ignoradas += 1;
        return;
    }
    *lidas += 1;
    let (h, corpo) = separar(bruto);
    let cs = cabecalhos(h);
    let (tipo, params) = cab(&cs, "content-type").map(parametros).unwrap_or_else(|| ("text/plain".into(), HashMap::new()));
    let codificacao = cab(&cs, "content-transfer-encoding").unwrap_or("7bit").trim().to_lowercase();
    if tipo.starts_with("multipart/") {
        if let Some(f) = params.get("boundary").filter(|f| !f.is_empty()) {
            for p in partes_multipart(corpo, f) {
                percorrer(p, prof + 1, m, lidas);
            }
        }
        return;
    }
    let (disposicao, dparams) = cab(&cs, "content-disposition").map(parametros).unwrap_or_default();
    let nome = dparams.get("filename").or_else(|| params.get("name")).map(|n| palavras_codificadas(n));
    // mensagem encaminhada "como anexo": os anexos dela também valem
    if tipo == "message/rfc822" && nome.is_none() {
        percorrer(&decodificar(&codificacao, corpo), prof + 1, m, lidas);
        return;
    }
    if disposicao != "attachment" && nome.is_none() {
        return; // o texto da mensagem
    }
    let nome = nome.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "anexo-sem-nome".into());
    // grande demais nem é decodificado: o base64 ocupa 4/3, mais as quebras de linha
    let estimado = if codificacao == "base64" { corpo.len() / 4 * 3 } else { corpo.len() };
    if estimado > MAX_ANEXO + MAX_ANEXO / 20 {
        m.anexos.push(Anexo { nome, tipo_mime: tipo, bytes: Vec::new(), tamanho: estimado, grande_demais: true });
        return;
    }
    let bytes = decodificar(&codificacao, corpo);
    let grande = bytes.len() > MAX_ANEXO;
    m.anexos.push(Anexo { nome, tipo_mime: tipo, tamanho: bytes.len(), bytes: if grande { Vec::new() } else { bytes }, grande_demais: grande });
}

fn cortar(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Lê a mensagem crua: remetente, assunto, destinatários e os anexos (até os limites).
pub fn ler_mensagem(bruto: &[u8]) -> Mensagem {
    let (h, _) = separar(bruto);
    let cs = cabecalhos(h);
    let mut m = Mensagem {
        remetente: cab(&cs, "from").and_then(|v| enderecos(v).into_iter().next()),
        assunto: cortar(palavras_codificadas(cab(&cs, "subject").unwrap_or("")).trim(), 200),
        message_id: cab(&cs, "message-id").map(|v| cortar(v.trim().trim_start_matches('<').trim_end_matches('>'), 250)).filter(|v| !v.is_empty()),
        ..Default::default()
    };
    for (n, v) in &cs {
        if matches!(n.as_str(), "to" | "cc" | "delivered-to" | "x-original-to" | "envelope-to") {
            m.destinatarios.extend(enderecos(v));
        }
        if n == "authentication-results" {
            let v = v.to_lowercase();
            if let Some(f) = ["dmarc=fail", "dkim=fail", "spf=fail"].into_iter().find(|f| v.contains(f)) {
                m.autenticacao_falhou.get_or_insert_with(|| f.to_string());
            }
        }
    }
    let mut lidas = 0;
    percorrer(bruto, 0, &mut m, &mut lidas);
    m
}

// ---------- triagem dos anexos ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TipoAnexo {
    Ofx,
    Csv,
    Xlsx,
    Pdf,
}

impl TipoAnexo {
    pub fn extensao(self) -> &'static str {
        match self {
            TipoAnexo::Ofx => "ofx",
            TipoAnexo::Csv => "csv",
            TipoAnexo::Xlsx => "xlsx",
            TipoAnexo::Pdf => "pdf",
        }
    }
}

/// O que o começo do arquivo diz que ele é, quando é um formato binário conhecido.
fn assinatura(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06") || b.starts_with(b"PK\x07\x08") {
        Some("um arquivo compactado (.zip)")
    } else if b.starts_with(b"%PDF") {
        Some("um PDF")
    } else if b.starts_with(b"MZ") || b.starts_with(b"\x7fELF") || b.starts_with(b"\xcf\xfa\xed\xfe") {
        Some("um programa executável")
    } else if b.starts_with(b"Rar!") || b.starts_with(b"7z\xbc\xaf") || b.starts_with(b"\x1f\x8b") {
        Some("um arquivo compactado")
    } else if b.starts_with(b"\xd0\xcf\x11\xe0") {
        Some("um documento antigo do Office (.xls ou .doc)")
    } else {
        None
    }
}

/// Texto: sem byte zero no começo (UTF-16 com BOM é aceito: o leitor do CSV decodifica).
fn parece_texto(b: &[u8]) -> bool {
    b.starts_with(b"\xff\xfe") || b.starts_with(b"\xfe\xff") || !b[..b.len().min(64 * 1024)].contains(&0)
}

/// Nome seguro e tipo do anexo, ou o motivo da recusa (em português, para a tela e a auditoria).
pub fn triar(nome: &str, bytes: &[u8]) -> Result<(String, TipoAnexo), String> {
    let nome = nome.trim();
    if nome.contains(['/', '\\']) || nome.contains("..") || nome.chars().any(char::is_control) {
        return Err("nome de arquivo com caminho (../, / ou \\) ou caractere de controle".into());
    }
    if nome.chars().count() > MAX_NOME {
        return Err(format!("nome de arquivo com mais de {MAX_NOME} caracteres"));
    }
    if nome.starts_with('.') {
        return Err("nome de arquivo oculto (começa com ponto)".into());
    }
    let ext = nome.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let tipo = match ext.as_str() {
        "ofx" => TipoAnexo::Ofx,
        "csv" => TipoAnexo::Csv,
        "xlsx" => TipoAnexo::Xlsx,
        "pdf" => TipoAnexo::Pdf,
        "" => return Err("arquivo sem extensão: só OFX, CSV, XLSX e PDF".into()),
        e => return Err(format!("tipo .{e} não aceito: só OFX, CSV, XLSX e PDF")),
    };
    if bytes.is_empty() {
        return Err("arquivo vazio".into());
    }
    if bytes.len() > MAX_ANEXO {
        return Err(format!("maior que {} MB", MAX_ANEXO / 1024 / 1024));
    }
    let sig = assinatura(bytes);
    match tipo {
        TipoAnexo::Pdf if !bytes.starts_with(b"%PDF-") => return Err(format!("diz ser PDF, mas o conteúdo é {}", sig.unwrap_or("outra coisa"))),
        TipoAnexo::Xlsx => conferir_xlsx(bytes, MAX_XLSX_ABERTO)?,
        TipoAnexo::Ofx | TipoAnexo::Csv => {
            if let Some(s) = sig {
                return Err(format!("diz ser .{ext}, mas o conteúdo é {s}"));
            }
            if !parece_texto(bytes) {
                return Err(format!("diz ser .{ext}, mas o conteúdo não é texto"));
            }
            if tipo == TipoAnexo::Ofx {
                let inicio = String::from_utf8_lossy(&bytes[..bytes.len().min(64 * 1024)]).to_uppercase();
                if !inicio.contains("<OFX") && !inicio.contains("OFXHEADER") {
                    return Err("diz ser OFX, mas não tem o cabeçalho do OFX".into());
                }
            }
        }
        TipoAnexo::Pdf => {}
    }
    Ok((nome.to_string(), tipo))
}

/// XLSX de verdade: um .zip com a pasta de trabalho dentro, sem caminho estranho e sem bomba de
/// compressão (o tamanho aberto declarado tem limite).
fn conferir_xlsx(bytes: &[u8], limite: u64) -> Result<(), String> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return Err(format!("diz ser XLSX, mas o conteúdo é {}", assinatura(bytes).unwrap_or("outra coisa")));
    }
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "XLSX corrompido (o .zip não abre)".to_string())?;
    if z.len() > MAX_XLSX_ITENS {
        return Err("XLSX com itens demais por dentro".into());
    }
    let (mut aberto, mut tipos, mut pasta) = (0u64, false, false);
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|_| "XLSX corrompido".to_string())?;
        let nome = f.name().map_err(|_| "XLSX com nome inválido por dentro".to_string())?.to_string();
        if nome.contains("..") || nome.starts_with('/') || nome.contains('\\') {
            return Err("XLSX com caminho estranho por dentro (../)".into());
        }
        aberto = aberto.saturating_add(f.size());
        tipos |= nome == "[Content_Types].xml";
        pasta |= nome == "xl/workbook.xml";
    }
    if aberto > limite {
        return Err(format!("XLSX que abre em mais de {} MB (possível bomba de compressão)", limite / 1024 / 1024));
    }
    if !tipos || !pasta {
        return Err("diz ser XLSX, mas é um .zip sem planilha dentro".into());
    }
    Ok(())
}

/// O token do endereço `extrato+<token>@domínio` (só o formato; quem é o cliente, o banco diz).
pub fn token_do_endereco(endereco: &str) -> Option<String> {
    let (local, _) = endereco.trim().rsplit_once('@')?;
    let local = local.to_lowercase();
    let token = local.strip_prefix("extrato+")?;
    (token.len() == TAMANHO_TOKEN && token.bytes().all(|b| b.is_ascii_hexdigit())).then(|| token.to_string())
}

const TAMANHO_TOKEN: usize = 40;

fn token_novo() -> String {
    use chacha20poly1305::aead::rand_core::RngCore;
    let mut b = [0u8; TAMANHO_TOKEN / 2];
    chacha20poly1305::aead::OsRng.fill_bytes(&mut b);
    hex::encode(b)
}

/// O endereço completo, com o domínio configurado.
pub fn endereco(token: &str, dominio: &str) -> String {
    format!("extrato+{token}@{dominio}")
}

// ---------- banco ----------

/// O token do cliente (cria na primeira vez).
pub async fn token_do_cliente(pool: &SqlitePool, cliente_id: i64) -> Result<String, sqlx::Error> {
    if let Some(t) = sqlx::query_scalar("SELECT token FROM email_entrada_enderecos WHERE cliente_id = ?").bind(cliente_id).fetch_optional(pool).await? {
        return Ok(t);
    }
    sqlx::query_scalar("INSERT INTO email_entrada_enderecos (cliente_id, token) VALUES (?, ?) ON CONFLICT (cliente_id) DO UPDATE SET token = token RETURNING token")
        .bind(cliente_id)
        .bind(token_novo())
        .fetch_one(pool)
        .await
}

/// Troca o endereço: o antigo deixa de receber na hora.
pub async fn trocar_token(pool: &SqlitePool, cliente_id: i64) -> Result<String, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO email_entrada_enderecos (cliente_id, token) VALUES (?, ?)
         ON CONFLICT (cliente_id) DO UPDATE SET token = excluded.token, criado_em = datetime('now') RETURNING token",
    )
    .bind(cliente_id)
    .bind(token_novo())
    .fetch_one(pool)
    .await
}

/// (cliente, escritório) dono do token.
pub async fn cliente_do_token(pool: &SqlitePool, token: &str) -> Result<Option<(i64, i64)>, sqlx::Error> {
    sqlx::query_as("SELECT c.id, c.escritorio_id FROM email_entrada_enderecos e JOIN clientes c ON c.id = e.cliente_id WHERE e.token = ? AND c.escritorio_id IS NOT NULL")
        .bind(token.to_lowercase())
        .fetch_optional(pool)
        .await
}

/// Conhecido: aprovado pelo escritório para este cliente, alguém ativo da equipe do escritório ou o
/// acesso de cliente desta empresa.
pub async fn remetente_conhecido(pool: &SqlitePool, cliente_id: i64, escritorio_id: i64, email: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM email_entrada_remetentes WHERE cliente_id = ?1 AND email = ?3)
             OR EXISTS (SELECT 1 FROM usuarios WHERE email = ?3 AND ativo = 1 AND escritorio_id = ?2 AND (papel <> 'cliente' OR cliente_id = ?1))",
    )
    .bind(cliente_id)
    .bind(escritorio_id)
    .bind(email)
    .fetch_one(pool)
    .await
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Remetente {
    pub id: i64,
    pub email: String,
    pub aprovado_por: Option<String>,
    pub criado_em: String,
}

pub async fn remetentes(pool: &SqlitePool, cliente_id: i64) -> Result<Vec<Remetente>, sqlx::Error> {
    sqlx::query_as("SELECT id, email, aprovado_por, criado_em FROM email_entrada_remetentes WHERE cliente_id = ? ORDER BY email").bind(cliente_id).fetch_all(pool).await
}

pub async fn aprovar_remetente(pool: &SqlitePool, cliente_id: i64, email: &str, por: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO email_entrada_remetentes (cliente_id, email, aprovado_por) VALUES (?, ?, ?) ON CONFLICT (cliente_id, email) DO NOTHING")
        .bind(cliente_id)
        .bind(email.trim().to_lowercase())
        .bind(por)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn remover_remetente(pool: &SqlitePool, cliente_id: i64, id: i64) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM email_entrada_remetentes WHERE id = ? AND cliente_id = ?").bind(id).bind(cliente_id).execute(pool).await?.rows_affected() > 0)
}

/// Um anexo e o que aconteceu com ele.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnexoRegistrado {
    pub nome: String,
    pub tipo: Option<TipoAnexo>,
    pub tamanho: usize,
    pub sha256: Option<String>,
    /// arquivo guardado (`arquivos_enviados`)
    pub arquivo_id: Option<i64>,
    /// recusado | aguardando (quarentena) | importado | em_revisao | pendencia | repetido | erro | descartado
    pub situacao: String,
    pub motivo: Option<String>,
    pub ingestao_id: Option<i64>,
    pub importacao_id: Option<i64>,
    pub checklist_item_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MensagemRegistrada {
    pub id: i64,
    pub remetente: Option<String>,
    pub assunto: Option<String>,
    /// importada | quarentena | aprovada | recusada | sem_anexo
    pub situacao: String,
    pub motivo: Option<String>,
    pub anexos: Vec<AnexoRegistrado>,
    pub recebida_em: String,
    pub decidida_por: Option<String>,
    pub decidida_em: Option<String>,
}

type LinhaMensagem = (i64, Option<String>, Option<String>, String, Option<String>, String, String, Option<String>, Option<String>);

fn de_linha(r: LinhaMensagem) -> MensagemRegistrada {
    MensagemRegistrada {
        id: r.0,
        remetente: r.1,
        assunto: r.2,
        situacao: r.3,
        motivo: r.4,
        anexos: serde_json::from_str(&r.5).unwrap_or_default(),
        recebida_em: r.6,
        decidida_por: r.7,
        decidida_em: r.8,
    }
}

const COLUNAS: &str = "id, remetente, assunto, situacao, motivo, anexos, recebida_em, decidida_por, decidida_em";

/// Mensagem já recebida com o mesmo Message-ID (o provedor reenviou): devolve o id.
pub async fn ja_recebida(pool: &SqlitePool, cliente_id: i64, message_id: &str) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM email_entrada_mensagens WHERE cliente_id = ? AND message_id = ?").bind(cliente_id).bind(message_id).fetch_optional(pool).await
}

/// Mesmo arquivo (sha256) que já entrou neste cliente por e-mail.
pub async fn arquivo_ja_recebido(pool: &SqlitePool, cliente_id: i64, sha: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM email_entrada_mensagens m, json_each(m.anexos) a
          WHERE m.cliente_id = ? AND json_extract(a.value, '$.sha256') = ?
            AND json_extract(a.value, '$.situacao') IN ('importado', 'em_revisao', 'pendencia'))",
    )
    .bind(cliente_id)
    .bind(sha)
    .fetch_one(pool)
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn registrar(
    pool: &SqlitePool,
    cliente_id: i64,
    remetente: Option<&str>,
    assunto: &str,
    message_id: Option<&str>,
    situacao: &str,
    motivo: Option<&str>,
    anexos: &[AnexoRegistrado],
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO email_entrada_mensagens (cliente_id, remetente, assunto, message_id, situacao, motivo, anexos) VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(cliente_id)
    .bind(remetente)
    .bind(assunto)
    .bind(message_id)
    .bind(situacao)
    .bind(motivo)
    .bind(serde_json::to_string(anexos).unwrap_or_else(|_| "[]".into()))
    .fetch_one(pool)
    .await
}

/// Grava a decisão do escritório e o novo estado dos anexos.
pub async fn decidir(pool: &SqlitePool, cliente_id: i64, id: i64, situacao: &str, anexos: &[AnexoRegistrado], por: &str) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "UPDATE email_entrada_mensagens SET situacao = ?, anexos = ?, decidida_por = ?, decidida_em = datetime('now')
         WHERE id = ? AND cliente_id = ? AND situacao = 'quarentena'",
    )
    .bind(situacao)
    .bind(serde_json::to_string(anexos).unwrap_or_else(|_| "[]".into()))
    .bind(por)
    .bind(id)
    .bind(cliente_id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// O que aconteceu com cada anexo, depois de importar.
pub async fn atualizar_anexos(pool: &SqlitePool, id: i64, anexos: &[AnexoRegistrado]) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE email_entrada_mensagens SET anexos = ? WHERE id = ?").bind(serde_json::to_string(anexos).unwrap_or_else(|_| "[]".into())).bind(id).execute(pool).await?;
    Ok(())
}

pub async fn obter(pool: &SqlitePool, cliente_id: i64, id: i64) -> Result<Option<MensagemRegistrada>, sqlx::Error> {
    let r: Option<LinhaMensagem> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUNAS} FROM email_entrada_mensagens WHERE id = ? AND cliente_id = ?")))
        .bind(id)
        .bind(cliente_id)
        .fetch_optional(pool)
        .await?;
    Ok(r.map(de_linha))
}

/// As mais recentes primeiro; as em quarentena sempre entram.
pub async fn listar(pool: &SqlitePool, cliente_id: i64, limite: i64) -> Result<Vec<MensagemRegistrada>, sqlx::Error> {
    let r: Vec<LinhaMensagem> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUNAS} FROM email_entrada_mensagens WHERE cliente_id = ?
           AND (situacao = 'quarentena' OR id IN (SELECT id FROM email_entrada_mensagens WHERE cliente_id = ? ORDER BY id DESC LIMIT ?))
         ORDER BY id DESC"
    )))
    .bind(cliente_id)
    .bind(cliente_id)
    .bind(limite)
    .fetch_all(pool)
    .await?;
    Ok(r.into_iter().map(de_linha).collect())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn b64(b: &[u8]) -> String {
        let s = base64::engine::general_purpose::STANDARD.encode(b);
        s.as_bytes().chunks(76).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("\r\n")
    }

    const OFX: &[u8] = b"OFXHEADER:100\nDATA:OFXSGML\n\n<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS><BANKTRANLIST>\n<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261105<TRNAMT>-50.00<FITID>1<MEMO>Tarifa</STMTTRN>\n</BANKTRANLIST></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>";

    fn mensagem(anexos: &[(&str, &[u8])]) -> Vec<u8> {
        let mut s = String::from(
            "From: \"Joana Fictícia\" <Joana@Padaria.Exemplo>\r\nTo: extrato+0123456789abcdef0123456789abcdef01234567@entrada.exemplo\r\nSubject: =?utf-8?B?RXh0cmF0byBkZSBub3ZlbWJybw==?=\r\nMessage-ID: <abc@exemplo>\r\nAuthentication-Results: mx.exemplo; spf=pass; dkim=pass\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed;\r\n\tboundary=\"XYZ\"\r\n\r\npreâmbulo\r\n--XYZ\r\nContent-Type: multipart/alternative; boundary=\"ALT\"\r\n\r\n--ALT\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nSegue o extrato.\r\n--ALT--\r\n",
        );
        for (nome, bytes) in anexos {
            s.push_str(&format!("--XYZ\r\nContent-Type: application/octet-stream; name=\"{nome}\"\r\nContent-Disposition: attachment; filename=\"{nome}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n", b64(bytes)));
        }
        s.push_str("--XYZ--\r\n");
        s.into_bytes()
    }

    #[test]
    fn le_remetente_assunto_destinatario_e_anexos() {
        let m = ler_mensagem(&mensagem(&[("extrato.ofx", OFX), ("vendas.csv", b"data;valor\n01/11/2026;10,00\n")]));
        assert_eq!(m.remetente.as_deref(), Some("joana@padaria.exemplo"));
        assert_eq!(m.assunto, "Extrato de novembro");
        assert_eq!(m.message_id.as_deref(), Some("abc@exemplo"));
        assert_eq!(token_do_endereco(&m.destinatarios[0]).as_deref(), Some("0123456789abcdef0123456789abcdef01234567"));
        assert_eq!(m.autenticacao_falhou, None);
        assert_eq!(m.anexos.iter().map(|a| a.nome.as_str()).collect::<Vec<_>>(), ["extrato.ofx", "vendas.csv"]);
        assert_eq!(m.anexos[0].bytes, OFX);
        assert_eq!(triar(&m.anexos[0].nome, &m.anexos[0].bytes).unwrap().1, TipoAnexo::Ofx);
    }

    #[test]
    fn nomes_codificados_qp_e_mensagem_encaminhada() {
        let interna = String::from_utf8(mensagem(&[("extrato.ofx", OFX)])).unwrap();
        let bruto = format!(
            "From: ana@escritorio.exemplo\nSubject: =?iso-8859-1?Q?Fw:_extrato_do_m=EAs?=\nAuthentication-Results: mx; dmarc=fail (p=reject)\nContent-Type: multipart/mixed; boundary=b1\n\n--b1\nContent-Type: text/csv; name*=utf-8''movimenta%C3%A7%C3%A3o.csv\nContent-Transfer-Encoding: quoted-printable\n\ndata;descri=C3=A7=C3=A3o;valor\n01/11/2026;p=\n=C3=A3o;10,00\n--b1\nContent-Type: message/rfc822\n\n{interna}\n--b1--\n"
        );
        let m = ler_mensagem(bruto.as_bytes());
        assert_eq!(m.assunto, "Fw: extrato do mês");
        assert_eq!(m.autenticacao_falhou.as_deref(), Some("dmarc=fail"));
        assert_eq!(m.anexos.len(), 2, "{:?}", m.anexos.iter().map(|a| &a.nome).collect::<Vec<_>>());
        assert_eq!(m.anexos[0].nome, "movimentação.csv");
        assert_eq!(String::from_utf8(m.anexos[0].bytes.clone()).unwrap(), "data;descrição;valor\n01/11/2026;pão;10,00");
        assert_eq!((m.anexos[1].nome.as_str(), m.anexos[1].bytes.as_slice()), ("extrato.ofx", OFX));
        assert_eq!(palavras_codificadas("=?utf-8?B?Q29t?= =?utf-8?Q?_espa=C3=A7o?= fim"), "Com espaço fim");
        let (_, p) = parametros("attachment; filename*0*=utf-8''extr%C3%A1; filename*1=to.pdf");
        assert_eq!(p["filename"], "extráto.pdf");
    }

    #[test]
    fn triagem_recusa_o_que_nao_e_extrato() {
        // zip disfarçado de CSV e de OFX, executável disfarçado de PDF
        let zip = b"PK\x03\x04\x14\x00\x00\x00conteudo";
        assert!(triar("extrato.csv", zip).unwrap_err().contains(".zip"));
        assert!(triar("extrato.ofx", zip).unwrap_err().contains(".zip"));
        assert!(triar("extrato.pdf", b"MZ\x90\x00").unwrap_err().contains("executável"));
        // .zip que não é planilha, com nome de XLSX
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        z.start_file("virus.exe", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, b"MZ").unwrap();
        let falso = z.finish().unwrap().into_inner();
        assert!(triar("extrato.xlsx", &falso).unwrap_err().contains("sem planilha"));
        // nome com caminho, tipo fora da lista, vazio, sem cabeçalho OFX, binário com nome de CSV
        for nome in ["../../etc/passwd.csv", "..\\extrato.csv", "pasta/extrato.ofx", "a\u{0}b.csv"] {
            assert!(triar(nome, b"a;b\n").unwrap_err().contains("caminho"), "{nome}");
        }
        assert!(triar("extrato.exe", b"x").unwrap_err().contains(".exe não aceito"));
        assert!(triar("extrato.csv", b"").unwrap_err().contains("vazio"));
        assert!(triar("extrato.ofx", b"data;valor\n").unwrap_err().contains("cabeçalho do OFX"));
        assert!(triar("extrato.csv", b"a\x00b\x00c").unwrap_err().contains("não é texto"));
        assert!(triar(&"x".repeat(160), b"a").is_err());
        // os bons passam
        assert_eq!(triar("Extrato.PDF", b"%PDF-1.7\n...").unwrap(), ("Extrato.PDF".into(), TipoAnexo::Pdf));
        assert_eq!(triar("vendas..csv", b"a;b\n1;2\n").unwrap_err(), "nome de arquivo com caminho (../, / ou \\) ou caractere de controle");
    }

    #[test]
    fn xlsx_de_verdade_passa_e_bomba_de_compressao_nao() {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("[Content_Types].xml", o).unwrap();
        std::io::Write::write_all(&mut z, b"<Types/>").unwrap();
        z.start_file("xl/workbook.xml", o).unwrap();
        std::io::Write::write_all(&mut z, b"<workbook/>").unwrap();
        let bom = z.finish().unwrap().into_inner();
        assert_eq!(triar("folha.xlsx", &bom).unwrap().1, TipoAnexo::Xlsx);

        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file("[Content_Types].xml", o).unwrap();
        z.start_file("xl/workbook.xml", o).unwrap();
        z.start_file("xl/worksheets/sheet1.xml", o).unwrap();
        std::io::Write::write_all(&mut z, &vec![0u8; 3 * 1024 * 1024]).unwrap();
        let bomba = z.finish().unwrap().into_inner();
        assert!(bomba.len() < 64 * 1024, "a bomba é pequena: {}", bomba.len());
        // o limite real é de 80 MB; aqui, 2 MB, para o teste não gerar 80 MB de zeros
        assert!(conferir_xlsx(&bomba, 2 * 1024 * 1024).unwrap_err().contains("bomba"));
        assert!(conferir_xlsx(&bomba, MAX_XLSX_ABERTO).is_ok());
    }

    #[test]
    fn anexo_gigante_nem_e_decodificado() {
        let grande = vec![b'A'; MAX_ANEXO + MAX_ANEXO / 2];
        let bruto = format!(
            "From: a@b.c\r\nContent-Type: multipart/mixed; boundary=F\r\n\r\n--F\r\nContent-Disposition: attachment; filename=enorme.csv\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--F--\r\n",
            String::from_utf8(grande).unwrap()
        );
        let m = ler_mensagem(bruto.as_bytes());
        assert_eq!(m.anexos.len(), 1);
        assert!(m.anexos[0].grande_demais && m.anexos[0].bytes.is_empty());
    }

    #[test]
    fn partes_demais_e_aninhamento_param_no_limite() {
        let mut s = String::from("From: a@b.c\nContent-Type: multipart/mixed; boundary=F\n\n");
        for i in 0..150 {
            s.push_str(&format!("--F\nContent-Disposition: attachment; filename=a{i}.csv\n\na;b\n"));
        }
        s.push_str("--F--\n");
        let m = ler_mensagem(s.as_bytes());
        assert!(m.anexos.len() < MAX_PARTES);
        // um anexo dentro de 20 multipart, um dentro do outro: passa do limite e não é lido
        let mut aninhada = String::from("Content-Disposition: attachment; filename=f.csv\n\nx;y\n");
        for i in 0..20 {
            aninhada = format!("Content-Type: multipart/mixed; boundary=N{i}\n\n--N{i}\n{aninhada}\n--N{i}--\n");
        }
        let m = ler_mensagem(format!("From: a@b.c\n{aninhada}").as_bytes());
        assert!(m.partes_ignoradas > 0 && m.anexos.is_empty());
    }

    #[test]
    fn enderecos_e_token() {
        assert_eq!(enderecos("\"Ana, Fiscal\" <Ana@X.com>, b@y.com; c d <c@z.com>"), ["ana@x.com", "b@y.com", "c@z.com"]);
        assert_eq!(token_do_endereco("extrato+ABCDEF0123456789abcdef0123456789abcdef01@x.com").as_deref(), Some("abcdef0123456789abcdef0123456789abcdef01"));
        assert_eq!(token_do_endereco("extrato+curto@x.com"), None);
        assert_eq!(token_do_endereco("outro+0123456789abcdef0123456789abcdef01234567@x.com"), None);
        let t = token_novo();
        assert_eq!(token_do_endereco(&endereco(&t, "x.com")), Some(t));
    }
}
