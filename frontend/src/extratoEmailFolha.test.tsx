import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import type { EmailEntrada, FolhaImportada, MensagemEmail, PreviaFolha, TotaisFolha } from "./api";
import { ExtratoPorEmail, enderecoDoCliente } from "./components/ExtratoPorEmail";
import { PreviaDaFolha, ResumoFolha, contaFatorR } from "./components/ResumoFolha";

// dados fictícios
let estado: unknown = null;
vi.mock("./hooks", () => ({ useAssincrono: () => ({ dados: estado, erro: null, carregando: false, recarregar: () => {} }) }));

const anexo = (nome: string, situacao: MensagemEmail["anexos"][number]["situacao"], motivo: string | null = null) => ({
  nome, tipo: null, tamanho: 10, situacao, motivo, ingestao_id: null, importacao_id: null, checklist_item_id: null,
});
const msg = (id: number, situacao: MensagemEmail["situacao"], anexos: MensagemEmail["anexos"], remetente = "dona@padaria.exemplo"): MensagemEmail => ({
  id, remetente, assunto: "Extrato de novembro", situacao, motivo: situacao === "quarentena" ? "remetente desconhecido (dona@padaria.exemplo): o escritório aprova antes de importar" : null,
  anexos, recebida_em: "2026-12-01 12:00:00", decidida_por: null, decidida_em: null,
});
const email = (e: Partial<EmailEntrada> = {}): EmailEntrada => ({
  ligado: true, dominio_configurado: true, endereco: "extrato+0123456789abcdef0123456789abcdef01234567@entrada.exemplo",
  parte_local: "extrato+0123456789abcdef0123456789abcdef01234567", remetentes: [], mensagens: [],
  limites: { anexo_mb: 10, anexos: 10, tipos: ["OFX", "CSV", "XLSX", "PDF"] }, ...e,
});

describe("extrato por e-mail", () => {
  it("mostra o endereço com copiar e trocar; sem provedor, avisa", () => {
    estado = email();
    const t = renderToStaticMarkup(<ExtratoPorEmail clienteId={1} />);
    expect(t).toContain("extrato+0123456789abcdef0123456789abcdef01234567@entrada.exemplo");
    expect(t).toContain("Copiar");
    expect(t).toContain("Trocar endereço");
    expect(t).toContain("Até 10 anexos de 10 MB cada: OFX, CSV, XLSX, PDF");
    expect(t).not.toContain("não está ligada");
    estado = email({ ligado: false, dominio_configurado: false, endereco: null });
    const d = renderToStaticMarkup(<ExtratoPorEmail clienteId={1} />);
    expect(d).toContain("ainda não está ligada");
    expect(enderecoDoCliente(estado as EmailEntrada)).toBe("extrato+0123456789abcdef0123456789abcdef01234567@…");
  });
  it("quarentena pede decisão; o que chegou mostra o destino de cada anexo", () => {
    estado = email({
      mensagens: [
        msg(2, "quarentena", [anexo("novembro.csv", "aguardando")]),
        msg(1, "importada", [anexo("extrato.ofx", "importado", "12 registros novos, 0 já conhecidos"), anexo("extrato.pdf", "pendencia"), anexo("../../etc/x.ofx", "recusado", "nome de arquivo com caminho")], "socia@escritorio.exemplo"),
      ],
    });
    const t = renderToStaticMarkup(<ExtratoPorEmail clienteId={1} />);
    expect(t).toContain("Em quarentena (1)");
    expect(t).toContain("Aprovar e importar");
    expect(t).toContain("Sempre aceitar deste remetente");
    expect(t).toContain("remetente desconhecido");
    expect(t).toContain("Importado");
    expect(t).toContain("PDF: pendência no checklist");
    expect(t).toContain("nome de arquivo com caminho");
  });
});

const totais: TotaisFolha = {
  proventos: 550_000, inss_empregado: 47_500, irrf: 4_520, outros_descontos: 30_000, liquido: 467_980,
  inss_empresa: 110_000, fgts: 44_000, provisao_ferias: null, provisao_13: null, folha_fator_r: 704_000,
};
const titulo = (chave: string, centavos: number, categoria = "Salários e ordenados") => ({
  chave, descricao: `Folha novembro/2026: ${chave}`, categoria, contraparte: "Funcionários (folha)", centavos, data_competencia: "2026-11-30",
  vencimento: "2026-12-05", debito: `4.2 Despesas operacionais › ${categoria}`, credito: "2.1.1.01 Fornecedores e contas a pagar", conta: "valor do arquivo", regra: "5º dia útil do mês seguinte",
});
const previa = (p: Partial<PreviaFolha> = {}): PreviaFolha => ({
  arquivo_id: 7, nome: "folha-novembro.csv", competencia: "2026-11", competencia_no_arquivo: "2026-11",
  mapeamento: { aba: "Folha", formato: "colunas", cabecalho: 1, colunas: { funcionario: 0, proventos: 1 } }, cabecalho: ["Funcionário", "Total de proventos"],
  estrutura: "regras", funcionarios: [{ nome: "Ana Fictícia", local: "linha 3", valores: {} }], total_do_arquivo: null, descartes: [],
  conferencias: [{ ok: true, texto: "Proventos (salário bruto): soma das linhas R$ 5.500,00 = total do arquivo" }],
  totais, titulos: [titulo("liquido", 467_980), titulo("fgts", 44_000, "FGTS sobre a folha")], total_titulos: 511_980, avisos: [], pode_lancar: true, ja_lancada: null, ...p,
});
const nada = () => {};

describe("resumo da folha", () => {
  it("prévia marcada, títulos com débito, crédito e vencimento, total do motor", () => {
    const t = renderToStaticMarkup(<PreviaDaFolha p={previa()} ocupado={false} aoTrocar={nada} aoLancar={nada} />);
    expect(t).toContain("Prévia");
    expect(t).toContain("4.2 Despesas operacionais › Salários e ordenados");
    expect(t).toContain("2.1.1.01 Fornecedores e contas a pagar");
    expect(t).toContain("05/12/2026");
    expect(t).toContain("R$ 5.119,80");
    expect(t).toContain("Lançar folha de nov/2026");
    expect(t).toContain("Trocar coluna de um campo");
    expect(contaFatorR(totais)).toBe("proventos R$ 5.500,00 + INSS da empresa R$ 1.100,00 + FGTS R$ 440,00 = R$ 7.040,00");
  });
  it("folha que não fecha não lança e mostra a diferença", () => {
    const p = previa({ pode_lancar: false, titulos: [], totais: null, conferencias: [{ ok: false, texto: "Proventos (salário bruto): soma das linhas R$ 5.500,00 ≠ total do arquivo R$ 5.600,00 (diferença -R$ 100,00)" }], avisos: ["O arquivo diz outubro/2026, e a folha vai entrar em novembro/2026: confira o mês antes de lançar."] });
    const t = renderToStaticMarkup(<PreviaDaFolha p={p} ocupado={false} aoTrocar={nada} aoLancar={nada} />);
    expect(t).toMatch(/<button[^>]*disabled=""[^>]*>Lançar folha/);
    expect(t).toContain("≠ total do arquivo");
    expect(t).toContain("confira o mês");
  });
  it("histórico das folhas lançadas", () => {
    const f: FolhaImportada = { id: 1, competencia: "2026-11", nome: "folha-novembro.csv", funcionarios: 2, totais, titulos: [], ingestao_id: 3, gravada_por: "socia@escritorio.exemplo", gravada_em: "2026-12-02 10:00:00" };
    estado = [f];
    const t = renderToStaticMarkup(<ResumoFolha clienteId={1} />);
    expect(t).toContain("folha-novembro.csv");
    expect(t).toContain("R$ 7.040,00");
    expect(t).toContain("Ler prévia");
  });
});
