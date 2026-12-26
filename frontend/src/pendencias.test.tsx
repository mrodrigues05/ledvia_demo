import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it } from "vitest";
import type { ItemChecklist, ItemFila } from "./api";
import { proximoPasso } from "./components/FilaRevisao";
import { PendenciasAprovacao } from "./components/PendenciasAprovacao";
import { pendenciasSemServidor, resumoPendencias } from "./pendencias";

const item = (titulo: string, automatica: string | null, centavos: number, situacao = "pendente") =>
  ({ titulo, automatica, situacao, descricao: "a fazer", verificacao: automatica ? { ok: false, qtd: 1, centavos, detalhe: "detalhe", link: "/fontes" } : null }) as ItemChecklist;
const semEspacoDuro = (t: string) => t.replace(/\u00a0/g, " ");

describe("pendências antes de aprovar", () => {
  const dre = [{ grupo: "receita_bruta", valor: 0 }, { grupo: "nao_classificado_receita", valor: 60296.32 }];
  const checklist = {
    itens: [
      item("Categorias classificadas na DRE", "plano_contas", 6029632),
      item("Extrato bancário conciliado", "conciliacao", 100000),
      item("Conferir folha", null, 0),
      item("Fechamento revisado", "fechamento_revisado", 0),
      item("Balancete fecha", "contabil", 0, "feito"),
    ],
  };

  it("junta contas sem grupo e checklist, sem somar o mesmo dinheiro duas vezes", () => {
    const p = pendenciasSemServidor(dre, checklist);
    expect(p.itens.map((i) => i.titulo)).toEqual(["Receita sem grupo da DRE", "Extrato bancário conciliado", "Conferir folha"]);
    expect(p.centavos).toBe(6129632);
    expect(semEspacoDuro(resumoPendencias(p))).toBe("Falta resolver 3 itens, R$ 61.296,32 em jogo");
    // sem conta sem grupo, o item do checklist aparece
    expect(pendenciasSemServidor([], checklist).itens[0].titulo).toBe("Categorias classificadas na DRE");
    expect(pendenciasSemServidor([{ grupo: "receita_bruta", valor: 10 }], null)).toEqual({ itens: [], centavos: 0 });
  });

  it("mostra cada item com o valor, o caminho e a confirmação desmarcada", () => {
    const html = (d: typeof dre) => semEspacoDuro(renderToStaticMarkup(<MemoryRouter><PendenciasAprovacao p={pendenciasSemServidor(d, null)} confirmado={false} aoConfirmar={() => undefined} /></MemoryRouter>));
    expect(html(dre)).toContain("R$ 60.296,32");
    expect(html(dre)).toContain('href="/plano-contas"');
    expect(html(dre)).toContain('type="checkbox"');
    expect(html(dre)).not.toContain("checked");
    expect(html([])).not.toContain("checkbox");
  });

  it("a fila diz o valor sem grupo e o mês sem dados", () => {
    const i: ItemFila = { cliente_id: 1, cliente: "Studio Lume", status: "rascunho", gerado_por: "regras", gerado_em: null, revisado_por: null, numeros_sem_origem: 0, alertas: 0, alertas_altos: 0, edicoes: 0 };
    expect(proximoPasso(i)).toBe("Conferir e aprovar");
    expect(semEspacoDuro(proximoPasso({ ...i, sem_grupo: 60296.32 }))).toBe("Dar grupo a R$ 60.296,32");
    expect(proximoPasso({ ...i, status: "sem_fechamento", sem_lancamento: true })).toBe("Falta receber os dados do mês");
    expect(proximoPasso({ ...i, status: "sem_fechamento" })).toBe("Gerar o fechamento");
  });
});
