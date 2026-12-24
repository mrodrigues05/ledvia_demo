// Erros da tela vão para o nosso servidor (POST /api/publico/erros-tela), que tira dados pessoais e
// repassa ao rastreador de erros (Sentry). Nada de SDK de terceiro no navegador: a página fica leve e
// nenhum dado da tela sai direto do computador do contador.
import { DEMO } from "./demo/mock";
import { LOCAL } from "./local/servidor";

const enviados = new Set<string>();
const MAX_POR_PAGINA = 10;

export function reportarErro(erro: unknown, origem: string) {
  if (DEMO || LOCAL || typeof fetch === "undefined") return;
  const e = erro instanceof Error ? erro : new Error(String(erro));
  const mensagem = (e.message || "erro sem mensagem").slice(0, 500);
  // o mesmo erro repetido em laço só vai uma vez
  if (enviados.has(mensagem) || enviados.size >= MAX_POR_PAGINA) return;
  enviados.add(mensagem);
  const corpo = JSON.stringify({ mensagem, pilha: (e.stack ?? "").slice(0, 3000), rota: location.pathname, origem });
  void fetch("/api/publico/erros-tela", { method: "POST", headers: { "Content-Type": "application/json" }, body: corpo, keepalive: true }).catch(() => undefined);
}

export function instalarRelatorioDeErros() {
  if (typeof window === "undefined") return;
  window.addEventListener("error", (ev) => reportarErro(ev.error ?? ev.message, "janela"));
  window.addEventListener("unhandledrejection", (ev) => reportarErro(ev.reason, "promessa"));
}
