import { useEffect, useRef, useState, type FormEvent } from "react";
import { api, textoErro, type Devolucao, type ItemPedido, type PedidoPublico, type RespostaItem } from "../api";
import { agrupar, data, moeda, qtd } from "../format";
import { Icone } from "../components/Icone";
import { CaixaErro, Skeleton, Spinner } from "../components/ui";
import { ErroAcesso } from "../components/Acesso";
import { Assinatura } from "../components/Marca";

const chave = (i: { tipo: string | null; ref_id: number | null }) => `${i.tipo}:${i.ref_id}`;



/** Página aberta pelo link do WhatsApp/e-mail: o cliente responde item por item, sem senha. */
export function ResponderPedido({ token }: { token: string }) {
  const [p, setP] = useState<PedidoPublico | null>(null);
  const [erro, setErro] = useState<string | null>(null);

  useEffect(() => {
    document.title = "Responder ao escritório · Ledvia";
    api.pedidoPublico(token).then(setP, (e) => setErro(textoErro(e)));
  }, [token]);

  if (erro) {
    return (
      <main className="resp-pagina">
        <CaixaErro mensagem={erro} />
      </main>
    );
  }
  if (!p) {
    return (
      <main className="resp-pagina" aria-busy="true">
        <Skeleton altura={28} largura="60%" />
        <Skeleton altura={90} />
        <Skeleton altura={140} />
      </main>
    );
  }
  const porItem = new Map<string, RespostaItem[]>();
  for (const r of p.respostas) porItem.set(chave(r), [...(porItem.get(chave(r)) ?? []), r]);
  const v = p.valor;
  const progresso = v.total > 0 ? Math.round((v.respondido / v.total) * 100) : 100;

  return (
    <main className="resp-pagina">
      <header className="resp-cab">
        <span className="resp-marca"><Assinatura tamanho={22} /></span>
        <p className="suave">{p.escritorio} pede, para fechar o mês da</p>
        <h1>{p.cliente}</h1>
      </header>
      {p.recado && (
        <section className="resp-recado">
          <p className="suave">Recado do escritório</p>
          {p.recado.split("\n").map((l, i) => <p key={i}>{l}</p>)}
        </section>
      )}

      <section className="resp-resumo" aria-live="polite">
        {v.itens_faltando === 0 ? (
          <p className="resp-pronto"><Icone nome="ok" /> Tudo respondido. Obrigado! O escritório já recebeu.</p>
        ) : (
          <>
            <p className="resp-falta">
              Faltam <strong>{moeda(v.faltando)}</strong> sem explicação
            </p>
            <p className="suave">{qtd(v.itens_faltando, "item", "itens")} de {v.itens} · cada resposta vai direto para o escritório</p>
          </>
        )}
        <div className="resp-barra" role="progressbar" aria-valuenow={progresso} aria-valuemin={0} aria-valuemax={100} aria-label="Valor já explicado">
          <span style={{ width: `${progresso}%` }} />
        </div>
      </section>

      <ol className="resp-itens">
        {agrupar(p.itens).map((g) => (
          <Item key={chave(g[0])} token={token} grupo={g} respostas={porItem.get(chave(g[0])) ?? []} devolucao={[...(p.devolucoes ?? [])].reverse().find((d) => chave(d) === chave(g[0]))} aoResponder={setP} />
        ))}
      </ol>
      <p className="suave resp-rodape">Link válido até {data(p.validade)}. Dúvidas? Responda a mensagem do escritório.</p>
    </main>
  );
}

function Item({ token, grupo, respostas: todas, devolucao, aoResponder }: { token: string; grupo: ItemPedido[]; respostas: RespostaItem[]; devolucao?: Devolucao; aoResponder: (p: PedidoPublico) => void }) {
  const item = grupo[0];
  const varios = grupo.length > 1;
  // item devolvido pelo escritório: só valem as respostas depois da devolução
  const respostas = devolucao ? todas.filter((r) => r.id > devolucao.ate_resposta) : todas;
  const respondido = respostas.some((r) => r.texto.trim() || r.anexo_nome);
  const [aberto, setAberto] = useState(false);
  const [texto, setTexto] = useState("");
  const [arquivo, setArquivo] = useState<File | null>(null);
  const [enviando, setEnviando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const entrada = useRef<HTMLInputElement>(null);
  const tipo = item.tipo === "movimento" ? "Movimento no banco" : "Lançamento sem categoria";

  async function enviar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    const f = new FormData();
    f.set("tipo", item.tipo);
    for (const i of grupo) f.append("ref_id", String(i.ref_id));
    f.set("texto", texto);
    if (arquivo) f.set("arquivo", arquivo);
    try {
      aoResponder(await api.responderPublico(token, f));
      setTexto("");
      setArquivo(null);
      setAberto(false);
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }

  return (
    <li className={`resp-item${respondido ? " resp-ok" : ""}`}>
      <div className="resp-item-cab">
        <div>
          <span className="suave">{tipo} · {varios ? `${grupo.length}× de ${data(item.data)} a ${data(grupo[grupo.length - 1].data)}` : data(item.data)}</span>
          <strong>{item.descricao || "sem descrição"}</strong>
          {varios && <span className="suave">{moeda(Math.abs(item.valor))} cada · uma resposta vale para todos</span>}
        </div>
        <span className="resp-valor">{moeda(grupo.reduce((t, i) => t + Math.round(Math.abs(i.valor) * 100), 0) / 100)}</span>
      </div>
      {devolucao && !respondido && (
        <p className="resp-devolvido" role="note">
          <strong>O escritório pediu de novo:</strong> {devolucao.nota}
        </p>
      )}
      {respostas.map((r) => (
        <p key={r.id} className="resp-dada">
          <Icone nome="ok" /> {r.texto || "Comprovante enviado"}
          {r.anexo_nome && <span className="suave"> · {r.anexo_nome}</span>}
        </p>
      ))}
      {!aberto ? (
        <button type="button" className={`btn ${respondido ? "btn-sec" : "btn-pri"}`} onClick={() => setAberto(true)}>
          {respondido ? "Acrescentar" : "Responder"}
        </button>
      ) : (
        <form className="resp-form" onSubmit={enviar}>
          <label className="campo">
            <span>O que foi?</span>
            <textarea rows={3} maxLength={4000} value={texto} onChange={(e) => setTexto(e.target.value)} placeholder="Ex.: aporte do sócio, pagamento do fornecedor X, tarifa do banco" autoFocus />
          </label>
          <input ref={entrada} type="file" accept="image/*,application/pdf" hidden onChange={(e) => setArquivo(e.target.files?.[0] ?? null)} />
          <button type="button" className="btn btn-sec" onClick={() => entrada.current?.click()}>
            {arquivo ? `Anexo: ${arquivo.name} (trocar)` : "Anexar foto ou PDF do comprovante"}
          </button>
          {erro && <ErroAcesso>{erro}</ErroAcesso>}
          <div className="resp-acoes">
            <button className="btn btn-pri" type="submit" disabled={enviando || (!texto.trim() && !arquivo)}>
              {enviando ? <Spinner rotulo="Enviando…" /> : "Enviar resposta"}
            </button>
            <button type="button" className="btn btn-sec" onClick={() => setAberto(false)}>Cancelar</button>
          </div>
        </form>
      )}
    </li>
  );
}
