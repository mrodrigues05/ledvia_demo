import { describe, expect, it } from "vitest";
import type { Fechamento } from "./api";
import { textoCorrecao } from "./components/MesAprovado";

const base = { status: "revisado", revisado_em: "2026-12-10 14:00:00", nota_revisao: null, metricas: { resultado: 12053.37 } } as unknown as Fechamento;

describe("textoCorrecao", () => {
  it("diz de quanto para quanto, com o dia da nova aprovação e o motivo", () => {
    const f = { ...base, nota_revisao: "NF 1207 cancelada", correcao: { resultado_antes: 15663.37, aprovado_antes_em: "2026-12-01 10:00:00", reaberto_em: "2026-12-10 13:00:00" } };
    expect(textoCorrecao(f)?.replace(/\s/g, " ")).toBe("Corrigido em 10/12: de R$ 15.663,37 para R$ 12.053,37. Motivo: “NF 1207 cancelada”");
    // no celular o "R$" não se separa do número
    expect(textoCorrecao(f)).toContain("R$\u00a015.663,37 para R$\u00a012.053,37");
  });
  it("sem reabertura ou fora do aprovado, nada", () => {
    expect(textoCorrecao(base)).toBeNull();
    expect(textoCorrecao({ ...base, status: "rascunho", correcao: { resultado_antes: 1, aprovado_antes_em: null, reaberto_em: "2026-12-10 13:00:00" } })).toBeNull();
  });
  it("reaberto e aprovado com o mesmo resultado", () => {
    const f = { ...base, correcao: { resultado_antes: 12053.37, aprovado_antes_em: null, reaberto_em: "2026-12-10 13:00:00" } };
    expect(textoCorrecao(f)?.replace(/\s/g, " ")).toBe("Corrigido em 10/12: reaberto e aprovado de novo com o mesmo resultado, R$ 12.053,37.");
  });
});
