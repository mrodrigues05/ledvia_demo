// Demonstração estática da v1 (build com VITE_DEMO=1).
//
// O front-end é o mesmo; as chamadas a /api são respondidas com respostas
// gravadas do back-end real (scripts/demo/gravar.cjs), carregadas de
// demo-dados.json. Nada é gravado: ações que mudam dados devolvem um aviso.
import { guardarToken } from "../sessao";

export const DEMO = import.meta.env.VITE_DEMO === "1";

type Papel = "socio" | "cliente";
interface Gravada {
  s: number;
  b: unknown;
}
interface Dados {
  socio: Record<string, Gravada>;
  cliente: Record<string, Gravada>;
  sim: Record<string, unknown>;
}

let papel: Papel = "socio";
export function papelDemo(): Papel {
  return papel;
}

const SOMENTE_LEITURA = "Demonstração: nada é gravado. Na versão instalada, esta ação funciona normalmente.";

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
  const carregado: Promise<Dados> = original(new URL("demo-dados.json", document.baseURI)).then((r) => r.json());
  guardarToken("demonstracao");
  window.fetch = async (entrada: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof entrada === "string" ? entrada : entrada instanceof URL ? entrada.href : entrada.url;
    if (!url.startsWith("/api/")) return original(entrada, init);
    const d = await carregado;
    const metodo = (init?.method ?? "GET").toUpperCase();
    await new Promise((r) => setTimeout(r, 80));
    if (url === "/api/chat") {
      return resposta(503, { erro: "Na demonstração o assistente fica desligado: ele precisa do servidor e da chave da IA." });
    }
    if (metodo === "POST" && url.endsWith("/simulacao")) {
      const k = chaveSimulacao(url, typeof init?.body === "string" ? init.body : undefined);
      const r = k ? d.sim[k] : undefined;
      return r
        ? resposta(200, r)
        : resposta(409, { erro: "Na demonstração foram gravados cenários com um controle por vez (os outros em 0%) e sem nova despesa. Clique em Zerar e mova um controle." });
    }
    if (metodo === "POST" && url === "/api/logout") return resposta(204, undefined);
    if (metodo !== "GET") return resposta(409, { erro: SOMENTE_LEITURA });
    const g = d[papel][url];
    if (g) return resposta(g.s, g.b);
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
        <strong>Demonstração da v1</strong> · dados fictícios gravados do sistema real · nada é salvo
      </span>
      <span className="barra-demo-papeis" role="group" aria-label="Ver como">
        <button type="button" className={atual === "socio" ? "ativo" : ""} aria-pressed={atual === "socio"} onClick={() => trocar("socio")}>
          Escritório (sócia)
        </button>
        <button type="button" className={atual === "cliente" ? "ativo" : ""} aria-pressed={atual === "cliente"} onClick={() => trocar("cliente")}>
          Cliente final
        </button>
      </span>
    </div>
  );
}
