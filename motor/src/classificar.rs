//! Classificação automática de categorias em grupos da DRE por palavras-chave.
//! É um ponto de partida: o contador pode corrigir (grupo_dre_manual = 1) e a
//! ingestão nunca sobrescreve uma classificação manual.

use crate::simples::{e_venda_cancelada, e_venda_estornada};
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

/// 1 se a linha da DRE soma no resultado, −1 se subtrai. O valor mostrado na linha é
/// a contribuição ao resultado vezes este sinal: o estorno (lançamento de sinal
/// contrário ao da conta) abate a linha, em vez de somar.
pub fn sinal_da_linha(grupo: &str) -> i64 {
    if tipo_do_grupo(grupo) == Some("receita") || grupo == "nao_classificado_receita" { 1 } else { -1 }
}

/// Verdadeiro se alguma palavra-chave aparece como palavra (ou início de
/// palavra) no nome normalizado.
fn tem(nome: &str, chaves: &[&str]) -> bool {
    let com_bordas = format!(" {nome} ");
    chaves.iter().any(|c| com_bordas.contains(&format!(" {c}")))
}

/// Como [`tem`], mas só com a palavra inteira: para siglas e palavras curtas, que são o
/// começo de muitas outras ("pis" em "piso", "ipi" em "Ipiranga").
pub fn tem_palavra(nome: &str, chaves: &[&str]) -> bool {
    nome.split(' ').any(|p| chaves.contains(&p))
}

/// "das" é a guia do Simples ou só a preposição ("manutenção das máquinas")? É a guia no começo
/// ou no fim do nome, depois de "guia", "do" ou "no", e antes de um número ou de "simples".
fn e_guia_das(nome: &str) -> bool {
    let p: Vec<&str> = nome.split(' ').collect();
    (0..p.len()).any(|i| {
        p[i] == "das"
            && (i == 0
                || i + 1 == p.len()
                || matches!(p[i - 1], "guia" | "do" | "no")
                || p[i + 1] == "simples"
                || p[i + 1].starts_with(|c: char| c.is_ascii_digit()))
    })
}

/// Classifica uma categoria pelo nome e tipo (receita | despesa). Vale a primeira regra que casar.
pub fn classificar(nome: &str, tipo: &str) -> &'static str {
    let n = normalizar_texto(nome);
    // rendimento de aplicação é receita financeira (a aplicação em si é que fica fora do resultado)
    if tipo == "receita" && tem(&n, &["rendimento"]) {
        return "receitas_financeiras";
    }
    // juros de empréstimo são resultado; o empréstimo não. "Parcela com juros" mistura os dois:
    // fica fora da DRE até o contador separar
    if tem(&n, &["juros"]) && !tem(&n, &["parcela", "prestacao", "prestacoes", "amortizacao", "principal"]) {
        return if tipo == "receita" { "receitas_financeiras" } else { "despesas_financeiras" };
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
        if tem(&n, &["juros", "rendimento", "receita financeira", "receitas financeiras", "desconto obtido", "descontos obtidos", "desconto recebido", "descontos recebidos"]) {
            return "receitas_financeiras";
        }
        // venda de bem da empresa não é receita bruta: não entra no DAS nem no RBT12
        if tem(&n, &["outras receitas", "outra receita", "venda de ativo", "venda do ativo", "imobilizado"]) || (tem(&n, &["venda"]) && tem(&n, &["ativo"])) {
            return "outras_receitas";
        }
        if tem(&n, &["venda", "receita", "servico", "faturamento", "honorario", "mensalidade", "comissao recebida"]) {
            return "receita_bruta";
        }
        if tem(&n, &["reembolso", "ressarcimento"]) {
            return "outras_receitas";
        }
        return "nao_classificado";
    }
    // despesas
    if e_guia_das(&n)
        || tem_palavra(&n, &["icms", "iss", "issqn", "pis", "cofins", "ipi"])
        || tem(&n, &["simples", "devolucao", "devolucoes", "imposto sobre venda", "impostos sobre venda"])
        || e_venda_cancelada(&n)
        || e_venda_estornada(&n)
    {
        return "deducoes";
    }
    if tem_palavra(&n, &["iof"]) || tem(&n, &["juros", "tarifa", "despesa bancaria", "despesas bancarias", "multa", "despesa financeira", "taxa de cartao", "antecipacao"]) {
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

    #[test]
    fn venda_cancelada_abate_a_receita_e_o_que_se_paga_por_ela_nao() {
        for n in ["Venda cancelada", "Vendas canceladas", "Cancelamento de vendas", "Cancelamento de venda", "CANCELAMENTOS DE VENDAS", "Vendas de mercadorias canceladas", "Cancelamento de venda de serviços"] {
            assert_eq!(classificar(n, "despesa"), "deducoes", "{n}");
            assert!(crate::simples::e_devolucao_de_venda(n), "{n}");
        }
        for (n, grupo) in [
            ("Cancelamento de assinatura", "despesas_operacionais"),
            ("Cancelamento de contrato", "nao_classificado"),
            ("Cancelamento de contrato de venda", "nao_classificado"),
            ("Multa por cancelamento de venda", "despesas_financeiras"),
            ("Taxa de cancelamento de vendas", "despesas_operacionais"),
            ("Comissão sobre vendas canceladas", "nao_classificado"),
            ("Frete de vendas canceladas", "despesas_operacionais"),
            ("Cancelamento do sistema de vendas", "despesas_operacionais"),
            ("Cancelamento de compra", "custos"),
            ("Comissão de vendas", "nao_classificado"),
        ] {
            assert_eq!(classificar(n, "despesa"), grupo, "{n}");
            assert!(!crate::simples::e_devolucao_de_venda(n), "{n}");
        }
    }

    #[test]
    fn devolucao_lancada_em_vendas_vai_para_as_deducoes() {
        for n in ["Vendas", "Vendas de mercadorias", "Venda de produtos", "Receita de vendas", "VENDAS À VISTA"] {
            assert_eq!(classificar(n, "receita"), "receita_bruta", "{n}");
            assert_eq!(classificar(n, "despesa"), "deducoes", "{n}");
            assert!(crate::simples::e_venda_estornada(n), "{n}");
            // o DAS ainda não abate (item 44)
            assert!(!crate::simples::e_devolucao_de_venda(n), "{n}");
        }
        for n in ["Comissão de vendas", "Vendas - comissões", "Despesas com vendas", "Custo das vendas", "Venda de ativo", "Vendas - frete", "Impostos sobre vendas", "Vendas - ICMS"] {
            assert!(!crate::simples::e_venda_estornada(n), "{n}");
        }
    }

    #[test]
    fn venda_de_bem_e_outras_receitas_nao_sao_receita_bruta() {
        for n in ["Venda de ativo imobilizado", "Venda de imobilizado", "Venda de bens do ativo", "Outras receitas", "Outras receitas operacionais", "Reembolso"] {
            assert_eq!(classificar(n, "receita"), "outras_receitas", "{n}");
        }
        for n in ["Receitas financeiras", "Outras receitas financeiras", "Descontos obtidos"] {
            assert_eq!(classificar(n, "receita"), "receitas_financeiras", "{n}");
        }
        // o que se vende todo dia segue receita bruta
        for n in ["Venda de veículos", "Vendas", "Receitas de serviços", "Honorários"] {
            assert_eq!(classificar(n, "receita"), "receita_bruta", "{n}");
        }
    }

    #[test]
    fn juros_de_emprestimo_sao_despesa_financeira() {
        assert_eq!(classificar("Juros de empréstimo", "despesa"), "despesas_financeiras");
        assert_eq!(classificar("Empréstimo - juros", "despesa"), "despesas_financeiras");
        assert_eq!(classificar("Juros de empréstimo a sócio", "receita"), "receitas_financeiras");
        // o principal não é despesa; parcela com os dois juntos o contador separa
        for n in ["Empréstimo bancário", "Empréstimo - amortização", "Parcela de empréstimo com juros"] {
            assert_eq!(classificar(n, "despesa"), "nao_operacional", "{n}");
        }
    }

    #[test]
    fn palavra_curta_so_casa_inteira() {
        assert_eq!(classificar("Manutenção das máquinas", "despesa"), "despesas_operacionais");
        assert_eq!(classificar("Aluguel das salas", "despesa"), "despesas_operacionais");
        for n in ["Piso", "Pistola de pintura", "Dash cam", "Combustível Ipiranga"] {
            assert_ne!(classificar(n, "despesa"), "deducoes", "{n}");
        }
        for n in ["DAS", "DAS 10/2026", "Guia DAS", "Pagamento do DAS", "Imposto (DAS)", "Guia DAS outubro", "PIS", "PIS/COFINS", "PIS sobre faturamento", "IPI", "ISS", "ISSQN", "ISS retido"] {
            assert_eq!(classificar(n, "despesa"), "deducoes", "{n}");
        }
    }
}
