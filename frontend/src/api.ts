import { sessaoExpirou, token } from "./sessao";

// Cliente HTTP tipado — espelha docs/contrato-api.md.

export interface Saude {
  ok: boolean;
  ia_configurada: boolean;
  acesso_configurado: boolean;
  cadastro_aberto?: boolean;
  exige_2fa_socio?: boolean;
  modelo: string;
}

export type Papel = "socio" | "analista" | "cliente";

export interface Usuario {
  id: number;
  escritorio_id: number;
  escritorio: string;
  nome: string;
  email: string;
  papel: Papel;
  cliente_id: number | null;
  segundo_fator?: boolean;
  /** Analista com permissão de ver os honorários do escritório (o sócio sempre vê). */
  ve_honorarios?: boolean;
}

export interface Sessao {
  token: string;
  usuario: Usuario;
}

export interface MembroEquipe {
  id: number;
  nome: string;
  email: string;
  papel: Papel;
  cliente_id: number | null;
  ativo: boolean;
  criado_em: string;
  convite_pendente?: boolean;
  /** E-mail do último convite na caixa de saída: só "enviado" quando saiu de fato. */
  convite_envio?: "pendente" | "enviado" | "falhou" | null;
  segundo_fator?: boolean;
  ve_honorarios?: boolean;
}

/** Mensagem que ainda não saiu da caixa de saída. */
export interface NaFila {
  tipo: string;
  canal: string;
  destino: string;
  assunto: string;
  status: "pendente" | "falhou";
  criado_em: string;
  erro: string | null;
}

export interface Envios {
  email_ligado: boolean;
  whatsapp_ligado: boolean;
  fila: NaFila[];
}

export interface RegistroAuditoria {
  em: string;
  usuario_email: string | null;
  metodo: string;
  caminho: string;
  cliente_id: number | null;
  status: number;
  /** O que mudou, de → para (hoje, a edição do cadastro do cliente). */
  detalhe?: string | null;
}

export interface Cliente {
  id: number;
  nome: string;
  cnpj: string | null;
  regime_tributario: string | null;
  segmento: string | null;
  /** AAAA-MM-DD. O RBT12 do 1º ano de atividade usa a média desde ela. */
  data_abertura?: string | null;
}

export interface NovoCliente {
  nome: string;
  cnpj?: string;
  regime_tributario?: string;
  segmento?: string;
  data_abertura?: string;
}

/** O que a troca do CNPJ, do regime ou da data de abertura afeta; vem no 409 antes de salvar. */
export interface EfeitoCadastro {
  muda_regime: boolean;
  /** A data de abertura muda o RBT12 do 1º ano. */
  muda_abertura?: boolean;
  meses_aprovados: string[];
  notas: {
    lidas: number;
    mudam: number;
    de_outras_antes: number;
    de_outras_depois: number;
    vendas_antes_centavos: number;
    vendas_depois_centavos: number;
    meses: string[];
  } | null;
}

export interface PontoSerie {
  competencia: string;
  receita: number;
  despesa: number;
  resultado: number;
}

export interface Resumo {
  competencia: string;
  receita: number;
  despesa: number;
  resultado: number;
  margem: number;
  caixa_entradas: number;
  caixa_saidas: number;
  a_receber_vencido: number;
  a_pagar_vencido: number;
  serie: PontoSerie[];
  qualidade: { sem_categoria: number; movimentos_nao_conciliados: number };
}

export interface CampoConfig {
  nome: string;
  rotulo: string;
  segredo: boolean;
}

export interface Plugin {
  tipo: string;
  nome: string;
  descricao: string;
  modo: "api" | "arquivo";
  campos_config: CampoConfig[];
  extensoes: string[];
}

export interface Fonte {
  id: number;
  tipo: string;
  nome: string;
  status: string;
  ultima_ingestao: string | null;
  agendamento: "manual" | "horaria" | "diaria";
  proxima_execucao: string | null;
  ultimo_erro: string | null;
}

/** Notas direto do governo (certificado A1 do cliente). O certificado nunca volta: só titular, CNPJ e validade. */
export interface CertificadoCliente {
  titular: string;
  documento: string;
  valido_ate: string;
  uf: string;
  enviado_em: string;
  dias_para_vencer: number;
  vence_logo: boolean;
  vencido: boolean;
}
export interface ServicoNotasGoverno {
  servico: "nfe" | "nfse";
  nome: string;
  ultimo_nsu: string;
  ultima_busca: string | null;
  proxima_busca: string | null;
  nao_antes_de: string | null;
  notas_total: number;
  notas_ultima: number;
  resumos_total: number;
  ultimo_erro: string | null;
}
export type SituacaoAnexoEmail = "recusado" | "aguardando" | "importado" | "em_revisao" | "pendencia" | "repetido" | "erro" | "descartado";
export interface AnexoEmail {
  nome: string;
  tipo: "ofx" | "csv" | "xlsx" | "pdf" | null;
  tamanho: number;
  situacao: SituacaoAnexoEmail;
  motivo: string | null;
  ingestao_id: number | null;
  importacao_id: number | null;
  checklist_item_id: number | null;
}
export interface MensagemEmail {
  id: number;
  remetente: string | null;
  assunto: string | null;
  situacao: "importada" | "quarentena" | "aprovada" | "recusada" | "sem_anexo";
  motivo: string | null;
  anexos: AnexoEmail[];
  recebida_em: string;
  decidida_por: string | null;
  decidida_em: string | null;
}
/** Extrato por e-mail encaminhado (L5): o endereço do cliente, quem pode mandar e o que chegou. */
export interface EmailEntrada {
  ligado: boolean;
  dominio_configurado: boolean;
  endereco: string | null;
  parte_local: string;
  remetentes: { id: number; email: string; aprovado_por: string | null; criado_em: string }[];
  mensagens: MensagemEmail[];
  limites: { anexo_mb: number; anexos: number; tipos: string[] };
}
export type CampoFolha = "funcionario" | "proventos" | "descontos" | "inss_empregado" | "irrf" | "liquido" | "inss_empresa" | "fgts" | "provisao_ferias" | "provisao13";
export interface MapeamentoFolha {
  aba: string;
  formato: "colunas" | "rotulos";
  cabecalho: number;
  colunas: Partial<Record<CampoFolha, number>>;
}
/** Valores em centavos, como o motor devolve. */
export interface TotaisFolha {
  proventos: number;
  inss_empregado: number;
  irrf: number;
  outros_descontos: number;
  liquido: number;
  inss_empresa: number;
  fgts: number;
  provisao_ferias: number | null;
  provisao_13: number | null;
  folha_fator_r: number;
}
export interface TituloFolha {
  chave: string;
  descricao: string;
  categoria: string;
  contraparte: string;
  centavos: number;
  data_competencia: string;
  vencimento: string | null;
  debito: string;
  credito: string;
  conta: string;
  regra: string;
}
export interface FolhaImportada {
  id: number;
  competencia: string;
  nome: string;
  funcionarios: number;
  totais: TotaisFolha;
  titulos: TituloFolha[];
  ingestao_id: number | null;
  gravada_por: string | null;
  gravada_em: string;
}
export interface PreviaFolha {
  arquivo_id: number;
  nome: string;
  competencia: string;
  competencia_no_arquivo: string | null;
  mapeamento: MapeamentoFolha;
  cabecalho: string[];
  estrutura: "memoria" | "regras" | "escolhida";
  funcionarios: { nome: string; local: string; valores: Partial<Record<CampoFolha, number>> }[];
  total_do_arquivo: { nome: string; local: string; valores: Partial<Record<CampoFolha, number>> } | null;
  descartes: [string, string][];
  conferencias: { ok: boolean; texto: string }[];
  totais: TotaisFolha | null;
  titulos: TituloFolha[];
  total_titulos: number;
  avisos: string[];
  pode_lancar: boolean;
  ja_lancada: FolhaImportada | null;
}
export interface NotasGoverno {
  certificado: CertificadoCliente | null;
  servicos: ServicoNotasGoverno[];
  resumos_pendentes: number;
}
export interface BuscaNotasGoverno {
  servico: "nfe" | "nfse";
  notas_novas: number;
  resumos_novos: number;
  documentos: number;
  ingestao_id: number | null;
  erro: string | null;
  mensagem: string;
}

export interface SaudeFonte {
  fonte_id: number;
  nome: string;
  tipo: string;
  estado: "em_dia" | "desatualizada" | "com_erro" | "sem_dados";
  mensagem: string;
  ultima_ingestao: string | null;
  agendamento: string;
}

export type StatusIngestao = "executando" | "sucesso" | "erro";

export interface EtapaImportacao {
  etapa: string;
  /** "ia" | "regras" | "memoria" | "motor" | "aviso" */
  por: string;
  detalhe: string;
}
export interface EmpresaImportada {
  cliente_id: number;
  nome: string;
  cliente_novo: boolean;
  conferencia: { linhas: number; soma_lida: number; soma_no_livro: number; entradas: number; saidas: number; confere: boolean };
  ingestao: Ingestao;
  fechamento: { competencia: string; gerado_por?: string; erro?: string } | null;
  duplicidades: number;
  /** Novas, já estavam e mudaram de valor, contadas antes de gravar. */
  comparacao?: ComparacaoImportacao | null;
}
/** O que um arquivo faz com o que já está na base do cliente. */
export interface ComparacaoImportacao {
  novas: number;
  iguais: number;
  mudaram: number;
  /** Já gravadas nos meses do arquivo e que não estão mais nele: saem ao gravar. */
  saem: number;
  lista: { data: string; descricao: string; antes: number; depois: number }[];
}
/** O que sai se a importação de um arquivo for desfeita. */
export interface PreviaDesfazer {
  arquivo_id: number;
  arquivo: string;
  lancamentos: number;
  entradas: number;
  saidas: number;
  resultado: number;
  ficam: number;
  meses: { competencia: string; lancamentos: number; entradas: number; saidas: number; aprovado: boolean }[];
  aprovados: string[];
  editados: { id: number; data: string; descricao: string; valor: number; tipo: string; motivo: string }[];
  conciliacoes: number;
  duplicidades: number;
  categorias: string[];
  removidos_pelo_envio: number;
}
export interface Desfeito {
  previa: PreviaDesfazer;
  apagados: number;
  editados_mantidos: number;
  categorias_apagadas: number;
  classes_esquecidas: number;
  fontes_apagadas: number;
}
export interface LeituraMemorizada {
  id: number;
  impressao: string;
  origem: "ia" | "regras" | "contador";
  exemplo: string | null;
  usos: number;
  criada_em: string;
  usada_em: string | null;
}
export interface ArquivoEnviado {
  id: number;
  nome: string;
  tamanho: number;
  enviado_por: string | null;
  enviado_em: string;
}
export interface LadoDuplicidade {
  id: number;
  fonte: string;
  fonte_tipo: string;
  data: string;
  descricao: string | null;
  categoria: string | null;
  contraparte: string | null;
  valor: number;
  status: string;
}
export interface Duplicidades {
  pares: { tipo: string; a: LadoDuplicidade; b: LadoDuplicidade; sugerido_ignorar: number; /** Repetido dentro da mesma fonte. */ mesma_fonte?: boolean }[];
  decisoes: { id: number; decisao: "ignorar" | "manter"; lancamento_id: number; outro_id: number; descricao: string | null; valor: number; decidido_por: string | null; decidido_em: string }[];
  dias_de_tolerancia: number;
}
export interface Importacao {
  arquivo: string;
  arquivo_id: number;
  leitura_id: number | null;
  leitura_por: "ia" | "regras" | "memoria" | "contador";
  classificacao_por: "ia" | "regras" | "memoria";
  etapas: EtapaImportacao[];
  observacoes: string[];
  descartes: { local: string; motivo: string; conteudo: string }[];
  empresas: EmpresaImportada[];
  ignoradas?: string[];
}

export interface EmpresaPrevia {
  nome: string;
  lancamentos: number;
  entradas: number;
  saidas: number;
  confere: boolean;
  de: string | null;
  ate: string | null;
  sugestao: { nome: string; atividade?: string | null; anexo_simples?: string | null; regime?: string | null } | null;
  /** Cliente existente sugerido; null = cliente novo. */
  destino: { cliente_id: number; nome: string } | null;
  /** O título ou o nome do arquivo traz outro cliente do escritório, não o aberto. */
  outro_cliente?: { cliente_id: number; nome: string; aberto: string; onde: string; pelo: string } | null;
  /** Comparação com o que o destino já tem. */
  comparacao?: ComparacaoImportacao | null;
  /** Meses do arquivo que o destino já tem aprovados. */
  meses_aprovados?: string[];
}
export interface ContaPrevia {
  chave: string;
  rotulo: string;
  exemplos: string[];
  qtd: number;
  total: number;
  tipo: "receita" | "despesa";
  categoria: string;
  grupo: string;
  origem: "contador" | "memoria" | "ia" | "regras";
}
export interface DuvidaLeitura {
  pergunta: string;
  aba: string | null;
  campo: string;
  opcoes: { rotulo: string; valor: unknown }[];
}
export interface PreviaImportacao {
  arquivo: string;
  arquivo_id: number;
  leitura_por: "ia" | "regras" | "memoria";
  classificacao_por: "ia" | "regras" | "memoria";
  observacoes: string[];
  descartes: { local: string; motivo: string; conteudo: string }[];
  /** Sinais de leitura errada que o motor ainda vê (depois da autocorreção da IA). */
  suspeitas?: { aba: string; tipo: string; mensagem: string; linhas: number; exemplos: string[] }[];
  /** Perguntas da IA; a primeira opção é a que ela usou. */
  duvidas?: DuvidaLeitura[];
  empresas: EmpresaPrevia[];
  contas: ContaPrevia[];
}
export type EstadoImportacao = "lendo" | "revisao" | "gravando" | "concluida" | "erro" | "descartada";
export interface RegistroImportacao {
  id: number;
  nome: string;
  estado: EstadoImportacao;
  cliente_id: number | null;
  etapas: EtapaImportacao[];
  previa: PreviaImportacao | null;
  resultado: Importacao | null;
  erro: string | null;
  criada_em: string;
  atualizada_em: string;
}
export interface DecisaoImportacao {
  empresas: { nome: string; cliente_id?: number; novo_nome?: string; ignorar?: boolean }[];
  contas: { chave: string; grupo: string; categoria?: string }[];
  fechamento: boolean;
}

export interface ChamadaIa {
  id: number;
  criado_em: string;
  origem: string;
  modelo: string;
  cliente_id: number | null;
  cliente: string | null;
  referencia: string | null;
  duracao_ms: number | null;
  parada: string | null;
  ferramentas: string[];
  tokens_entrada: number;
  tokens_saida: number;
  tokens_cache_lido: number;
  custo_usd: number | null;
  erro: string | null;
  /** Regras de comportamento que a resposta quebrou. */
  regras: string[];
}
export interface RegraIa {
  id: string;
  nome: string;
  texto: string;
  acao: "refazer" | "avisar";
  falhas_30d: number;
}
export interface ResumoOrigemIa {
  origem: string;
  chamadas: number;
  erros: number;
  p50_ms: number | null;
  p95_ms: number | null;
  tokens_entrada: number;
  tokens_saida: number;
  taxa_cache: number | null;
  custo_usd: number | null;
}
export interface RegistroIa {
  chamadas: ChamadaIa[];
  resumo_30d: ResumoOrigemIa[];
  regras: RegraIa[];
}

export interface Ingestao {
  id: number;
  fonte_id: number;
  fonte_nome: string;
  fonte_tipo: string;
  status: StatusIngestao;
  descricao: string | null;
  brutos_novos: number;
  brutos_iguais: number;
  padronizados: Record<string, number>;
  avisos: string[];
  erro: string | null;
  iniciada_em: string;
}

export interface LinhaDre {
  grupo: string;
  rotulo: string;
  valor: number;
  anterior: number | null;
  variacao_pct: number | null;
}

export type Explicacao = Fechamento["explicacao"];

export interface SugestaoCategoria {
  lancamento_id: number;
  data: string;
  tipo: "receita" | "despesa";
  descricao: string | null;
  contraparte: string | null;
  valor: number;
  categoria_id: number;
  categoria: string;
  confianca: number;
  base: number;
  motivo: string;
}

export interface SugestaoConciliacao {
  movimento_id: number;
  data: string;
  tipo: "credito" | "debito";
  valor: number;
  descricao: string | null;
  candidatos: { lancamento_id: number; descricao: string | null; contraparte: string | null; valor: number; data_pagamento: string; pontos: number; motivos: string[] }[];
}

export interface ItemFila {
  cliente_id: number;
  cliente: string;
  status: "sem_fechamento" | "rascunho" | "revisado";
  gerado_por: string | null;
  gerado_em: string | null;
  revisado_por: string | null;
  numeros_sem_origem: number;
  alertas: number;
  alertas_altos: number;
  edicoes: number;
  /** R$ de receita e despesa em conta sem grupo da DRE (a gravação antiga da demonstração não tem). */
  sem_grupo?: number;
  /** Nenhum lançamento no mês. */
  sem_lancamento?: boolean;
}

export interface LoteFechamento {
  id: number;
  competencia: string;
  origem: "manual" | "automatico";
  iniciado_por: string | null;
  iniciado_em: string;
  concluido_em: string | null;
  total: number;
  gerados: number;
  pulados: number;
  falhas: number;
  detalhes: { cliente_id: number; nome: string; resultado: "gerado" | "pulado" | "sem_lancamento" | "falhou"; erro: string | null }[] | null;
}

export interface EdicaoFechamento {
  id: number;
  usuario_nome: string;
  editado_em: string;
  explicacao_antes: Explicacao;
  explicacao_depois: Explicacao;
  verificacao: Verificacao | null;
}

export interface Fechamento {
  id: number;
  competencia: string;
  gerado_por: string; // "regras" ou id do modelo
  gerado_em: string;
  verificacao?: Verificacao | null;
  status: "rascunho" | "revisado";
  revisado_por: string | null;
  revisado_em: string | null;
  nota_revisao: string | null;
  /** Rascunho cujos lançamentos mudaram depois de gerado: precisa ser gerado de novo. */
  desatualizado?: boolean;
  /** Mês aprovado: o que mudou na base depois da aprovação (os números aprovados não mudam). */
  mudou_depois?: { dre: boolean; caixa: boolean };
  /** Muda com os números ou o texto; volta ao aprovar, para só valer o que estava na tela. */
  versao?: string;
  /** Mês reaberto e aprovado de novo: o resultado que estava aprovado antes. */
  correcao?: { resultado_antes: number; aprovado_antes_em: string | null; reaberto_em: string };
  metricas: {
    /** Ausentes em fechamento antigo. */
    receita?: number;
    despesa?: number;
    dre: LinhaDre[];
    resultado: number;
    margem: number | null;
    caixa: { entradas: number; saidas: number; saldo: number };
    a_receber_vencido: { valor: number; qtd: number };
    a_pagar_vencido: { valor: number; qtd: number };
    maiores_despesas: { categoria: string; valor: number; anterior: number | null; variacao_pct: number | null }[];
    concentracao_receita: { contraparte: string; valor: number; participacao: number }[];
    notas_vs_receita: { notas_saida: number; receita_lancada: number; diferenca: number };
    qualidade: { sem_categoria: number; movimentos_nao_conciliados: number; duplicidades_suspeitas: number };
  };
  explicacao: {
    resumo_executivo: string;
    destaques: { titulo: string; explicacao: string }[];
    alertas: { severidade: "alta" | "media" | "baixa"; titulo: string; detalhe: string; acao_sugerida: string }[];
    perguntas_para_o_cliente: string[];
    pendencias: string[];
  };
}

/** Algo por resolver no mês, mostrado antes de aprovar. */
export interface PendenciaMes {
  origem: "sem_lancamento" | "sem_grupo" | "checklist";
  titulo: string;
  detalhe: string;
  /** R$ do item (0 = sem valor calculado). Não somar: o mesmo dinheiro pode estar em dois itens. */
  centavos: number;
  /** Rota da tela onde se resolve. */
  link: string;
}

export interface PendenciasMes {
  itens: PendenciaMes[];
}

/** Uma linha do resumo do rascunho. Sem partes, `detalhe` diz que não há nada. */
export interface LinhaRevisao {
  /** `centavos` 0 = contagem, sem valor. `link`: a tela onde está o item. */
  partes: { texto: string; centavos: number; link: string }[];
  detalhe: string;
}

/** O topo do rascunho, montado no servidor. */
export interface ResumoRevisao {
  decidi: LinhaRevisao;
  supus: LinhaRevisao;
  olhe: LinhaRevisao;
}

// ---------- FP&A ----------

export type Efeito = "favoravel" | "desfavoravel" | "neutro";
export type TomInsight = "critico" | "atencao" | "bom" | "neutro";

export interface LinhaOrcamento {
  grupo: string;
  rotulo: string;
  natureza: "receita" | "despesa";
  orcado: number;
  realizado: number;
  desvio: number;
  desvio_pct: number | null;
  efeito: Efeito;
}

export interface PontoProjecao {
  competencia: string;
  projetado: boolean;
  receita: number;
  despesa: number;
  resultado: number;
  faixa: number;
  caixa: number | null;
}

export interface LeituraFpa {
  competencia: string;
  orcamento_origem: "manual" | "referencia_automatica";
  realizado_origem: "fechamento_revisado" | "base";
  sazonal: boolean;
  orcado_vs_realizado: LinhaOrcamento[];
  totais: {
    receita_orcada: number;
    receita_realizada: number;
    despesa_orcada: number;
    despesa_realizada: number;
    resultado_orcado: number;
    resultado_realizado: number;
    desvio_resultado: number;
  };
  projecao: PontoProjecao[];
  metodo_projecao: string;
  indicadores: {
    margem_bruta: number | null;
    margem_liquida: number | null;
    ponto_equilibrio: number | null;
    folga_equilibrio: number | null;
    prazo_recebimento_dias: number | null;
    prazo_pagamento_dias: number | null;
    crescimento_receita_3m: number | null;
    caixa: number | null;
    runway_meses: number | null;
  };
  resumo: string;
  insights: { tom: TomInsight; titulo: string; texto: string }[];
  calculado_em_ms: number;
}

export interface MensagemChat {
  role: "user" | "assistant";
  content: string;
}

/** Nome e logo do escritório no relatório do cliente. O escritório vem da sessão. */
export interface MarcaEscritorio {
  nome: string;
  nome_padrao: string;
  logo: { largura: number; altura: number; versao: string } | null;
}

export interface ConfiguracaoEscritorio {
  dia_fechamento_auto: number | null;
  dia_preparo_auto: number | null;
  benchmark_rede?: boolean;
}
export type SituacaoPreparo = "travado" | "aguardando_aprovacao" | "revisar_fechamento" | "pronto";
export interface PreparoCliente {
  cliente_id: number;
  cliente: string;
  situacao: SituacaoPreparo;
  itens: { tipo: "bloqueio" | "aviso" | "proposta" | "ok"; texto: string }[];
  propostas: number[];
}
export interface Preparo {
  id: number;
  competencia: string;
  origem: "manual" | "automatico";
  iniciado_por: string | null;
  criado_em: string;
  clientes: PreparoCliente[];
}
export interface PreparoResumido {
  id: number;
  competencia: string;
  origem: string;
  iniciado_por: string | null;
  criado_em: string;
  clientes: number;
  travados: number;
  aguardando_aprovacao: number;
  revisar_fechamento: number;
  prontos: number;
}
export type PassoRotina =
  | { bloco: "preparar_mes"; mes: "anterior" | "atual" }
  | { bloco: "gerar_rascunhos"; mes: "anterior" | "atual" }
  | { bloco: "propor_pedidos_pendencia"; minimo_itens: number };
export interface PlanoRotina {
  nome: string;
  agenda: { tipo: "mensal"; dia: number } | { tipo: "semanal"; dia_semana: number } | { tipo: "manual" };
  passos: PassoRotina[];
  clientes: number[] | null;
}
export interface Rotina {
  id: number;
  nome: string;
  texto_original: string | null;
  plano: PlanoRotina;
  descricao: string[];
  ativa: boolean;
  criada_por: string | null;
  criada_em: string;
  ultima_execucao: string | null;
  execucoes: { origem: string; iniciada_em: string; resultado: string[]; erro: string | null }[];
}
export type EstadoProposta = "pendente" | "executando" | "aprovada" | "recusada" | "falhou";
export interface Proposta {
  id: number;
  cliente_id: number;
  cliente: string;
  tipo: "reclassificar_conta" | "pedir_ao_cliente" | "ignorar_duplicidade" | "gerar_fechamento" | "ajuste_contabil";
  parametros: Record<string, unknown>;
  resumo: string;
  motivo: string | null;
  origem: string;
  referencia: string | null;
  estado: EstadoProposta;
  criada_por: string | null;
  decidida_por: string | null;
  decidida_em: string | null;
  resultado: string | null;
  erro: string | null;
  criada_em: string;
}

export interface PassoAgente {
  ferramenta: string;
  /** Ferramentas propor_*: a proposta gravada, aguardando aprovação. */
  proposta?: Proposta;
  entrada?: unknown;
  resumo?: string;
  sql?: string;
  colunas?: string[];
  linhas?: unknown[][];
  /** Contas feitas pela calculadora do motor (ferramenta `calcular`). */
  resultados?: { rotulo: string; expressao: string; valor: number | null; erro: string | null }[];
}

/** Conferência dos números citados pela IA contra os resultados do motor. */
export interface Verificacao {
  total: number;
  verificados: number;
  nao_verificados: string[];
  /** Regras de comportamento da IA que o texto quebrou (`motor::regras_ia`). */
  regras?: { regra: string; nome: string; detalhe: string }[];
  /** A resposta da IA quebrou uma regra duas vezes e não foi mostrada. */
  segurada?: boolean;
}

/** Uma fórmula do motor (GET /api/formulas). */
export interface Formula {
  id: string;
  grupo: string;
  nome: string;
  formula: string;
  detalhes: string;
  codigo: string;
  /** Números das regras de docs/regras que a conta usa. */
  regras: number[];
}

export interface FonteRegra {
  nome: string;
  url: string;
  tipo: "oficial" | "secundaria" | "resumo_de_busca";
}

/** Fonte e validade de uma regra (docs/regras/regras.json). */
export interface RegraVigente {
  numero: number;
  titulo: string;
  tipo: "lei" | "contabil" | "arquivo" | "metodo";
  situacao: "conferida" | "a_confirmar" | "nao_se_aplica";
  vale_ate: string | null;
  fontes: FonteRegra[];
}

/** GET /api/regras: o cadastro, o dia de hoje do sistema e as regras de cada fórmula. */
export interface PacoteRegras {
  hoje: string;
  regras: RegraVigente[];
  formulas: Record<string, number[]>;
  /** Regras que só mudam para alguns casos → quais (servidor antigo não manda). */
  por_resultado?: Record<string, string>;
}

export class ErroApi extends Error {
  constructor(
    message: string,
    public status: number,
    /** Corpo JSON do erro (ex.: `segundo_fator: true` no login). */
    public dados: Record<string, unknown> | null = null,
  ) {
    super(message);
    this.name = "ErroApi";
  }
}

/** A demonstração gravada antes de uma rota existir responde 404: a tela segue sem ela. */
const semGravacao = <T,>(p: Promise<T>): Promise<T | null> =>
  p.catch((e) => {
    if (e instanceof ErroApi && e.status === 404) return null;
    throw e;
  });

/** Extrai a mensagem amigável de uma resposta de erro (`{"erro": "..."}`). */
export async function mensagemDeErro(res: Response): Promise<string> {
  try {
    const texto = await res.text();
    try {
      const j = JSON.parse(texto) as { erro?: unknown };
      if (j && typeof j.erro === "string" && j.erro) return j.erro;
    } catch {
      /* não é JSON */
    }
    if (res.status === 502 || res.status === 503 || res.status === 504 || (res.status === 500 && !texto)) {
      return "Não foi possível falar com o servidor. Verifique se o back-end está rodando na porta 8080.";
    }
    return texto && texto.length < 300 ? texto : `Erro ${res.status} ao falar com o servidor.`;
  } catch {
    return `Erro ${res.status} ao falar com o servidor.`;
  }
}

export interface ContaGerencial {
  id: number;
  nome: string;
  tipo: "receita" | "despesa";
  grupo: string;
  rotulo_grupo: string;
  manual: boolean;
  sugerido: string;
  lancamentos: number;
  total: number;
}

export interface LinhaCarteira {
  cliente_id: number;
  nome: string;
  competencia: string;
  receita: number;
  resultado: number;
  margem: number;
  a_receber_vencido: number;
  a_pagar_vencido: number;
  fechamento: "revisado" | "rascunho" | null;
  fontes_com_problema: number;
  sinais: { tom: "critico" | "atencao"; texto: string }[];
  prioridade: number;
}

export interface PlanoContas {
  grupos: { grupo: string; rotulo: string }[];
  contas: ContaGerencial[];
}

export interface ConfiguracaoPiloto {
  inicio: string | null;
  /** Preço da Ledvia por cliente fechado no mês, em centavos. */
  mensalidade_centavos: number | null;
  cotacao_dolar: number;
  meta_queda_tempo: number;
  meta_sem_edicao: number;
  meta_aprovacao: number;
  meta_custo: number;
  /** Fechamentos que a equipe faz por mês hoje, na carteira inteira. */
  fechamentos_mes: number | null;
  /** Honorário mensal médio que o escritório cobra por cliente, em centavos. */
  honorario_centavos: number | null;
  /** Custo da hora da equipe, dito pelo escritório, em centavos. */
  custo_hora_centavos: number | null;
  /** O que o escritório já paga por cliente às plataformas, em centavos. */
  adicional_plataforma_centavos: number | null;
}

/** Preço por cliente fechado: o valor do tempo poupado, o teto e a sobra, com a conta. */
export interface PrecoPiloto {
  situacao: "calculado" | "sem_dados" | "sem_ganho";
  detalhe: string;
  horas_poupadas: number | null;
  horas_poupadas_conservador: number | null;
  custo_hora: number | null;
  valor_cliente: number | null;
  valor_conservador: number | null;
  adicional_plataforma: number | null;
  teto: number | null;
  preco: number | null;
  avaliacao: "dentro" | "acima_do_conservador" | "acima_da_plataforma" | "acima_do_valor" | null;
  sobra_cliente: number | null;
  parcela: number | null;
  fechados: number;
  total_periodo: number | null;
  valor_periodo: number | null;
  passos: string[];
}

/** Os clientes que entram na cobrança por cliente fechado, por competência. */
export interface ExtratoPiloto {
  competencia: string;
  fechados: { cliente_id: number; cliente: string; revisado_por: string | null; revisado_em: string }[];
  fora: { cliente_id: number; cliente: string; motivo: string }[];
  total: number | null;
}

/** Fechamentos a mais com a mesma equipe: calculado pelo servidor, com a conta. */
export interface CapacidadePiloto {
  situacao: "calculada" | "sem_dados" | "sem_ganho";
  detalhe: string;
  fechamentos_mes: number;
  origem_fechamentos: "carteira" | "piloto";
  minutos_mes_zero: number | null;
  minutos_com_ledvia: number | null;
  minutos_conservador: number | null;
  horas_equipe_mes: number | null;
  horas_livres_mes: number | null;
  a_mais: number | null;
  a_mais_conservador: number | null;
  honorario: number | null;
  receita_mes: number | null;
  receita_mes_conservadora: number | null;
  passos: string[];
}

export interface CriterioPiloto {
  id: "queda_tempo" | "sem_edicao" | "aprovacao" | "custo" | "numero_errado";
  nome: string;
  meta: string;
  valor: number | null;
  situacao: "atingiu" | "nao_atingiu" | "sem_dados" | "parar";
  detalhe: string;
  /** Critério nosso (custo da IA): aparece, mas fica fora do veredito do escritório. */
  interno: boolean;
}

export interface LinhaTaxa {
  nome: string;
  total: number;
  aprovadas: number;
  recusadas: number;
  taxa_aprovacao: number | null;
}

// ---- Oportunidades da carteira (o motor calcula; a decisão é do escritório)
export type NaturezaOportunidade = "economia_anual" | "economia_potencial" | "gasto_pontual" | "imposto_a_recuperar" | "caixa_a_recuperar" | "risco";
export interface Oportunidade {
  cliente_id: number;
  cliente: string;
  competencia: string;
  tipo: "fator_r" | "das_a_mais" | "despesa_acima" | "despesa_pico" | "recebiveis_vencidos" | "falta_de_caixa";
  chave: string;
  titulo: string;
  natureza: NaturezaOportunidade;
  valor_centavos: number;
  /** O que falta descontar do valor ("antes do imposto de renda do sócio"); vai sempre ao lado dele. */
  ressalva?: string;
  resumo: string;
  passos: string[];
  premissas: string[];
  acao: string;
  mensagem_cliente: string;
  /** Os números do gráfico do diagnóstico, quando há um. */
  comparacao?: Comparacao | null;
  decisao: { decisao: "aceita" | "descartada"; competencia: string; valor_centavos: number; decidida_por: string | null; decidida_em: string } | null;
}
export interface TotaisOportunidades {
  economia_anual_centavos: number;
  economia_potencial_centavos: number;
  /** Parte da economia por ano que ainda não desconta o imposto de renda do sócio. */
  antes_do_irpf_centavos?: number;
  pontual_centavos: number;
  imposto_centavos: number;
  caixa_centavos: number;
  risco_centavos: number;
  /** Economia por ano + imposto e caixa a recuperar (sem gastos a conferir e risco). */
  encontrado_centavos: number;
  abertas: number;
  aceitas: number;
  clientes: number;
}
export interface ListaOportunidades {
  itens: Oportunidade[];
  totais: TotaisOportunidades;
}

// ---- Reforma tributária: IBS/CBS dentro do DAS ou por fora (o motor calcula)
export interface CenarioReforma { nome: string; custo_empresa: number; credito_clientes: number }
export interface ReferenciaLei { norma: string; dispositivo: string; resumo: string; link: string }
export type IndicacaoReforma = "optar_por_fora" | "avaliar_com_clientes" | "ficar_no_das" | "confirmar_vendas";

export interface DecisaoReformaCliente {
  cliente_id: number;
  cliente: string;
  competencia: string;
  anexo: string | null;
  rbt12: number | null;
  /** empresas = quem toma crédito cheio (S.A.); desconhecidas = a confirmar (CNPJ de regime desconhecido ou sem identificação). */
  vendas: { empresas: number; sem_credito: number; desconhecidas: number } | null;
  decisao: {
    indicacao: IndicacaoReforma;
    economia_semestre: number;
    credito_extra_semestre: number;
    /** O crédito nos extremos da faixa de compradores; só o mínimo é certo. */
    credito_minimo_semestre: number;
    credito_maximo_semestre: number;
    b2b_minima: number;
    b2b_estimada: number;
    b2b_maxima: number;
    resumo: string;
    passos: string[];
  } | null;
  motivo: string | null;
}

export interface JanelaReforma {
  abre: string;
  fecha: string;
  efeito_de: string;
  efeito_ate: string;
  descricao: string;
  situacao: "antes" | "aberta";
  dias: number;
}

// ---- Diagnóstico do cliente (o servidor monta; a página só mostra e imprime)
export interface DestaqueDiagnostico {
  rotulo: string;
  valor_centavos: number;
  legenda: string;
}

/** Um gráfico simples: barras na mesma unidade e, se houver, a linha da meta ou do limite. */
export interface Comparacao {
  /** brl: reais; pct: fração (0,28 = 28%). */
  unidade: "brl" | "pct";
  /** Vai depois de cada valor ("por mês"); vazio se não precisar. */
  sufixo: string;
  barras: BarraComparacao[];
  referencia: BarraComparacao | null;
}
export interface BarraComparacao {
  rotulo: string;
  valor: number;
  destaque: boolean;
}

export interface MancheteDiagnostico {
  rotulo: string;
  valor_centavos: number | null;
  legenda: string;
  texto: string;
}

export type NaturezaPonto = "reforma" | NaturezaOportunidade;

/** Um ponto do diagnóstico, já na ordem do plano de ação. */
export interface PontoDiagnostico {
  numero: number;
  natureza: NaturezaPonto;
  rotulo_natureza: string;
  titulo: string;
  valor_centavos: number;
  legenda: string;
  resumo: string;
  recomendacao: string | null;
  detalhe: string | null;
  acao: string;
  proximo_passo: string;
  quando: string;
  comparacao: Comparacao | null;
  passos: string[];
  premissas: string[];
  /** A oportunidade de origem; a decisão da janela não tem. */
  chave: string | null;
  competencia: string | null;
  em_aberto: boolean;
}

export interface Diagnostico {
  escritorio: string;
  preparado_por: string;
  contato: string | null;
  cliente_id: number;
  cliente: string;
  cnpj: string | null;
  gerado_em: string;
  competencia: string;
  manchete: MancheteDiagnostico;
  destaques: DestaqueDiagnostico[];
  janela: JanelaReforma | null;
  pontos: PontoDiagnostico[];
  reforma_motivo: string | null;
  totais: TotaisOportunidades;
  descartadas: number;
  /** Para o escritório, antes de entregar: não vão para o cliente. */
  avisos: string[];
  /** O diagnóstico inteiro em texto simples, para e-mail ou mensagem. */
  texto: string;
}

export interface CarteiraDiagnostico {
  janela: JanelaReforma;
  itens: {
    cliente_id: number;
    cliente: string;
    destaques: DestaqueDiagnostico[];
    reforma_indicacao: IndicacaoReforma | null;
    oportunidades: number;
    encontrado_centavos: number;
  }[];
}

export interface DecisaoReforma {
  janela: JanelaReforma;
  parametros: { ano: number; cbs: number; ibs: number };
  itens: DecisaoReformaCliente[];
  totais: {
    clientes_simples: number;
    optar_por_fora: number;
    avaliar_com_clientes: number;
    ficar_no_das: number;
    confirmar_vendas: number;
    sem_dados: number;
    economia_semestre: number;
  };
  premissas: string[];
}

export interface SimulacaoReforma {
  empresa: string;
  parametros: { ano: number; cbs: number; ibs: number };
  anexo: string;
  faixa: number;
  aliquota_efetiva: number;
  fatia_cbs_ibs: number;
  fracao_b2b: number;
  dentro: CenarioReforma;
  por_fora: CenarioReforma;
  custo_extra: number;
  credito_extra: number;
  indicacao: IndicacaoReforma;
  resumo: string;
  passos: string[];
  premissas: string[];
  legislacao: ReferenciaLei[];
}

export interface PainelPiloto {
  periodo: { de: string; ate: string; dias: number };
  configuracao: ConfiguracaoPiloto;
  veredito: "parar" | "continuar" | "ajustar" | "medindo";
  criterios: CriterioPiloto[];
  capacidade: CapacidadePiloto;
  preco: PrecoPiloto;
  extrato: ExtratoPiloto[];
  minimo_amostras: number;
  fechamentos: {
    gerados: number;
    revisados: number;
    sem_edicao: number;
    pct_sem_edicao: number | null;
    minutos_declarados: { n: number; mediana: number | null; p75: number | null };
    horas_ate_revisao: { n: number; mediana: number | null; p75: number | null; nota: string };
  };
  linha_de_base: {
    minutos_por_fechamento: number | null;
    registros: { id: number; cliente_id: number | null; cliente: string | null; minutos_por_fechamento: number; competencia: string | null; observacao: string | null; registrada_em: string }[];
  };
  propostas: {
    total: number;
    aprovadas: number;
    recusadas: number;
    falharam: number;
    pendentes: number;
    taxa_aprovacao: number | null;
    horas_ate_decisao_mediana: number | null;
    por_tipo: LinhaTaxa[];
    por_origem: LinhaTaxa[];
  };
  ia: {
    chamadas: number;
    erros: number;
    correcoes_do_verificador: number;
    custo_usd: number | null;
    custo_reais: number | null;
    custo_por_cnpj_mes_reais: number | null;
    cnpjs: number;
    por_origem: { origem: string; chamadas: number; custo_usd: number | null }[];
  };
  oportunidades: { aceitas: number; descartadas: number; economia_anual_reais: number; pontual_reais: number; imposto_reais: number; caixa_reais: number; risco_reais: number };
  leitura: Record<string, number>;
  eventos: Record<string, number>;
  ocorrencias: { id: number; cliente_id: number | null; cliente: string | null; competencia: string | null; tipo: TipoOcorrencia; descricao: string; registrada_por: string | null; registrada_em: string }[];
  clientes: {
    cliente_id: number;
    cliente: string;
    gerados: number;
    revisados: number;
    sem_edicao: number;
    minutos_mediana: number | null;
    base_minutos: number | null;
    propostas_aprovadas: number;
    propostas_recusadas: number;
    chamadas_ia: number;
    custo_ia_reais: number | null;
  }[];
}

export type TipoOcorrencia = "numero_errado_ao_cliente" | "erro_pego_na_revisao" | "outro";
export type TipoEventoPiloto = "alerta_gerou_acao" | "alerta_sem_acao" | "resposta_util" | "resposta_nao_util";

/** Chave de acesso pessoal (servidor MCP). A chave inteira só vem na criação. */
export interface TokenApi {
  id: number;
  nome: string;
  prefixo: string;
  criado_em: string;
  ultimo_uso: string | null;
}

// ── Contabilidade em partidas dobradas (gerada em código a partir dos títulos) ──

export interface ContaContabil {
  codigo: string;
  nome: string;
  /** ativo | passivo | patrimonio | resultado */
  classe: string;
  /** "D" ou "C" */
  natureza: string;
  sintetica: boolean;
  nivel: number;
}

export interface LinhaBalancete extends ContaContabil {
  saldo_anterior: number;
  debitos: number;
  creditos: number;
  saldo_final: number;
}

export interface ConferenciaContabil {
  nome: string;
  ok: boolean;
  detalhe: string;
}

export interface Balancete {
  de: string;
  ate: string;
  linhas: LinhaBalancete[];
  total_debitos: number;
  total_creditos: number;
  resultado: number;
  ativo: number;
  passivo: number;
  patrimonio_liquido: number;
  resultado_exercicio: number;
  conferencias: ConferenciaContabil[];
}

export interface LinhaRazao {
  numero: number;
  data: string;
  historico: string;
  contrapartida: string;
  debito: number;
  credito: number;
  saldo: number;
  origem: number | null;
}

export interface Razao {
  conta: ContaContabil;
  de: string;
  ate: string;
  saldo_anterior: number;
  debitos: number;
  creditos: number;
  saldo_final: number;
  linhas: LinhaRazao[];
  total_linhas: number;
  /** false: a página encheu antes do fim do período. */
  linhas_completas: boolean;
}

export interface LancamentoDiario {
  numero: number;
  data: string;
  evento: string;
  historico: string;
  origem: number | null;
  partidas: { conta: string; nome: string; debito: number; credito: number }[];
}

/** Exportação para o Domínio: o que entra no arquivo da competência e o de-para das contas. */
export interface ContaDominio {
  conta: string;
  nome: string;
  codigo_dominio: string | null;
  mudou: boolean;
  debitos: number;
  creditos: number;
  a_classificar: boolean;
}

export interface PreparoDominio {
  competencia: string;
  cnpj: string | null;
  fechamento: string | null;
  revisado_em: string | null;
  pronto: boolean;
  pendencias: string[];
  lancamentos: number;
  lotes: number;
  total: number;
  abertura_fora: number;
  mesma_conta: number;
  contas: ContaDominio[];
  avisos: string[];
  ja_exportado: { id: number; competencia: string; lotes: number; total: number; gerado_por: string | null; gerado_em: string }[];
}

export interface DiarioPagina {
  de: string;
  ate: string;
  total: number;
  inicio: number;
  lancamentos: LancamentoDiario[];
}

// ── Papéis de trabalho ──

export type SituacaoPapel = "sem_suporte" | "com_diferenca" | "conciliado" | "preparado" | "revisado" | "desatualizado";

export interface PapelTrabalho {
  conta: string;
  nome: string;
  classe: "ativo" | "passivo" | "pl";
  /** Centavos, com sinal pela natureza da conta. */
  saldo_contabil: number;
  tipo_suporte: "extrato" | "titulos_receber" | "titulos_pagar" | "informado";
  suporte: number | null;
  fonte_suporte: string | null;
  itens_automaticos: number;
  qtd_itens_automaticos: number;
  itens_manuais: number;
  qtd_itens_manuais: number;
  nao_explicada: number | null;
  situacao: SituacaoPapel;
  preparado_por: string | null;
  preparado_em: string | null;
  revisado_por: string | null;
  revisado_em: string | null;
  /** Escritório de uma pessoa só: quem preparou também revisou. */
  revisado_pelo_mesmo?: boolean;
  nota: string | null;
}

export interface TotaisPapeis {
  contas: number;
  revisadas: number;
  preparadas: number;
  conciliadas: number;
  com_diferenca: number;
  sem_suporte: number;
  desatualizadas: number;
  /** Ausente na demonstração gravada antes deste campo. */
  maior_nao_explicada?: number;
}

export interface PapeisMes {
  competencia: string;
  papeis: PapelTrabalho[];
  totais: TotaisPapeis;
}

export interface ItemAutomaticoPapel {
  origem: string;
  motivo: string;
  data: string;
  descricao: string;
  centavos: number;
}

export interface FaixaPapel {
  chave: string;
  rotulo: string;
  qtd: number;
  centavos: number;
}

export interface DetalhePapel {
  competencia: string;
  papel: PapelTrabalho;
  itens: { id: number; descricao: string; centavos: number; criado_por: string; criado_em: string }[];
  automaticos: ItemAutomaticoPapel[];
  aging: FaixaPapel[];
  contrapartes: FaixaPapel[];
  contas_do_extrato: string[];
  equipe_unica: boolean;
}

// ── Ajustes de fechamento (o agente acha, o escritório aprova) ──

export type EspecieAjuste = "lancar_movimento" | "conciliar" | "definir_conta" | "provisionar" | "estornar_provisao";
/** Parâmetros do ajuste, devolvidos como vieram ao propor. */
export type Ajuste = { especie: EspecieAjuste; categoria_id?: number | null; [k: string]: unknown };
export interface ItemAjuste {
  ajuste: Ajuste;
  chave: string;
  especie: EspecieAjuste;
  data: string;
  descricao: string;
  conta: string | null;
  /** Valor do item, em centavos (positivo). */
  centavos: number;
  /** Efeito no resultado do mês, em centavos. */
  efeito: number;
  categoria: string | null;
  tipo_lancamento: "receita" | "despesa" | null;
  motivo: string;
  calculo: string[];
  pronto: boolean;
  proposta: { id: number; estado: EstadoProposta; erro: string | null } | null;
  /** O que o cliente respondeu sobre o movimento, no pedido. */
  resposta_cliente?: string | null;
}
export interface AjusteAplicado {
  id: number;
  especie: EspecieAjuste;
  descricao: string;
  centavos: number;
  lancamento_id: number | null;
  aprovado_por: string;
  aprovado_em: string;
  desfeito_por: string | null;
  desfeito_em: string | null;
}
export interface PainelAjustes {
  competencia: string;
  itens: ItemAjuste[];
  avisos: string[];
  bloqueio: string | null;
  aplicados: AjusteAplicado[];
  categorias: { id: number; nome: string; tipo: "receita" | "despesa"; grupo: string }[];
  totais: { encontrados: number; prontos: number; pendentes: number; efeito_a_decidir: number; aplicados: number; efeito_aplicado: number };
}

// ── Checklist de fechamento ──

export interface VerificacaoChecklist {
  ok: boolean;
  qtd: number;
  /** R$ em jogo, em centavos. */
  centavos: number;
  detalhe: string;
  /** Rota da tela onde se resolve. */
  link: string;
}

/** sem_extrato: conciliação de quem não mandou extrato (não está feita nem atrasada). */
export type SituacaoChecklist = "feito" | "pendente" | "nao_se_aplica" | "ressalva" | "sem_extrato";

export interface ItemChecklist {
  id: number;
  titulo: string;
  descricao: string | null;
  automatica: string | null;
  prazo: string;
  ordem: number;
  avulso: boolean;
  responsavel_id: number | null;
  responsavel: string | null;
  status: "pendente" | "feito" | "nao_se_aplica";
  situacao: SituacaoChecklist;
  atrasado: boolean;
  concluido_por: string | null;
  concluido_em: string | null;
  nota: string | null;
  verificacao: VerificacaoChecklist | null;
  /** Item da transição da reforma (último mês de PIS/Cofins): a chave. */
  transicao: string | null;
  /** O valor em jogo num item da transição, com a conta (calculado no motor). */
  estimativa: EstimativaChecklist | null;
}

export interface EstimativaChecklist {
  centavos: number;
  legenda: string;
  passos: string[];
  premissas: string[];
}

export interface AvisoDoMes {
  tipo: "conta_faltou" | "receita_faltou" | "fora_do_padrao" | "venda_sem_nota" | "nota_sem_venda";
  titulo: string;
  detalhe: string;
  centavos: number;
  conta: string[];
  link: string;
  acao: string;
}

/** Avisos do mês em curso, do maior valor para o menor. Nunca somar: dois podem falar do mesmo dinheiro. */
export interface AvisosDoMes {
  competencia: string;
  ate: string | null;
  avisos: AvisoDoMes[];
  sem_avaliar: string[];
}

export interface ResumoAvisos {
  cliente_id: number;
  competencia: string;
  ate: string | null;
  qtd: number;
  maior: { titulo: string; centavos: number } | null;
}

export interface ProgressoChecklist {
  total: number;
  concluidos: number;
  atrasados: number;
  /** O item pendente de maior valor; ausente na demonstração gravada antes deste campo. */
  maior_pendente?: { titulo: string; centavos: number } | null;
  proximo_prazo: string | null;
}

export interface Checklist {
  cliente_id: number;
  competencia: string;
  itens: ItemChecklist[];
  progresso: ProgressoChecklist;
  equipe: { id: number; nome: string }[];
}

export interface ChecklistCarteira {
  competencia: string;
  clientes: { cliente_id: number; cliente: string; progresso: ProgressoChecklist; pendentes: string[] }[];
}

export interface ItemModeloChecklist {
  id?: number | null;
  titulo: string;
  descricao: string | null;
  automatica: string | null;
  dia_util: number;
  ordem: number;
  ativo: boolean;
}

export interface ModeloChecklist {
  itens: ItemModeloChecklist[];
  automaticas: { chave: string; titulo: string; descricao: string; dia_util: number }[];
}

let abertas = 0;
/** Há chamada de dados em andamento? O download adiantado das outras telas espera por ela. */
export const redeOcupada = () => abertas > 0;

/** O efeito de uma regra de 2027 num cliente (motor::afetados). A diferença é com − sem, em centavos. */
export type EfeitoRegra = {
  caso: string;
  calculada: boolean;
  com_centavos: number | null;
  sem_centavos: number | null;
  diferenca_centavos: number | null;
  conta: string[];
  motivo: string | null;
  passos_com: string[];
  passos_sem: string[];
};
export type RegraAfetados = {
  regra: number;
  caso: string;
  titulo: string;
  mudanca: string;
  afetados: Afetado[];
  soma_centavos: number;
  nao_calculados: number;
};
export type Afetado = { cliente_id: number; nome: string; efeito: EfeitoRegra };
export type PainelAfetados = { competencia: string; clientes_olhados: number; regras: RegraAfetados[] };

// ---------- migração da carteira (L9) ----------

export type CampoCarteira =
  | "codigo" | "nome" | "fantasia" | "documento" | "inscricao_estadual" | "inscricao_municipal" | "regime" | "anexo" | "fator_r"
  | "cnae" | "segmento" | "municipio_uf" | "municipio" | "uf" | "abertura" | "folha" | "situacao" | "responsavel" | "email" | "telefone";
export type RegimeChave = "simples_nacional" | "lucro_presumido" | "lucro_real" | "mei";
export interface MapeamentoCarteira {
  colunas: Partial<Record<CampoCarteira, number>>;
  /** Nome de regime do arquivo (normalizado) → regime; "" = entra sem regime (vira pendência). */
  regimes: Record<string, RegimeChave | "">;
}
export type ExistentesCarteira = "atualizar" | "pular";
export type AcaoCarteira = "novo" | "atualizar" | "igual" | "pular" | "erro" | "ignorar";
export interface LinhaCarteiraImportada {
  linha: number;
  acao: AcaoCarteira;
  nome: string;
  documento: string | null;
  regime: RegimeChave | null;
  cliente_id: number | null;
  mudancas: string[];
  erros: string[];
  avisos: string[];
  falta: string[];
}
export interface TotaisCarteira {
  linhas: number;
  novos: number;
  atualizar: number;
  iguais: number;
  pular: number;
  erros: number;
  ignoradas: number;
}
export interface PreviaCarteira {
  arquivo: string;
  aba: string;
  linha_cabecalho: number;
  impressao: string;
  lembrada: { exemplo: string | null; usos: number } | null;
  colunas: { indice: number; titulo: string; campo: CampoCarteira | null; exemplos: string[] }[];
  campos: { campo: CampoCarteira; rotulo: string }[];
  mapeamento: MapeamentoCarteira;
  regimes: { valor: string; chave: string; linhas: number; regime: RegimeChave | null; origem: "lido" | "escolhido" | "desconhecido" }[];
  existentes: ExistentesCarteira;
  totais: TotaisCarteira;
  pendencias: { item: string; clientes: number }[];
  avisos: string[];
  linhas: LinhaCarteiraImportada[];
}
export interface PendenciaCadastro {
  cliente_id: number;
  nome: string;
  documento: string | null;
  falta: string[];
}
export interface CarteiraImportada {
  importacao_id: number;
  criados: number;
  atualizados: number;
  mantidos: number;
  erros: number;
  ignoradas: number;
  pendencias: PendenciaCadastro[];
}
export interface ImportacaoCarteira {
  id: number;
  arquivo: string;
  criados: number;
  atualizados: number;
  criada_em: string;
  desfeita_em: string | null;
  por: string | null;
}
export interface CarteiraDesfeita {
  importacao_id: number;
  apagados: number;
  restaurados: number;
  mantidos: { cliente_id: number; nome: string; motivo: string }[];
}
export interface PedidoCarteira {
  mapeamento?: MapeamentoCarteira;
  existentes: ExistentesCarteira;
}

function envioCarteira(arquivo: File, pedido: PedidoCarteira, esperado?: { novos: number; atualizar: number }): FormData {
  const fd = new FormData();
  fd.append("pedido", JSON.stringify(pedido));
  if (esperado) fd.append("esperado", JSON.stringify(esperado));
  fd.append("arquivo", arquivo);
  return fd;
}

async function req<T>(caminho: string, init?: RequestInit): Promise<T> {
  abertas++;
  try {
    return await pedir<T>(caminho, init);
  } finally {
    abertas--;
  }
}

async function pedir<T>(caminho: string, init?: RequestInit): Promise<T> {
  let res: Response;
  const headers = new Headers(init?.headers);
  const t = token();
  if (t && !headers.has("Authorization")) headers.set("Authorization", `Bearer ${t}`);
  try {
    res = await fetch(caminho, { ...init, headers });
  } catch {
    throw new ErroApi("Sem conexão com o servidor. Verifique se o back-end está rodando.", 0);
  }
  if (res.status === 401 && t && caminho !== "/api/login") sessaoExpirou();
  if (!res.ok) {
    const copia = res.clone();
    const msg = await mensagemDeErro(res);
    let dados: Record<string, unknown> | null = null;
    try {
      dados = (await copia.json()) as Record<string, unknown>;
    } catch {
      /* corpo não é JSON */
    }
    throw new ErroApi(msg, res.status, dados);
  }
  if (res.status === 204 || res.headers.get("content-length") === "0") return undefined as T;
  const tipo = res.headers.get("content-type") ?? "";
  if (!tipo.includes("json")) {
    throw new ErroApi("Resposta inesperada do servidor. Verifique se o back-end está rodando.", res.status);
  }
  return (await res.json()) as T;
}

function consulta(p: Record<string, string | undefined>): string {
  const q = Object.entries(p).filter(([, v]) => v).map(([k, v]) => `${k}=${encodeURIComponent(v as string)}`).join("&");
  return q ? `?${q}` : "";
}

function json(method: string, corpo?: unknown): RequestInit {
  return {
    method,
    headers: { "Content-Type": "application/json" },
    body: corpo === undefined ? undefined : JSON.stringify(corpo),
  };
}

// ---------- número com recibo, ponte, Simples e simulação ----------

export interface LinhaRecibo {
  id: number;
  data_competencia: string;
  descricao: string | null;
  contraparte: string | null;
  categoria: string | null;
  tipo: string;
  valor: number;
  status: string;
  fonte: string;
  fonte_tipo: string;
  bruto_id: number | null;
}

export interface Recibo {
  competencia: string;
  grupo: string;
  rotulo: string;
  formula: string;
  total: number;
  qtd: number;
  confere: boolean;
  lancamentos: LinhaRecibo[];
}

export interface Origem {
  lancamento: LinhaRecibo;
  entidade: string | null;
  id_externo: string | null;
  payload: unknown;
  recebido_em: string | null;
  ingestao_id: number | null;
}

export interface PassoPonte {
  grupo: string;
  rotulo: string;
  anterior: number;
  atual: number;
  efeito: number;
  /** Dica ao passar o mouse; sem ela, "anterior → atual". */
  dica?: string;
}

/** Por que o resultado mudou: causas em reais (soma = variação, ao centavo). */
export interface CausaVariacao {
  tipo: "volume" | "valor_medio" | "receita" | "devolucao" | "proporcional" | "fora_da_proporcao" | "conta" | "outras";
  titulo: string;
  efeito: number;
  detalhe: string;
  passos: string[];
  /** Nome da conta (causas do tipo "conta"): é a ela que o escritório anota. */
  conta?: string;
}
/** Caixa das próximas 13 semanas (motor::caixa). */
export interface ItemCaixa {
  data: string;
  sentido: "entrada" | "saida";
  origem: "titulo" | "mensal" | "frequente" | "espalhada";
  descricao: string;
  valor: number;
  regra: string;
}
export interface SemanaCaixa {
  semana: number;
  inicio: string;
  fim: string;
  saldo_inicial: number;
  entradas: number;
  saidas: number;
  saldo_final: number;
  /** os maiores itens da semana; os menores vêm somados em outros_* */
  itens: ItemCaixa[];
  outros_qtd?: number;
  outros_entradas?: number;
  outros_saidas?: number;
}
export interface IndicadorBenchmark {
  chave: string;
  rotulo: string;
  /** frações (0.12 = 12%) */
  empresa: number;
  mediana: number;
  p25: number;
  p75: number;
  melhor_quando: "maior" | "menor";
  supera: number;
  impacto_mensal: number | null;
  frase: string;
  passos: string[];
}
export interface Benchmark {
  cnae: string | null;
  cnae_formatado: string | null;
  de: string | null;
  ate: string | null;
  rede: boolean;
  nivel: "subclasse" | "classe" | "grupo" | "divisao" | null;
  codigo: string | null;
  empresas: number;
  composicao: { carteira: number; rede: number; referencia: number };
  receita_media_mensal: number;
  meses: number;
  indicadores: IndicadorBenchmark[];
  resumo: string;
  premissas: string[];
}

export interface PrevisaoCaixa {
  data_base: string;
  tem_saldo: boolean;
  saldo_atual: number;
  semanas: SemanaCaixa[];
  menor_saldo: number;
  semana_menor: number;
  primeira_negativa: number | null;
  falta: number;
  /** os maiores; duvidosos_qtd diz quantos são ao todo */
  duvidosos: ItemCaixa[];
  duvidosos_qtd?: number;
  total_duvidoso: number;
  resumo: string;
  alavancas: string[];
  premissas: string[];
  /** hipóteses que mudam a previsão (receita lançada somada, espalhada pelos dias): a tela mostra em destaque */
  hipoteses?: string[];
}
/** Memória do escritório: o que o contador anotou sobre o mês de um cliente. */
export interface Anotacao {
  id: number;
  cliente_id: number;
  cliente: string;
  competencia: string;
  /** "" = o mês todo */
  conta: string;
  texto: string;
  nao_recorrente: boolean;
  autor: string;
  criada_em: string;
}
export interface SemNaoRecorrentes {
  contas: string[];
  retirado: number;
  resultado_atual: number;
  resultado_recorrente: number;
  variacao_recorrente: number;
  passos: string[];
}
export interface PorQueMudou {
  competencia: string;
  competencia_anterior: string;
  resultado_anterior: number;
  resultado_atual: number;
  variacao: number;
  causas: CausaVariacao[];
  confere: boolean;
  resumo: string;
  mensagem_cliente: string;
  /** Só para o escritório (memória do escritório). */
  anotacoes?: Anotacao[];
  anteriores?: Anotacao[];
  sem_nao_recorrentes?: SemNaoRecorrentes | null;
}

export type TipoPeriodo = "dia" | "semana" | "quinzena" | "mes";
export interface ValoresDiarios {
  receita: number;
  custo_variavel: number;
  custo_fixo: number;
  fora_do_padrao: number;
  imposto: number;
  resultado: number;
}
export interface PeriodoDiario extends ValoresDiarios {
  inicio: string;
  fim: string;
  estado: "com_dado" | "sem_lancamento" | "parcial" | "previsto";
  dias_com_dado: number;
  dias_previstos: number;
  acumulado: number;
  passos: string[];
}
export interface ContaDiaria {
  chave: string;
  titulo: string;
  valor: number;
  passos: string[];
  premissas: string[];
}
/** Resultado por dia, semana, quinzena ou mês, com a projeção do fim do mês. */
export interface ResultadoDiario {
  competencia: string;
  periodo: TipoPeriodo;
  previa: boolean;
  situacao: "completo" | "em_curso" | "faltam_dados";
  dado_ate: string | null;
  fontes: { nome: string; tipo: string; alimenta: "resultado" | "extrato" | "notas"; ate: string | null; dias_atras: number | null }[];
  total: ValoresDiarios;
  acumulado_ate_o_dado: number;
  periodos: PeriodoDiario[];
  projecao: {
    resultado: number;
    minimo: number | null;
    maximo: number | null;
    erro_mediano: number | null;
    sem_faixa: string | null;
    testes: { competencia: string; dia: number; projetado: number; realizado: number; erro: number }[];
  } | null;
  sem_projecao: string | null;
  equilibrio: {
    estado: "ja_se_pagou" | "previsto" | "nao_se_paga" | "sem_base";
    data: string | null;
    falta_vender: number | null;
    a_cobrir: number;
    texto: string;
    passos: string[];
  };
  mudanca: {
    data: string;
    data_anterior: string;
    projecao_anterior: number;
    projecao: number;
    variacao: number;
    causas: { rotulo: string; efeito: number }[];
    lancamentos: { descricao: string; conta: string; tipo: "receita" | "despesa"; valor: number }[];
  } | null;
  fora_do_padrao: { conta: string; data: string; valor: number; motivo: string }[];
  contas: ContaDiaria[];
  avisos: string[];
}

export interface Ponte {
  competencia: string;
  competencia_anterior: string;
  resultado_anterior: number;
  resultado_atual: number;
  passos: PassoPonte[];
  confere: boolean;
}

/** DAS com as receitas separadas, a partir dos itens das notas (motor::segregacao). */
export interface TributoFora { tributo: string; centavos: number; quem_devolve: string }
export interface SeparacaoDas {
  competencia: string;
  receita_centavos: number;
  com_itens_centavos: number;
  classes: { rotulo: string; anexo: string; receita_centavos: number; aliquota_efetiva: number; cheio_centavos: number; fora: TributoFora[]; fora_centavos: number; das_centavos: number }[];
  cheio_centavos: number;
  fora_centavos: number;
  separado_centavos: number;
  fora: TributoFora[];
  conferir: { motivo: string; receita_centavos: number; centavos: number }[];
  conferir_centavos: number;
  lancado_centavos: number | null;
  situacao: "nada_a_separar" | "sem_das_lancado" | "guia_sem_mes" | "ja_separado" | "pago_a_mais" | "das_nao_bate";
  a_mais_centavos: number;
  meses_base: number;
  passos: string[];
  avisos: string[];
}
export interface PainelDas {
  mes: SeparacaoDas | null;
  historico: {
    meses: { competencia: string; receita_centavos: number; cheio_centavos: number; separado_centavos: number; lancado_centavos: number | null; situacao: SeparacaoDas["situacao"]; a_mais_centavos: number }[];
    a_mais_centavos: number;
    meses_a_mais: number;
    por_tributo: TributoFora[];
    sem_das_centavos: number;
    meses_nao_bate: number;
    /** Meses com guia que não diz o mês de apuração: a conferir, fora do valor. */
    meses_guia_sem_mes?: number;
    meses_rbt12_parcial: number;
    conferir_centavos: number;
  };
}

export interface EstimativaDas {
  competencia: string;
  anexo_configurado: string;
  anexo_aplicado: string;
  rbt12: number;
  meses_base: number;
  faixa: number;
  aliquota_nominal: number;
  parcela_deduzir: number;
  aliquota_efetiva: number;
  /** Receita bruta do mês, já sem as devoluções de venda. */
  receita_mes: number;
  devolucoes_mes?: number;
  das_estimado: number;
  /** `razao` com quatro casas, para mostrar; `centesimos` é o fator cortado em duas casas, o que decide o anexo (27,99% = 27). */
  fator_r: { folha_12m: number; razao: number; centesimos: number; categorias_folha: string[]; informada: boolean } | null;
  passos: string[];
  avisos: string[];
  /** Regras que mudam só para alguns casos e alcançam este resultado (hoje, a 19). */
  regras_afetadas?: number[];
}

export interface AtividadePresumido {
  chave: string;
  rotulo: string;
  /** Percentual de presunção em centésimos de ponto: 3200 = 32%. */
  presuncao_irpj_pontos: number;
  presuncao_csll_pontos: number;
}

export interface ParteAtividade {
  atividade: string;
  /** Parte da receita: 10000 = 100%. */
  parte_pontos: number;
}

export interface TributoTrimestral {
  base_centavos: number;
  imposto_centavos: number;
  adicional_centavos: number;
  ajuste_centavos: number;
  /** Devido no trimestre, antes das retenções. */
  total_centavos: number;
  retido_centavos: number;
  /** total − retido, nunca abaixo de zero. */
  a_pagar_centavos: number;
}

/** Estimativa do Lucro Presumido: do início do trimestre até a competência. */
export interface EstimativaPresumido {
  competencia: string;
  trimestre: string;
  periodo: string;
  completo: boolean;
  receita_centavos: number;
  outras_receitas_centavos: number;
  atividades: (Omit<AtividadePresumido, "chave"> & { atividade: string; receita_centavos: number; base_irpj_centavos: number; base_csll_centavos: number })[];
  irpj: TributoTrimestral;
  csll: TributoTrimestral;
  /** `centavos` nulo = o motor não estima. */
  meses: { competencia: string; receita_centavos: number; tributo: "PIS/Cofins" | "CBS"; centavos: number | null; retido_centavos: number; a_pagar_centavos: number | null; iss_centavos: number | null }[];
  /** Federais devidos, antes das retenções e sem o ISS. */
  total_centavos: number;
  retido: { irpj_centavos: number; csll_centavos: number; pis_cofins_centavos: number; iss_centavos: number };
  /** Nulo = sem serviço ou sem a alíquota do município. */
  iss_centavos: number | null;
  /** O que vai nas guias: federais menos o retido, mais o ISS. */
  a_pagar_centavos: number;
  blocos: { titulo: string; passos: string[] }[];
  premissas: string[];
  avisos: string[];
}

export interface PainelPresumido {
  opcoes: AtividadePresumido[];
  /** Vazio = o escritório ainda não informou, e não há estimativa. */
  atividades: ParteAtividade[];
  estimativa: EstimativaPresumido | null;
  /** O que já foi lançado no mesmo período; só para o escritório. */
  lancado: { irpj_csll_centavos: number; pis_cofins_cbs_centavos: number; contas: string[] } | null;
}

export interface AtividadeMei {
  chave: string;
  rotulo: string;
  inss_pontos: number;
  icms: boolean;
  iss: boolean;
}

/** DAS-MEI do mês, limite do ano e DASN-SIMEI. */
export interface EstimativaMei {
  competencia: string;
  atividade: string;
  rotulo: string;
  inss_centavos: number;
  icms_centavos: number;
  iss_centavos: number;
  /** CBS + IBS: R$ 1,00 de 2027 em diante (Res. CGSN 190/2026); zero antes. */
  cbs_ibs_centavos: number;
  das_centavos: number;
  salario_minimo_centavos: number;
  vencimento: string;
  receita_ano_centavos: number;
  limite_centavos: number;
  meses_no_limite: number;
  situacao: "dentro" | "perto" | "ate20" | "acima20";
  excesso_centavos: number;
  das_excesso_centavos: number | null;
  projecao_ano_centavos: number;
  dasn: { ano: number; prazo: string; receita_centavos: number; das_do_ano_centavos: number; multa_um_mes_centavos: number };
  blocos: { titulo: string; passos: string[] }[];
  avisos: string[];
  premissas: string[];
}

export interface PainelMei {
  opcoes: AtividadeMei[];
  atividade: string | null;
  estimativa: EstimativaMei | null;
}

/** O que o escritório informa para comparar os regimes; nulo = não informado. Pontos: 500 = 5%. */
export interface InformadoRegimes {
  anexo: string | null;
  fator_r: boolean;
  iss_pontos: number | null;
  icms_pontos: number | null;
  ipi_pontos: number | null;
  rat_pontos: number | null;
  terceiros_pontos: number | null;
  salarios_mes_centavos: number | null;
  pro_labore_mes_centavos: number | null;
  /** Desoneração da folha: alíquota antiga da CPRB em centésimos de ponto; 0 = não está; nulo = não informado (conta com 20%). */
  cprb_pontos: number | null;
  suposicao: boolean;
}

export interface ComparacaoRegimes {
  de: string;
  ate: string;
  meses: string[];
  janela: string;
  receita_centavos: number;
  situacao: "simples" | "presumido" | "a_confirmar" | "falta_informar" | "sem_simples";
  conclusao: string;
  motivos: string[];
  faltam: { campo: string; texto: string }[];
  virada: string[];
  /** Nulo = falta dado para calcular. */
  linhas: { tributo: string; simples_centavos: number | null; presumido_centavos: number | null }[];
  simples_centavos: number | null;
  presumido_centavos: number | null;
  /** Presumido − Simples: positivo = o Simples custa menos. */
  diferenca_centavos: number | null;
  com_cbs: { simples_centavos: number; presumido_centavos: number; diferenca_centavos: number; frase: string } | null;
  blocos: { titulo: string; passos: string[] }[];
  premissas: string[];
  nao_entra: string[];
  avisos: string[];
  /** Regras por resultado que a conta alcança (19, 44): o selo só delas vem daqui. */
  regras_afetadas?: number[];
}

/** Simples Nacional × Lucro Presumido nos últimos 12 meses fechados (só o escritório). */
export interface PainelRegimes {
  no_simples: boolean;
  opcoes: AtividadePresumido[];
  atividades: ParteAtividade[];
  informado: InformadoRegimes;
  /** O que está nos lançamentos, para mostrar no formulário. */
  achados: { salarios_mes_centavos: number | null; pro_labore_mes_centavos: number | null; contas_da_folha: string[]; iss_centavos: number | null; icms_centavos: number | null };
  campos: ("iss" | "icms" | "ipi" | "desoneracao")[];
  comparacao: ComparacaoRegimes;
  opcao: { ate: string; vale_em: number; texto: string };
}

export interface AjusteGrupo {
  grupo: string;
  pct?: number | null;
  valor?: number | null;
}

export interface Cenario {
  receita_pct?: number | null;
  custos_acompanham_receita?: boolean | null;
  ajustes?: AjusteGrupo[];
}

export interface LinhaSimulada {
  grupo: string;
  rotulo: string;
  tipo: string;
  base: number;
  simulado: number;
  diferenca: number;
}

export interface Simulacao {
  competencia: string;
  linhas: LinhaSimulada[];
  resultado_base: number;
  resultado_simulado: number;
  margem_base: number | null;
  margem_simulada: number | null;
  ponto_equilibrio: number | null;
  das_base: number | null;
  das_simulado: number | null;
  premissas: string[];
}

// ---------- pedidos de pendência ----------

export interface ItemPedido {
  tipo: "movimento" | "lancamento";
  ref_id: number;
  data: string;
  descricao: string | null;
  valor: number;
}

export interface RascunhoPedido {
  assunto: string;
  corpo: string;
  itens: ItemPedido[];
  /** Perguntas que o fechamento sugere (já no texto). */
  perguntas?: string[];
  resolvidas_pelo_escritorio: number;
}

export interface PedidoPendencia {
  id: number;
  cliente_id: number;
  status: "rascunho" | "enviado" | "respondido" | "resolvido" | "cancelado";
  assunto: string;
  corpo: string;
  itens: ItemPedido[];
  criado_em: string;
  enviado_em: string | null;
  avisos: number;
  resposta: string | null;
  respondido_em: string | null;
  resolvido_em: string | null;
  lembretes?: number;
  lembrado_em?: string | null;
  /** Calculado em código: soma dos itens e quanto ainda falta explicar. */
  valor?: ValorPedido;
  respostas?: RespostaItem[];
  /** Só para o escritório: link de resposta sem login e atalho do WhatsApp com a mensagem pronta. */
  link?: string;
  whatsapp_url?: string;
  /** O que de fato saiu pela caixa de saída. */
  entrega?: import("./envio").Entrega;
  /** O que o escritório escreveu além do texto padrão. */
  recado?: string;
  /** Itens devolvidos ao cliente (resposta errada), com a nota. */
  devolucoes?: Devolucao[];
}

/** O escritório devolveu o item: respostas com id até `ate_resposta` não contam mais. */
export interface Devolucao {
  id: number;
  tipo: string;
  ref_id: number;
  nota: string;
  ate_resposta: number;
  usuario: string | null;
  criada_em: string;
}

export interface ValorPedido {
  total: number;
  respondido: number;
  faltando: number;
  itens: number;
  itens_respondidos: number;
  itens_faltando: number;
}

export interface RespostaItem {
  id: number;
  tipo: string | null;
  ref_id: number | null;
  texto: string;
  anexo_nome: string | null;
  anexo_tipo: string | null;
  canal: "link" | "portal" | "whatsapp";
  criada_em: string;
}

/** Pedido aberto pelo link de resposta (sem login). */
export interface PedidoPublico {
  cliente: string;
  escritorio: string;
  assunto: string;
  status: string;
  itens: ItemPedido[];
  respostas: RespostaItem[];
  valor: ValorPedido;
  validade: string;
  /** O que o escritório escreveu além do texto padrão (uma pergunta a mais). */
  recado?: string | null;
  devolucoes?: Devolucao[];
}

export interface WhatsappCliente {
  whatsapp: string | null;
  api_configurada: boolean;
}

export interface ValorEntregue {
  fechamentos_revisados: number;
  aprovados_sem_edicao: number;
  pct_aprovados_sem_edicao: number | null;
  horas_poupadas_estimadas: number;
  premissa_horas: string;
  ia_30d: {
    chamadas: number;
    fechamentos_com_ia: number;
    correcoes_do_verificador: number;
    tokens_entrada: number;
    tokens_saida: number;
    custo_estimado_usd: number | null;
  };
}

export interface Operacao {
  valor: ValorEntregue;
  emails_sistema: Record<string, number>;
  fontes: { total: number; com_erro: number; agendadas: number };
  avisos_pendentes: number;
  /** Réplica do banco fora do servidor (Litestream). Ausente em versões antigas do servidor. */
  backup?: Backup;
}

// Na partida, o portão de acesso e o estado pedem a saúde ao mesmo tempo: uma chamada só.
let saudeEmCurso: Promise<Saude> | null = null;
function saudeUnica(): Promise<Saude> {
  saudeEmCurso ??= req<Saude>("/api/saude").finally(() => setTimeout(() => (saudeEmCurso = null), 1000));
  return saudeEmCurso;
}

// ---------- notas fiscais × receita ----------

export interface NotaVenda { id: number; numero: string | null; modelo: string | null; data: string; centavos: number; documento: string | null; nome: string | null }
export interface ReceitaLancada {
  id: number; data: string; centavos: number; documento: string | null; descricao: string | null; contraparte_documento: string | null; contraparte: string | null;
}
export interface LigacaoNota { notas: number[]; lancamentos: number[]; notas_centavos: number; receita_centavos: number }
export interface NotasDoMes {
  competencia: string;
  meses: { competencia: string; notas: number; notas_centavos: number; receita_centavos: number; diferenca_centavos: number }[];
  resumo: {
    notas: number; notas_centavos: number; devolucoes_centavos: number; receitas: number; receita_centavos: number; diferenca_centavos: number; casadas: number;
    sem_lancamento: number[]; sem_lancamento_centavos: number;
    sem_nota: number[]; sem_nota_centavos: number;
    valor_diferente: LigacaoNota[]; valor_diferente_centavos: number;
    canceladas_lancadas: LigacaoNota[]; canceladas_lancadas_centavos: number;
    /** As linhas que explicam a diferença; somam a própria diferença. */
    conta: { rotulo: string; centavos: number }[];
  };
  fora: { situacao: string; qtd: number; centavos: number }[];
  compras_centavos: number;
  notas: Record<number, NotaVenda>;
  lancamentos: Record<number, ReceitaLancada>;
}

export const api = {
  saude: () => saudeUnica(),
  login: (email: string, senha: string, codigo?: string) => req<Sessao>("/api/login", json("POST", { email, senha, codigo })),
  cadastro: (d: { escritorio: string; nome: string; email: string; senha: string }) => req<Sessao>("/api/cadastro", json("POST", d)),
  esqueciSenha: (email: string) => req<{ mensagem: string }>("/api/senha/esqueci", json("POST", { email })),
  consultarToken: (t: string) => req<{ finalidade: "redefinir" | "convite"; nome: string; email: string }>(`/api/senha/token?token=${encodeURIComponent(t)}`),
  redefinirSenha: (t: string, senha: string) => req<{ mensagem: string }>("/api/senha/redefinir", json("POST", { token: t, senha })),
  iniciar2fa: () => req<{ segredo: string; uri: string }>("/api/2fa/iniciar", json("POST")),
  /** Devolve os 10 códigos de recuperação (mostrados uma vez só). */
  ativar2fa: (codigo: string) => req<{ codigos: string[] }>("/api/2fa/ativar", json("POST", { codigo })),
  /** `codigo`: do aplicativo ou de recuperação. */
  desativar2fa: (codigo: string, senha: string) => req<void>("/api/2fa/desativar", json("POST", { codigo, senha })),
  codigosRecuperacao: () => req<{ restantes: number; total: number }>("/api/2fa/codigos"),
  gerarCodigosRecuperacao: (codigo: string, senha: string) => req<{ codigos: string[] }>("/api/2fa/codigos", json("POST", { codigo, senha })),
  /** Sócio: zera o segundo fator de alguém da equipe (perdeu celular e códigos). */
  zerar2fa: (usuarioId: number) => req<void>(`/api/usuarios/${usuarioId}/2fa`, { method: "DELETE" }),
  reenviarConvite: (id: number) => req<void>(`/api/usuarios/${id}/convite`, json("POST")),
  configuracaoInicial: (d: { escritorio: string; nome: string; email: string; senha: string }) =>
    req<Sessao>("/api/configuracao-inicial", json("POST", d)),
  logout: () => req<void>("/api/logout", json("POST")),
  eu: () => req<Usuario>("/api/eu"),
  equipe: () => req<MembroEquipe[]>("/api/usuarios"),
  criarUsuario: (d: { nome: string; email: string; senha?: string; papel: Papel; cliente_id: number | null }) =>
    req<MembroEquipe>("/api/usuarios", json("POST", d)),
  alterarAtivo: (id: number, ativo: boolean) => req<void>(`/api/usuarios/${id}`, json("PATCH", { ativo })),
  auditoria: () => req<RegistroAuditoria[]>("/api/auditoria"),
  /** LGPD: baixa o `.zip` com os dados e os arquivos da empresa; o nome vem do servidor. */
  exportarCliente: async (id: number) => {
    const headers = new Headers();
    const t = token();
    if (t) headers.set("Authorization", `Bearer ${t}`);
    const res = await fetch(`/api/clientes/${id}/exportar`, { headers });
    if (!res.ok) throw new ErroApi(await mensagemDeErro(res), res.status);
    const url = URL.createObjectURL(await res.blob());
    const a = document.createElement("a");
    a.href = url;
    a.download = /filename="([^"]+)"/.exec(res.headers.get("content-disposition") ?? "")?.[1] ?? `ledvia-empresa-${id}.zip`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  },
  /** O que mostrar ao sócio antes de excluir: arquivos que também são de outra empresa. */
  antesDeExcluir: (id: number) => req<AntesDeExcluir>(`/api/clientes/${id}/exclusao`),
  excluirCliente: (id: number) => req<void>(`/api/clientes/${id}`, { method: "DELETE" }),
  formulas: () => req<Formula[]>("/api/formulas"),
  regras: () => req<PacoteRegras>("/api/regras"),
  clientes: () => req<Cliente[]>("/api/clientes"),
  criarCliente: (c: NovoCliente) => req<Cliente>("/api/clientes", json("POST", c)),
  /** Texto vazio apaga o campo. Sem `confirmar`, a troca que afeta notas ou mês aprovado volta 409 com `efeito`. */
  editarCliente: (id: number, c: Required<NovoCliente> & { confirmar: boolean }) => req<Cliente>(`/api/clientes/${id}`, json("PATCH", c)),
  demo: () => req<{ clientes: Cliente[] }>("/api/demo", json("POST", {})),

  resumo: (id: number, competencia?: string) =>
    req<Resumo>(
      `/api/clientes/${id}/resumo${competencia ? `?competencia=${encodeURIComponent(competencia)}` : ""}`,
    ),

  catalogo: () => req<Plugin[]>("/api/fontes/catalogo"),
  fontes: (id: number) => req<Fonte[]>(`/api/clientes/${id}/fontes`),
  saudeFontes: (id: number) => req<SaudeFonte[]>(`/api/clientes/${id}/saude-fontes`),
  agendar: (fonteId: number, agendamento: Fonte["agendamento"]) =>
    req<Fonte>(`/api/fontes/${fonteId}/agendamento`, json("PUT", { agendamento })),
  criarFonte: (id: number, corpo: { tipo: string; nome: string; config: Record<string, string> }) =>
    req<Fonte>(`/api/clientes/${id}/fontes`, json("POST", corpo)),
  /** A API do ERP mudou de propósito: recomeça a referência do contrato e aplica o último envio. */
  aceitarContrato: (fonteId: number) => req<Ingestao>(`/api/fontes/${fonteId}/aceitar-contrato`, { method: "POST" }),
  sincronizar: (fonteId: number, periodo: { de?: string; ate?: string } = {}) =>
    req<Ingestao>(`/api/fontes/${fonteId}/sincronizar`, json("POST", periodo)),
  notasDoMes: (id: number, competencia?: string) => req<NotasDoMes>(`/api/clientes/${id}/notas${competencia ? `?competencia=${competencia}` : ""}`),
  /** Vários arquivos num pedido só valem para notas fiscais (XML e .zip). */
  enviarArquivo: (id: number, arquivo: File | File[], tipo?: string) => {
    const fd = new FormData();
    for (const a of Array.isArray(arquivo) ? arquivo : [arquivo]) fd.append("arquivo", a);
    if (tipo) fd.append("tipo", tipo);
    return req<Ingestao>(`/api/clientes/${id}/arquivos`, { method: "POST", body: fd });
  },
  ingestoes: (id: number) => req<Ingestao[]>(`/api/clientes/${id}/ingestoes`),
  notasGoverno: (id: number) => req<NotasGoverno>(`/api/clientes/${id}/notas-governo`),
  enviarCertificado: (id: number, arquivo: File, senha: string, uf: string) => {
    const fd = new FormData();
    fd.append("arquivo", arquivo);
    fd.append("senha", senha);
    fd.append("uf", uf);
    return req<CertificadoCliente>(`/api/clientes/${id}/notas-governo/certificado`, { method: "POST", body: fd });
  },
  removerCertificado: (id: number) => req<{ removido: boolean }>(`/api/clientes/${id}/notas-governo/certificado`, { method: "DELETE" }),
  buscarNotasGoverno: (id: number) => req<BuscaNotasGoverno[]>(`/api/clientes/${id}/notas-governo/buscar`, { method: "POST" }),
  emailEntrada: (id: number) => req<EmailEntrada>(`/api/clientes/${id}/email-entrada`),
  trocarEmailEntrada: (id: number) => req<EmailEntrada>(`/api/clientes/${id}/email-entrada/trocar`, { method: "POST" }),
  aprovarRemetente: (id: number, email: string) => req<EmailEntrada>(`/api/clientes/${id}/email-entrada/remetentes`, json("POST", { email })),
  removerRemetente: (id: number, remetente: number) => req<EmailEntrada>(`/api/clientes/${id}/email-entrada/remetentes/${remetente}`, { method: "DELETE" }),
  aprovarMensagemEmail: (id: number, mensagem: number, lembrar_remetente: boolean) =>
    req<MensagemEmail>(`/api/clientes/${id}/email-entrada/mensagens/${mensagem}/aprovar`, json("POST", { lembrar_remetente })),
  recusarMensagemEmail: (id: number, mensagem: number) => req<MensagemEmail>(`/api/clientes/${id}/email-entrada/mensagens/${mensagem}/recusar`, { method: "POST" }),
  folhas: (id: number) => req<FolhaImportada[]>(`/api/clientes/${id}/folha`),
  previaFolha: (id: number, arquivo: File, competencia: string) => {
    const fd = new FormData();
    fd.append("competencia", competencia);
    fd.append("arquivo", arquivo);
    return req<PreviaFolha>(`/api/clientes/${id}/folha/previa`, { method: "POST", body: fd });
  },
  relerFolha: (id: number, p: { arquivo_id: number; competencia: string; mapeamento?: MapeamentoFolha }) => req<PreviaFolha>(`/api/clientes/${id}/folha/reler`, json("POST", p)),
  lancarFolha: (id: number, p: { arquivo_id: number; competencia: string; mapeamento?: MapeamentoFolha }) =>
    req<{ folha: FolhaImportada; ingestao: Ingestao }>(`/api/clientes/${id}/folha/lancar`, json("POST", p)),
  leituras: () => req<LeituraMemorizada[]>("/api/leituras"),
  esquecerLeitura: (id: number) => req<void>(`/api/leituras/${id}`, { method: "DELETE" }),
  arquivosDoCliente: (id: number) => req<ArquivoEnviado[]>(`/api/clientes/${id}/arquivos`),
  reler: (arquivoId: number) => req<Importacao>(`/api/arquivos-enviados/${arquivoId}/reler`, { method: "POST" }),
  previaDesfazer: (clienteId: number, arquivoId: number) => req<PreviaDesfazer>(`/api/clientes/${clienteId}/arquivos/${arquivoId}/desfazer`),
  desfazerImportacao: (clienteId: number, arquivoId: number, c: { lancamentos: number; apagar_editados: boolean; ciente_aprovados: boolean }) =>
    req<Desfeito>(`/api/clientes/${clienteId}/arquivos/${arquivoId}/desfazer`, json("POST", c)),
  duplicidades: (id: number) => req<Duplicidades>(`/api/clientes/${id}/duplicidades`),
  ignorarDuplicado: (id: number, ignorar: number, manter: number) => req<void>(`/api/clientes/${id}/duplicidades`, json("POST", { ignorar, manter })),
  naoEDuplicado: (id: number, a: number, b: number) => req<void>(`/api/clientes/${id}/duplicidades`, json("POST", { manter_ambos: [a, b] })),
  desfazerDuplicidade: (id: number, decisao: number) => req<void>(`/api/clientes/${id}/duplicidades/${decisao}`, { method: "DELETE" }),
  saudeDados: () => req<SaudeDados>("/api/saude-dados"),
  conferencia: (id: number) => req<Conferencia>(`/api/clientes/${id}/conferencia`),
  conferirDeNovo: (id: number) => req<Conferencia>(`/api/clientes/${id}/conferencia`, { method: "POST" }),
  definirSaldoInicial: (id: number, conta: number, valor: number, data?: string) =>
    req<Conferencia>(`/api/clientes/${id}/contas-bancarias/${conta}/saldo-inicial`, json("PUT", { valor, data })),
  exclusoesOrigem: (id: number) => req<ExclusoesOrigem>(`/api/clientes/${id}/exclusoes-origem`),
  aplicarExclusoes: (id: number, ingestao_id: number) =>
    req<{ aplicadas: number }>(`/api/clientes/${id}/exclusoes-origem/aplicar`, json("POST", { ingestao_id })),
  desfazerExclusao: (id: number, exclusao: number) => req<void>(`/api/clientes/${id}/exclusoes-origem/${exclusao}`, { method: "DELETE" }),
  /** Planilha de qualquer formato: a IA lê a estrutura, o motor aplica e confere; cria os clientes que faltarem. */
  importar: (arquivo: File, clienteId?: number) => {
    const fd = new FormData();
    fd.append("arquivo", arquivo);
    if (clienteId !== undefined) fd.append("cliente_id", String(clienteId));
    return req<Importacao>("/api/importar", { method: "POST", body: fd });
  },
  /** Guarda o arquivo e começa a leitura em segundo plano (estado "lendo"); nada entra na base. */
  previaImportacao: (arquivo: File, clienteId?: number) => {
    const fd = new FormData();
    fd.append("arquivo", arquivo);
    if (clienteId !== undefined) fd.append("cliente_id", String(clienteId));
    return req<RegistroImportacao>("/api/importar/previa", { method: "POST", body: fd });
  },
  importacao: (id: number) => req<RegistroImportacao>(`/api/importacoes/${id}`),
  importacoes: () => req<{ id: number; nome: string; estado: EstadoImportacao; cliente_id: number | null; erro: string | null; criada_em: string; atualizada_em: string }[]>("/api/importacoes"),
  confirmarImportacao: (id: number, d: DecisaoImportacao) => req<RegistroImportacao>(`/api/importacoes/${id}/confirmar`, json("POST", d)),
  responderImportacao: (id: number, respostas: { duvida: number; opcao: number }[]) =>
    req<RegistroImportacao>(`/api/importacoes/${id}/responder`, json("POST", { respostas })),
  descartarImportacao: (id: number) => req<void>(`/api/importacoes/${id}/descartar`, { method: "POST" }),

  fpa: (id: number, competencia?: string) =>
    req<LeituraFpa>(`/api/clientes/${id}/fpa${competencia ? `?competencia=${encodeURIComponent(competencia)}` : ""}`),
  salvarOrcamento: (id: number, competencia: string, linhas: { grupo: string; valor: number }[]) =>
    req<LeituraFpa>(`/api/clientes/${id}/orcamento`, json("PUT", { competencia, linhas })),

  fechamentos: (id: number) => req<Fechamento[]>(`/api/clientes/${id}/fechamentos`),
  /** Mês sem lançamento é recusado, a menos que o contador confirme `semMovimento`. */
  gerarFechamento: (id: number, competencia: string, semMovimento = false) =>
    req<Fechamento>(`/api/clientes/${id}/fechamentos`, json("POST", { competencia, sem_movimento: semMovimento })),
  /** `null` onde a rota não existe (demonstração gravada antes dela). */
  resumoRevisao: (id: number, competencia: string) =>
    req<ResumoRevisao>(`/api/clientes/${id}/fechamentos/${competencia}/resumo-revisao`).catch((e) => {
      if (e instanceof ErroApi && e.status === 404) return null;
      throw e;
    }),
  pendenciasMes: (id: number, competencia: string) => req<PendenciasMes>(`/api/clientes/${id}/fechamentos/${competencia}/pendencias`),
  /** Com item por resolver, só aprova com `confirmar` (409 traz a lista em `pendencias`). */
  revisarFechamento: (id: number, competencia: string, nota?: string, minutos?: number | null, confirmar = false, versao?: string) =>
    req<Fechamento & { avisos_enfileirados: number; email_ligado?: boolean }>(`/api/clientes/${id}/fechamentos/${competencia}/revisao`, json("POST", { nota: nota ?? null, minutos: minutos ?? null, confirmar_pendencias: confirmar, versao: versao ?? null })),
  reabrirFechamento: (id: number, competencia: string) =>
    req<Fechamento>(`/api/clientes/${id}/fechamentos/${competencia}/revisao`, { method: "DELETE" }),

  carteira: () => req<LinhaCarteira[]>("/api/carteira"),
  /** Migração da carteira: a prévia não grava nada; a tela manda o mesmo arquivo a cada ajuste. */
  previaCarteira: (arquivo: File, pedido: PedidoCarteira) => req<PreviaCarteira>("/api/carteira/importar/previa", { method: "POST", body: envioCarteira(arquivo, pedido) }),
  importarCarteira: (arquivo: File, pedido: PedidoCarteira, esperado: { novos: number; atualizar: number }) =>
    req<CarteiraImportada>("/api/carteira/importar", { method: "POST", body: envioCarteira(arquivo, pedido, esperado) }),
  importacoesCarteira: () => req<ImportacaoCarteira[]>("/api/carteira/importacoes"),
  desfazerCarteira: (id: number) => req<CarteiraDesfeita>(`/api/carteira/importacoes/${id}/desfazer`, { method: "POST" }),
  cadastroPendente: () => req<PendenciaCadastro[]>("/api/carteira/cadastro-pendente"),
  avisosDaCarteira: () => semGravacao(req<ResumoAvisos[]>("/api/avisos-do-mes")),
  avisosDoMes: (id: number) => semGravacao(req<AvisosDoMes>(`/api/clientes/${id}/avisos-do-mes`)),
  sugestoesCategoria: (id: number) => req<SugestaoCategoria[]>(`/api/clientes/${id}/sugestoes/categorias`),
  aceitarCategorias: (id: number, itens: { lancamento_id: number; categoria_id: number }[]) =>
    req<{ aplicados: number }>(`/api/clientes/${id}/sugestoes/categorias/aceitar`, json("POST", { itens })),
  sugestoesConciliacao: (id: number) => req<SugestaoConciliacao[]>(`/api/clientes/${id}/sugestoes/conciliacao`),
  conciliar: (id: number, movimento_id: number, lancamento_id: number) =>
    req<void>(`/api/clientes/${id}/conciliacao`, json("POST", { movimento_id, lancamento_id })),
  desfazerConciliacao: (id: number, movimento: number) => req<void>(`/api/clientes/${id}/conciliacao/${movimento}`, { method: "DELETE" }),
  filaFechamentos: (competencia?: string) =>
    req<{ competencia: string; itens: ItemFila[] }>(`/api/fechamentos/fila${competencia ? `?competencia=${competencia}` : ""}`),
  gerarLote: (competencia: string) => req<LoteFechamento>("/api/fechamentos/lote", json("POST", { competencia })),
  lotes: () => req<LoteFechamento[]>("/api/fechamentos/lotes"),
  lote: (id: number) => req<LoteFechamento>(`/api/fechamentos/lotes/${id}`),
  marca: () => req<MarcaEscritorio>("/api/escritorio/marca"),
  salvarNomeMarca: (nome: string) => req<MarcaEscritorio>("/api/escritorio/marca", json("PUT", { nome })),
  enviarLogoMarca: (arquivo: Blob) => req<MarcaEscritorio>("/api/escritorio/marca/logo", { method: "PUT", body: arquivo }),
  removerLogoMarca: () => req<MarcaEscritorio>("/api/escritorio/marca/logo", { method: "DELETE" }),
  /** O logo como `data:` (a rota pede o token, então não serve de endereço para uma imagem). */
  logoMarca: async (): Promise<string> => {
    const headers = new Headers();
    const t = token();
    if (t) headers.set("Authorization", `Bearer ${t}`);
    const res = await fetch("/api/escritorio/marca/logo", { headers });
    if (!res.ok) throw new ErroApi(await mensagemDeErro(res), res.status);
    const arquivo = await res.blob();
    return new Promise((ok, falha) => {
      const l = new FileReader();
      l.onload = () => ok(String(l.result));
      l.onerror = () => falha(new ErroApi("Não consegui ler o logo do escritório.", 0));
      l.readAsDataURL(arquivo);
    });
  },
  configuracaoEscritorio: () => req<ConfiguracaoEscritorio>("/api/escritorio/configuracao"),
  /** Salva só o que mudou: lê a configuração atual e junta (um campo não apaga o outro). */
  salvarConfiguracaoEscritorio: async (mudanca: Partial<ConfiguracaoEscritorio>) => {
    const atual = await req<ConfiguracaoEscritorio>("/api/escritorio/configuracao");
    return req<ConfiguracaoEscritorio>("/api/escritorio/configuracao", json("PUT", { ...atual, ...mudanca }));
  },
  rotinas: () => req<Rotina[]>("/api/rotinas"),
  rascunhoRotina: (texto: string) => req<{ plano: PlanoRotina; descricao: string[]; duvidas: string[] }>("/api/rotinas/rascunho", json("POST", { texto })),
  criarRotina: (plano: PlanoRotina, texto_original?: string) => req<Rotina>("/api/rotinas", json("POST", { plano, texto_original: texto_original ?? null })),
  alterarRotina: (id: number, ativa: boolean) => req<Rotina>(`/api/rotinas/${id}`, json("PATCH", { ativa })),
  apagarRotina: (id: number) => req<void>(`/api/rotinas/${id}`, { method: "DELETE" }),
  executarRotina: (id: number) => req<Rotina>(`/api/rotinas/${id}/executar`, { method: "POST" }),
  preparos: () => req<PreparoResumido[]>("/api/preparos"),
  preparo: (id: number) => req<Preparo>(`/api/preparos/${id}`),
  preparar: (competencia?: string) => req<Preparo>("/api/preparos", json("POST", { competencia: competencia ?? null })),
  editarExplicacao: (id: number, competencia: string, e: Explicacao) =>
    req<Fechamento>(`/api/clientes/${id}/fechamentos/${competencia}/explicacao`, json("PUT", e)),
  edicoes: (id: number, competencia: string) => req<EdicaoFechamento[]>(`/api/clientes/${id}/fechamentos/${competencia}/edicoes`),
  recibo: (id: number, competencia: string, grupo: string) =>
    req<Recibo>(`/api/clientes/${id}/recibo?competencia=${competencia}&grupo=${encodeURIComponent(grupo)}`),
  origem: (id: number, lancamento: number) => req<Origem>(`/api/clientes/${id}/lancamentos/${lancamento}/origem`),
  ponte: (id: number, competencia: string) => req<Ponte>(`/api/clientes/${id}/ponte?competencia=${competencia}`),
  porQueMudou: (id: number, competencia: string) => req<PorQueMudou>(`/api/clientes/${id}/por-que-mudou?competencia=${competencia}`),
  /** Sem competência: o último mês com lançamento, inclusive o em curso. */
  resultadoPorDia: (id: number, periodo: TipoPeriodo, competencia?: string) =>
    req<ResultadoDiario>(`/api/clientes/${id}/resultado-por-dia?${competencia ? `competencia=${competencia}&` : ""}periodo=${periodo}`),
  caixa13: (id: number) => req<PrevisaoCaixa>(`/api/clientes/${id}/caixa-13-semanas`),
  benchmark: (id: number) => req<Benchmark>(`/api/clientes/${id}/benchmark`),
  definirCnae: (id: number, cnae: string) => req<Benchmark>(`/api/clientes/${id}/cnae`, json("PUT", { cnae })),
  anotar: (id: number, a: { competencia: string; conta?: string; texto: string; nao_recorrente: boolean }) =>
    req<Anotacao>(`/api/clientes/${id}/anotacoes`, json("POST", a)),
  apagarAnotacao: (id: number, anotacao: number) => req<void>(`/api/clientes/${id}/anotacoes/${anotacao}`, { method: "DELETE" }),
  tokensApi: () => req<TokenApi[]>("/api/tokens-api"),
  criarTokenApi: (nome: string) => req<TokenApi & { chave: string }>("/api/tokens-api", json("POST", { nome })),
  revogarTokenApi: (id: number) => req<void>(`/api/tokens-api/${id}`, { method: "DELETE" }),
  memoria: (busca?: string) => req<Anotacao[]>(`/api/memoria${busca ? `?busca=${encodeURIComponent(busca)}` : ""}`),
  simples: (id: number, competencia: string, folha?: number | null) =>
    req<EstimativaDas>(`/api/clientes/${id}/simples?competencia=${competencia}${folha != null ? `&folha=${folha}` : ""}`),
  /** `null` = o cliente não tem nota com itens. */
  dasSeparado: (id: number, competencia: string) => req<PainelDas | null>(`/api/clientes/${id}/simples/separado?competencia=${competencia}`),
  salvarTributacao: (id: number, anexo_simples: string | null, fator_r: boolean) =>
    req<void>(`/api/clientes/${id}/tributacao`, json("PUT", { anexo_simples, fator_r })),
  presumido: (id: number, competencia: string) => req<PainelPresumido>(`/api/clientes/${id}/presumido?competencia=${competencia}`),
  mei: (id: number, competencia: string) => req<PainelMei>(`/api/clientes/${id}/mei?competencia=${competencia}`),
  salvarAtividadeMei: (id: number, atividade_mei: string) => req<void>(`/api/clientes/${id}/tributacao`, json("PUT", { atividade_mei })),
  salvarAtividadesPresumido: (id: number, atividades_presumido: ParteAtividade[]) =>
    req<void>(`/api/clientes/${id}/tributacao`, json("PUT", { atividades_presumido })),
  compararRegimes: (id: number, competencia: string) => req<PainelRegimes>(`/api/clientes/${id}/comparar-regimes?competencia=${competencia}`),
  salvarComparacaoRegimes: (id: number, comparacao_regimes: InformadoRegimes, atividades_presumido: ParteAtividade[]) =>
    req<void>(`/api/clientes/${id}/tributacao`, json("PUT", { comparacao_regimes, atividades_presumido })),
  simular: (id: number, competencia: string, cenario: Cenario) =>
    req<Simulacao>(`/api/clientes/${id}/simulacao`, json("POST", { competencia, cenario })),
  pedidos: (id: number) => req<PedidoPendencia[]>(`/api/clientes/${id}/pedidos`),
  rascunhoPedido: (id: number) => req<RascunhoPedido>(`/api/clientes/${id}/pedidos/rascunho`),
  criarPedido: (id: number, p: { assunto: string; corpo: string; itens: ItemPedido[] }) =>
    req<PedidoPendencia>(`/api/clientes/${id}/pedidos`, json("POST", p)),
  acaoPedido: (id: number, pedido: number, acao: "enviar" | "resolver" | "descartar") =>
    req<PedidoPendencia>(`/api/clientes/${id}/pedidos/${pedido}/${acao}`, { method: "POST" }),
  versaoPedidos: (id: number) => req<{ versao: string }>(`/api/clientes/${id}/pedidos/versao`).then((r) => r.versao),
  devolverPedido: (id: number, pedido: number, tipo: string, ref_ids: number[], nota: string) =>
    req<PedidoPendencia>(`/api/clientes/${id}/pedidos/${pedido}/devolver`, json("POST", { tipo, ref_ids, nota })),
  whatsappCliente: (id: number) => req<WhatsappCliente>(`/api/clientes/${id}/whatsapp`),
  definirWhatsapp: (id: number, whatsapp: string | null) => req<WhatsappCliente>(`/api/clientes/${id}/whatsapp`, json("PUT", { whatsapp })),
  lembrarPedido: (id: number, pedido: number) =>
    req<{ texto: string; whatsapp_url: string; enfileirado: boolean }>(`/api/clientes/${id}/pedidos/${pedido}/lembrar`, { method: "POST" }),
  obrigacoes: (mes?: string) => req<PainelObrigacoes>(`/api/obrigacoes${consulta({ mes })}`),
  perfilObrigacoes: (id: number, tem_folha: boolean, tem_parcelamento: boolean) =>
    req<{ tem_folha: boolean; tem_parcelamento: boolean }>(`/api/clientes/${id}/obrigacoes/perfil`, json("PUT", { tem_folha, tem_parcelamento })),
  responsavelObrigacao: (id: number, chave: string, competencia: string, vencimento: string, responsavel_id: number | null) =>
    req<{ ok: boolean }>(`/api/clientes/${id}/obrigacoes/responsavel`, json("PUT", { chave, competencia, vencimento, responsavel_id })),
  enviarGuia: (id: number, form: FormData) => req<{ guia_id: number }>(`/api/clientes/${id}/guias`, { method: "POST", body: form }),
  marcarGuiaPaga: (id: number, guia: number, paga: boolean) => req<{ paga: boolean }>(`/api/clientes/${id}/guias/${guia}/paga`, json("POST", { paga })),
  guiasDoCliente: (id: number) => req<GuiaPortal[]>(`/api/clientes/${id}/guias`),
  memoriaPgdas: (id: number, competencia?: string) => req<MemoriaPgdas>(`/api/clientes/${id}/pgdas${consulta({ competencia })}`),
  defis: (id: number, ano?: number) => req<RascunhoDefis>(`/api/clientes/${id}/defis${consulta({ ano: ano ? String(ano) : undefined })}`),
  /** Excel ou PDF da memória do PGDAS-D (`pgdas`) ou do rascunho da DEFIS (`defis`). */
  baixarPgdas: async (id: number, qual: "pgdas" | "defis", periodo: string, formato: "xlsx" | "pdf") => {
    const headers = new Headers();
    const t = token();
    if (t) headers.set("Authorization", `Bearer ${t}`);
    const filtro = qual === "pgdas" ? { competencia: periodo, formato } : { ano: periodo, formato };
    const res = await fetch(`/api/clientes/${id}/${qual}/exportar${consulta(filtro)}`, { headers });
    if (!res.ok) throw new ErroApi(await mensagemDeErro(res), res.status);
    const url = URL.createObjectURL(await res.blob());
    const a = document.createElement("a");
    a.href = url;
    a.download = /filename="([^"]+)"/.exec(res.headers.get("content-disposition") ?? "")?.[1] ?? `${qual}-${periodo}.${formato}`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  },
  honorarios: (mes?: string) => req<CarteiraHonorarios>(`/api/honorarios${consulta({ mes })}`),
  salvarPix: (p: PixEscritorio) => req<PixEscritorio>("/api/honorarios/pix", json("PUT", p)),
  salvarHonorario: (id: number, c: NovoHonorario) => req<{ cadastro: CadastroHonorario | null }>(`/api/clientes/${id}/honorario`, json("PUT", c)),
  incluirExtra: (id: number, competencia: string, descricao: string, valor: string) =>
    req<{ extra_id: number }>(`/api/clientes/${id}/honorario/extras`, json("POST", { competencia, descricao, valor })),
  removerExtra: (id: number, extra: number) => req<void>(`/api/clientes/${id}/honorario/extras/${extra}`, { method: "DELETE" }),
  cobrancasDoCliente: (id: number) => req<Cobranca[]>(`/api/clientes/${id}/cobrancas`),
  cobrancaEnviada: (id: number, cobranca: number) => req<{ ok: boolean }>(`/api/clientes/${id}/cobrancas/${cobranca}/enviada`, { method: "POST" }),
  cobrancaPaga: (id: number, cobranca: number, paga: boolean) => req<{ paga: boolean }>(`/api/clientes/${id}/cobrancas/${cobranca}/paga`, json("POST", { paga })),
  permissaoHonorarios: (usuario: number, ve_honorarios: boolean) => req<{ ve_honorarios: boolean }>(`/api/usuarios/${usuario}/honorarios`, json("PUT", { ve_honorarios })),
  /** Abre o PDF numa aba. Aberto pelo cliente, o servidor registra a abertura. */
  abrirGuia: async (id: number, guia: number) => {
    const aba = window.open("", "_blank");
    const headers = new Headers();
    const t = token();
    if (t) headers.set("Authorization", `Bearer ${t}`);
    const res = await fetch(`/api/clientes/${id}/guias/${guia}/arquivo`, { headers });
    if (!res.ok) {
      aba?.close();
      throw new ErroApi(await mensagemDeErro(res), res.status);
    }
    const url = URL.createObjectURL(await res.blob());
    if (aba) aba.location.href = url;
    else window.open(url, "_blank", "noopener");
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  },
  abrirAnexo: async (id: number, pedido: number, resposta: number) => {
    const headers = new Headers();
    const t = token();
    if (t) headers.set("Authorization", `Bearer ${t}`);
    const res = await fetch(`/api/clientes/${id}/pedidos/${pedido}/respostas/${resposta}/anexo`, { headers });
    if (!res.ok) throw new ErroApi(await mensagemDeErro(res), res.status);
    const url = URL.createObjectURL(await res.blob());
    window.open(url, "_blank", "noopener");
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  },
  pedidoPublico: (tokenLink: string) => req<PedidoPublico>(`/api/publico/pedidos/${tokenLink}`, { headers: { Authorization: "" } }),
  responderPublico: (tokenLink: string, form: FormData) =>
    req<PedidoPublico>(`/api/publico/pedidos/${tokenLink}/respostas`, { method: "POST", body: form, headers: { Authorization: "" } }),
  responderPedido: (id: number, pedido: number, resposta: string) =>
    req<PedidoPendencia>(`/api/clientes/${id}/pedidos/${pedido}/resposta`, json("POST", { resposta })),
  operacao: () => req<Operacao>("/api/operacao"),
  envios: () => req<Envios>("/api/envios"),
  piloto: (de?: string, ate?: string) => req<PainelPiloto>(`/api/piloto${consulta({ de, ate })}`),
  oportunidades: () => req<ListaOportunidades>("/api/oportunidades"),
  afetados: (competencia?: string) => req<PainelAfetados>(`/api/escritorio/afetados${consulta({ competencia })}`),
  diagnosticos: () => req<CarteiraDiagnostico>("/api/diagnosticos"),
  diagnostico: (id: number) => req<Diagnostico>(`/api/clientes/${id}/diagnostico`),
  decisaoReforma: () => req<DecisaoReforma>("/api/reforma/decisao"),
  /** b2b, cbs e ibs em % (ex.: 80, 10.4, 0.1); vazios usam o padrão do motor. */
  reforma: (id: number, competencia: string, p: { b2b?: number | null; cbs?: number | null; ibs?: number | null }) =>
    req<SimulacaoReforma>(`/api/clientes/${id}/reforma${consulta({ competencia, b2b: p.b2b?.toString(), cbs: p.cbs?.toString(), ibs: p.ibs?.toString() })}`),
  oportunidadesCliente: (id: number, competencia?: string) => req<ListaOportunidades>(`/api/clientes/${id}/oportunidades${consulta({ competencia })}`),
  decidirOportunidade: (id: number, chave: string, decisao: "aceita" | "descartada" | "reabrir", competencia?: string) =>
    req<Oportunidade>(`/api/clientes/${id}/oportunidades/decisao`, json("POST", { chave, decisao, competencia })),
  configurarPiloto: (c: ConfiguracaoPiloto) => req<ConfiguracaoPiloto>("/api/piloto/configuracao", json("PUT", c)),
  registrarLinhaDeBase: (b: { minutos_por_fechamento: number; cliente_id?: number | null; competencia?: string | null; observacao?: string | null }) =>
    req<{ id: number }>("/api/piloto/linha-de-base", json("POST", b)),
  apagarLinhaDeBase: (id: number) => req<void>(`/api/piloto/linha-de-base/${id}`, { method: "DELETE" }),
  registrarOcorrencia: (o: { tipo: TipoOcorrencia; descricao: string; cliente_id?: number | null; competencia?: string | null }) =>
    req<{ id: number }>("/api/piloto/ocorrencias", json("POST", o)),
  eventoPiloto: (tipo: TipoEventoPiloto, cliente_id?: number | null, referencia?: string) =>
    req<void>("/api/piloto/eventos", json("POST", { tipo, cliente_id: cliente_id ?? null, referencia: referencia ?? null })),
  /** Baixa o CSV do piloto (precisa do token, então não dá para usar um link simples). */
  dominio: (id: number, competencia: string) => req<PreparoDominio>(`/api/clientes/${id}/dominio${consulta({ competencia })}`),
  salvarDeparaDominio: (id: number, contas: { conta: string; nome: string; codigo: string }[]) =>
    req<{ salvas: number }>(`/api/clientes/${id}/dominio/contas`, json("PUT", { contas })),
  exportarDominio: async (id: number, competencia: string, nome: string) => {
    const headers = new Headers();
    const t = token();
    if (t) headers.set("Authorization", `Bearer ${t}`);
    const res = await fetch(`/api/clientes/${id}/dominio/exportar${consulta({ competencia })}`, { headers });
    if (!res.ok) throw new ErroApi(await mensagemDeErro(res), res.status);
    const url = URL.createObjectURL(await res.blob());
    const a = document.createElement("a");
    a.href = url;
    a.download = nome;
    a.click();
    URL.revokeObjectURL(url);
  },
  /** Relatório do mês em Excel; o nome do arquivo vem do servidor. */
  exportarFechamento: async (id: number, competencia: string) => {
    const headers = new Headers();
    const t = token();
    if (t) headers.set("Authorization", `Bearer ${t}`);
    const res = await fetch(`/api/clientes/${id}/fechamentos/${competencia}/exportar`, { headers });
    if (!res.ok) throw new ErroApi(await mensagemDeErro(res), res.status);
    const url = URL.createObjectURL(await res.blob());
    const a = document.createElement("a");
    a.href = url;
    a.download = /filename="([^"]+)"/.exec(res.headers.get("content-disposition") ?? "")?.[1] ?? `fechamento-${competencia}.xlsx`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  },
  /** Pacote de revisão do contador: .zip com o Excel e o guia em PDF, ou um dos dois. */
  exportarPacote: async (id: number, competencia: string, formato: "zip" | "xlsx" | "pdf") => {
    const headers = new Headers();
    const t = token();
    if (t) headers.set("Authorization", `Bearer ${t}`);
    const res = await fetch(`/api/clientes/${id}/fechamentos/${competencia}/pacote/exportar?formato=${formato}`, { headers });
    if (!res.ok) throw new ErroApi(await mensagemDeErro(res), res.status);
    const url = URL.createObjectURL(await res.blob());
    const a = document.createElement("a");
    a.href = url;
    a.download = /filename="([^"]+)"/.exec(res.headers.get("content-disposition") ?? "")?.[1] ?? `pacote-de-revisao-${competencia}.${formato}`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  },
  exportarPiloto: async (de?: string, ate?: string) => {
    const headers = new Headers();
    const t = token();
    if (t) headers.set("Authorization", `Bearer ${t}`);
    const res = await fetch(`/api/piloto/exportar${consulta({ de, ate })}`, { headers });
    if (!res.ok) throw new ErroApi(await mensagemDeErro(res), res.status);
    const url = URL.createObjectURL(await res.blob());
    const a = document.createElement("a");
    a.href = url;
    a.download = `piloto-${de ?? "inicio"}-a-${ate ?? "hoje"}.csv`;
    a.click();
    URL.revokeObjectURL(url);
  },
  acoes: (estado?: EstadoProposta) => req<Proposta[]>(`/api/acoes${estado ? `?estado=${estado}` : ""}`),
  aprovarAcao: (id: number) => req<Proposta>(`/api/acoes/${id}/aprovar`, { method: "POST" }),
  recusarAcao: (id: number) => req<Proposta>(`/api/acoes/${id}/recusar`, { method: "POST" }),
  registroIa: (origem?: string) => req<RegistroIa>(`/api/ia/registro${origem ? `?origem=${encodeURIComponent(origem)}` : ""}`),
  planoContas: (id: number) => req<PlanoContas>(`/api/clientes/${id}/plano-contas`),
  papeis: (id: number, competencia?: string) => req<PapeisMes>(`/api/clientes/${id}/papeis${consulta({ competencia })}`),
  papel: (id: number, conta: string, competencia: string) => req<DetalhePapel>(`/api/clientes/${id}/papeis/${conta}${consulta({ competencia })}`),
  editarPapel: (id: number, conta: string, competencia: string, mudanca: { suporte_centavos?: number | null; fonte_suporte?: string; nota?: string }) =>
    req<DetalhePapel>(`/api/clientes/${id}/papeis/${conta}`, json("PUT", { competencia, ...mudanca })),
  itemPapel: (id: number, conta: string, competencia: string, descricao: string, centavos: number) =>
    req<DetalhePapel>(`/api/clientes/${id}/papeis/${conta}/itens`, json("POST", { competencia, descricao, centavos })),
  removerItemPapel: (id: number, conta: string, competencia: string, item: number) =>
    req<DetalhePapel>(`/api/clientes/${id}/papeis/${conta}/itens/${item}${consulta({ competencia })}`, { method: "DELETE" }),
  assinarPapel: (id: number, conta: string, competencia: string, acao: "preparar" | "revisar" | "reabrir") =>
    req<DetalhePapel>(`/api/clientes/${id}/papeis/${conta}/assinar`, json("POST", { competencia, acao })),
  ajustes: (id: number, competencia?: string) => req<PainelAjustes>(`/api/clientes/${id}/ajustes${consulta({ competencia })}`),
  rodarAgenteAjustes: (id: number, competencia: string) =>
    req<{ propostas_novas: number; nao_propostos: string[]; painel: PainelAjustes }>(`/api/clientes/${id}/ajustes/agente`, json("POST", { competencia })),
  proporAjuste: (id: number, ajuste: Ajuste) => req<Proposta>(`/api/clientes/${id}/ajustes/propor`, json("POST", { ajuste })),
  categoriaAjuste: (id: number, proposta: number, categoria_id: number | null) =>
    req<Proposta>(`/api/clientes/${id}/ajustes/propostas/${proposta}`, json("PUT", { categoria_id })),
  desfazerAjuste: (id: number, ajuste: number) => req<void>(`/api/clientes/${id}/ajustes/${ajuste}/desfazer`, { method: "POST" }),
  checklist: (id: number, competencia?: string) => req<Checklist>(`/api/clientes/${id}/checklist${consulta({ competencia })}`),
  alterarChecklist: (id: number, item: number, mudanca: { status?: string; responsavel_id?: number | null; nota?: string }) =>
    req<Checklist>(`/api/clientes/${id}/checklist/${item}`, json("PATCH", mudanca)),
  itemAvulso: (id: number, competencia: string, titulo: string) =>
    req<Checklist>(`/api/clientes/${id}/checklist`, json("POST", { competencia, titulo })),
  removerItemChecklist: (id: number, item: number) => req<void>(`/api/clientes/${id}/checklist/${item}`, { method: "DELETE" }),
  checklistCarteira: (competencia?: string) => req<ChecklistCarteira>(`/api/checklist${consulta({ competencia })}`),
  modeloChecklist: () => req<ModeloChecklist>("/api/checklist/modelo"),
  salvarModeloChecklist: (itens: ItemModeloChecklist[]) => req<ModeloChecklist>("/api/checklist/modelo", json("PUT", { itens })),
  balancete: (id: number, de?: string, ate?: string) => req<Balancete>(`/api/clientes/${id}/contabil/balancete${consulta({ de, ate })}`),
  razao: (id: number, conta: string, de?: string, ate?: string) =>
    req<Razao>(`/api/clientes/${id}/contabil/razao${consulta({ conta, de, ate })}`),
  diario: (id: number, de?: string, ate?: string, inicio = 0) =>
    req<DiarioPagina>(`/api/clientes/${id}/contabil/diario${consulta({ de, ate, inicio: inicio ? String(inicio) : undefined })}`),
  reclassificar: (id: number, categoria: number, grupo: string | null) =>
    req<ContaGerencial>(`/api/clientes/${id}/plano-contas/${categoria}`, json("PUT", { grupo })),
  importarOrcamento: (id: number, arquivo: File) => {
    const fd = new FormData();
    fd.append("arquivo", arquivo);
    return req<{ meses: string[]; linhas: number }>(`/api/clientes/${id}/orcamento/importar`, { method: "POST", body: fd });
  },
};

export function textoErro(e: unknown): string {
  if (e instanceof ErroApi) return e.message;
  if (e instanceof Error) return e.message;
  return "Erro inesperado.";
}

/** Um problema que a conferência de qualidade achou, com o valor e a conta. */
export type AchadoConferencia = {
  regra: "extrato_nao_fecha" | "datas_absurdas" | "valor_fora_do_padrao" | "mes_incompleto" | "totais_divergentes" | string;
  gravidade: "alta" | "media" | "info";
  titulo: string;
  mensagem: string;
  centavos: number;
  conta: string[];
  acao: { tipo: "saldo_inicial"; conta_bancaria_id: number; valor: number } | null;
  /** meses de que o achado fala (AAAA-MM); ausente = vale para qualquer mês (extrato, datas impossíveis) */
  meses?: string[];
};

export type Conferencia = { calculado_em: string | null; achados: AchadoConferencia[] };

/** Lançamento que sumiu da fonte (excluído no ERP). */
export type AntesDeExcluir = { arquivos_com_outras_empresas: { id: number; nome: string; outras: string[] }[] };

export type ExclusaoOrigem = {
  id: number;
  fonte_id: number;
  fonte: string;
  ingestao_id: number | null;
  lancamento_id: number;
  descricao: string | null;
  tipo: "receita" | "despesa";
  data_vencimento: string | null;
  valor: number;
  status_anterior: string;
  situacao: "cancelada" | "suspensa" | "voltou" | "desfeita";
  criado_em: string;
};

export type ExclusoesOrigem = { itens: ExclusaoOrigem[]; freio: { fracao: number; minimo: number } };

export type ProblemaDados = {
  origem: "fonte" | "conferencia" | "exclusoes";
  gravidade: "critico" | "atencao" | "info";
  titulo: string;
  detalhe: string;
  centavos: number | null;
};

export type SaudeDados = {
  clientes: {
    cliente_id: number;
    nome: string;
    estado: "ok" | "atencao" | "critico";
    conferido_em: string | null;
    problemas: ProblemaDados[];
  }[];
  resumo: { clientes: number; ok: number; atencao: number; critico: number };
  backup: Backup;
  /** Há clientes sendo conferidos em segundo plano (base anterior à conferência). */
  conferindo: boolean;
};

/** Backup: réplica do banco fora do servidor e onde ficam os arquivos originais. */
export interface Backup {
  replica_externa: boolean;
  destino: string | null;
  arquivos?: { destino: string; fora_do_servidor: boolean };
}

/** A consulta leve dos pedidos é do escritório: para o cliente, nenhuma (ele não tem acesso a /pedidos/versao). */
export function consultaVersaoPedidos(id: number, ehCliente: boolean): (() => Promise<string>) | null {
  return ehCliente ? null : () => api.versaoPedidos(id);
}

// ---------- obrigações e guias (L2) ----------

export type SituacaoGuia = "a_gerar" | "enviada" | "aberta" | "paga";

export interface LinhaObrigacao {
  cliente_id: number;
  cliente: string;
  chave: string;
  nome: string;
  competencia: string;
  vencimento: string;
  data_legal: string;
  regra: string;
  situacao: SituacaoGuia;
  atrasada: boolean;
  guia_id: number | null;
  responsavel_id: number | null;
  responsavel: string | null;
  valor: number | null;
  arquivo_nome: string | null;
  enviada_em: string | null;
  enviada_por: string | null;
  aberta_em: string | null;
  aberturas: number;
  paga_em: string | null;
  whatsapp_url: string | null;
}

export interface PerfilObrigacoes {
  cliente_id: number;
  nome: string;
  regime: string | null;
  tem_folha: boolean;
  tem_parcelamento: boolean;
}

export interface PainelObrigacoes {
  mes: string;
  hoje: string;
  linhas: LinhaObrigacao[];
  contagem: { total: number; a_gerar: number; enviadas: number; abertas: number; pagas: number; atrasadas: number };
  fora: [string, string][];
  perfis: PerfilObrigacoes[];
  equipe: { id: number; nome: string }[];
}

export interface GuiaPortal {
  id: number;
  nome: string;
  competencia: string;
  vencimento: string;
  valor: number | null;
  arquivo_nome: string | null;
  enviada_em: string | null;
  aberta_em: string | null;
  paga_em: string | null;
}

/** Memória do PGDAS-D (L6): os campos como se preenchem, todos calculados pelo motor (`motor::pgdas`). */
export interface CampoPgdas {
  grupo: string;
  campo: string;
  centavos: number | null;
  texto: string | null;
  conta: string;
  origem: string;
}

export interface TributoPgdas {
  tributo: string;
  centavos: number;
  /** Já recolhido antes (ST, monofásico, ISS retido...): não entra no DAS. */
  fora: boolean;
}

export interface AtividadePgdas {
  descricao: string;
  marcacoes: string[];
  anexo: string;
  separacao: string;
  receita_centavos: number;
  externo: boolean;
  faixa: number;
  aliquota_efetiva: number;
  tributos: TributoPgdas[];
  das_centavos: number;
  conta: string;
}

export interface MesPgdas {
  mes: string;
  vendas_centavos: number;
  devolucoes_centavos: number;
  receita_centavos: number;
  folha_centavos: number | null;
}

interface CabecalhoDocumento {
  cliente: string;
  cnpj: string | null;
  escritorio: string;
  /** [quem, quando]; null = prévia. */
  aprovado: [string, string] | null;
  previa: boolean;
}

export interface MemoriaPgdas extends CabecalhoDocumento {
  competencia: string;
  anexo: string;
  separada: boolean;
  receita_interna_centavos: number;
  receita_externa_centavos: number;
  rbt12_centavos: number;
  meses_base: number;
  rba_centavos: number | null;
  meses: MesPgdas[];
  folha_12m_centavos: number | null;
  atividades: AtividadePgdas[];
  por_tributo: TributoPgdas[];
  das_centavos: number;
  das_estimado_centavos: number;
  das_separado_centavos: number | null;
  arredondamento_centavos: number;
  campos: CampoPgdas[];
  a_conferir: string[];
  nao_separa: string[];
  avisos: string[];
}

export interface LinhaDefis {
  campo: string;
  centavos: number | null;
  texto: string | null;
  quem: "ledvia" | "escritorio";
  conta: string;
}

export interface MesDefis {
  mes: string;
  receita_centavos: number;
  devolucoes_centavos: number;
  folha_centavos: number;
  das_centavos: number | null;
  irpj_centavos: number;
  presumido_centavos: number;
  exportacao_centavos: number;
  aprovado: boolean;
}

export interface RascunhoDefis extends CabecalhoDocumento {
  ano: number;
  prazo: string;
  prazo_regra: string;
  meses_aprovados: number;
  meses: MesDefis[];
  quadros: { titulo: string; linhas: LinhaDefis[] }[];
  avisos: string[];
}

/** Honorários do escritório (L8). Valores em centavos; a conta sai de `dados::honorarios`. */
export interface PixEscritorio {
  chave: string;
  recebedor: string;
  cidade: string;
}

export interface CadastroHonorario {
  valor_centavos: number;
  dia_vencimento: number;
  inicio: string;
  reajuste: "nenhum" | "indice" | "fixo";
  indice: string | null;
  /** Centésimos de ponto: 450 = 4,50%. */
  reajuste_pontos: number | null;
  mes_reajuste: number | null;
  ultimo_reajuste: string | null;
  ativo: boolean;
}

export interface NovoHonorario {
  valor: string;
  dia_vencimento: number;
  inicio: string;
  reajuste: "nenhum" | "indice" | "fixo";
  indice?: string | null;
  percentual?: string | null;
  mes_reajuste?: number | null;
  ativo?: boolean;
}

export interface ExtraHonorario {
  id: number;
  cliente_id: number;
  competencia: string;
  descricao: string;
  valor_centavos: number;
  criado_por: string | null;
}

export type SituacaoCobranca = "a_receber" | "enviado" | "pago" | "atrasado";

export interface Cobranca {
  id: number;
  cliente_id: number;
  cliente: string;
  competencia: string;
  vencimento: string;
  mensal_centavos: number;
  extras_centavos: number;
  valor_centavos: number;
  conta: string;
  txid: string;
  enviada_em: string | null;
  enviada_por: string | null;
  paga_em: string | null;
  paga_por: string | null;
  situacao: SituacaoCobranca;
  /** Pix copia e cola (BR Code). null = o escritório ainda não cadastrou a chave, ou já pago. */
  pix: string | null;
  whatsapp_url: string | null;
  qr_svg: string | null;
  extras: ExtraHonorario[];
}

export interface HonorarioDoCliente {
  cliente_id: number;
  cliente: string;
  whatsapp: string | null;
  cadastro: CadastroHonorario | null;
  reajuste_pendente: boolean;
  aberto_centavos: number;
  atrasado_centavos: number;
  atrasadas: number;
  vencido_centavos: number;
  inadimplencia_pontos: number | null;
}

export interface CarteiraHonorarios {
  mes: string;
  hoje: string;
  pix: PixEscritorio | null;
  cobrancas: Cobranca[];
  extras_futuros: ExtraHonorario[];
  clientes: HonorarioDoCliente[];
  a_receber_mes_centavos: number;
  recebido_mes_centavos: number;
  em_aberto_mes_centavos: number;
  atrasado_centavos: number;
  vencido_centavos: number;
  inadimplencia_pontos: number | null;
  sem_cadastro: number;
}
