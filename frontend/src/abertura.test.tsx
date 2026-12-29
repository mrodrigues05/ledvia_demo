import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { CampoAbertura, avisoAbertura } from "./components/NovoCliente";

describe("data de abertura no cadastro", () => {
  it("é opcional e não aceita data depois de hoje", () => {
    expect(avisoAbertura("", "2026-12-29")).toBe("");
    expect(avisoAbertura("2026-05-10", "2026-12-29")).toBe("");
    expect(avisoAbertura("2026-12-29", "2026-12-29")).toBe("");
    expect(avisoAbertura("2027-01-02", "2026-12-29")).toBe("A data de abertura não pode ser depois de hoje.");
    expect(avisoAbertura("10/05/2026", "2026-12-29")).toBe("Use o formato dia/mês/ano.");
  });
  it("o campo diz para que serve e mostra o erro no lugar da ajuda", () => {
    const campo = (v: string) => renderToStaticMarkup(<CampoAbertura valor={v} aoMudar={() => {}} dia="2026-12-29" />);
    expect(campo("2026-05-10")).toMatch(/<input type="date" max="2026-12-29"[^>]*value="2026-05-10"/);
    expect(campo("")).toContain("o RBT12 do Simples é a média dos meses desde a abertura");
    expect(campo("2027-03-01")).toContain('class="texto-erro">A data de abertura não pode ser depois de hoje.');
  });
});
