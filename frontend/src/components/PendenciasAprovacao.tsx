import { Link } from "react-router-dom";
import type { PendenciasMes } from "../api";
import { moeda } from "../format";
import { resumoPendencias } from "../pendencias";

/** O que falta no mês, com o valor, e a confirmação de quem aprova assim mesmo. */
export function PendenciasAprovacao({ p, confirmado, aoConfirmar }: { p: PendenciasMes; confirmado: boolean; aoConfirmar: (v: boolean) => void }) {
  if (p.itens.length === 0) return <p className="nota-campo">Nada por resolver no checklist nem em contas sem grupo.</p>;
  return (
    <section className="aprovar-pendencias" aria-label="O que falta neste mês">
      <strong>{resumoPendencias(p)}.</strong> O mesmo valor pode aparecer em mais de um item. Você decide se aprova assim mesmo.
      <ul>
        {p.itens.map((i, n) => (
          <li key={n}>
            <div>
              <Link to={i.link}>{i.titulo}</Link>
              {i.detalhe && <small>{i.detalhe}</small>}
            </div>
            {i.centavos > 0 && <span className="num">{moeda(i.centavos / 100)}</span>}
          </li>
        ))}
      </ul>
      <label className="nota-check">
        <input type="checkbox" checked={confirmado} onChange={(e) => aoConfirmar(e.target.checked)} />
        Vi o que falta e quero aprovar assim mesmo. A lista fica registrada na auditoria.
      </label>
    </section>
  );
}
