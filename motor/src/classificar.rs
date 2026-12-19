//! Classificação automática de categorias em grupos da DRE por palavras-chave.
//! É um ponto de partida: o contador pode corrigir (grupo_dre_manual = 1) e a
//! ingestão nunca sobrescreve uma classificação manual.

use crate::util::normalizar_texto;

/// Grupos da DRE gerencial, na ordem de apresentação, com rótulo.
pub const GRUPOS_DRE: &[(&str, &str)] = &[
    ("receita_bruta", "Receita bruta"),
    ("deducoes", "Deduções da receita"),
    ("custos", "Custos (CMV/CSP)"),
    ("despesas_operacionais", "Despesas operacionais"),
    ("receitas_financeiras", "Receitas financeiras"),
    ("despesas_financeiras", "Despesas financeiras"),
    ("impostos_sobre_lucro", "IRPJ e CSLL"),
    ("outras_receitas", "Outras receitas"),
    ("outras_despesas", "Outras despesas"),
    ("nao_classificado", "Não classificado"),
];

pub fn rotulo_grupo(grupo: &str) -> &str {
    GRUPOS_DRE
        .iter()
        .find(|(g, _)| *g == grupo)
        .map(|(_, r)| *r)
        .unwrap_or(grupo)
}

/// Grupo aceito numa classificação vinda de fora (IA, contador): os da DRE
/// e "nao_operacional" (fora do resultado).
pub fn grupo_valido(g: &str) -> bool {
    g == "nao_operacional" || GRUPOS_DRE.iter().any(|(x, _)| *x == g)
}

/// Tipo que o grupo impõe: receita bruta é receita, custo é despesa…
/// `None` para os neutros (não operacional, não classificado).
pub fn tipo_do_grupo(g: &str) -> Option<&'static str> {
    match g {
        "receita_bruta" | "receitas_financeiras" | "outras_receitas" => Some("receita"),
        "deducoes" | "custos" | "despesas_operacionais" | "despesas_financeiras" | "impostos_sobre_lucro" | "outras_despesas" => Some("despesa"),
        _ => None,
    }
}

/// Verdadeiro se alguma palavra-chave aparece como palavra (ou início de
/// palavra) no nome normalizado.
fn tem(nome: &str, chaves: &[&str]) -> bool {
    let com_bordas = format!(" {nome} ");
    chaves.iter().any(|c| com_bordas.contains(&format!(" {c}")))
}

/// Classifica uma categoria pelo nome e tipo (receita | despesa).
pub fn classificar(nome: &str, tipo: &str) -> &'static str {
    let n = normalizar_texto(nome);
    // rendimento de aplicação é receita financeira (a aplicação em si é que fica fora do resultado)
    if tipo == "receita" && tem(&n, &["rendimento"]) {
        return "receitas_financeiras";
    }
    if tem(
        &n,
        &["transferencia", "aporte", "emprestimo", "financiamento", "distribuicao de lucro", "resgate", "aplicacao"],
    ) {
        return "nao_operacional";
    }
    if tem(&n, &["irpj", "csll", "imposto de renda", "contribuicao social"]) {
        return "impostos_sobre_lucro";
    }
    if tipo == "receita" {
        if tem(&n, &["juros", "rendimento", "receita financeira", "desconto obtido", "desconto recebido"]) {
            return "receitas_financeiras";
        }
        if tem(&n, &["venda", "receita", "servico", "faturamento", "honorario", "mensalidade", "comissao recebida"]) {
            return "receita_bruta";
        }
        if tem(&n, &["outras receitas", "reembolso", "ressarcimento", "venda de ativo"]) {
            return "outras_receitas";
        }
        return "nao_classificado";
    }
    // despesas
    if tem(
        &n,
        &["simples", "das", "icms", "iss", "pis", "cofins", "ipi", "devolucao", "devolucoes", "imposto sobre venda", "impostos sobre venda"],
    ) {
        return "deducoes";
    }
    if tem(&n, &["juros", "tarifa", "iof", "despesa bancaria", "despesas bancarias", "multa", "despesa financeira", "taxa de cartao", "antecipacao"]) {
        return "despesas_financeiras";
    }
    if tem(
        &n,
        &["cmv", "custo", "mercadoria", "materia prima", "insumo", "fornecedor", "compra", "embalage", "frete sobre compra", "subcontrat"],
    ) {
        return "custos";
    }
    if tem(
        &n,
        &[
            "salario", "folha", "pro labore", "prolabore", "inss", "fgts", "ferias", "13", "beneficio", "vale",
            "aluguel", "condominio", "energia", "luz", "agua", "telefone", "internet", "marketing", "publicidade",
            "propaganda", "software", "sistema", "assinatura", "contabil", "contabilidade", "honorario", "manutencao",
            "limpeza", "seguro", "combustivel", "viagem", "material de escritorio", "escritorio", "despesa administrativa",
            "despesas administrativas", "frete", "servicos de terceiros", "consultoria", "treinamento", "iptu", "taxa",
        ],
    ) {
        return "despesas_operacionais";
    }
    if tem(&n, &["outras despesas", "perda", "doacao"]) {
        return "outras_despesas";
    }
    "nao_classificado"
}

#[cfg(test)]
mod testes {
    use super::classificar;

    #[test]
    fn classifica_por_palavra_chave() {
        assert_eq!(classificar("Vendas de mercadorias", "receita"), "receita_bruta");
        assert_eq!(classificar("Receita de serviços", "receita"), "receita_bruta");
        assert_eq!(classificar("Rendimentos de aplicação", "receita"), "receitas_financeiras");
        assert_eq!(classificar("Aplicação financeira", "despesa"), "nao_operacional");
        assert_eq!(classificar("Juros recebidos", "receita"), "receitas_financeiras");
        assert_eq!(classificar("DAS - Simples Nacional", "despesa"), "deducoes");
        assert_eq!(classificar("ICMS sobre vendas", "despesa"), "deducoes");
        assert_eq!(classificar("Compra de mercadorias", "despesa"), "custos");
        assert_eq!(classificar("Matéria-prima", "despesa"), "custos");
        assert_eq!(classificar("Salários", "despesa"), "despesas_operacionais");
        assert_eq!(classificar("Pró-labore", "despesa"), "despesas_operacionais");
        assert_eq!(classificar("Energia elétrica", "despesa"), "despesas_operacionais");
        assert_eq!(classificar("Tarifas bancárias", "despesa"), "despesas_financeiras");
        assert_eq!(classificar("IRPJ", "despesa"), "impostos_sobre_lucro");
        assert_eq!(classificar("Transferência entre contas", "despesa"), "nao_operacional");
        assert_eq!(classificar("Diversos", "despesa"), "nao_classificado");
    }
}
