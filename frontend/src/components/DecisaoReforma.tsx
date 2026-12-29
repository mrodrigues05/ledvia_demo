// Decisão da próxima janela do Simples: recolher IBS/CBS no DAS ou por fora, cliente
// a cliente. A conta é do motor (motor::reforma::decidir); aqui só se mostra.
import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { api, type DecisaoReformaCliente, type IndicacaoReforma } from "../api";
import { useAssincrono } from "../hooks";
import { useEstado } from "../estado";
import { competencia, data, moeda, pct, qtd } from "../format";
import { Badge, CaixaErro, Cartao, Skeleton, type Tom } from "./ui";
import { Icone } from "./Icone";
import { AvisosDaConta } from "./AvisoRegra";

export const INDICACAO: Record<IndicacaoReforma, { rotulo: string; tom: Tom }> = {
  optar_por_fora: { rotulo: "Optar por fora", tom: "bom" },
  confirmar_vendas: { rotulo: "Confirmar os compradores", tom: "atencao" },
  avaliar_com_clientes: { rotulo: "Avaliar com os clientes", tom: "info" },
  ficar_no_das: { rotulo: "Ficar no DAS", tom: "neutro" },
};

function mesAno(d: string): string {
  const [a, m] = d.split("-");
  const meses = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
  return `${meses[Number(m) - 1]} de ${a}`;
}

function Linha({ l, aoAbrir }: { l: DecisaoReformaCliente; aoAbrir: (id: number) => void }) {
  const [aberto, setAberto] = useState(false);
  const d = l.decisao;
  if (!d) {
    return (
      <article className="oport">
        <div className="oport-valor">
          <strong>—</strong>
          <span className="suave">sem simulação</span>
        </div>
        <div className="oport-corpo">
          <div className="oport-cab">
            <Badge tom="neutro">Sem dados</Badge>
            <span className="oport-cliente">{l.cliente}</span>
          </div>
          <p className="suave">{l.motivo ?? "Não deu para simular."}</p>
        </div>
      </article>
    );
  }
  const ind = INDICACAO[d.indicacao];
  // o valor em destaque: a economia de quem deve optar; o crédito dos clientes de quem deve conversar
  const destaque =
    d.indicacao === "avaliar_com_clientes"
      ? d.b2b_minima < d.b2b_maxima
        ? { valor: d.credito_minimo_semestre, legenda: "de crédito, no mínimo, aos clientes no semestre" }
        : { valor: d.credito_extra_semestre, legenda: "de crédito aos clientes no semestre" }
      : d.economia_semestre >= 0
        ? { valor: d.economia_semestre, legenda: "de economia no semestre" }
        : { valor: -d.economia_semestre, legenda: "a mais no semestre, se optar" };
  return (
    <article className="oport">
      <div className="oport-valor">
        <strong>{moeda(destaque.valor)}</strong>
        <span className="suave">{destaque.legenda}</span>
      </div>
      <div className="oport-corpo">
        <div className="oport-cab">
          <Badge tom={ind.tom}>{ind.rotulo}</Badge>
          <span className="oport-cliente">{l.cliente}</span>
          <span className="suave">
            · Anexo {l.anexo} · base {competencia(l.competencia)}
          </span>
        </div>
        <p>{d.resumo}</p>
        <p className="suave">
          Vendas a empresas que tomam crédito: {d.b2b_minima === d.b2b_maxima ? pct(d.b2b_estimada) : `entre ${pct(d.b2b_minima)} e ${pct(d.b2b_maxima)}`}
          {!!l.vendas?.desconhecidas && ` · ${moeda(l.vendas.desconhecidas)} a compradores a confirmar (podem ser do Simples)`}
        </p>
        {aberto && (
          <div className="oport-conta">
            <ol>
              {d.passos.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ol>
            <AvisosDaConta formulas={["reforma_das_ou_por_fora"]} />
          </div>
        )}
        <div className="acoes-linha">
          <button type="button" className="oport-ver" aria-expanded={aberto} onClick={() => setAberto(!aberto)}>
            <Icone nome="formula" tamanho={15} /> {aberto ? "Esconder a conta" : "Ver a conta"}
          </button>
          <button type="button" className="btn btn-sec" onClick={() => aoAbrir(l.cliente_id)}>
            Abrir no simulador
          </button>
        </div>
      </div>
    </article>
  );
}

export function DecisaoReforma() {
  const res = useAssincrono(() => api.decisaoReforma(), []);
  const { selecionar } = useEstado();
  const navegar = useNavigate();
  const [premissas, setPremissas] = useState(false);
  const r = res.dados;

  function abrir(id: number) {
    selecionar(id);
    navegar("/cenarios");
  }

  if (res.erro) return <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />;
  if (!r) return <Skeleton altura={140} />;
  if (r.totais.clientes_simples === 0) return null;
  const j = r.janela;
  const t = r.totais;
  const prazo =
    j.situacao === "aberta"
      ? `aberta até ${data(j.fecha)} · ${j.dias === 1 ? "último dia" : `${j.dias} dias para fechar`}`
      : `abre em ${data(j.abre)} · ${j.dias === 1 ? "falta" : "faltam"} ${qtd(j.dias, "dia", "dias")}`;
  const contagem = [
    t.optar_por_fora > 0 && `${t.optar_por_fora} para optar por fora (${moeda(t.economia_semestre)} de economia no semestre)`,
    t.confirmar_vendas > 0 && `${t.confirmar_vendas} para confirmar o regime dos compradores`,
    t.avaliar_com_clientes > 0 && `${t.avaliar_com_clientes} para conversar sobre o preço`,
    t.ficar_no_das > 0 && `${t.ficar_no_das} para ficar no DAS`,
    t.sem_dados > 0 && `${t.sem_dados} sem dados para simular`,
  ].filter(Boolean);

  return (
    <Cartao
      className="reforma-decisao"
      titulo={`Decisão de ${mesAno(j.abre)}: IBS/CBS no DAS ou por fora`}
      acao={<Badge tom={j.situacao === "aberta" ? "atencao" : "info"}>{prazo}</Badge>}
    >
      <p>
        Na janela de {data(j.abre)} a {data(j.fecha)} cada cliente do Simples escolhe como recolher o IBS e a CBS de {j.descricao}.{" "}
        {qtd(t.clientes_simples, "cliente do Simples", "clientes do Simples")} na carteira: {contagem.join("; ")}.
      </p>
      <div className="oport-lista">
        {r.itens.map((l) => (
          <Linha key={l.cliente_id} l={l} aoAbrir={abrir} />
        ))}
      </div>
      <button type="button" className="btn btn-sec btn-sm" aria-expanded={premissas} onClick={() => setPremissas(!premissas)}>
        {premissas ? "Esconder as premissas" : "Premissas"}
      </button>
      {premissas && (
        <ul className="suave reforma-premissas">
          {r.premissas.map((p) => (
            <li key={p}>{p}</li>
          ))}
        </ul>
      )}
    </Cartao>
  );
}
