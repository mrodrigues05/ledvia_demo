import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import type { MemoriaPgdas } from "./api";
import { Pgdas } from "./pages/Pgdas";

const memoria = {
  cliente: "Padaria Fictícia", cnpj: null, escritorio: "Escritório Exemplo", aprovado: null, previa: true,
  competencia: "2026-11", anexo: "I", separada: true, receita_interna_centavos: 5000000, receita_externa_centavos: 0, rbt12_centavos: 60000000, meses_base: 12, rba_centavos: null,
  meses: [], folha_12m_centavos: null, por_tributo: [{ tributo: "ICMS", centavos: 100000, fora: false }], das_centavos: 300000, das_estimado_centavos: 300001, das_separado_centavos: 300001, arredondamento_centavos: -1,
  atividades: [{ descricao: "Revenda de mercadorias", marcacoes: ["com substituição tributária de ICMS"], anexo: "I", separacao: "", receita_centavos: 5000000, externo: false, faixa: 3, aliquota_efetiva: 0.061234,
    tributos: [{ tributo: "ICMS", centavos: 0, fora: true }], das_centavos: 300000, conta: "" }],
  campos: [{ grupo: "1. Receita do mês (período de apuração)", campo: "Receita bruta do mês", centavos: 5000000, texto: null, conta: "soma das notas do mês", origem: "notas fiscais" },
    { grupo: "4. Valores que o PGDAS-D calcula (confira)", campo: "Total do DAS", centavos: 300000, texto: null, conta: "soma dos tributos", origem: "motor" }],
  a_conferir: [], nao_separa: ["Receita de filial"], avisos: [],
} as unknown as MemoriaPgdas;

vi.mock("./components/Acesso", () => ({ useAcesso: () => ({ usuario: { papel: "analista" } }) }));
vi.mock("./estado", () => ({ useEstado: () => ({ cliente: { id: 1, nome: "Padaria Fictícia", regime_tributario: "simples_nacional" }, selecao: 1 }) }));
vi.mock("./hooks", () => ({ useAssincrono: (buscar: unknown) => ({ dados: buscar ? memoria : null, erro: null, recarregar: () => {} }) }));

describe("Memória do PGDAS-D", () => {
  it("mês não aprovado é prévia, com a conta de cada campo e o que a Ledvia não separa", () => {
    const t = renderToStaticMarkup(<MemoryRouter><Pgdas /></MemoryRouter>).replace(/ /g, " ");
    expect(t).toContain("PRÉVIA.");
    expect(t).toContain("Ver a conta");
    expect(t).toContain("soma das notas do mês");
    expect(t).toContain("R$ 50.000,00");
    expect(t).toContain("já recolhido");
    expect(t).toContain("6,1234%");
    expect(t).toContain("Receita de filial");
    expect(t).toContain("arredondamento");
  });
});
