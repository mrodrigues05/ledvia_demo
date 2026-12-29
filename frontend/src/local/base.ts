// A "base" da versão no navegador: uma lista de empresas, cada uma com o seu
// livro (lançamentos + classificação), os fechamentos gerados e o registro de
// como a planilha foi lida. Fica em memória e, quando o navegador deixa, no
// armazenamento local (para sobreviver a um recarregar da página).

import type { Verificacao } from "../api";
import type { InformadoRegimes, ParteAtividade } from "../api";
import type { Explicacao } from "./ia";
import { chamar, definirAoReiniciar } from "./motor";

export interface Lancamento {
  id: number;
  tipo: "receita" | "despesa";
  data_competencia: string;
  data_vencimento?: string | null;
  data_pagamento?: string | null;
  centavos: number;
  centavos_pagos?: number | null;
  status: string;
  descricao?: string | null;
  categoria?: string | null;
  contraparte?: string | null;
  fonte: string;
  local?: string | null;
  bruto?: unknown;
}

export interface Livro {
  empresa: { nome: string; regime_tributario?: string | null; anexo_simples?: string | null; fator_r?: boolean; atividades_presumido?: ParteAtividade[]; comparacao_regimes?: InformadoRegimes; atividade_mei?: string; data_abertura?: string | null };
  lancamentos: Lancamento[];
  grupos: Record<string, string>;
  /** O mesmo por tipo ("receita" | "despesa"): "Juros" recebidos e pagos são contas diferentes. Vale antes de `grupos`. */
  grupos_do_tipo?: Record<string, Record<string, string>>;
  saldo_inicial?: number | null;
  orcamentos: Record<string, Record<string, number>>;
  revisados: Record<string, Record<string, number>>;
}

export interface FechamentoLocal {
  id: number;
  competencia: string;
  gerado_por: string;
  gerado_em: string;
  metricas: Record<string, unknown>;
  explicacao: Explicacao;
  verificacao: Verificacao;
  status: "rascunho" | "revisado";
  revisado_por: string | null;
  revisado_em: string | null;
  nota_revisao: string | null;
}

export interface EdicaoLocal {
  id: number;
  usuario_nome: string;
  editado_em: string;
  explicacao_antes: Explicacao;
  explicacao_depois: Explicacao;
  verificacao: Verificacao;
}

/** Como a planilha foi lida: o que a IA propôs, o que o código fez, o que ficou de fora. */
export interface RegistroLeitura {
  arquivo: string;
  em: string;
  por: "ia" | "regras";
  mapeamento: unknown;
  observacoes: string[];
  percorridas: number;
  lidas: number;
  descartes: { local: string; motivo: string; conteudo: string }[];
  classes: { chave: string; rotulo: string; categoria: string; grupo: string; tipo: string; qtd: number; total: number; por: "ia" | "regras" | "contador" }[];
  /** Contas de mesmo nome com um grupo em cada lado, como a leitura sugeriu. */
  grupos_do_tipo?: Record<string, Record<string, string>>;
  conferencia: { linhas: number; soma_lida: number; soma_no_livro: number; entradas: number; saidas: number; confere: boolean };
}

export interface EmpresaLocal {
  id: number;
  nome: string;
  atividade: string | null;
  livro: Livro;
  fechamentos: FechamentoLocal[];
  edicoes: Record<string, EdicaoLocal[]>;
  leituras: RegistroLeitura[];
}

interface Base {
  empresas: EmpresaLocal[];
  proximo: number;
}

const CHAVE = "ledvia:base-local:v1";
let base: Base = { empresas: [], proximo: 1 };
const ouvintes = new Set<() => void>();

function carregar() {
  try {
    const t = localStorage.getItem(CHAVE);
    if (t) base = JSON.parse(t) as Base;
  } catch {
    /* sem armazenamento local: a base vive só nesta aba */
  }
}
carregar();

let avisoArmazenamento: string | null = null;
export function avisoDeArmazenamento() {
  return avisoArmazenamento;
}

function salvar() {
  try {
    localStorage.setItem(CHAVE, JSON.stringify(base));
    avisoArmazenamento = null;
  } catch {
    avisoArmazenamento = "O navegador não deixou guardar os dados: eles ficam só nesta aba (somem ao recarregar).";
  }
  ouvintes.forEach((f) => f());
}

export function aoMudar(f: () => void): () => void {
  ouvintes.add(f);
  return () => ouvintes.delete(f);
}

// Depois de um reinício do motor, os livros voltam para dentro dele.
definirAoReiniciar((c) => {
  for (const e of base.empresas) c("definir_livro", { id: e.id, livro: e.livro });
});

export function empresas(): EmpresaLocal[] {
  return base.empresas;
}

export function empresa(id: number): EmpresaLocal | undefined {
  return base.empresas.find((e) => e.id === id);
}

export function novoId(): number {
  return base.proximo++;
}

/** Atualiza o livro no motor e grava. */
export async function gravarLivro(e: EmpresaLocal): Promise<void> {
  await chamar("definir_livro", { id: e.id, livro: e.livro });
  salvar();
}

export function gravar() {
  salvar();
}

export async function adicionar(e: EmpresaLocal): Promise<void> {
  base.empresas.push(e);
  await gravarLivro(e);
}

export async function remover(id: number): Promise<void> {
  base.empresas = base.empresas.filter((e) => e.id !== id);
  await chamar("remover_livro", { id });
  salvar();
}

export async function apagarTudo(): Promise<void> {
  for (const e of base.empresas) await chamar("remover_livro", { id: e.id });
  base = { empresas: [], proximo: 1 };
  salvar();
}

/** Coloca todos os livros guardados dentro do motor (no início da página). */
export async function carregarNoMotor(): Promise<void> {
  for (const e of base.empresas) await chamar("definir_livro", { id: e.id, livro: e.livro });
}

export function hoje(): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

export function agora(): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  return `${hoje()} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}
