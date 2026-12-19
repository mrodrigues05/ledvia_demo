// Parser SSE incremental (text/event-stream) para respostas de POST lidas via fetch.

export interface EventoSSE {
  event: string;
  data: string;
  id?: string;
}

/**
 * Parser incremental: alimente com pedaços de texto em qualquer fronteira
 * (inclusive no meio de uma linha ou de um "\r\n") e receba os eventos completos.
 */
export class ParserSSE {
  private buffer = "";
  private evento = "";
  private dados: string[] = [];
  private id: string | undefined;
  private crPendente = false;

  push(pedaco: string): EventoSSE[] {
    const saida: EventoSSE[] = [];
    let texto = pedaco;
    // "\r" no fim do pedaço anterior seguido de "\n" neste: mesma quebra de linha.
    if (this.crPendente && texto.startsWith("\n")) texto = texto.slice(1);
    this.crPendente = false;
    this.buffer += texto;

    let inicio = 0;
    for (let i = 0; i < this.buffer.length; i++) {
      const c = this.buffer[i];
      if (c !== "\n" && c !== "\r") continue;
      const linha = this.buffer.slice(inicio, i);
      if (c === "\r") {
        if (i + 1 < this.buffer.length) {
          if (this.buffer[i + 1] === "\n") i++;
        } else {
          this.crPendente = true;
        }
      }
      inicio = i + 1;
      const ev = this.linha(linha);
      if (ev) saida.push(ev);
    }
    this.buffer = this.buffer.slice(inicio);
    return saida;
  }

  /** Finaliza o fluxo; despacha um evento pendente sem linha em branco final. */
  end(): EventoSSE[] {
    const saida: EventoSSE[] = [];
    if (this.buffer) {
      const ev = this.linha(this.buffer);
      this.buffer = "";
      if (ev) saida.push(ev);
    }
    const ev = this.despachar();
    if (ev) saida.push(ev);
    return saida;
  }

  private linha(linha: string): EventoSSE | null {
    if (linha === "") return this.despachar();
    if (linha.startsWith(":")) return null; // comentário / keep-alive
    const dp = linha.indexOf(":");
    let campo = linha;
    let valor = "";
    if (dp >= 0) {
      campo = linha.slice(0, dp);
      valor = linha.slice(dp + 1);
      if (valor.startsWith(" ")) valor = valor.slice(1);
    }
    switch (campo) {
      case "event":
        this.evento = valor;
        break;
      case "data":
        this.dados.push(valor);
        break;
      case "id":
        this.id = valor;
        break;
      default:
        break; // "retry" e campos desconhecidos são ignorados
    }
    return null;
  }

  private despachar(): EventoSSE | null {
    if (this.dados.length === 0) {
      this.evento = "";
      return null;
    }
    const ev: EventoSSE = { event: this.evento || "message", data: this.dados.join("\n") };
    if (this.id !== undefined) ev.id = this.id;
    this.evento = "";
    this.dados = [];
    return ev;
  }
}

/** Lê um corpo de resposta SSE e chama `aoEvento` para cada evento. */
export async function lerSSE(
  corpo: ReadableStream<Uint8Array>,
  aoEvento: (ev: EventoSSE) => void,
): Promise<void> {
  const leitor = corpo.getReader();
  const decoder = new TextDecoder("utf-8");
  const parser = new ParserSSE();
  try {
    for (;;) {
      const { value, done } = await leitor.read();
      if (done) break;
      for (const ev of parser.push(decoder.decode(value, { stream: true }))) aoEvento(ev);
    }
    const resto = decoder.decode();
    if (resto) for (const ev of parser.push(resto)) aoEvento(ev);
    for (const ev of parser.end()) aoEvento(ev);
  } finally {
    leitor.releaseLock();
  }
}
