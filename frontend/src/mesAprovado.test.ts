import { describe, expect, it } from "vitest";
import type { Fechamento, Resumo } from "./api";
import { comoAprovado } from "./components/MesAprovado";

const resumo: Resumo = {
  competencia: "2026-11", receita: 1500, despesa: 600, resultado: 900, margem: 0.6, caixa_entradas: 1500, caixa_saidas: 600, a_receber_vencido: 0, a_pagar_vencido: 50,
  serie: [{ competencia: "2026-10", receita: 10, despesa: 5, resultado: 5 }, { competencia: "2026-11", receita: 1500, despesa: 600, resultado: 900 }],
  qualidade: { sem_categoria: 0, movimentos_nao_conciliados: 0 },
};
const fechamento = (status: string) => ({
  competencia: "2026-11", status,
  metricas: { receita: 1000, despesa: 600, resultado: 400, margem: 0.4, caixa: { entradas: 1000, saidas: 600, saldo: 400 }, a_receber_vencido: { valor: 0, qtd: 0 }, a_pagar_vencido: { valor: 0, qtd: 0 } },
}) as unknown as Fechamento;

describe("início do cliente", () => {
  it("mês revisado mostra o número aprovado, não o que mudou depois", () => {
    const { resumo: r, mudou } = comoAprovado(resumo, [fechamento("revisado")]);
    expect([r.receita, r.resultado, r.margem, r.caixa_entradas, r.a_pagar_vencido, mudou]).toEqual([1000, 400, 0.4, 1000, 0, true]);
    expect(r.serie.map((p) => p.resultado)).toEqual([5, 400]);
  });
  it("avisa quando só as linhas da DRE mudaram, e não avisa por regra antiga", () => {
    const igual = { ...resumo, receita: 1000, resultado: 400, caixa_entradas: 1000 };
    const com = (mudou_depois: Fechamento["mudou_depois"]) => ({ ...fechamento("revisado"), mudou_depois });
    expect(comoAprovado(igual, [fechamento("revisado")]).mudou).toBe(false);
    expect(comoAprovado(igual, [com({ dre: true, caixa: false })]).mudou).toBe(true);
    // caixa gravado antes de a transferência sair das entradas: o servidor sabe que nada mudou
    expect(comoAprovado({ ...igual, caixa_entradas: 900, caixa_saidas: 500 }, [com({ dre: false, caixa: false })]).mudou).toBe(false);
  });
  it("mês sem aprovação continua com os números de agora", () => {
    expect(comoAprovado(resumo, [fechamento("rascunho")])).toEqual({ resumo, mudou: false });
    expect(comoAprovado(resumo, [])).toEqual({ resumo, mudou: false });
  });
});
