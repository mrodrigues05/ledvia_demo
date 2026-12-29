import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { PainelPresumido } from "./api";
import { ContaPresumido, lerAtividades } from "./components/Presumido";

const tri = { base_centavos: 0, imposto_centavos: 0, adicional_centavos: 0, ajuste_centavos: 0, total_centavos: 100_000, retido_centavos: 0, a_pagar_centavos: 100_000 };
const painel: PainelPresumido = {
  opcoes: [],
  atividades: [{ atividade: "servicos", parte_pontos: 10_000 }],
  estimativa: {
    competencia: "2027-03", trimestre: "1º trimestre de 2027", periodo: "janeiro a março de 2027", completo: true,
    receita_centavos: 1_000_000, outras_receitas_centavos: 0, atividades: [], irpj: { ...tri, adicional_centavos: 5_000 }, csll: tri,
    meses: [
      { competencia: "2027-01", receita_centavos: 1, tributo: "PIS/Cofins", centavos: 10_000, retido_centavos: 0, a_pagar_centavos: 10_000, iss_centavos: null },
      { competencia: "2027-02", receita_centavos: 1, tributo: "PIS/Cofins", centavos: 20_000, retido_centavos: 0, a_pagar_centavos: 20_000, iss_centavos: null },
      { competencia: "2027-03", receita_centavos: 1, tributo: "CBS", centavos: null, retido_centavos: 0, a_pagar_centavos: null, iss_centavos: null },
    ],
    total_centavos: 230_000, retido: { irpj_centavos: 0, csll_centavos: 0, pis_cofins_centavos: 0, iss_centavos: 0 }, iss_centavos: null, a_pagar_centavos: 230_000, blocos: [{ titulo: "IRPJ", passos: ["a conta"] }], premissas: ["supõe"], avisos: ["cuidado"],
  },
  lancado: null,
};
const html = (d: PainelPresumido) => renderToStaticMarkup(<ContaPresumido d={d} />).replace(/\u00a0/g, " ");

describe("Lucro Presumido", () => {
  it("separa PIS/Cofins da CBS no trimestre da virada e não mostra zero no que não estima", () => {
    const t = html(painel);
    expect(t).toContain("R$ 2.300,00");
    expect(t).toContain("R$ 300,00");
    expect(t).toContain("não estimada");
    expect(t).toContain("com adicional de R$ 50,00");
    expect(t).not.toContain("Já lançado");
  });

  it("o lançado aparece ao lado, sem prometer diferença", () => {
    const t = html({ ...painel, lancado: { irpj_csll_centavos: 150_000, pis_cofins_cbs_centavos: 0, contas: ["IRPJ e CSLL"] } });
    expect(t).toContain("R$ 1.500,00");
    expect(t).toContain("não é valor a pagar nem a recuperar");
  });

  it("retenções e ISS: a linha do que vai nas guias", () => {
    const e = painel.estimativa!;
    const t = html({ ...painel, estimativa: { ...e, irpj: { ...e.irpj, retido_centavos: 15_000, a_pagar_centavos: 90_000 }, iss_centavos: 3_000, a_pagar_centavos: 218_000,
      retido: { irpj_centavos: 15_000, csll_centavos: 0, pis_cofins_centavos: 0, iss_centavos: 500 } } });
    expect(t).toContain("Retido na fonte pelos clientes");
    expect(t).toContain("− R$ 150,00");
    expect(t).toContain("já sem R$ 5,00 retidos");
    expect(t).toContain("A pagar nas guias");
    expect(t).toContain("R$ 2.180,00");
  });

  it("sem atividade não há conta", () => expect(html({ ...painel, atividades: [], estimativa: null })).toBe(""));

  it("lê a divisão da receita", () => {
    expect(lerAtividades([{ atividade: "", parte: "100" }])).toBe("Escolha a atividade.");
    expect(lerAtividades([{ atividade: "servicos", parte: "x" }])).toEqual([{ atividade: "servicos", parte_pontos: 10_000 }]);
    expect(lerAtividades([{ atividade: "servicos", parte: "66,67" }, { atividade: "hospitalar", parte: "33.33%" }])).toEqual([
      { atividade: "servicos", parte_pontos: 6_667 }, { atividade: "hospitalar", parte_pontos: 3_333 },
    ]);
    expect(lerAtividades([{ atividade: "servicos", parte: "60" }, { atividade: "hospitalar", parte: "30" }])).toContain("somam 90%");
    expect(lerAtividades([{ atividade: "servicos", parte: "60" }, { atividade: "hospitalar", parte: "" }])).toContain("Informe a parte");
  });
});
