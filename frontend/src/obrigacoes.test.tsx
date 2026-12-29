import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import type { LinhaObrigacao, PainelObrigacoes } from "./api";
import { Obrigacoes } from "./pages/Obrigacoes";

const linha = (l: Partial<LinhaObrigacao>): LinhaObrigacao => ({
  cliente_id: 1, cliente: "Padaria", chave: "das", nome: "DAS do Simples Nacional", competencia: "2026-11", vencimento: "2026-12-21", data_legal: "2026-12-20",
  regra: "dia 20", situacao: "a_gerar", atrasada: false, guia_id: null, responsavel_id: null, responsavel: null, valor: null, arquivo_nome: null,
  enviada_em: null, enviada_por: null, aberta_em: null, aberturas: 0, paga_em: null, whatsapp_url: null, ...l,
});
const painel: PainelObrigacoes = {
  mes: "2026-12", hoje: "2026-12-22",
  linhas: [
    linha({ atrasada: true }),
    linha({ cliente: "Oficina", cliente_id: 2, situacao: "aberta", guia_id: 7, valor: 123.45, enviada_em: "2026-12-10 12:00:00", aberta_em: "2026-12-11 13:05:00", whatsapp_url: "https://wa.me/?text=oi" }),
  ],
  contagem: { total: 2, a_gerar: 1, enviadas: 0, abertas: 1, pagas: 0, atrasadas: 1 },
  fora: [], perfis: [], equipe: [{ id: 5, nome: "Sofia" }],
};

vi.mock("./components/Acesso", () => ({ useAcesso: () => ({ usuario: { papel: "socio" } }) }));
vi.mock("./hooks", () => ({ useAssincrono: () => ({ dados: painel, erro: null, recarregar: () => {} }) }));

describe("tela Obrigações", () => {
  const tela = renderToStaticMarkup(<MemoryRouter><Obrigacoes /></MemoryRouter>).replace(/ /g, " ");
  it("atrasada em destaque e vencimento ajustado à vista", () => {
    expect(tela).toContain("obrig-atrasada");
    expect(tela).toContain("Atrasada · a gerar");
    expect(tela).toContain("na lei, 20/12/2026");
  });
  it("guia aberta: data da abertura, valor e WhatsApp", () => {
    expect(tela).toMatch(/aberta em 11\/12\/2026 \d{2}:05/);
    expect(tela).toContain("R$ 123,45");
    expect(tela).toContain("https://wa.me/?text=oi");
    expect(tela).toContain("Enviar pelo WhatsApp");
  });
});
