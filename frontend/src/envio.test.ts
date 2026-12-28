import { describe, expect, it } from "vitest";
import { avisoConvite, situacaoConvite, situacaoPedido } from "./envio";

const base = { status: "enviado", criado_em: "2026-12-01 10:00:00", enviado_em: "2026-12-01 10:05:00" };
const vazio = { enviadas: 0, pendentes: 0, falhas: 0, primeira_em: null };

describe("o que se pode dizer de uma mensagem", () => {
  it("só diz enviado quando saiu", () => {
    expect(situacaoPedido({ ...base, entrega: vazio })).not.toMatch(/enviado/);
    expect(situacaoPedido({ ...base, entrega: vazio })).toMatch(/pronto para enviar/);
    expect(situacaoPedido({ ...base, entrega: { ...vazio, pendentes: 1 } })).toMatch(/na fila, ainda não saiu/);
    expect(situacaoPedido({ ...base, entrega: { ...vazio, pendentes: 1 } })).not.toMatch(/enviado/);
    expect(situacaoPedido({ ...base, entrega: { ...vazio, enviadas: 1, primeira_em: "2026-12-01 10:06:00" } })).toMatch(/^enviado /);
    expect(situacaoPedido({ ...base, status: "rascunho", enviado_em: null })).toMatch(/^criado /);
  });
  it("convite sem enviador não aparece como enviado", () => {
    expect(situacaoConvite("pendente", false).rotulo).toBe("Convite na fila, sem enviador de e-mail");
    expect(situacaoConvite("enviado", true).rotulo).toBe("Convite enviado");
    expect(avisoConvite(false)).toMatch(/não há enviador/);
    expect(avisoConvite(false)).not.toMatch(/a caminho|\benviado\b/);
  });
});
