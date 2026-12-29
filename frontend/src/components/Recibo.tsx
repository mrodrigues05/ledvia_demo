import { useEffect, useState } from "react";
import { api, textoErro, type Anotacao, type LinhaRecibo, type Ponte as TPonte, type PorQueMudou as TPorQue } from "../api";
import { useAssincrono } from "../hooks";
import { competencia, data, dataHora, inteiro, moeda, moedaComSinal, qtd } from "../format";
import { Icone } from "./Icone";
import { Badge, CaixaErro, Modal, Skeleton } from "./ui";

/** Valor clicável que abre o recibo do número (os lançamentos que o compõem). */
export function ValorComRecibo({ cliente, comp, grupo, rotulo, valor, texto }: { cliente: number; comp: string; grupo: string; rotulo: string; valor: number; texto?: string }) {
  const [aberto, setAberto] = useState(false);
  return (
    <>
      <button type="button" className={texto ? "link" : "valor-recibo"} onClick={() => setAberto(true)} title={`De onde vem: ${rotulo}`} aria-label={texto ? `${texto}: ${rotulo}` : undefined}>
        {texto ?? moeda(valor)}
      </button>
      {aberto && <ReciboModal cliente={cliente} comp={comp} grupo={grupo} rotulo={rotulo} aoFechar={() => setAberto(false)} />}
    </>
  );
}

export function ReciboModal({ cliente, comp, grupo, rotulo, aoFechar }: { cliente: number; comp: string; grupo: string; rotulo: string; aoFechar: () => void }) {
  const r = useAssincrono(() => api.recibo(cliente, comp, grupo), [cliente, comp, grupo]);
  const [sel, setSel] = useState<LinhaRecibo | null>(null);
  return (
    <Modal titulo={`${rotulo} · ${competencia(comp)}`} aoFechar={aoFechar}>
      <div className="recibo">
        {r.carregando && !r.dados && <Skeleton altura={120} />}
        {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
        {r.dados && (
          <>
            <div className="recibo-total">
              <div>
                <span className="suave">Total</span>
                <strong>{moeda(r.dados.total)}</strong>
                <span className="suave">{qtd(r.dados.qtd, "lançamento", "lançamentos")}</span>
              </div>
              {r.dados.confere ? (
                <Badge tom="bom">Soma confere com a DRE</Badge>
              ) : (
                <Badge tom="critico">Soma não confere com a DRE</Badge>
              )}
            </div>
            <p className="suave recibo-formula">
              <Icone nome="formula" tamanho={13} /> {r.dados.formula}
            </p>
            {sel ? (
              <OrigemLancamento cliente={cliente} linha={sel} aoVoltar={() => setSel(null)} />
            ) : (
              <div className="tabela-rolagem recibo-lista">
                <table className="tabela">
                  <thead>
                    <tr>
                      <th>Data</th>
                      <th>Descrição</th>
                      <th className="so-largo">Fonte</th>
                      <th className="num">Valor</th>
                    </tr>
                  </thead>
                  <tbody>
                    {r.dados.lancamentos.map((l) => (
                      <tr key={l.id} className="linha-clicavel" onClick={() => setSel(l)} tabIndex={0} onKeyDown={(e) => e.key === "Enter" && setSel(l)}>
                        <td>{data(l.data_competencia)}</td>
                        <td>
                          {l.descricao ?? "—"}
                          <small className="suave bloco">
                            {[l.contraparte, l.categoria].filter(Boolean).join(" · ")}
                          </small>
                        </td>
                        <td className="suave so-largo">{l.fonte}</td>
                        <td className="num">{moeda(l.valor)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                {r.dados.lancamentos.length < r.dados.qtd && (
                  <p className="suave">Mostrando os {r.dados.lancamentos.length} maiores; o total cobre todos os {inteiro(r.dados.qtd)}.</p>
                )}
              </div>
            )}
          </>
        )}
      </div>
    </Modal>
  );
}

function OrigemLancamento({ cliente, linha, aoVoltar }: { cliente: number; linha: LinhaRecibo; aoVoltar: () => void }) {
  const o = useAssincrono(() => api.origem(cliente, linha.id), [cliente, linha.id]);
  return (
    <div className="origem">
      <button type="button" className="btn btn-sec btn-sm" onClick={aoVoltar}>
        ← Voltar aos lançamentos
      </button>
      <h3>
        {linha.descricao ?? "Lançamento"} · {moeda(linha.valor)}
      </h3>
      {o.carregando && !o.dados && <Skeleton altura={80} />}
      {o.erro && <CaixaErro mensagem={o.erro} />}
      {o.dados && (
        <>
          <dl className="origem-dados">
            <dt>Fonte</dt>
            <dd>{o.dados.lancamento.fonte}</dd>
            {o.dados.entidade && (
              <>
                <dt>Registro</dt>
                <dd>
                  {o.dados.entidade} · {o.dados.id_externo}
                </dd>
              </>
            )}
            {o.dados.recebido_em && (
              <>
                <dt>Recebido em</dt>
                <dd>{dataHora(o.dados.recebido_em)}</dd>
              </>
            )}
          </dl>
          {o.dados.payload ? (
            <>
              <p className="suave">Exatamente como veio da fonte:</p>
              <pre className="origem-payload">{JSON.stringify(o.dados.payload, null, 2)}</pre>
            </>
          ) : (
            <p className="suave">Este lançamento não tem registro bruto associado.</p>
          )}
        </>
      )}
    </div>
  );
}

/** Ponte do resultado: do mês anterior ao atual, grupo a grupo (cascata). Começa recolhida, menos se a soma não fechar. */
export function PonteResultado({ cliente, comp, aberta = false }: { cliente: number; comp: string; aberta?: boolean }) {
  const p = useAssincrono(() => api.ponte(cliente, comp), [cliente, comp]);
  if (p.carregando && !p.dados) return <Skeleton altura={44} />;
  if (p.erro) return <p className="suave">{p.erro}</p>;
  if (!p.dados) return null;
  return (
    <details className="recolhe" open={aberta || !p.dados.confere}>
      <summary><h3>Mudança por grupo da DRE</h3></summary>
      <Cascata p={p.dados} />
    </details>
  );
}

/** Vai junto de todo texto copiado de um mês que o contador não aprovou. */
export const PREVIA_COPIADA = "Prévia, ainda não revisada pelo contador. Os números podem mudar.";

/** Por que o resultado mudou: as causas em reais (cascata), a conta de cada uma e
 * a memória do escritório (anotações; resultado sem o que não se repete). */
export function PorQueMudou({ cliente, comp, aprovado, linhasMudaram = false, aberto = false, paraCliente = false, aoCarregar }: { cliente: number; comp: string; /** Resultado aprovado; `null` = mês aberto. */ aprovado: number | null; /** Alguma linha da DRE aprovada já não é a da base. */ linhasMudaram?: boolean; /** As causas começam abertas. */ aberto?: boolean; /** Quem lê é o cliente: sem o botão de copiar para ele. */ paraCliente?: boolean; aoCarregar?: (d: TPorQue) => void }) {
  const r = useAssincrono(() => api.porQueMudou(cliente, comp), [cliente, comp]);
  useEffect(() => {
    if (r.dados) aoCarregar?.(r.dados);
  }, [r.dados, aoCarregar]);
  const [aberta, setAberta] = useState<number | null>(null);
  const [copiado, setCopiado] = useState(false);
  const [todas, setTodas] = useState(false);
  const [contaSemRec, setContaSemRec] = useState(false);
  if (r.carregando && !r.dados) return <Skeleton altura={200} />;
  if (r.erro) return <p className="suave">{r.erro}</p>;
  const d: TPorQue | null = r.dados;
  if (!d) return null;
  // mês aprovado com dados novos: as causas de agora somam outro número; vale o aprovado até reabrir
  if (aprovado !== null && Math.abs(d.resultado_atual - aprovado) >= 0.005) {
    const v = aprovado - d.resultado_anterior;
    return (
      <div className="porque">
        <p className="porque-resumo">
          Resultado aprovado: {moeda(aprovado)}, {moedaComSinal(v)} contra {moeda(d.resultado_anterior)} em {competencia(d.competencia_anterior)}.
        </p>
        <p className="aviso-previa" role="status">
          <Icone nome="alerta" tamanho={16} />
          <span>{paraCliente ? "Chegaram dados novos depois da revisão. Aqui vale o número aprovado; o seu contador revisa o mês de novo." : "Há dados novos depois da aprovação. Para ver as causas com eles, reabra o mês e gere de novo; até lá vale o número aprovado."}</span>
        </p>
      </div>
    );
  }
  if (d.causas.length === 0) return <p className="suave">{d.resumo}</p>;
  // sem o campo, quem vê é o cliente (ou o modo navegador): nada de anotações
  const comMemoria = d.anotacoes !== undefined;
  const notasDa = (conta: string) => (d.anotacoes ?? []).filter((a) => a.conta === conta);
  const anterioresDa = (conta: string) => (d.anteriores ?? []).filter((a) => a.conta === conta);
  const temNota = (conta?: string) => !!conta && (notasDa(conta).length > 0 || anterioresDa(conta).length > 0);
  const ponte: TPonte = {
    competencia: d.competencia,
    competencia_anterior: d.competencia_anterior,
    resultado_anterior: d.resultado_anterior,
    resultado_atual: d.resultado_atual,
    confere: d.confere,
    passos: d.causas.map((c, i) => ({ grupo: `${i}`, rotulo: c.titulo, anterior: 0, atual: 0, efeito: c.efeito, dica: c.detalhe })),
  };
  const anotadas = comMemoria ? d.causas.filter((c) => temNota(c.conta)).length : 0;
  const visiveis = d.causas.map((c, i) => ({ c, i })).filter(({ c, i }) => todas || i < 3 || temNota(c.conta));
  const sem = d.sem_nao_recorrentes;
  const mudou = aprovado !== null && (linhasMudaram || Math.abs(d.resultado_atual - aprovado) >= 0.005);
  async function copiar() {
    try {
      await navigator.clipboard.writeText(aprovado === null ? `${PREVIA_COPIADA}\n\n${d!.mensagem_cliente}` : d!.mensagem_cliente);
      setCopiado(true);
      setTimeout(() => setCopiado(false), 2000);
    } catch {
      /* sem área de transferência */
    }
  }
  return (
    <div className="porque">
      <p className="porque-resumo">{d.resumo}</p>
      {sem && (
        <div className="porque-sem">
          <div className="porque-linha">
            <span>
              <Icone nome="memoria" tamanho={14} /> Sem o que não se repete ({sem.contas.join(", ")}), o resultado de {competencia(d.competencia)} seria
            </span>
            <strong className="num">{moeda(sem.resultado_recorrente)}</strong>
          </div>
          <span className="suave">
            Contra {moeda(d.resultado_anterior)} em {competencia(d.competencia_anterior)}: {sem.variacao_recorrente >= 0 ? "+" : ""}
            {moeda(sem.variacao_recorrente)}.
          </span>
          <button type="button" className="link nao-imprimir" onClick={() => setContaSemRec(!contaSemRec)}>
            {contaSemRec ? "Fechar a conta" : "Ver a conta"}
          </button>
          {contaSemRec && <ol className="porque-passos">{sem.passos.map((p, j) => <li key={j}>{p}</li>)}</ol>}
        </div>
      )}
      {comMemoria && <NotasDoMes cliente={cliente} comp={comp} notas={notasDa("")} anteriores={anterioresDa("")} aoMudar={r.recarregar} />}
      <details className="recolhe-acoes" open={aberto || !d.confere}>
        <summary>Ver {qtd(d.causas.length, "causa", "causas")}, com a conta de cada uma{anotadas > 0 && ` · ${anotadas} com anotação`}</summary>
        <Cascata p={ponte} />
        <ol className="porque-lista">
          {visiveis.map(({ c, i }) => (
            <li key={i}>
              <div className="porque-linha">
                <strong>{c.titulo}</strong>
                <span className={`num ${c.efeito >= 0 ? "positivo" : "negativo"}`}>{c.efeito >= 0 ? "+" : ""}{moeda(c.efeito)}</span>
              </div>
              <span className="suave">{c.detalhe}</span>
              <div className="porque-acoes nao-imprimir">
                <button type="button" className="link" onClick={() => setAberta(aberta === i ? null : i)}>
                  {aberta === i ? "Fechar a conta" : "Ver a conta"}
                </button>
              </div>
              {aberta === i && <ol className="porque-passos">{c.passos.map((p, j) => <li key={j}>{p}</li>)}</ol>}
              {comMemoria && c.conta && (
                <NotasDaConta cliente={cliente} comp={comp} conta={c.conta} notas={notasDa(c.conta)} anteriores={anterioresDa(c.conta)} aoMudar={r.recarregar} />
              )}
            </li>
          ))}
        </ol>
        {d.causas.length > visiveis.length || todas ? (
          <button type="button" className="link nao-imprimir porque-mais" onClick={() => setTodas(!todas)}>
            {todas ? "Mostrar só as principais" : `Ver o detalhe das outras ${d.causas.length - visiveis.length} causas`}
          </button>
        ) : null}
      </details>
      {!paraCliente && <div className="acoes-linha nao-imprimir">
        <button type="button" className="btn btn-sec btn-sm" onClick={copiar} disabled={mudou}>
          <Icone nome={copiado ? "ok" : "copiar"} tamanho={14} /> {copiado ? "Copiado" : "Copiar explicação para o cliente"}
        </button>
        {mudou && <span className="suave">Os lançamentos mudaram depois da aprovação: esta explicação não bate mais com os números aprovados.</span>}
      </div>}
    </div>
  );
}

type PropsNotas = { cliente: number; comp: string; notas: Anotacao[]; anteriores: Anotacao[]; aoMudar: () => void };

/** Anotações da conta neste mês, a memória de meses anteriores e o "Anotar". */
function NotasDaConta({ conta, ...p }: PropsNotas & { conta: string }) {
  return <Notas {...p} conta={conta} rotulo="Anotar o motivo" />;
}

function NotasDoMes(p: PropsNotas) {
  return <Notas {...p} conta="" rotulo="Anotar algo sobre o mês" />;
}

function Notas({ cliente, comp, conta, notas, anteriores, aoMudar, rotulo }: PropsNotas & { conta: string; rotulo: string }) {
  const atual = notas[0];
  const [editando, setEditando] = useState(false);
  const [texto, setTexto] = useState("");
  const [naoRec, setNaoRec] = useState(false);
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  function abrir() {
    setTexto(atual?.texto ?? "");
    setNaoRec(atual?.nao_recorrente ?? false);
    setErro(null);
    setEditando(true);
  }
  async function salvar() {
    setOcupado(true);
    setErro(null);
    try {
      await api.anotar(cliente, { competencia: comp, conta: conta || undefined, texto, nao_recorrente: conta ? naoRec : false });
      setEditando(false);
      aoMudar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  async function apagar(id: number) {
    setOcupado(true);
    try {
      await api.apagarAnotacao(cliente, id);
      aoMudar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  return (
    <div className="notas">
      {anteriores.map((a) => (
        <p key={a.id} className="nota nota-anterior">
          <Icone nome="relogio" tamanho={13} /> Em {competencia(a.competencia)}, o escritório anotou: “{a.texto}”
          {a.nao_recorrente && " (não se repete)"} <span className="suave">· {a.autor}</span>
        </p>
      ))}
      {atual && !editando && (
        <div className="nota">
          <Icone nome="memoria" tamanho={13} />
          <span>
            {atual.texto} {atual.nao_recorrente && <Badge tom="info" semIcone>não se repete</Badge>}{" "}
            <span className="suave">· {atual.autor}, {dataHora(atual.criada_em)}</span>
          </span>
          <span className="nota-acoes nao-imprimir">
            <button type="button" className="link" onClick={abrir} disabled={ocupado}>Editar</button>
            <button type="button" className="link" onClick={() => void apagar(atual.id)} disabled={ocupado}>Apagar</button>
          </span>
        </div>
      )}
      {!atual && !editando && (
        <button type="button" className="link nao-imprimir nota-anotar" onClick={abrir}>
          <Icone nome="mais" tamanho={12} /> {rotulo}
        </button>
      )}
      {editando && (
        <form
          className="nota-form nao-imprimir"
          onSubmit={(e) => {
            e.preventDefault();
            void salvar();
          }}
        >
          <textarea
            value={texto}
            onChange={(e) => setTexto(e.target.value)}
            rows={2}
            maxLength={1000}
            placeholder={conta ? `O que aconteceu em ${conta}? Ex.: troca do compressor do forno` : "Ex.: mudou o fornecedor de farinha"}
            aria-label={conta ? `Anotação sobre ${conta}` : "Anotação sobre o mês"}
            autoFocus
          />
          {conta && (
            <label className="nota-check">
              <input type="checkbox" checked={naoRec} onChange={(e) => setNaoRec(e.target.checked)} /> Não se repete: mostrar o resultado sem isso
            </label>
          )}
          {erro && <p className="erro-acesso">{erro}</p>}
          <div className="acoes-linha">
            <button type="submit" className="btn btn-pri btn-sm" disabled={ocupado || !texto.trim()}>Salvar anotação</button>
            <button type="button" className="btn btn-sec btn-sm" onClick={() => setEditando(false)} disabled={ocupado}>Cancelar</button>
          </div>
          <span className="suave nota-dica">Fica na memória do escritório: volta nos próximos meses e a IA usa como contexto. O cliente não vê.</span>
        </form>
      )}
    </div>
  );
}

export function Cascata({ p }: { p: TPonte }) {
  // posições acumuladas (início → fim de cada barra)
  let acum = p.resultado_anterior;
  const barras = p.passos.map((s) => {
    const de = acum;
    acum += s.efeito;
    return { ...s, de, ate: acum };
  });
  const valores = [p.resultado_anterior, p.resultado_atual, 0, ...barras.flatMap((b) => [b.de, b.ate])];
  const min = Math.min(...valores);
  const max = Math.max(...valores);
  const amplitude = max - min || 1;
  const x = (v: number) => ((v - min) / amplitude) * 100;
  const Barra = ({ de, ate, classe }: { de: number; ate: number; classe: string }) => (
    <div className="cascata-trilho">
      <div className="cascata-zero" style={{ left: `${x(0)}%` }} />
      <div className={`cascata-barra ${classe}`} style={{ left: `${Math.min(x(de), x(ate))}%`, width: `max(3px, ${Math.abs(x(ate) - x(de))}%)` }} />
    </div>
  );
  return (
    <div className="cascata" role="table" aria-label="Ponte do resultado">
      <div className="cascata-linha cascata-total" role="row">
        <span role="cell">Resultado de {competencia(p.competencia_anterior)}</span>
        <Barra de={0} ate={p.resultado_anterior} classe="total" />
        <span role="cell" className="num">{moeda(p.resultado_anterior)}</span>
      </div>
      {barras.map((b) => (
        <div className="cascata-linha" role="row" key={b.grupo} title={b.dica ?? `${b.rotulo}: ${moeda(b.anterior)} → ${moeda(b.atual)}`}>
          <span role="cell">{b.rotulo}</span>
          <Barra de={b.de} ate={b.ate} classe={b.efeito >= 0 ? "sobe" : "desce"} />
          <span role="cell" className={`num ${b.efeito >= 0 ? "positivo" : "negativo"}`}>
            {b.efeito >= 0 ? "▲ +" : "▼ "}
            {moeda(b.efeito)}
          </span>
        </div>
      ))}
      <div className="cascata-linha cascata-total" role="row">
        <span role="cell">Resultado de {competencia(p.competencia)}</span>
        <Barra de={0} ate={p.resultado_atual} classe="total" />
        <span role="cell" className={`num${p.resultado_atual < 0 ? " negativo" : ""}`}>{moeda(p.resultado_atual)}</span>
      </div>
      <p className="suave cascata-nota">
        {p.confere ? "✓ A soma dos efeitos fecha a diferença dos resultados ao centavo." : "A soma dos efeitos não fechou a diferença; verifique os dados."}
      </p>
    </div>
  );
}
