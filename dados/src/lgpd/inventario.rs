//! O destino de cada tabela do banco na exportação e na exclusão de uma empresa.
//!
//! O teste `toda_tabela_do_banco_esta_classificada` lê o esquema real e falha quando uma tabela
//! nova não entra aqui: quem cria a tabela decide, no mesmo commit, o que acontece com ela.

/// O que a exportação faz com a tabela.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Exportacao {
    /// Sai em `dados/<tabela>.json`: as linhas em que a condição vale (`?1` = id da empresa).
    Exporta(&'static str),
    /// Não sai, e por quê (o motivo vai no LEIA-ME do arquivo exportado).
    NaoExporta(&'static str),
}

/// O que a exclusão faz com a tabela.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Exclusao {
    /// Sai junto com a empresa, pelas chaves estrangeiras (ON DELETE CASCADE).
    Apaga,
    /// É do escritório inteiro: as linhas (ou os trechos) da empresa saem por regra própria e o
    /// que sobrar com o nome ou o CNPJ dela é trocado por `[empresa excluída]`.
    Limpa(&'static str),
    /// Não é tocada, e por quê.
    Guarda(&'static str),
}

pub struct Tabela {
    pub nome: &'static str,
    pub exportacao: Exportacao,
    pub exclusao: Exclusao,
}

use Exclusao::{Apaga, Guarda, Limpa};
use Exportacao::{Exporta, NaoExporta};

const DELA: Exportacao = Exporta("cliente_id = ?1");
const DERIVADA: Exportacao = NaoExporta("soma calculada a partir dos lançamentos, que saem");
const CONTROLE: Exportacao = NaoExporta("controle interno do sistema, sem conteúdo da empresa");
const ACESSO: Exportacao = NaoExporta("segredo de acesso");
const DO_ESCRITORIO: Exportacao = NaoExporta("é do escritório, não da empresa");
const MEDICAO: Exportacao = NaoExporta("medição interna do escritório");
const SEM_DADO: Exclusao = Guarda("não tem dado de empresa");
const ESCRITORIO: Exclusao = Guarda("é do escritório, não da empresa");

const fn t(nome: &'static str, exportacao: Exportacao, exclusao: Exclusao) -> Tabela {
    Tabela { nome, exportacao, exclusao }
}

pub const TABELAS: &[Tabela] = &[
    // cadastro e dados
    t("clientes", Exporta("id = ?1"), Apaga),
    t("fontes", DELA, Apaga),
    t("ingestoes", DELA, Apaga),
    t("registros_brutos", DELA, Apaga),
    t("categorias", DELA, Apaga),
    t("contas_bancarias", DELA, Apaga),
    t("contrapartes", DELA, Apaga),
    t("lancamentos", DELA, Apaga),
    t("movimentos_bancarios", DELA, Apaga),
    t("conciliacoes_rejeitadas", Exporta("lancamento_id IN (SELECT id FROM lancamentos WHERE cliente_id = ?1)"), Apaga),
    t("notas_fiscais", DELA, Apaga),
    t("notas_itens", DELA, Apaga),
    t("notas_canceladas", DELA, Apaga),
    t("orcamentos", DELA, Apaga),
    t("exclusoes_origem", DELA, Apaga),
    t("duplicidades", DELA, Apaga),
    t("conferencias_dados", DELA, Apaga),
    t("arquivo_clientes", DELA, Apaga),
    // migração da carteira (L9): o que cada importação fez na empresa (os valores de antes e depois
    // são da própria empresa, inclusive o contato do responsável, que é dado pessoal)
    t("carteira_importacao_clientes", DELA, Apaga),
    // trabalho do escritório sobre a empresa
    t("fechamentos", DELA, Apaga),
    t("fechamento_reaberturas", DELA, Apaga),
    t("fechamento_edicoes", Exporta("fechamento_id IN (SELECT id FROM fechamentos WHERE cliente_id = ?1)"), Apaga),
    t("ajustes_contabeis", DELA, Apaga),
    t("papeis_trabalho", DELA, Apaga),
    t("papeis_itens", Exporta("papel_id IN (SELECT id FROM papeis_trabalho WHERE cliente_id = ?1)"), Apaga),
    t("checklist_itens", DELA, Apaga),
    t("acoes_propostas", DELA, Apaga),
    t("oportunidades_decisoes", DELA, Apaga),
    t("anotacoes", DELA, Apaga),
    t("dominio_contas", DELA, Apaga),
    t("exportacoes_contabeis", DELA, Apaga),
    t("pedidos_pendencia", DELA, Apaga),
    t("pedido_respostas", DELA, Apaga),
    t("guias", DELA, Apaga),
    // honorários do escritório com a empresa (L8): a cobrança é da relação com ela
    t("honorarios", DELA, Apaga),
    t("honorarios_extras", DELA, Apaga),
    t("cobrancas", DELA, Apaga),
    t("pedido_devolucoes", DELA, Apaga),
    t("avisos", DELA, Apaga),
    t("usuarios", DELA, Apaga),
    // derivadas e controle
    t("agregado_mensal", DERIVADA, Apaga),
    t("agregado_contabil", DERIVADA, Apaga),
    t("varreduras", CONTROLE, Apaga),
    t("alertas_dados", CONTROLE, Apaga),
    // acesso das pessoas da empresa
    t("sessoes", ACESSO, Apaga),
    t("tokens_api", ACESSO, Apaga),
    t("tokens_conta", ACESSO, Apaga),
    t("codigos_recuperacao", ACESSO, Apaga),
    // certificado digital A1 do cliente (notas direto do governo)
    t("certificados_cliente", ACESSO, Apaga),
    t("notas_governo", CONTROLE, Apaga),
    t("notas_governo_resumos", DELA, Apaga),
    // extrato por e-mail (L5): o endereço é a credencial de entrada; mensagens e remetentes são da empresa
    t("email_entrada_enderecos", ACESSO, Apaga),
    t("email_entrada_remetentes", DELA, Apaga),
    t("email_entrada_mensagens", DELA, Apaga),
    // resumo da folha importado (L7)
    t("folhas_importadas", DELA, Apaga),
    // do escritório inteiro, com trechos de várias empresas
    t("conversas", DELA, Limpa("apaga as da empresa e todas as conversas do escritório todo")),
    t(
        "perguntas",
        Exporta("conversa_id IN (SELECT id FROM conversas WHERE cliente_id = ?1)"),
        Limpa("sai com a conversa"),
    ),
    // a exportação traz só o trecho da empresa (ver `exportacao::TRECHOS`)
    t("lotes_fechamento", NaoExporta("é de várias empresas; o trecho desta sai em `lotes_fechamento_desta_empresa.json`"), Limpa("tira a empresa da lista de resultados")),
    t("preparos", NaoExporta("é de várias empresas; o trecho desta sai em `preparos_desta_empresa.json`"), Limpa("tira a empresa da lista de resultados")),
    t("arquivos_enviados", Exporta("id IN (SELECT arquivo_id FROM arquivo_clientes WHERE cliente_id = ?1)"), Limpa("apaga os arquivos que trazem dados da empresa, inclusive os que também trazem os de outra")),
    t("importacoes", NaoExporta("registro da leitura da planilha, que pode trazer outras empresas; o que entrou sai nas outras tabelas"), Limpa("apaga as que leram dados da empresa")),
    t("leituras_memorizadas", DO_ESCRITORIO, Limpa("tira a empresa das sugestões; o desenho da planilha fica")),
    // migração da carteira: a estrutura do arquivo (colunas e nomes de regime) e o lote (arquivo, quem, contagens)
    t("carteira_leituras", DO_ESCRITORIO, Limpa("só texto que cite a empresa (nome do arquivo de exemplo); o desenho do arquivo fica")),
    t("carteira_importacoes", DO_ESCRITORIO, Limpa("só texto que cite a empresa (nome do arquivo); o lote e as contagens ficam")),
    t("classes_memorizadas", DO_ESCRITORIO, Limpa("apaga a conta que leva o nome da empresa")),
    t("rotinas", DO_ESCRITORIO, Limpa("tira a empresa do plano; sem nenhuma outra, a rotina sai")),
    t("rotina_execucoes", DO_ESCRITORIO, Limpa("só texto que cite a empresa")),
    t("checklist_modelo", DO_ESCRITORIO, Limpa("só texto que cite a empresa")),
    t("emails_sistema", NaoExporta("correio do escritório"), Limpa("apaga os que citam a empresa e os das pessoas dela")),
    t("piloto_eventos", MEDICAO, Limpa("fica a contagem, sem a empresa")),
    t("piloto_ocorrencias", MEDICAO, Limpa("fica a contagem (critério de parada do piloto), sem o texto")),
    t("piloto_linha_de_base", MEDICAO, Limpa("apaga a da empresa")),
    t("uso_ia", NaoExporta("custo da IA para o escritório"), Limpa("ficam tokens e custo, sem a empresa")),
    t(
        "auditoria",
        NaoExporta("registro de segurança do escritório, com e-mails da equipe"),
        Limpa("ficam quem, quando, a ação e o id da empresa; saem o detalhe e o e-mail das pessoas dela"),
    ),
    // do escritório
    t("escritorios", DO_ESCRITORIO, ESCRITORIO),
    t("marca_escritorio", DO_ESCRITORIO, ESCRITORIO),
    t("configuracao_escritorio", DO_ESCRITORIO, ESCRITORIO),
    t("pix_escritorio", DO_ESCRITORIO, ESCRITORIO),
    t("piloto_configuracao", MEDICAO, ESCRITORIO),
    // do sistema
    t("benchmark_referencia", CONTROLE, SEM_DADO),
    t("regras_aplicadas", CONTROLE, SEM_DADO),
    t("retencao_execucoes", CONTROLE, SEM_DADO),
];

/// Colunas que nunca saem numa exportação.
pub const SEGREDOS: &[&str] = &[
    "config_cifrada",
    "identidade_cifrada",
    "senha_hash",
    "falhas_login",
    "bloqueado_ate",
    "totp_segredo",
    "totp_ultimo_passo",
    "link_hash",
    "link_cifrado",
];

/// Conteúdo binário: sai como arquivo na mesma exportação, não dentro do JSON.
pub const BINARIOS: &[&str] = &["anexo_bytes", "bytes", "arquivo"];
