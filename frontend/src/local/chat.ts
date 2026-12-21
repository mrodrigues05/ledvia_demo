// Assistente da versão no navegador. A IA conversa e escolhe ferramentas; as
// ferramentas são funções do motor (consultas aos livros, fechamento, FP&A,
// Simples, cenários, calculadora). Ela não faz contas de cabeça: soma,
// diferença e percentual passam pela ferramenta "calcular". No fim, o motor
// confere cada número da resposta contra o que as ferramentas devolveram.
// A resposta sai no mesmo formato de eventos (SSE) do servidor.

import type { PassoAgente, Verificacao } from "../api";
import { empresa, empresas, hoje } from "./base";
import { obterIa, traduzirErro, GRUPOS } from "./ia";
import { chamar } from "./motor";

interface Mensagem {
  role: "user" | "assistant";
  content: string;
}

const enc = new TextEncoder();

function evento(nome: string, dados: unknown): Uint8Array {
  return enc.encode(`event: ${nome}\ndata: ${JSON.stringify(dados)}\n\n`);
}

const FILTRO = {
  de: { type: "string", description: "competência inicial AAAA-MM (inclusive)" },
  ate: { type: "string", description: "competência final AAAA-MM (inclusive)" },
  tipo: { type: "string", enum: ["receita", "despesa"] },
  grupo: { type: "string", description: `grupo da DRE: ${GRUPOS.map((g) => g[0]).join(", ")}` },
  texto: { type: "string", description: "trecho procurado na descrição, categoria ou contraparte" },
};

const fmt = (v: unknown) => (typeof v === "number" ? v : v == null ? "—" : String(v));

export function chatLocal(corpo: { cliente_id: number | null; mensagens: Mensagem[] }, signal?: AbortSignal): Response {
  const stream = new ReadableStream<Uint8Array>({
    async start(ctrl) {
      const enviar = (n: string, d: unknown) => {
        try {
          ctrl.enqueue(evento(n, d));
        } catch {
          /* leitor fechado */
        }
      };
      try {
        // pergunta direta (um indicador, um mês): o motor responde na hora, sem IA
        const ultima = corpo.mensagens[corpo.mensagens.length - 1];
        if (corpo.cliente_id != null && ultima?.role === "user") {
          const t0 = performance.now();
          const r = await chamar<{ resposta: { texto: string; indicador: string; competencia: string }; verificacao: Verificacao } | null>("responder", {
            id: corpo.cliente_id,
            pergunta: ultima.content,
            hoje: hoje(),
          });
          if (r) {
            const ms = Math.round(performance.now() - t0);
            enviar("passo", { ferramenta: "resposta_direta", entrada: { indicador: r.resposta.indicador, competencia: r.resposta.competencia }, resumo: `sem IA, em ${ms} ms` });
            enviar("verificacao", r.verificacao);
            enviar("resposta", { texto: r.resposta.texto, origem: "motor", ms });
            return;
          }
        }
        const ia = await obterIa();
        if (!ia && corpo.cliente_id != null && ultima?.role === "user") {
          // sem IA: "por que o resultado mudou?" pelas causas do motor
          const t0 = performance.now();
          const r = await chamar<{ texto: string; competencia: string; causas: { titulo: string; efeito: number }[]; verificacao: Verificacao } | null>("responder_por_que", {
            id: corpo.cliente_id,
            pergunta: ultima.content,
            hoje: hoje(),
          });
          if (r) {
            const ms = Math.round(performance.now() - t0);
            enviar("passo", { ferramenta: "explicar_variacao", entrada: { competencia: r.competencia }, resumo: `sem IA, em ${ms} ms`, colunas: ["causa", "efeito no resultado"], linhas: r.causas.map((c) => [c.titulo, c.efeito]) });
            enviar("verificacao", r.verificacao);
            enviar("resposta", { texto: r.texto, origem: "motor", ms });
            return;
          }
        }
        if (!ia && corpo.cliente_id != null && ultima?.role === "user") {
          // sem IA: "vai faltar caixa?" pela previsão de 13 semanas do motor
          const t0 = performance.now();
          const r = await chamar<{ texto: string; semanas: unknown[][]; verificacao: Verificacao } | null>("responder_caixa", {
            id: corpo.cliente_id,
            pergunta: ultima.content,
          });
          if (r) {
            const ms = Math.round(performance.now() - t0);
            enviar("passo", { ferramenta: "prever_caixa", entrada: {}, resumo: `sem IA, em ${ms} ms`, colunas: ["semana", "entradas", "saídas", "saldo no fim"], linhas: r.semanas });
            enviar("verificacao", r.verificacao);
            enviar("resposta", { texto: r.texto, origem: "motor", ms });
            return;
          }
        }
        if (!ia) {
          enviar("erro", { mensagem: "Sem o Claude, o motor responde perguntas diretas como \"qual foi a receita de outubro?\". Para análises, abra esta página no Claude e autorize o uso quando ele pedir." });
          return;
        }
        const escopo = corpo.cliente_id == null ? null : empresa(corpo.cliente_id);
        const lista = empresas();
        const resultados: unknown[] = [];
        const passo = (p: PassoAgente, retorno: unknown) => {
          resultados.push(retorno);
          enviar("passo", p);
          return retorno;
        };
        const alvo = (input: { empresa_id?: number }) => {
          const id = input.empresa_id ?? escopo?.id ?? (lista.length === 1 ? lista[0].id : undefined);
          if (id == null || !empresa(id)) throw new Error("informe empresa_id (veja listar_empresas)");
          return id;
        };
        const idEmpresa = { empresa_id: { type: "integer", description: "id da empresa (opcional se a conversa já é sobre uma empresa)" } };
        const comp = { competencia: { type: "string", description: "AAAA-MM; vazio = último mês com movimento" } };

        const tools = [
          {
            name: "listar_empresas",
            description: "Empresas da carteira com o resumo do último mês (receita, resultado, margem, vencidos, sinais de atenção).",
            inputSchema: { type: "object", properties: {} },
            execute: async () => {
              const linhas: Record<string, unknown>[] = [];
              for (const e of lista) {
                const fech = e.fechamentos[0]?.status ?? null;
                const c = await chamar<Record<string, unknown>>("carteira", { id: e.id, hoje: hoje(), fechamento: fech });
                linhas.push({ empresa_id: e.id, nome: e.nome, ...c });
              }
              return passo(
                {
                  ferramenta: "listar_empresas",
                  resumo: `${linhas.length} empresa(s)`,
                  colunas: ["empresa", "mês", "receita", "resultado", "margem"],
                  linhas: linhas.map((l) => [l.nome, fmt(l.competencia), fmt(l.receita), fmt(l.resultado), fmt(l.margem)]),
                },
                linhas,
              );
            },
          },
          {
            name: "resumo_do_mes",
            description: "Resumo de um mês: receita, despesa, resultado, margem, caixa, vencidos e a série dos últimos 12 meses.",
            inputSchema: { type: "object", properties: { ...idEmpresa, ...comp } },
            execute: async (i: { empresa_id?: number; competencia?: string }) => {
              const r = await chamar<Record<string, unknown> & { serie: { competencia: string; receita: number; despesa: number; resultado: number }[] }>("resumo", {
                id: alvo(i),
                competencia: i.competencia ?? "",
                hoje: hoje(),
              });
              return passo(
                {
                  ferramenta: "resumo_do_mes",
                  entrada: i,
                  resumo: `${r.competencia}`,
                  colunas: ["mês", "receita", "despesa", "resultado"],
                  linhas: r.serie.map((s) => [s.competencia, s.receita, s.despesa, s.resultado]),
                },
                r,
              );
            },
          },
          {
            name: "metricas_do_fechamento",
            description: "Métricas completas do fechamento do mês: DRE por grupo com mês anterior e variação, caixa, maiores despesas, concentração de receita, vencidos, qualidade dos dados.",
            inputSchema: { type: "object", properties: { ...idEmpresa, ...comp } },
            execute: async (i: { empresa_id?: number; competencia?: string }) => {
              const m = await chamar<{ competencia: string; dre: { rotulo: string; valor: number; anterior: number; variacao_pct: number | null }[] }>("fechamento", {
                id: alvo(i),
                competencia: i.competencia ?? "",
                hoje: hoje(),
              });
              return passo(
                {
                  ferramenta: "metricas_do_fechamento",
                  entrada: i,
                  resumo: m.competencia,
                  colunas: ["linha da DRE", "mês", "anterior", "variação"],
                  linhas: m.dre.map((l) => [l.rotulo, l.valor, l.anterior, l.variacao_pct]),
                },
                m,
              );
            },
          },
          {
            name: "agrupar_lancamentos",
            description: "Totais de lançamentos agrupados por categoria, contraparte, mes, grupo, descricao ou tipo, com filtros. Ex.: maiores despesas do ano, receita por cliente.",
            inputSchema: {
              type: "object",
              properties: { ...idEmpresa, por: { type: "string", enum: ["categoria", "contraparte", "mes", "grupo", "descricao", "tipo"] }, ...FILTRO, limite: { type: "integer" } },
              required: ["por"],
            },
            execute: async (i: { empresa_id?: number; por: string; limite?: number } & Record<string, string>) => {
              const { empresa_id, por, limite, ...filtro } = i;
              const r = await chamar<{ chave: string; qtd: number; total: number }[]>("agrupar", { id: alvo({ empresa_id }), por, filtro, limite: limite ?? 15 });
              return passo(
                { ferramenta: "agrupar_lancamentos", entrada: i, resumo: `por ${por}`, colunas: [por, "lançamentos", "total"], linhas: r.map((x) => [x.chave, x.qtd, x.total]) },
                r,
              );
            },
          },
          {
            name: "listar_lancamentos",
            description: "Lançamentos que passam nos filtros, maiores primeiro, com o total e a quantidade de todos os que passam.",
            inputSchema: { type: "object", properties: { ...idEmpresa, ...FILTRO, limite: { type: "integer" } } },
            execute: async (i: { empresa_id?: number; limite?: number } & Record<string, string>) => {
              const { empresa_id, limite, ...filtro } = i;
              const r = await chamar<{ lancamentos: { data_competencia: string; descricao: string | null; categoria: string | null; contraparte: string | null; tipo: string; valor: number; status: string }[]; qtd: number; total: number }>(
                "listar",
                { id: alvo({ empresa_id }), filtro, limite: limite ?? 15 },
              );
              return passo(
                {
                  ferramenta: "listar_lancamentos",
                  entrada: i,
                  resumo: `${r.qtd} lançamento(s)`,
                  colunas: ["data", "descrição", "categoria", "contraparte", "tipo", "valor", "situação"],
                  linhas: r.lancamentos.map((l) => [l.data_competencia, l.descricao, l.categoria, l.contraparte, l.tipo, l.valor, l.status]),
                },
                r,
              );
            },
          },
          {
            name: "analisar_fpa",
            description: "FP&A do mês: orçado x realizado por grupo, projeção dos próximos meses, ponto de equilíbrio, prazos, fôlego de caixa e insights.",
            inputSchema: { type: "object", properties: { ...idEmpresa, ...comp } },
            execute: async (i: { empresa_id?: number; competencia?: string }) => {
              const id = alvo(i);
              const c = i.competencia || (await chamar<string>("competencia_padrao", { id, hoje: hoje() }));
              const r = await chamar<{ indicadores: Record<string, unknown>; projecao: { competencia: string; projetado: boolean; receita: number; despesa: number; resultado: number }[] }>("fpa", { id, competencia: c });
              return passo(
                {
                  ferramenta: "analisar_fpa",
                  entrada: i,
                  resumo: c,
                  colunas: ["mês", "projetado", "receita", "despesa", "resultado"],
                  linhas: r.projecao.map((p) => [p.competencia, p.projetado, p.receita, p.despesa, p.resultado]),
                },
                r,
              );
            },
          },
          {
            name: "estimar_simples",
            description: "Estimativa do DAS do Simples Nacional do mês (RBT12, faixa, alíquota efetiva, passos da conta).",
            inputSchema: { type: "object", properties: { ...idEmpresa, ...comp } },
            execute: async (i: { empresa_id?: number; competencia?: string }) => {
              const id = alvo(i);
              const c = i.competencia || (await chamar<string>("competencia_padrao", { id, hoje: hoje() }));
              const r = await chamar<{ passos: string[] }>("simples", { id, competencia: c });
              return passo({ ferramenta: "estimar_simples", entrada: i, resumo: c, colunas: ["passo"], linhas: r.passos.map((p) => [p]) }, r);
            },
          },
          {
            name: "simular_cenario",
            description: "Simula o mês com mudanças: receita_pct (0.1 = +10%), custos acompanham a receita, e ajustes por grupo (pct ou valor em R$). Devolve DRE base x simulada e o DAS.",
            inputSchema: {
              type: "object",
              properties: {
                ...idEmpresa,
                ...comp,
                receita_pct: { type: "number" },
                custos_acompanham_receita: { type: "boolean" },
                ajustes: { type: "array", items: { type: "object", properties: { grupo: { type: "string" }, pct: { type: "number" }, valor: { type: "number" } } } },
              },
            },
            execute: async (i: { empresa_id?: number; competencia?: string; receita_pct?: number; custos_acompanham_receita?: boolean; ajustes?: unknown[] }) => {
              const id = alvo(i);
              const c = i.competencia || (await chamar<string>("competencia_padrao", { id, hoje: hoje() }));
              const r = await chamar<{ linhas: { rotulo: string; base: number; simulado: number; diferenca: number }[] }>("simular", {
                id,
                competencia: c,
                cenario: { receita_pct: i.receita_pct ?? 0, custos_acompanham_receita: i.custos_acompanham_receita ?? true, ajustes: i.ajustes ?? [] },
              });
              return passo(
                { ferramenta: "simular_cenario", entrada: i, resumo: c, colunas: ["linha", "base", "simulado", "diferença"], linhas: r.linhas.map((l) => [l.rotulo, l.base, l.simulado, l.diferenca]) },
                r,
              );
            },
          },
          {
            name: "calcular",
            description: "Calculadora do motor. Use para QUALQUER conta (soma, diferença, divisão, percentual, média). itens: [{rotulo, expressao}], expressão com números e + - * / ( ).",
            inputSchema: {
              type: "object",
              properties: { itens: { type: "array", items: { type: "object", properties: { rotulo: { type: "string" }, expressao: { type: "string" } }, required: ["rotulo", "expressao"] } } },
              required: ["itens"],
            },
            execute: async (i: { itens: { rotulo: string; expressao: string }[] }) => {
              const r = await chamar<{ rotulo: string; expressao: string; valor: number | null; erro: string | null }[]>("calcular", {
                itens: (i.itens ?? []).map((x) => [x.rotulo, x.expressao]),
              });
              return passo({ ferramenta: "calcular", entrada: i, resumo: `${r.length} conta(s)`, resultados: r }, r);
            },
          },
        ];

        const contexto = escopo
          ? `A conversa é sobre a empresa "${escopo.nome}" (empresa_id ${escopo.id}${escopo.atividade ? `, ${escopo.atividade}` : ""}).`
          : `A conversa é sobre a carteira inteira (${lista.length} empresas): ${lista.map((e) => `${e.id}=${e.nome}`).join(", ")}.`;
        const sistema = `Você é um analista contábil sênior que assiste o contador de um escritório brasileiro. Os dados vieram de planilhas dos clientes, lidas e organizadas pelo motor da Ledvia. ${contexto} Hoje é ${hoje()}.

Regras:
- Os números vêm SEMPRE das ferramentas. Não invente valores.
- Você não faz contas de cabeça: qualquer soma, diferença, divisão ou percentual vai para a ferramenta "calcular". Pode arredondar para exibir.
- Um verificador confere cada número da sua resposta contra o que as ferramentas devolveram.
- Responda em português do Brasil, direto, com Markdown leve (listas e tabelas curtas). Dinheiro como R$ 1.234,56; percentuais das ferramentas são frações (0,12 = 12%).
- Termine com uma sugestão prática quando fizer sentido.`;

        const conversa = corpo.mensagens.map((m, i) => (i === 0 && m.role === "user" ? { ...m, content: `${sistema}\n\n---\n\n${m.content}` } : m));
        const r = await ia(conversa, { tools: tools as never, modelTier: "default", signal });
        const texto = r.text.trim() || "(sem resposta)";
        enviar("resposta", { texto });
        const v = await chamar<Verificacao>("conferir", { texto, referencias: resultados.map((x) => JSON.stringify(x)) });
        enviar("verificacao", v);
      } catch (e) {
        if (!signal?.aborted) enviar("erro", { mensagem: (e as { code?: string })?.code ? traduzirErro(e).message : e instanceof Error ? e.message : String(e) });
      } finally {
        enviar("fim", {});
        try {
          ctrl.close();
        } catch {
          /* já fechado */
        }
      }
    },
  });
  return new Response(stream, { status: 200, headers: { "content-type": "text/event-stream" } });
}
