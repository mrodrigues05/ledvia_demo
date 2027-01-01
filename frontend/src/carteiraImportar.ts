// Migração da carteira (L9): o que a tela faz com a prévia do servidor, sem conta nenhuma.
import type { AcaoCarteira, CampoCarteira, LinhaCarteiraImportada, MapeamentoCarteira, PendenciaCadastro, RegimeChave } from "./api";

export const ROTULO_REGIME: Record<RegimeChave, string> = {
  simples_nacional: "Simples Nacional",
  lucro_presumido: "Lucro Presumido",
  lucro_real: "Lucro Real",
  mei: "MEI",
};

/** A coluna `indice` passa a ser `campo` (ou nenhum). Cada campo fica com uma coluna só. */
export function trocarColuna(m: MapeamentoCarteira, indice: number, campo: CampoCarteira | ""): MapeamentoCarteira {
  const colunas = Object.fromEntries(Object.entries(m.colunas).filter(([c, i]) => i !== indice && c !== campo)) as MapeamentoCarteira["colunas"];
  if (campo) colunas[campo] = indice;
  return { ...m, colunas };
}

/** O nome de regime do arquivo passa a valer `regime`; "" = entra sem regime; null = volta à leitura pelo nome. */
export function trocarRegime(m: MapeamentoCarteira, chave: string, regime: RegimeChave | "" | null): MapeamentoCarteira {
  const regimes = { ...m.regimes };
  if (regime === null) delete regimes[chave];
  else regimes[chave] = regime;
  return { ...m, regimes };
}

export type Grupo = "novo" | "existe" | "erro" | "ignorar";
export const GRUPOS: { grupo: Grupo; rotulo: string; acoes: AcaoCarteira[] }[] = [
  { grupo: "novo", rotulo: "Entram", acoes: ["novo"] },
  { grupo: "existe", rotulo: "Já existem", acoes: ["atualizar", "igual", "pular"] },
  { grupo: "erro", rotulo: "Com erro", acoes: ["erro"] },
  { grupo: "ignorar", rotulo: "Ignoradas", acoes: ["ignorar"] },
];

export function doGrupo(linhas: LinhaCarteiraImportada[], g: Grupo): LinhaCarteiraImportada[] {
  const acoes = GRUPOS.find((x) => x.grupo === g)?.acoes ?? [];
  return linhas.filter((l) => acoes.includes(l.acao));
}

/** A lista de pendências em CSV (ponto e vírgula, com BOM para o Excel abrir os acentos). */
export function csvPendencias(lista: PendenciaCadastro[]): string {
  const campo = (t: string) => (/[;"\n]/.test(t) ? `"${t.replace(/"/g, '""')}"` : t);
  const linhas = lista.map((p) => [p.nome, p.documento ?? "", p.falta.join(", ")].map(campo).join(";"));
  return `\uFEFFCliente;CNPJ/CPF;O que falta\r\n${linhas.join("\r\n")}\r\n`;
}

/** Quantos clientes por item que falta, na ordem em que aparecem. */
export function contarFaltas(lista: PendenciaCadastro[]): { item: string; clientes: number }[] {
  const n = new Map<string, number>();
  for (const p of lista) for (const f of p.falta) n.set(f, (n.get(f) ?? 0) + 1);
  return [...n].map(([item, clientes]) => ({ item, clientes }));
}
