// Motor de cálculo (Rust compilado para WebAssembly) rodando no navegador.
//
// Toda conta da Ledvia sai daqui: leitura da planilha, DRE, fechamento, FP&A,
// Simples, cenários, conferência dos números da IA. A página só chama `chamar`
// com JSON e recebe JSON. O motor não tem dependências de JavaScript; os
// imports que a biblioteca de planilhas declara nunca são chamados, então
// recebem funções vazias.

interface Exportacoes {
  memory: WebAssembly.Memory;
  alocar(n: number): number;
  liberar(p: number, n: number): void;
  entregar_bytes(p: number, n: number): void;
  chamar(p: number, n: number): number;
}

let modulo: Promise<WebAssembly.Module> | null = null;
let instancia: Exportacoes | null = null;
/** Chamado depois de reiniciar o motor (após um erro fatal), para recarregar os livros. */
let aoReiniciar: ((chamar: (op: string, args?: Record<string, unknown>) => unknown) => void) | null = null;

const enc = new TextEncoder();
const dec = new TextDecoder();

function carregarModulo(): Promise<WebAssembly.Module> {
  if (!modulo) {
    const url = new URL("motor.wasm", document.baseURI);
    modulo = fetch(url)
      .then((r) => {
        if (!r.ok) throw new Error(`não consegui carregar o motor (${r.status})`);
        return r.arrayBuffer();
      })
      .then((b) => WebAssembly.compile(b));
    modulo.catch(() => (modulo = null));
  }
  return modulo;
}

function instanciar(mod: WebAssembly.Module): Exportacoes {
  const imports: Record<string, Record<string, () => number>> = {};
  for (const i of WebAssembly.Module.imports(mod)) {
    (imports[i.module] ??= {})[i.name] = i.name.includes("throw")
      ? () => {
          throw new Error("motor: chamada inesperada");
        }
      : () => 0;
  }
  return new WebAssembly.Instance(mod, imports as WebAssembly.Imports).exports as unknown as Exportacoes;
}

function chamarSincrono(x: Exportacoes, op: string, args: Record<string, unknown> = {}, bytes?: Uint8Array): unknown {
  if (bytes) {
    const p = x.alocar(bytes.length);
    new Uint8Array(x.memory.buffer, p, bytes.length).set(bytes);
    x.entregar_bytes(p, bytes.length);
  }
  const b = enc.encode(JSON.stringify({ op, ...args }));
  const p = x.alocar(b.length);
  new Uint8Array(x.memory.buffer, p, b.length).set(b);
  const r = x.chamar(p, b.length);
  const n = new DataView(x.memory.buffer).getUint32(r, true);
  const texto = dec.decode(new Uint8Array(x.memory.buffer, r + 4, n));
  x.liberar(r, n + 4);
  const out = JSON.parse(texto) as { ok: boolean; valor?: unknown; erro?: string };
  if (!out.ok) throw new ErroMotor(out.erro ?? "erro no motor");
  return out.valor;
}

export class ErroMotor extends Error {}

export function definirAoReiniciar(f: typeof aoReiniciar) {
  aoReiniciar = f;
}

/** Garante o motor carregado (chame cedo para não esperar no primeiro clique). */
export async function prepararMotor(): Promise<void> {
  if (instancia) return;
  const mod = await carregarModulo();
  if (!instancia) {
    instancia = instanciar(mod);
    aoReiniciar?.((op, args) => chamarSincrono(instancia!, op, args));
  }
}

/** Chama uma operação do motor. Um erro fatal reinicia o motor e recarrega os livros. */
export async function chamar<T = unknown>(op: string, args: Record<string, unknown> = {}, bytes?: Uint8Array): Promise<T> {
  await prepararMotor();
  try {
    return chamarSincrono(instancia!, op, args, bytes) as T;
  } catch (e) {
    if (e instanceof ErroMotor) throw e;
    // trap (panic): a instância fica inutilizável; recria e recarrega os livros
    instancia = null;
    await prepararMotor();
    throw new ErroMotor(`o motor encontrou um erro interno em "${op}" e foi reiniciado`);
  }
}
