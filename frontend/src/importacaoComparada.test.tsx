import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Comparacao } from "./components/ImportarPlanilha";

const html = (c: Parameters<typeof Comparacao>[0]["c"], depois = false) => renderToStaticMarkup(<Comparacao c={c} depois={depois} />).replace(/<[^>]+>/g, "").replace(/\u00a0/g, " ");

describe("o que a planilha faz com a base", () => {
  it("reenvio igual: nada é novo e diz que nada muda", () => {
    const t = html({ novas: 0, iguais: 6, mudaram: 0, saem: 0, lista: [] });
    expect(t).toContain("0 linhas novas, 6 já estavam na base, 0 mudaram de valor: gravar não muda nada.");
  });
  it("um valor corrigido: 1 mudou, com antes → depois", () => {
    const t = html({ novas: 0, iguais: 80, mudaram: 1, saem: 0, lista: [{ data: "2026-11-14", descricao: "Conta de energia", antes: 7640.9, depois: 1940.9 }] }, true);
    expect(t).toContain("0 linhas novas, 80 já estavam na base, 1 mudou de valor");
    expect(t).toContain("Conta de energia · 14/11/2026: R$ 7.640,90 → R$ 1.940,90");
    expect(t).not.toContain("nada mudou");
  });
  it("linha que sumiu do arquivo aparece como saída", () => {
    expect(html({ novas: 0, iguais: 80, mudaram: 0, saem: 1, lista: [] })).toContain("1 sai (não está mais no arquivo)");
  });
});
