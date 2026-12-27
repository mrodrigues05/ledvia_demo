import { Link } from "react-router-dom";
import type { Verificacao } from "../api";
import { Icone } from "./Icone";

/**
 * Selo da regra "a IA não calcula": quantos números do texto foram conferidos
 * contra os resultados do motor. Resposta segurada diz qual regra quebrou, sem
 * repetir o número.
 */
export function SeloConferencia({ v }: { v: Verificacao | null | undefined }) {
  if (!v) return null;
  const ok = v.nao_verificados.length === 0 && !v.segurada;
  const texto = v.segurada
    ? `Resposta da IA não mostrada: ${(v.regras ?? []).map((r) => r.nome).join(", ")}`
    : v.total === 0
      ? "Sem números no texto"
      : ok
        ? `${v.total} ${v.total === 1 ? "número conferido" : "números conferidos"} com o motor`
        : `${v.nao_verificados.length} de ${v.total} sem origem no motor: ${v.nao_verificados.join(", ")}`;
  return (
    <p className={`selo-conferencia ${ok ? "ok" : "alerta"}`} title="A IA não faz contas. Cada número do texto é conferido contra os resultados calculados pelo motor.">
      <Icone nome={ok ? "conferido" : "alerta"} tamanho={14} />
      <span>{texto}</span>
      <Link to="/formulas" className="selo-link">Como calculamos</Link>
    </p>
  );
}
