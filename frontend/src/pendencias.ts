import type { Checklist, PendenciaMes, PendenciasMes } from "./api";
import { moeda, qtd } from "./format";

/** "Falta resolver 6 itens, R$ 36.226,00 em jogo" */
export function resumoPendencias(p: PendenciasMes): string {
  return `Falta resolver ${qtd(p.itens.length, "item", "itens")}${p.centavos > 0 ? `, ${moeda(p.centavos / 100)} em jogo` : ""}`;
}

/**
 * A mesma lista de `dados/src/aprovacao.rs`, para onde não há servidor: a versão no navegador
 * (sem checklist) e a demonstração gravada antes de a rota existir.
 */
export function pendenciasSemServidor(dre: { grupo: string; valor: number }[], checklist: Pick<Checklist, "itens"> | null): PendenciasMes {
  const semGrupo = ([
    ["nao_classificado_receita", "Receita sem grupo da DRE", "não entra na receita bruta nem no imposto estimado"],
    ["nao_classificado_despesa", "Despesa sem grupo da DRE", "não aparece em custos nem em despesas"],
  ] as const).flatMap(([grupo, titulo, detalhe]): PendenciaMes[] => {
    const centavos = Math.abs(Math.round((dre.find((l) => l.grupo === grupo)?.valor ?? 0) * 100));
    return centavos > 0 ? [{ origem: "sem_grupo", titulo, detalhe, centavos, link: "/plano-contas" }] : [];
  });
  // os dois itens do checklist que olham o mesmo dinheiro não entram de novo na soma
  const fora = new Set(["fechamento_revisado", ...(semGrupo.length > 0 ? ["plano_contas", "categorias"] : [])]);
  const itens = [
    ...semGrupo,
    ...(checklist?.itens ?? [])
      .filter((i) => i.situacao === "pendente" && !fora.has(i.automatica ?? ""))
      .map((i): PendenciaMes => ({
        origem: "checklist",
        titulo: i.titulo,
        detalhe: i.verificacao?.detalhe ?? i.descricao ?? "",
        centavos: i.verificacao?.centavos ?? 0,
        link: i.verificacao?.link ?? "/checklist",
      })),
  ];
  return { itens, centavos: itens.reduce((s, i) => s + i.centavos, 0) };
}
