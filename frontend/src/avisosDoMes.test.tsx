import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api, type AvisosDoMes } from "./api";
import { ItensDeAviso, NotaDosAvisos, textoAviso } from "./components/AvisosDoMes";

const limpo = (t: string) => t.replace(/\u00a0/g, " ");
const html = (n: React.ReactNode) => limpo(renderToStaticMarkup(<MemoryRouter>{n}</MemoryRouter>));
const a: AvisosDoMes = {
  competencia: "2026-12",
  ate: "2026-12-15",
  avisos: [
    { tipo: "conta_faltou", titulo: "Possível conta que faltou: Aluguel", detalhe: "Veio nos últimos 6 meses.", centavos: 422500, conta: ["11/2026: R$ 4.250,00"], link: "/fontes", acao: "Conferir com o cliente" },
    { tipo: "venda_sem_nota", titulo: "Possível venda sem nota: 2 casos", detalhe: "Sem nota na base.", centavos: 110000, conta: [], link: "/notas", acao: "Conferir em Notas fiscais" },
  ],
  sem_avaliar: [],
};

describe("avisos do mês em curso", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("a linha curta traz o maior e quantos há, sem somar", () => {
    const t = limpo(textoAviso({ competencia: "2026-12", qtd: 2, maior: a.avisos[0] })!);
    expect(t).toContain("Possível conta que faltou: Aluguel, R$ 4.225,00 (+1)");
    expect(textoAviso({ competencia: "2026-12", qtd: 0, maior: null })).toBeNull();
  });

  it("a lista abre a conta e leva à tela do mês", () => {
    const h = html(<ItensDeAviso a={a} />);
    expect(h).toContain('href="/fontes?competencia=2026-12"');
    expect(h).toContain("11/2026: R$ 4.250,00");
    expect(h.indexOf("Aluguel")).toBeLessThan(h.indexOf("venda sem nota"));
    expect(h).not.toContain("5.325,00");
  });

  it("sem aviso, diz o que não deu para avaliar", () => {
    expect(html(<NotaDosAvisos a={a} />)).toBe("");
    const h = html(<NotaDosAvisos a={{ ...a, avisos: [], sem_avaliar: ["Contas que faltaram: só há 2 meses."] }} />);
    expect(h).toContain("Nenhum aviso neste mês até agora. 1 ponto não pôde ser avaliado");
    expect(h).toContain("só há 2 meses");
  });

  it("a demonstração gravada sem a rota segue sem avisos; outro erro aparece", async () => {
    const responder = (status: number) => vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ erro: "x" }), { status }));
    responder(404);
    expect(await api.avisosDaCarteira()).toBeNull();
    responder(500);
    await expect(api.avisosDaCarteira()).rejects.toThrow();
  });
});
