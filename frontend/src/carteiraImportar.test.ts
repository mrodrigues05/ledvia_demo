import { describe, expect, it } from "vitest";
import type { LinhaCarteiraImportada, MapeamentoCarteira } from "./api";
import { contarFaltas, csvPendencias, doGrupo, trocarColuna, trocarRegime } from "./carteiraImportar";

const m: MapeamentoCarteira = { colunas: { nome: 1, documento: 3, regime: 8 }, regimes: { imune: "" } };

describe("migração da carteira", () => {
  it("cada campo fica com uma coluna só, e cada coluna com um campo só", () => {
    expect(trocarColuna(m, 2, "fantasia").colunas).toEqual({ nome: 1, documento: 3, regime: 8, fantasia: 2 });
    // o nome passa para a coluna 2: sai da 1
    expect(trocarColuna(m, 2, "nome").colunas).toEqual({ nome: 2, documento: 3, regime: 8 });
    // a coluna 3 passa a ser o código: deixa de ser o documento
    expect(trocarColuna(m, 3, "codigo").colunas).toEqual({ nome: 1, regime: 8, codigo: 3 });
    expect(trocarColuna(m, 8, "").colunas).toEqual({ nome: 1, documento: 3 });
    // não muda o original
    expect(m.colunas).toEqual({ nome: 1, documento: 3, regime: 8 });
  });

  it("nome de regime: escolher, deixar sem regime ou voltar à leitura pelo nome", () => {
    expect(trocarRegime(m, "1", "simples_nacional").regimes).toEqual({ imune: "", 1: "simples_nacional" });
    expect(trocarRegime(m, "imune", null).regimes).toEqual({});
  });

  it("separa as linhas em grupos", () => {
    const l = (acao: LinhaCarteiraImportada["acao"], linha: number): LinhaCarteiraImportada => ({ linha, acao, nome: "", documento: null, regime: null, cliente_id: null, mudancas: [], erros: [], avisos: [], falta: [] });
    const linhas = [l("novo", 2), l("atualizar", 3), l("igual", 4), l("pular", 5), l("erro", 6), l("ignorar", 7)];
    expect(doGrupo(linhas, "existe").map((x) => x.linha)).toEqual([3, 4, 5]);
    expect(doGrupo(linhas, "erro").map((x) => x.linha)).toEqual([6]);
  });

  it("a lista de pendências sai em CSV para o Excel", () => {
    const lista = [
      { cliente_id: 1, nome: "Padaria; Doces Ltda", documento: "90.100.001/0001-09", falta: ["anexo do Simples", "CNAE"] },
      { cliente_id: 2, nome: "Oficina", documento: null, falta: ["CNPJ", "CNAE"] },
    ];
    expect(csvPendencias(lista)).toBe('\uFEFFCliente;CNPJ/CPF;O que falta\r\n"Padaria; Doces Ltda";90.100.001/0001-09;anexo do Simples, CNAE\r\nOficina;;CNPJ, CNAE\r\n');
    expect(contarFaltas(lista)).toEqual([{ item: "anexo do Simples", clientes: 1 }, { item: "CNAE", clientes: 2 }, { item: "CNPJ", clientes: 1 }]);
  });
});
