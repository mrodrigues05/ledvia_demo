//! Plugin `planilha_lida`: planilha de QUALQUER formato, já lida.
//!
//! A leitura acontece antes, no servidor: a IA olha uma amostra e diz onde
//! está cada informação (o mapeamento) e em que grupo da DRE cai cada conta;
//! o motor (`motor::planilha`) aplica esse mapeamento a TODAS as linhas, em
//! código. Este plugin recebe o resultado (um JSON) e o grava pelo caminho de
//! sempre: cada linha vira um registro bruto (com a célula de origem e o
//! conteúdo original), e o normalizador a transforma em lançamento.
//!
//! Formato da entrada (bytes do "arquivo"):
//! `{"arquivo": "nome.xlsx", "lancamentos": [motor::livro::Lancamento...],
//!   "grupos": {"Aluguel": "despesas_operacionais", ...}}`

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Entrada, ErroFonte, Extracao, Extrator};
use crate::modelo::{Categoria, Contexto, Contraparte, Lancamento, Padronizado, RegistroBruto};
use crate::util::{normalizar_texto, sha256_hex};

/// O que o servidor entrega a este plugin depois de ler a planilha.
#[derive(Debug, Deserialize, serde::Serialize)]
pub struct Pacote {
    pub arquivo: String,
    pub lancamentos: Vec<motor::livro::Lancamento>,
    /// Categoria → grupo da DRE (da IA ou das regras).
    #[serde(default)]
    pub grupos: BTreeMap<String, String>,
    /// Contas de mesmo nome com um grupo em cada lado: tipo → categoria → grupo. Vale antes de `grupos`.
    #[serde(default)]
    pub grupos_do_tipo: HashMap<String, HashMap<String, String>>,
    /// Arquivo original guardado (`arquivos_enviados.id`), para rastrear e reler.
    #[serde(default)]
    pub arquivo_id: Option<i64>,
    /// Como foi lido: impressão da estrutura e versão do mapeamento.
    #[serde(default)]
    pub leitura: Option<Value>,
}

pub struct ExtratorPlanilhaLida;

#[async_trait::async_trait]
impl Extrator for ExtratorPlanilhaLida {
    async fn extrair(&mut self, entrada: &Entrada) -> Result<Extracao, ErroFonte> {
        let Entrada::Arquivo { bytes, .. } = entrada else {
            return Err(ErroFonte::Entrada("a planilha lida chega como arquivo".into()));
        };
        let p: Pacote = serde_json::from_slice(bytes).map_err(|e| ErroFonte::Arquivo(format!("leitura inválida: {e}")))?;
        Ok(registros(&p))
    }
}

/// Um registro bruto por lançamento lido. O id vem do CONTEÚDO (data, tipo,
/// valor, descrição, conta, contraparte), não da posição nem do nome do
/// arquivo: reenviar, renomear ou inserir linhas não duplica. Linhas idênticas
/// no mesmo envio recebem #1, #2… O envio substitui os meses que traz.
pub fn registros(p: &Pacote) -> Extracao {
    let mut vistos: BTreeMap<String, usize> = BTreeMap::new();
    let mut comps: std::collections::BTreeSet<String> = Default::default();
    let n = |s: &Option<String>| s.as_deref().map(normalizar_texto).unwrap_or_default();
    let registros = p
        .lancamentos
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let local = l.local.clone().unwrap_or_else(|| format!("item {}", i + 1));
            comps.insert(l.data_competencia.chars().take(7).collect());
            let conteudo = format!("{}|{}|{}|{}|{}|{}", l.data_competencia, l.tipo, l.centavos, n(&l.descricao), n(&l.categoria), n(&l.contraparte));
            let ocorrencia = vistos.entry(conteudo.clone()).or_default();
            *ocorrencia += 1;
            let base = format!("{conteudo}#{ocorrencia}");
            let grupo = l.categoria.as_ref().and_then(|c| p.grupos_do_tipo.get(&l.tipo).and_then(|g| g.get(c)).or_else(|| p.grupos.get(c))).cloned();
            RegistroBruto {
                entidade: "linha_planilha".into(),
                id_externo: format!("pl:{}", &sha256_hex(base.as_bytes())[..24]),
                payload: json!({
                    "arquivo": p.arquivo,
                    "arquivo_id": p.arquivo_id,
                    "leitura": p.leitura,
                    "local": local,
                    "bruto": l.bruto.clone().unwrap_or(Value::Null),
                    "lida": {
                        "tipo": l.tipo,
                        "data_competencia": l.data_competencia,
                        "data_vencimento": l.data_vencimento,
                        "data_pagamento": l.data_pagamento,
                        "centavos": l.centavos,
                        "status": l.status,
                        "descricao": l.descricao,
                        "categoria": l.categoria,
                        "grupo": grupo,
                        "contraparte": l.contraparte,
                    }
                }),
            }
        })
        .collect();
    Extracao { registros, substituir_competencias: Some(comps.into_iter().collect()), ..Default::default() }
}

#[derive(Deserialize)]
struct Lida {
    tipo: String,
    data_competencia: String,
    #[serde(default)]
    data_vencimento: Option<String>,
    #[serde(default)]
    data_pagamento: Option<String>,
    centavos: i64,
    status: String,
    #[serde(default)]
    descricao: Option<String>,
    #[serde(default)]
    categoria: Option<String>,
    #[serde(default)]
    grupo: Option<String>,
    #[serde(default)]
    contraparte: Option<String>,
}

pub fn normalizar(r: &RegistroBruto, _ctx: &Contexto) -> Result<Vec<Padronizado>, String> {
    let l: Lida = serde_json::from_value(r.payload.get("lida").cloned().unwrap_or(Value::Null)).map_err(|e| format!("linha lida inválida: {e}"))?;
    if l.tipo != "receita" && l.tipo != "despesa" {
        return Err(format!("tipo inválido: {}", l.tipo));
    }
    if l.centavos < 0 {
        return Err("valor negativo na linha lida".into());
    }
    let status = match l.status.as_str() {
        "quitado" | "aberto" | "cancelado" => l.status.clone(),
        _ => "quitado".into(),
    };
    let mut saida = Vec::new();
    let categoria = l.categoria.as_ref().filter(|c| !c.trim().is_empty()).map(|nome| {
        let id = format!("cat-{}:{}", l.tipo, normalizar_texto(nome));
        saida.push(Padronizado::Categoria(Categoria {
            id_externo: id.clone(),
            // "Farinha e Insumos " e "farinha e insumos" têm o mesmo id: o nome vai sem espaço sobrando
            nome: nome.split_whitespace().collect::<Vec<_>>().join(" "),
            tipo: l.tipo.clone(),
            grupo_sugerido: l.grupo.clone(),
        }));
        id
    });
    let contraparte = l.contraparte.as_ref().filter(|c| !c.trim().is_empty()).map(|nome| {
        let id = format!("cp:{}", normalizar_texto(nome));
        saida.push(Padronizado::Contraparte(Contraparte { id_externo: id.clone(), nome: nome.clone(), documento: None }));
        id
    });
    let pagamento = if status == "quitado" { l.data_pagamento.clone().or_else(|| l.data_vencimento.clone()).or_else(|| Some(l.data_competencia.clone())) } else { None };
    saida.push(Padronizado::Lancamento(Lancamento {
        id_externo: r.id_externo.clone(),
        tipo: l.tipo,
        descricao: l.descricao,
        valor: l.centavos as f64 / 100.0,
        valor_pago: None,
        data_competencia: l.data_competencia,
        data_vencimento: l.data_vencimento,
        data_pagamento: pagamento,
        status,
        categoria,
        conta_bancaria: None,
        contraparte,
        documento: None,
    }));
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn lanc(local: &str, tipo: &str, centavos: i64, cat: &str) -> motor::livro::Lancamento {
        motor::livro::Lancamento {
            id: 1,
            tipo: tipo.into(),
            data_competencia: "2026-11-05".into(),
            data_vencimento: None,
            data_pagamento: None,
            centavos,
            centavos_pagos: None,
            status: "quitado".into(),
            descricao: Some("PAG ALUGUEL".into()),
            categoria: Some(cat.into()),
            contraparte: Some("Imobiliária X".into()),
            fonte: "planilha".into(),
            local: Some(local.into()),
            bruto: Some(json!({"A": "05/11", "B": "PAG ALUGUEL", "C": "-3.000,00"})),
            conta_bancaria: None,
        }
    }

    #[test]
    fn grava_grupo_da_leitura_e_ids_estaveis() {
        let p = Pacote {
            arquivo: "padaria pão.xlsx".into(),
            lancamentos: vec![lanc("Caixa!L5", "despesa", 300000, "Aluguel"), lanc("Caixa!L6", "receita", 12345, "Venda de pães")],
            grupos: BTreeMap::from([("Aluguel".into(), "despesas_operacionais".into()), ("Venda de pães".into(), "receita_bruta".into())]),
            grupos_do_tipo: HashMap::from([("receita".into(), HashMap::from([("Aluguel".into(), "outras_receitas".into())]))]),
            arquivo_id: None,
            leitura: None,
        };
        let a = registros(&p);
        let b = registros(&p);
        assert_eq!(a.registros.len(), 2);
        assert_eq!(a.registros[0].id_externo, b.registros[0].id_externo);
        assert_ne!(a.registros[0].id_externo, a.registros[1].id_externo);
        assert_eq!(a.registros[0].payload["bruto"]["C"], "-3.000,00");
        assert_eq!(a.substituir_competencias.as_deref(), Some(&["2026-11".to_string()][..]));
        // o grupo do outro lado da conta não vale para este
        assert_eq!(a.registros[0].payload["lida"]["grupo"], "despesas_operacionais");
        let recebido = Pacote { lancamentos: vec![lanc("Caixa!L7", "receita", 100, "Aluguel")], arquivo: String::new(), grupos: p.grupos.clone(), grupos_do_tipo: p.grupos_do_tipo.clone(), arquivo_id: None, leitura: None };
        assert_eq!(registros(&recebido).registros[0].payload["lida"]["grupo"], "outras_receitas");
        // a mesma linha em outra posição e outro arquivo: mesmo id
        let mut movida = Pacote { arquivo: "outro nome.xlsx".into(), lancamentos: p.lancamentos.iter().rev().cloned().collect(), grupos: p.grupos.clone(), grupos_do_tipo: p.grupos_do_tipo.clone(), arquivo_id: None, leitura: None };
        movida.lancamentos[1].local = Some("Caixa!L40".into());
        let c = registros(&movida);
        assert_eq!(c.registros[1].id_externo, a.registros[0].id_externo);
        // duas linhas idênticas: ids diferentes e estáveis
        movida.lancamentos.push(movida.lancamentos[1].clone());
        let d = registros(&movida);
        assert_ne!(d.registros[1].id_externo, d.registros[2].id_externo);
        let itens = normalizar(&a.registros[0], &Contexto::default()).unwrap();
        let cat = itens.iter().find_map(|i| if let Padronizado::Categoria(c) = i { Some(c) } else { None }).unwrap();
        assert_eq!(cat.grupo_sugerido.as_deref(), Some("despesas_operacionais"));
        let l = itens.iter().find_map(|i| if let Padronizado::Lancamento(l) = i { Some(l) } else { None }).unwrap();
        assert_eq!((l.tipo.as_str(), l.valor), ("despesa", 3000.0));
        assert_eq!(l.data_pagamento.as_deref(), Some("2026-11-05"));
    }
}
