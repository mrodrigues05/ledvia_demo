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
let cobrancas: unknown = null;

vi.mock("./estado", () => ({ useEstado: () => ({ cliente: { id: 1, nome: "Padaria", regime_tributario: "lucro_presumido" } }) }));
vi.mock("./components/Acesso", () => ({ useAcesso: () => ({ usuario: { papel: "cliente" } }) }));
vi.mock("./hooks", () => ({
  // a lista de fechamentos depende de [ehCliente, id]; o resumo, de [id, pronto, ultimo]
  // o imposto do regime (["imposto", id, regime, comp]) vem de `imposto`
  // as cobranças de honorários dependem só de [id] (número)
  useAssincrono: (buscar: unknown, deps: unknown[]) => ({
    dados: !buscar ? null : deps[0] === "imposto" ? imposto : deps.length === 2 ? aprovados : deps.length === 1 && typeof deps[0] === "number" ? cobrancas : resumo,
    erro: null,
    recarregar: () => {},
  }),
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
  it("honorários do escritório: a cobrança em aberto abre o Pix; a paga só informa", () => {
    aprovados = [];
    const base = { cliente_id: 1, cliente: "Padaria", mensal_centavos: 120000, extras_centavos: 0, conta: "", txid: "LV1C202612", enviada_em: null, enviada_por: null, paga_por: null, whatsapp_url: null, extras: [] };
    cobrancas = [
      { ...base, id: 2, competencia: "2026-12", vencimento: "2026-12-10", valor_centavos: 150000, paga_em: null, situacao: "atrasado", pix: "000201...6304ABCD", qr_svg: "<svg></svg>" },
      { ...base, id: 1, competencia: "2026-11", vencimento: "2026-11-10", valor_centavos: 120000, paga_em: "2026-11-09 10:00:00", situacao: "pago", pix: null, qr_svg: null },
    ];
    const t = tela();
    expect(t).toContain("Honorários do escritório");
    expect(t).toContain("R$ 1.500,00");
    expect(t).toContain("em atraso · toque para pagar com Pix");
    expect(t).toContain("R$ 1.200,00");
    expect(t).toContain("paga");
    expect(t).not.toContain("Marcar pago");
    cobrancas = null;
  });
});
