import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { describe, expect, it } from "vitest";

// Cadastro de fontes e validade das regras (docs/regras). Nada aqui olha a data de hoje:
// regra vencida aparece em scripts/regras/situacao.cjs, não quebra o teste.
type Fonte = { nome: string; url: string; tipo: string };
type Regra = {
  numero: number; titulo: string; tipo: string; onde: string[]; fontes: Fonte[]; situacao: string; gatilho: string;
  conferida_em: string | null; vale_ate: string | null; motivo_sem_validade?: string; pesquisada_em?: string;
};
const raiz = new URL("../../", import.meta.url);
const ler = (p: string) => readFileSync(new URL(p, raiz), "utf8");
const regras: Regra[] = JSON.parse(ler("docs/regras/regras.json")).regras;
const { situacao, dataValida } = createRequire(import.meta.url)("../../scripts/regras/situacao.cjs") as {
  situacao: (r: Regra[], hoje: string) => Record<string, Regra[]>;
  dataValida: (s: string) => boolean;
};

/** Tudo o que está errado numa regra do cadastro. */
function erros(r: Regra): string[] {
  const e: string[] = [];
  const exigir = (ok: unknown, texto: string) => void (ok || e.push(`regra ${r.numero}: ${texto}`));
  exigir(r.titulo?.trim() && r.gatilho?.trim(), "sem título ou gatilho");
  exigir(["lei", "contabil", "arquivo", "metodo"].includes(r.tipo), `tipo "${r.tipo}"`);
  exigir(["conferida", "a_confirmar", "nao_se_aplica"].includes(r.situacao), `situação "${r.situacao}"`);
  exigir(r.situacao !== "nao_se_aplica" || r.tipo === "metodo", "só método nosso dispensa fonte");
  exigir(r.onde?.length, "sem arquivo");
  for (const a of r.onde ?? []) exigir(existsSync(new URL(a, raiz)), `${a} não existe`);
  exigir(r.conferida_em !== undefined && r.vale_ate !== undefined, "falta conferida_em ou vale_ate");
  for (const d of [r.conferida_em, r.vale_ate, r.pesquisada_em]) exigir(d == null || dataValida(d), `data "${d}"`);
  exigir(r.vale_ate || r.motivo_sem_validade?.trim(), "sem validade e sem motivo");
  for (const f of r.fontes) {
    exigir(f.nome?.trim() && URL.canParse(f.url), "fonte sem nome ou com endereço inválido");
    exigir(["oficial", "secundaria", "resumo_de_busca"].includes(f.tipo), `fonte do tipo "${f.tipo}"`);
  }
  exigir((r.situacao === "conferida") === (r.conferida_em != null), "conferida_em só existe, e é obrigatória, em regra conferida");
  exigir(r.situacao !== "conferida" || r.fontes.some((f) => f.tipo !== "resumo_de_busca"), "conferida sem fonte aberta");
  return e;
}

describe("cadastro das regras", () => {
  it("tem as mesmas regras do documento, uma vez cada", () => {
    const doc = [...ler("docs/piloto/regras-para-validar.md").matchAll(/^\| (\d+) \|/gm)].map((m) => Number(m[1]));
    expect(doc.length).toBeGreaterThan(0);
    expect(regras.map((r) => r.numero)).toEqual(doc);
  });

  it("não tem regra incompleta", () => expect(regras.flatMap(erros)).toEqual([]));

  it("a verificação pega cada tipo de erro", () => {
    const boa: Regra = { ...regras[0], tipo: "lei", situacao: "conferida", conferida_em: "2026-12-28", vale_ate: "2027-12-31", fontes: [{ nome: "Lei", url: "https://exemplo.gov.br/lei", tipo: "oficial" }] };
    expect(erros(boa)).toEqual([]);
    const ruins: Partial<Regra>[] = [
      { onde: ["motor/src/nao_existe.rs"] },
      { vale_ate: "2027-02-30" },
      { fontes: [] },
      { conferida_em: null },
      { fontes: [{ ...boa.fontes[0], tipo: "resumo_de_busca" }] },
      { vale_ate: null, motivo_sem_validade: undefined },
      { situacao: "nao_se_aplica", conferida_em: null },
    ];
    for (const ruim of ruins) expect(erros({ ...boa, ...ruim }), JSON.stringify(ruim)).toHaveLength(1);
  });

  it("o relatório separa vencida, 30 e 90 dias pela data pedida", () => {
    const com = (numero: number, vale_ate: string | null): Regra => ({ ...regras[0], numero, vale_ate, situacao: "a_confirmar", fontes: [] });
    const s = situacao([com(1, "2026-12-27"), com(2, "2026-12-28"), com(3, "2027-01-27"), com(4, "2027-01-28"), com(5, "2027-03-28"), com(6, "2027-03-29"), com(7, null)], "2026-12-28");
    const n = (k: string) => s[k].map((r) => r.numero);
    expect([n("vencidas"), n("em30"), n("em90"), n("semFonte").length]).toEqual([[1], [2, 3], [4, 5], 7]);
  });
});
