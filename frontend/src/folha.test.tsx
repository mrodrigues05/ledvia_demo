import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { recusaDoLogo } from "./marca";
import { CabecalhoFolha, cnpj, mesAntes, nomePdf } from "./components/FolhaFechamento";

describe("folha do fechamento", () => {
  it("mês anterior vira o ano", () => {
    expect(mesAntes("2026-11")).toBe("2026-10");
    expect(mesAntes("2027-01")).toBe("2026-12");
  });
  it("nome do PDF igual ao do Excel, com a marca de prévia", () => {
    expect(nomePdf('Padaria Pão "Dourado" & Cia', "2026-11", true)).toBe("fechamento-padaria-pao-dourado-cia-2026-11-previa");
    expect(nomePdf("Padaria", "2026-11", false)).toBe("fechamento-padaria-2026-11");
  });
  it("a marca do escritório não tira o aviso de prévia", () => {
    const topo = (logo: string | null, previa: boolean) => renderToStaticMarkup(<CabecalhoFolha nome="Horizonte" logo={logo} direita="Padaria · nov/2026" previa={previa} />);
    expect(topo("data:image/png;base64,AA", true)).toContain("Prévia, ainda não revisada pelo contador");
    expect(topo("data:image/png;base64,AA", true)).toMatch(/<img src="data:image\/png[^>]*>.*<strong>Horizonte<\/strong>/);
    expect(topo(null, false)).not.toMatch(/<img|Prévia/);
  });
  it("logo só em PNG ou JPEG e leve", () => {
    expect(recusaDoLogo({ type: "image/png", size: 500 * 1024 })).toBeNull();
    expect(recusaDoLogo({ type: "image/jpeg", size: 10 })).toBeNull();
    expect(recusaDoLogo({ type: "image/svg+xml", size: 10 })).toContain("SVG");
    expect(recusaDoLogo({ type: "image/png", size: 500 * 1024 + 1 })).toContain("501 KB");
  });
  it("CNPJ com pontuação", () => {
    expect(cnpj("12345678000190")).toBe("12.345.678/0001-90");
    expect(cnpj("12.345.678/0001-90")).toBe("12.345.678/0001-90");
  });
});
