import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { ComparacaoRegimes, PainelRegimes } from "./api";
import { Comparados, lerPontos, lerReais } from "./components/CompararRegimes";

const comparacao: ComparacaoRegimes = {
  de: "2025-12", ate: "2026-11", meses: Array.from({ length: 12 }, (_, i) => `m${i}`), janela: "dezembro de 2025 a novembro de 2026 (12 meses)",
  receita_centavos: 1, situacao: "simples", conclusao: "O Simples teria custado menos.", motivos: [], faltam: [], virada: ["Vira se"],
  linhas: [{ tributo: "ICMS", simples_centavos: 10_000, presumido_centavos: 20_000 }],
  simples_centavos: 10_000, presumido_centavos: 20_000, diferenca_centavos: 10_000,
  com_cbs: { simples_centavos: 10_000, presumido_centavos: 30_000, diferenca_centavos: 20_000, frase: "Com a CBS" },
  blocos: [], premissas: [], nao_entra: ["FGTS"], avisos: [],
};
const html = (c: Partial<ComparacaoRegimes>, abertos: string[] = []) => {
  const d = { comparacao: { ...comparacao, ...c }, opcao: { ate: "2026-12-31", vale_em: 2027, texto: "Vale o ano inteiro." } } as PainelRegimes;
  return renderToStaticMarkup(<Comparados d={d} abertos={abertos} />).replace(/\u00a0/g, " ");
};

describe("Simples ou Lucro Presumido", () => {
  it("mostra a conclusão, os totais e o ano", () => {
    const t = html({});
    for (const x of ["Simples custa menos", "R$ 100,00", "R$ 200,00", "em um ano", "Com a CBS", "FGTS"]) expect(t).toContain(x);
    expect(t).not.toContain("falta informar");
  });
  it("faltando dado, não há vencedor nem diferença, e o que falta não vira zero", () => {
    const t = html({ situacao: "falta_informar", presumido_centavos: null, diferenca_centavos: null, com_cbs: null, linhas: [{ tributo: "ICMS", simples_centavos: 10_000, presumido_centavos: null }] });
    expect(t).not.toContain("custa menos");
    expect(t).not.toContain("Diferença");
    expect(t.match(/falta informar/g)?.length).toBe(3);
  });
  it("com menos de 12 meses não diz que é um ano, e avisa o mês não aprovado", () => {
    const t = html({ meses: ["2026-10", "2026-11"] }, ["2026-11"]);
    expect(t).toContain("em 2 meses");
    expect(t).toContain("ainda não aprovou");
  });
  it("lê o que se digita", () => {
    expect([lerPontos("3,5%"), lerPontos("0"), lerPontos(" "), lerPontos("x")]).toEqual([350, 0, null, undefined]);
    expect([lerReais("12.000"), lerReais("12000"), lerReais("R$ 12.000,50"), lerReais(""), lerReais("x")]).toEqual([1_200_000, 1_200_000, 1_200_050, null, undefined]);
  });
});
