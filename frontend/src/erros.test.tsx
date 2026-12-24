import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Falha } from "./components/Falha";

describe("erros da tela", () => {
  const pedidos: { url: string; corpo: Record<string, string> }[] = [];
  beforeEach(() => {
    pedidos.length = 0;
    vi.resetModules();
    vi.stubGlobal("location", { pathname: "/fpa", reload: () => undefined });
    vi.stubGlobal("fetch", (url: string, init: RequestInit) => {
      pedidos.push({ url, corpo: JSON.parse(String(init.body)) });
      return Promise.resolve(new Response(null, { status: 204 }));
    });
  });
  afterEach(() => vi.unstubAllGlobals());

  it("tela que quebra mostra o aviso no lugar e reporta o erro", () => {
    const f = new Falha({ children: "conteúdo" });
    expect(renderToStaticMarkup(<>{f.render()}</>)).toBe("conteúdo");
    f.state = Falha.getDerivedStateFromError();
    const html = renderToStaticMarkup(<>{f.render()}</>);
    expect(html).toContain("Esta tela teve um problema.");
    expect(html).toContain("Recarregar a página");
    f.componentDidCatch(new TypeError("Cannot read properties of undefined"), { componentStack: "\n    at Fpa" });
    expect(pedidos).toHaveLength(1);
    expect(pedidos[0].url).toBe("/api/publico/erros-tela");
    expect(pedidos[0].corpo).toMatchObject({ mensagem: "Cannot read properties of undefined", rota: "/fpa", origem: "tela" });
    expect(pedidos[0].corpo.pilha).toContain("at Fpa");
  });

  it("o mesmo erro em laço vai uma vez, e no máximo 10 por página", async () => {
    const { reportarErro } = await import("./erros");
    for (let i = 0; i < 5; i++) reportarErro(new Error("repetido"), "janela");
    for (let i = 0; i < 20; i++) reportarErro(new Error(`erro ${i}`), "promessa");
    expect(pedidos).toHaveLength(10);
    expect(pedidos.filter((p) => p.corpo.mensagem === "repetido")).toHaveLength(1);
  });
});
