import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { OQueSai } from "./pages/Equipe";

describe("antes de excluir uma empresa", () => {
  it("diz o que sai e o que fica", () => {
    const h = renderToStaticMarkup(<OQueSai comuns={[]} />);
    expect(h).toContain("Não dá para desfazer");
    expect(h).toContain("auditoria");
    expect(h).not.toContain("Guarde a sua cópia");
  });

  it("avisa do arquivo que também é de outra empresa, com o nome dela", () => {
    const h = renderToStaticMarkup(<OQueSai comuns={[{ id: 1, nome: "carteira.xlsx", outras: ["Mercado Beira Rio", "Oficina do Zé"] }]} />);
    expect(h).toContain("Guarde a sua cópia antes");
    expect(h).toContain("carteira.xlsx (Mercado Beira Rio, Oficina do Zé)");
  });
});
