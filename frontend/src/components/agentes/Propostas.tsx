// Ações que a IA propõe. Nada é executado sem o "Aprovar" do contador; quem
// executa é o servidor, pelas mesmas funções das telas.

import { useState } from "react";
import { api, textoErro, type Proposta } from "../../api";
import { useAssincrono } from "../../hooks";
import { dataHora } from "../../format";
import { Badge, CaixaErro, Cartao, Skeleton, Vazio, type Tom } from "../ui";
import { Icone } from "../Icone";

const ESTADO: Record<Proposta["estado"], { rotulo: string; tom: Tom }> = {
  pendente: { rotulo: "aguardando aprovação", tom: "atencao" },
  executando: { rotulo: "executando", tom: "info" },
  aprovada: { rotulo: "aprovada e feita", tom: "bom" },
  recusada: { rotulo: "recusada", tom: "neutro" },
  falhou: { rotulo: "não foi possível fazer", tom: "critico" },
};

// quem propôs: a IA (no assistente) ou as conferências em código (preparo do mês, rotinas)
const ORIGEM: Record<string, string> = {
  chat: "proposta pela IA no assistente",
  preparar_mes: "proposta pelas conferências do preparo do mês",
  rotina: "proposta por uma rotina",
  agente_fechamento: "proposta pelo agente de fechamento (conferências em código)",
  escritorio: "proposta pela equipe do escritório",
};

export function CartaoProposta({ inicial, mostrarCliente = false, aoMudar }: { inicial: Proposta; mostrarCliente?: boolean; aoMudar?: (p: Proposta) => void }) {
  const [p, setP] = useState(inicial);
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  async function decidir(aprovar: boolean) {
    setOcupado(true);
    setErro(null);
    try {
      const r = aprovar ? await api.aprovarAcao(p.id) : await api.recusarAcao(p.id);
      setP(r);
      aoMudar?.(r);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  const e = ESTADO[p.estado];
  return (
    <div className={`proposta proposta-${p.estado}`}>
      <div className="proposta-cab">
        <Icone nome="assistente" tamanho={15} />
        <strong>{p.resumo}</strong>
      </div>
      {p.motivo && <p className="proposta-motivo">Por quê: {p.motivo}</p>}
      <div className="proposta-rodape">
        <Badge tom={e.tom}>{e.rotulo}</Badge>
        <small className="suave">
          {mostrarCliente && `${p.cliente} · `}{ORIGEM[p.origem] ?? p.origem} em {dataHora(p.criada_em)}
          {p.decidida_por && ` · decidida por ${p.decidida_por}`}
        </small>
      </div>
      {p.resultado && <small className="suave bloco">{p.resultado}</small>}
      {p.erro && <CaixaErro mensagem={p.erro} />}
      {erro && <CaixaErro mensagem={erro} />}
      {p.estado === "pendente" && (
        <div className="acoes-linha">
          <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => void decidir(false)}>
            Recusar
          </button>
          <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={() => void decidir(true)}>
            {ocupado ? "Fazendo…" : "Aprovar e fazer"}
          </button>
        </div>
      )}
    </div>
  );
}

export function PropostasPendentes() {
  const pendentes = useAssincrono(() => api.acoes("pendente"), []);
  const recentes = useAssincrono(() => api.acoes(), []);
  const decididas = (recentes.dados ?? []).filter((p) => p.estado !== "pendente").slice(0, 10);
  function recarregar() {
    pendentes.recarregar();
    recentes.recarregar();
  }
  return (
    <Cartao
      titulo={`Propostas para aprovar${pendentes.dados?.length ? ` (${pendentes.dados.length})` : ""}`}
      acao={
        <button type="button" className="btn-icone" onClick={recarregar} aria-label="Atualizar">
          <Icone nome="sync" tamanho={16} />
        </button>
      }
    >
      <p className="suave">O assistente e as conferências do mês propõem; você aprova; o sistema faz, pelas mesmas funções das telas. Nada muda na base sem o seu clique.</p>
      {pendentes.erro && <CaixaErro mensagem={pendentes.erro} aoTentar={recarregar} />}
      {pendentes.carregando && !pendentes.dados && <Skeleton altura={80} />}
      {pendentes.dados && pendentes.dados.length === 0 && <Vazio titulo="Nenhuma proposta pendente">Peça ao assistente, ou rode o preparo do mês.</Vazio>}
      <div className="propostas">
        {pendentes.dados?.map((p) => <CartaoProposta key={p.id} inicial={p} mostrarCliente aoMudar={() => recentes.recarregar()} />)}
      </div>
      {decididas.length > 0 && (
        <details className="imp-detalhe">
          <summary>Decididas recentemente ({decididas.length})</summary>
          <div className="propostas">
            {decididas.map((p) => <CartaoProposta key={p.id} inicial={p} mostrarCliente />)}
          </div>
        </details>
      )}
    </Cartao>
  );
}
