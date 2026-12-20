//! Leitura de planilha com IA (servidor). A IA LÊ, não calcula:
//!  - olha uma amostra e devolve o MAPEAMENTO (onde está data, valor, conta…),
//!    que o motor aplica a TODAS as linhas (`motor::planilha::aplicar`);
//!  - classifica as contas nos grupos da DRE.
//!
//! Os mesmos pedidos da versão no navegador (`frontend/src/local/ia.ts`).
//! Tudo o que volta é validado em código: grupo fora da lista é ignorado e
//! o grupo manda no tipo (receita bruta é receita, custo é despesa).

use std::collections::HashMap;

use anthropic::types::beta::messages::{BetaEffortLevel, BetaFallbacksParam, BetaMessageParam, BetaOutputConfig, BetaThinkingConfigAdaptive, MessageCreateParams};
use motor::classificar::{grupo_valido, tipo_do_grupo};
use motor::planilha::{CAMPOS_AJUSTAVEIS, Chave, Classe, Mapeamento, Suspeita, ajustar};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use sqlx::SqlitePool;

use super::{BETA_FALLBACK, Ia};

pub const GRUPOS: &[(&str, &str)] = &[
    ("receita_bruta", "Receita bruta (vendas, serviços)"),
    ("deducoes", "Deduções da receita (impostos sobre venda: DAS/Simples, ICMS, ISS, PIS, COFINS; devoluções)"),
    ("custos", "Custos (CMV/CSP: mercadoria, insumos, matéria-prima, subcontratação ligada à venda)"),
    ("despesas_operacionais", "Despesas operacionais (aluguel, salários, pró-labore, energia, marketing, software, contador…)"),
    ("receitas_financeiras", "Receitas financeiras (rendimentos, juros recebidos)"),
    ("despesas_financeiras", "Despesas financeiras (tarifas, juros pagos, IOF, taxas de cartão)"),
    ("impostos_sobre_lucro", "IRPJ e CSLL"),
    ("outras_receitas", "Outras receitas"),
    ("outras_despesas", "Outras despesas"),
    ("nao_operacional", "Não operacional (transferências entre contas, aportes, empréstimos, distribuição de lucros)"),
];

const FORMATO_MAPEAMENTO: &str = r#"Formato do mapeamento (JSON):
{
  "empresa": "nome da empresa se o arquivo inteiro for de uma só (ou null)",
  "tabelas": [ {
    "aba": "nome exato da aba",
    "formato": "lancamentos" (uma linha por movimento) | "matriz_mensal" (linhas = contas, colunas = meses),
    "primeira_linha": número da primeira linha de DADOS (depois do cabeçalho), "ultima_linha": número ou null,
    "empresa": "nome da empresa desta aba" ou null, "coluna_empresa": letra da coluna que traz a empresa em cada linha, ou null,
    "coluna_data": letra (data de competência/emissão; se só houver uma data, ela),
    "coluna_vencimento": letra ou null, "coluna_pagamento": letra ou null,
    "coluna_descricao": letra ou null, "coluna_categoria": letra ou null (plano de contas/categoria/natureza),
    "coluna_contraparte": letra ou null (cliente/fornecedor), "coluna_status": letra ou null (situação: pago, aberto, cancelado),
    "coluna_valor": letra (valor único) ou null, "coluna_entrada": letra ou null, "coluna_saida": letra ou null (quando há duas colunas),
    "coluna_tipo": letra ou null (coluna que diz receita/despesa, C/D, entrada/saída),
    "sinal": "sinal" (negativo = despesa) | "coluna_tipo" | "entrada_saida" | "categoria" (o tipo sai da classificação da conta) | "receita" | "despesa" (tudo de um tipo),
    "valores_receita": ["textos da coluna_tipo que significam receita", ...], "valores_despesa": [...],
    "status_cancelado": ["cancelado", ...], "status_aberto": ["aberto", "a vencer", "pendente", ...],
    "data_mes_primeiro": false (true só se as datas estiverem no formato mês/dia),
    "ignorar_linhas": ["total", "subtotal", "saldo", ...] (palavras que marcam linhas de total/saldo a descartar),
    "coluna_rotulo": letra da coluna com o nome da conta (só matriz_mensal),
    "colunas_meses": [ {"coluna": "B", "competencia": "2026-01"}, ... ] (só matriz_mensal),
    "matriz_tipo_pela_conta": true (matriz: despesas vêm positivas e o tipo sai da conta)
  } ]
}
Colunas por LETRA (A, B, C…), linhas pelo número que aparece em "L12:" na amostra."#;

/// Empresa encontrada pela IA na planilha, com o enquadramento provável.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct EmpresaSugerida {
    pub nome: String,
    #[serde(default)]
    pub atividade: Option<String>,
    #[serde(default)]
    pub anexo_simples: Option<String>,
    #[serde(default)]
    pub regime: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PropostaIa {
    pub mapeamento: Mapeamento,
    #[serde(default)]
    pub empresas: Vec<EmpresaSugerida>,
    #[serde(default)]
    pub observacoes: Vec<String>,
    #[serde(default)]
    pub duvidas: Vec<Duvida>,
}

/// Opção de resposta: o valor que o campo recebe se o contador escolher esta.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct OpcaoDuvida {
    pub rotulo: String,
    pub valor: Value,
}

/// Pergunta da IA quando há duas leituras plausíveis. A primeira opção é a
/// que ela usou; a resposta troca um campo do mapeamento (`motor::planilha::ajustar`).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Duvida {
    pub pergunta: String,
    #[serde(default)]
    pub aba: Option<String>,
    pub campo: String,
    pub opcoes: Vec<OpcaoDuvida>,
}

const TEXTO_DUVIDAS: &str = r#"Dúvidas: se houver DUAS leituras plausíveis e a escolha muda os números (datas dia/mês × mês/dia; qual de duas colunas de data é a competência; se valores positivos são receita ou despesa; onde começam os dados), NÃO chute em silêncio: use no mapeamento a mais provável e pergunte em "duvidas" (no máximo 3, só as que importam):
[{"pergunta": "frase curta para o contador", "aba": "nome da aba", "campo": um de CAMPOS, "opcoes": [{"rotulo": "o que significa", "valor": valor do campo}, ...]}]
A PRIMEIRA opção é a que você usou. Sem dúvida real, "duvidas": []."#;

/// Fica só com dúvidas aplicáveis: campo permitido, aba do mapeamento, opções
/// que o motor aceita (2 a 4) e nenhuma repetida. No máximo 3.
pub fn validar_duvidas(m: &Mapeamento, duvidas: Vec<Duvida>) -> Vec<Duvida> {
    let mut saida: Vec<Duvida> = Vec::new();
    for mut d in duvidas {
        if saida.len() == 3 {
            break;
        }
        if d.aba.is_none() && m.tabelas.len() == 1 {
            d.aba = Some(m.tabelas[0].aba.clone());
        }
        let Some(aba) = d.aba.clone() else { continue };
        if !CAMPOS_AJUSTAVEIS.contains(&d.campo.as_str()) || saida.iter().any(|x| x.aba.as_deref() == Some(aba.as_str()) && x.campo == d.campo) {
            continue;
        }
        let mut vistos: Vec<Value> = Vec::new();
        d.opcoes.retain(|o| {
            let ok = !o.rotulo.trim().is_empty() && !vistos.contains(&o.valor) && ajustar(m, &aba, &d.campo, &o.valor).is_ok();
            if ok {
                vistos.push(o.valor.clone());
            }
            ok
        });
        d.opcoes.truncate(4);
        for o in &mut d.opcoes {
            o.rotulo = o.rotulo.chars().take(120).collect();
        }
        d.pergunta = d.pergunta.chars().take(240).collect();
        if d.opcoes.len() >= 2 && !d.pergunta.trim().is_empty() {
            saida.push(d);
        }
    }
    saida
}

/// Primeiro objeto JSON do texto (a resposta pode vir com cercas de código).
pub(crate) fn extrair_json<T: DeserializeOwned>(texto: &str) -> Result<T, String> {
    let (Some(i), Some(f)) = (texto.find('{'), texto.rfind('}')) else {
        return Err("a IA não devolveu JSON".into());
    };
    serde_json::from_str(&texto[i..=f]).map_err(|e| format!("a IA devolveu um JSON fora do formato: {e}"))
}

/// Para registrar o uso da IA: banco, cliente (se já se sabe) e escritório.
#[derive(Clone, Copy)]
pub struct Uso<'a> {
    pub pool: &'a SqlitePool,
    pub cliente: Option<i64>,
    pub escritorio: Option<i64>,
    /// Importação a que a chamada se refere.
    pub importacao: Option<i64>,
}

async fn pedir(uso: Uso<'_>, ia: &Ia, origem: &'static str, pedido: String) -> Result<String, String> {
    let params = MessageCreateParams::new(ia.modelo.clone(), [BetaMessageParam::user(pedido)], 16000)
        .thinking(BetaThinkingConfigAdaptive::new())
        .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Low))
        .add_beta(BETA_FALLBACK)
        .fallbacks(BetaFallbacksParam::Default);
    let chamada = super::Chamada {
        origem,
        cliente: uso.cliente,
        escritorio: uso.escritorio,
        referencia: uso.importacao.map(|i| format!("importacao:{i}")),
        ..Default::default()
    };
    let inicio = std::time::Instant::now();
    let r = match ia.cliente.beta().messages().create(&params).await {
        Ok(r) => r,
        Err(e) => {
            super::registrar(uso.pool, &chamada, &ia.modelo, inicio, super::Desfecho { erro: Some(e.to_string()), ..Default::default() }).await;
            return Err(format!("a IA não respondeu: {e}"));
        }
    };
    let desfecho = super::Desfecho { usage: Some(&r.usage), parada: r.stop_reason.as_ref().and_then(super::nome_parada), ..Default::default() };
    super::registrar(uso.pool, &chamada, &ia.modelo, inicio, desfecho).await;
    Ok(r.text())
}

/// A IA olha a amostra (e a proposta das regras) e devolve o mapeamento.
pub async fn mapear(uso: Uso<'_>, ia: &Ia, arquivo: &str, amostra: &str, proposta: &Mapeamento) -> Result<PropostaIa, String> {
    let proposta = serde_json::to_string(proposta).map_err(|e| e.to_string())?;
    let campos = CAMPOS_AJUSTAVEIS.join(", ");
    let pedido = format!(
        "Você é um analista contábil que recebe planilhas financeiras de pequenas empresas brasileiras, cada uma de um jeito \
(livro caixa, extrato, contas a pagar e receber, DRE mensal…). Sua tarefa é só ENTENDER A ESTRUTURA: dizer onde está cada \
informação. Você não soma nem calcula nada; um programa vai aplicar o seu mapeamento a todas as linhas e fazer as contas.

Arquivo: {arquivo}

Amostra (cada linha começa com o número da linha; células como COLUNA=valor):
{amostra}

Proposta automática por palavras-chave (pode estar errada; corrija):
{proposta}

{FORMATO_MAPEAMENTO}

Regras:
- Uma tabela por bloco de dados. Abas de resumo/gráfico que só repetem números de outra aba devem ficar de fora (diga isso em observacoes).
- Linhas de total, subtotal, saldo anterior/final e resultado NÃO são lançamentos: liste as palavras em ignorar_linhas.
- Se cada aba for uma empresa diferente, preencha \"empresa\" em cada tabela.
- Para cada empresa encontrada, sugira a atividade e o anexo do Simples Nacional mais provável (I comércio, II indústria, III serviços em geral, V serviços intelectuais com fator R) se parecer empresa do Simples; senão null.

{TEXTO_DUVIDAS}
CAMPOS: {campos}

Responda SOMENTE com JSON:
{{\"duvidas\": [...], \"mapeamento\": {{...}}, \"empresas\": [{{\"nome\": \"...\", \"atividade\": \"...\", \"anexo_simples\": \"I\"|\"II\"|\"III\"|\"IV\"|\"V\"|null, \"regime\": \"simples_nacional\"|\"lucro_presumido\"|\"lucro_real\"|null}}], \"observacoes\": [\"frases curtas sobre o que você percebeu na planilha\"]}}"
    );
    let texto = pedir(uso, ia, "leitura_planilha", pedido).await?;
    let mut p: PropostaIa = extrair_json(&texto)?;
    p.duvidas = validar_duvidas(&p.mapeamento, std::mem::take(&mut p.duvidas));
    Ok(p)
}

/// Autocorreção: o motor aplicou o mapeamento e achou sinais de erro
/// (`motor::planilha::diagnosticar`). A IA vê os sinais e devolve o mapeamento corrigido.
pub async fn corrigir(uso: Uso<'_>, ia: &Ia, arquivo: &str, amostra: &str, atual: &Mapeamento, suspeitas: &[Suspeita], lidas: usize) -> Result<PropostaIa, String> {
    let atual = serde_json::to_string(atual).map_err(|e| e.to_string())?;
    let sinais = suspeitas
        .iter()
        .map(|s| {
            let ex = if s.exemplos.is_empty() { String::new() } else { format!("\n    exemplos: {}", s.exemplos.join(" ; ")) };
            format!("- aba \"{}\": {}{ex}", s.aba, s.mensagem)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let campos = CAMPOS_AJUSTAVEIS.join(", ");
    let pedido = format!(
        "Você mapeou a estrutura de uma planilha financeira e um programa aplicou o seu mapeamento a todas as linhas. \
Ele leu {lidas} lançamento(s), mas a conferência automática achou sinais de que o mapeamento está errado. \
Corrija o mapeamento. Você não soma nem calcula nada: o programa faz as contas.

Arquivo: {arquivo}

Amostra (cada linha começa com o número da linha; células como COLUNA=valor):
{amostra}

Mapeamento que você deu:
{atual}

O que a conferência achou:
{sinais}

{FORMATO_MAPEAMENTO}

{TEXTO_DUVIDAS}
CAMPOS: {campos}

Se o mapeamento estiver certo e os descartes forem legítimos, devolva o mesmo mapeamento e explique em observacoes.
Responda SOMENTE com JSON:
{{\"duvidas\": [...], \"mapeamento\": {{...}}, \"empresas\": [], \"observacoes\": [\"o que você corrigiu\"]}}"
    );
    let texto = pedir(uso, ia, "correcao_planilha", pedido).await?;
    let mut p: PropostaIa = extrair_json(&texto)?;
    p.duvidas = validar_duvidas(&p.mapeamento, std::mem::take(&mut p.duvidas));
    Ok(p)
}

#[derive(Deserialize)]
struct ItemClasse {
    n: usize,
    #[serde(default)]
    categoria: Option<String>,
    grupo: String,
    #[serde(default)]
    tipo: Option<String>,
}

#[derive(Deserialize)]
struct RespostaClasses {
    #[serde(default)]
    itens: Vec<ItemClasse>,
}

/// Aplica as travas de código a uma resposta da IA: grupo válido, tipo pelo grupo.
fn validar_classes(lote: &[Chave], itens: Vec<ItemClasse>, saida: &mut HashMap<String, Classe>) {
    for it in itens {
        let Some(c) = lote.get(it.n) else { continue };
        if !grupo_valido(&it.grupo) || it.grupo == "nao_classificado" {
            continue;
        }
        let tipo = match tipo_do_grupo(&it.grupo) {
            Some(t) => t.to_string(),
            None => match it.tipo.as_deref() {
                Some(t @ ("receita" | "despesa")) => t.to_string(),
                _ if c.tipo.as_deref() == Some("receita") => "receita".into(),
                _ => "despesa".into(),
            },
        };
        let categoria = it.categoria.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| c.rotulo.clone());
        saida.insert(c.chave.clone(), Classe { categoria: Some(categoria.chars().take(80).collect()), grupo: it.grupo, tipo });
    }
}

/// A IA classifica cada conta/descrição num grupo da DRE (lotes de 80).
pub async fn classificar_contas(uso: Uso<'_>, ia: &Ia, atividade: &str, chaves: &[Chave]) -> Result<HashMap<String, Classe>, String> {
    let grupos = GRUPOS.iter().map(|(g, r)| format!("- {g}: {r}")).collect::<Vec<_>>().join("\n");
    let mut saida = HashMap::new();
    for lote in chaves.chunks(80) {
        let itens: Vec<_> = lote
            .iter()
            .enumerate()
            .map(|(i, c)| {
                serde_json::json!({
                    "n": i, "conta": c.rotulo, "tipo_na_planilha": c.tipo,
                    "exemplos": c.exemplos.iter().take(3).collect::<Vec<_>>(),
                    "lancamentos": c.qtd, "regra_sugere": c.sugestao_regra,
                })
            })
            .collect();
        let atividade = if atividade.trim().is_empty() { "atividade não informada" } else { atividade };
        let pedido = format!(
            "Você classifica contas de uma empresa brasileira ({atividade}) na DRE gerencial. Não calcule nada.

Grupos possíveis:
{grupos}

Para cada item, devolva:
- \"categoria\": nome curto e limpo da conta (ex.: \"Aluguel\", \"Venda de pães\", \"Energia elétrica\"). Agrupe descrições parecidas sob o mesmo nome.
- \"grupo\": um dos ids acima.
- \"tipo\": \"receita\" ou \"despesa\" (se tipo_na_planilha vier preenchido com receita/despesa, respeite; \"misto\" ou null você decide).

Itens:
{}

Responda SOMENTE com JSON: {{\"itens\": [{{\"n\": 0, \"categoria\": \"...\", \"grupo\": \"...\", \"tipo\": \"...\"}}]}}",
            serde_json::Value::Array(itens)
        );
        let texto = pedir(uso, ia, "classificacao_planilha", pedido).await?;
        let r: RespostaClasses = extrair_json(&texto)?;
        validar_classes(lote, r.itens, &mut saida);
    }
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn chave(chave: &str, tipo: Option<&str>) -> Chave {
        Chave { chave: chave.into(), rotulo: chave.to_uppercase(), tipo: tipo.map(Into::into), exemplos: vec![], qtd: 1, total: 0.0, sugestao_regra: String::new() }
    }

    #[test]
    fn grupo_manda_no_tipo_e_grupo_invalido_e_ignorado() {
        let lote = vec![chave("vendas", Some("despesa")), chave("aluguel", None), chave("transf", Some("receita")), chave("x", None)];
        let itens: RespostaClasses = extrair_json(
            "```json\n{\"itens\": [
                {\"n\": 0, \"categoria\": \"Vendas\", \"grupo\": \"receita_bruta\", \"tipo\": \"despesa\"},
                {\"n\": 1, \"categoria\": \"Aluguel\", \"grupo\": \"despesas_operacionais\", \"tipo\": \"receita\"},
                {\"n\": 2, \"grupo\": \"nao_operacional\"},
                {\"n\": 3, \"categoria\": \"X\", \"grupo\": \"inventado\", \"tipo\": \"receita\"},
                {\"n\": 9, \"categoria\": \"fora\", \"grupo\": \"custos\"}
            ]}\n```",
        )
        .unwrap();
        let mut s = HashMap::new();
        validar_classes(&lote, itens.itens, &mut s);
        assert_eq!(s["vendas"].tipo, "receita");
        assert_eq!(s["aluguel"].tipo, "despesa");
        assert_eq!((s["transf"].grupo.as_str(), s["transf"].tipo.as_str(), s["transf"].categoria.as_deref()), ("nao_operacional", "receita", Some("TRANSF")));
        assert!(!s.contains_key("x"));
        assert_eq!(s.len(), 3);
    }

    #[test]
    fn proposta_da_ia_vira_mapeamento_do_motor() {
        let p: PropostaIa = extrair_json(
            r#"{"mapeamento": {"empresa": "Padaria Pão LTDA", "tabelas": [{"aba": "Caixa", "formato": "lancamentos", "primeira_linha": 3,
                "coluna_data": "A", "coluna_descricao": "B", "coluna_valor": "C", "sinal": "sinal", "ignorar_linhas": ["total"]}]},
                "empresas": [{"nome": "Padaria Pão LTDA", "atividade": "padaria", "anexo_simples": "I", "regime": "simples_nacional"}],
                "observacoes": ["livro caixa simples"]}"#,
        )
        .unwrap();
        assert_eq!(p.mapeamento.tabelas[0].coluna_valor.as_deref(), Some("C"));
        assert_eq!(p.empresas[0].anexo_simples.as_deref(), Some("I"));
    }
}
