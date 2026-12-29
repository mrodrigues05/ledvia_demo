import { useState } from "react";
import { Navigate } from "react-router-dom";
import { toast } from "sonner";
import { CalendarClock, Check, FileUp, MessageCircle, FileText, TriangleAlert } from "lucide-react";
import { api, textoErro, type LinhaObrigacao, type PainelObrigacoes, type SituacaoGuia } from "../api";
import { useAcesso } from "../components/Acesso";
import { useAssincrono } from "../hooks";
import { competenciaLonga, data, horaLocal, moeda } from "../format";
import { Badge, CaixaErro, Cartao, Modal, SeletorCompetencia, Skeleton, Vazio, type Tom } from "../components/ui";

const SITUACAO: Record<SituacaoGuia, { rotulo: string; tom: Tom }> = {
  a_gerar: { rotulo: "A gerar", tom: "neutro" },
  enviada: { rotulo: "Enviada", tom: "info" },
  aberta: { rotulo: "Aberta pelo cliente", tom: "bom" },
  paga: { rotulo: "Paga", tom: "bom" },
};

const mesDeHoje = () => new Date().toISOString().slice(0, 7);

/** Obrigações do mês da carteira: o que vence, de quem, quem cuida e se o cliente recebeu e abriu a guia. */
export function Obrigacoes() {
  const { usuario } = useAcesso();
  const [mes, setMes] = useState(mesDeHoje);
  const [cliente, setCliente] = useState("");
  const [situacao, setSituacao] = useState("");
  const [responsavel, setResponsavel] = useState("");
  const [soAtrasadas, setSoAtrasadas] = useState(false);
  const [envio, setEnvio] = useState<LinhaObrigacao | null>(null);
  const r = useAssincrono(() => api.obrigacoes(mes), [mes]);
  if (usuario.papel === "cliente") return <Navigate to="/" replace />;
  const p = r.dados;
  const linhas = (p?.linhas ?? []).filter(
    (l) =>
      (!cliente || String(l.cliente_id) === cliente) &&
      (!situacao || l.situacao === situacao) &&
      (!responsavel || (responsavel === "ninguem" ? l.responsavel_id == null : String(l.responsavel_id) === responsavel)) &&
      (!soAtrasadas || l.atrasada),
  );
  const perfil = p?.perfis.find((c) => String(c.cliente_id) === cliente);

  async function executar(f: () => Promise<unknown>, ok?: string) {
    try {
      await f();
      if (ok) toast.success(ok);
      r.recarregar();
    } catch (e) {
      toast.error(textoErro(e));
    }
  }

  return (
    <div className="pagina obrigacoes">
      <header className="pagina-cab">
        <div>
          <h1>Obrigações e guias</h1>
          <p className="suave">O que vence em {competenciaLonga(mes)} em toda a carteira</p>
        </div>
        <SeletorCompetencia valor={mes} aoMudar={setMes} rotulo="Vencimento em" />
      </header>
      <p className="nota-pagina">
        O calendário sai do regime de cada cliente: DAS no dia 20, PIS e Cofins no dia 25, IRPJ e CSLL no fim do trimestre, DCTFWeb e FGTS
        para quem tem folha, DEFIS em março. Vencimento em fim de semana ou feriado nacional já vem ajustado pela regra de cada guia. As
        regras estão para o contador validar.
      </p>
      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {!p && !r.erro && <Skeleton altura={320} />}
      {p && (
        <>
          <Contagem p={p} />
          {p.fora.length > 0 && (
            <ul className="obrig-fora">
              {p.fora.map(([c, t]) => (
                <li key={c + t}><TriangleAlert size={15} aria-hidden="true" /> {c}: {t}</li>
              ))}
            </ul>
          )}
          <Cartao
            titulo="Vencimentos do mês"
            acao={
              <div className="obrig-filtros">
                <label className="campo">
                  <span>Cliente</span>
                  <select value={cliente} onChange={(e) => setCliente(e.target.value)}>
                    <option value="">Todos</option>
                    {p.perfis.map((c) => <option key={c.cliente_id} value={c.cliente_id}>{c.nome}</option>)}
                  </select>
                </label>
                <label className="campo">
                  <span>Situação</span>
                  <select value={situacao} onChange={(e) => setSituacao(e.target.value)}>
                    <option value="">Todas</option>
                    {Object.entries(SITUACAO).map(([k, v]) => <option key={k} value={k}>{v.rotulo}</option>)}
                  </select>
                </label>
                <label className="campo">
                  <span>Responsável</span>
                  <select value={responsavel} onChange={(e) => setResponsavel(e.target.value)}>
                    <option value="">Todos</option>
                    <option value="ninguem">Sem responsável</option>
                    {p.equipe.map((u) => <option key={u.id} value={u.id}>{u.nome}</option>)}
                  </select>
                </label>
                <label className="obrig-marcar">
                  <input type="checkbox" checked={soAtrasadas} onChange={(e) => setSoAtrasadas(e.target.checked)} /> Só atrasadas
                </label>
              </div>
            }
          >
            {perfil && (
              <div className="obrig-perfil">
                <span className="suave">O que muda o calendário de {perfil.nome}:</span>
                <label className="obrig-marcar">
                  <input type="checkbox" checked={perfil.tem_folha} onChange={(e) => executar(() => api.perfilObrigacoes(perfil.cliente_id, e.target.checked, perfil.tem_parcelamento), "Calendário atualizado.")} /> Tem folha de pagamento
                </label>
                <label className="obrig-marcar">
                  <input type="checkbox" checked={perfil.tem_parcelamento} onChange={(e) => executar(() => api.perfilObrigacoes(perfil.cliente_id, perfil.tem_folha, e.target.checked), "Calendário atualizado.")} /> Tem parcelamento
                </label>
              </div>
            )}
            {linhas.length === 0 ? (
              <Vazio titulo={p.linhas.length ? "Nada com esses filtros" : "Nada vence neste mês"} icone="checklist" />
            ) : (
              <div className="tabela-rolagem">
                <table className="tabela obrig-tabela">
                  <thead>
                    <tr>
                      <th>Vencimento</th>
                      <th>Cliente</th>
                      <th>Obrigação</th>
                      <th>Responsável</th>
                      <th>Situação</th>
                      <th className="num">Valor da guia</th>
                      <th>Ações</th>
                    </tr>
                  </thead>
                  <tbody>
                    {linhas.map((l) => (
                      <Linha key={`${l.cliente_id}-${l.chave}-${l.competencia}`} l={l} equipe={p.equipe} aoEnviar={() => setEnvio(l)} executar={executar} />
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Cartao>
        </>
      )}
      {envio && <EnviarGuia l={envio} aoFechar={() => setEnvio(null)} aoEnviar={() => { setEnvio(null); r.recarregar(); }} />}
    </div>
  );
}

function Contagem({ p }: { p: PainelObrigacoes }) {
  const c = p.contagem;
  return (
    <div className="tiles obrig-tiles">
      <div className="tile"><span className="tile-rotulo">Vencimentos</span><span className="tile-valor">{c.total}</span></div>
      <div className="tile"><span className="tile-rotulo">A gerar</span><span className="tile-valor">{c.a_gerar}</span></div>
      <div className="tile"><span className="tile-rotulo">Enviadas, sem abrir</span><span className="tile-valor">{c.enviadas}</span></div>
      <div className="tile"><span className="tile-rotulo">Abertas ou pagas</span><span className="tile-valor">{c.abertas + c.pagas}</span></div>
      <div className="tile"><span className="tile-rotulo">Atrasadas</span><span className={`tile-valor${c.atrasadas ? " negativo" : ""}`}>{c.atrasadas}</span></div>
    </div>
  );
}

function Linha({ l, equipe, aoEnviar, executar }: { l: LinhaObrigacao; equipe: PainelObrigacoes["equipe"]; aoEnviar: () => void; executar: (f: () => Promise<unknown>, ok?: string) => Promise<void> }) {
  const s = SITUACAO[l.situacao];
  const ajustada = l.vencimento !== l.data_legal;
  return (
    <tr className={l.atrasada ? "obrig-atrasada" : undefined}>
      <td>
        <span className="obrig-venc">{data(l.vencimento)}</span>
        {ajustada && <small className="suave">pela regra; na lei, {data(l.data_legal)}</small>}
      </td>
      <td>{l.cliente}</td>
      <td>
        <span className="obrig-nome">{l.nome}</span>
        <small className="suave" title={l.regra}>ref. {l.competencia} · {l.regra}</small>
      </td>
      <td>
        <select
          className="obrig-resp"
          aria-label={`Responsável por ${l.nome} de ${l.cliente}`}
          value={l.responsavel_id ?? ""}
          onChange={(e) => executar(() => api.responsavelObrigacao(l.cliente_id, l.chave, l.competencia, l.vencimento, e.target.value ? Number(e.target.value) : null))}
        >
          <option value="">Ninguém</option>
          {equipe.map((u) => <option key={u.id} value={u.id}>{u.nome}</option>)}
        </select>
      </td>
      <td>
        <span className="obrig-situacao">
          {l.atrasada ? <Badge tom="critico">Atrasada · {s.rotulo.toLowerCase()}</Badge> : <Badge tom={s.tom}>{s.rotulo}</Badge>}
          {l.aberta_em && <small>aberta em {horaLocal(l.aberta_em)}{l.aberturas > 1 ? ` (${l.aberturas} vezes)` : ""}</small>}
          {l.enviada_em && !l.aberta_em && <small className="suave">enviada em {horaLocal(l.enviada_em)}{l.enviada_por ? ` por ${l.enviada_por}` : ""}</small>}
          {l.paga_em && <small className="suave">paga em {horaLocal(l.paga_em)}</small>}
        </span>
      </td>
      <td className="num">{l.valor == null ? "—" : moeda(l.valor)}</td>
      <td>
        <div className="obrig-acoes">
          <button type="button" className={`btn btn-sm ${l.guia_id && l.enviada_em ? "btn-sec" : "btn-pri"}`} onClick={aoEnviar}>
            <FileUp size={15} aria-hidden="true" /> {l.enviada_em ? "Reenviar" : "Enviar guia"}
          </button>
          {l.whatsapp_url && (
            <a className="btn btn-sec btn-sm" href={l.whatsapp_url} target="_blank" rel="noreferrer">
              <MessageCircle size={15} aria-hidden="true" /> Enviar pelo WhatsApp
            </a>
          )}
          {l.guia_id && l.enviada_em && (
            <button type="button" className="btn btn-sec btn-sm" onClick={() => executar(() => api.abrirGuia(l.cliente_id, l.guia_id!))}>
              <FileText size={15} aria-hidden="true" /> Ver PDF
            </button>
          )}
          {l.guia_id && l.enviada_em && (
            <button type="button" className="btn btn-sec btn-sm" onClick={() => executar(() => api.marcarGuiaPaga(l.cliente_id, l.guia_id!, !l.paga_em), l.paga_em ? "Pagamento desfeito." : "Guia marcada como paga.")}>
              <Check size={15} aria-hidden="true" /> {l.paga_em ? "Desfazer pago" : "Marcar paga"}
            </button>
          )}
        </div>
      </td>
    </tr>
  );
}

function EnviarGuia({ l, aoFechar, aoEnviar }: { l: LinhaObrigacao; aoFechar: () => void; aoEnviar: () => void }) {
  const [arquivo, setArquivo] = useState<File | null>(null);
  const [valor, setValor] = useState(l.valor == null ? "" : String(l.valor).replace(".", ","));
  const [vencimento, setVencimento] = useState(l.vencimento);
  const [ocupado, setOcupado] = useState(false);
  async function enviar(e: React.FormEvent) {
    e.preventDefault();
    if (!arquivo) return;
    const f = new FormData();
    f.set("chave", l.chave);
    f.set("competencia", l.competencia);
    f.set("vencimento", l.vencimento);
    f.set("vencimento_guia", vencimento);
    f.set("valor", valor);
    f.set("arquivo", arquivo);
    setOcupado(true);
    try {
      await api.enviarGuia(l.cliente_id, f);
      toast.success("Guia publicada no portal do cliente. O e-mail está na caixa de saída.");
      aoEnviar();
    } catch (err) {
      toast.error(textoErro(err));
    } finally {
      setOcupado(false);
    }
  }
  return (
    <Modal titulo={`${l.nome} · ${l.cliente}`} aoFechar={aoFechar}>
      <form className="obrig-envio" onSubmit={enviar}>
        <p className="suave">
          <CalendarClock size={15} aria-hidden="true" /> Referência {l.competencia}. A guia vai para o portal do cliente, em Pagar, e o
          escritório vê quando ele abrir. {l.enviada_em && "Reenviar troca o arquivo e zera a confirmação de abertura."}
        </p>
        <label className="campo">
          <span>PDF da guia</span>
          <input type="file" accept="application/pdf,.pdf" required onChange={(e) => setArquivo(e.target.files?.[0] ?? null)} />
        </label>
        <label className="campo">
          <span>Valor da guia (R$), como está no PDF</span>
          <input inputMode="decimal" value={valor} onChange={(e) => setValor(e.target.value)} placeholder="1.234,56" />
        </label>
        <label className="campo">
          <span>Vencimento que está na guia</span>
          <input type="date" value={vencimento} onChange={(e) => setVencimento(e.target.value)} />
        </label>
        <div className="obrig-envio-acoes">
          <button type="button" className="btn btn-sec" onClick={aoFechar}>Cancelar</button>
          <button type="submit" className="btn btn-pri" disabled={!arquivo || ocupado}>
            <FileUp size={16} aria-hidden="true" /> {ocupado ? "Enviando…" : "Publicar no portal"}
          </button>
        </div>
      </form>
    </Modal>
  );
}
