// Avisos do mês em curso: o que faltou, o que fugiu do padrão e venda sem nota, do maior valor para o
// menor. Detecção, valor e conta vêm do motor (`motor::avisos`); aqui só se mostra. Só para o escritório.

import { Link } from "react-router-dom";
import type { AvisosDoMes, ResumoAvisos } from "../api";
import { competencia, moeda, qtd } from "../format";
import { Icone } from "./Icone";

const reais = (c: number) => moeda(c / 100);

/** Uma linha: o maior aviso e quantos há além dele. Nunca a soma: dois podem falar do mesmo dinheiro. */
export function textoAviso(a: Pick<ResumoAvisos, "competencia" | "qtd" | "maior">): string | null {
  if (!a.maior) return null;
  return `${competencia(a.competencia)}: ${a.maior.titulo}, ${reais(a.maior.centavos)}${a.qtd > 1 ? ` (+${a.qtd - 1})` : ""}`;
}

/** Os avisos como itens da lista que o Dia a dia já tem. */
export function ItensDeAviso({ a }: { a: AvisosDoMes }) {
  return (
    <>
      {a.avisos.map((x) => (
        <li key={x.titulo}>
          <Icone nome="alerta" tamanho={16} titulo="Atenção" />
          <span>
            <strong>{x.titulo}</strong>
            <small className="suave bloco">{x.detalhe}</small>
            <details className="fpa-metodo">
              <summary>Ver a conta</summary>
              <ol className="bm-passos">{x.conta.map((p, i) => <li key={i}>{p}</li>)}</ol>
            </details>
            <Link className="link" to={`${x.link}?competencia=${a.competencia}`}>{x.acao}</Link>
          </span>
          <span className="num">{reais(x.centavos)}</span>
        </li>
      ))}
    </>
  );
}

/** Quando não há aviso, ou quando algo não pôde ser avaliado, a tela diz. */
export function NotaDosAvisos({ a }: { a: AvisosDoMes }) {
  if (a.avisos.length > 0 && a.sem_avaliar.length === 0) return null;
  return (
    <details className="fpa-metodo">
      <summary>
        {a.avisos.length === 0 ? "Nenhum aviso neste mês até agora" : "O que não deu para avaliar"}
        {a.avisos.length === 0 && a.sem_avaliar.length > 0 && `. ${qtd(a.sem_avaliar.length, "ponto não pôde", "pontos não puderam")} ser avaliado${a.sem_avaliar.length > 1 ? "s" : ""}`}
      </summary>
      {a.sem_avaliar.length > 0 ? <ul>{a.sem_avaliar.map((m) => <li key={m}>{m}</li>)}</ul> : <p className="suave">Conferido: contas de todo mês, gastos fora do padrão, vendas sem nota e notas sem venda.</p>}
    </details>
  );
}
