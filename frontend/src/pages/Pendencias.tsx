import { useState } from "react";
import { api, textoErro, type PedidoPendencia, type RascunhoPedido } from "../api";
import { useAcesso } from "../components/Acesso";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { data, dataHora, moeda, pct, qtd } from "../format";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, Skeleton, Spinner } from "../components/ui";

/** Pendências de dados: categorias e conciliação sugeridas pelo histórico, aplicadas só com aceite. */
export function Pendencias() {
  const { cliente, selecao } = useEstado();
  const ehCliente = useAcesso().usuario.papel === "cliente";
  if (selecao === "todos") return <PrecisaCliente titulo="Pendências de dados" />;
  if (!cliente) return null;
  if (ehCliente)
    return (
      <div className="pagina">
        <header className="pagina-cab">
          <div>
            <h1>Pendências</h1>
            <p className="suave">Perguntas do seu escritório para fechar o mês. Responda por aqui.</p>
          </div>
        </header>
        <Pedidos key={`p-${cliente.id}`} id={cliente.id} ehCliente />
      </div>
    );
  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Pendências de dados</h1>
          <p className="suave">{cliente.nome} · sugestões a partir do histórico da própria empresa. Nada muda sem o seu aceite.</p>
        </div>
      </header>
      <Pedidos key={`p-${cliente.id}`} id={cliente.id} ehCliente={false} />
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
      setAviso(`${qtd(r.aplicados, "lançamento categorizado", "lançamentos categorizados")}. A DRE já considera as novas categorias.`);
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
              {ocupado ? <Spinner rotulo="Aplicando…" /> : marcados.size === 1 ? "Aceitar 1 selecionada" : `Aceitar ${marcados.size || ""} selecionadas`}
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
      {feitos > 0 && <p className="aviso-acesso ok" role="status">{qtd(feitos, "movimento conciliado", "movimentos conciliados")} nesta sessão.</p>}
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

const STATUS_PEDIDO: Record<PedidoPendencia["status"], { tom: "neutro" | "info" | "atencao" | "bom" | "critico"; rotulo: string }> = {
  rascunho: { tom: "neutro", rotulo: "Rascunho" },
  enviado: { tom: "info", rotulo: "Aguardando o cliente" },
  respondido: { tom: "atencao", rotulo: "Respondido" },
  resolvido: { tom: "bom", rotulo: "Resolvido" },
  cancelado: { tom: "neutro", rotulo: "Descartado" },
};

/** Pedidos ao cliente: o motor monta, o escritório edita e aprova, o cliente responde. */
function Pedidos({ id, ehCliente }: { id: number; ehCliente: boolean }) {
  const lista = useAssincrono(() => api.pedidos(id), [id]);
  const [rasc, setRasc] = useState<RascunhoPedido | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [aviso, setAviso] = useState<string | null>(null);

  async function executar<T>(f: () => Promise<T>, ok?: (r: T) => void) {
    setOcupado(true);
    setErro(null);
    setAviso(null);
    try {
      const r = await f();
      ok?.(r);
      lista.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  const pedidos = (lista.dados ?? []).filter((p) => p.status !== "cancelado");
  return (
    <Cartao
      titulo={ehCliente ? "Pedidos do escritório" : "Pedir ao cliente"}
      acao={
        !ehCliente && !rasc ? (
          <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => executar(() => api.rascunhoPedido(id), setRasc)}>
            Montar pedido
          </button>
        ) : undefined
      }
    >
      {!ehCliente && !rasc && (
        <p className="suave">
          O motor separa o que só o cliente sabe responder (movimento no banco sem lançamento, lançamento sem categoria e sem histórico). Você revisa o texto e decide quando enviar.
        </p>
      )}
      {erro && <CaixaErro mensagem={erro} />}
      {aviso && <p className="aviso-acesso ok" role="status">{aviso}</p>}
      {rasc && (
        <div className="pedido-editor">
          {rasc.itens.length === 0 ? (
            <p className="suave">Nada para pedir: não há pendência que dependa do cliente (ou já está num pedido aberto).</p>
          ) : (
            <>
              <p className="suave">
                {qtd(rasc.itens.length, "item", "itens")} para o cliente
                {rasc.resolvidas_pelo_escritorio > 0 && ` · ${rasc.resolvidas_pelo_escritorio} com sugestão ficaram fora (resolva abaixo)`}
              </p>
              <label className="campo">
                <span>Assunto</span>
                <input value={rasc.assunto} onChange={(e) => setRasc({ ...rasc, assunto: e.target.value })} />
              </label>
              <label className="campo">
                <span>Texto</span>
                <textarea rows={12} value={rasc.corpo} onChange={(e) => setRasc({ ...rasc, corpo: e.target.value })} />
              </label>
            </>
          )}
          <div className="acoes-linha">
            {rasc.itens.length > 0 && (
              <button
                type="button"
                className="btn btn-pri btn-sm"
                disabled={ocupado}
                onClick={() => executar(() => api.criarPedido(id, rasc), () => { setRasc(null); setAviso("Rascunho salvo. Revise e envie quando quiser."); })}
              >
                {ocupado ? <Spinner rotulo="Salvando…" /> : "Salvar rascunho"}
              </button>
            )}
            <button type="button" className="btn btn-sec btn-sm" onClick={() => setRasc(null)}>
              Cancelar
            </button>
          </div>
        </div>
      )}
      {lista.carregando && !lista.dados && <Skeleton altura={60} />}
      {lista.erro && <CaixaErro mensagem={lista.erro} aoTentar={lista.recarregar} />}
      {lista.dados && pedidos.length === 0 && ehCliente && <p className="suave">Nenhuma pendência no momento.</p>}
      <ul className="pedidos">
        {pedidos.map((p) => (
          <ItemPedidoView key={p.id} p={p} ehCliente={ehCliente} ocupado={ocupado} executar={executar} id={id} aoAviso={setAviso} />
        ))}
      </ul>
    </Cartao>
  );
}

function ItemPedidoView({
  p, id, ehCliente, ocupado, executar, aoAviso,
}: {
  p: PedidoPendencia;
  id: number;
  ehCliente: boolean;
  ocupado: boolean;
  executar: <T>(f: () => Promise<T>, ok?: (r: T) => void) => Promise<void>;
  aoAviso: (m: string) => void;
}) {
  const [aberto, setAberto] = useState(p.status === "rascunho" || (ehCliente && p.status === "enviado"));
  const [resposta, setResposta] = useState(p.resposta ?? "");
  const st = STATUS_PEDIDO[p.status];
  async function copiar() {
    try {
      await navigator.clipboard.writeText(`${p.assunto}\n\n${p.corpo}`);
      aoAviso("Texto copiado.");
    } catch {
      aoAviso("Não foi possível copiar; selecione o texto manualmente.");
    }
  }
  return (
    <li className="pedido">
      <button type="button" className="pedido-cab" onClick={() => setAberto(!aberto)} aria-expanded={aberto}>
        <Badge tom={st.tom}>{st.rotulo}</Badge>
        <strong>{p.assunto}</strong>
        <small className="suave">{p.enviado_em ? `enviado ${dataHora(p.enviado_em)}` : `criado ${dataHora(p.criado_em)}`}</small>
      </button>
      {aberto && (
        <div className="pedido-corpo">
          <pre className="pedido-texto">{p.corpo}</pre>
          {p.resposta && !ehCliente && (
            <div className="pedido-resposta">
              <span className="suave">Resposta do cliente · {dataHora(p.respondido_em)}</span>
              <p>{p.resposta}</p>
            </div>
          )}
          {ehCliente && (p.status === "enviado" || p.status === "respondido") && (
            <div className="pedido-responder">
              <label className="campo">
                <span>Sua resposta</span>
                <textarea rows={5} value={resposta} onChange={(e) => setResposta(e.target.value)} placeholder="Explique cada item; se tiver comprovantes, envie em Fontes de dados." />
              </label>
              <button
                type="button"
                className="btn btn-pri btn-sm"
                disabled={ocupado || !resposta.trim()}
                onClick={() => executar(() => api.responderPedido(id, p.id, resposta), () => aoAviso("Resposta enviada ao escritório."))}
              >
                {p.status === "respondido" ? "Atualizar resposta" : "Responder"}
              </button>
            </div>
          )}
          {ehCliente && p.status === "resolvido" && p.resposta && <p className="suave">Sua resposta: {p.resposta}</p>}
          {!ehCliente && (
            <div className="acoes-linha">
              {p.status === "rascunho" && (
                <>
                  <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={() => executar(() => api.acaoPedido(id, p.id, "enviar"), (r) => aoAviso(`Enviado para ${qtd(r.avisos, "acesso", "acessos")} do cliente.`))}>
                    Aprovar e enviar
                  </button>
                  <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => executar(() => api.acaoPedido(id, p.id, "descartar"))}>
                    Descartar
                  </button>
                </>
              )}
              {(p.status === "enviado" || p.status === "respondido") && (
                <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => executar(() => api.acaoPedido(id, p.id, "resolver"))}>
                  Marcar como resolvido
                </button>
              )}
              <button type="button" className="btn btn-sec btn-sm" onClick={copiar}>Copiar texto</button>
              <a className="btn btn-sec btn-sm" href={`https://wa.me/?text=${encodeURIComponent(`${p.assunto}\n\n${p.corpo}`)}`} target="_blank" rel="noreferrer">
                Abrir no WhatsApp
              </a>
            </div>
          )}
        </div>
      )}
    </li>
  );
}
