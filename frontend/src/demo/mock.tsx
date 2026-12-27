// Demonstração estática da v1 (build com VITE_DEMO=1).
//
// O front-end é o mesmo; as chamadas a /api são respondidas com respostas
// gravadas do back-end real (scripts/demo/gravar.cjs), carregadas da pasta
// demo-dados: um arquivo geral e um por empresa, baixado quando ela é aberta. 
// Nada é gravado. Aprovar um mês vale até recarregar a página, para dar para percorrer a fila;
// as outras ações que mudam dados devolvem um aviso.
import type { Checklist } from "../api";
import { pendenciasSemServidor } from "../pendencias";
import { guardarToken } from "../sessao";

export const DEMO = import.meta.env.VITE_DEMO === "1";

type Papel = "socio" | "cliente";
interface Gravada {
  s: number;
  b: unknown;
}
type Respostas = Record<string, Gravada>;
interface Empresa {
  r: Respostas;
  sim: Record<string, unknown>;
}

/** Relatório em Excel gravado do servidor, em base64: um arquivo por empresa, baixado só no clique. */
interface Planilha {
  nome: string;
  previa: boolean;
  b64: string;
}

/** Página de conversa (WhatsApp, agenda ou e-mail). Vazio: o convite não aparece. */
const CONTATO = (import.meta.env.VITE_DEMO_CONTATO as string | undefined) ?? "";

let papel: Papel = "socio";
export function papelDemo(): Papel {
  return papel;
}

const SOMENTE_LEITURA = "Demonstração: nada é gravado. Na versão instalada, esta ação funciona normalmente.";

/** Meses aprovados nesta visita ("cliente|competência"); somem ao recarregar. */
const aprovados = new Map<string, { em: string; nota: string | null }>();
type Mes = { competencia: string; status: string };
function comAprovacao<T extends Mes>(id: string, f: T): T {
  const a = aprovados.get(`${id}|${f.competencia}`);
  return a ? { ...f, status: "revisado", revisado_por: "Sofia Martins", revisado_em: a.em, nota_revisao: a.nota } : f;
}
/** Aplica as aprovações da visita sobre a resposta gravada. */
function atualizar(url: string, b: unknown): unknown {
  if (aprovados.size === 0) return b;
  const id = /^\/api\/clientes\/(\d+)\/fechamentos$/.exec(url)?.[1];
  if (id) return (b as Mes[]).map((f) => comAprovacao(id, f));
  if (url.startsWith("/api/fechamentos/fila")) {
    const f = b as { competencia: string; itens: { cliente_id: number; status: string }[] };
    return { ...f, itens: f.itens.map((i) => (aprovados.has(`${i.cliente_id}|${f.competencia}`) ? { ...i, status: "revisado", revisado_por: "Sofia Martins" } : i)) };
  }
  const dia = /^\/api\/clientes\/(\d+)\/resultado-por-dia\?/.exec(url)?.[1];
  if (dia) {
    const r = b as { competencia: string; situacao: string; previa: boolean };
    return r.situacao === "completo" && aprovados.has(`${dia}|${r.competencia}`) ? { ...r, previa: false } : r;
  }
  if (url === "/api/carteira")
    return (b as { cliente_id: number; competencia: string }[]).map((l) => (aprovados.has(`${l.cliente_id}|${l.competencia}`) ? { ...l, fechamento: "revisado" } : l));
  return b;
}

function resposta(status: number, corpo: unknown): Response {
  if (status === 204 || corpo === undefined) return new Response(null, { status });
  return new Response(JSON.stringify(corpo), { status, headers: { "content-type": "application/json" } });
}

/** Chave da simulação: só um controle por vez foi gravado (os demais em zero). */
function chaveSimulacao(caminho: string, corpo: string | undefined): string | null {
  const id = caminho.split("/")[3];
  try {
    const p = JSON.parse(corpo ?? "{}");
    const c = p.cenario ?? {};
    const pct = (v: unknown) => Math.round(Number(v ?? 0) * 100);
    const aj = (g: string) => (c.ajustes ?? []).find((a: { grupo: string }) => a.grupo === g) ?? {};
    const desp = aj("despesas_operacionais");
    if (Number(desp.valor ?? 0) !== 0) return null;
    return [id, p.competencia, pct(c.receita_pct), c.custos_acompanham_receita !== false, pct(aj("custos").pct), pct(desp.pct)].join("|");
  } catch {
    return null;
  }
}

if (DEMO) {
  const original = window.fetch.bind(window);
  const baixados = new Map<string, Promise<unknown>>();
  const baixar = <T,>(nome: string): Promise<T> => {
    let p = baixados.get(nome);
    if (!p) {
      p = original(new URL(`demo-dados/${nome}.json`, document.baseURI)).then((r) => {
        if (!r.ok) throw new Error(`demo-dados/${nome}.json: ${r.status}`);
        return r.json();
      });
      // falha de rede não fica guardada: a próxima tentativa baixa de novo
      p.catch(() => baixados.delete(nome));
      baixados.set(nome, p);
    }
    return p as Promise<T>;
  };
  const empresaDe = (url: string) => /^\/api\/clientes\/(\d+)\//.exec(url)?.[1];
  void baixar("geral").catch(() => undefined);
  guardarToken("demonstracao");
  window.fetch = async (entrada: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof entrada === "string" ? entrada : entrada instanceof URL ? entrada.href : entrada.url;
    if (!url.startsWith("/api/")) return original(entrada, init);
    const metodo = (init?.method ?? "GET").toUpperCase();
    await new Promise((r) => setTimeout(r, 80));
    if (url === "/api/chat") {
      return resposta(503, { erro: "Na demonstração o assistente fica desligado: ele precisa do servidor e da chave da IA." });
    }
    if (metodo === "POST" && url.endsWith("/simulacao")) {
      const k = chaveSimulacao(url, typeof init?.body === "string" ? init.body : undefined);
      const r = k ? (await baixar<Empresa>(`empresa-${empresaDe(url)}`)).sim[k] : undefined;
      return r
        ? resposta(200, r)
        : resposta(409, { erro: "Na demonstração foram gravados cenários com um controle por vez (os outros em 0%) e sem nova despesa. Clique em Zerar e mova um controle." });
    }
    if (metodo === "POST" && url === "/api/logout") return resposta(204, undefined);
    const revisao = /^\/api\/clientes\/(\d+)\/fechamentos\/([\d-]+)\/revisao$/.exec(url);
    if (revisao) {
      const [, cli, comp] = revisao;
      const lista = (await baixar<Empresa>(`empresa-${cli}`)).r[`/api/clientes/${cli}/fechamentos`]?.b as Mes[] | undefined;
      const f = lista?.find((x) => x.competencia === comp);
      if (f && metodo === "POST") {
        const { nota } = JSON.parse(typeof init?.body === "string" ? init.body : "{}");
        aprovados.set(`${cli}|${comp}`, { em: new Date().toISOString().slice(0, 19).replace("T", " "), nota: nota ?? null });
        return resposta(200, { ...comAprovacao(cli, f), avisos_enfileirados: null });
      }
      if (f && metodo === "DELETE" && aprovados.delete(`${cli}|${comp}`)) return resposta(200, f);
    }
    if (metodo !== "GET") return resposta(409, { erro: SOMENTE_LEITURA });
    const planilha = /^\/api\/clientes\/(\d+)\/fechamentos\/([\d-]+)\/exportar$/.exec(url);
    if (planilha) {
      const [, cli, comp] = planilha;
      const gravadas = await baixar<Record<string, Planilha>>(`excel-${cli}`).catch(() => ({}) as Record<string, Planilha>);
      const p = gravadas[aprovados.has(`${cli}|${comp}`) ? `${comp}|aprovado` : comp];
      if (!p || (papel === "cliente" && p.previa)) return resposta(404, { erro: "A planilha deste mês não foi gravada na demonstração (tente outro mês)." });
      return new Response(Uint8Array.from(atob(p.b64), (c) => c.charCodeAt(0)), { status: 200, headers: { "content-disposition": `attachment; filename="${p.nome}"` } });
    }
    if (url === "/api/escritorio/marca/logo") {
      const l = await baixar<{ tipo: string; b64: string }>("logo");
      return new Response(Uint8Array.from(atob(l.b64), (c) => c.charCodeAt(0)), { status: 200, headers: { "content-type": l.tipo } });
    }
    if (/^\/api\/clientes\/\d+\/exclusao$/.test(url)) return resposta(200, { arquivos_com_outras_empresas: [] });
    const id = empresaDe(url);
    const g = papel === "cliente" ? (await baixar<Respostas>("cliente"))[url] : id ? (await baixar<Empresa>(`empresa-${id}`)).r[url] : (await baixar<Respostas>("geral"))[url];
    if (g && papel === "cliente" && id && url.endsWith("/fechamentos") && aprovados.size > 0) {
      // o mês aprovado nesta visita aparece para o cliente, como no sistema de verdade
      const todos = ((await baixar<Empresa>(`empresa-${id}`)).r[url]?.b ?? []) as Mes[];
      const jaVe = new Set((g.b as Mes[]).map((f) => f.competencia));
      return resposta(200, [...todos.filter((f) => aprovados.has(`${id}|${f.competencia}`) && !jaVe.has(f.competencia)).map((f) => comAprovacao(id, f)), ...(g.b as Mes[])]);
    }
    // gravação anterior à rota: a lista sai do checklist e da DRE já gravados
    const pend = /^\/api\/clientes\/(\d+)\/fechamentos\/([\d-]+)\/pendencias$/.exec(url);
    if (!g && pend) {
      const { r } = await baixar<Empresa>(`empresa-${pend[1]}`);
      const f = (r[`/api/clientes/${pend[1]}/fechamentos`]?.b as { competencia: string; metricas: { dre: { grupo: string; valor: number }[] } }[] | undefined)?.find((x) => x.competencia === pend[2]);
      const ch = r[`/api/clientes/${pend[1]}/checklist?competencia=${pend[2]}`];
      return resposta(200, pendenciasSemServidor(f?.metricas.dre ?? [], ch?.s === 200 ? (ch.b as Checklist) : null));
    }
    if (g) return resposta(g.s, g.s === 200 ? atualizar(url, g.b) : g.b);
    return resposta(404, { erro: "Esta combinação não foi gravada na demonstração (tente outro mês ou outra tela)." });
  };
}

/** Faixa da demonstração: avisa que é uma demo e troca entre a visão do escritório e a do cliente. */
export function BarraDemo({ papel: atual, aoTrocar }: { papel: Papel; aoTrocar: (p: Papel) => void }) {
  const trocar = (p: Papel) => {
    papel = p;
    aoTrocar(p);
  };
  return (
    <div className="barra-demo" role="note">
      <span>
        <strong>Demonstração</strong> com dados fictícios
      </span>
      <span className="barra-demo-papeis" role="group" aria-label="Ver como">
        <button type="button" className={atual === "socio" ? "ativo" : ""} aria-pressed={atual === "socio"} onClick={() => trocar("socio")}>
          Escritório
        </button>
        <button type="button" className={atual === "cliente" ? "ativo" : ""} aria-pressed={atual === "cliente"} onClick={() => trocar("cliente")}>
          Cliente
        </button>
      </span>
      {CONTATO && (
        <a className="barra-demo-contato" href={CONTATO} target="_blank" rel="noreferrer">
          Conversar 20 minutos
        </a>
      )}
    </div>
  );
}
