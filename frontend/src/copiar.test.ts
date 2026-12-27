import { describe, expect, it } from "vitest";
import type { Cliente, Fechamento } from "./api";
import { textoResumo } from "./pages/Fechamento";

const f = (status: string) => ({
  competencia: "2026-11", status,
  metricas: { dre: [], resultado: 400, margem: 0.4, caixa: { entradas: 1000, saidas: 600, saldo: 400 }, a_receber_vencido: { valor: 10, qtd: 1 }, a_pagar_vencido: { valor: 0, qtd: 0 } },
  explicacao: { resumo_executivo: "", destaques: [], alertas: [], perguntas_para_o_cliente: [], pendencias: [] },
}) as unknown as Fechamento;
const cliente = { nome: "Padaria" } as Cliente;

describe("texto copiado do fechamento", () => {
  it("diz que é prévia só enquanto o mês não foi aprovado", () => {
    expect(textoResumo(f("rascunho"), cliente).split("\n")[1]).toContain("Prévia, ainda não revisada");
    expect(textoResumo(f("revisado"), cliente)).not.toContain("Prévia");
  });
  it("um título no singular", () => expect(textoResumo(f("revisado"), cliente)).toContain("(1 título)"));
});
