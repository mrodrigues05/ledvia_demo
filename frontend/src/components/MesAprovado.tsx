import { useMemo } from "react";
import { api, type Fechamento, type Resumo } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, diaMes, moeda as moedaBr } from "../format";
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
    return { pronto: !ehCliente || r.dados !== null || r.erro !== null, ultimo: meses.at(-1) ?? "", previa: (c: string) => ehCliente && !!c && !meses.includes(c), aprovados: r.dados ?? [] };
  }, [r.dados, r.erro, ehCliente]);
}

/** O resumo com os números aprovados: o que muda na base depois da aprovação não vale como revisado. */
export function comoAprovado(r: Resumo, fechamentos: Fechamento[]): { resumo: Resumo; mudou: boolean } {
  const fechamento = (c: string) => fechamentos.find((f) => f.status === "revisado" && f.competencia === c);
  const aprovado = (c: string) => fechamento(c)?.metricas;
  const serie = r.serie.map((p) => {
    const a = aprovado(p.competencia);
    return a ? { ...p, receita: a.receita ?? p.receita, despesa: a.despesa ?? p.despesa, resultado: a.resultado } : p;
  });
  const m = aprovado(r.competencia);
  if (!m) return { resumo: { ...r, serie }, mudou: false };
  const resumo: Resumo = {
    ...r,
    serie,
    receita: m.receita ?? r.receita,
    despesa: m.despesa ?? r.despesa,
    resultado: m.resultado,
    margem: m.margem ?? r.margem,
    caixa_entradas: m.caixa.entradas,
    caixa_saidas: m.caixa.saidas,
    a_receber_vencido: m.a_receber_vencido.valor,
    a_pagar_vencido: m.a_pagar_vencido.valor,
  };
  // o servidor compara também as linhas da DRE; sem a resposta dele, só os totais
  const depois = fechamento(r.competencia)?.mudou_depois;
  if (depois) return { resumo, mudou: depois.dre || depois.caixa };
  return { resumo, mudou: (["receita", "despesa", "resultado", "caixa_entradas", "caixa_saidas"] as const).some((k) => Math.abs(resumo[k] - r[k]) >= 0.005) };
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

/** Mês reaberto e aprovado de novo: "Corrigido em 10/12: de R$ X para R$ Y.", com o motivo se houver. */
export function textoCorrecao(f: Fechamento): string | null {
  if (f.status !== "revisado" || !f.correcao) return null;
  // espaço inseparável: no celular "R$" não fica numa linha e o número na outra
  const moeda = (v: number) => moedaBr(v).replace(/ /g, "\u00a0");
  const { resultado_antes: antes } = f.correcao;
  const igual = Math.abs(antes - f.metricas.resultado) < 0.005;
  const conta = igual ? `reaberto e aprovado de novo com o mesmo resultado, ${moeda(antes)}` : `de ${moeda(antes)} para ${moeda(f.metricas.resultado)}`;
  return `Corrigido em ${diaMes(f.revisado_em)}: ${conta}.${f.nota_revisao ? ` Motivo: “${f.nota_revisao}”` : ""}`;
}

export function AvisoCorrecao({ f }: { f: Fechamento }) {
  const t = textoCorrecao(f);
  if (!t) return null;
  return (
    <p className="aviso-correcao" role="status">
      <Icone nome="sync" tamanho={16} />
      <span>{t}</span>
    </p>
  );
}
