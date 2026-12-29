import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it } from "vitest";
import type { RegraAfetados } from "./api";
import { Regra } from "./pages/Afetados";

const limpo = (t: string) => t.replace(/\u00a0/g, " ");
const html = (n: React.ReactNode) => limpo(renderToStaticMarkup(<MemoryRouter>{n}</MemoryRouter>));
const efeito = { motivo: null, passos_com: ["DAS estimado = R$ 1.200,00"], passos_sem: ["DAS estimado = R$ 1.000,00"] };

const janela: RegraAfetados = {
  regra: 19,
  caso: "janela_12m",
  titulo: "RBT12 de 2027: os 12 meses param um mês antes",
  mudanca: "De 01/2027 em diante, o RBT12 para no mês anterior.",
  soma_centavos: 15000,
  nao_calculados: 1,
  afetados: [
    { cliente_id: 1, nome: "Padaria", efeito: { ...efeito, caso: "janela_12m", calculada: true, com_centavos: 120000, sem_centavos: 100000, diferenca_centavos: 20000, conta: ["Diferença = R$ 1.200,00 − R$ 1.000,00 = +R$ 200,00."] } },
    { cliente_id: 2, nome: "Studio", efeito: { ...efeito, caso: "janela_12m", calculada: true, com_centavos: 95000, sem_centavos: 100000, diferenca_centavos: -5000, conta: [] } },
    { cliente_id: 3, nome: "Traço", efeito: { caso: "janela_12m", calculada: false, com_centavos: null, sem_centavos: null, diferenca_centavos: null, conta: ["Conta de hoje"], motivo: "O motor só tem a tabela de 2026.", passos_com: [], passos_sem: [] } },
  ],
};

describe("quem é afetado", () => {
  it("mostra a diferença do motor, com e sem a mudança, e a conta", () => {
    const h = html(<Regra r={janela} />);
    expect(h).toContain("Regra 19 · RBT12 de 2027");
    expect(h).toContain("3 clientes afetados · soma +R$ 150,00");
    expect(h).toContain("+R$ 200,00");
    expect(h).toContain("−R$ 50,00");
    expect(h).toContain("Sem a mudança R$ 1.000,00 · com a mudança R$ 1.200,00");
    expect(h).toContain("Diferença = R$ 1.200,00 − R$ 1.000,00 = +R$ 200,00.");
    expect(h).toContain("Conta completa, com e sem a mudança");
  });

  it("sem o outro lado, diz afetado, diferença não calculada e por quê", () => {
    const h = html(<Regra r={janela} />);
    expect(h).toContain("diferença não calculada");
    expect(h).toContain("Por que não calculada:</strong> O motor só tem a tabela de 2026.");
  });

  it("sem cliente alcançado, diz isso e não soma", () => {
    const h = html(<Regra r={{ ...janela, afetados: [], soma_centavos: 0, nao_calculados: 0 }} />);
    expect(h).toContain("Nenhum cliente da carteira é afetado.");
    expect(h).toContain("0 clientes afetados");
    expect(h).not.toContain("soma");
  });
});
