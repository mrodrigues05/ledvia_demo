import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import type { Fechamento, Resumo } from "./api";
import { Pagar } from "./pages/Pagar";

const resumo = {
  competencia: "2026-11", receita: 1500, despesa: 600, resultado: 900, margem: 0.6, caixa_entradas: 1500, caixa_saidas: 600, a_receber_vencido: 0, a_pagar_vencido: 7777,
  serie: [], qualidade: { sem_categoria: 0, movimentos_nao_conciliados: 0 },
} as Resumo;
const fechamento = {
  competencia: "2026-11", status: "revisado", mudou_depois: { dre: true, caixa: true },
  metricas: { receita: 1000, despesa: 600, resultado: 400, margem: 0.4, dre: [], caixa: { entradas: 1000, saidas: 600, saldo: 400 }, a_receber_vencido: { valor: 0, qtd: 0 }, a_pagar_vencido: { valor: 50, qtd: 1 } },
} as unknown as Fechamento;
let aprovados: Fechamento[] = [];
let imposto: unknown = null;

vi.mock("./estado", () => ({ useEstado: () => ({ cliente: { id: 1, nome: "Padaria", regime_tributario: "lucro_presumido" } }) }));
vi.mock("./components/Acesso", () => ({ useAcesso: () => ({ usuario: { papel: "cliente" } }) }));
vi.mock("./hooks", () => ({
  // a lista de fechamentos depende de [ehCliente, id]; o resumo, de [id, pronto, ultimo]
  // o imposto do regime (["imposto", id, regime, comp]) vem de `imposto`
  useAssincrono: (buscar: unknown, deps: unknown[]) => ({ dados: !buscar ? null : deps[0] === "imposto" ? imposto : deps.length === 2 ? aprovados : resumo, erro: null, recarregar: () => {} }),
}));

const tela = () => renderToStaticMarkup(<MemoryRouter><Pagar /></MemoryRouter>).replace(/ /g, " ");

describe("tela Pagar do cliente", () => {
  it("mês aprovado que mudou depois: número aprovado e aviso", () => {
    aprovados = [fechamento];
    expect(tela()).toContain("R$ 50,00");
    expect(tela()).not.toContain("7.777");
    expect(tela()).toContain("Entraram mudanças depois da revisão");
  });
  it("mês sem aprovação: número de agora, como prévia", () => {
    aprovados = [];
    expect(tela()).toContain("7.777");
    expect(tela()).toContain("ainda não revisada");
    expect(tela()).not.toContain("Entraram mudanças");
  });
  it("Lucro Presumido: as guias do trimestre já sem as retenções, com a conta", () => {
    aprovados = [];
    imposto = { opcoes: [], atividades: [{ atividade: "servicos", parte_pontos: 10000 }], lancado: null, estimativa: {
      competencia: "2026-11", trimestre: "4º trimestre de 2026", periodo: "outubro a novembro de 2026", completo: false, total_centavos: 500000, a_pagar_centavos: 450000, iss_centavos: null,
      blocos: [{ titulo: "IRPJ", passos: ["IRPJ: R$ 1,00"] }], avisos: [], premissas: [], meses: [], atividades: [], retido: {} } };
    const t = tela();
    expect(t).toContain("Lucro Presumido, 4º trimestre de 2026, estimativa");
    expect(t).toContain("R$ 4.500,00");
    expect(t).toContain("já sem as retenções");
    imposto = null;
  });
});
