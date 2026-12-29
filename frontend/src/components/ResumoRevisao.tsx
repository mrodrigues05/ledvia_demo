import { Fragment } from "react";
import { Link } from "react-router-dom";
import { Check, Eye, Sparkles, type LucideIcon } from "lucide-react";
import type { LinhaRevisao, ResumoRevisao as TResumo } from "../api";
import { moeda } from "../format";

/** Cor só no que pede atenção: "Olhe aqui" fica âmbar quando aponta algum item. */
function Linha({ rotulo, l, forte, I, tom }: { rotulo: string; l: LinhaRevisao; forte?: boolean; I: LucideIcon; tom: string }) {
  return (
    <div className={`rr-${tom}${forte ? " forte" : ""}`}>
      <dt><span className="rr-icone" aria-hidden="true"><I size={14} strokeWidth={2} /></span>{rotulo}</dt>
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
      <Linha rotulo="Decidi" l={r.decidi} I={Check} tom="bom" />
      <Linha rotulo="Supus" l={r.supus} I={Sparkles} tom="neutro" />
      <Linha rotulo="Olhe aqui" l={r.olhe} I={Eye} tom={r.olhe.partes.length > 0 ? "atencao" : "neutro"} forte />
    </dl>
  );
}
