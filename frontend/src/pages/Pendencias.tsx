import { useState, type FormEvent } from "react";
import { Link } from "react-router-dom";
import { api, consultaVersaoPedidos, textoErro, type PedidoPendencia, type RascunhoPedido, type RespostaItem } from "../api";
import { ErroAcesso, useAcesso } from "../components/Acesso";
import { useEstado } from "../estado";
import { useAssincrono, useAtualizarSozinho } from "../hooks";
import { agrupar, data, dataHora, moeda, pct, qtd } from "../format";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, Skeleton, Spinner, Vazio } from "../components/ui";
import { toast } from "sonner";
import { situacaoPedido } from "../envio";

/** Pendências de dados: categorias e conciliação sugeridas pelo histórico, aplicadas só com aceite. */
export function Pendencias() {
  const { cliente, selecao } = useEstado();
  const ehCliente = useAcesso().usuario.papel === "cliente";
  if (selecao === "todos") return <PrecisaCliente titulo="Pendências de dados" />;
  if (!cliente) return null;
  if (ehCliente)
    return (
      <div className="pagina acab">
        <header className="pagina-cab">
          <div>
            <h1>Pedidos</h1>
            <p className="suave">Perguntas do seu escritório para fechar o mês. Responda por aqui.</p>
          </div>
        </header>
        <Pedidos key={`p-${cliente.id}`} id={cliente.id} ehCliente />
      </div>
    );
  return (
    <div className="pagina acab">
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
      toast.success("Categorias aplicadas");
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
      {s.dados && lista.length === 0 && <Vazio titulo="Nenhuma sugestão" icone="conferido"><p>Ou está tudo categorizado, ou não há histórico suficiente (mínimo de 2 lançamentos e 60% na mesma categoria).</p></Vazio>}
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
      {s.dados && lista.length === 0 && <Vazio titulo="Nenhum candidato com 50 pontos ou mais." icone="conferido" />}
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
  respondido: { tom: "info", rotulo: "Cliente respondeu" },
  resolvido: { tom: "bom", rotulo: "Resolvido" },
  cancelado: { tom: "neutro", rotulo: "Descartado" },
};

/** O mesmo status, do ponto de vista de quem responde. */
const ROTULO_CLIENTE: Partial<Record<PedidoPendencia["status"], string>> = { enviado: "Falta responder", respondido: "Você respondeu", resolvido: "Resolvido" };

/** Pedidos ao cliente: o motor monta, o escritório edita e aprova, o cliente responde. */
function Pedidos({ id, ehCliente }: { id: number; ehCliente: boolean }) {
  const lista = useAssincrono(() => api.pedidos(id), [id]);
  // o cliente respondeu (ou o escritório mexeu em outra aba): a lista se atualiza sem F5
  // a consulta leve é do escritório; o cliente não tem acesso a ela
  useAtualizarSozinho(consultaVersaoPedidos(id, ehCliente), lista.recarregar, [id, ehCliente]);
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
          O cliente responde item por item por um link, sem senha, e pode mandar foto do comprovante.
        </p>
      )}
      {!ehCliente && <NumeroWhatsapp id={id} />}
      {erro && <CaixaErro mensagem={erro} />}
      {aviso && <p className="aviso-acesso ok" role="status">{aviso}</p>}
      {rasc && (
        <div className="pedido-editor">
          {rasc.itens.length === 0 && !rasc.perguntas?.length ? (
            <p className="suave">Nada para pedir: não há pendência que dependa do cliente (ou já está num pedido aberto).</p>
          ) : (
            <>
              <p className="suave">
                {rasc.itens.length > 0 ? `${qtd(rasc.itens.length, "item", "itens")} para o cliente` : "Nenhum lançamento para o cliente"}
                {rasc.perguntas?.length ? ` · ${qtd(rasc.perguntas.length, "pergunta", "perguntas")} do fechamento` : ""}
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
            {(rasc.itens.length > 0 || !!rasc.perguntas?.length) && (
              <button
                type="button"
                className="btn btn-pri btn-sm"
                disabled={ocupado}
                onClick={() => executar(() => api.criarPedido(id, rasc), () => { setRasc(null); setAviso("Rascunho salvo. Revise e envie quando quiser."); toast.success("Rascunho salvo"); })}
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
      {lista.dados && pedidos.length === 0 && ehCliente && <Vazio titulo="Nenhuma pendência no momento." icone="conferido" />}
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
  const st = ehCliente ? { ...STATUS_PEDIDO[p.status], rotulo: ROTULO_CLIENTE[p.status] ?? STATUS_PEDIDO[p.status].rotulo } : STATUS_PEDIDO[p.status];
  const titulo = ehCliente && p.valor ? `${qtd(p.itens.length, "pergunta", "perguntas")} do seu escritório` : p.assunto;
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
        <strong>{titulo}</strong>
        <small className="suave">{ehCliente ? (p.enviado_em ? `pedido de ${dataHora(p.enviado_em)}` : "") : situacaoPedido(p)}</small>
      </button>
      {aberto && (
        <div className="pedido-corpo">
          {!ehCliente && p.status !== "rascunho" && p.valor ? <ProgressoPedido p={p} id={id} ocupado={ocupado} executar={executar} aoAviso={aoAviso} /> : <pre className="pedido-texto">{p.corpo}</pre>}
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
                <textarea rows={5} value={resposta} onChange={(e) => setResposta(e.target.value)} placeholder="Explique cada item; se tiver comprovantes, envie em Enviar documentos." />
              </label>
              <button
                type="button"
                className="btn btn-pri btn-sm"
                disabled={ocupado || !resposta.trim()}
                onClick={() => executar(() => api.responderPedido(id, p.id, resposta), () => { aoAviso("Resposta enviada ao escritório."); toast.success("Resposta enviada"); })}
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
                  <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={() => executar(() => api.acaoPedido(id, p.id, "enviar"), (r) => aoAviso(r.avisos > 0 ? `Aprovado: ${qtd(r.avisos, "mensagem", "mensagens")} na fila de envio; só sai com enviador ligado (veja Equipe e acesso). O link de resposta também está abaixo.` : "Aprovado, mas nada saiu pelo sistema: mande o link pelo WhatsApp (botão abaixo)."))}>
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
              {p.whatsapp_url && (p.status === "enviado" || p.status === "respondido") && (
                <a className="btn btn-pri btn-sm" href={p.whatsapp_url} target="_blank" rel="noreferrer">
                  Enviar pelo WhatsApp
                </a>
              )}
              {p.link && <button type="button" className="btn btn-sec btn-sm" onClick={() => copiarTexto(p.link!, "Link de resposta copiado.", aoAviso)}>Copiar link</button>}
              {p.link && p.valor && p.valor.itens_faltando > 0 && (
                <button
                  type="button"
                  className="btn btn-sec btn-sm"
                  disabled={ocupado}
                  onClick={() => {
                    // abre a aba já no clique (o navegador bloqueia janela aberta depois de uma espera)
                    const aba = window.open("", "_blank");
                    void executar(() => api.lembrarPedido(id, p.id), (l) => {
                      if (l.enfileirado) {
                        aba?.close();
                        aoAviso("Lembrete na caixa de saída do WhatsApp, com o que ainda falta.");
                      } else if (aba) aba.location.href = l.whatsapp_url;
                      else aoAviso("Lembrete pronto; libere janelas novas para abrir o WhatsApp.");
                    });
                  }}
                >
                  Lembrar{p.lembretes ? ` (${p.lembretes}×)` : ""}
                </button>
              )}
              <button type="button" className="btn btn-sec btn-sm" onClick={copiar}>Copiar texto</button>
            </div>
          )}
        </div>
      )}
    </li>
  );
}

async function copiarTexto(texto: string, ok: string, aoAviso: (m: string) => void) {
  try {
    await navigator.clipboard.writeText(texto);
    aoAviso(ok);
  } catch {
    aoAviso("Não foi possível copiar; selecione o texto manualmente.");
  }
}

/** Número de WhatsApp da empresa: com a API ligada, o pedido sai sozinho; sem ela, o botão abre o WhatsApp com a mensagem pronta. */
function NumeroWhatsapp({ id }: { id: number }) {
  const w = useAssincrono(() => api.whatsappCliente(id), [id]);
  const [editando, setEditando] = useState(false);
  const [numero, setNumero] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  if (!w.dados) return null;
  const atual = w.dados.whatsapp;

  async function salvar(e: FormEvent) {
    e.preventDefault();
    setSalvando(true);
    setErro(null);
    try {
      await api.definirWhatsapp(id, numero.trim() || null);
      setEditando(false);
      w.recarregar();
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setSalvando(false);
    }
  }

  const legivel = (n: string) => (n.startsWith("55") && n.length >= 12 ? `(${n.slice(2, 4)}) ${n.slice(4, -4)}-${n.slice(-4)}` : `+${n}`);
  return (
    <div className="zap-numero">
      {!editando ? (
        <p>
          <span className="suave">WhatsApp da empresa:</span> {atual ? <strong>{legivel(atual)}</strong> : <span className="suave">não informado</span>}{" "}
          <button type="button" className="btn-link" onClick={() => { setNumero(atual ? legivel(atual) : ""); setEditando(true); }}>{atual ? "Trocar" : "Informar"}</button>
          <span className="suave"> · {w.dados.api_configurada ? "envio automático pelo WhatsApp ligado" : "o botão abre o WhatsApp com a mensagem e o link prontos"}</span>
        </p>
      ) : (
        <form className="zap-form" onSubmit={salvar}>
          <label className="campo"><span>WhatsApp da empresa (com DDD)</span>
            <input inputMode="tel" autoComplete="tel" placeholder="(11) 98765-4321" value={numero} onChange={(e) => setNumero(e.target.value)} autoFocus />
          </label>
          <button className="btn btn-pri btn-sm" type="submit" disabled={salvando}>{salvando ? <Spinner rotulo="Salvando…" /> : "Salvar"}</button>
          <button className="btn btn-sec btn-sm" type="button" onClick={() => setEditando(false)}>Cancelar</button>
          {erro && <ErroAcesso>{erro}</ErroAcesso>}
        </form>
      )}
    </div>
  );
}

/** Quanto do pedido já foi explicado, em reais, e a resposta de cada item (com comprovante). */
function ProgressoPedido({
  p, id, ocupado, executar, aoAviso,
}: {
  p: PedidoPendencia;
  id: number;
  ocupado: boolean;
  executar: <T>(f: () => Promise<T>, ok?: (r: T) => void) => Promise<void>;
  aoAviso: (m: string) => void;
}) {
  const v = p.valor!;
  const respostas = p.respostas ?? [];
  const devolucoes = p.devolucoes ?? [];
  const [devolvendo, setDevolvendo] = useState<string | null>(null);
  const [nota, setNota] = useState("");
  const doItem = (tipo: string, ref: number) => respostas.filter((r) => r.tipo === tipo && r.ref_id === ref);
  const devolucao = (tipo: string, ref: number) => [...devolucoes].reverse().find((d) => d.tipo === tipo && d.ref_id === ref);
  const aberto = p.status === "enviado" || p.status === "respondido";
  const gerais = respostas.filter((r) => r.tipo === null);
  const geral = !!p.resposta?.trim();
  const pct = v.total > 0 ? Math.round((v.respondido / v.total) * 100) : 100;
  return (
    <div className="zap-progresso">
      <p>
        {v.itens_faltando === 0 ? <strong>Tudo respondido</strong> : <>Faltam <strong>{moeda(v.faltando)}</strong> de {moeda(v.total)} sem explicação</>}
        <span className="suave"> · {v.itens_respondidos} de {qtd(v.itens, "item respondido", "itens respondidos")}</span>
      </p>
      <div className="resp-barra" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100} aria-label="Valor já explicado"><span style={{ width: `${pct}%` }} /></div>
      {p.recado && <p className="suave">Recado que vai no link e no WhatsApp: {p.recado}</p>}
      <ul className="zap-itens">
        {agrupar(p.itens).map((g) => {
          const i = g[0];
          const chave = `${i.tipo}:${i.ref_id}`;
          const rs = doItem(i.tipo, i.ref_id);
          const dev = devolucao(i.tipo, i.ref_id);
          const novas = rs.filter((r) => !dev || r.id > dev.ate_resposta);
          const total = g.reduce((t, x) => t + Math.round(Math.abs(x.valor) * 100), 0) / 100;
          return (
            <li key={chave} className={novas.length ? "zap-ok" : ""}>
              <div className="zap-item-cab">
                <span>{g.length > 1 ? `${g.length}× ${moeda(i.valor)} · de ${data(i.data)} a ${data(g[g.length - 1].data)}` : data(i.data)} · {i.descricao || "sem descrição"}</span>
                <span className="num">{moeda(total)}</span>
              </div>
              {rs.length > 0 ? rs.map((r) => <Resposta key={r.id} r={r} id={id} pedido={p.id} devolvida={!!dev && r.id <= dev.ate_resposta} />) : geral && !dev ? <span className="suave">respondido no texto geral pelo portal (abaixo)</span> : <span className="suave">sem resposta</span>}
              {dev && <p className="zap-devolvido">Devolvido ao cliente{dev.usuario ? ` por ${dev.usuario}` : ""}: “{dev.nota}”{novas.length === 0 && <span className="suave"> · esperando a nova resposta no mesmo link</span>}</p>}
              {novas.length > 0 && i.tipo === "movimento" && <Link className="link" to="/ajustes">Lançar em Ajustes (Rodar o agente)</Link>}
              {aberto && novas.length > 0 && devolvendo !== chave && (
                <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => { setDevolvendo(chave); setNota(""); }}>
                  Devolver ao cliente
                </button>
              )}
              {devolvendo === chave && (
                <div className="zap-devolver">
                  <label className="campo">
                    <span>O que o cliente precisa corrigir</span>
                    <textarea rows={2} maxLength={4000} value={nota} onChange={(e) => setNota(e.target.value)} placeholder="Ex.: esse PIX foi enviado, não recebido; o que foi pago?" />
                  </label>
                  <div className="acoes-linha">
                    <button
                      type="button"
                      className="btn btn-pri btn-sm"
                      disabled={ocupado || !nota.trim()}
                      onClick={() => executar(() => api.devolverPedido(id, p.id, i.tipo, g.map((x) => x.ref_id), nota), () => { setDevolvendo(null); aoAviso("Item devolvido: ele reabre no mesmo link. Avise o cliente pelo WhatsApp (botão abaixo)."); })}
                    >
                      Devolver
                    </button>
                    <button type="button" className="btn btn-sec btn-sm" onClick={() => setDevolvendo(null)}>Cancelar</button>
                  </div>
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {gerais.length > 0 && (
        <div className="zap-gerais">
          <span className="suave">Mensagens pelo WhatsApp (sem item)</span>
          {gerais.map((r) => <Resposta key={r.id} r={r} id={id} pedido={p.id} />)}
        </div>
      )}
    </div>
  );
}

const CANAL = { link: "pelo link", portal: "pelo portal", whatsapp: "pelo WhatsApp" } as const;

function Resposta({ r, id, pedido, devolvida = false }: { r: RespostaItem; id: number; pedido: number; devolvida?: boolean }) {
  const [erro, setErro] = useState<string | null>(null);
  return (
    <p className={`zap-resposta${devolvida ? " zap-resposta-devolvida" : ""}`}>
      {devolvida && <span className="suave">resposta devolvida: </span>}
      {r.texto && <span>“{r.texto}”</span>}
      {r.anexo_nome && (
        <button type="button" className="btn-link" onClick={() => api.abrirAnexo(id, pedido, r.id).catch((e) => setErro(textoErro(e)))}>
          {r.anexo_tipo?.startsWith("image/") ? "ver foto" : "ver comprovante"}
        </button>
      )}
      <span className="suave"> · {CANAL[r.canal]} · {dataHora(r.criada_em.replace(" ", "T") + "Z")}</span>
      {erro && <span className="erro-acesso"> {erro}</span>}
    </p>
  );
}
