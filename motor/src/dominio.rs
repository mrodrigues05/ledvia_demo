//! Arquivo de lançamentos para importar no Domínio (Thomson Reuters), no leiaute de lote com
//! separador ("Leiaute Domínio Sistemas com Separador"), sem I/O:
//!
//! ```text
//! |0000|CNPJ da empresa|
//! |6000|X||||                                         abre um lote: um débito para um crédito
//! |6100|dd/mm/aaaa|débito|crédito|valor||histórico||||   o lançamento do lote
//! ```
//!
//! - Contas pelo **código reduzido** do plano do Domínio (só dígitos), vindas do de-para que o
//!   escritório preenche uma vez por cliente. Sem de-para completo, o arquivo não sai.
//! - Só lotes do tipo X: um lançamento com várias partidas vira pares débito/crédito com os
//!   mesmos totais por conta (cada conta continua com o mesmo débito e o mesmo crédito).
//! - Valor com vírgula e sem ponto de milhar; histórico sem acento, sem "|" e sem quebra de
//!   linha; fim de linha CRLF; só ASCII (os mesmos bytes em ANSI).
//! - Saldos de abertura ficam fora: no Domínio, o saldo da empresa já existe.
//!
//! Leiaute conferido em três implementações abertas, uma delas citando o exemplo oficial do
//! Domínio (solução 672 do suporte). Conferir na primeira importação real (regras-para-validar).

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::contabil::{LancamentoContabil, Partida};

/// Um par do lote X: débito, crédito e valor em centavos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Par {
    pub debito: String,
    pub credito: String,
    pub centavos: i64,
}

/// Quebra as partidas de um lançamento em pares débito/crédito (lote X). Partidas que já
/// casam uma a uma ficam como estão; o resto casa na ordem, repartindo os valores. Cada
/// conta termina com o mesmo débito e o mesmo crédito do lançamento. Lançamento que não
/// fecha (débitos ≠ créditos) devolve `None`.
pub fn pares(partidas: &[Partida]) -> Option<Vec<Par>> {
    let debitos: Vec<(&str, i64)> = partidas.iter().filter(|p| p.debito > 0).map(|p| (p.conta.as_str(), p.debito)).collect();
    let creditos: Vec<(&str, i64)> = partidas.iter().filter(|p| p.credito > 0).map(|p| (p.conta.as_str(), p.credito)).collect();
    if debitos.iter().map(|d| d.1).sum::<i64>() != creditos.iter().map(|c| c.1).sum::<i64>() {
        return None;
    }
    let par = |d: &str, c: &str, v: i64| Par { debito: d.to_string(), credito: c.to_string(), centavos: v };
    if debitos.len() == creditos.len() && debitos.iter().zip(&creditos).all(|(d, c)| d.1 == c.1) {
        return Some(debitos.iter().zip(&creditos).map(|(d, c)| par(d.0, c.0, d.1)).collect());
    }
    let (mut i, mut j) = (0, 0);
    let (mut resto_d, mut resto_c) = (debitos.first().map_or(0, |d| d.1), creditos.first().map_or(0, |c| c.1));
    let mut out = Vec::new();
    while i < debitos.len() && j < creditos.len() {
        let v = resto_d.min(resto_c);
        out.push(par(debitos[i].0, creditos[j].0, v));
        resto_d -= v;
        resto_c -= v;
        if resto_d == 0 {
            i += 1;
            resto_d = debitos.get(i).map_or(0, |d| d.1);
        }
        if resto_c == 0 {
            j += 1;
            resto_c = creditos.get(j).map_or(0, |c| c.1);
        }
    }
    Some(out)
}

/// Histórico no formato do arquivo: sem acento (só ASCII), sem "|" nem caracteres de controle,
/// espaços repetidos viram um.
pub fn historico(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len());
    for ch in texto.chars() {
        let base = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' => "a",
            'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => "A",
            'é' | 'è' | 'ê' | 'ë' => "e",
            'É' | 'È' | 'Ê' | 'Ë' => "E",
            'í' | 'ì' | 'î' | 'ï' => "i",
            'Í' | 'Ì' | 'Î' | 'Ï' => "I",
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => "o",
            'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => "O",
            'ú' | 'ù' | 'û' | 'ü' => "u",
            'Ú' | 'Ù' | 'Û' | 'Ü' => "U",
            'ç' => "c",
            'Ç' => "C",
            'ñ' => "n",
            'Ñ' => "N",
            'º' | '°' => "o",
            'ª' => "a",
            '–' | '—' | '−' => "-",
            '·' | '|' => " ",
            c if c.is_ascii() && !c.is_ascii_control() => {
                s.push(c);
                continue;
            }
            _ => " ",
        };
        s.push_str(base);
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Valor no formato do arquivo: 137019 → "1370,19".
pub fn valor(centavos: i64) -> String {
    format!("{},{:02}", centavos / 100, centavos % 100)
}

/// Código reduzido válido: só dígitos e diferente de zero; zeros à esquerda saem.
pub fn codigo_reduzido(codigo: &str) -> Option<String> {
    let t = codigo.trim();
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let sem_zeros = t.trim_start_matches('0');
    (!sem_zeros.is_empty()).then(|| sem_zeros.to_string())
}

/// Movimento de uma conta da Ledvia no arquivo, com o código do Domínio (a conferência).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ContaExportada {
    pub conta: String,
    pub codigo_dominio: Option<String>,
    pub debitos: i64,
    pub creditos: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Resumo {
    /// Lançamentos do diário no período que entram no arquivo.
    pub lancamentos: usize,
    /// Lotes X (pares débito/crédito) no arquivo (com o de-para incompleto, os que vão sair).
    pub lotes: usize,
    pub total_centavos: i64,
    /// Saldos de abertura, fora do arquivo.
    pub abertura_fora: usize,
    /// Pares com o mesmo código do Domínio nos dois lados (não mudam saldo), fora do arquivo.
    pub mesma_conta: usize,
    pub contas: Vec<ContaExportada>,
    /// Contas da Ledvia sem código do Domínio: enquanto houver, o arquivo não sai.
    pub sem_codigo: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arquivo {
    pub conteudo: String,
    pub resumo: Resumo,
}

fn data_br(iso: &str) -> Option<String> {
    let (a, resto) = iso.split_once('-')?;
    let (m, d) = resto.split_once('-')?;
    (a.len() == 4 && m.len() == 2 && d.len() >= 2).then(|| format!("{}/{m}/{a}", &d[..2]))
}

/// Prepara o arquivo: o resumo sai sempre (para a tela mostrar o que falta); o conteúdo só
/// quando o CNPJ é válido e todas as contas usadas têm código do Domínio.
pub fn exportar(cnpj: &str, diario: &[LancamentoContabil], depara: &HashMap<String, String>) -> Result<Arquivo, (String, Resumo)> {
    let mut contas: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    let mut linhas: Vec<String> = Vec::new();
    let (mut lancamentos, mut lotes, mut total, mut abertura_fora, mut mesma_conta) = (0usize, 0usize, 0i64, 0usize, 0usize);
    let mut problema: Option<String> = None;
    for l in diario {
        if l.evento == "abertura" {
            abertura_fora += 1;
            continue;
        }
        let Some(ps) = pares(&l.partidas) else {
            problema.get_or_insert_with(|| format!("o lançamento {} não fecha (débitos diferentes dos créditos)", l.numero));
            continue;
        };
        lancamentos += 1;
        for p in &ps {
            let e = contas.entry(p.debito.clone()).or_default();
            e.0 += p.centavos;
            let e = contas.entry(p.credito.clone()).or_default();
            e.1 += p.centavos;
        }
        let Some(data) = data_br(&l.data) else {
            problema.get_or_insert_with(|| format!("data inválida no lançamento {}", l.numero));
            continue;
        };
        let mut hist = historico(&l.historico);
        if hist.is_empty() {
            hist = format!("Lancamento {}", l.numero);
        }
        for p in ps {
            match (depara.get(&p.debito), depara.get(&p.credito)) {
                (Some(d), Some(c)) if d == c => {
                    mesma_conta += 1;
                    continue;
                }
                (Some(d), Some(c)) => {
                    linhas.push("|6000|X||||".into());
                    linhas.push(format!("|6100|{data}|{d}|{c}|{}||{hist}||||", valor(p.centavos)));
                }
                // sem de-para ainda: conta no resumo (o que vai sair), sem linha
                _ => {}
            }
            lotes += 1;
            total += p.centavos;
        }
    }
    let sem_codigo: Vec<String> = contas.keys().filter(|k| !depara.contains_key(*k)).cloned().collect();
    let resumo = Resumo {
        lancamentos,
        lotes,
        total_centavos: total,
        abertura_fora,
        mesma_conta,
        contas: contas.into_iter().map(|(conta, (d, c))| ContaExportada { codigo_dominio: depara.get(&conta).cloned(), conta, debitos: d, creditos: c }).collect(),
        sem_codigo,
    };
    let cnpj = crate::util::doc_fiscal(cnpj);
    if let Some(p) = problema {
        return Err((p, resumo));
    }
    if !crate::util::e_cnpj(&cnpj) {
        return Err(("cadastre o CNPJ da empresa (14 posições): ele identifica a empresa no arquivo".into(), resumo));
    }
    if !resumo.sem_codigo.is_empty() {
        return Err((format!("informe o código reduzido do Domínio de {} conta(s)", resumo.sem_codigo.len()), resumo));
    }
    if resumo.lotes == 0 {
        return Err(("nenhum lançamento no período".into(), resumo));
    }
    let mut conteudo = format!("|0000|{cnpj}|\r\n");
    for l in &linhas {
        conteudo.push_str(l);
        conteudo.push_str("\r\n");
    }
    Ok(Arquivo { conteudo, resumo })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p(conta: &str, debito: i64, credito: i64) -> Partida {
        Partida { conta: conta.into(), debito, credito }
    }

    fn l(numero: usize, data: &str, evento: &str, historico: &str, partidas: Vec<Partida>) -> LancamentoContabil {
        LancamentoContabil { numero, data: data.into(), evento: evento.into(), historico: historico.into(), origem: None, partidas }
    }

    fn par(d: &str, c: &str, v: i64) -> Par {
        Par { debito: d.into(), credito: c.into(), centavos: v }
    }

    #[test]
    fn pares_mantem_os_totais_de_cada_conta() {
        // um débito contra dois créditos (recebimento com juros)
        assert_eq!(pares(&[p("banco", 10500, 0), p("clientes", 0, 10000), p("juros", 0, 500)]), Some(vec![par("banco", "clientes", 10000), par("banco", "juros", 500)]));
        // dois débitos contra um crédito (pago com desconto)
        assert_eq!(pares(&[p("banco", 9500, 0), p("desconto", 500, 0), p("clientes", 0, 10000)]), Some(vec![par("banco", "clientes", 9500), par("desconto", "clientes", 500)]));
        // vários contra vários, valores diferentes: casa na ordem, repartindo
        let v = pares(&[p("a", 7000, 0), p("b", 3000, 0), p("x", 0, 4000), p("y", 0, 6000)]).unwrap();
        assert_eq!(v, vec![par("a", "x", 4000), par("a", "y", 3000), par("b", "y", 3000)]);
        // não fecha
        assert_eq!(pares(&[p("a", 100, 0), p("b", 0, 90)]), None);
    }

    #[test]
    fn historico_e_valor_no_formato_do_arquivo() {
        assert_eq!(historico("Distribuição de lucros | sócia\nJosé  —  nov/26"), "Distribuicao de lucros socia Jose - nov/26");
        assert_eq!(historico("Pagamento: Energia · Light S.A."), "Pagamento: Energia Light S.A.");
        assert_eq!(valor(137019), "1370,19");
        assert_eq!(valor(899), "8,99");
        assert_eq!(valor(500000), "5000,00");
        assert_eq!(codigo_reduzido(" 0055 "), Some("55".into()));
        assert_eq!(codigo_reduzido("1.1.2"), None);
        assert_eq!(codigo_reduzido("000"), None);
        assert_eq!(codigo_reduzido(""), None);
    }

    #[test]
    fn arquivo_igual_ao_leiaute() {
        let diario = vec![
            l(1, "2026-11-01", "abertura", "Saldo inicial", vec![p("banco", 100000, 0), p("abertura", 0, 100000)]),
            l(2, "2026-11-05", "competencia", "Venda NF 12 · Cliente Ação", vec![p("clientes", 557124, 0), p("receita", 0, 557124)]),
            l(3, "2026-11-20", "pagamento", "Recebimento: NF 12", vec![p("banco", 560000, 0), p("clientes", 0, 557124), p("juros", 0, 2876)]),
        ];
        let depara: HashMap<String, String> = [("banco", "5"), ("clientes", "12"), ("receita", "55"), ("juros", "301")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        let a = exportar("33.333.333/0001-91", &diario, &depara).unwrap();
        assert_eq!(
            a.conteudo,
            "|0000|33333333000191|\r\n\
             |6000|X||||\r\n|6100|05/11/2026|12|55|5571,24||Venda NF 12 Cliente Acao||||\r\n\
             |6000|X||||\r\n|6100|20/11/2026|5|12|5571,24||Recebimento: NF 12||||\r\n\
             |6000|X||||\r\n|6100|20/11/2026|5|301|28,76||Recebimento: NF 12||||\r\n"
        );
        assert!(a.conteudo.is_ascii());
        // empresa aberta depois de jul/2026: o CNPJ com letras sai inteiro
        assert!(exportar("12.ABC.345/01DE-35", &diario, &depara).unwrap().conteudo.starts_with("|0000|12ABC34501DE35|\r\n"));
        let r = &a.resumo;
        assert_eq!((r.lancamentos, r.lotes, r.total_centavos, r.abertura_fora), (2, 3, 557124 + 557124 + 2876, 1));
        let clientes = r.contas.iter().find(|c| c.conta == "clientes").unwrap();
        assert_eq!((clientes.debitos, clientes.creditos, clientes.codigo_dominio.as_deref()), (557124, 557124, Some("12")));
    }

    #[test]
    fn sem_de_para_ou_sem_cnpj_nao_sai_arquivo() {
        let diario = vec![l(1, "2026-11-05", "competencia", "Venda", vec![p("clientes", 1000, 0), p("receita", 0, 1000)])];
        let parcial: HashMap<String, String> = [("clientes".to_string(), "12".to_string())].into_iter().collect();
        let (msg, r) = exportar("33333333000191", &diario, &parcial).unwrap_err();
        assert!(msg.contains("1 conta"), "{msg}");
        assert_eq!(r.sem_codigo, vec!["receita".to_string()]);
        assert_eq!((r.lotes, r.total_centavos), (1, 1000), "o resumo mostra o que vai sair mesmo sem o de-para");
        let completo: HashMap<String, String> = [("clientes", "12"), ("receita", "55")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        let (msg, _) = exportar("123", &diario, &completo).unwrap_err();
        assert!(msg.contains("CNPJ"), "{msg}");
        // duas contas da Ledvia no mesmo código do Domínio: o par não muda saldo e fica fora
        let mesmo: HashMap<String, String> = [("clientes", "12"), ("receita", "12")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        let (msg, r) = exportar("33333333000191", &diario, &mesmo).unwrap_err();
        assert_eq!((r.mesma_conta, r.lotes), (1, 0));
        assert!(msg.contains("nenhum"), "{msg}");
    }
}
