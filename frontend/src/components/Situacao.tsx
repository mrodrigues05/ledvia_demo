import { CircleCheck, CircleDashed, CircleDot } from "lucide-react";

export type SituacaoMes = "sem_fechamento" | "rascunho" | "revisado";

const ROTULO: Record<SituacaoMes, string> = { sem_fechamento: "Não gerado", rascunho: "Para revisar", revisado: "Revisado" };
const ICONE = { sem_fechamento: CircleDashed, rascunho: CircleDot, revisado: CircleCheck } as const;

/** Situação do mês de um cliente: círculo vazio, meio cheio ou cheio, sempre com o texto.
 * `selo`: cor de fundo, ícone e rótulo (a carteira). */
export function Situacao({ s, selo }: { s: SituacaoMes; selo?: boolean }) {
  if (selo) {
    const I = ICONE[s];
    return (
      <span className={`selo-st selo-${s}`}>
        <I size={13} strokeWidth={2} aria-hidden className="icone" />
        {ROTULO[s]}
      </span>
    );
  }
  return <span className={`st st-${s}`}>{ROTULO[s]}</span>;
}
