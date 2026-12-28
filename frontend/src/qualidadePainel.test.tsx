import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it } from "vitest";
import type { AchadoConferencia } from "./api";
import { Qualidade, achadosGraves } from "./pages/Painel";

const limpo = (t: string) => t.replace(/\u00a0/g, " ");
const q = { sem_categoria: 0, movimentos_nao_conciliados: 0 };
const ano2062: AchadoConferencia = {
  regra: "datas_absurdas",
  gravidade: "alta",
  titulo: "1 lançamento com data impossível",
  mensagem: "1 lançamento somando R$ 7.640,90 têm competência antes de 2000 ou mais de um ano à frente (de 14/11/2062 a 14/11/2062).",
  centavos: 764090,
  conta: [],
  acao: null,
};

describe("qualidade dos dados no Painel", () => {
  it("data em 2062 não passa por tudo em ordem e mostra o valor", () => {
    const graves = achadosGraves([ano2062, { ...ano2062, gravidade: "media", titulo: "Média" }, { ...ano2062, titulo: "Outro mês", meses: ["2026-10"] }], "2026-11");
    expect(graves.map((a) => a.titulo)).toEqual(["1 lançamento com data impossível"]);
    const h = limpo(renderToStaticMarkup(<MemoryRouter><Qualidade q={q} duplicidades={0} semGrupo={0} graves={graves} /></MemoryRouter>));
    expect(h).not.toContain("Tudo em ordem");
    expect(h).toContain("Requer atenção");
    expect(h).toContain("1 lançamento com data impossível");
    expect(h).toContain("R$ 7.640,90");
    expect(h).toContain("14/11/2062");
  });

  it("sem achado grave continua em ordem", () => {
    const h = limpo(renderToStaticMarkup(<MemoryRouter><Qualidade q={q} duplicidades={0} semGrupo={0} graves={[]} /></MemoryRouter>));
    expect(h).toContain("Tudo em ordem");
  });
});
