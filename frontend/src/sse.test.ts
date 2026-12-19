import { describe, expect, it } from "vitest";
import { ParserSSE, lerSSE, type EventoSSE } from "./sse";

function tudo(pedacos: string[]): EventoSSE[] {
  const p = new ParserSSE();
  const out: EventoSSE[] = [];
  for (const c of pedacos) out.push(...p.push(c));
  out.push(...p.end());
  return out;
}

const FLUXO =
  'event: passo\ndata: {"ferramenta":"consultar_sql","resumo":"12 linhas"}\n\n' +
  'event: resposta\ndata: {"texto":"Olá **mundo**"}\n\n' +
  "event: fim\ndata: {}\n\n";

describe("ParserSSE", () => {
  it("lê eventos completos", () => {
    const evs = tudo([FLUXO]);
    expect(evs.map((e) => e.event)).toEqual(["passo", "resposta", "fim"]);
    expect(JSON.parse(evs[1].data)).toEqual({ texto: "Olá **mundo**" });
  });

  it("aceita pedaços quebrados em qualquer posição", () => {
    const esperado = tudo([FLUXO]);
    for (let tam = 1; tam <= 7; tam++) {
      const pedacos: string[] = [];
      for (let i = 0; i < FLUXO.length; i += tam) pedacos.push(FLUXO.slice(i, i + tam));
      expect(tudo(pedacos)).toEqual(esperado);
    }
  });

  it("aceita CRLF, inclusive dividido entre pedaços", () => {
    const crlf = FLUXO.replace(/\n/g, "\r\n");
    expect(tudo([crlf])).toEqual(tudo([FLUXO]));
    const pedacos = crlf.split(/(?<=\r)/); // corta logo após cada \r
    expect(tudo(pedacos)).toEqual(tudo([FLUXO]));
  });

  it("junta múltiplas linhas data com \\n", () => {
    expect(tudo(["data: a\ndata: b\n\n"])).toEqual([{ event: "message", data: "a\nb" }]);
  });

  it("ignora comentários e linhas em branco sem dados", () => {
    expect(tudo([": keep-alive\n\n\nevent: fim\ndata: {}\n\n"])).toEqual([{ event: "fim", data: "{}" }]);
  });

  it("não mistura o nome do evento com o evento seguinte", () => {
    const evs = tudo(["event: passo\n\ndata: x\n\n"]);
    expect(evs).toEqual([{ event: "message", data: "x" }]);
  });

  it("preserva dois-pontos no valor e remove só um espaço inicial", () => {
    expect(tudo(['data:  {"a":"b:c"}\n\n'])[0].data).toBe(' {"a":"b:c"}');
  });

  it("despacha evento final sem linha em branco em end()", () => {
    expect(tudo(["event: fim\ndata: {}"])).toEqual([{ event: "fim", data: "{}" }]);
  });
});

describe("lerSSE", () => {
  it("decodifica UTF-8 dividido no meio de um caractere", async () => {
    const bytes = new TextEncoder().encode('event: resposta\ndata: {"texto":"Ação concluída"}\n\n');
    const meio = bytes.indexOf(0xc3) + 1; // no meio do "ç"
    const stream = new ReadableStream<Uint8Array>({
      start(c) {
        c.enqueue(bytes.slice(0, meio));
        c.enqueue(bytes.slice(meio));
        c.close();
      },
    });
    const evs: EventoSSE[] = [];
    await lerSSE(stream, (e) => evs.push(e));
    expect(evs).toHaveLength(1);
    expect(JSON.parse(evs[0].data).texto).toBe("Ação concluída");
  });
});
