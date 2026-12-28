// Validade das regras ao lado dos valores. O cadastro (docs/regras/regras.json) chega do
// servidor (GET /api/regras) ou do motor no navegador, com o "hoje" do sistema. Aqui só se
// compara a data: nenhuma conta de imposto muda.
import { useEffect, useSyncExternalStore } from "react";
import { api, type FonteRegra, type PacoteRegras, type RegraVigente } from "./api";

/** Um aviso curto: "Regra 19 a confirmar no texto oficial · vale até 31/12/2026". */
export type AvisoRegra = { numero: number; texto: string; vencida: boolean; fonte: FonteRegra | null };

/** Quantos dias antes do fim da validade o aviso aparece. */
export const DIAS_DE_AVISO = 30;

const dias = (de: string, ate: string) => Math.round((Date.parse(ate) - Date.parse(de)) / 86_400_000);
const br = (d: string) => d.split("-").reverse().join("/");
const PESO = { oficial: 0, secundaria: 1, resumo_de_busca: 2 } as Record<string, number>;

/** O aviso da regra em `hoje`, ou nada quando ela está no prazo e não pede conferência.
 * Vencida: `vale_ate` já passou. Também avisa a que vence em até 30 dias e a lei a confirmar. */
export function avisoDaRegra(r: RegraVigente, hoje: string): AvisoRegra | null {
  const falta = r.vale_ate ? dias(hoje, r.vale_ate) : null;
  const vencida = falta !== null && falta < 0;
  const logo = falta !== null && falta <= DIAS_DE_AVISO;
  const aConfirmar = r.situacao === "a_confirmar" && r.tipo === "lei";
  if (!vencida && !logo && !aConfirmar) return null;
  const oficial = r.fontes.some((f) => f.tipo === "oficial");
  const como =
    r.situacao === "a_confirmar" ? (oficial ? "a confirmar" : "a confirmar no texto oficial") : r.situacao === "conferida" ? "conferida" : "escolha nossa";
  const quando = r.vale_ate ? (vencida ? `venceu em ${br(r.vale_ate)}` : `vale até ${br(r.vale_ate)}`) : null;
  const fonte = [...r.fontes].sort((a, b) => (PESO[a.tipo] ?? 3) - (PESO[b.tipo] ?? 3))[0] ?? null;
  return { numero: r.numero, texto: [`Regra ${r.numero} ${como}`, quando].filter(Boolean).join(" · "), vencida, fonte };
}

/** Os avisos das regras que as fórmulas usam, sem repetir, vencidas primeiro. */
export function avisosDasFormulas(p: PacoteRegras | null, formulas: string[]): AvisoRegra[] {
  if (!p) return [];
  const numeros = [...new Set(formulas.flatMap((f) => p.formulas[f] ?? []))];
  return numeros
    .map((n) => p.regras.find((r) => r.numero === n))
    .flatMap((r) => (r ? [avisoDaRegra(r, p.hoje)] : []))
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
