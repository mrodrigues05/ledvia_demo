import { useState, type FormEvent } from "react";
import { Navigate } from "react-router-dom";
import { toast } from "sonner";
import { Check, Copy, MessageCircle, Pencil, Plus, QrCode, Trash2 } from "lucide-react";
import { api, textoErro, type CarteiraHonorarios, type Cobranca, type HonorarioDoCliente, type NovoHonorario, type PixEscritorio, type SituacaoCobranca } from "../api";
import { useAcesso } from "../components/Acesso";
import { useAssincrono } from "../hooks";
import { competencia, competenciaLonga, data, horaLocal, moeda } from "../format";
import { Badge, CaixaErro, Cartao, Modal, SeletorCompetencia, Skeleton, Vazio, type Tom } from "../components/ui";

const SITUACAO: Record<SituacaoCobranca, { rotulo: string; tom: Tom }> = {
  a_receber: { rotulo: "A receber", tom: "neutro" },
  enviado: { rotulo: "Enviado", tom: "info" },
  pago: { rotulo: "Pago", tom: "bom" },
  atrasado: { rotulo: "Atrasado", tom: "critico" },
};

const MESES = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
const reais = (c: number | null | undefined) => (c == null ? "—" : moeda(c / 100));
/** Centésimos de ponto: 1250 = 12,50%. Só formata; a razão vem do servidor. */
export const pontos = (p: number | null | undefined) => (p == null ? "—" : `${(p / 100).toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}%`);
/** 125000 → "1.250,00", para o campo do formulário. */
const paraCampo = (c: number) => (c / 100).toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const mesDeHoje = () => new Date().toISOString().slice(0, 7);

/** Honorários do escritório: a cobrança do mês de cada cliente, com Pix copia e cola e QR code, e quem
 * está atrasado. Sem banco: marcar como pago é à mão. Só o sócio cadastra; a equipe vê se tiver permissão. */
export function Honorarios() {
  const { usuario } = useAcesso();
  const socio = usuario.papel === "socio";
  const [mes, setMes] = useState(mesDeHoje);
  const [pix, setPix] = useState<Cobranca | null>(null);
  const [editar, setEditar] = useState<HonorarioDoCliente | null>(null);
  const [avulso, setAvulso] = useState<HonorarioDoCliente | null>(null);
  const [chave, setChave] = useState(false);
  const pode = socio || (usuario.papel === "analista" && !!usuario.ve_honorarios);
  const r = useAssincrono(pode ? () => api.honorarios(mes) : null, [mes, pode]);
  if (!pode) return <Navigate to="/" replace />;
  const c = r.dados;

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
    <div className="pagina honorarios">
      <header className="pagina-cab">
        <div>
          <h1>Honorários</h1>
          <p className="suave">A cobrança de {competenciaLonga(mes)} de cada cliente, com Pix</p>
        </div>
        <SeletorCompetencia valor={mes} aoMudar={setMes} rotulo="Mês" />
      </header>
      <p className="nota-pagina">
        A Ledvia gera a cobrança do mês com o valor do cadastro, o reajuste anual e os serviços avulsos. O Pix é estático: quem confere o pagamento
        no extrato e marca como pago é o escritório. Nenhuma mensagem sai sozinha: o WhatsApp abre com o texto pronto.
      </p>
      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {!c && !r.erro && <Skeleton altura={320} />}
      {c && (
        <>
          <Resumo c={c} />
          {!c.pix && (
            <p className="aviso-previa" role="status">
              {socio ? "Cadastre a chave Pix do escritório para a cobrança sair com o Pix copia e cola." : "O sócio ainda não cadastrou a chave Pix do escritório: a cobrança sai sem o Pix."}
              {socio && <> <button type="button" className="btn btn-pri btn-sm" onClick={() => setChave(true)}>Cadastrar chave Pix</button></>}
            </p>
          )}
          <Cartao titulo={`Cobranças de ${competenciaLonga(mes)}`} acao={socio && c.pix ? <button type="button" className="btn btn-sec btn-sm" title={`Chave Pix: ${c.pix.chave}`} onClick={() => setChave(true)}>Alterar chave Pix</button> : undefined}>
            {c.cobrancas.length === 0 ? (
              <Vazio titulo="Nenhuma cobrança neste mês" icone="checklist">{c.sem_cadastro > 0 ? `${c.sem_cadastro} cliente(s) sem honorário cadastrado.` : "Mês futuro: a cobrança é gerada quando o mês chega."}</Vazio>
            ) : (
              <div className="tabela-rolagem">
                <table className="tabela honor-tabela">
                  <thead>
                    <tr>
                      <th>Cliente</th>
                      <th>Vencimento</th>
                      <th className="num">Valor</th>
                      <th>Situação</th>
                      <th>Ações</th>
                    </tr>
                  </thead>
                  <tbody>
                    {c.cobrancas.map((b) => (
                      <tr key={b.id} className={b.situacao === "atrasado" ? "honor-atrasada" : undefined}>
                        <td>{b.cliente}</td>
                        <td>{data(b.vencimento)}</td>
                        <td className="num">
                          {reais(b.valor_centavos)}
                          <details className="honor-conta">
                            <summary>Ver a conta</summary>
                            <p>{b.conta}</p>
                          </details>
                        </td>
                        <td>
                          <span className="honor-situacao">
                            <Badge tom={SITUACAO[b.situacao].tom}>{SITUACAO[b.situacao].rotulo}</Badge>
                            {b.paga_em && <small className="suave">marcado em {horaLocal(b.paga_em)}{b.paga_por ? ` por ${b.paga_por}` : ""}</small>}
                            {!b.paga_em && b.enviada_em && <small className="suave">enviado em {horaLocal(b.enviada_em)}</small>}
                          </span>
                        </td>
                        <td>
                          <div className="honor-acoes">
                            {b.pix && (
                              <button type="button" className="btn btn-sec btn-sm" onClick={() => setPix(b)}><QrCode size={15} aria-hidden="true" /> Pix</button>
                            )}
                            {b.whatsapp_url && !b.paga_em && (
                              <a className="btn btn-sec btn-sm" href={b.whatsapp_url} target="_blank" rel="noreferrer" onClick={() => void executar(() => api.cobrancaEnviada(b.cliente_id, b.id))}>
                                <MessageCircle size={15} aria-hidden="true" /> WhatsApp
                              </a>
                            )}
                            <button type="button" className={`btn btn-sm ${b.paga_em ? "btn-sec" : "btn-pri"}`} onClick={() => executar(() => api.cobrancaPaga(b.cliente_id, b.id, !b.paga_em), b.paga_em ? "Pagamento desfeito." : "Marcada como paga.")}>
                              <Check size={15} aria-hidden="true" /> {b.paga_em ? "Desfazer pago" : "Marcar pago"}
                            </button>
                          </div>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Cartao>
          <Clientes c={c} socio={socio} aoEditar={setEditar} aoAvulso={setAvulso} executar={executar} />
        </>
      )}
      {pix && <JanelaPix b={pix} aoFechar={() => setPix(null)} />}
      {editar && <EditarCadastro l={editar} aoFechar={() => setEditar(null)} aoSalvar={() => { setEditar(null); r.recarregar(); }} />}
      {avulso && <NovoAvulso l={avulso} mes={mes} aoFechar={() => setAvulso(null)} aoSalvar={() => { setAvulso(null); r.recarregar(); }} />}
      {chave && <ChavePix atual={c?.pix ?? null} aoFechar={() => setChave(false)} aoSalvar={() => { setChave(false); r.recarregar(); }} />}
    </div>
  );
}

function Resumo({ c }: { c: CarteiraHonorarios }) {
  return (
    <div className="tiles honor-tiles">
      <div className="tile"><span className="tile-rotulo">A receber no mês</span><span className="tile-valor">{reais(c.a_receber_mes_centavos)}</span></div>
      <div className="tile"><span className="tile-rotulo">Recebido</span><span className="tile-valor">{reais(c.recebido_mes_centavos)}</span></div>
      <div className="tile"><span className="tile-rotulo">Em aberto no mês</span><span className="tile-valor">{reais(c.em_aberto_mes_centavos)}</span></div>
      <div className="tile"><span className="tile-rotulo">Atrasado (todos os meses)</span><span className={`tile-valor${c.atrasado_centavos ? " negativo" : ""}`}>{reais(c.atrasado_centavos)}</span></div>
      <div className="tile" title="Atrasado ÷ tudo o que já venceu, desde a primeira cobrança">
        <span className="tile-rotulo">Inadimplência</span>
        <span className="tile-valor">{pontos(c.inadimplencia_pontos)}</span>
      </div>
    </div>
  );
}

function descricaoCadastro(l: HonorarioDoCliente): string {
  const k = l.cadastro;
  if (!k) return "Sem honorário cadastrado";
  const reajuste =
    k.reajuste === "nenhum"
      ? "sem reajuste"
      : k.reajuste === "fixo"
        ? `reajuste de ${pontos(k.reajuste_pontos)} em ${MESES[(k.mes_reajuste ?? 1) - 1]}`
        : `reajuste pelo ${k.indice ?? "índice"} em ${MESES[(k.mes_reajuste ?? 1) - 1]}${k.reajuste_pontos != null ? ` (${pontos(k.reajuste_pontos)} informado)` : ""}`;
  return `${reais(k.valor_centavos)} por mês · vence dia ${k.dia_vencimento} · ${reajuste}${k.ativo ? "" : " · pausado"}`;
}

function Clientes({ c, socio, aoEditar, aoAvulso, executar }: {
  c: CarteiraHonorarios;
  socio: boolean;
  aoEditar: (l: HonorarioDoCliente) => void;
  aoAvulso: (l: HonorarioDoCliente) => void;
  executar: (f: () => Promise<unknown>, ok?: string) => Promise<void>;
}) {
  return (
    <Cartao titulo="Por cliente">
      <div className="tabela-rolagem">
        <table className="tabela honor-clientes">
          <thead>
            <tr>
              <th>Cliente</th>
              <th>Honorário</th>
              <th className="num">Em aberto</th>
              <th className="num">Atrasado</th>
              <th className="num">Inadimplência</th>
              {socio && <th>Ações</th>}
            </tr>
          </thead>
          <tbody>
            {c.clientes.map((l) => (
              <tr key={l.cliente_id}>
                <td>{l.cliente}</td>
                <td>
                  <span className="honor-cadastro">{descricaoCadastro(l)}</span>
                  {l.reajuste_pendente && <Badge tom="atencao">Informe o índice do reajuste</Badge>}
                </td>
                <td className="num">{reais(l.aberto_centavos)}</td>
                <td className={`num${l.atrasado_centavos ? " negativo" : ""}`}>
                  {reais(l.atrasado_centavos)}
                  {l.atrasadas > 0 && <small className="suave bloco">{l.atrasadas} cobrança(s)</small>}
                </td>
                <td className="num">{pontos(l.inadimplencia_pontos)}</td>
                {socio && (
                  <td>
                    <div className="honor-acoes">
                      <button type="button" className="btn btn-sec btn-sm" onClick={() => aoEditar(l)}><Pencil size={14} aria-hidden="true" /> {l.cadastro ? "Editar" : "Cadastrar"}</button>
                      {l.cadastro && <button type="button" className="btn btn-sec btn-sm" onClick={() => aoAvulso(l)}><Plus size={14} aria-hidden="true" /> Avulso</button>}
                    </div>
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {c.extras_futuros.length > 0 && (
        <div className="honor-futuros">
          <h3>Serviços avulsos para os próximos meses</h3>
          <ul>
            {c.extras_futuros.map((x) => (
              <li key={x.id}>
                <span>{c.clientes.find((l) => l.cliente_id === x.cliente_id)?.cliente} · {competencia(x.competencia)} · {x.descricao}</span>
                <span className="num">{reais(x.valor_centavos)}</span>
                {socio && (
                  <button type="button" className="btn btn-sec btn-sm" aria-label={`Remover ${x.descricao}`} onClick={() => executar(() => api.removerExtra(x.cliente_id, x.id), "Avulso removido.")}>
                    <Trash2 size={14} aria-hidden="true" />
                  </button>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
    </Cartao>
  );
}

function JanelaPix({ b, aoFechar }: { b: Cobranca; aoFechar: () => void }) {
  // o QR code só vem na lista do cliente (a carteira não carrega um por cobrança)
  const doCliente = useAssincrono(b.paga_em ? null : () => api.cobrancasDoCliente(b.cliente_id), [b.cliente_id, b.id]);
  const qr = b.qr_svg ?? doCliente.dados?.find((x) => x.id === b.id)?.qr_svg ?? null;
  async function copiar() {
    try {
      await navigator.clipboard.writeText(b.pix ?? "");
      toast.success("Código Pix copiado.");
    } catch {
      toast.error("Não deu para copiar. Selecione o código e copie à mão.");
    }
  }
  return (
    <Modal titulo={`Pix · ${b.cliente} · ${competencia(b.competencia)}`} aoFechar={aoFechar}>
      <div className="honor-pix">
        {qr ? <img className="honor-qr" src={`data:image/svg+xml;utf8,${encodeURIComponent(qr)}`} alt={`QR code do Pix de ${reais(b.valor_centavos)}`} /> : !b.paga_em && !doCliente.erro && <Skeleton altura={220} largura={220} />}
        <p><strong>{reais(b.valor_centavos)}</strong> · vence {data(b.vencimento)} · identificador {b.txid}</p>
        <label className="campo">
          <span>Pix copia e cola</span>
          <textarea readOnly rows={4} value={b.pix ?? ""} onFocus={(e) => e.currentTarget.select()} />
        </label>
        <button type="button" className="btn btn-pri" onClick={() => void copiar()}><Copy size={15} aria-hidden="true" /> Copiar código</button>
        <p className="suave">Pix estático: o banco não avisa a Ledvia. Confira no extrato e marque como pago.</p>
      </div>
    </Modal>
  );
}

function EditarCadastro({ l, aoFechar, aoSalvar }: { l: HonorarioDoCliente; aoFechar: () => void; aoSalvar: () => void }) {
  const k = l.cadastro;
  const [d, setD] = useState<NovoHonorario>({
    valor: k ? paraCampo(k.valor_centavos) : "",
    dia_vencimento: k?.dia_vencimento ?? 10,
    inicio: k?.inicio ?? mesDeHoje(),
    reajuste: k?.reajuste ?? "nenhum",
    indice: k?.indice ?? "",
    percentual: k?.reajuste_pontos != null ? (k.reajuste_pontos / 100).toLocaleString("pt-BR") : "",
    mes_reajuste: k?.mes_reajuste ?? 1,
    ativo: k?.ativo ?? true,
  });
  const [salvando, setSalvando] = useState(false);
  async function salvar(e: FormEvent) {
    e.preventDefault();
    setSalvando(true);
    try {
      await api.salvarHonorario(l.cliente_id, { ...d, mes_reajuste: d.reajuste === "nenhum" ? null : d.mes_reajuste });
      toast.success("Honorário salvo. As cobranças em aberto foram refeitas.");
      aoSalvar();
    } catch (err) {
      toast.error(textoErro(err));
    } finally {
      setSalvando(false);
    }
  }
  return (
    <Modal titulo={`Honorário · ${l.cliente}`} aoFechar={aoFechar}>
      <form className="honor-form" onSubmit={salvar}>
        <label className="campo"><span>Valor mensal (R$)</span><input required inputMode="decimal" placeholder="1.250,00" value={d.valor} onChange={(e) => setD({ ...d, valor: e.target.value })} /></label>
        <label className="campo"><span>Dia do vencimento</span><input required type="number" min={1} max={31} value={d.dia_vencimento} onChange={(e) => setD({ ...d, dia_vencimento: Number(e.target.value) })} /></label>
        <label className="campo"><span>Primeiro mês cobrado</span><input required type="month" value={d.inicio} onChange={(e) => setD({ ...d, inicio: e.target.value })} /></label>
        <label className="campo">
          <span>Reajuste anual</span>
          <select value={d.reajuste} onChange={(e) => setD({ ...d, reajuste: e.target.value as NovoHonorario["reajuste"] })}>
            <option value="nenhum">Sem reajuste</option>
            <option value="fixo">Percentual fixo</option>
            <option value="indice">Por índice (informado à mão a cada ano)</option>
          </select>
        </label>
        {d.reajuste === "indice" && <label className="campo"><span>Índice</span><input placeholder="IPCA, IGP-M..." value={d.indice ?? ""} onChange={(e) => setD({ ...d, indice: e.target.value })} /></label>}
        {d.reajuste !== "nenhum" && (
          <>
            <label className="campo">
              <span>{d.reajuste === "fixo" ? "Percentual (%)" : "Índice do ano (%), quando sair"}</span>
              <input inputMode="decimal" placeholder="4,5" value={d.percentual ?? ""} onChange={(e) => setD({ ...d, percentual: e.target.value })} />
            </label>
            <label className="campo">
              <span>Mês do reajuste</span>
              <select value={d.mes_reajuste ?? 1} onChange={(e) => setD({ ...d, mes_reajuste: Number(e.target.value) })}>
                {MESES.map((m, i) => <option key={m} value={i + 1}>{m}</option>)}
              </select>
            </label>
          </>
        )}
        <label className="obrig-marcar"><input type="checkbox" checked={d.ativo ?? true} onChange={(e) => setD({ ...d, ativo: e.target.checked })} /> Cobrança ativa</label>
        <p className="suave">O reajuste entra uma vez por ano, no mês escolhido, depois de 12 meses do início. A conta aparece em cada cobrança.</p>
        <div className="acoes-linha fim">
          <button type="button" className="btn btn-sec" onClick={aoFechar}>Cancelar</button>
          <button type="submit" className="btn btn-pri" disabled={salvando}>Salvar</button>
        </div>
      </form>
    </Modal>
  );
}

function NovoAvulso({ l, mes, aoFechar, aoSalvar }: { l: HonorarioDoCliente; mes: string; aoFechar: () => void; aoSalvar: () => void }) {
  const [d, setD] = useState({ competencia: mes, descricao: "", valor: "" });
  async function salvar(e: FormEvent) {
    e.preventDefault();
    try {
      await api.incluirExtra(l.cliente_id, d.competencia, d.descricao, d.valor);
      toast.success("Serviço avulso incluído na cobrança.");
      aoSalvar();
    } catch (err) {
      toast.error(textoErro(err));
    }
  }
  return (
    <Modal titulo={`Serviço avulso · ${l.cliente}`} aoFechar={aoFechar}>
      <form className="honor-form" onSubmit={salvar}>
        <label className="campo"><span>Descrição</span><input required placeholder="Alteração contratual" value={d.descricao} onChange={(e) => setD({ ...d, descricao: e.target.value })} /></label>
        <label className="campo"><span>Valor (R$)</span><input required inputMode="decimal" placeholder="300,00" value={d.valor} onChange={(e) => setD({ ...d, valor: e.target.value })} /></label>
        <label className="campo"><span>Entra na cobrança de</span><input required type="month" value={d.competencia} onChange={(e) => setD({ ...d, competencia: e.target.value })} /></label>
        <div className="acoes-linha fim">
          <button type="button" className="btn btn-sec" onClick={aoFechar}>Cancelar</button>
          <button type="submit" className="btn btn-pri">Incluir</button>
        </div>
      </form>
    </Modal>
  );
}

function ChavePix({ atual, aoFechar, aoSalvar }: { atual: PixEscritorio | null; aoFechar: () => void; aoSalvar: () => void }) {
  const [d, setD] = useState<PixEscritorio>(atual ?? { chave: "", recebedor: "", cidade: "" });
  async function salvar(e: FormEvent) {
    e.preventDefault();
    try {
      await api.salvarPix(d);
      toast.success("Chave Pix salva.");
      aoSalvar();
    } catch (err) {
      toast.error(textoErro(err));
    }
  }
  return (
    <Modal titulo="Chave Pix do escritório" aoFechar={aoFechar}>
      <form className="honor-form" onSubmit={salvar}>
        <label className="campo"><span>Chave (CNPJ, e-mail, telefone com +55 ou chave aleatória)</span><input required value={d.chave} onChange={(e) => setD({ ...d, chave: e.target.value })} /></label>
        <label className="campo"><span>Nome do recebedor (até 25 letras no Pix)</span><input required value={d.recebedor} onChange={(e) => setD({ ...d, recebedor: e.target.value })} /></label>
        <label className="campo"><span>Cidade (até 15 letras no Pix)</span><input required value={d.cidade} onChange={(e) => setD({ ...d, cidade: e.target.value })} /></label>
        <p className="suave">Use a chave cadastrada no banco do escritório. O nome e a cidade aparecem para quem paga.</p>
        <div className="acoes-linha fim">
          <button type="button" className="btn btn-sec" onClick={aoFechar}>Cancelar</button>
          <button type="submit" className="btn btn-pri">Salvar</button>
        </div>
      </form>
    </Modal>
  );
}
