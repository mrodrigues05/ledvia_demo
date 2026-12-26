// Ações que a IA propõe. Nada é executado sem o "Aprovar" do contador; quem
// executa é o servidor, pelas mesmas funções das telas.

import { useState } from "react";
import { api, textoErro, type Proposta } from "../../api";
import { useAssincrono } from "../../hooks";
import { dataHora, qtd } from "../../format";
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
  const [marcadas, setMarcadas] = useState<Set<number>>(new Set());
  const [lote, setLote] = useState<{ feitas: number; total: number } | null>(null);
  const [resumoLote, setResumoLote] = useState<string | null>(null);
  const abertas = pendentes.dados ?? [];
  const todas = abertas.length > 0 && abertas.every((p) => marcadas.has(p.id));

  /** Uma de cada vez, pela mesma rota do botão: a que falhar não impede as outras. */
  async function aprovarMarcadas() {
    const ids = abertas.filter((p) => marcadas.has(p.id)).map((p) => p.id);
    let ok = 0;
    setResumoLote(null);
    for (const [i, id] of ids.entries()) {
      setLote({ feitas: i, total: ids.length });
      try {
        if ((await api.aprovarAcao(id)).estado === "aprovada") ok++;
      } catch {
        // a proposta continua pendente e aparece de novo na lista
      }
    }
    setLote(null);
    setMarcadas(new Set());
    setResumoLote(ok === ids.length ? `${qtd(ok, "proposta aprovada", "propostas aprovadas")}.` : `${ok} de ${ids.length} aprovadas. As outras não puderam ser feitas; veja o motivo em cada uma.`);
    recarregar();
  }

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
      {resumoLote && <p className="aviso-acesso ok" role="status">{resumoLote}</p>}
      {abertas.length > 1 && (
        <div className="acoes-linha">
          <label className="check">
            <input type="checkbox" checked={todas} disabled={!!lote} onChange={() => setMarcadas(todas ? new Set() : new Set(abertas.map((p) => p.id)))} /> Selecionar todas
          </label>
          <button type="button" className="btn btn-pri btn-sm" disabled={marcadas.size === 0 || !!lote} onClick={() => void aprovarMarcadas()}>
            {lote ? `Fazendo ${lote.feitas + 1} de ${lote.total}…` : marcadas.size ? `Aprovar ${qtd(marcadas.size, "selecionada", "selecionadas")}` : "Aprovar selecionadas"}
          </button>
        </div>
      )}
      <div className="propostas">
        {abertas.map((p) => (
          <div key={p.id} className="proposta-linha">
            <input
              type="checkbox"
              aria-label={`Selecionar: ${p.resumo}`}
              checked={marcadas.has(p.id)}
              disabled={!!lote}
              onChange={() => setMarcadas((m) => { const n = new Set(m); if (!n.delete(p.id)) n.add(p.id); return n; })}
            />
            <CartaoProposta inicial={p} mostrarCliente aoMudar={() => recentes.recarregar()} />
          </div>
        ))}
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
