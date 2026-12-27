import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api, type ResumoRevisao as TResumo } from "./api";
import { ResumoRevisao } from "./components/ResumoRevisao";

const r: TResumo = {
  decidi: { partes: [{ texto: "36 de 39 lançamentos classificados pelo nome", centavos: 0, link: "/plano-contas" }, { texto: "21 de 21 notas com receita", centavos: 0, link: "/notas" }], detalhe: "" },
  supus: { partes: [], detalhe: "Nada entrou por estimativa." },
  olhe: { partes: [{ texto: "Receita sem grupo da DRE", centavos: 6029632, link: "/plano-contas" }], detalhe: "Vendas: não entra na receita bruta" },
};

describe("resumo do rascunho", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("mostra as três linhas, com valor só onde há valor, e o caminho de cada item", () => {
    const html = renderToStaticMarkup(<MemoryRouter><ResumoRevisao r={r} /></MemoryRouter>).replace(/\u00a0/g, " ");
    expect(html.match(/R\$/g)).toHaveLength(1);
    expect(html).toContain("R$ 60.296,32");
    expect(html.match(/<a /g)).toHaveLength(3);
    expect(html).toContain('href="/notas"');
    expect(html).toContain("Nada entrou por estimativa.");
    expect(html).toContain("(Vendas: não entra na receita bruta)");
  });

  it("sem a rota (demonstração antiga) não há resumo; outro erro aparece", async () => {
    const responder = (status: number) => vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ erro: "x" }), { status }));
    responder(404);
    expect(await api.resumoRevisao(1, "2026-11")).toBeNull();
    responder(500);
    await expect(api.resumoRevisao(1, "2026-11")).rejects.toThrow();
  });
});
