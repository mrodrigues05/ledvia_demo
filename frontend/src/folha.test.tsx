import { describe, expect, it } from "vitest";
import { cnpj, mesAntes, nomePdf } from "./components/FolhaFechamento";

describe("folha do fechamento", () => {
  it("mês anterior vira o ano", () => {
    expect(mesAntes("2026-11")).toBe("2026-10");
    expect(mesAntes("2027-01")).toBe("2026-12");
  });
  it("nome do PDF igual ao do Excel, com a marca de prévia", () => {
    expect(nomePdf('Padaria Pão "Dourado" & Cia', "2026-11", true)).toBe("fechamento-padaria-pao-dourado-cia-2026-11-previa");
    expect(nomePdf("Padaria", "2026-11", false)).toBe("fechamento-padaria-2026-11");
  });
  it("CNPJ com pontuação", () => {
    expect(cnpj("12345678000190")).toBe("12.345.678/0001-90");
    expect(cnpj("12.345.678/0001-90")).toBe("12.345.678/0001-90");
  });
});
