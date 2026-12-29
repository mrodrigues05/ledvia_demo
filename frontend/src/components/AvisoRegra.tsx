// Aviso da validade das regras ao lado de um valor calculado. Na conta ("ver a conta"), uma linha
// por regra que venceu, vence em 30 dias ou está a confirmar, com a data e a fonte. No valor, só um
// selo quando alguma regra venceu. O cliente final não vê o detalhe técnico: vê que a estimativa
// está em revisão pelo escritório.
import { avisosDasFormulas, usePacoteRegras, type Periodo } from "../validade";
import { Icone } from "./Icone";
import { Badge } from "./ui";

/** Uma linha curta por regra, para dentro do "ver a conta". `formulas` = ids de motor/src/formulas.rs. */
type Props = {
  formulas: string[];
  cliente?: boolean;
  /** A competência do valor mostrado (mês ou período). Sem ela, vale o mês de hoje. */
  competencia?: Periodo;
  /** `regras_afetadas` do resultado, quando o motor as dá. */
  afetadas?: number[];
};

export function AvisosDaConta({ formulas, cliente = false, competencia, afetadas }: Props) {
  const avisos = avisosDasFormulas(usePacoteRegras(), formulas, { competencia, afetadas });
  if (cliente || avisos.length === 0) return null;
  return (
    <ul className="regra-avisos" aria-label="Validade das regras usadas">
      {avisos.map((a) => (
        <li key={a.numero} className={a.vencida ? "regra-vencida" : undefined}>
          <Icone nome={a.vencida ? "alerta" : "info"} tamanho={13} />
          <span>
            {a.texto}
            {a.fonte && <> · <a href={a.fonte.url} target="_blank" rel="noreferrer" title={a.fonte.nome}>ver fonte</a></>}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** Selo discreto no valor, só quando uma regra usada venceu para a competência do valor. */
export function SeloRegra({ formulas, cliente = false, competencia, afetadas }: Props) {
  const vencidas = avisosDasFormulas(usePacoteRegras(), formulas, { competencia, afetadas }).filter((a) => a.vencida);
  if (vencidas.length === 0) return null;
  if (cliente) return <small className="regra-revisao">estimativa, em revisão pelo escritório</small>;
  const numeros = vencidas.map((a) => a.numero).join(", ");
  return (
    <span className="regra-selo" title={vencidas.map((a) => a.texto).join("\n")}>
      <Badge tom="atencao">{vencidas.every((a) => !a.fora) ? (vencidas.length === 1 ? `regra ${numeros} vencida` : `regras ${numeros} vencidas`) : `${vencidas.length === 1 ? "regra" : "regras"} ${numeros} fora da validade`}</Badge>
    </span>
  );
}
