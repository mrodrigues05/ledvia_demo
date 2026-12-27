import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { api, textoErro, type Cliente, type Saude } from "./api";
import { aoMudar } from "./local/base";
import { token } from "./sessao";

const LOCAL = import.meta.env.VITE_LOCAL === "1";

/** Cliente selecionado: id, "todos" (visão do escritório — só no assistente) ou nenhum. */
export type Selecao = number | "todos" | null;

const CHAVE = "contabil-ia:cliente";

function lerSelecao(): Selecao {
  try {
    const v = localStorage.getItem(CHAVE);
    if (v === "todos") return "todos";
    const n = v ? Number(v) : NaN;
    return Number.isFinite(n) ? n : null;
  } catch {
    return null;
  }
}

interface Estado {
  clientes: Cliente[];
  carregandoClientes: boolean;
  erroClientes: string | null;
  recarregarClientes: () => Promise<Cliente[]>;
  selecao: Selecao;
  selecionar: (s: Selecao) => void;
  /** Cliente concreto selecionado (null se "todos" ou nenhum). */
  cliente: Cliente | null;
  saude: Saude | null;
  erroSaude: string | null;
}

const Ctx = createContext<Estado | null>(null);

/** Lista de clientes pedida na partida, junto com o usuário: uma ida à rede a menos até a primeira tela.
 * Só vale para a mesma sessão, para nunca mostrar a lista de outra pessoa. */
let partida: { sessao: string; lista: Promise<Cliente[]> } | null = null;
export function adiantarClientes(sessao: string): void {
  const lista = api.clientes();
  lista.catch(() => undefined);
  partida = { sessao, lista };
}
function buscarClientes(): Promise<Cliente[]> {
  const p = partida;
  partida = null;
  return p && p.sessao === token() ? p.lista : api.clientes();
}

export function ProvedorEstado({ children }: { children: ReactNode }) {
  const [clientes, setClientes] = useState<Cliente[]>([]);
  const [carregandoClientes, setCarregando] = useState(true);
  const [erroClientes, setErro] = useState<string | null>(null);
  const [selecao, setSelecao] = useState<Selecao>(lerSelecao);
  const [saude, setSaude] = useState<Saude | null>(null);
  const [erroSaude, setErroSaude] = useState<string | null>(null);

  const selecionar = useCallback((s: Selecao) => {
    setSelecao(s);
    try {
      if (s === null) localStorage.removeItem(CHAVE);
      else localStorage.setItem(CHAVE, String(s));
    } catch {
      /* sem localStorage */
    }
  }, []);

  const recarregarClientes = useCallback(async () => {
    setCarregando(true);
    try {
      const lista = await buscarClientes();
      setClientes(lista);
      setErro(null);
      return lista;
    } catch (e) {
      setErro(textoErro(e));
      return [];
    } finally {
      setCarregando(false);
    }
  }, []);

  useEffect(() => {
    void recarregarClientes();
    api.saude().then(
      (s) => {
        setSaude(s);
        setErroSaude(null);
      },
      (e) => setErroSaude(textoErro(e)),
    );
  }, [recarregarClientes]);

  // Versão no navegador: a lista de empresas muda quando uma planilha é enviada ou removida.
  useEffect(() => (LOCAL ? aoMudar(() => void api.clientes().then(setClientes, () => undefined)) : undefined), []);

  // Seleção inválida (cliente removido) ou vazia → primeiro cliente.
  // Na demonstração, a primeira empresa cadastrada: é a que tem a história completa.
  useEffect(() => {
    if (carregandoClientes || clientes.length === 0) return;
    if (selecao === "todos") return;
    if (selecao === null || !clientes.some((c) => c.id === selecao)) selecionar(import.meta.env.VITE_DEMO === "1" ? Math.min(...clientes.map((c) => c.id)) : clientes[0].id);
  }, [clientes, carregandoClientes, selecao, selecionar]);

  const cliente = useMemo(
    () => (typeof selecao === "number" ? (clientes.find((c) => c.id === selecao) ?? null) : null),
    [clientes, selecao],
  );

  const valor: Estado = {
    clientes,
    carregandoClientes,
    erroClientes,
    recarregarClientes,
    selecao,
    selecionar,
    cliente,
    saude,
    erroSaude,
  };
  return <Ctx.Provider value={valor}>{children}</Ctx.Provider>;
}

export function useEstado(): Estado {
  const v = useContext(Ctx);
  if (!v) throw new Error("useEstado fora do ProvedorEstado");
  return v;
}

/** A IA responde neste ambiente? Enquanto a saúde não chega, assume que sim
 * (evita piscar); na demonstração gravada, as respostas já vêm prontas. */
export function useIaLigada(): boolean {
  const { saude } = useEstado();
  return import.meta.env.VITE_DEMO === "1" || saude === null || saude.ia_configurada;
}
