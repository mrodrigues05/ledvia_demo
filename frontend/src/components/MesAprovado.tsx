import { useMemo } from "react";
import { api } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia } from "../format";
import { useAcesso } from "./Acesso";
import { Icone } from "./Icone";

/** Meses já aprovados pelo contador. O cliente abre no último deles; para o escritório não há trava. */
export function useMesAprovado() {
  const { cliente } = useEstado();
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const id = cliente?.id ?? null;
  const r = useAssincrono(ehCliente && id !== null ? () => api.fechamentos(id) : null, [ehCliente, id]);
  return useMemo(() => {
    const meses = (r.dados ?? []).filter((f) => f.status === "revisado").map((f) => f.competencia).sort();
    return { pronto: !ehCliente || r.dados !== null || r.erro !== null, ultimo: meses.at(-1) ?? "", previa: (c: string) => ehCliente && !!c && !meses.includes(c) };
  }, [r.dados, r.erro, ehCliente]);
}

/** Aviso de mês que o contador ainda não aprovou. */
export function AvisoPrevia({ comp }: { comp: string }) {
  return (
    <p className="aviso-previa" role="status">
      <Icone nome="info" tamanho={16} />
      <span><strong>Prévia de {competencia(comp)}, ainda não revisada pelo seu contador.</strong> Os valores podem mudar até o fechamento.</span>
    </p>
  );
}
