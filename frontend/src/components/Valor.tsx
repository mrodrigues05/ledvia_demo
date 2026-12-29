import NumberFlow from "@number-flow/react";
import { moeda } from "../format";

const FORMATO = { style: "currency", currency: "BRL" } as const;

/** Valor em R$ que rola até o número novo (centavos menores). O texto para leitor de tela e testes é o de `moeda`. */
export function ValorAnimado({ v }: { v: number | null | undefined }) {
  if (v === null || v === undefined || Number.isNaN(v)) return <>{moeda(v)}</>;
  return (
    <span className="valor-animado">
      <span className="valor-texto">{moeda(v)}</span>
      <NumberFlow value={v === 0 ? 0 : v} locales="pt-BR" format={FORMATO} respectMotionPreference aria-hidden="true" />
    </span>
  );
}

/** Contagem que rola até o número novo. O texto para leitor de tela e testes é o número simples. */
export function NumeroAnimado({ v }: { v: number }) {
  return (
    <span className="valor-animado">
      <span className="valor-texto">{v}</span>
      <NumberFlow value={v} locales="pt-BR" respectMotionPreference aria-hidden="true" />
    </span>
  );
}
