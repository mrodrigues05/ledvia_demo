// "Servidor" da versão no navegador (build com VITE_LOCAL=1): responde às
// mesmas rotas /api que as telas já usam, com o motor (WebAssembly) e a IA
// do Claude de quem abre a página. As telas não sabem a diferença.

import type { InformadoRegimes, ParteAtividade } from "../api";
import { guardarToken } from "../sessao";
import { empresa, empresas, gravarLivro, hoje, carregarNoMotor, type EmpresaLocal } from "./base";
import { chatLocal } from "./chat";
import { editar, gerarFechamento, pendencias, reabrir, Recusa, revisar } from "./fechamento";
import { estadoIa, obterIa, GRUPOS } from "./ia";
import { ROTULO_GRUPO } from "../grupos";
import { chamar, ErroMotor, prepararMotor } from "./motor";

export const LOCAL = import.meta.env.VITE_LOCAL === "1";

class Http extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}

function resposta(status: number, corpo: unknown): Response {
  if (status === 204 || corpo === undefined) return new Response(null, { status: 204 });
  return new Response(JSON.stringify(corpo), { status, headers: { "content-type": "application/json" } });
}


function cliente(e: EmpresaLocal) {
  return { id: e.id, nome: e.nome, cnpj: null, regime_tributario: e.livro.empresa.regime_tributario ?? null, segmento: e.atividade };
}

function obter(id: number): EmpresaLocal {
  const e = empresa(id);
  if (!e) throw new Http(404, "empresa não encontrada");
  return e;
}

async function competencia(id: number, q: URLSearchParams): Promise<string> {
  const c = q.get("competencia");
  return c && c.trim() ? c.trim() : chamar<string>("competencia_padrao", { id, hoje: hoje() });
}

const SO_SERVIDOR =
  "Esta função é da versão com servidor (contas, equipe, ERPs, envio ao cliente). Aqui no navegador você envia planilhas em Fontes de dados.";

type Rota = (m: RegExpMatchArray, q: URLSearchParams, corpo: unknown, sinal?: AbortSignal) => Promise<unknown> | unknown;
const rotas: [string, RegExp, Rota][] = [
  ["GET", /^\/api\/saude$/, async () => {
    await obterIa();
    return { ok: true, acesso_configurado: true, cadastro_aberto: false, exige_2fa_socio: false, ia_configurada: estadoIa() === "pronta", modelo: "Claude da sua conta" };
  }],
  ["GET", /^\/api\/eu$/, () => ({ id: 1, escritorio_id: 1, escritorio: "Seu escritório", nome: "Você", email: "", papel: "socio", cliente_id: null, segundo_fator: false })],
  ["GET", /^\/api\/escritorio\/marca$/, () => ({ nome: "Seu escritório", nome_padrao: "Seu escritório", logo: null })],
  ["POST", /^\/api\/logout$/, () => undefined],
  ["GET", /^\/api\/formulas$/, () => chamar("formulas")],
  ["GET", /^\/api\/regras$/, () => chamar("regras", { hoje: hoje() })],
  ["GET", /^\/api\/regras$/, () => chamar("regras", { hoje: hoje() })],
  ["GET", /^\/api\/clientes$/, () => empresas().map(cliente)],
  ["GET", /^\/api\/carteira$/, async () => {
    const linhas: Record<string, unknown>[] = [];
    for (const e of empresas()) {
      const c = await chamar<Record<string, unknown>>("carteira", { id: e.id, hoje: hoje(), fechamento: null });
      const fech = e.fechamentos.find((f) => f.competencia === c.competencia)?.status ?? null;
      const final = fech ? await chamar<Record<string, unknown>>("carteira", { id: e.id, hoje: hoje(), fechamento: fech }) : c;
      linhas.push({ cliente_id: e.id, nome: e.nome, ...final });
    }
    return linhas.sort((a, b) => Number(b.prioridade) - Number(a.prioridade) || String(a.nome).localeCompare(String(b.nome)));
  }],
  ["GET", /^\/api\/operacao$/, () => {
    throw new Http(404, SO_SERVIDOR);
  }],
  ["GET", /^\/api\/clientes\/(\d+)\/resumo$/, (m, q) => {
    obter(+m[1]);
    return chamar("resumo", { id: +m[1], competencia: q.get("competencia") ?? "", hoje: hoje() });
  }],
  // fechamentos
  ["GET", /^\/api\/clientes\/(\d+)\/fechamentos$/, async (m) => {
    const e = obter(+m[1]);
    return Promise.all(e.fechamentos.map(async (f) => (f.status === "revisado" ? { ...f, mudou_depois: await chamar("mudou_depois", { id: e.id, competencia: f.competencia, metricas: f.metricas }) } : f)));
  }],
  ["POST", /^\/api\/clientes\/(\d+)\/fechamentos$/, async (m, _q, c) => {
    obter(+m[1]);
    const comp = String((c as { competencia?: string })?.competencia ?? "").trim();
    if (!/^\d{4}-\d{2}$/.test(comp)) throw new Http(400, "competência inválida; use AAAA-MM");
    return (await gerarFechamento(+m[1], comp, (c as { sem_movimento?: boolean })?.sem_movimento === true)).fechamento;
  }],
  ["POST", /^\/api\/clientes\/(\d+)\/fechamentos\/(\d{4}-\d{2})\/revisao$/, async (m, _q, c) => ({
    ...(await revisar(+m[1], m[2], (c as { nota?: string | null })?.nota ?? null, (c as { confirmar_pendencias?: boolean })?.confirmar_pendencias === true)),
    avisos_enfileirados: 0,
  })],
  ["GET", /^\/api\/clientes\/(\d+)\/fechamentos\/(\d{4}-\d{2})\/pendencias$/, (m) => pendencias(+m[1], m[2])],
  ["DELETE", /^\/api\/clientes\/(\d+)\/fechamentos\/(\d{4}-\d{2})\/revisao$/, (m) => reabrir(+m[1], m[2])],
  ["PUT", /^\/api\/clientes\/(\d+)\/fechamentos\/(\d{4}-\d{2})\/explicacao$/, (m, _q, c) => editar(+m[1], m[2], c as never)],
  ["GET", /^\/api\/clientes\/(\d+)\/fechamentos\/(\d{4}-\d{2})\/edicoes$/, (m) => obter(+m[1]).edicoes[m[2]] ?? []],
  // FP&A e orçamento
  ["GET", /^\/api\/clientes\/(\d+)\/fpa$/, async (m, q) => chamar("fpa", { id: +m[1], competencia: await competencia(+m[1], q) })],
  ["PUT", /^\/api\/clientes\/(\d+)\/orcamento$/, async (m, _q, c) => {
    const e = obter(+m[1]);
    const { competencia: comp, linhas } = c as { competencia: string; linhas: { grupo: string; valor: number }[] };
    const o = Object.fromEntries(linhas.filter((l) => Number.isFinite(l.valor)).map((l) => [l.grupo, l.valor]));
    if (Object.keys(o).length) e.livro.orcamentos[comp] = o;
    else delete e.livro.orcamentos[comp];
    await gravarLivro(e);
    return chamar("fpa", { id: e.id, competencia: comp });
  }],
  // recibo, ponte, origem
  ["GET", /^\/api\/clientes\/(\d+)\/recibo$/, async (m, q) => chamar("recibo", { id: +m[1], competencia: await competencia(+m[1], q), grupo: q.get("grupo") ?? "", limite: 200 })],
  ["GET", /^\/api\/clientes\/(\d+)\/ponte$/, async (m, q) => chamar("ponte", { id: +m[1], competencia: await competencia(+m[1], q) })],
  ["GET", /^\/api\/clientes\/(\d+)\/caixa-13-semanas$/, async (m) => chamar("caixa_13_semanas", { id: +m[1] })],
  ["GET", /^\/api\/clientes\/(\d+)\/por-que-mudou$/, async (m, q) => chamar("por_que_mudou", { id: +m[1], competencia: await competencia(+m[1], q) })],
  ["GET", /^\/api\/clientes\/(\d+)\/lancamentos\/(\d+)\/origem$/, async (m) => {
    const o = await chamar<{ lancamento: { fonte: string } }>("origem", { id: +m[1], lancamento: +m[2] });
    return { ...o, recebido_em: obter(+m[1]).leituras.find((r) => r.arquivo === o.lancamento.fonte)?.em ?? null };
  }],
  // impostos e cenários
  ["GET", /^\/api\/clientes\/(\d+)\/simples$/, async (m, q) => {
    const folha = q.get("folha");
    try {
      return await chamar("simples", { id: +m[1], competencia: await competencia(+m[1], q), folha: folha != null && folha !== "" ? Number(folha) : null });
    } catch (e) {
      throw new Http(400, e instanceof Error ? e.message : String(e));
    }
  }],
  ["GET", /^\/api\/clientes\/(\d+)\/presumido$/, async (m, q) => {
    try {
      return await chamar("presumido", { id: +m[1], competencia: await competencia(+m[1], q), hoje: hoje() });
    } catch (e) {
      throw new Http(400, e instanceof Error ? e.message : String(e));
    }
  }],
  ["GET", /^\/api\/clientes\/(\d+)\/mei$/, async (m, q) => {
    try {
      return await chamar("mei", { id: +m[1], competencia: await competencia(+m[1], q) });
    } catch (e) {
      throw new Http(400, e instanceof Error ? e.message : String(e));
    }
  }],
  ["GET", /^\/api\/clientes\/(\d+)\/comparar-regimes$/, async (m, q) => {
    try {
      return await chamar("comparar", { id: +m[1], competencia: await competencia(+m[1], q), hoje: hoje() });
    } catch (e) {
      throw new Http(400, e instanceof Error ? e.message : String(e));
    }
  }],
  ["PUT", /^\/api\/clientes\/(\d+)\/tributacao$/, async (m, _q, c) => {
    const e = obter(+m[1]);
    const { anexo_simples, fator_r, atividades_presumido, comparacao_regimes, atividade_mei } = c as { anexo_simples: string | null; fator_r: boolean; atividades_presumido?: ParteAtividade[]; comparacao_regimes?: InformadoRegimes; atividade_mei?: string };
    if (atividade_mei !== undefined) {
      try {
        await chamar("mei_validar", { id: +m[1], atividade: atividade_mei });
      } catch (err) {
        throw new Http(400, err instanceof Error ? err.message : String(err));
      }
      e.livro.empresa.atividade_mei = atividade_mei || undefined;
      await gravarLivro(e);
      return undefined;
    }
    if (atividades_presumido || comparacao_regimes) {
      try {
        if (atividades_presumido) await chamar("presumido_validar", { id: +m[1], atividades: atividades_presumido });
        if (comparacao_regimes) await chamar("comparar_validar", { id: +m[1], informado: comparacao_regimes });
      } catch (err) {
        throw new Http(400, err instanceof Error ? err.message : String(err));
      }
      if (atividades_presumido) e.livro.empresa.atividades_presumido = atividades_presumido;
      if (comparacao_regimes) e.livro.empresa.comparacao_regimes = comparacao_regimes;
      await gravarLivro(e);
      return undefined;
    }
    if (anexo_simples && !["I", "II", "III", "IV", "V"].includes(anexo_simples)) throw new Http(400, "anexo deve ser I, II, III, IV ou V");
    e.livro.empresa.anexo_simples = anexo_simples;
    e.livro.empresa.fator_r = !!fator_r;
    if (anexo_simples) e.livro.empresa.regime_tributario = "simples_nacional";
    await gravarLivro(e);
    return undefined;
  }],
  ["POST", /^\/api\/clientes\/(\d+)\/simulacao$/, async (m, _q, c) => {
    const { competencia: comp, cenario } = c as { competencia: string; cenario: unknown };
    try {
      return await chamar("simular", { id: +m[1], competencia: comp, cenario });
    } catch (e) {
      throw new Http(400, e instanceof Error ? e.message : String(e));
    }
  }],
  // plano de contas
  ["GET", /^\/api\/clientes\/(\d+)\/plano-contas$/, (m) => plano(obter(+m[1]))],
  ["PUT", /^\/api\/clientes\/(\d+)\/plano-contas\/(\d+)$/, async (m, _q, c) => {
    const e = obter(+m[1]);
    const conta = (await plano(e)).contas.find((x) => x.id === +m[2]);
    if (!conta) throw new Http(404, "conta não encontrada");
    const grupo = (c as { grupo: string | null }).grupo;
    // só este lado da conta: "Juros" recebidos e pagos têm cada um o seu grupo
    const doTipo = (e.livro.grupos_do_tipo ??= {});
    doTipo[conta.tipo] = { ...doTipo[conta.tipo], [conta.nome]: grupo ?? conta.sugerido };
    await gravarLivro(e);
    return (await plano(e)).contas.find((x) => x.id === +m[2]);
  }],
  // listas que a versão com servidor tem e aqui ficam vazias
  ["GET", /^\/api\/clientes\/(\d+)\/(avisos|pedidos|sugestoes\/categorias|sugestoes\/conciliacao|saude-fontes|fontes|ingestoes)$/, () => []],
  // uma planilha por empresa no navegador: não há duas fontes para comparar
  ["GET", /^\/api\/clientes\/(\d+)\/duplicidades$/, () => ({ pares: [], decisoes: [], dias_de_tolerancia: 3 })],
  // conferência e exclusões dependem de extrato e ERP (só na versão com servidor)
  ["GET", /^\/api\/clientes\/(\d+)\/conferencia$/, () => ({ calculado_em: null, achados: [] })],
  ["POST", /^\/api\/clientes\/(\d+)\/conferencia$/, () => ({ calculado_em: null, achados: [] })],
  ["GET", /^\/api\/clientes\/(\d+)\/exclusoes-origem$/, () => ({ itens: [], freio: { fracao: 0.3, minimo: 5 } })],
];

/** Plano de contas: grupo atual de cada categoria e o que a leitura (IA ou regras) sugeriu. */
async function plano(e: EmpresaLocal) {
  const contas = await chamar<{ categoria: string; tipo: string; grupo: string; qtd: number; total: number }[]>("plano", { id: e.id });
  const sugerido: Record<string, string> = {};
  const lados = e.leituras.map((l) => l.grupos_do_tipo ?? {});
  const doLado = (c: { categoria: string; tipo: string }) => lados.find((g) => g[c.tipo]?.[c.categoria])?.[c.tipo][c.categoria] ?? sugerido[c.categoria];
  for (const r of e.leituras.flatMap((l) => l.classes)) {
    sugerido[r.categoria] ??= r.grupo;
    sugerido[r.rotulo] ??= r.grupo;
  }
  return {
    grupos: [...GRUPOS.map(([g]) => ({ grupo: g, rotulo: ROTULO_GRUPO[g] })), { grupo: "nao_classificado", rotulo: ROTULO_GRUPO.nao_classificado }],
    contas: contas.map((c, i) => ({
      id: i + 1,
      nome: c.categoria,
      tipo: c.tipo,
      grupo: c.grupo,
      rotulo_grupo: ROTULO_GRUPO[c.grupo] ?? c.grupo,
      manual: doLado(c) !== undefined && c.grupo !== doLado(c),
      sugerido: doLado(c) ?? c.grupo,
      lancamentos: c.qtd,
      total: c.total,
    })),
  };
}

let instalado = false;

/** Troca o fetch de /api pelas respostas locais. */
export function instalarServidorLocal() {
  if (instalado) return;
  instalado = true;
  guardarToken("navegador");
  const original = window.fetch.bind(window);
  const pronto = prepararMotor().then(carregarNoMotor);
  void obterIa();
  window.fetch = async (entrada: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof entrada === "string" ? entrada : entrada instanceof URL ? entrada.href : entrada.url;
    if (!url.startsWith("/api/")) return original(entrada, init);
    const u = new URL(url, "http://local");
    const metodo = (init?.method ?? "GET").toUpperCase();
    let corpo: unknown = undefined;
    if (typeof init?.body === "string") {
      try {
        corpo = JSON.parse(init.body);
      } catch {
        corpo = undefined;
      }
    }
    try {
      await pronto;
      if (u.pathname === "/api/chat" && metodo === "POST") return chatLocal(corpo as never, init?.signal ?? undefined);
      for (const [mt, re, f] of rotas) {
        if (mt !== metodo) continue;
        const m = u.pathname.match(re);
        if (m) return resposta(200, await f(m, u.searchParams, corpo, init?.signal ?? undefined));
      }
      return resposta(409, { erro: SO_SERVIDOR });
    } catch (e) {
      if (e instanceof Recusa) return resposta(409, { erro: e.message, ...e.dados });
      if (e instanceof Http) return resposta(e.status, { erro: e.message });
      if (e instanceof ErroMotor) return resposta(422, { erro: e.message });
      return resposta(409, { erro: e instanceof Error ? e.message : String(e) });
    }
  };
}
