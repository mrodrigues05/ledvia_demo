// Sessão do usuário: token guardado no navegador e enviado em toda chamada à API.

const CHAVE = "ledvia:sessao";
export const EVENTO_SAIR = "ledvia:sair";

/** Cópia em memória: sem localStorage (navegação privada, página embutida), a sessão vale enquanto a aba estiver aberta. */
let emMemoria: string | null = null;

export function token(): string | null {
  try {
    return localStorage.getItem(CHAVE) ?? emMemoria;
  } catch {
    return emMemoria;
  }
}

export function guardarToken(t: string): void {
  emMemoria = t;
  try {
    localStorage.setItem(CHAVE, t);
  } catch {
    /* fica só em memória */
  }
}

export function limparToken(): void {
  emMemoria = null;
  try {
    localStorage.removeItem(CHAVE);
  } catch {
    /* nada a fazer */
  }
}

/** Cabeçalho de autorização para chamadas fora de `api.ts` (SSE do chat). */
export function cabecalhoAuth(): Record<string, string> {
  const t = token();
  return t ? { Authorization: `Bearer ${t}` } : {};
}

/** Sessão expirou ou foi encerrada: avisa a aplicação para voltar ao login. */
export function sessaoExpirou(): void {
  limparToken();
  window.dispatchEvent(new Event(EVENTO_SAIR));
}
