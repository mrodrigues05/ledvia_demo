import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// Regras do design system (docs/MARCA.md) que o olho deixa passar com o tempo.
const css = readFileSync(new URL("./estilos.css", import.meta.url), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
const corpo = css.slice(css.indexOf("* { box-sizing: border-box; }"));
const achar = (re: RegExp) => [...corpo.matchAll(re)].map((m) => m[0]);

/** Valores das variáveis de um tema, já resolvidos até a cor. */
function tema(escuro: boolean): (nome: string) => string {
  const raiz = css.slice(0, css.indexOf("@media (prefers-color-scheme: dark)"));
  const noite = css.slice(css.indexOf("@media (prefers-color-scheme: dark)"), css.indexOf("* { box-sizing"));
  const v = new Map<string, string>();
  for (const bloco of escuro ? [raiz, noite] : [raiz]) for (const [, n, valor] of bloco.matchAll(/(--[\w-]+):\s*([^;]+);/g)) v.set(n, valor.trim());
  const cor = (n: string): string => {
    const valor = v.get(n);
    if (!valor) throw new Error(`${n} não existe`);
    const outra = /^var\((--[\w-]+)\)$/.exec(valor)?.[1];
    return outra ? cor(outra) : valor;
  };
  return cor;
}
function luz(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contraste(a: string, b: string): number {
  const [x, y] = [luz(a), luz(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

describe("design system", () => {
  it("tamanho de letra só da escala", () => {
    expect(achar(/font-size:\s*[\d.]+px/g)).toEqual([]);
  });
  it("fonte só pelos tokens, e sem serifa", () => {
    expect(achar(/font-family:\s*[^;}]+/g).filter((f) => !/^font-family:\s*var\(--(sans|mono)\)$/.test(f.trim()))).toEqual([]);
    expect(/--sans:\s*([^;]+);/.exec(css)?.[1]).toMatch(/^"Figtree Variable".*sans-serif$/);
    expect(css.slice(0, css.indexOf("@media"))).toContain("font-variant-numeric: tabular-nums");
  });
  it("três pesos de letra", () => {
    expect([...new Set(achar(/font-weight:\s*\d+/g))].filter((p) => !/ (400|500|600)$/.test(p))).toEqual([]);
  });
  it("canto de até 4px, ou o token", () => {
    expect(achar(/border-radius:[^;}]*/g).filter((r) => [...r.matchAll(/(\d+)px/g)].some((m) => Number(m[1]) > 4))).toEqual([]);
  });
  it("sem faixa lateral colorida nem caixa alta", () => {
    expect(achar(/border-left:\s*[2-9]px solid[^;}]*/g)).toEqual([]);
    expect(achar(/text-transform:\s*uppercase/g)).toEqual([]);
  });
  it("cor solta só na folha impressa e na faixa da demonstração", () => {
    const soltas = corpo.split("\n").filter((l) => /#[0-9a-f]{3,8}\b|rgba?\(/i.test(l) && !/diag-|--d-|--tom|barra-demo|@media print|:root \{/.test(l));
    expect(soltas).toEqual([]);
  });
  it.each([false, true])("contraste AA (escuro: %s)", (escuro) => {
    const c = tema(escuro);
    const texto: [string, string][] = [];
    for (const fundo of ["--fundo", "--superficie-2"]) for (const t of ["--texto", "--texto-2", "--texto-3", "--ligacao", "--atencao", "--critico", "--bom", "--info"]) texto.push([t, fundo]);
    texto.push(["--texto", "--pri-suave"], ["--ligacao", "--pri-suave"], ["--pri-texto", "--pri"], ["--topo-texto", "--topo"], ["--topo-texto-2", "--topo"], ["--atencao", "--atencao-suave"], ["--texto", "--atencao-suave"], ["--critico", "--critico-suave"], ["--bom", "--bom-suave"]);
    const ruins = texto.map(([a, b]) => [a, b, contraste(c(a), c(b)).toFixed(2)] as const).filter((x) => Number(x[2]) < 4.5);
    const bordas = ([["--borda-forte", "--fundo"], ["--foco", "--fundo"], ["--graf", "--fundo"], ["--topo-linha", "--topo"]] as const).map(([a, b]) => [a, b, contraste(c(a), c(b)).toFixed(2)] as const).filter((x) => Number(x[2]) < 3);
    expect([...ruins, ...bordas]).toEqual([]);
  });
});
