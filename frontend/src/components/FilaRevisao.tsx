import { useEffect, useRef } from "react";
import type { ItemFila } from "../api";
import { competencia, moeda, qtd } from "../format";
import { CaixaErro, Skeleton } from "./ui";

/** O que falta fazer neste cliente para o mês fechar. */
export function proximoPasso(i: ItemFila): string {
  if (i.status === "sem_fechamento") return i.sem_lancamento ? "Falta receber os dados do mês" : "Gerar o fechamento";
  if (i.status === "revisado") return "Revisado";
  if ((i.sem_grupo ?? 0) > 0) return `Dar grupo a ${moeda(i.sem_grupo ?? 0)}`;
  if (i.numeros_sem_origem > 0) return `Conferir ${qtd(i.numeros_sem_origem, "número sem origem", "números sem origem")}`;
  if (i.alertas_altos > 0) return `Ver ${qtd(i.alertas_altos, "alerta alto", "alertas altos")} e aprovar`;
  return "Conferir e aprovar";
}

/** Os clientes que faltam no mês, ao lado do fechamento aberto. */
export function FilaRevisao({ fila, comp, atual, aoAbrir }: { fila: { dados: { itens: ItemFila[] } | null; erro: string | null; recarregar: () => void }; comp: string; atual: number; aoAbrir: (id: number) => void }) {
  const itens = fila.dados?.itens ?? [];
  const faltam = itens.filter((i) => i.status !== "revisado");
  // o cliente aberto continua na lista depois de aprovado, para não sumir debaixo do cursor
  const lista = itens.filter((i) => i.status !== "revisado" || i.cliente_id === atual);
  // no celular a fila é uma faixa que rola: começa no cliente aberto
  const ul = useRef<HTMLUListElement>(null);
  const pronta = fila.dados !== null;
  useEffect(() => {
    const u = ul.current;
    const li = u?.querySelector<HTMLElement>(".ativo")?.parentElement;
    if (u && li) u.scrollLeft = li.offsetLeft - u.offsetLeft;
  }, [atual, pronta]);
  return (
    <aside className="fila-lado nao-imprimir" aria-label={`Para revisar em ${competencia(comp)}`}>
      <h2>Para revisar ({faltam.length})</h2>
      {fila.erro && <CaixaErro mensagem={fila.erro} aoTentar={fila.recarregar} />}
      {!fila.dados && !fila.erro && <Skeleton altura={180} />}
      {fila.dados && faltam.length === 0 && <p className="suave">Todos os clientes de {competencia(comp)} estão revisados.</p>}
      <ul ref={ul}>
        {lista.map((i) => (
          <li key={i.cliente_id}>
            <button type="button" className={i.cliente_id === atual ? "ativo" : ""} aria-current={i.cliente_id === atual ? "true" : undefined} onClick={() => aoAbrir(i.cliente_id)}>
              <strong>{i.cliente}</strong>
              <small>{proximoPasso(i)}</small>
            </button>
          </li>
        ))}
      </ul>
    </aside>
  );
}
