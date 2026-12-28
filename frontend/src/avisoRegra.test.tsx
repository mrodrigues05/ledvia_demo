import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it } from "vitest";
import type { PacoteRegras, PainelPresumido, RegraVigente } from "./api";
import { AvisosDaConta, SeloRegra } from "./components/AvisoRegra";
import { ContaPresumido } from "./components/Presumido";
import { avisoDaRegra, avisosDasFormulas, definirRegras } from "./validade";

// Aviso da validade das regras ao lado dos valores (docs/regras/regras.json).
const regra = (numero: number, vale_ate: string | null, extra: Partial<RegraVigente> = {}): RegraVigente => ({
  numero, titulo: `Regra ${numero}`, tipo: "lei", situacao: "conferida", vale_ate,
  fontes: [{ nome: "Fórum", url: "https://forum.exemplo/a", tipo: "resumo_de_busca" }, { nome: "Lei", url: "https://exemplo.gov.br/lei", tipo: "oficial" }], ...extra,
});
const HOJE = "2027-01-10";
const pacote = (regras: RegraVigente[], formulas: Record<string, number[]>): PacoteRegras => ({ hoje: HOJE, regras, formulas });
const html = (el: React.ReactElement) => renderToStaticMarkup(el).replace(/\u00a0/g, " ");

afterEach(() => definirRegras(null));

describe("aviso de cada regra", () => {
  it("vale_ate no passado: vencida, com a data", () => {
    const a = avisoDaRegra(regra(19, "2026-12-31", { situacao: "a_confirmar", fontes: [] }), HOJE);
    expect(a).toEqual({ numero: 19, texto: "Regra 19 a confirmar no texto oficial · venceu em 31/12/2026", vencida: true, fonte: null });
  });

  it("dentro do prazo e conferida: nada", () => {
    expect(avisoDaRegra(regra(40, "2027-03-31"), HOJE)).toBeNull();
    expect(avisoDaRegra(regra(40, null), HOJE)).toBeNull();
  });

  it("vence em até 30 dias: avisa, sem dizer que venceu", () => {
    expect(avisoDaRegra(regra(50, "2027-02-09"), HOJE)?.texto).toBe("Regra 50 conferida · vale até 09/02/2027");
    expect(avisoDaRegra(regra(50, "2027-02-10"), HOJE)).toBeNull();
    expect(avisoDaRegra(regra(50, HOJE), HOJE)?.vencida).toBe(false);
  });

  it("lei a confirmar avisa mesmo no prazo; método nosso no prazo, não", () => {
    const a = avisoDaRegra(regra(41, "2027-03-31", { situacao: "a_confirmar" }), HOJE);
    expect(a?.texto).toBe("Regra 41 a confirmar · vale até 31/03/2027");
    expect(a?.fonte?.tipo).toBe("oficial"); // a fonte mais forte primeiro
    expect(avisoDaRegra(regra(49, "2027-03-31", { tipo: "metodo", situacao: "nao_se_aplica" }), HOJE)).toBeNull();
  });

  it("várias fórmulas: sem repetir, vencidas primeiro", () => {
    const p = pacote([regra(19, "2026-12-31"), regra(41, "2027-01-20"), regra(40, "2027-12-31")], { a: [41, 19], b: [19, 40] });
    expect(avisosDasFormulas(p, ["a", "b", "sem_regra"]).map((a) => [a.numero, a.vencida])).toEqual([[19, true], [41, false]]);
    expect(avisosDasFormulas(null, ["a"])).toEqual([]);
  });
});

describe("na tela", () => {
  const DAS = ["simples_das"];

  it("regra vencida: selo no valor e linha na conta com a fonte", () => {
    definirRegras(pacote([regra(19, "2026-12-31", { situacao: "a_confirmar" })], { simples_das: [19] }));
    expect(html(<SeloRegra formulas={DAS} />)).toContain("regra 19 vencida");
    const conta = html(<AvisosDaConta formulas={DAS} />);
    expect(conta).toContain("Regra 19 a confirmar · venceu em 31/12/2026");
    expect(conta).toContain('href="https://exemplo.gov.br/lei"');
    expect(conta).toContain("ver fonte");
  });

  it("dentro do prazo: nada, nem no valor nem na conta", () => {
    definirRegras(pacote([regra(19, "2027-12-31")], { simples_das: [19] }));
    expect(html(<SeloRegra formulas={DAS} />)).toBe("");
    expect(html(<AvisosDaConta formulas={DAS} />)).toBe("");
  });

  it("a confirmar só no ver a conta", () => {
    definirRegras(pacote([regra(19, "2027-12-31", { situacao: "a_confirmar", fontes: [] })], { simples_das: [19] }));
    expect(html(<SeloRegra formulas={DAS} />)).toBe("");
    expect(html(<AvisosDaConta formulas={DAS} />)).toContain("Regra 19 a confirmar no texto oficial · vale até 31/12/2027");
  });

  it("portal do cliente: sem detalhe técnico; vencida vira estimativa em revisão", () => {
    definirRegras(pacote([regra(19, "2026-12-31", { situacao: "a_confirmar" })], { simples_das: [19] }));
    expect(html(<AvisosDaConta formulas={DAS} cliente />)).toBe("");
    const selo = html(<SeloRegra formulas={DAS} cliente />);
    expect(selo).toContain("estimativa, em revisão pelo escritório");
    expect(selo).not.toContain("19");
    definirRegras(pacote([regra(19, "2027-12-31", { situacao: "a_confirmar" })], { simples_das: [19] }));
    expect(html(<SeloRegra formulas={DAS} cliente />)).toBe("");
  });

  it("sem o cadastro (servidor antigo ou demonstração): a tela fica como era", () => {
    expect(html(<SeloRegra formulas={DAS} />)).toBe("");
    expect(html(<AvisosDaConta formulas={DAS} />)).toBe("");
  });

  it("Lucro Presumido: selo no total quando a regra 40 venceu", () => {
    const tri = { base_centavos: 0, imposto_centavos: 0, adicional_centavos: 0, ajuste_centavos: 0, total_centavos: 100 };
    const d: PainelPresumido = {
      opcoes: [], atividades: [{ atividade: "servicos", parte_pontos: 10_000 }], lancado: null,
      estimativa: {
        competencia: "2027-03", trimestre: "1º trimestre de 2027", periodo: "janeiro a março de 2027", completo: true, receita_centavos: 1, outras_receitas_centavos: 0,
        atividades: [], irpj: tri, csll: tri, meses: [], total_centavos: 200, blocos: [], premissas: [], avisos: [],
      },
    };
    definirRegras(pacote([regra(40, "2027-01-09")], { presumido_irpj_csll: [40] }));
    expect(html(<ContaPresumido d={d} />)).toContain("regra 40 vencida");
    expect(html(<ContaPresumido d={d} cliente />)).toContain("estimativa, em revisão pelo escritório");
  });
});

describe("o cadastro de verdade", () => {
  const { regras } = JSON.parse(readFileSync(new URL("../../docs/regras/regras.json", import.meta.url), "utf8")) as { regras: RegraVigente[] };
  const r19 = regras.find((r) => r.numero === 19)!;

  it("a regra 19 (DAS) avisa na conta antes de vencer e ganha o selo no dia seguinte", () => {
    expect(r19.vale_ate).toBeTruthy();
    const dia = (n: number) => new Date(Date.parse(r19.vale_ate!) + n * 86_400_000).toISOString().slice(0, 10);
    expect(avisoDaRegra(r19, dia(0))?.vencida).toBe(false);
    expect(avisoDaRegra(r19, dia(1))?.vencida).toBe(true);
  });
});
