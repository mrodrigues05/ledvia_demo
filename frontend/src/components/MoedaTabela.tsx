import { moeda } from "../format";

/** R$ em tabela, com os centavos menores. O texto lido (leitor de tela, cópia) é o mesmo de `moeda`. */
export function Moeda({ v }: { v: number | null | undefined }) {
  const t = moeda(v);
  const i = t.lastIndexOf(",");
  if (i < 0) return <>{t}</>;
  return <>{t.slice(0, i)}<span className="centavos">{t.slice(i)}</span></>;
}
