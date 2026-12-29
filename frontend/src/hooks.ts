import { useCallback, useEffect, useRef, useState } from "react";
import { textoErro } from "./api";

export interface Assincrono<T> {
  dados: T | null;
  carregando: boolean;
  erro: string | null;
  recarregar: () => void;
  definir: (f: (atual: T | null) => T | null) => void;
}

/** Carrega dados quando `deps` mudam; ignora respostas obsoletas. `fn` null = não carregar. */
export function useAssincrono<T>(fn: (() => Promise<T>) | null, deps: unknown[]): Assincrono<T> {
  const [dados, setDados] = useState<T | null>(null);
  const [carregando, setCarregando] = useState(fn !== null);
  const [erro, setErro] = useState<string | null>(null);
  const [versao, setVersao] = useState(0);
  const seq = useRef(0);

  useEffect(() => {
    if (!fn) {
      setCarregando(false);
      return;
    }
    const meu = ++seq.current;
    setCarregando(true);
    setErro(null);
    fn().then(
      (d) => {
        if (meu !== seq.current) return;
        setDados(d);
        setCarregando(false);
      },
      (e) => {
        if (meu !== seq.current) return;
        setErro(textoErro(e));
        setCarregando(false);
      },
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, versao]);

  const recarregar = useCallback(() => setVersao((v) => v + 1), []);
  return { dados, carregando, erro, recarregar, definir: setDados };
}

/**
 * Consulta leve a cada `ms` (só com a aba visível) e ao voltar o foco: quando a marca muda
 * (o cliente respondeu, por exemplo), chama `aoMudar`. A primeira leitura só guarda a marca.
 */
export function useAtualizarSozinho(consulta: (() => Promise<string>) | null, aoMudar: () => void, deps: unknown[], ms = 30_000) {
  const mudou = useRef(aoMudar);
  mudou.current = aoMudar;
  useEffect(() => {
    if (!consulta) return;
    return vigiar(consulta, () => mudou.current(), ms);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, ms]);
}

/** O laço de `useAtualizarSozinho`, fora do React (testável): devolve a função que para. */
export function vigiar(consulta: () => Promise<string>, aoMudar: () => void, ms: number): () => void {
  let ultima: string | null = null;
  let vivo = true;
  const olhar = () => {
    if (document.visibilityState !== "visible") return;
    consulta().then(
      (marca) => {
        if (!vivo) return;
        if (ultima !== null && marca !== ultima) aoMudar();
        ultima = marca;
      },
      () => {},
    );
  };
  olhar();
  const t = setInterval(olhar, ms);
  window.addEventListener("focus", olhar);
  document.addEventListener("visibilitychange", olhar);
  return () => {
    vivo = false;
    clearInterval(t);
    window.removeEventListener("focus", olhar);
    document.removeEventListener("visibilitychange", olhar);
  };
}
