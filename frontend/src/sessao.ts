// Sessão do usuário: token guardado no navegador e enviado em toda chamada à API.

const CHAVE = "ledvia:sessao";
export const EVENTO_SAIR = "ledvia:sair";

export function token(): string | null {
  try {
    return localStorage.getItem(CHAVE);
  } catch {
    return null;
  }
}

export function guardarToken(t: string): void {
  try {
    localStorage.setItem(CHAVE, t);
  } catch {
    /* sem localStorage: a sessão vale só enquanto a aba estiver aberta */
  }
}

export function limparToken(): void {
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
