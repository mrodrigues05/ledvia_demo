import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import ReactMarkdown from "react-markdown";
import { Database } from "lucide-react";
import remarkGfm from "remark-gfm";
import { mensagemDeErro, type MensagemChat, type PassoAgente, type Verificacao } from "../api";
import { SeloConferencia } from "../components/Conferencia";
import { useEstado, useIaLigada } from "../estado";
import { lerSSE } from "../sse";
import { cabecalhoAuth } from "../sessao";
import { nomeFerramenta } from "../format";
import { Icone } from "../components/Icone";
import { Spinner, TabelaDados } from "../components/ui";
import { useAcesso } from "../components/Acesso";
import { Simbolo } from "../components/Marca";
import { CartaoProposta } from "../components/agentes/Propostas";

interface Turno {
  id: number;
  role: "user" | "assistant";
  texto: string;
  /** Texto da IA chegando, frase a frase; a conferência completa vem com a resposta. */
  rascunho?: string;
  passos: PassoAgente[];
  verificacao?: Verificacao;
  erro?: string;
  emAndamento?: boolean;
  interrompido?: boolean;
}

// Conversas mantidas em memória por cliente enquanto a aba estiver aberta.
const conversas = new Map<string, Turno[]>();
let proximoId = 1;

/** Conversa salva; um turno que ficou "em andamento" (tela fechada no meio) vira interrompido. */
function carregarConversa(chave: string): Turno[] {
  return (conversas.get(chave) ?? []).map((t) =>
    t.emAndamento ? { ...t, emAndamento: false, interrompido: !t.texto && !t.erro } : t,
  );
}

/** Perguntas diretas: o motor responde na hora, sem IA. */
const SUGESTOES_DIRETAS = [
  "Qual foi a receita do mês passado?",
  "Qual a margem?",
  "Quanto tenho vencido a receber?",
  "Quais as maiores despesas?",
];

const SUGESTOES_CLIENTE = [
  "Qual foi a margem do mês passado?",
  "Por que o resultado caiu este mês?",
  "Quem está devendo para este cliente?",
  "Qual a maior despesa do ano?",
  "Compare a receita deste trimestre com o anterior.",
  "Existem lançamentos sem categoria ou duplicados?",
  "De onde vêm os dados deste cliente?",
];

const SUGESTOES_DONO = [
  "Por que o lucro mudou este mês?",
  "Quem está me devendo?",
  "Qual foi a minha maior despesa do ano?",
  "Quanto preciso vender para empatar?",
];

const SUGESTOES_ESCRITORIO = [
  "Quais clientes tiveram prejuízo no último mês?",
  "Ranking dos clientes por receita no ano.",
  "Quais clientes têm mais títulos vencidos a receber?",
  "Quais clientes têm problemas de qualidade nos dados?",
];

function PassoCard({ passo, indice }: { passo: PassoAgente; indice: number }) {
  const temSql = !!passo.sql;
  const contas = passo.resultados;
  const temContas = !!contas && contas.length > 0;
  const temTabela = (!!passo.colunas && passo.colunas.length > 0 && !!passo.linhas) || temContas;
  const expansivel = temSql || temTabela;
  const cabecalho = (
    <>
      <span className="passo-num" aria-hidden="true">{indice + 1}</span>
      <span className="passo-nome">{nomeFerramenta(passo.ferramenta)}</span>
      {passo.resumo && <span className="passo-resumo">· {passo.resumo}</span>}
    </>
  );
  if (!expansivel) {
    return (
      <div className="passo">
        <div className="passo-cab">{cabecalho}</div>
      </div>
    );
  }
  return (
    <details className="passo">
      <summary className="passo-cab">
        {cabecalho}
        <span className="passo-chevron" aria-hidden="true"><Icone nome="chevron" tamanho={14} /></span>
      </summary>
      <div className="passo-corpo">
        {temSql && (
          <details className="passo-sql" open>
            <summary>Consulta feita aos dados</summary>
            <pre><code>{passo.sql}</code></pre>
          </details>
        )}
        {temTabela && (
          <>
            {temContas ? (
              <TabelaDados
                colunas={["conta", "expressão", "resultado do motor"]}
                linhas={contas!.map((c) => [c.rotulo, c.expressao, c.erro ?? c.valor])}
              />
            ) : (
              <>
                <TabelaDados colunas={passo.colunas!} linhas={passo.linhas!} />
                {passo.linhas!.length >= 50 && <small className="suave">Mostrando as primeiras 50 linhas.</small>}
              </>
            )}
          </>
        )}
      </div>
    </details>
  );
}

function Mensagem({ t }: { t: Turno }) {
  if (t.role === "user") {
    return (
      <div className="msg msg-usuario">
        <div className="bolha">{t.texto}</div>
      </div>
    );
  }
  return (
    <div className="msg msg-ia">
      <span className="avatar-ia" aria-hidden="true"><Simbolo tamanho={28} /></span>
      <div className="msg-ia-corpo">
        {t.passos.length > 0 && (
          <div className="passos" aria-label="Passos do agente">
            <p className="passos-titulo"><Database size={14} strokeWidth={2} aria-hidden className="icone" /> De onde vêm os números</p>
            {t.passos.map((p, i) => <PassoCard key={i} passo={p} indice={i} />)}
          </div>
        )}
        {t.passos.some((p) => p.proposta) && (
          <div className="propostas">
            {t.passos.filter((p) => p.proposta).map((p) => <CartaoProposta key={p.proposta!.id} inicial={p.proposta!} />)}
          </div>
        )}
        {t.emAndamento && !t.texto && !t.rascunho && (
          <div className="pensando">
            <Spinner rotulo={t.passos.length === 0 ? "Pensando…" : "Analisando os resultados…"} />
          </div>
        )}
        {!t.texto && t.rascunho && (
          <div className="markdown rascunho" aria-live="polite">
            <ReactMarkdown remarkPlugins={[remarkGfm]}>{t.rascunho}</ReactMarkdown>
            {t.emAndamento ? (
              <small className="suave rascunho-aviso"><Spinner rotulo="Escrevendo · conferindo cada frase" /></small>
            ) : (
              <small className="suave rascunho-aviso">Parou antes do fim da conferência: não use este trecho.</small>
            )}
          </div>
        )}
        {t.texto && (
          <div className="markdown msg-ia-resposta">
            <ReactMarkdown remarkPlugins={[remarkGfm]}>{t.texto}</ReactMarkdown>
          </div>
        )}
        {t.texto && !t.emAndamento && <SeloConferencia v={t.verificacao} />}
        {t.erro && (
          <div className="caixa-erro caixa-erro-inline" role="alert">
            <Icone nome="erro" />
            <span>{t.erro}</span>
          </div>
        )}
        {t.interrompido && <small className="suave">Interrompido.</small>}
      </div>
    </div>
  );
}

export function Assistente() {
  const { selecao, selecionar, cliente, clientes } = useEstado();
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const iaLigada = useIaLigada();
  const chave = selecao === "todos" ? "todos" : String(selecao ?? "");
  const [turnos, setTurnosState] = useState<Turno[]>(() => carregarConversa(chave));
  const [texto, setTexto] = useState("");
  const [rodando, setRodando] = useState(false);
  const abort = useRef<AbortController | null>(null);
  const fimRef = useRef<HTMLDivElement>(null);
  const entradaRef = useRef<HTMLTextAreaElement>(null);
  const local = useLocation();
  const navegar = useNavigate();
  const prefillFeito = useRef<string | null>(null);

  // Troca de cliente: aborta e carrega a conversa daquele cliente.
  const chaveAnterior = useRef(chave);
  useEffect(() => {
    if (chaveAnterior.current === chave) return;
    chaveAnterior.current = chave;
    const c = abort.current;
    abort.current = null; // o fluxo antigo para de atualizar a tela
    c?.abort();
    setTurnosState(carregarConversa(chave));
    setRodando(false);
  }, [chave]);

  useEffect(() => () => abort.current?.abort(), []);

  useEffect(() => {
    fimRef.current?.scrollIntoView({ block: "end" });
  }, [turnos]);

  function setTurnos(f: (t: Turno[]) => Turno[]) {
    setTurnosState((atual) => {
      const novo = f(atual);
      conversas.set(chave, novo);
      return novo;
    });
  }

  function atualizarUltimoTurno(f: (t: Turno) => Turno) {
    setTurnos((ts) => (ts.length ? [...ts.slice(0, -1), f(ts[ts.length - 1])] : ts));
  }

  async function enviar(pergunta: string) {
    const q = pergunta.trim();
    if (!q || rodando) return;
    const historico: MensagemChat[] = [];
    for (const t of turnos) {
      if (t.role === "user") historico.push({ role: "user", content: t.texto });
      else if (t.texto) historico.push({ role: "assistant", content: t.texto });
    }
    // Garante alternância user/assistant (pergunta sem resposta anterior é descartada).
    const limpo: MensagemChat[] = [];
    for (const m of historico) {
      if (limpo.length && limpo[limpo.length - 1].role === m.role) limpo[limpo.length - 1] = m;
      else limpo.push(m);
    }
    if (limpo.length && limpo[limpo.length - 1].role === "user") limpo.pop();
    limpo.push({ role: "user", content: q });

    setTexto("");
    setTurnos((ts) => [
      ...ts,
      { id: proximoId++, role: "user", texto: q, passos: [] },
      { id: proximoId++, role: "assistant", texto: "", passos: [], emAndamento: true },
    ]);
    setRodando(true);
    const ctrl = new AbortController();
    abort.current = ctrl;
    let terminou = false;
    const atualizarUltimo = (f: (t: Turno) => Turno) => {
      if (abort.current === ctrl) atualizarUltimoTurno(f);
    };

    try {
      const res = await fetch("/api/chat", {
        method: "POST",
        headers: { "Content-Type": "application/json", Accept: "text/event-stream", ...cabecalhoAuth() },
        body: JSON.stringify({ cliente_id: selecao === "todos" ? null : selecao, mensagens: limpo }),
        signal: ctrl.signal,
      });
      if (!res.ok || !res.body) {
        const msg = res.ok ? "Resposta vazia do servidor." : await mensagemDeErro(res);
        atualizarUltimo((t) => ({ ...t, erro: msg }));
        return;
      }
      await lerSSE(res.body, (ev) => {
        let d: Record<string, unknown> = {};
        try {
          d = ev.data ? (JSON.parse(ev.data) as Record<string, unknown>) : {};
        } catch {
          d = {};
        }
        if (ev.event === "parcial") {
          const tx = typeof d.texto === "string" ? d.texto : "";
          atualizarUltimo((t) => ({ ...t, rascunho: (t.rascunho ?? "") + tx }));
        } else if (ev.event === "passo") {
          // um passo novo (ferramenta ou correção) descarta o rascunho
          atualizarUltimo((t) => ({ ...t, rascunho: undefined, passos: [...t.passos, d as unknown as PassoAgente] }));
        } else if (ev.event === "verificacao") {
          atualizarUltimo((t) => ({ ...t, verificacao: d as unknown as Verificacao }));
        } else if (ev.event === "resposta") {
          const tx = typeof d.texto === "string" ? d.texto : "";
          atualizarUltimo((t) => ({
            ...t,
            rascunho: undefined,
            texto: t.texto ? `${t.texto}\n\n${tx}` : tx,
          }));
        } else if (ev.event === "erro") {
          const m = typeof d.mensagem === "string" ? d.mensagem : "Erro no assistente.";
          atualizarUltimo((t) => ({ ...t, erro: m }));
        } else if (ev.event === "fim") {
          terminou = true;
        }
      });
      if (!terminou) {
        atualizarUltimo((t) => (t.texto || t.erro ? t : { ...t, erro: "A conexão terminou antes da resposta. Tente novamente." }));
      }
    } catch (e) {
      if (ctrl.signal.aborted) {
        atualizarUltimo((t) => ({ ...t, interrompido: true }));
      } else {
        atualizarUltimo((t) => ({
          ...t,
          erro: e instanceof TypeError ? "Sem conexão com o servidor. Verifique se o back-end está rodando." : String(e),
        }));
      }
    } finally {
      if (abort.current === ctrl) {
        atualizarUltimo((t) => ({ ...t, emAndamento: false }));
        abort.current = null;
        setRodando(false);
      }
      entradaRef.current?.focus();
    }
  }

  // Pergunta vinda de outra tela (chips do Painel): envia direto.
  useEffect(() => {
    const p = (local.state as { pergunta?: string } | null)?.pergunta;
    if (p && prefillFeito.current !== local.key && selecao !== null) {
      prefillFeito.current = local.key;
      navegar(".", { replace: true, state: null });
      void enviar(p);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [local.key, selecao]);

  function aoTeclar(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      void enviar(texto);
    }
  }

  function parar() {
    abort.current?.abort();
  }

  function novaConversa() {
    const c = abort.current;
    abort.current = null;
    c?.abort();
    setRodando(false);
    conversas.delete(chave);
    setTurnosState([]);
  }

  const escopo = selecao === "todos" ? `Todos os clientes (${clientes.length})` : (cliente?.nome ?? "—");
  // sem IA, o motor ainda responde perguntas diretas sobre um cliente
  const soMotor = !iaLigada && selecao !== "todos";
  const podePerguntar = iaLigada || soMotor;
  const sugestoes = selecao === "todos" ? SUGESTOES_ESCRITORIO : !iaLigada ? SUGESTOES_DIRETAS : ehCliente ? SUGESTOES_DONO : SUGESTOES_CLIENTE;

  return (
    <div className="pagina pagina-chat acab">
      <header className="pagina-cab">
        <div>
          <h1>Perguntar</h1>
          {ehCliente ? (
            <p className="suave">Sobre os números de {escopo}. Meses que o seu contador ainda não revisou podem mudar.</p>
          ) : (
            <label className="seletor-comp">
              <span>Sobre</span>
              <select value={String(selecao ?? "")} onChange={(e) => selecionar(e.target.value === "todos" ? "todos" : Number(e.target.value))}>
                <option value="todos">Todos os clientes ({clientes.length})</option>
                {clientes.map((c) => <option key={c.id} value={c.id}>{c.nome}</option>)}
              </select>
            </label>
          )}
        </div>
        {turnos.length > 0 && (
          <button type="button" className="btn btn-sec btn-sm" onClick={novaConversa}>
            <Icone nome="mais" tamanho={15} /> Nova conversa
          </button>
        )}
      </header>

      <div className="chat-rolagem">
        {turnos.length === 0 ? (
          <div className="chat-vazio">
            <Simbolo tamanho={44} />
            <h2>{ehCliente ? "O que você quer saber da sua empresa?" : `O que você quer saber ${selecao === "todos" ? "da carteira" : "deste cliente"}?`}</h2>
            <p className="suave">{ehCliente ? "Respondo com os seus números e mostro a conta." : "A resposta sai dos números calculados pelo motor, com a conta à mostra."}</p>
            {soMotor && (
              <p className="aviso-sem-ia">
                <Icone nome="info" tamanho={16} /> A IA está desligada aqui. O motor de cálculo responde na hora perguntas diretas sobre um
                número de um mês: receita, despesa, resultado, margem, caixa, vencidos e maiores despesas.
              </p>
            )}
            {!podePerguntar ? (
              <p className="aviso-sem-ia">
                <Icone nome="info" tamanho={16} /> A IA não está configurada neste servidor, então o assistente está desligado.
                Painel, fechamento, planejamento e cenários continuam funcionando: as contas são do motor.
              </p>
            ) : (
            <div className="sugestoes">
              {sugestoes.map((s) => (
                <button key={s} type="button" className="sugestao" onClick={() => void enviar(s)}>
                  {s}
                </button>
              ))}
            </div>
            )}
          </div>
        ) : (
          <div className="chat-lista">
            {turnos.map((t) => <Mensagem key={t.id} t={t} />)}
            <div ref={fimRef} />
          </div>
        )}
      </div>

      <form
        className="chat-entrada"
        onSubmit={(e) => {
          e.preventDefault();
          void enviar(texto);
        }}
      >
        <textarea
          ref={entradaRef}
          value={texto}
          onChange={(e) => setTexto(e.target.value)}
          onKeyDown={aoTeclar}
          placeholder={soMotor ? "Ex.: Qual foi a receita de outubro?" : "Ex.: Qual foi a margem de outubro e o que mais pesou nas despesas?"}
          rows={2}
          aria-label="Sua pergunta"
          disabled={!podePerguntar}
          autoFocus
        />
        {rodando ? (
          <button type="button" className="btn btn-sec" onClick={parar}>
            <Icone nome="parar" tamanho={15} /> Parar
          </button>
        ) : (
          <button type="submit" className="btn btn-pri" disabled={!texto.trim() || !podePerguntar}>
            <Icone nome="enviar" tamanho={15} /> Enviar
          </button>
        )}
      </form>
      <small className="chat-dica suave">Enter envia · Shift+Enter quebra linha</small>
    </div>
  );
}
