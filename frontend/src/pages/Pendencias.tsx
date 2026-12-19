import { useState } from "react";
import { api, textoErro } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { data, moeda, pct } from "../format";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, Skeleton, Spinner } from "../components/ui";

/** Pendências de dados: categorias e conciliação sugeridas pelo histórico, aplicadas só com aceite. */
export function Pendencias() {
  const { cliente, selecao } = useEstado();
  if (selecao === "todos") return <PrecisaCliente titulo="Pendências de dados" />;
  if (!cliente) return null;
  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Pendências de dados</h1>
          <p className="suave">{cliente.nome} · sugestões a partir do histórico da própria empresa. Nada muda sem o seu aceite.</p>
        </div>
      </header>
      <Categorias key={`c-${cliente.id}`} id={cliente.id} />
      <Conciliacao key={`m-${cliente.id}`} id={cliente.id} />
    </div>
  );
}

function Categorias({ id }: { id: number }) {
  const s = useAssincrono(() => api.sugestoesCategoria(id), [id]);
  const [marcados, setMarcados] = useState<Set<number>>(new Set());
  const [ocupado, setOcupado] = useState(false);
  const [aviso, setAviso] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const lista = s.dados ?? [];

  async function aceitar(ids: number[]) {
    setOcupado(true);
    setErro(null);
    try {
      const itens = lista.filter((x) => ids.includes(x.lancamento_id)).map((x) => ({ lancamento_id: x.lancamento_id, categoria_id: x.categoria_id }));
      const r = await api.aceitarCategorias(id, itens);
      setAviso(`${r.aplicados} lançamento(s) categorizado(s). A DRE já considera as novas categorias.`);
      setMarcados(new Set());
      s.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  const todos = lista.length > 0 && marcados.size === lista.length;
  return (
    <Cartao titulo="Lançamentos sem categoria">
      {s.erro && <CaixaErro mensagem={s.erro} aoTentar={s.recarregar} />}
      {s.carregando && !s.dados && <Skeleton altura={100} />}
      {aviso && <p className="aviso-acesso ok" role="status">{aviso}</p>}
      {erro && <CaixaErro mensagem={erro} />}
      {s.dados && lista.length === 0 && <p className="suave">Nenhuma sugestão: ou está tudo categorizado, ou não há histórico suficiente (mínimo de 2 lançamentos e 60% na mesma categoria).</p>}
      {lista.length > 0 && (
        <>
          <div className="acoes-linha">
            <button type="button" className="btn btn-pri btn-sm" disabled={ocupado || marcados.size === 0} onClick={() => aceitar([...marcados])}>
              {ocupado ? <Spinner rotulo="Aplicando…" /> : `Aceitar ${marcados.size || ""} selecionada(s)`}
            </button>
            <small className="suave">{lista.length} sugestão(ões) · a categoria aceita fica como manual e a próxima sincronização não a desfaz</small>
          </div>
          <div className="rolagem-tabela">
            <table className="tabela">
              <thead><tr>
                <th><input type="checkbox" aria-label="Selecionar todas" checked={todos} onChange={() => setMarcados(todos ? new Set() : new Set(lista.map((x) => x.lancamento_id)))} /></th>
                <th>Data</th><th>Lançamento</th><th className="num">Valor</th><th>Sugestão</th><th>Por quê</th><th />
              </tr></thead>
              <tbody>
                {lista.map((x) => (
                  <tr key={x.lancamento_id}>
                    <td><input type="checkbox" aria-label="Selecionar" checked={marcados.has(x.lancamento_id)} onChange={() => {
                      const n = new Set(marcados);
                      if (n.has(x.lancamento_id)) n.delete(x.lancamento_id); else n.add(x.lancamento_id);
                      setMarcados(n);
                    }} /></td>
                    <td>{data(x.data)}</td>
                    <td>{x.descricao ?? "—"}<small className="suave bloco">{x.contraparte ?? "sem contraparte"} · {x.tipo}</small></td>
                    <td className="num">{moeda(x.valor)}</td>
                    <td><strong>{x.categoria}</strong> <Badge tom={x.confianca >= 0.9 ? "bom" : "atencao"}>{pct(x.confianca)}</Badge></td>
                    <td><small className="suave">{x.motivo}</small></td>
                    <td className="direita"><button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => aceitar([x.lancamento_id])}>Aceitar</button></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
    </Cartao>
  );
}

function Conciliacao({ id }: { id: number }) {
  const s = useAssincrono(() => api.sugestoesConciliacao(id), [id]);
  const [erro, setErro] = useState<string | null>(null);
  const [feitos, setFeitos] = useState(0);

  async function conciliar(mov: number, lanc: number) {
    setErro(null);
    try {
      await api.conciliar(id, mov, lanc);
      setFeitos((n) => n + 1);
      s.definir((l) => (l ?? []).filter((x) => x.movimento_id !== mov));
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  const lista = s.dados ?? [];
  return (
    <Cartao titulo="Conciliação bancária assistida">
      <p className="suave">Movimentos do extrato que a conciliação automática não ligou (ela exige valor exato e até 3 dias). Aqui aparecem candidatos com valor ou data um pouco diferentes, com a pontuação explicada.</p>
      {s.erro && <CaixaErro mensagem={s.erro} aoTentar={s.recarregar} />}
      {s.carregando && !s.dados && <Skeleton altura={100} />}
      {erro && <CaixaErro mensagem={erro} />}
      {feitos > 0 && <p className="aviso-acesso ok" role="status">{feitos} movimento(s) conciliado(s) nesta sessão.</p>}
      {s.dados && lista.length === 0 && <p className="suave">Nenhum candidato com 50 pontos ou mais.</p>}
      <ul className="lista-conciliacao">
        {lista.map((m) => (
          <li key={m.movimento_id}>
            <div className="mov">
              <Badge tom={m.tipo === "credito" ? "bom" : "neutro"}>{m.tipo === "credito" ? "Crédito" : "Débito"}</Badge>
              <strong>{moeda(m.valor)}</strong> em {data(m.data)}
              <small className="suave bloco">{m.descricao ?? "sem descrição no extrato"}</small>
            </div>
            <table className="tabela">
              <tbody>
                {m.candidatos.map((c) => (
                  <tr key={c.lancamento_id}>
                    <td>{c.descricao ?? "—"}<small className="suave bloco">{c.contraparte ?? "sem contraparte"} · pago em {data(c.data_pagamento)}</small></td>
                    <td className="num">{moeda(c.valor)}</td>
                    <td><Badge tom={c.pontos >= 80 ? "bom" : "atencao"}>{c.pontos} pts</Badge><small className="suave bloco">{c.motivos.join(" · ")}</small></td>
                    <td className="direita"><button type="button" className="btn btn-sec btn-sm" onClick={() => conciliar(m.movimento_id, c.lancamento_id)}>Conciliar</button></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </li>
        ))}
      </ul>
    </Cartao>
  );
}
