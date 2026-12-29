import { useState } from "react";
import { Link, Navigate } from "react-router-dom";
import { api, textoErro, type Checklist as TChecklist, type ItemChecklist, type ItemModeloChecklist, type ProgressoChecklist } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competenciaLonga, data, moeda } from "../format";
import { useAcesso } from "../components/Acesso";
import { toast } from "sonner";
import { NumeroAnimado, ValorAnimado } from "../components/Valor";
import { Moeda } from "../components/MoedaTabela";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Vazio, type Tom } from "../components/ui";

const SITUACAO: Record<ItemChecklist["situacao"], { rotulo: string; tom: Tom }> = {
  feito: { rotulo: "Feito", tom: "bom" },
  ressalva: { rotulo: "Aceito com ressalva", tom: "atencao" },
  nao_se_aplica: { rotulo: "Não se aplica", tom: "neutro" },
  pendente: { rotulo: "Pendente", tom: "info" },
  sem_extrato: { rotulo: "Sem extrato", tom: "neutro" },
};

const reais = (centavos: number) => moeda(centavos / 100);

/** Achados, balancete e papéis podem falar do mesmo dinheiro: neles o servidor manda o maior caso, não a soma. */
const DO_MAIOR = new Set(["qualidade", "contabil", "papeis", "conciliacao"]);

/** Checklist de fechamento: o que falta para fechar o mês, com prazo, responsável e R$ em jogo. */
export function Checklist() {
  const { usuario } = useAcesso();
  const { cliente, selecao, selecionar } = useEstado();
  const [comp, setComp] = useState("");

  if (usuario.papel === "cliente") return <Navigate to="/" replace />;

  const carteira = selecao === "todos" || !cliente;
  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Checklist de fechamento</h1>
          <p className="suave">
            {carteira ? "Toda a carteira" : cliente.nome}
            {comp && ` · ${competenciaLonga(comp)}`}
          </p>
        </div>
        <div className="checklist-cab-acoes">
          {!carteira && (
            <button type="button" className="btn btn-sec btn-sm" onClick={() => selecionar("todos")}>
              Ver a carteira
            </button>
          )}
          <SeletorCompetencia valor={comp} aoMudar={setComp} />
        </div>
      </header>

      <p className="nota-pagina">
        Os itens automáticos se conferem sozinhos a cada abertura: fontes em dia, duplicidades, categorias, plano de contas,
        conciliação, qualidade dos dados, balancete, papéis de trabalho, pedidos ao cliente e o fechamento. Quando passam, a Ledvia os conclui;
        quando não passam, mostram quanto está em jogo e onde resolver. O prazo conta dias úteis do mês seguinte (feriados
        nacionais; os estaduais e municipais ainda não entram).
      </p>

      {carteira ? (
        <PainelCarteira comp={comp} aoCompetencia={setComp} aoAbrir={(id) => selecionar(id)} />
      ) : (
        <PainelCliente key={cliente.id} cliente={cliente.id} comp={comp} aoCompetencia={setComp} />
      )}

      {usuario.papel === "socio" && <EditorModelo />}
    </div>
  );
}

function Progresso({ p }: { p: ProgressoChecklist }) {
  const pct = p.total ? Math.round((p.concluidos / p.total) * 100) : 0;
  return (
    <div className="checklist-progresso" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100} aria-label={`${p.concluidos} de ${p.total} concluídos`}>
      <span style={{ width: `${pct}%` }} />
    </div>
  );
}

function PainelCarteira({ comp, aoCompetencia, aoAbrir }: { comp: string; aoCompetencia: (c: string) => void; aoAbrir: (id: number) => void }) {
  const r = useAssincrono(async () => {
    const d = await api.checklistCarteira(comp || undefined);
    if (!comp) aoCompetencia(d.competencia);
    return d;
  }, [comp]);
  if (r.erro) return <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />;
  if (!r.dados) return <Skeleton altura={260} />;
  const cs = r.dados.clientes;
  const total = cs.reduce((s, c) => s + c.progresso.total, 0);
  const feitos = cs.reduce((s, c) => s + c.progresso.concluidos, 0);
  const atrasados = cs.reduce((s, c) => s + c.progresso.atrasados, 0);
  return (
    <>
      <div className="tiles checklist-tiles tres">
        <div className="tile">
          <span className="tile-rotulo">Itens concluídos</span>
          <span className="tile-valor"><NumeroAnimado v={feitos} /> de {total}</span>
        </div>
        <div className="tile">
          <span className="tile-rotulo">Itens atrasados</span>
          <span className={`tile-valor${atrasados ? " negativo" : ""}`}><NumeroAnimado v={atrasados} /></span>
        </div>
        <div className="tile">
          <span className="tile-rotulo">Clientes prontos</span>
          <span className="tile-valor">{cs.filter((c) => c.progresso.concluidos === c.progresso.total).length} de {cs.length}</span>
        </div>
      </div>
      <Cartao titulo="Clientes">
        {cs.length === 0 ? (
          <Vazio titulo="Nenhum cliente na carteira" />
        ) : (
          <div className="tabela-rolagem">
            <table className="tabela checklist-carteira">
              <thead>
                <tr>
                  <th>Cliente</th>
                  <th>Progresso</th>
                  <th className="num">Atrasados</th>
                  <th className="num">Maior item pendente</th>
                  <th>Próximo prazo</th>
                  <th>O que falta</th>
                </tr>
              </thead>
              <tbody>
                {cs.map((c) => (
                  <tr key={c.cliente_id}>
                    <td>
                      <button type="button" className="link" onClick={() => aoAbrir(c.cliente_id)}>
                        {c.cliente}
                      </button>
                    </td>
                    <td className="checklist-col-progresso">
                      <Progresso p={c.progresso} />
                      <span className="suave">
                        {c.progresso.concluidos}/{c.progresso.total}
                      </span>
                    </td>
                    <td className="num">{c.progresso.atrasados ? <Badge tom="critico">{c.progresso.atrasados}</Badge> : "—"}</td>
                    <td className="num" title={c.progresso.maior_pendente?.titulo}>{c.progresso.maior_pendente ? <Moeda v={c.progresso.maior_pendente.centavos / 100} /> : "—"}</td>
                    <td>{c.progresso.proximo_prazo ? data(c.progresso.proximo_prazo) : "—"}</td>
                    <td className="suave checklist-falta">
                      {c.pendentes.length === 0 ? "Pronto para fechar" : c.pendentes.slice(0, 2).join(" · ") + (c.pendentes.length > 2 ? ` · +${c.pendentes.length - 2}` : "")}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Cartao>
    </>
  );
}

function PainelCliente({ cliente, comp, aoCompetencia }: { cliente: number; comp: string; aoCompetencia: (c: string) => void }) {
  const [atual, setAtual] = useState<TChecklist | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [novo, setNovo] = useState("");
  const r = useAssincrono(async () => {
    const d = await api.checklist(cliente, comp || undefined);
    if (!comp) aoCompetencia(d.competencia);
    setAtual(null);
    return d;
  }, [cliente, comp]);
  const ch = atual ?? r.dados;

  async function executar(f: () => Promise<TChecklist | void>) {
    setErro(null);
    try {
      const novo = await f();
      if (novo) setAtual(novo);
      else r.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  if (r.erro) return <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />;
  if (!ch) return <Skeleton altura={320} />;
  const p = ch.progresso;
  return (
    <>
      <div className="tiles checklist-tiles">
        <div className="tile">
          <span className="tile-rotulo">Concluídos</span>
          <span className="tile-valor"><NumeroAnimado v={p.concluidos} /> de {p.total}</span>
          <Progresso p={p} />
        </div>
        <div className="tile">
          <span className="tile-rotulo">Atrasados</span>
          <span className={`tile-valor${p.atrasados ? " negativo" : ""}`}><NumeroAnimado v={p.atrasados} /></span>
        </div>
        <div className="tile">
          <span className="tile-rotulo">Maior item pendente</span>
          <span className="tile-valor">{p.maior_pendente ? <ValorAnimado v={p.maior_pendente.centavos / 100} /> : "—"}</span>
          {p.maior_pendente && <span className="tile-delta">{p.maior_pendente.titulo}</span>}
        </div>
        <div className="tile">
          <span className="tile-rotulo">Próximo prazo</span>
          <span className="tile-valor">{p.proximo_prazo ? data(p.proximo_prazo) : "—"}</span>
        </div>
      </div>

      {erro && <CaixaErro mensagem={erro} />}

      <Cartao titulo={`Itens de ${competenciaLonga(ch.competencia)}`}>
        <ul className="checklist-itens">
          {ch.itens.map((i) => (
            <LinhaItem key={i.id} i={i} equipe={ch.equipe} aoMudar={(m) => executar(() => api.alterarChecklist(cliente, i.id, m))} aoRemover={() => executar(() => api.removerItemChecklist(cliente, i.id))} />
          ))}
        </ul>
        <form
          className="checklist-novo"
          onSubmit={(e) => {
            e.preventDefault();
            if (!novo.trim()) return;
            executar(async () => {
              const d = await api.itemAvulso(cliente, ch.competencia, novo.trim());
              setNovo("");
              return d;
            });
          }}
        >
          <input value={novo} onChange={(e) => setNovo(e.target.value)} placeholder="Item só deste mês (ex.: pedir o contrato do empréstimo novo)" maxLength={120} aria-label="Novo item" />
          <button type="submit" className="btn btn-sec btn-sm" disabled={!novo.trim()}>
            Adicionar
          </button>
        </form>
      </Cartao>
    </>
  );
}

function LinhaItem({
  i,
  equipe,
  aoMudar,
  aoRemover,
}: {
  i: ItemChecklist;
  equipe: TChecklist["equipe"];
  aoMudar: (m: { status?: string; responsavel_id?: number | null; nota?: string }) => Promise<void>;
  aoRemover: () => Promise<void>;
}) {
  // "feito" (ressalva, num automático que falha) e "não se aplica" pedem nota
  const [pedindo, setPedindo] = useState<null | "feito" | "nao_se_aplica">(null);
  const [nota, setNota] = useState("");
  const [ocupado, setOcupado] = useState(false);
  const s = SITUACAO[i.situacao];
  const v = i.verificacao;
  const automaticoOk = !!v?.ok && i.status === "pendente";

  async function mudar(m: Parameters<typeof aoMudar>[0]) {
    setOcupado(true);
    await aoMudar(m);
    setOcupado(false);
    setPedindo(null);
    setNota("");
  }

  return (
    <li className={`checklist-item situacao-${i.situacao}`}>
      <div className="checklist-item-cab">
        <Badge tom={s.tom}>{s.rotulo}</Badge>
        <strong>{i.titulo}</strong>
        {i.automatica && <span className="checklist-auto">automático</span>}
        {i.avulso && <span className="checklist-auto">só este mês</span>}
        {i.transicao && <span className="checklist-auto checklist-transicao">transição da reforma</span>}
      </div>
      {i.descricao && <p className="suave checklist-desc">{i.descricao}</p>}
      {i.estimativa && (
        <div className="checklist-estimativa">
          <p>
            <strong>{reais(i.estimativa.centavos)}</strong> {i.estimativa.legenda}
          </p>
          <details>
            <summary>Ver a conta</summary>
            <ol>
              {i.estimativa.passos.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ol>
            {i.estimativa.premissas.length > 0 && (
              <ul>
                {i.estimativa.premissas.map((p) => (
                  <li key={p}>{p}</li>
                ))}
              </ul>
            )}
          </details>
        </div>
      )}
      {v && (
        <p className={`checklist-verificacao ${v.ok ? "ok" : "falha"}`}>
          {v.detalhe}
          {!v.ok && v.centavos > 0 && <strong> · {v.qtd > 1 && DO_MAIOR.has(i.automatica ?? "") && "o maior, "}{reais(v.centavos)} em jogo</strong>}
          {!v.ok && (
            <>
              {" · "}
              <Link to={v.link}>resolver</Link>
            </>
          )}
        </p>
      )}
      {i.nota && <p className="checklist-nota">Nota: {i.nota}</p>}
      <div className="checklist-item-pe">
        <span className={i.atrasado ? "checklist-atrasado" : "suave"}>
          {i.atrasado ? "Atrasado · " : "Prazo "}
          {data(i.prazo)}
        </span>
        {i.concluido_por && i.situacao !== "pendente" && i.situacao !== "sem_extrato" && <span className="suave">por {i.concluido_por}</span>}
        <select
          className="sel-grupo"
          aria-label={`Responsável por ${i.titulo}`}
          value={i.responsavel_id ?? ""}
          disabled={ocupado}
          onChange={(e) => mudar({ responsavel_id: e.target.value ? Number(e.target.value) : null })}
        >
          <option value="">Sem responsável</option>
          {equipe.map((p) => (
            <option key={p.id} value={p.id}>
              {p.nome}
            </option>
          ))}
        </select>
        <span className="checklist-acoes">
          {i.situacao === "pendente" && !i.automatica && (
            <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={() => mudar({ status: "feito" })}>
              Concluir
            </button>
          )}
          {i.situacao === "pendente" && i.automatica && (
            <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => setPedindo("feito")}>
              Aceitar com ressalva
            </button>
          )}
          {(i.situacao === "pendente" || i.situacao === "sem_extrato") && (
            <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => setPedindo("nao_se_aplica")}>
              Não se aplica
            </button>
          )}
          {i.situacao !== "pendente" && i.situacao !== "sem_extrato" && !automaticoOk && (
            <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => mudar({ status: "pendente" })}>
              Reabrir
            </button>
          )}
          {i.avulso && (
            <button type="button" className="link" disabled={ocupado} onClick={() => aoRemover()}>
              apagar
            </button>
          )}
        </span>
      </div>
      {pedindo && (
        <form
          className="checklist-pede-nota"
          onSubmit={(e) => {
            e.preventDefault();
            if (nota.trim()) mudar({ status: pedindo, nota: nota.trim() });
          }}
        >
          <textarea
            autoFocus
            rows={2}
            maxLength={1000}
            value={nota}
            onChange={(e) => setNota(e.target.value)}
            placeholder={pedindo === "feito" ? "Por que aceitar mesmo com a conferência falhando?" : "Por que este item não se aplica neste mês?"}
            aria-label="Nota"
          />
          <div>
            <button type="submit" className="btn btn-pri btn-sm" disabled={!nota.trim() || ocupado}>
              Confirmar
            </button>
            <button type="button" className="btn btn-sec btn-sm" onClick={() => setPedindo(null)}>
              Cancelar
            </button>
          </div>
        </form>
      )}
    </li>
  );
}

/** O modelo do escritório: itens que todo cliente recebe todo mês (só o sócio edita). */
function EditorModelo() {
  const [aberto, setAberto] = useState(false);
  const [itens, setItens] = useState<ItemModeloChecklist[] | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [salvo, setSalvo] = useState(false);
  const r = useAssincrono(aberto ? () => api.modeloChecklist() : null, [aberto]);
  const lista = itens ?? r.dados?.itens ?? [];

  function mudar(pos: number, m: Partial<ItemModeloChecklist>) {
    setSalvo(false);
    setItens(lista.map((it, k) => (k === pos ? { ...it, ...m } : it)));
  }
  function mover(pos: number, d: -1 | 1) {
    const alvo = pos + d;
    if (alvo < 0 || alvo >= lista.length) return;
    const nova = [...lista];
    [nova[pos], nova[alvo]] = [nova[alvo], nova[pos]];
    setSalvo(false);
    setItens(nova);
  }
  async function salvar() {
    setErro(null);
    try {
      const d = await api.salvarModeloChecklist(lista);
      setItens(d.itens);
      setSalvo(true);
      toast.success("Modelo do checklist salvo");
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  return (
    <Cartao
      titulo="Modelo do escritório"
      acao={
        <button type="button" className="btn btn-sec btn-sm" onClick={() => setAberto(!aberto)} aria-expanded={aberto}>
          {aberto ? "Fechar" : "Editar o modelo"}
        </button>
      }
    >
      {!aberto ? (
        <p className="suave">Os itens que todo cliente recebe todo mês, com o prazo em dia útil. Mudanças valem para os itens ainda pendentes.</p>
      ) : r.carregando && !r.dados ? (
        <Skeleton altura={200} />
      ) : (
        <>
          {(erro || r.erro) && <CaixaErro mensagem={erro ?? r.erro ?? ""} />}
          <div className="tabela-rolagem">
            <table className="tabela checklist-modelo">
              <thead>
                <tr>
                  <th>Item</th>
                  <th className="num">Dia útil</th>
                  <th>Ativo</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {lista.map((it, k) => (
                  <tr key={it.id ?? `novo-${k}`} className={it.ativo ? "" : "inativo"}>
                    <td>
                      <input value={it.titulo} maxLength={120} onChange={(e) => mudar(k, { titulo: e.target.value })} aria-label="Título" />
                      {it.automatica && <span className="checklist-auto">automático</span>}
                    </td>
                    <td className="num">
                      <input type="number" min={1} max={22} value={it.dia_util} onChange={(e) => mudar(k, { dia_util: Number(e.target.value) || 1 })} aria-label="Dia útil do prazo" className="checklist-dia" />
                    </td>
                    <td>
                      <input type="checkbox" checked={it.ativo} onChange={(e) => mudar(k, { ativo: e.target.checked })} aria-label="Ativo" />
                    </td>
                    <td className="checklist-modelo-acoes">
                      <button type="button" className="link" onClick={() => mover(k, -1)} aria-label="Subir">↑</button>
                      <button type="button" className="link" onClick={() => mover(k, 1)} aria-label="Descer">↓</button>
                      {!it.automatica && (
                        <button type="button" className="link" onClick={() => { setSalvo(false); setItens(lista.filter((_, j) => j !== k)); }}>
                          remover
                        </button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="checklist-modelo-pe">
            <button
              type="button"
              className="btn btn-sec btn-sm"
              onClick={() => { setSalvo(false); setItens([...lista, { id: null, titulo: "Novo item", descricao: null, automatica: null, dia_util: 5, ordem: 0, ativo: true }]); }}
            >
              Adicionar item manual
            </button>
            <button type="button" className="btn btn-pri btn-sm" onClick={salvar}>
              Salvar o modelo
            </button>
            {salvo && <Badge tom="bom">Salvo</Badge>}
          </div>
        </>
      )}
    </Cartao>
  );
}
