//! Modelo comum a todos os plugins: registro bruto (camada 1) e registros
//! padronizados (camada 2).
//!
//! Referências entre registros padronizados usam o `id_externo` da própria
//! fonte (ex.: o lançamento aponta para a categoria "1.01.02" do Omie); o
//! pipeline resolve para os ids do banco por (fonte_id, id_externo).
//! Valores monetários: f64 com 2 casas, sempre positivos (sentido em `tipo`).

use serde::{Deserialize, Serialize};

/// Um registro exatamente como veio da fonte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistroBruto {
    /// Tipo do registro na fonte: conta_receber, linha_planilha, transacao_ofx, nfe...
    pub entidade: String,
    /// Identificador estável na fonte (mesmo registro → mesmo id em toda ingestão).
    pub id_externo: String,
    pub payload: serde_json::Value,
}

/// Dados de contexto que o normalizador pode precisar (nunca credenciais).
#[derive(Debug, Clone, Default)]
pub struct Contexto {
    /// CNPJ do cliente, sem pontuação: decide se uma nota é de venda ou de compra.
    pub cliente_cnpj: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Categoria {
    pub id_externo: String,
    pub nome: String,
    /// receita | despesa
    pub tipo: String,
    /// Grupo da DRE sugerido na leitura (IA ou contador). Sem ele, valem as
    /// regras de palavras-chave. Uma reclassificação manual sempre prevalece.
    pub grupo_sugerido: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContaBancaria {
    pub id_externo: String,
    pub nome: String,
    pub banco: Option<String>,
    pub agencia: Option<String>,
    pub numero: Option<String>,
    pub saldo_inicial: f64,
    pub data_saldo_inicial: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Contraparte {
    pub id_externo: String,
    pub nome: String,
    pub documento: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lancamento {
    pub id_externo: String,
    /// receita | despesa
    pub tipo: String,
    pub descricao: Option<String>,
    pub valor: f64,
    pub valor_pago: Option<f64>,
    pub data_competencia: String,
    pub data_vencimento: Option<String>,
    pub data_pagamento: Option<String>,
    /// aberto | quitado | cancelado
    pub status: String,
    /// id_externo da categoria na mesma fonte
    pub categoria: Option<String>,
    pub conta_bancaria: Option<String>,
    pub contraparte: Option<String>,
    pub documento: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Movimento {
    pub id_externo: String,
    pub conta_bancaria: Option<String>,
    pub data: String,
    /// credito | debito
    pub tipo: String,
    pub valor: f64,
    pub descricao: Option<String>,
    /// banco (extrato de verdade) | erp (lançado ou baixado no ERP: não concilia nem soma no caixa)
    pub origem: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NotaFiscal {
    pub id_externo: String,
    pub chave: Option<String>,
    pub numero: Option<String>,
    pub serie: Option<String>,
    /// nfe | nfce | nfse
    pub modelo: Option<String>,
    /// saida | entrada
    pub tipo: String,
    pub data_emissao: String,
    pub valor_total: f64,
    pub valor_impostos: Option<f64>,
    /// autorizada | cancelada | substituida | homologacao | nao_autorizada | de_terceiros | sem_valor
    pub situacao: Option<String>,
    pub contraparte: Option<String>,
    /// Venda e compra líquidas do cliente pelos itens (devolução = negativo); `None` quando a
    /// fonte só informa o total.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub venda_centavos: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compra_centavos: Option<i64>,
    /// Itens de venda, juntos por classificação fiscal.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub itens: Vec<ItemNota>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItemNota {
    pub cfop: Option<String>,
    pub ncm: Option<String>,
    /// CSOSN ou CST do ICMS
    pub icms: Option<String>,
    /// CST do PIS
    pub pis: Option<String>,
    pub servico: Option<String>,
    pub iss_retido: bool,
    pub centavos: i64,
}

/// Aviso de que uma nota não vale mais; pode chegar antes dela.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NotaCancelada {
    /// `id_externo` da nota (a chave de acesso, na NF-e).
    pub nota: String,
    /// cancelada | substituida
    pub motivo: String,
}

/// Registro no modelo contábil padronizado (espelha as tabelas da camada 2).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "entidade", rename_all = "snake_case")]
pub enum Padronizado {
    Categoria(Categoria),
    ContaBancaria(ContaBancaria),
    Contraparte(Contraparte),
    Lancamento(Lancamento),
    Movimento(Movimento),
    NotaFiscal(NotaFiscal),
    NotaCancelada(NotaCancelada),
}

impl Padronizado {
    /// Ordem de gravação: cadastros antes dos fatos que os referenciam.
    pub fn ordem(&self) -> u8 {
        match self {
            Padronizado::Categoria(_) => 0,
            Padronizado::ContaBancaria(_) => 1,
            Padronizado::Contraparte(_) => 2,
            Padronizado::Lancamento(_) => 3,
            Padronizado::Movimento(_) => 4,
            Padronizado::NotaFiscal(_) => 5,
            Padronizado::NotaCancelada(_) => 6,
        }
    }

    /// Nome da tabela de destino.
    pub fn tabela(&self) -> &'static str {
        match self {
            Padronizado::Categoria(_) => "categorias",
            Padronizado::ContaBancaria(_) => "contas_bancarias",
            Padronizado::Contraparte(_) => "contrapartes",
            Padronizado::Lancamento(_) => "lancamentos",
            Padronizado::Movimento(_) => "movimentos_bancarios",
            Padronizado::NotaFiscal(_) => "notas_fiscais",
            Padronizado::NotaCancelada(_) => "notas_canceladas",
        }
    }
}
