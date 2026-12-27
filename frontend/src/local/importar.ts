// Importação de uma planilha qualquer, de ponta a ponta:
//   arquivo → motor lê as células → IA entende a estrutura (mapeamento)
//   → motor aplica o mapeamento a TODAS as linhas e separa totais/lixo
//   → IA classifica as contas na DRE → motor monta um livro por empresa e
//   confere que a soma lida bate com a soma no livro, ao centavo
//   → fechamento do último mês gerado (motor + texto da IA conferido).

import { qtd } from "../format";
import { adicionar, empresas, gravarLivro, hoje, novoId, type EmpresaLocal, type RegistroLeitura } from "./base";
import { gerarFechamento } from "./fechamento";
import { classificarContas, ErroIa, mapearPlanilha, obterIa, TIPO_DO_GRUPO, type ChaveLida, type ClasseIa, type PropostaIa } from "./ia";
import { chamar } from "./motor";

export type EstadoEtapa = "fazendo" | "feito" | "aviso" | "erro";
export interface Etapa {
  id: string;
  titulo: string;
  quem: "código" | "IA" | "IA + código";
  estado: EstadoEtapa;
  detalhe?: string;
}

interface Leitura {
  lidas: number;
  percorridas: number;
  descartes: { local: string; motivo: string; conteudo: string }[];
  chaves: ChaveLida[];
  empresas: string[];
}

interface Montagem {
  empresa: string;
  livro: EmpresaLocal["livro"];
  conferencia: RegistroLeitura["conferencia"];
}

export interface ResultadoEmpresa {
  id: number;
  nome: string;
  nova: boolean;
  conferencia: RegistroLeitura["conferencia"];
  competencia: string | null;
  fechamento: "ia" | "regras" | "falhou";
  aviso: string | null;
}

export interface ResultadoImportacao {
  arquivo: string;
  por: "ia" | "regras";
  observacoes: string[];
  empresas: ResultadoEmpresa[];
  descartes: Leitura["descartes"];
  lidas: number;
  percorridas: number;
}

const normal = (s: string) =>
  s
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim();

export async function importar(
  nome: string,
  bytes: Uint8Array,
  aoMudar: (etapas: Etapa[]) => void,
  signal?: AbortSignal,
): Promise<ResultadoImportacao> {
  const etapas: Etapa[] = [];
  const etapa = (id: string, titulo: string, quem: Etapa["quem"], estado: EstadoEtapa = "fazendo", detalhe?: string) => {
    const i = etapas.findIndex((e) => e.id === id);
    const e = { id, titulo, quem, estado, detalhe };
    if (i >= 0) etapas[i] = e;
    else etapas.push(e);
    aoMudar([...etapas]);
  };

  // 1) células
  etapa("ler", "Lendo o arquivo", "código");
  const lido = await chamar<{ arquivo: number; abas: { nome: string; linhas: number; colunas: number }[]; amostra: string }>("ler", { nome }, bytes);
  const aid = lido.arquivo;
  try {
    const totalLinhas = lido.abas.reduce((s, a) => s + a.linhas, 0);
    etapa("ler", "Lendo o arquivo", "código", "feito", `${lido.abas.length} aba(s): ${lido.abas.map((a) => `${a.nome} (${a.linhas} linhas)`).join(", ")} · ${totalLinhas} linhas no total`);

    // 2) estrutura
    const proposta = await chamar<unknown>("sugerir", { arquivo: aid });
    const ia = await obterIa();
    let pIa: PropostaIa | null = null;
    let leituraIa: Leitura | null = null;
    let leituraRegras: Leitura | null = null;
    let avisoIa: string | null = null;
    etapa("estrutura", "Entendendo a estrutura da planilha", "IA");
    if (ia) {
      try {
        pIa = await mapearPlanilha(ia, nome, lido.amostra, proposta, signal);
        leituraIa = await chamar<Leitura>("aplicar", { arquivo: aid, mapeamento: pIa.mapeamento });
        if (leituraIa.lidas === 0) throw new Error("o mapeamento da IA não encontrou lançamentos");
      } catch (e) {
        avisoIa = e instanceof ErroIa ? e.message : `Mapeamento da IA não serviu (${e instanceof Error ? e.message : String(e)}).`;
        leituraIa = null;
      }
    } else {
      avisoIa = "IA indisponível nesta visualização: usei a leitura por regras.";
    }
    let leitura: Leitura;
    let mapeamento: unknown;
    let por: "ia" | "regras";
    if (leituraIa && pIa) {
      leitura = leituraIa;
      mapeamento = pIa.mapeamento;
      por = "ia";
      etapa("estrutura", "Entendendo a estrutura da planilha", "IA", "feito", descreverMapeamento(pIa.mapeamento));
    } else {
      try {
        leituraRegras = await chamar<Leitura>("aplicar", { arquivo: aid, mapeamento: proposta });
      } catch (e) {
        etapa("estrutura", "Entendendo a estrutura da planilha", "IA", "erro", `${avisoIa ?? ""} As regras também não acharam lançamentos (${e instanceof Error ? e.message : e}).`);
        throw new Error("Não encontrei lançamentos nesta planilha. Ela tem datas e valores?");
      }
      leitura = leituraRegras;
      mapeamento = proposta;
      por = "regras";
      etapa("estrutura", "Entendendo a estrutura da planilha", "IA", "aviso", `${avisoIa} ${descreverMapeamento(proposta)}`);
    }
    if (leitura.lidas === 0) throw new Error("Não encontrei lançamentos nesta planilha. Ela tem datas e valores?");

    // 3) aplicação a todas as linhas
    etapa(
      "aplicar",
      "Aplicando a leitura a todas as linhas",
      "código",
      "feito",
      `${qtd(leitura.lidas, "lançamento lido", "lançamentos lidos")} de ${qtd(leitura.percorridas, "linha", "linhas")} com dados (na DRE mês a mês, cada conta vira um lançamento por mês); ${leitura.descartes.length} linha(s) deixada(s) de fora (totais, saldos, linhas sem valor)`,
    );

    // 4) classificação
    etapa("classificar", "Classificando as contas na DRE", "IA");
    const atividade = pIa?.empresas.map((e) => `${e.nome}: ${e.atividade ?? ""}`).join("; ") ?? "";
    const classes: Record<string, ClasseIa> = {};
    const origemClasse: Record<string, "ia" | "regras"> = {};
    for (const c of leitura.chaves) {
      const tipo = c.tipo === "receita" || c.tipo === "despesa" ? c.tipo : await chamar<"receita" | "despesa">("tipo_pela_regra", { nome: c.rotulo });
      classes[c.chave] = { categoria: c.rotulo, grupo: c.sugestao_regra, tipo };
      origemClasse[c.chave] = "regras";
    }
    let avisoClasse: string | null = ia ? null : "IA indisponível: classificação por palavras-chave.";
    if (ia && leitura.chaves.length) {
      try {
        const porIa = await classificarContas(ia, atividade, leitura.chaves, signal);
        for (const [k, v] of Object.entries(porIa)) {
          classes[k] = v;
          origemClasse[k] = "ia";
        }
      } catch (e) {
        avisoClasse = `${e instanceof ErroIa ? e.message : String(e)} Usei as palavras-chave.`;
      }
    }
    const semGrupo = leitura.chaves.filter((c) => classes[c.chave].grupo === "nao_classificado").length;
    // a planilha disse "entrada" e a conta foi para um grupo de despesa (ou o contrário): revisar
    const conflitos = leitura.chaves.filter((c) => {
      const g = TIPO_DO_GRUPO[classes[c.chave].grupo];
      return g && (c.tipo === "receita" || c.tipo === "despesa") && c.tipo !== g;
    });
    if (conflitos.length) {
      avisoClasse = `${avisoClasse ? `${avisoClasse} ` : ""}Revise no Plano de contas: ${conflitos.map((c) => `"${c.rotulo}" veio como ${c.tipo} na planilha e foi para ${classes[c.chave].grupo}`).join("; ")}.`;
    }
    etapa(
      "classificar",
      "Classificando as contas na DRE",
      "IA",
      avisoClasse ? "aviso" : "feito",
      `${leitura.chaves.length} contas/descrições classificadas${semGrupo ? `; ${semGrupo} ${semGrupo === 1 ? "ficou" : "ficaram"} sem grupo` : ""}${avisoClasse ? `. ${avisoClasse}` : ""}`,
    );

    // 5) livros + conferência
    etapa("montar", "Montando os livros e conferindo as somas", "código");
    const primeiro = Math.max(0, ...empresas().flatMap((e) => e.livro.lancamentos.map((l) => l.id))) + 1;
    const classesMotor = Object.fromEntries(Object.entries(classes).map(([k, v]) => [k, { categoria: v.categoria, grupo: v.grupo, tipo: v.tipo }]));
    const montagens = await chamar<Montagem[]>("montar", { arquivo: aid, classes: classesMotor, primeiro_id: primeiro, fonte: nome });
    const regs: { m: Montagem; e: EmpresaLocal; nova: boolean }[] = [];
    for (const m of montagens) {
      const info = pIa?.empresas.find((x) => normal(x.nome) === normal(m.empresa)) ?? (pIa?.empresas.length === 1 && montagens.length === 1 ? pIa.empresas[0] : undefined);
      const existente = empresas().find((x) => normal(x.nome) === normal(m.empresa));
      const registro: RegistroLeitura = {
        arquivo: nome,
        em: hoje(),
        por,
        mapeamento,
        observacoes: pIa?.observacoes ?? [],
        percorridas: leitura.percorridas,
        lidas: m.conferencia.linhas,
        descartes: leitura.descartes,
        classes: leitura.chaves.map((c) => ({
          chave: c.chave,
          rotulo: c.rotulo,
          categoria: classes[c.chave].categoria,
          grupo: classes[c.chave].grupo,
          tipo: classes[c.chave].tipo,
          qtd: c.qtd,
          total: c.total,
          por: origemClasse[c.chave],
        })),
        grupos_do_tipo: m.livro.grupos_do_tipo,
        conferencia: m.conferencia,
      };
      if (existente) {
        // mesmo arquivo de novo: substitui os lançamentos dele; outro arquivo: soma
        existente.livro.lancamentos = [...existente.livro.lancamentos.filter((l) => l.fonte !== nome), ...m.livro.lancamentos];
        existente.livro.grupos = { ...m.livro.grupos, ...existente.livro.grupos };
        // o que já valia (e o que o contador mudou) fica na frente do que a leitura nova sugere
        const antes = existente.livro.grupos_do_tipo ?? {};
        const novos = m.livro.grupos_do_tipo ?? {};
        existente.livro.grupos_do_tipo = Object.fromEntries([...new Set([...Object.keys(novos), ...Object.keys(antes)])].map((t) => [t, { ...novos[t], ...antes[t] }]));
        existente.leituras = [registro, ...existente.leituras.filter((r) => r.arquivo !== nome)];
        await gravarLivro(existente);
        regs.push({ m, e: existente, nova: false });
      } else {
        const livro = m.livro;
        livro.empresa.regime_tributario = info?.regime ?? (info?.anexo_simples ? "simples_nacional" : null);
        livro.empresa.anexo_simples = info?.anexo_simples ?? null;
        const e: EmpresaLocal = { id: novoId(), nome: m.empresa, atividade: info?.atividade ?? null, livro, fechamentos: [], edicoes: {}, leituras: [registro] };
        await adicionar(e);
        regs.push({ m, e, nova: true });
      }
    }
    const todasConferem = montagens.every((m) => m.conferencia.confere);
    etapa(
      "montar",
      "Montando os livros e conferindo as somas",
      "código",
      todasConferem ? "feito" : "aviso",
      montagens
        .map((m) => `${m.empresa}: ${qtd(m.conferencia.linhas, "lançamento", "lançamentos")}, soma lida = soma no livro ${m.conferencia.confere ? "✓" : "✗"}`)
        .join(" · "),
    );

    // 6) fechamento do último mês de cada empresa
    etapa("fechar", "Gerando o fechamento do último mês", "IA + código");
    const resultado: ResultadoEmpresa[] = [];
    for (const { m, e, nova } of regs) {
      let competencia: string | null = null;
      let fech: ResultadoEmpresa["fechamento"] = "falhou";
      let aviso: string | null = null;
      try {
        competencia = await chamar<string>("competencia_padrao", { id: e.id, hoje: hoje() });
        const g = await gerarFechamento(e.id, competencia);
        fech = g.fechamento.gerado_por === "regras" ? "regras" : "ia";
        aviso = g.aviso;
      } catch (err) {
        aviso = err instanceof Error ? err.message : String(err);
      }
      resultado.push({ id: e.id, nome: e.nome, nova, conferencia: m.conferencia, competencia, fechamento: fech, aviso });
    }
    const comIa = resultado.filter((r) => r.fechamento === "ia").length;
    etapa(
      "fechar",
      "Gerando o fechamento do último mês",
      "IA + código",
      comIa === resultado.length ? "feito" : "aviso",
      resultado.map((r) => `${r.nome}: ${r.competencia ?? "—"} (${r.fechamento === "ia" ? "texto da IA conferido" : r.fechamento === "regras" ? "texto por regras" : "falhou"})`).join(" · "),
    );

    return {
      arquivo: nome,
      por,
      observacoes: pIa?.observacoes ?? [],
      empresas: resultado,
      descartes: leitura.descartes,
      lidas: leitura.lidas,
      percorridas: leitura.percorridas,
    };
  } finally {
    void chamar("esquecer_arquivo", { arquivo: aid }).catch(() => undefined);
  }
}

/** Frase curta sobre o mapeamento (para o contador ver o que foi entendido). */
export function descreverMapeamento(m: unknown): string {
  const t = ((m as { tabelas?: Record<string, unknown>[] })?.tabelas ?? []) as Record<string, unknown>[];
  return t
    .map((x) => {
      const partes: string[] = [];
      if (x.formato === "matriz_mensal") {
        partes.push(`matriz mensal (contas na coluna ${x.coluna_rotulo}, ${(x.colunas_meses as unknown[])?.length ?? 0} meses)`);
      } else {
        partes.push(`lançamentos a partir da linha ${x.primeira_linha}`);
        if (x.coluna_data) partes.push(`data em ${x.coluna_data}`);
        if (x.coluna_valor) partes.push(`valor em ${x.coluna_valor}`);
        if (x.coluna_entrada || x.coluna_saida) partes.push(`entrada em ${x.coluna_entrada ?? "—"}, saída em ${x.coluna_saida ?? "—"}`);
        if (x.coluna_categoria) partes.push(`categoria em ${x.coluna_categoria}`);
        if (x.coluna_descricao) partes.push(`descrição em ${x.coluna_descricao}`);
        if (x.coluna_status) partes.push(`situação em ${x.coluna_status}`);
      }
      return `Aba "${x.aba}"${x.empresa ? ` (${x.empresa})` : ""}: ${partes.join(", ")}`;
    })
    .join(" · ");
}
