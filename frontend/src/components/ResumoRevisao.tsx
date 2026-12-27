import { Fragment } from "react";
import { Link } from "react-router-dom";
import type { LinhaRevisao, ResumoRevisao as TResumo } from "../api";
import { moeda } from "../format";

function Linha({ rotulo, l, forte }: { rotulo: string; l: LinhaRevisao; forte?: boolean }) {
  return (
    <div className={forte ? "forte" : undefined}>
      <dt>{rotulo}</dt>
      <dd>
        {l.partes.map((p, i) => (
          <Fragment key={p.link}>
            {i > 0 && " · "}
            {p.centavos > 0 && <><span className="num">{moeda(p.centavos / 100)}</span> </>}
            <Link to={p.link}>{p.texto}</Link>
          </Fragment>
        ))}
        {l.detalhe && <span className="suave">{l.partes.length > 0 ? ` (${l.detalhe})` : l.detalhe}</span>}
      </dd>
    </div>
  );
}

/** As três linhas do rascunho: o que o sistema decidiu, o que supôs e o que olhar primeiro. Tudo vem pronto do servidor. */
export function ResumoRevisao({ r }: { r: TResumo }) {
  return (
    <dl className="resumo-revisao" aria-label="Resumo para revisar">
      <Linha rotulo="Decidi" l={r.decidi} />
      <Linha rotulo="Supus" l={r.supus} />
      <Linha rotulo="Olhe aqui" l={r.olhe} forte />
    </dl>
  );
}
