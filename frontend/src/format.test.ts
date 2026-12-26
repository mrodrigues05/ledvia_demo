import { describe, expect, it } from "vitest";
import {
  avisoCnpj, celula, competencia, competenciaAnterior, paraCentavos, competenciaLonga, data, diaMes, documentoFiscal, enumerar, marcasEixo, moeda, moedaComSinal, mudouDesde, nomeFerramenta, pct, rotuloModelo, variacao,
} from "./format";

describe("format", () => {
  it("CNPJ com letras", () => {
    expect(documentoFiscal("12.abc.345/01DE-35")).toBe("12ABC34501DE35");
    expect(documentoFiscal("CNPJ 12.345.678/0001-90")).toBe("12345678000190");
    expect(documentoFiscal(null)).toBe("");
    expect(avisoCnpj("")).toBe("");
    expect(avisoCnpj("12.ABC.345/01DE-35")).toBe("");
    expect(avisoCnpj("00.000.000/0001-91")).toBe("");
    expect(avisoCnpj("12.ABC.345/01DE-36")).toContain("dígito verificador");
    expect(avisoCnpj("12.ABC.345/01D")).toContain("14 posições");
  });

  it("mudança do resultado sem dizer que um prejuízo menor é \"a mais\"", () => {
    const sp = (t: string) => t.replace(/\u00a0/g, " ");
    expect(sp(mudouDesde(500, 100, "outubro"))).toBe("R$ 100,00 a mais que em outubro.");
    expect(sp(mudouDesde(500, -100, "outubro"))).toBe("R$ 100,00 a menos que em outubro.");
    expect(sp(mudouDesde(-12286.02, 9305.05, "outubro"))).toBe("O prejuízo diminuiu R$ 9.305,05 em relação a outubro.");
    expect(sp(mudouDesde(-300, -100, "outubro"))).toBe("O prejuízo aumentou R$ 100,00 em relação a outubro.");
    expect(sp(mudouDesde(200, 500, "outubro"))).toBe("Em outubro, foi prejuízo de R$ 300,00: o resultado subiu R$ 500,00.");
    expect(sp(mudouDesde(-200, -500, "outubro"))).toBe("Em outubro, foi lucro de R$ 300,00: o resultado caiu R$ 500,00.");
  });

  it("moeda em BRL", () => {
    expect(moeda(1234.5)).toBe("R$ 1.234,50");
    expect(moeda(-10)).toBe("-R$ 10,00");
    expect(moeda(-0)).toBe("R$ 0,00");
    expect(moeda(null)).toBe("—");
  });

  it("percentuais pt-BR", () => {
    expect(pct(0.123)).toBe("12,3%");
    expect(pct(null)).toBe("—");
    expect(pct(Infinity)).toBe("—");
  });

  it("variação com sinal textual", () => {
    expect(variacao(0.1)).toBe("+10,0%");
    expect(variacao(-0.045)).toBe("−4,5%");
    expect(variacao(0)).toBe("0,0%");
    expect(variacao(null)).toBe("—");
  });

  it("competência", () => {
    expect(competencia("2026-11")).toBe("nov/2026");
    expect(competencia("2026-01-15")).toBe("jan/2026");
    expect(competencia("xx")).toBe("xx");
    expect(competenciaLonga("2026-03")).toBe("março de 2026");
  });

  it("datas dd/mm/aaaa", () => {
    expect(data("2026-11-05")).toBe("05/11/2026");
    expect(data("2026-11-05T10:00:00Z")).toBe("05/11/2026");
    expect(data(null)).toBe("—");
  });

  it("competência anterior", () => {
    expect(competenciaAnterior(new Date(2026, 0, 10))).toBe("2025-12");
    expect(competenciaAnterior(new Date(2026, 11, 18))).toBe("2026-11");
  });

  it("nomes de ferramentas", () => {
    expect(nomeFerramenta("consultar_sql")).toBe("Consultou os dados");
    expect(nomeFerramenta("listar_fontes")).toBe("Listou as fontes");
    expect(nomeFerramenta("nova_coisa")).toBe("Nova coisa");
  });

  it("células e rótulos", () => {
    expect(celula(null)).toBe("—");
    expect(celula(1234.5)).toBe("1.234,5");
    expect(celula("2026-02-01")).toBe("01/02/2026");
    expect(rotuloModelo("regras")).toBe("Regras");
    expect(rotuloModelo("claude-opus-5-5")).toBe("IA");
  });
});

describe("paraCentavos", () => {
  it("lê valores em reais no formato brasileiro", () => {
    expect(paraCentavos("1.234,56")).toBe(123456);
    expect(paraCentavos("-1234,5")).toBe(-123450);
    expect(paraCentavos("R$ 10")).toBe(1000);
    expect(paraCentavos("12.5")).toBe(1250);
    expect(paraCentavos("")).toBeNull();
    expect(paraCentavos("abc")).toBeNull();
  });
});

describe("enumerar", () => {
  it("põe o \"e\" antes do último, mesmo com vírgula nos valores", () => {
    expect(enumerar([])).toBe("");
    expect(enumerar(["R$ 1,00"])).toBe("R$ 1,00");
    expect(enumerar(["R$ 1,00", "R$ 2,00"])).toBe("R$ 1,00 e R$ 2,00");
    expect(enumerar(["R$ 1,00", "R$ 2,00", "R$ 3,00"])).toBe("R$ 1,00, R$ 2,00 e R$ 3,00");
  });
});

describe("eixo e sinal do dia a dia", () => {
  it("marcas redondas que cobrem os valores", () => {
    expect(marcasEixo([0, 28511.71, 8556.31])).toEqual([0, 10000, 20000, 30000]);
    expect(marcasEixo([0, -25439.81, 10284.5])).toEqual([-30000, -20000, -10000, 0, 10000, 20000]);
    expect(marcasEixo([0, 0])).toEqual([0, 0.5]);
  });
  it("sinal na frente e zero sem sinal", () => {
    expect([moedaComSinal(10), moedaComSinal(-10), moedaComSinal(0)]).toEqual(["+R$ 10,00", "−R$ 10,00", "R$ 0,00"]);
    expect(diaMes("2026-12-15")).toBe("15/12");
  });
});
