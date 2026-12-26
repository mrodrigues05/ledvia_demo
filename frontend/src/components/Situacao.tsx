export type SituacaoMes = "sem_fechamento" | "rascunho" | "revisado";

const ROTULO: Record<SituacaoMes, string> = { sem_fechamento: "Não gerado", rascunho: "Para revisar", revisado: "Revisado" };

/** Situação do mês de um cliente: círculo vazio, meio cheio ou cheio, sempre com o texto. */
export function Situacao({ s }: { s: SituacaoMes }) {
  return <span className={`st st-${s}`}>{ROTULO[s]}</span>;
}
