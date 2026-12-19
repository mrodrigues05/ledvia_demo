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
