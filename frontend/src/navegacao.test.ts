import { describe, expect, it } from "vitest";
import { CLIENTE_FINAL, DO_CLIENTE, ESCRITORIO, visiveis } from "./components/navegacao";

describe("menu", () => {
  const tem = (grupos: typeof DO_CLIENTE, local: boolean) => visiveis(grupos, true, local).some((g) => g.telas.some((t) => t.para === "/dia-a-dia"));
  it("Dia a dia aparece para o escritório e para o cliente, menos na versão só do navegador", () => {
    expect([tem(DO_CLIENTE, false), tem(CLIENTE_FINAL, false), tem(DO_CLIENTE, true), tem(CLIENTE_FINAL, true)]).toEqual([true, true, false, false]);
  });
  it("Marca do relatório só para o sócio, e não na versão do navegador", () => {
    const ve = (socio: boolean, local: boolean) => visiveis(ESCRITORIO, socio, local).some((g) => g.telas.some((t) => t.para === "/marca-relatorio"));
    expect([ve(true, false), ve(false, false), ve(true, true)]).toEqual([true, false, false]);
  });
  it("Honorários: o sócio vê; o analista só com a permissão; o cliente final nunca", () => {
    const ve = (grupos: typeof ESCRITORIO, socio: boolean, honorarios?: boolean) => visiveis(grupos, socio, false, honorarios).some((g) => g.telas.some((t) => t.para === "/honorarios"));
    expect([ve(ESCRITORIO, true), ve(ESCRITORIO, false), ve(ESCRITORIO, false, true), ve(CLIENTE_FINAL, false, true)]).toEqual([true, false, true, false]);
  });
  it("PGDAS-D e DEFIS ficam no cliente aberto, não no menu do cliente final", () => {
    const tem = (grupos: typeof DO_CLIENTE) => grupos.some((g) => g.telas.some((t) => t.para === "/pgdas"));
    expect([tem(DO_CLIENTE), tem(CLIENTE_FINAL), tem(visiveis(DO_CLIENTE, true, true))]).toEqual([true, false, false]);
  });
});
