// Validade das regras ao lado dos valores. O cadastro (docs/regras/regras.json) chega do
// servidor (GET /api/regras) ou do motor no navegador, com o "hoje" do sistema. Aqui só se
// compara a data: nenhuma conta de imposto muda.
import { useEffect, useSyncExternalStore } from "react";
import { api, type FonteRegra, type PacoteRegras, type RegraVigente } from "./api";

/** Um aviso curto: "Regra 19 a confirmar no texto oficial · vale até 31/12/2026".
 * `vencida` = o valor ganha o selo; `fora` = ganhou o selo sem a regra ter vencido hoje, porque a
 * competência do valor começa depois do `vale_ate`. */
export type AvisoRegra = { numero: number; texto: string; vencida: boolean; fora: boolean; fonte: FonteRegra | null };

/** A competência do valor: um mês (AAAA-MM) ou um período (trimestre, janela de 12 meses). */
export type Periodo = string | { de: string; ate: string };

/** O caso do valor mostrado. Sem competência, vale o mês de hoje (a regra antiga: só a data de hoje).
 * `afetadas` = `regras_afetadas` do resultado; sem ela, as regras por resultado valem para todos. */
export type Caso = { competencia?: Periodo; afetadas?: number[] };

/** Quantos dias antes do fim da validade o aviso aparece. */
export const DIAS_DE_AVISO = 30;

const dias = (de: string, ate: string) => Math.round((Date.parse(ate) - Date.parse(de)) / 86_400_000);
const br = (d: string) => d.split("-").reverse().join("/");
const mesBr = (c: string) => c.split("-").reverse().join("/");
const ultimoDia = (c: string) => {
  const [a, m] = c.split("-").map(Number);
  return new Date(Date.UTC(a, m, 0)).toISOString().slice(0, 10);
};
const PESO = { oficial: 0, secundaria: 1, resumo_de_busca: 2 } as Record<string, number>;

/** O aviso da regra para um valor, ou nada quando não há o que dizer. Regra do selo em docs/regras/README.md:
 * - coberta: o período do valor termina antes do `vale_ate` → nunca tem selo;
 * - senão, selo se hoje passou do `vale_ate` ou se o período começa depois dele;
 * - regra por resultado (`porResultado`) fora do caso do valor (`afetada === false`) → sem selo.
 * Também avisa a que vence em até 30 dias (se o valor não está coberto) e a lei a confirmar. */
export function avisoDaRegra(r: RegraVigente, hoje: string, comp?: Periodo, afetada?: boolean, porResultado?: string): AvisoRegra | null {
  const falta = r.vale_ate ? dias(hoje, r.vale_ate) : null;
  const passou = falta !== null && falta < 0;
  const de = comp === undefined ? null : typeof comp === "string" ? comp : comp.de;
  const ate = comp === undefined ? null : typeof comp === "string" ? comp : comp.ate;
  const rotulo = de && ate ? (de === ate ? mesBr(de) : `${mesBr(de)} a ${mesBr(ate)}`) : "";
  const coberta = !!(r.vale_ate && ate && ultimoDia(ate) < r.vale_ate);
  const alem = !!(r.vale_ate && de && `${de}-01` > r.vale_ate);
  const foraDoCaso = !!porResultado && afetada === false;
  const seria = !coberta && (passou || alem);
  const vencida = seria && !foraDoCaso;
  const logo = !coberta && !foraDoCaso && falta !== null && falta <= DIAS_DE_AVISO;
  const aConfirmar = r.situacao === "a_confirmar" && r.tipo === "lei";
  if (!vencida && !logo && !aConfirmar) return null;
  const oficial = r.fontes.some((f) => f.tipo === "oficial");
  const como =
    r.situacao === "a_confirmar" ? (oficial ? "a confirmar" : "a confirmar no texto oficial") : r.situacao === "conferida" ? "conferida" : "escolha nossa";
  let quando: string | null = null;
  if (r.vale_ate) {
    const v = br(r.vale_ate);
    if (seria && foraDoCaso) quando = `${passou ? `venceu em ${v}` : `vale até ${v}`}, mas só muda para ${porResultado}: não é este caso`;
    else if (vencida) quando = passou ? `venceu em ${v}` : `vale até ${v}, não cobre ${rotulo}`;
    else if (coberta && passou) quando = `venceu em ${v}, mas cobre ${rotulo}`;
    else quando = `vale até ${v}`;
  }
  const fonte = [...r.fontes].sort((a, b) => (PESO[a.tipo] ?? 3) - (PESO[b.tipo] ?? 3))[0] ?? null;
  return { numero: r.numero, texto: [`Regra ${r.numero} ${como}`, quando].filter(Boolean).join(" · "), vencida, fora: vencida && !passou, fonte };
}

/** Os avisos das regras que as fórmulas usam no caso do valor, sem repetir, vencidas primeiro. */
export function avisosDasFormulas(p: PacoteRegras | null, formulas: string[], caso: Caso = {}): AvisoRegra[] {
  if (!p) return [];
  const numeros = [...new Set(formulas.flatMap((f) => p.formulas[f] ?? []))];
  return numeros
    .map((n) => p.regras.find((r) => r.numero === n))
    .flatMap((r) => (r ? [avisoDaRegra(r, p.hoje, caso.competencia, caso.afetadas ? caso.afetadas.includes(r.numero) : undefined, p.por_resultado?.[r.numero])] : []))
    .filter((a): a is AvisoRegra => a !== null)
    .sort((a, b) => Number(b.vencida) - Number(a.vencida) || a.numero - b.numero);
}

// ---------- o cadastro, pedido uma vez por visita ----------

let atual: PacoteRegras | null = null;
let pedido = false;
const ouvintes = new Set<() => void>();

/** Guarda o cadastro (a tela e os testes usam). */
export function definirRegras(p: PacoteRegras | null) {
  atual = p;
  ouvintes.forEach((f) => f());
}

const assinar = (f: () => void) => {
  ouvintes.add(f);
  return () => void ouvintes.delete(f);
};
const ler = () => atual;

/** O cadastro com o dia de hoje; `null` enquanto não chega ou se o servidor não o tem (aí não há aviso). */
export function usePacoteRegras(): PacoteRegras | null {
  const p = useSyncExternalStore(assinar, ler, ler);
  useEffect(() => {
    if (atual || pedido) return;
    pedido = true;
    api.regras().then(definirRegras, () => undefined);
  }, []);
  return p;
}
