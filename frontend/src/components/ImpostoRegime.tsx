// O imposto do mês pelo regime do cliente: DAS do Simples, guias do Lucro Presumido ou DAS-MEI.
// Toda conta é do motor; a tela só escolhe a rota pelo regime e mostra a conta.
import { useState } from "react";
import { api } from "../api";
import { competencia as mesLongo, moeda } from "../format";
import { useAssincrono } from "../hooks";
import { Modal } from "./ui";

export type Regime = "simples" | "presumido" | "mei" | "outro";

/** O regime do cadastro → a conta que a tela mostra. Sem regime informado, o Simples (pede o anexo). */
export function regimeDe(regime: string | null | undefined): Regime {
  if (regime == null || regime === "" || regime === "simples_nacional") return "simples";
  if (regime === "lucro_presumido") return "presumido";
  if (regime === "mei") return "mei";
  return "outro";
}

export const NOME_REGIME: Record<string, string> = {
  simples_nacional: "Simples Nacional",
  lucro_presumido: "Lucro Presumido",
  lucro_real: "Lucro Real",
  mei: "MEI",
};

/** Uma linha pronta: título, valor em reais, detalhe e a conta (blocos com passos). */
export interface ImpostoDoMes {
  regime: Regime;
  titulo: string;
  detalhe: string;
  /** Em reais; nulo = sem estimativa (falta dado ou o regime não tem conta no motor). */
  valor: number | null;
  /** Por que não há valor. */
  falta?: string;
  blocos: { titulo: string; passos: string[] }[];
  avisos: string[];
}

/** Presumido e MEI. O Simples continua na rota própria de cada tela (DAS, com selo e folha). */
export function useImpostoDoRegime(id: number | null, regime: string | null | undefined, comp: string) {
  const r = regimeDe(regime);
  const buscar = id !== null && comp && (r === "presumido" || r === "mei") ? () => (r === "mei" ? api.mei(id, comp) : api.presumido(id, comp)) : null;
  const res = useAssincrono<unknown>(buscar, ["imposto", id, r, comp]);
  return { carregando: !!buscar && !res.dados && !res.erro, erro: res.erro, imposto: res.dados ? montar(r, res.dados) : null };
}

function montar(r: Regime, dados: unknown): ImpostoDoMes | null {
  if (r === "mei") {
    const d = dados as Awaited<ReturnType<typeof api.mei>>;
    const e = d.estimativa;
    if (!e) return { regime: r, titulo: "DAS-MEI", detalhe: "", valor: null, falta: "O escritório ainda não informou a atividade do MEI.", blocos: [], avisos: [] };
    const [a, m, dia] = e.vencimento.split("-");
    return {
      regime: r,
      titulo: `DAS-MEI de ${mesLongo(e.competencia)}`,
      detalhe: `valor fixo · vence em ${dia}/${m}/${a}`,
      valor: e.das_centavos / 100,
      blocos: e.blocos,
      avisos: e.avisos,
    };
  }
  if (r === "presumido") {
    const d = dados as Awaited<ReturnType<typeof api.presumido>>;
    const e = d.estimativa;
    if (!e) return { regime: r, titulo: "Lucro Presumido", detalhe: "", valor: null, falta: "O escritório ainda não informou a atividade da empresa.", blocos: [], avisos: [] };
    return {
      regime: r,
      titulo: `Lucro Presumido, ${e.trimestre}`,
      detalhe: `${e.completo ? "" : "até agora · "}IRPJ, CSLL, PIS/Cofins${e.iss_centavos !== null ? " e ISS" : ""}${e.a_pagar_centavos !== e.total_centavos ? ", já sem as retenções" : ""}`,
      valor: e.a_pagar_centavos / 100,
      blocos: e.blocos,
      avisos: e.avisos,
    };
  }
  return null;
}

/** A conta, bloco por bloco, para o modal "Ver a conta". */
export function ContaDoImposto({ i }: { i: ImpostoDoMes }) {
  return (
    <div className="regime-conta">
      {i.blocos.map((b) => (
        <section key={b.titulo}>
          <h4>{b.titulo}</h4>
          <ol className="das-passos">{b.passos.map((p, k) => <li key={k}>{p}</li>)}</ol>
        </section>
      ))}
      {i.avisos.length > 0 && <ul className="das-avisos">{i.avisos.map((a, k) => <li key={k}>{a}</li>)}</ul>}
      {i.valor !== null && <p className="regime-total"><span>Total</span><strong className="num">{moeda(i.valor)}</strong></p>}
    </div>
  );
}

/** No fechamento: o imposto do mês pelo regime, com "Ver a conta". O Simples tem a sua tela (Impostos e cenários). */
export function ImpostoNoFechamento({ id, regime, comp }: { id: number; regime: string | null | undefined; comp: string }) {
  const { imposto } = useImpostoDoRegime(id, regime, comp);
  const [aberta, setAberta] = useState(false);
  if (!imposto) return null;
  return (
    <section className="rel-secao regime-fech">
      <h3>Imposto do mês · {NOME_REGIME[regime ?? ""] ?? "regime"}</h3>
      {imposto.valor === null ? (
        <p className="suave">{imposto.falta}</p>
      ) : (
        <>
          <dl className="lista-def">
            <div className="forte"><dt>{imposto.titulo}, estimativa<small className="suave"> · {imposto.detalhe}</small></dt><dd className="num">{moeda(imposto.valor)}</dd></div>
          </dl>
          <button type="button" className="link nao-imprimir" onClick={() => setAberta(true)}>Ver a conta</button>
        </>
      )}
      {aberta && (
        <Modal titulo={imposto.titulo} aoFechar={() => setAberta(false)}>
          <ContaDoImposto i={imposto} />
        </Modal>
      )}
    </section>
  );
}
