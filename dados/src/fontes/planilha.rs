//! Plugin `planilha`: CSV (separador `,`, `;` ou tab) e XLSX.
//!
//! Cada linha é guardada bruta como `{"linha": n, "colunas": {cabeçalho: valor}}`.
//! O normalizador reconhece os cabeçalhos por sinônimos em português (sem
//! acento, sem caixa) e entende formatos brasileiros de valor e data.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

use serde_json::{Value, json};

use super::{Entrada, ErroFonte, Extracao, Extrator};
use crate::modelo::{Categoria, ContaBancaria, Contexto, Contraparte, Lancamento, Padronizado, RegistroBruto};
use crate::util::{arred2, decodificar_texto, iso, normalizar_texto, parse_data, parse_valor, sha256_hex};

pub struct ExtratorPlanilha;

#[async_trait::async_trait]
impl Extrator for ExtratorPlanilha {
    async fn extrair(&mut self, entrada: &Entrada) -> Result<Extracao, ErroFonte> {
        let Entrada::Arquivo { nome, bytes } = entrada else {
            return Err(ErroFonte::Entrada("a planilha precisa de um arquivo".into()));
        };
        let linhas = if nome.to_lowercase().ends_with(".xlsx") || nome.to_lowercase().ends_with(".xls") {
            ler_xlsx(bytes)?
        } else {
            ler_csv(bytes)?
        };
        Ok(linhas_para_registros(linhas))
    }
}

/// Lê um CSV detectando o separador pela primeira linha.
pub fn ler_csv(bytes: &[u8]) -> Result<Vec<Vec<String>>, ErroFonte> {
    let texto = decodificar_texto(bytes);
    let primeira = texto.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let sep = [';', ',', '\t']
        .into_iter()
        .max_by_key(|s| primeira.matches(*s).count())
        .map(|c| c as u8)
        .unwrap_or(b',');
    let mut leitor = csv::ReaderBuilder::new()
        .delimiter(sep)
        .has_headers(false)
        .flexible(true)
        .from_reader(texto.as_bytes());
    let mut linhas = Vec::new();
    for r in leitor.records() {
        let r = r.map_err(|e| ErroFonte::Arquivo(format!("CSV inválido: {e}")))?;
        linhas.push(r.iter().map(|c| c.trim().to_string()).collect());
    }
    Ok(linhas)
}

/// Lê a primeira aba de um XLSX/XLS.
pub fn ler_xlsx(bytes: &[u8]) -> Result<Vec<Vec<String>>, ErroFonte> {
    use calamine::{Data, Reader};
    // planilha grande demais: recusa antes de montar a aba na memória
    motor::planilha::conferir_tamanho(bytes).map_err(ErroFonte::Arquivo)?;
    let mut livro = calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|e| ErroFonte::Arquivo(format!("planilha Excel inválida: {e}")))?;
    let aba = livro
        .worksheet_range_at(0)
        .ok_or_else(|| ErroFonte::Arquivo("planilha sem abas".into()))?
        .map_err(|e| ErroFonte::Arquivo(format!("erro lendo a aba: {e}")))?;
    motor::planilha::conferir_grade("1", &aba).map_err(ErroFonte::Arquivo)?;
    let num = |f: f64| {
        if f.fract() == 0.0 { format!("{f:.0}") } else { format!("{f:.2}") }
    };
    let mut linhas = Vec::new();
    for linha in aba.rows() {
        linhas.push(
            linha
                .iter()
                .map(|c| match c {
                    Data::Empty => String::new(),
                    Data::String(s) => s.trim().to_string(),
                    Data::Float(f) => num(*f),
                    Data::Int(i) => i.to_string(),
                    Data::Bool(b) => b.to_string(),
                    Data::DateTime(d) => chrono::NaiveDate::from_ymd_opt(1899, 12, 30)
                        .and_then(|base| base.checked_add_signed(chrono::Duration::days(d.as_f64().trunc() as i64)))
                        .map(|d| d.format("%d/%m/%Y").to_string())
                        .unwrap_or_default(),
                    Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
                    Data::Error(_) => String::new(),
                })
                .collect(),
        );
    }
    Ok(linhas)
}

/// Primeira linha não vazia = cabeçalho; cada linha seguinte vira um registro.
/// id_externo: coluna de id se existir; senão hash do conteúdo + ocorrência
/// (reimportar o mesmo arquivo não duplica, e duas linhas idênticas legítimas
/// continuam sendo duas).
pub fn linhas_para_registros(linhas: Vec<Vec<String>>) -> Extracao {
    let mut ext = Extracao::default();
    let mut iter = linhas.into_iter().enumerate().filter(|(_, l)| l.iter().any(|c| !c.is_empty()));
    let Some((_, cabecalho)) = iter.next() else {
        ext.avisos.push("planilha vazia".into());
        return ext;
    };
    let cabecalho: Vec<String> = cabecalho
        .iter()
        .enumerate()
        .map(|(i, c)| if c.is_empty() { format!("coluna_{}", i + 1) } else { c.clone() })
        .collect();
    let col_id = cabecalho.iter().position(|c| matches!(mapear_cabecalho(c), Some(Campo::Id)));
    let mut ocorrencias: HashMap<String, u32> = HashMap::new();
    for (idx, linha) in iter {
        let mut colunas = BTreeMap::new();
        for (i, nome) in cabecalho.iter().enumerate() {
            colunas.insert(nome.clone(), Value::String(linha.get(i).cloned().unwrap_or_default()));
        }
        let colunas_json = Value::Object(colunas.into_iter().collect());
        let id_externo = match col_id.and_then(|i| linha.get(i)).filter(|s| !s.is_empty()) {
            Some(id) => id.clone(),
            None => {
                let base = sha256_hex(colunas_json.to_string().as_bytes())[..16].to_string();
                let n = ocorrencias.entry(base.clone()).or_insert(0);
                *n += 1;
                if *n == 1 { base } else { format!("{base}-{n}") }
            }
        };
        ext.registros.push(RegistroBruto {
            entidade: "linha_planilha".into(),
            id_externo,
            payload: json!({"linha": idx + 1, "colunas": colunas_json}),
        });
    }
    ext
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Campo {
    Id,
    DataCompetencia,
    Vencimento,
    Pagamento,
    Descricao,
    Valor,
    ValorPago,
    Tipo,
    Categoria,
    Conta,
    Contraparte,
    Status,
    Documento,
}

/// Reconhece um cabeçalho: primeiro por sinônimo exato, depois por palavra-chave.
pub fn mapear_cabecalho(cabecalho: &str) -> Option<Campo> {
    use Campo::*;
    let n = normalizar_texto(cabecalho);
    let exatos: &[(&str, Campo)] = &[
        ("id", Id), ("codigo", Id), ("identificador", Id), ("id lancamento", Id), ("codigo lancamento", Id),
        ("data", DataCompetencia), ("competencia", DataCompetencia), ("data competencia", DataCompetencia),
        ("data de competencia", DataCompetencia), ("emissao", DataCompetencia), ("data emissao", DataCompetencia),
        ("data de emissao", DataCompetencia), ("data lancamento", DataCompetencia), ("data do lancamento", DataCompetencia),
        ("vencimento", Vencimento), ("data vencimento", Vencimento), ("data de vencimento", Vencimento), ("venc", Vencimento),
        ("pagamento", Pagamento), ("data pagamento", Pagamento), ("data de pagamento", Pagamento), ("baixa", Pagamento),
        ("data baixa", Pagamento), ("data da baixa", Pagamento), ("data de baixa", Pagamento), ("recebimento", Pagamento),
        ("data recebimento", Pagamento), ("data de recebimento", Pagamento), ("quitacao", Pagamento), ("data quitacao", Pagamento),
        ("descricao", Descricao), ("historico", Descricao), ("memo", Descricao), ("observacao", Descricao), ("detalhe", Descricao),
        ("valor", Valor), ("valor r", Valor), ("valor rs", Valor), ("montante", Valor), ("total", Valor), ("valor total", Valor),
        ("valor do titulo", Valor), ("valor documento", Valor),
        ("valor pago", ValorPago), ("valor recebido", ValorPago), ("valor liquido", ValorPago), ("valor baixado", ValorPago),
        ("tipo", Tipo), ("natureza", Tipo), ("receita despesa", Tipo), ("entrada saida", Tipo), ("e s", Tipo), ("operacao", Tipo),
        ("categoria", Categoria), ("plano de contas", Categoria), ("conta contabil", Categoria), ("classificacao", Categoria),
        ("conta", Conta), ("banco", Conta), ("conta bancaria", Conta), ("conta corrente", Conta), ("conta financeira", Conta),
        ("cliente", Contraparte), ("fornecedor", Contraparte), ("favorecido", Contraparte), ("cliente fornecedor", Contraparte),
        ("contraparte", Contraparte), ("pagador", Contraparte), ("beneficiario", Contraparte), ("nome", Contraparte),
        ("razao social", Contraparte),
        ("status", Status), ("situacao", Status),
        ("documento", Documento), ("doc", Documento), ("numero documento", Documento), ("n documento", Documento),
        ("nf", Documento), ("nota fiscal", Documento), ("numero", Documento), ("numero nf", Documento),
    ];
    if let Some((_, c)) = exatos.iter().find(|(s, _)| *s == n) {
        return Some(*c);
    }
    let tem = |chaves: &[&str]| chaves.iter().any(|c| n.contains(c));
    let por_chave = if tem(&["vencimento"]) {
        Vencimento
    } else if tem(&["valor pago", "valor recebido"]) {
        ValorPago
    } else if tem(&["pagamento", "baixa", "quitacao", "recebimento"]) {
        Pagamento
    } else if tem(&["competencia", "emissao"]) {
        DataCompetencia
    } else if tem(&["historico", "descricao"]) {
        Descricao
    } else if tem(&["categoria", "plano de conta"]) {
        Categoria
    } else if tem(&["cliente", "fornecedor", "favorecido"]) {
        Contraparte
    } else if tem(&["situacao", "status"]) {
        Status
    } else if tem(&["natureza", "tipo"]) {
        Tipo
    } else if tem(&["valor"]) {
        Valor
    } else if tem(&["data"]) {
        DataCompetencia
    } else if tem(&["conta", "banco"]) {
        Conta
    } else if tem(&["documento"]) {
        Documento
    } else {
        return None;
    };
    Some(por_chave)
}

fn tipo_de_texto(s: &str) -> Option<&'static str> {
    let n = normalizar_texto(s);
    match n.as_str() {
        "receita" | "receitas" | "r" | "entrada" | "e" | "credito" | "c" | "recebimento" | "a receber" | "conta a receber" | "venda" => {
            Some("receita")
        }
        "despesa" | "despesas" | "d" | "saida" | "s" | "debito" | "pagamento" | "a pagar" | "conta a pagar" | "compra" => Some("despesa"),
        _ if n.starts_with("receita") || n.starts_with("entrada") => Some("receita"),
        _ if n.starts_with("despesa") || n.starts_with("saida") => Some("despesa"),
        _ => match s.trim() {
            "+" => Some("receita"),
            "-" => Some("despesa"),
            _ => None,
        },
    }
}

fn status_de_texto(s: &str) -> Option<&'static str> {
    let n = normalizar_texto(s);
    if n.is_empty() {
        return None;
    }
    if n.contains("cancel") || n.contains("estorn") {
        Some("cancelado")
    } else if ["pago", "paga", "quitado", "quitada", "recebido", "recebida", "liquidado", "baixado", "baixada", "sim", "conciliado", "realizado"]
        .contains(&n.as_str())
    {
        Some("quitado")
    } else if n.contains("aberto") || n.contains("pendente") || n.contains("vencer") || n.contains("vencido") || n.contains("atrasado") || n == "nao" || n == "previsto" {
        Some("aberto")
    } else {
        None
    }
}

/// id_externo de cadastro derivado do nome (mesmo nome → mesmo registro).
fn id_cadastro(prefixo: &str, nome: &str) -> String {
    format!("{prefixo}:{}", normalizar_texto(nome))
}

pub fn normalizar(r: &RegistroBruto, _ctx: &Contexto) -> Result<Vec<Padronizado>, String> {
    let colunas = r
        .payload
        .get("colunas")
        .and_then(|c| c.as_object())
        .ok_or("linha de planilha sem colunas")?;
    let linha = r.payload.get("linha").and_then(|l| l.as_u64()).unwrap_or(0);
    let mut campos: HashMap<Campo, String> = HashMap::new();
    for (cab, valor) in colunas {
        let Some(campo) = mapear_cabecalho(cab) else { continue };
        let v = valor.as_str().unwrap_or("").trim().to_string();
        // Primeiro cabeçalho com valor ganha (ex.: "Cliente" e "Fornecedor").
        if !v.is_empty() {
            campos.entry(campo).or_insert(v);
        }
    }
    let ctx_erro = |msg: &str| format!("linha {linha}: {msg}");
    let valor_bruto = campos.get(&Campo::Valor).ok_or_else(|| ctx_erro("sem coluna de valor reconhecida"))?;
    let valor = parse_valor(valor_bruto).ok_or_else(|| ctx_erro(&format!("valor inválido '{valor_bruto}'")))?;
    if valor == 0.0 {
        return Err(ctx_erro("valor zero ignorado"));
    }
    let tipo = match campos.get(&Campo::Tipo).and_then(|t| tipo_de_texto(t)) {
        Some(t) => t,
        None => {
            if valor < 0.0 {
                "despesa"
            } else {
                "receita"
            }
        }
    };
    let d = |c: Campo| campos.get(&c).and_then(|s| parse_data(s)).map(iso);
    let vencimento = d(Campo::Vencimento);
    let mut pagamento = d(Campo::Pagamento);
    let competencia = d(Campo::DataCompetencia)
        .or_else(|| vencimento.clone())
        .or_else(|| pagamento.clone())
        .ok_or_else(|| ctx_erro("sem data reconhecida (competência, vencimento ou pagamento)"))?;
    let status = campos
        .get(&Campo::Status)
        .and_then(|s| status_de_texto(s))
        .unwrap_or(if pagamento.is_some() { "quitado" } else { "aberto" });
    if status == "quitado" && pagamento.is_none() {
        pagamento = vencimento.clone().or_else(|| Some(competencia.clone()));
    }
    if status == "aberto" {
        pagamento = None;
    }
    let valor_pago = campos
        .get(&Campo::ValorPago)
        .and_then(|s| parse_valor(s))
        .map(|v| arred2(v.abs()))
        .filter(|_| status == "quitado");

    let mut saida = Vec::new();
    let categoria = campos.get(&Campo::Categoria).map(|nome| {
        let id = id_cadastro(&format!("cat-{tipo}"), nome);
        saida.push(Padronizado::Categoria(Categoria { id_externo: id.clone(), nome: nome.clone(), tipo: tipo.into(), grupo_sugerido: None }));
        id
    });
    let conta = campos.get(&Campo::Conta).map(|nome| {
        let id = id_cadastro("conta", nome);
        saida.push(Padronizado::ContaBancaria(ContaBancaria {
            id_externo: id.clone(),
            nome: nome.clone(),
            banco: None,
            agencia: None,
            numero: None,
            saldo_inicial: 0.0,
            data_saldo_inicial: None,
        }));
        id
    });
    let contraparte = campos.get(&Campo::Contraparte).map(|nome| {
        let id = id_cadastro("cp", nome);
        saida.push(Padronizado::Contraparte(Contraparte { id_externo: id.clone(), nome: nome.clone(), documento: None }));
        id
    });
    saida.push(Padronizado::Lancamento(Lancamento {
        id_externo: r.id_externo.clone(),
        tipo: tipo.into(),
        descricao: campos.get(&Campo::Descricao).cloned(),
        valor: arred2(valor.abs()),
        valor_pago,
        data_competencia: competencia,
        data_vencimento: vencimento,
        data_pagamento: pagamento,
        status: status.into(),
        categoria,
        conta_bancaria: conta,
        contraparte,
        documento: campos.get(&Campo::Documento).cloned(),
    }));
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn lancamentos(regs: &[RegistroBruto]) -> Vec<Lancamento> {
        regs.iter()
            .flat_map(|r| normalizar(r, &Contexto::default()).unwrap())
            .filter_map(|p| match p {
                Padronizado::Lancamento(l) => Some(l),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn reconhece_cabecalhos_com_sinonimos() {
        assert_eq!(mapear_cabecalho("Data de Competência"), Some(Campo::DataCompetencia));
        assert_eq!(mapear_cabecalho("DT. VENCIMENTO"), Some(Campo::Vencimento));
        assert_eq!(mapear_cabecalho("Data da Baixa"), Some(Campo::Pagamento));
        assert_eq!(mapear_cabecalho("Histórico"), Some(Campo::Descricao));
        assert_eq!(mapear_cabecalho("Valor (R$)"), Some(Campo::Valor));
        assert_eq!(mapear_cabecalho("Plano de Contas"), Some(Campo::Categoria));
        assert_eq!(mapear_cabecalho("Cliente/Fornecedor"), Some(Campo::Contraparte));
        assert_eq!(mapear_cabecalho("Situação"), Some(Campo::Status));
        assert_eq!(mapear_cabecalho("Natureza"), Some(Campo::Tipo));
        assert_eq!(mapear_cabecalho("Banco"), Some(Campo::Conta));
        assert_eq!(mapear_cabecalho("xyz"), None);
    }

    #[test]
    fn csv_ponto_e_virgula_formato_brasileiro() {
        let csv = "Data;Vencimento;Pagamento;Histórico;Valor;Categoria;Cliente/Fornecedor;Situação\n\
                   05/11/2026;10/11/2026;10/11/2026;Venda balcão;1.234,56;Vendas;Maria;Pago\n\
                   06/11/2026;20/11/2026;;Aluguel novembro;(3.000,00);Aluguel;Imobiliária X;Em aberto\n";
        let ext = linhas_para_registros(ler_csv(csv.as_bytes()).unwrap());
        assert_eq!(ext.registros.len(), 2);
        let l = lancamentos(&ext.registros);
        assert_eq!(l[0].tipo, "receita");
        assert_eq!(l[0].valor, 1234.56);
        assert_eq!(l[0].status, "quitado");
        assert_eq!(l[0].data_pagamento.as_deref(), Some("2026-11-10"));
        assert_eq!(l[0].data_competencia, "2026-11-05");
        assert_eq!(l[1].tipo, "despesa");
        assert_eq!(l[1].valor, 3000.0);
        assert_eq!(l[1].status, "aberto");
        assert_eq!(l[1].data_pagamento, None);
        assert_eq!(l[1].categoria.as_deref(), Some("cat-despesa:aluguel"));
    }

    #[test]
    fn csv_virgula_com_coluna_tipo_e_ids_estaveis() {
        let csv = "data,descricao,valor,tipo,status\n\
                   2026-11-01,Tarifa,\"15,90\",D,quitado\n\
                   2026-11-01,Tarifa,\"15,90\",D,quitado\n\
                   2026-11-02,Serviço,1500.00,Receita,aberto\n";
        let ext = linhas_para_registros(ler_csv(csv.as_bytes()).unwrap());
        assert_eq!(ext.registros.len(), 3);
        // linhas idênticas recebem ids diferentes, mas estáveis
        assert_ne!(ext.registros[0].id_externo, ext.registros[1].id_externo);
        let de_novo = linhas_para_registros(ler_csv(csv.as_bytes()).unwrap());
        assert_eq!(ext.registros[1].id_externo, de_novo.registros[1].id_externo);
        let l = lancamentos(&ext.registros);
        assert_eq!(l[0].tipo, "despesa");
        assert_eq!(l[0].valor, 15.9);
        assert_eq!(l[0].data_pagamento.as_deref(), Some("2026-11-01"));
        assert_eq!(l[2].tipo, "receita");
        assert_eq!(l[2].valor, 1500.0);
    }

    #[test]
    fn tipo_pelo_sinal_do_valor() {
        let csv = "Data;Descrição;Valor\n01/11/2026;Compra;-250,00\n02/11/2026;Venda;300,00\n";
        let l = lancamentos(&linhas_para_registros(ler_csv(csv.as_bytes()).unwrap()).registros);
        assert_eq!((l[0].tipo.as_str(), l[0].valor), ("despesa", 250.0));
        assert_eq!((l[1].tipo.as_str(), l[1].valor), ("receita", 300.0));
    }

    #[test]
    fn linha_sem_valor_vira_erro() {
        let csv = "Data;Descrição;Valor\n01/11/2026;Sem valor;\n";
        let ext = linhas_para_registros(ler_csv(csv.as_bytes()).unwrap());
        assert!(normalizar(&ext.registros[0], &Contexto::default()).is_err());
    }

    #[test]
    fn xlsx() {
        let mut livro = rust_xlsxwriter::Workbook::new();
        let aba = livro.add_worksheet();
        for (i, c) in ["Data", "Descrição", "Valor", "Tipo"].iter().enumerate() {
            aba.write_string(0, i as u16, *c).unwrap();
        }
        aba.write_string(1, 0, "03/11/2026").unwrap();
        aba.write_string(1, 1, "Consultoria").unwrap();
        aba.write_number(1, 2, 2500.5).unwrap();
        aba.write_string(1, 3, "Receita").unwrap();
        let bytes = livro.save_to_buffer().unwrap();
        let l = lancamentos(&linhas_para_registros(ler_xlsx(&bytes).unwrap()).registros);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].valor, 2500.5);
        assert_eq!(l[0].data_competencia, "2026-11-03");
    }

    #[test]
    fn modelo_de_exemplo() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/exemplos/lancamentos_modelo.csv")).unwrap();
        let ext = linhas_para_registros(ler_csv(&bytes).unwrap());
        let l = lancamentos(&ext.registros);
        assert!(l.len() >= 5);
        assert!(l.iter().any(|x| x.tipo == "receita") && l.iter().any(|x| x.tipo == "despesa"));
    }
}
