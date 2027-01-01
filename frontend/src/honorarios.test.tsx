import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import type { CarteiraHonorarios } from "./api";
import { Honorarios, pontos } from "./pages/Honorarios";

let usuario: { papel: string; ve_honorarios?: boolean } = { papel: "socio" };
const cobranca = {
  id: 7, cliente_id: 3, cliente: "Padaria Fictícia", competencia: "2026-12", vencimento: "2026-12-10", mensal_centavos: 120000, extras_centavos: 30000, valor_centavos: 150000,
  conta: "R$ 1.200,00 do mês + R$ 300,00 de avulsos = R$ 1.500,00", txid: "LV3C202612", enviada_em: null, enviada_por: null, paga_em: null, paga_por: null,
  situacao: "atrasado", pix: "000201...", whatsapp_url: "https://wa.me/5511900000000?text=x", qr_svg: "<svg></svg>", extras: [],
};
const carteira = {
  mes: "2026-12", hoje: "2026-12-31", pix: { chave: "00000000-0000-4000-8000-000000000001", recebedor: "Escritório Exemplo", cidade: "Curitiba" },
  cobrancas: [cobranca], extras_futuros: [],
  clientes: [{ cliente_id: 3, cliente: "Padaria Fictícia", whatsapp: "5511900000000", reajuste_pendente: false, aberto_centavos: 150000, atrasado_centavos: 270000, atrasadas: 2, vencido_centavos: 270000, inadimplencia_pontos: 10000,
    cadastro: { valor_centavos: 120000, dia_vencimento: 10, inicio: "2026-01", reajuste: "fixo", indice: null, reajuste_pontos: 500, mes_reajuste: 1, ultimo_reajuste: null, ativo: true } }],
  a_receber_mes_centavos: 150000, recebido_mes_centavos: 0, em_aberto_mes_centavos: 150000, atrasado_centavos: 270000, vencido_centavos: 270000, inadimplencia_pontos: 10000, sem_cadastro: 0,
} as unknown as CarteiraHonorarios;

vi.mock("./components/Acesso", () => ({ useAcesso: () => ({ usuario }) }));
vi.mock("./hooks", () => ({ useAssincrono: (buscar: unknown) => ({ dados: buscar ? carteira : null, erro: null, recarregar: () => {} }) }));

const tela = () => renderToStaticMarkup(<MemoryRouter><Honorarios /></MemoryRouter>).replace(/ /g, " ");

describe("Honorários", () => {
  it("formata centésimos de ponto sem fazer conta de negócio", () => {
    expect([pontos(10000), pontos(4444), pontos(null)]).toEqual(["100,00%", "44,44%", "—"]);
  });
  it("o sócio vê os valores, o Pix, o WhatsApp e cadastra", () => {
    usuario = { papel: "socio" };
    const t = tela();
    expect(t).toContain("R$ 1.500,00");
    expect(t).toContain("R$ 2.700,00");
    expect(t).toContain("Atrasado");
    expect(t).toContain("https://wa.me/5511900000000");
    expect(t).toContain("Marcar pago");
    expect(t).toContain("reajuste de 5,00% em janeiro");
    expect(t).toContain("Editar");
  });
  it("o analista com permissão vê e marca, mas não cadastra", () => {
    usuario = { papel: "analista", ve_honorarios: true };
    const t = tela();
    expect(t).toContain("Marcar pago");
    expect(t).not.toContain("Editar");
    expect(t).not.toContain("Alterar chave Pix");
  });
  it("o analista sem permissão não vê nada", () => {
    usuario = { papel: "analista" };
    expect(tela()).not.toContain("R$");
  });
});
