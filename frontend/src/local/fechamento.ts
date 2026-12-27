// Fechamento na versão do navegador, no mesmo desenho do servidor:
// 1) o motor calcula as métricas (e uma narrativa por regras, de reserva);
// 2) a IA escreve a explicação usando só os números das métricas;
// 3) o motor confere o texto com as regras da IA (`regras_ia`); se uma quebrar, a IA
//    tem mais uma tentativa; se quebrar de novo, vale a narrativa por regras.

import type { PendenciasMes, Verificacao } from "../api";
import { competenciaLonga } from "../format";
import { pendenciasSemServidor, resumoPendencias } from "../pendencias";
import { agora, empresa, empresas, gravar, gravarLivro, hoje, type EmpresaLocal, type FechamentoLocal } from "./base";
import { ErroIa, explicarFechamento, obterIa, type Explicacao } from "./ia";
import { chamar } from "./motor";

interface PorRegras {
  metricas: Record<string, unknown>;
  explicacao: Explicacao;
  verificacao: Verificacao;
  pendencias_sem_grupo?: string[];
}

/** Recusa que pede confirmação: `dados` vai no corpo, como no servidor. */
export class Recusa extends Error {
  constructor(
    message: string,
    public dados: Record<string, unknown>,
  ) {
    super(message);
  }
}

/** O que falta no mês. No navegador não há checklist: só a receita e a despesa sem grupo. */
export function pendencias(id: number, competencia: string): PendenciasMes {
  const f = empresa(id)?.fechamentos.find((x) => x.competencia === competencia);
  if (!f) throw new Error("fechamento não encontrado; gere-o primeiro");
  return pendenciasSemServidor((f.metricas.dre as { grupo: string; valor: number }[]) ?? [], null);
}

function memoria(e: EmpresaLocal, competencia: string) {
  const [a, m] = competencia.split("-").map(Number);
  const ant = m === 1 ? `${a - 1}-12` : `${a}-${String(m - 1).padStart(2, "0")}`;
  const f = e.fechamentos.find((x) => x.competencia === ant);
  if (!f) return null;
  return {
    competencia: ant,
    alertas: f.explicacao.alertas.map((x) => x.titulo),
    perguntas: f.explicacao.perguntas_para_o_cliente,
  };
}

export interface ResultadoGeracao {
  fechamento: FechamentoLocal;
  /** Por que a IA não escreveu o texto (quando não escreveu). */
  aviso: string | null;
}

export async function gerarFechamento(id: number, competencia: string, semMovimento = false): Promise<ResultadoGeracao> {
  const e = empresa(id);
  if (!e) throw new Error("empresa não encontrada");
  const existente = e.fechamentos.find((f) => f.competencia === competencia);
  if (existente?.status === "revisado") throw new Error("este fechamento já foi revisado; reabra-o antes de gerar de novo");

  if (!semMovimento && !e.livro.lancamentos.some((l) => l.status !== "cancelado" && l.data_competencia.startsWith(competencia)))
    throw new Recusa(
      `Não há lançamento em ${competenciaLonga(competencia)}. Envie a planilha do mês em Fontes de dados. Se a empresa ficou mesmo sem movimento, confirme para gerar o mês zerado.`,
      { sem_lancamento: true },
    );

  const mem = memoria(e, competencia);
  const base = await chamar<PorRegras>("fechamento_regras", { id, competencia, hoje: hoje(), nome: e.nome, memoria: mem });
  let explicacao = base.explicacao;
  let verificacao = base.verificacao;
  let gerado_por = "regras";
  let aviso: string | null = null;

  const ia = await obterIa();
  if (ia) {
    const regime = e.livro.empresa.regime_tributario ?? "não informado";
    const conferir = (explicacao: Explicacao) =>
      chamar<{ correcao: string; verificacao: Verificacao }>("revisar_explicacao", {
        explicacao,
        metricas: base.metricas,
        hoje: hoje(),
        cliente: e.nome,
        outros_clientes: empresas().filter((x) => x.id !== e.id).map((x) => x.nome),
        aprovados: e.fechamentos.filter((f) => f.status === "revisado").map((f) => f.competencia),
        lido: mem ? [...mem.alertas, ...mem.perguntas] : [],
      });
    const quebrou = (v: Verificacao) => (v.regras ?? []).length > 0;
    try {
      let tentativa = await explicarFechamento(ia, e.nome, regime, base.metricas, mem, null);
      let c = await conferir(tentativa);
      if (quebrou(c.verificacao)) {
        tentativa = await explicarFechamento(ia, e.nome, regime, base.metricas, mem, c.correcao);
        c = await conferir(tentativa);
      }
      if (!quebrou(c.verificacao)) {
        // o valor sem grupo não depende de a IA lembrar dele
        const faltam = (base.pendencias_sem_grupo ?? []).filter((p) => !tentativa.pendencias.includes(p));
        explicacao = { ...tentativa, pendencias: [...faltam, ...tentativa.pendencias] };
        verificacao = c.verificacao;
        gerado_por = "Claude (IA)";
      } else {
        aviso = `O texto da IA quebrou uma regra duas vezes (${(c.verificacao.regras ?? []).map((q) => q.nome).join(", ")}); valeu o texto por regras.`;
      }
    } catch (err) {
      aviso = err instanceof ErroIa ? `${err.message} Valeu o texto por regras.` : `A IA falhou (${String(err)}); valeu o texto por regras.`;
    }
  } else {
    aviso = "IA indisponível nesta visualização: texto por regras (os números são os mesmos).";
  }

  const f: FechamentoLocal = {
    id: existente?.id ?? Date.now(),
    competencia,
    gerado_por,
    gerado_em: agora(),
    metricas: base.metricas,
    explicacao,
    verificacao,
    status: "rascunho",
    revisado_por: null,
    revisado_em: null,
    nota_revisao: null,
  };
  e.fechamentos = [f, ...e.fechamentos.filter((x) => x.competencia !== competencia)].sort((a, b) => b.competencia.localeCompare(a.competencia));
  gravar();
  return { fechamento: f, aviso };
}

export async function revisar(id: number, competencia: string, nota: string | null, confirmar = false): Promise<FechamentoLocal> {
  const e = empresa(id);
  const f = e?.fechamentos.find((x) => x.competencia === competencia);
  if (!e || !f) throw new Error("fechamento não encontrado; gere-o primeiro");
  const faltando = pendencias(id, competencia);
  if (faltando.itens.length > 0 && !confirmar)
    throw new Recusa(`${resumoPendencias(faltando)} neste mês; confirme que viu a lista para aprovar assim mesmo`, { pendencias: faltando });
  f.status = "revisado";
  f.revisado_por = "Você";
  f.revisado_em = agora();
  f.nota_revisao = nota?.trim() || null;
  // congela a DRE revisada (o FP&A passa a usá-la como realizado)
  const dre = (f.metricas.dre as { grupo: string; valor: number }[]) ?? [];
  e.livro.revisados[competencia] = Object.fromEntries(dre.map((l) => [l.grupo, l.valor]));
  await gravarLivro(e);
  return f;
}

export async function reabrir(id: number, competencia: string): Promise<FechamentoLocal> {
  const e = empresa(id);
  const f = e?.fechamentos.find((x) => x.competencia === competencia);
  if (!e || !f) throw new Error("fechamento não encontrado");
  f.status = "rascunho";
  f.revisado_por = f.revisado_em = f.nota_revisao = null;
  delete e.livro.revisados[competencia];
  await gravarLivro(e);
  return f;
}

export async function editar(id: number, competencia: string, nova: Explicacao): Promise<FechamentoLocal> {
  const e = empresa(id);
  const f = e?.fechamentos.find((x) => x.competencia === competencia);
  if (!e || !f) throw new Error("fechamento não encontrado; gere-o primeiro");
  if (f.status === "revisado") throw new Error("fechamento revisado não se edita; reabra-o antes");
  const limpa = (v: string[]) => v.map((s) => s.trim()).filter(Boolean);
  const n: Explicacao = {
    resumo_executivo: nova.resumo_executivo.trim(),
    destaques: nova.destaques.filter((d) => d.titulo.trim() || d.explicacao.trim()),
    alertas: nova.alertas.filter((a) => a.titulo.trim()),
    perguntas_para_o_cliente: limpa(nova.perguntas_para_o_cliente),
    pendencias: limpa(nova.pendencias),
  };
  if (!n.resumo_executivo) throw new Error("o resumo executivo não pode ficar vazio");
  if (JSON.stringify(n) === JSON.stringify(f.explicacao)) return f;
  const verificacao = await chamar<Verificacao>("conferir_explicacao", { explicacao: n, metricas: f.metricas });
  (e.edicoes[competencia] ??= []).unshift({
    id: Date.now(),
    usuario_nome: "Você",
    editado_em: agora(),
    explicacao_antes: f.explicacao,
    explicacao_depois: n,
    verificacao,
  });
  f.explicacao = n;
  f.verificacao = verificacao;
  gravar();
  return f;
}
