import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it } from "vitest";
import type { PacoteRegras, PainelPresumido, RegraVigente } from "./api";
import { AvisosDaConta, SeloRegra } from "./components/AvisoRegra";
import { ContaPresumido, trimestreDe } from "./components/Presumido";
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
    expect(a).toEqual({ numero: 19, texto: "Regra 19 a confirmar no texto oficial · venceu em 31/12/2026", vencida: true, fora: false, fonte: null });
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
    const tri = { base_centavos: 0, imposto_centavos: 0, adicional_centavos: 0, ajuste_centavos: 0, total_centavos: 100, retido_centavos: 0, a_pagar_centavos: 100 };
    const d: PainelPresumido = {
      opcoes: [], atividades: [{ atividade: "servicos", parte_pontos: 10_000 }], lancado: null,
      estimativa: {
        competencia: "2027-03", trimestre: "1º trimestre de 2027", periodo: "janeiro a março de 2027", completo: true, receita_centavos: 1, outras_receitas_centavos: 0,
        atividades: [], irpj: tri, csll: tri, meses: [], total_centavos: 200, retido: { irpj_centavos: 0, csll_centavos: 0, pis_cofins_centavos: 0, iss_centavos: 0 }, iss_centavos: null, a_pagar_centavos: 200, blocos: [], premissas: [], avisos: [],
      },
    };
    definirRegras(pacote([regra(40, "2027-01-09")], { presumido_irpj_csll: [40] }));
    expect(html(<ContaPresumido d={d} />)).toContain("regra 40 vencida");
    expect(html(<ContaPresumido d={d} cliente />)).toContain("estimativa, em revisão pelo escritório");
  });
});

describe("selo pelo caso: competência do valor e resultado do motor", () => {
  const DAS = ["simples_das"];
  const FEV = "2027-02-10"; // hoje, depois do vale_ate de 31/01/2027
  const com = (hoje: string, regras: RegraVigente[], por_resultado?: Record<string, string>): PacoteRegras => ({ hoje, regras, formulas: { simples_das: [19, 44] }, por_resultado });
  const r19 = regra(19, "2027-01-31", { situacao: "a_confirmar" });
  const r44 = regra(44, "2027-01-31", { situacao: "a_confirmar" });
  const SEXTA = { 19: "a 6ª faixa (2027 e 2028) e a indústria (Anexo II) de 2027 em diante" };

  it("competência de 2026 com hoje em 2027: sem selo, e a conta diz que a regra cobre o mês", () => {
    definirRegras(com(FEV, [r19]));
    expect(html(<SeloRegra formulas={DAS} competencia="2026-12" />)).toBe("");
    expect(html(<SeloRegra formulas={DAS} competencia="2026-12" cliente />)).toBe("");
    expect(html(<AvisosDaConta formulas={DAS} competencia="2026-12" />)).toContain("Regra 19 a confirmar · venceu em 31/01/2027, mas cobre 12/2026");
  });

  it("competência de 2027 com a regra vencida: selo; janeiro também, porque o DAS dele é apurado em fevereiro", () => {
    definirRegras(com(FEV, [r19]));
    expect(html(<SeloRegra formulas={DAS} competencia="2027-02" />)).toContain("regra 19 vencida");
    expect(html(<SeloRegra formulas={DAS} competencia="2027-01" />)).toContain("regra 19 vencida");
    expect(html(<SeloRegra formulas={DAS} competencia="2027-01" cliente />)).toContain("estimativa, em revisão pelo escritório");
  });

  it("hoje dentro do prazo, mas a competência começa depois do vale_ate: selo de fora da validade", () => {
    definirRegras(com("2027-01-10", [r19]));
    expect(html(<SeloRegra formulas={DAS} competencia="2027-01" />)).toBe("");
    expect(html(<SeloRegra formulas={DAS} competencia="2027-03" />)).toContain("regra 19 fora da validade");
    expect(html(<AvisosDaConta formulas={DAS} competencia="2027-03" />)).toContain("vale até 31/01/2027, não cobre 03/2027");
  });

  it("período: coberto se termina antes do vale_ate; trimestre do Presumido", () => {
    expect(trimestreDe("2027-02")).toEqual({ de: "2027-01", ate: "2027-03" });
    expect(trimestreDe("2026-12")).toEqual({ de: "2026-10", ate: "2026-12" });
    const r40 = regra(40, "2027-03-31");
    expect(avisoDaRegra(r40, "2027-04-05", trimestreDe("2027-02"))?.vencida).toBe(true);
    expect(avisoDaRegra(r40, "2027-04-05", trimestreDe("2026-12"))).toBeNull();
    expect(avisoDaRegra(r40, "2027-03-20", { de: "2026-04", ate: "2027-03" })?.texto).toBe("Regra 40 conferida · vale até 31/03/2027");
    expect(avisoDaRegra(r40, "2027-03-20", { de: "2026-03", ate: "2027-02" })).toBeNull();
  });

  it("regra 19 por resultado: 6ª faixa tem selo, faixa 1 não; a 44, que muda para todos, segue para todos", () => {
    definirRegras(com(FEV, [r19], SEXTA));
    expect(html(<SeloRegra formulas={DAS} competencia="2027-01" afetadas={[19]} />)).toContain("regra 19 vencida");
    expect(html(<SeloRegra formulas={DAS} competencia="2027-01" afetadas={[]} />)).toBe("");
    expect(html(<SeloRegra formulas={DAS} competencia="2027-01" afetadas={[]} cliente />)).toBe("");
    expect(html(<AvisosDaConta formulas={DAS} competencia="2027-01" afetadas={[]} />)).toContain("venceu em 31/01/2027, mas só muda para a 6ª faixa");
    // tela que não sabe o resultado: vale para todos
    expect(html(<SeloRegra formulas={DAS} competencia="2027-01" />)).toContain("regra 19 vencida");
    definirRegras(com(FEV, [r19, r44], SEXTA));
    expect(html(<SeloRegra formulas={DAS} competencia="2027-01" afetadas={[]} />)).toContain("regra 44 vencida");
  });

  it("portal do cliente: 6ª faixa de 2027 vira estimativa em revisão; faixa 1 e competência de 2026 ficam limpas", () => {
    definirRegras(com(FEV, [r19], SEXTA));
    const selo = html(<SeloRegra formulas={DAS} competencia="2027-01" afetadas={[19]} cliente />);
    expect(selo).toContain("estimativa, em revisão pelo escritório");
    expect(selo).not.toContain("19");
    expect(html(<SeloRegra formulas={DAS} competencia="2027-01" afetadas={[]} cliente />)).toBe("");
    expect(html(<SeloRegra formulas={DAS} competencia="2026-12" afetadas={[19]} cliente />)).toBe("");
    expect(html(<AvisosDaConta formulas={DAS} competencia="2027-01" afetadas={[19]} cliente />)).toBe("");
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
