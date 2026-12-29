import { describe, expect, it } from "vitest";
import { faltaCurta, faltaNoCadastro, textoEfeito } from "./cadastro";

const sp = (l: string[]) => l.map((t) => t.replace(/\u00a0/g, " "));

describe("edição do cadastro", () => {
  it("convida só para o que falta", () => {
    expect(faltaNoCadastro({ cnpj: null, regime_tributario: null })).toBe("Informe o regime para ver a decisão de março e o CNPJ para separar venda de compra nas notas");
    expect(faltaCurta({ cnpj: null, regime_tributario: null })).toBe("Informar regime e CNPJ");
    expect(faltaNoCadastro({ cnpj: "12ABC34501DE35", regime_tributario: null })).toBe("Informe o regime para ver a decisão de março");
    expect(faltaNoCadastro({ cnpj: null, regime_tributario: "mei" })).toBe("Informe o CNPJ para separar venda de compra nas notas");
    expect(faltaNoCadastro({ cnpj: "12ABC34501DE35", regime_tributario: "mei" })).toBe("");
  });

  it("regime com meses aprovados", () => {
    const f = textoEfeito({ muda_regime: true, meses_aprovados: ["2026-08", "2026-09", "2026-10", "2026-11"], notas: null });
    expect(f).toHaveLength(1);
    expect(f[0]).toContain("Já aprovado: 4 meses, de ago/2026 a nov/2026. O fechamento aprovado não muda");
    expect(f[0]).toContain("a estimativa do DAS e o checklist, que não ficam guardados nele, passam a usar");
  });

  it("data de abertura com meses aprovados", () => {
    const f = textoEfeito({ muda_regime: false, muda_abertura: true, meses_aprovados: ["2026-10"], notas: null });
    expect(f).toEqual(["Já aprovado: out/2026. O fechamento aprovado não muda, mas a estimativa do DAS e a comparação de regimes, que não ficam guardados nele, passam a usar o cadastro novo. Para refazer o fechamento, reabra o mês e gere de novo."]);
  });

  it("regime e CNPJ juntos: enumera sem repetir o e", () => {
    const notas = { lidas: 1, mudam: 1, de_outras_antes: 0, de_outras_depois: 0, vendas_antes_centavos: 0, vendas_depois_centavos: 100, meses: ["2026-10"] };
    expect(textoEfeito({ muda_regime: true, meses_aprovados: ["2026-10"], notas })[1]).toContain("mas a estimativa do DAS, o checklist e a tela de notas, que não ficam guardados nele, passam a usar");
  });

  it("CNPJ que tira notas da conta", () => {
    const notas = { lidas: 40, mudam: 38, de_outras_antes: 0, de_outras_depois: 38, vendas_antes_centavos: 1234567, vendas_depois_centavos: 0, meses: ["2026-10", "2026-11"] };
    const f = sp(textoEfeito({ muda_regime: false, meses_aprovados: ["2026-10"], notas }));
    expect(f[0]).toBe("Este CNPJ muda 38 notas fiscais já lidas (out/2026 e nov/2026). As vendas pelas notas passam de R$ 12.345,67 para R$ 0,00.");
    expect(f[1]).toContain("não aparece em 38 de 40 notas lidas");
    expect(f[2]).toContain("Já aprovado: out/2026.");
    expect(f[2]).toContain("a tela de notas, que não fica guardada nele, passa a usar");
    // notas que já eram de outra empresa não viram alarme
    expect(textoEfeito({ muda_regime: false, meses_aprovados: [], notas: { ...notas, de_outras_antes: 38 } })).toHaveLength(2);
  });
});
