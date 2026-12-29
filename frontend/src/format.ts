// Formatadores pt-BR.

const MESES = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
const MESES_LONGOS = [
  "janeiro", "fevereiro", "março", "abril", "maio", "junho",
  "julho", "agosto", "setembro", "outubro", "novembro", "dezembro",
];

const fmtMoeda = new Intl.NumberFormat("pt-BR", { style: "currency", currency: "BRL" });
const fmtPct = new Intl.NumberFormat("pt-BR", { style: "percent", minimumFractionDigits: 1, maximumFractionDigits: 1 });
const fmtNum = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 2 });
const fmtInt = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 0 });

/** Remove espaços não separáveis do Intl para facilitar copiar/testar. */
function limpa(s: string): string {
  return s.replace(/[\u00a0\u202f]/g, " ");
}

export function moeda(v: number | null | undefined): string {
  if (v === null || v === undefined || Number.isNaN(v)) return "—";
  return limpa(fmtMoeda.format(v === 0 ? 0 : v)); // evita "-R$ 0,00"
}

/** Fração (0.123) → "12,3%". */
export function pct(v: number | null | undefined): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return "—";
  return limpa(fmtPct.format(v));
}

/**
 * Variação percentual com sinal: "+12,3%", "−4,0%", "0,0%".
 * O contrato não fixa a escala de `variacao_pct`; tratamos como fração (0.12 = 12%),
 * igual a `margem` e `participacao`. Ver `normalizaPct`.
 */
export function variacao(v: number | null | undefined): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return "—";
  const base = pct(Math.abs(v));
  if (Math.abs(v) < 0.0005) return pct(0);
  return (v > 0 ? "+" : "−") + base;
}

export function numero(v: number | null | undefined): string {
  if (v === null || v === undefined || Number.isNaN(v)) return "—";
  return limpa(fmtNum.format(v));
}

export function inteiro(v: number | null | undefined): string {
  if (v === null || v === undefined || Number.isNaN(v)) return "—";
  return limpa(fmtInt.format(v));
}

/** "2026-11" → "nov/2026". */
export function competencia(c: string | null | undefined): string {
  if (!c) return "—";
  const m = /^(\d{4})-(\d{2})/.exec(c);
  if (!m) return c;
  const mes = Number(m[2]);
  if (mes < 1 || mes > 12) return c;
  return `${MESES[mes - 1]}/${m[1]}`;
}

/** "2026-11" → "novembro de 2026". */
export function competenciaLonga(c: string | null | undefined): string {
  if (!c) return "—";
  const m = /^(\d{4})-(\d{2})/.exec(c);
  if (!m) return c;
  const mes = Number(m[2]);
  if (mes < 1 || mes > 12) return c;
  return `${MESES_LONGOS[mes - 1]} de ${m[1]}`;
}

/** "2026-11-05" ou ISO com hora → "05/11/2026". */
export function data(d: string | null | undefined): string {
  if (!d) return "—";
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(d);
  if (!m) return d;
  return `${m[3]}/${m[2]}/${m[1]}`;
}

/** "2026-11-05" → "05/11". */
export function diaMes(d: string | null | undefined): string {
  return data(d).slice(0, 5);
}

/** "+R$ 10,00", "−R$ 10,00", "R$ 0,00". */
export function moedaComSinal(v: number): string {
  return `${v > 0 ? "+" : v < 0 ? "−" : ""}${moeda(Math.abs(v))}`;
}

/** Marcas redondas de um eixo que cobre todos os valores (de 3 a 7, em ordem crescente). */
export function marcasEixo(valores: number[]): number[] {
  const [min, max] = [Math.min(...valores), Math.max(...valores)];
  const bruto = (max - min || 1) / 4;
  const ordem = 10 ** Math.floor(Math.log10(bruto));
  const passo = ordem * ([1, 2, 5].find((k) => k * ordem >= bruto) ?? 10);
  const de = Math.floor(min / passo);
  const ate = Math.max(Math.ceil(max / passo), de + 1);
  return Array.from({ length: ate - de + 1 }, (_, i) => (de + i) * passo);
}

/** ISO com hora → "05/11/2026 14:32" (hora local). */
export function dataHora(d: string | null | undefined): string {
  if (!d) return "—";
  const dt = new Date(d);
  if (Number.isNaN(dt.getTime())) return data(d);
  if (!/[T ]\d{2}:\d{2}/.test(d)) return data(d);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(dt.getDate())}/${p(dt.getMonth() + 1)}/${dt.getFullYear()} ${p(dt.getHours())}:${p(dt.getMinutes())}`;
}

/** Data e hora que o servidor grava em UTC ("AAAA-MM-DD HH:MM:SS") → hora local, "05/11/2026 14:32". */
export function horaLocal(d: string | null | undefined): string {
  if (!d) return "—";
  return dataHora(/[zZ]$|[+-]\d{2}:?\d{2}$/.test(d) ? d : `${d.replace(" ", "T")}Z`);
}

/** Competência do mês anterior ao de `hoje` ("AAAA-MM"). */
export function competenciaAnterior(hoje = new Date()): string {
  // a demonstração publicada tem dados gravados até este mês
  if (import.meta.env.VITE_DEMO_COMPETENCIA) return import.meta.env.VITE_DEMO_COMPETENCIA as string;
  const d = new Date(hoje.getFullYear(), hoje.getMonth() - 1, 1);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
}

/** "consultar_sql" → "Consultou os dados" etc. */
export function nomeFerramenta(f: string): string {
  const mapa: Record<string, string> = {
    consultar_sql: "Consultou os dados",
    calcular_fechamento: "Calculou o fechamento",
    analisar_fpa: "Analisou o planejamento",
    verificar_qualidade: "Verificou a qualidade dos dados",
    listar_fontes: "Listou as fontes",
    calcular: "Calculou no motor",
    conferir_resposta: "Conferiu a resposta",
    resposta_direta: "Respondeu pelo motor",
    explicar_variacao: "Explicou a variação",
    comparar_notas: "Comparou notas e receita",
    prever_caixa: "Previu o caixa das 13 semanas",
    listar_empresas: "Consultou a carteira",
    resumo_do_mes: "Consultou o resumo do mês",
    metricas_do_fechamento: "Calculou o fechamento",
    agrupar_lancamentos: "Agrupou os lançamentos",
    listar_lancamentos: "Listou os lançamentos",
    estimar_simples: "Estimou o Simples",
    simular_cenario: "Simulou o cenário",
    propor_reclassificacao: "Propôs mover uma conta",
    propor_pedido_ao_cliente: "Propôs um pedido ao cliente",
    propor_ignorar_duplicidade: "Propôs tirar um duplicado",
    propor_gerar_fechamento: "Propôs gerar o fechamento",
  };
  if (mapa[f]) return mapa[f];
  const t = f.replace(/_/g, " ").trim();
  return t ? t.charAt(0).toUpperCase() + t.slice(1) : "Ferramenta";
}

/** Renderiza uma célula vinda de uma consulta SQL. */
export function celula(v: unknown): string {
  if (v === null || v === undefined) return "—";
  if (typeof v === "number") return numero(v);
  if (typeof v === "boolean") return v ? "sim" : "não";
  if (typeof v === "string") {
    if (/^\d{4}-\d{2}-\d{2}$/.test(v)) return data(v);
    return v;
  }
  return JSON.stringify(v);
}

export function rotuloModelo(geradoPor: string): "IA" | "Regras" {
  return geradoPor === "regras" ? "Regras" : "IA";
}

const ROTULOS_TABELA: Record<string, string> = {
  lancamentos: "lançamentos",
  movimentos_bancarios: "movimentos bancários",
  movimentos_erp: "lançamentos de conta do ERP",
  notas_fiscais: "notas fiscais",
  contas_bancarias: "contas bancárias",
  categorias: "categorias",
  contrapartes: "contrapartes",
  conciliacoes: "conciliações",
};

export function nomeTipoTabela(t: string): string {
  return ROTULOS_TABELA[t] ?? t.replace(/_/g, " ");
}

/** ["a", "b", "c"] → "a, b e c". */
export function enumerar(itens: string[]): string {
  return itens.length < 2 ? (itens[0] ?? "") : `${itens.slice(0, -1).join(", ")} e ${itens[itens.length - 1]}`;
}

/** "1 lançamento", "3 lançamentos" (número formatado e concordância). */
export function qtd(n: number, singular: string, plural: string): string {
  return `${inteiro(n)} ${n === 1 ? singular : plural}`;
}

/** Itens iguais (mesmo tipo, descrição e valor, como a tarifa de todo mês) viram um cartão só. */
export function agrupar<T extends { tipo: string; descricao: string | null; valor: number }>(itens: T[]): T[][] {
  const grupos = new Map<string, T[]>();
  for (const i of itens) {
    const k = `${i.tipo}|${i.descricao ?? ""}|${Math.round(i.valor * 100)}`;
    grupos.set(k, [...(grupos.get(k) ?? []), i]);
  }
  return [...grupos.values()];
}

/** "1.234,56", "-1234,56" ou "1234.56" em centavos; null se não for número. */
export function paraCentavos(t: string): number | null {
  const s = t.trim().replace(/\s|R\$/g, "");
  if (!s) return null;
  const normal = s.includes(",") ? s.replace(/\./g, "").replace(",", ".") : s;
  const n = Number(normal);
  return Number.isFinite(n) ? Math.round(n * 100) : null;
}

/** CPF ou CNPJ sem pontuação (mesma regra de `motor::util::doc_fiscal`): o CNPJ emitido desde
 *  jul/2026 tem letras nas 12 primeiras posições. */
export function documentoFiscal(d: string | null | undefined): string {
  const t = (d ?? "").replace(/[^0-9A-Za-z]/g, "").toUpperCase();
  if (/^\d*$/.test(t) || /^[0-9A-Z]{12}\d{2}$/.test(t)) return t;
  const n = t.replace(/\D/g, "");
  return [0, 11, 14].includes(n.length) ? n : t;
}

/** CNPJ com pontuação; o que não tem a forma de um CNPJ fica como está. */
export function cnpj(d: string): string {
  return documentoFiscal(d).replace(/^(\w{2})(\w{3})(\w{3})(\w{4})(\d{2})$/, "$1.$2.$3/$4-$5");
}

/** Como o resultado mudou, em palavras do dono: "a mais" num prejuízo que diminuiu diria o contrário. */
export function mudouDesde(atual: number, variacao: number, mesAnterior: string): string {
  const v = moeda(Math.abs(variacao));
  const antes = atual - variacao;
  if (atual >= 0 && antes >= 0) return `${v} a ${variacao < 0 ? "menos" : "mais"} que em ${mesAnterior}.`;
  if (atual < 0 && antes < 0) return `O prejuízo ${variacao < 0 ? "aumentou" : "diminuiu"} ${v} em relação a ${mesAnterior}.`;
  return `Em ${mesAnterior}, foi ${antes < 0 ? "prejuízo" : "lucro"} de ${moeda(Math.abs(antes))}: o resultado ${variacao < 0 ? "caiu" : "subiu"} ${v}.`;
}

/** O que há de errado com o CNPJ digitado (aviso, não impede salvar); vazio quando está certo. */
export function avisoCnpj(digitado: string): string {
  const d = documentoFiscal(digitado);
  if (!d) return "";
  if (!/^[0-9A-Z]{12}\d{2}$/.test(d)) return "O CNPJ tem 14 posições: 12 letras ou números e 2 dígitos.";
  const v = [...d].map((c) => c.charCodeAt(0) - 48);
  const dv = (n: number) => {
    const r = v.slice(0, n).reverse().reduce((s, x, i) => s + x * (2 + (i % 8)), 0) % 11;
    return r < 2 ? 0 : 11 - r;
  };
  return dv(12) === v[12] && dv(13) === v[13] ? "" : "O dígito verificador não bate: confira o CNPJ.";
}
