import { describe, expect, it } from "vitest";
import { CLIENTE_FINAL, DO_CLIENTE, visiveis } from "./components/navegacao";

describe("menu", () => {
  const tem = (grupos: typeof DO_CLIENTE, local: boolean) => visiveis(grupos, true, local).some((g) => g.telas.some((t) => t.para === "/dia-a-dia"));
  it("Dia a dia aparece para o escritório e para o cliente, menos na versão só do navegador", () => {
    expect([tem(DO_CLIENTE, false), tem(CLIENTE_FINAL, false), tem(DO_CLIENTE, true), tem(CLIENTE_FINAL, true)]).toEqual([true, true, false, false]);
  });
});
