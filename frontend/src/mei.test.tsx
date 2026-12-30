import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { EstimativaMei } from "./api";
import { ContaMei } from "./components/Mei";
import { regimeDe } from "./components/ImpostoRegime";

const e: EstimativaMei = {
  competencia: "2026-11", atividade: "servicos", rotulo: "Serviços", inss_centavos: 8_105, icms_centavos: 0, iss_centavos: 500, cbs_ibs_centavos: 0, das_centavos: 8_605,
  salario_minimo_centavos: 162_100, vencimento: "2026-12-20", receita_ano_centavos: 4_150_000, limite_centavos: 4_050_000, meses_no_limite: 6,
  situacao: "ate20", excesso_centavos: 100_000, das_excesso_centavos: 6_000, projecao_ano_centavos: 4_500_000,
  dasn: { ano: 2026, prazo: "2027-05-31", receita_centavos: 4_150_000, das_do_ano_centavos: 51_630, multa_um_mes_centavos: 5_000 },
  blocos: [{ titulo: "DAS-MEI do mês", passos: ["INSS: 5% do salário mínimo de R$ 1.621,00 = R$ 81,05."] }], avisos: ["Passou do limite do MEI em até 20%"], premissas: ["Estimativa"],
};
const html = (x: EstimativaMei) => renderToStaticMarkup(<ContaMei e={x} />).replace(/\u00a0/g, " ");

describe("MEI na tela de impostos", () => {
  it("DAS fixo, limite proporcional, excesso e DASN", () => {
    const t = html(e);
    expect(t).toContain("R$ 86,05");
    expect(t).toContain("vence em 20/12/2026");
    expect(t).toContain("6 meses desde a abertura");
    expect(t).toContain("passou até 20%");
    expect(t).toContain("R$ 60,00");
    expect(t).toContain("até 31/05/2027");
    expect(t).toContain("Ver a conta");
    expect(t).toContain("regime-limite-ate20");
  });
  it("o regime do cadastro escolhe a conta", () => {
    expect(regimeDe(null)).toBe("simples");
    expect(regimeDe("simples_nacional")).toBe("simples");
    expect(regimeDe("lucro_presumido")).toBe("presumido");
    expect(regimeDe("mei")).toBe("mei");
    expect(regimeDe("lucro_real")).toBe("outro");
  });
});
