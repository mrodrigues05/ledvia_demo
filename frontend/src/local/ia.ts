// A IA da versão no navegador: o Claude da conta de quem abre a página
// (capacidade "sample" do artefato). Ela LÊ e ESCREVE; não calcula:
//  - entende a estrutura da planilha (onde estão data, valor, categoria…)
//    e devolve um mapeamento, que o motor aplica a TODAS as linhas;
//  - classifica as contas na DRE;
//  - escreve a explicação do fechamento a partir das métricas do motor;
//  - responde perguntas chamando ferramentas do motor.
// Todo número que ela escreve é conferido pelo motor contra os resultados.

import { chamar } from "./motor";

interface OpcoesSample {
  onText?: (p: { text: string; delta: string }) => void;
  signal?: AbortSignal;
  tools?: { name: string; description: string; inputSchema?: unknown; execute: (input: never) => unknown }[];
  modelTier?: "quick" | "default" | "complex";
  cache?: boolean;
}
type Entrada = string | { role: "user" | "assistant"; content: string }[];
export interface Sample {
  (input: Entrada, opts?: OpcoesSample): Promise<{ text: string; truncated?: boolean }>;
  json<T = unknown>(input: Entrada, opts?: OpcoesSample): Promise<T>;
}

declare global {
  interface Window {
    claude?: { use(nome: string): Promise<unknown> };
  }
}

let promessa: Promise<Sample | null> | null = null;
let estado: "carregando" | "pronta" | "indisponivel" | "recusada" = "carregando";

export function obterIa(): Promise<Sample | null> {
  if (!promessa) {
    const c = typeof window !== "undefined" ? window.claude : undefined;
    promessa = c
      ? c.use("sample").then(
          (s) => (s ? (s as Sample) : null),
          () => null,
        )
      : Promise.resolve(null);
    promessa.then((s) => (estado = s ? "pronta" : "indisponivel"));
  }
  return promessa;
}

export function estadoIa() {
  return estado;
}

export class ErroIa extends Error {
  constructor(
    message: string,
    public codigo: string,
  ) {
    super(message);
  }
}

/** Erros da IA em português; "not_granted" marca a IA como recusada nesta visita. */
export function traduzirErro(e: unknown): ErroIa {
  const codigo = (e as { code?: string })?.code ?? "erro";
  if (codigo === "not_granted") estado = "recusada";
  const msg: Record<string, string> = {
    not_granted: "Você não autorizou o uso do Claude nesta página.",
    rate_limited: "O limite de uso do Claude foi atingido por agora. Tente de novo em alguns minutos.",
    invalid_json: "A IA respondeu num formato inesperado.",
  };
  return new ErroIa(msg[codigo] ?? `A IA não respondeu (${(e as Error)?.message ?? codigo}).`, codigo);
}

export const GRUPOS = [
  ["receita_bruta", "Receita bruta (vendas, serviços)"],
  ["deducoes", "Deduções da receita (impostos sobre venda: DAS/Simples, ICMS, ISS, PIS, COFINS; devoluções)"],
  ["custos", "Custos (CMV/CSP: mercadoria, insumos, matéria-prima, subcontratação ligada à venda)"],
  ["despesas_operacionais", "Despesas operacionais (aluguel, salários, pró-labore, energia, marketing, software, contador…)"],
  ["receitas_financeiras", "Receitas financeiras (rendimentos, juros recebidos)"],
  ["despesas_financeiras", "Despesas financeiras (tarifas, juros pagos, IOF, taxas de cartão)"],
  ["impostos_sobre_lucro", "IRPJ e CSLL"],
  ["outras_receitas", "Outras receitas"],
  ["outras_despesas", "Outras despesas"],
  ["nao_operacional", "Não operacional (transferências entre contas, aportes, empréstimos, distribuição de lucros)"],
] as const;
const IDS_GRUPOS = new Set<string>(GRUPOS.map((g) => g[0]));
export const TIPO_DO_GRUPO: Record<string, "receita" | "despesa"> = {
  receita_bruta: "receita",
  receitas_financeiras: "receita",
  outras_receitas: "receita",
  deducoes: "despesa",
  custos: "despesa",
  despesas_operacionais: "despesa",
  despesas_financeiras: "despesa",
  impostos_sobre_lucro: "despesa",
  outras_despesas: "despesa",
};

const FORMATO_MAPEAMENTO = `Formato do mapeamento (JSON):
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
Colunas por LETRA (A, B, C…), linhas pelo número que aparece em "L12:" na amostra.`;

export interface PropostaIa {
  mapeamento: unknown;
  empresas: { nome: string; atividade?: string; anexo_simples?: string | null; regime?: string | null }[];
  observacoes: string[];
}

/** A IA olha a amostra da planilha (e a proposta das regras) e devolve o mapeamento. */
export async function mapearPlanilha(
  ia: Sample,
  nomeArquivo: string,
  amostra: string,
  propostaRegras: unknown,
  signal?: AbortSignal,
): Promise<PropostaIa> {
  const pedido = `Você é um analista contábil que recebe planilhas financeiras de pequenas empresas brasileiras, cada uma de um jeito (livro caixa, extrato, contas a pagar e receber, DRE mensal…). Sua tarefa é só ENTENDER A ESTRUTURA: dizer onde está cada informação. Você não soma nem calcula nada; um programa vai aplicar o seu mapeamento a todas as linhas e fazer as contas.

Arquivo: ${nomeArquivo}

Amostra (cada linha começa com o número da linha; células como COLUNA=valor):
${amostra}

Proposta automática por palavras-chave (pode estar errada; corrija):
${JSON.stringify(propostaRegras)}

${FORMATO_MAPEAMENTO}

Regras:
- Uma tabela por bloco de dados. Abas de resumo/gráfico que só repetem números de outra aba devem ficar de fora (diga isso em observacoes).
- Linhas de total, subtotal, saldo anterior/final e resultado NÃO são lançamentos: liste as palavras em ignorar_linhas.
- Se cada aba for uma empresa diferente, preencha "empresa" em cada tabela.
- Para cada empresa encontrada, sugira a atividade e o anexo do Simples Nacional mais provável (I comércio, II indústria, III serviços em geral, V serviços intelectuais com fator R) se parecer empresa do Simples; senão null.

Responda SOMENTE com JSON:
{"mapeamento": {...}, "empresas": [{"nome": "...", "atividade": "...", "anexo_simples": "I"|"II"|"III"|"IV"|"V"|null, "regime": "simples_nacional"|"lucro_presumido"|"lucro_real"|null}], "observacoes": ["frases curtas sobre o que você percebeu na planilha"]}`;
  try {
    const r = await ia.json<PropostaIa>(pedido, { modelTier: "default", signal });
    if (!r || typeof r !== "object" || !r.mapeamento) throw new ErroIa("A IA não devolveu um mapeamento.", "formato");
    return { mapeamento: r.mapeamento, empresas: Array.isArray(r.empresas) ? r.empresas : [], observacoes: Array.isArray(r.observacoes) ? r.observacoes.map(String) : [] };
  } catch (e) {
    throw e instanceof ErroIa ? e : traduzirErro(e);
  }
}

export interface ChaveLida {
  chave: string;
  rotulo: string;
  tipo: string | null;
  exemplos: string[];
  qtd: number;
  total: number;
  sugestao_regra: string;
}
export interface ClasseIa {
  categoria: string;
  grupo: string;
  tipo: "receita" | "despesa";
}

/** A IA classifica cada conta/descrição num grupo da DRE (em lotes). */
export async function classificarContas(
  ia: Sample,
  atividade: string,
  chaves: ChaveLida[],
  signal?: AbortSignal,
): Promise<Record<string, ClasseIa>> {
  const saida: Record<string, ClasseIa> = {};
  const lotes: ChaveLida[][] = [];
  for (let i = 0; i < chaves.length; i += 80) lotes.push(chaves.slice(i, i + 80));
  const grupos = GRUPOS.map(([g, r]) => `- ${g}: ${r}`).join("\n");
  await Promise.all(
    lotes.map(async (lote) => {
      const itens = lote.map((c, i) => ({
        n: i,
        conta: c.rotulo,
        tipo_na_planilha: c.tipo,
        exemplos: c.exemplos.slice(0, 3),
        lancamentos: c.qtd,
        regra_sugere: c.sugestao_regra,
      }));
      const pedido = `Você classifica contas de uma empresa brasileira (${atividade || "atividade não informada"}) na DRE gerencial. Não calcule nada.

Grupos possíveis:
${grupos}

Para cada item, devolva:
- "categoria": nome curto e limpo da conta (ex.: "Aluguel", "Venda de pães", "Energia elétrica"). Agrupe descrições parecidas sob o mesmo nome.
- "grupo": um dos ids acima.
- "tipo": "receita" ou "despesa" (se tipo_na_planilha vier preenchido com receita/despesa, respeite; "misto" ou null você decide).

Itens:
${JSON.stringify(itens)}

Responda SOMENTE com JSON: {"itens": [{"n": 0, "categoria": "...", "grupo": "...", "tipo": "..."}]}`;
      try {
        const r = await ia.json<{ itens: { n: number; categoria: string; grupo: string; tipo: string }[] }>(pedido, { modelTier: "default", signal });
        for (const it of r?.itens ?? []) {
          const c = lote[it.n];
          if (!c || !IDS_GRUPOS.has(it.grupo)) continue;
          // o grupo manda no tipo (receita bruta é receita; custo é despesa); só os neutros seguem a IA
          const tipo = TIPO_DO_GRUPO[it.grupo] ?? (it.tipo === "receita" || it.tipo === "despesa" ? it.tipo : c.tipo === "receita" ? "receita" : "despesa");
          saida[c.chave] = { categoria: String(it.categoria || c.rotulo).slice(0, 80), grupo: it.grupo, tipo };
        }
      } catch (e) {
        throw e instanceof ErroIa ? e : traduzirErro(e);
      }
    }),
  );
  return saida;
}

export interface Explicacao {
  resumo_executivo: string;
  destaques: { titulo: string; explicacao: string }[];
  alertas: { severidade: "alta" | "media" | "baixa"; titulo: string; detalhe: string; acao_sugerida: string }[];
  perguntas_para_o_cliente: string[];
  pendencias: string[];
}

const INSTRUCAO_FECHAMENTO = `Você é um analista contábil sênior. Escreva a explicação do fechamento mensal de uma empresa para o CONTADOR, em português do Brasil. Use SOMENTE os números do JSON de métricas fornecido; não invente nem recalcule valores que não estejam lá. Você não faz contas: se uma diferença ou variação não estiver no JSON, descreva-a em palavras sem citar o número. Percentuais no JSON são frações (0.12 = 12%); escreva-os como 12,0%. Dinheiro como R$ 1.234,56. Seja acionável: destaque o que mudou e por que importa, gere alertas com severidade (alta | media | baixa) e ação sugerida, perguntas objetivas para enviar ao cliente e pendências de dados a resolver.`;

/** A IA escreve a explicação a partir das métricas do motor (uma tentativa). */
export async function explicarFechamento(
  ia: Sample,
  nome: string,
  regime: string,
  metricas: unknown,
  memoria: { competencia: string; alertas: string[]; perguntas: string[] } | null,
  correcao: string | null,
): Promise<Explicacao> {
  const { fechamento: regras } = await chamar<{ fechamento: string }>("regras_ia");
  let pedido = `${INSTRUCAO_FECHAMENTO}\n\nRegras conferidas em código antes de o texto aparecer:\n${regras}\n\nEmpresa: ${nome} (regime: ${regime}).\n\nMétricas (JSON):\n${JSON.stringify(metricas, null, 1)}`;
  if (memoria && (memoria.alertas.length || memoria.perguntas.length)) {
    pedido += `\n\nMemória do mês anterior (${memoria.competencia}): o cliente já recebeu estes pontos. Não repita o mesmo texto; se um alerta continua valendo, diga que é recorrente. Alertas: ${memoria.alertas.join("; ") || "nenhum"}. Perguntas: ${memoria.perguntas.join("; ") || "nenhuma"}.`;
  }
  if (correcao) {
    pedido += `\n\n${correcao}\nAqui não há ferramentas nem calculadora: use só os números do JSON ou descreva sem o número.`;
  }
  pedido += `\n\nResponda SOMENTE com JSON: {"resumo_executivo": "2 a 4 parágrafos curtos", "destaques": [{"titulo": "", "explicacao": ""}], "alertas": [{"severidade": "alta|media|baixa", "titulo": "", "detalhe": "", "acao_sugerida": ""}], "perguntas_para_o_cliente": [""], "pendencias": [""]}`;
  try {
    const e = await ia.json<Explicacao>(pedido, { modelTier: "default" });
    if (!e || typeof e.resumo_executivo !== "string") throw new ErroIa("A IA devolveu a explicação num formato inesperado.", "formato");
    return {
      resumo_executivo: e.resumo_executivo,
      destaques: Array.isArray(e.destaques) ? e.destaques : [],
      alertas: (Array.isArray(e.alertas) ? e.alertas : []).map((a) => ({
        ...a,
        severidade: a.severidade === "alta" || a.severidade === "baixa" ? a.severidade : "media",
      })),
      perguntas_para_o_cliente: Array.isArray(e.perguntas_para_o_cliente) ? e.perguntas_para_o_cliente.map(String) : [],
      pendencias: Array.isArray(e.pendencias) ? e.pendencias.map(String) : [],
    };
  } catch (e) {
    throw e instanceof ErroIa ? e : traduzirErro(e);
  }
}
