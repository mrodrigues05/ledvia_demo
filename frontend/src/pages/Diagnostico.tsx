// Diagnóstico do cliente: a página que o escritório leva ao cliente, com a decisão da
// janela do Simples e as oportunidades em R$. O servidor monta tudo (valores, textos,
// ordem do plano de ação, gráficos e a versão em texto); aqui só se mostra, imprime e copia.
import { useState } from "react";
import { toast } from "sonner";
import { ValorAnimado } from "../components/Valor";
import { Navigate } from "react-router-dom";
import {
  api,
  textoErro,
  type CarteiraDiagnostico,
  type Comparacao,
  type Diagnostico as TDiagnostico,
  type NaturezaPonto,
  type PontoDiagnostico,
} from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competenciaLonga, data, moeda, pct, qtd } from "../format";
import { useAcesso } from "../components/Acesso";
import { CaixaErro, Skeleton, Vazio } from "../components/ui";
import { Icone } from "../components/Icone";
import { INDICACAO } from "../components/DecisaoReforma";

const reais = (centavos: number) => moeda(centavos / 100);
/** Só a primeira letra: "Ficar no DAS" → "ficar no DAS". */
const minuscula = (t: string) => t.charAt(0).toLowerCase() + t.slice(1);

type Visual = { icone: string; tom: string };

/** Ícone e tom de cada natureza: a cor nunca vem sozinha, sempre com o rótulo. */
const VISUAL: Record<NaturezaPonto, Visual> = {
  reforma: { icone: "imposto", tom: "reforma" },
  economia_anual: { icone: "oportunidade", tom: "bom" },
  economia_potencial: { icone: "fpa", tom: "bom" },
  imposto_a_recuperar: { icone: "imposto", tom: "bom" },
  caixa_a_recuperar: { icone: "carteira", tom: "info" },
  gasto_pontual: { icone: "checklist", tom: "atencao" },
  risco: { icone: "alerta", tom: "critico" },
};

/** O tom de cada destaque do resumo, pelo rótulo que o servidor manda. */
function visualDestaque(rotulo: string): Visual {
  if (rotulo.startsWith("Economia")) return VISUAL.economia_anual;
  if (rotulo.startsWith("Imposto")) return VISUAL.imposto_a_recuperar;
  if (rotulo.startsWith("Caixa")) return VISUAL.caixa_a_recuperar;
  if (rotulo.startsWith("Decisão")) return VISUAL.reforma;
  if (rotulo.startsWith("Gastos")) return VISUAL.gasto_pontual;
  return VISUAL.risco;
}

export function Diagnostico() {
  const { usuario } = useAcesso();
  const { cliente, selecao, selecionar } = useEstado();
  if (usuario.papel === "cliente") return <Navigate to="/" replace />;
  const carteira = selecao === "todos" || !cliente;
  return carteira ? <Carteira aoAbrir={(id) => selecionar(id)} /> : <DoCliente key={cliente.id} id={cliente.id} aoVoltar={() => selecionar("todos")} />;
}

function Carteira({ aoAbrir }: { aoAbrir: (id: number) => void }) {
  const res = useAssincrono(() => api.diagnosticos(), []);
  const c: CarteiraDiagnostico | null = res.dados;
  const encontrado = c ? c.itens.reduce((s, l) => s + l.encontrado_centavos, 0) : 0;
  const comAchado = c ? c.itens.filter((l) => l.destaques.length > 0).length : 0;
  const decisoes = c ? c.itens.filter((l) => l.reforma_indicacao && l.reforma_indicacao !== "ficar_no_das").length : 0;
  return (
    <div className="pagina pagina-analise">
      <header className="pagina-cab">
        <div>
          <p className="analise-sobre">Carteira · Diagnóstico</p>
          <h1>Diagnóstico do cliente</h1>
          <p className="suave">
            Uma página por cliente, no nome do escritório: o que fazer, quanto vale e a conta de cada número. Escolha o cliente, revise e imprima, salve em PDF
            ou copie o texto.
          </p>
        </div>
      </header>
      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {!c ? (
        !res.erro && <Skeleton altura={260} />
      ) : c.itens.length === 0 ? (
        <Vazio titulo="Nenhum cliente" />
      ) : (
        <>
          <section className="diag-faixa" aria-label="A carteira em números">
            <div>
              <span>Encontrado na carteira</span>
              <strong><ValorAnimado v={encontrado / 100} /></strong>
              <small>economia por ano e caixa a recuperar</small>
            </div>
            <div>
              <span>Clientes com o que levar</span>
              <strong>
                {comAchado} <em>de {c.itens.length}</em>
              </strong>
              <small>com valor ou decisão a apresentar</small>
            </div>
            <div>
              <span>Decisão de {competenciaLonga(c.janela.abre.slice(0, 7))}</span>
              <strong>{decisoes}</strong>
              <small>{decisoes === 1 ? "cliente tem o que decidir" : "clientes têm o que decidir"} na janela do Simples</small>
            </div>
          </section>
          <ul className="diag-cartoes">
            {c.itens.map((l) => {
              const principal = l.destaques[0];
              const vazio = l.destaques.length === 0;
              return (
                <li key={l.cliente_id} className={vazio ? "vazio" : undefined}>
                  <div className="diag-cartao-topo">
                    <strong className="diag-cartao-nome">{l.cliente}</strong>
                    <span className="suave">
                      {vazio
                        ? "Nada a apontar no último mês fechado"
                        : [
                            l.oportunidades > 0 && qtd(l.oportunidades, "oportunidade", "oportunidades"),
                            l.reforma_indicacao && `decisão de março: ${minuscula(INDICACAO[l.reforma_indicacao].rotulo)}`,
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                    </span>
                  </div>
                  {principal && (
                    <div className="diag-cartao-valor">
                      <strong>{reais(l.encontrado_centavos > 0 ? l.encontrado_centavos : principal.valor_centavos)}</strong>
                      <span className="suave">
                        {l.encontrado_centavos > 0 ? "encontrado: economia, imposto e caixa" : `${principal.rotulo.toLowerCase()}: ${principal.legenda}`}
                      </span>
                    </div>
                  )}
                  {!vazio && (
                    <div className="diag-cartao-chips">
                      {l.destaques.map((d) => {
                        const v = visualDestaque(d.rotulo);
                        return (
                          <span key={d.rotulo} className={`diag-chip tom-${v.tom}`} title={`${d.rotulo}: ${reais(d.valor_centavos)} ${d.legenda}`}>
                            <Icone nome={v.icone} tamanho={13} /> {d.rotulo} <strong>{reais(d.valor_centavos)}</strong>
                          </span>
                        );
                      })}
                    </div>
                  )}
                  <button type="button" className={vazio ? "btn btn-sec btn-sm" : "btn btn-pri btn-sm"} onClick={() => aoAbrir(l.cliente_id)}>
                    Abrir o diagnóstico <Icone nome="chevron" tamanho={14} />
                  </button>
                </li>
              );
            })}
          </ul>
        </>
      )}
    </div>
  );
}

function DoCliente({ id, aoVoltar }: { id: number; aoVoltar: () => void }) {
  const res = useAssincrono(() => api.diagnostico(id), [id]);
  const [copiado, setCopiado] = useState(false);
  const [textoAberto, setTextoAberto] = useState(false);
  const [marcando, setMarcando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const d = res.dados;
  const abertas = d ? d.pontos.filter((p) => p.em_aberto && p.chave && p.competencia) : [];

  async function copiar() {
    if (!d) return;
    try {
      await navigator.clipboard.writeText(d.texto);
      setCopiado(true);
      toast.success("Texto copiado");
      setTimeout(() => setCopiado(false), 2000);
    } catch {
      setTextoAberto(true);
    }
  }

  async function marcarLevadas() {
    if (!d) return;
    setMarcando(true);
    setErro(null);
    try {
      for (const p of abertas) await api.decidirOportunidade(d.cliente_id, p.chave as string, "aceita", p.competencia as string);
      res.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setMarcando(false);
    }
  }

  return (
    <div className="pagina pagina-analise diag-pagina">
      <header className="pagina-cab nao-imprimir">
        <div>
          <h1>Diagnóstico do cliente</h1>
          <p className="suave">O que levar a {d?.cliente ?? "este cliente"}. Abaixo, a página como sai na impressão e no PDF.</p>
        </div>
        <div className="acoes-linha">
          <button type="button" className="btn btn-sec btn-sm" onClick={aoVoltar}>
            Ver a carteira
          </button>
          <button type="button" className="btn btn-sec btn-sm" disabled={!d} onClick={copiar}>
            <Icone nome="copiar" tamanho={15} /> {copiado ? "Copiado" : "Copiar o texto"}
          </button>
          <button type="button" className="btn btn-pri btn-sm" disabled={!d} onClick={() => window.print()}>
            <Icone nome="imprimir" tamanho={15} /> Imprimir ou salvar em PDF
          </button>
        </div>
      </header>

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {!d ? (
        !res.erro && <Skeleton altura={520} />
      ) : (
        <>
          {(d.avisos.length > 0 || textoAberto) && (
            <section className="diag-avisos nao-imprimir" aria-label="Antes de entregar">
              <strong>
                <Icone nome="info" tamanho={15} /> Antes de entregar (só o escritório vê)
              </strong>
              <ul>
                {d.avisos.map((a) => (
                  <li key={a}>{a}</li>
                ))}
              </ul>
              {abertas.length > 0 && (
                <button type="button" className="btn btn-sec btn-sm" disabled={marcando} onClick={marcarLevadas}>
                  {marcando ? "Marcando…" : `Marcar ${abertas.length === 1 ? "a oportunidade" : `as ${abertas.length}`} como levada${abertas.length === 1 ? "" : "s"} ao cliente`}
                </button>
              )}
              {erro && <p className="texto-erro">{erro}</p>}
              {textoAberto && (
                <label className="campo">
                  <span>O texto para copiar (selecione e copie)</span>
                  <textarea readOnly rows={8} value={d.texto} onFocus={(e) => e.currentTarget.select()} />
                </label>
              )}
            </section>
          )}
          <Documento d={d} />
        </>
      )}
    </div>
  );
}

/** Barras horizontais com o valor escrito em cada uma; a linha tracejada é a meta ou o limite. */
function Grafico({ c }: { c: Comparacao }) {
  const fmt = (v: number) => (c.unidade === "pct" ? pct(v) : moeda(v));
  const topo = Math.max(...c.barras.map((b) => b.valor), c.referencia?.valor ?? 0) * (c.unidade === "pct" ? 1.3 : 1.04);
  const largura = (v: number) => `${topo > 0 ? Math.max(0, (v / topo) * 100) : 0}%`;
  const sufixo = c.sufixo ? ` ${c.sufixo}` : "";
  const resumo = c.barras.map((b) => `${b.rotulo}: ${fmt(b.valor)}${sufixo}`).join("; ") + (c.referencia ? `; ${c.referencia.rotulo}` : "");
  return (
    <figure className="diag-grafico" role="img" aria-label={resumo}>
      {c.barras.map((b) => (
        <div className="diag-barra-linha" key={b.rotulo} title={`${b.rotulo}: ${fmt(b.valor)}${sufixo}`}>
          <span className="diag-barra-rotulo">{b.rotulo}</span>
          <div className="diag-barra-trilho">
            <div className={b.destaque ? "diag-barra destaque" : "diag-barra"} style={{ width: largura(b.valor) }} />
            {c.referencia && <span className="diag-barra-ref" style={{ left: largura(c.referencia.valor) }} />}
          </div>
          <span className="diag-barra-valor">
            {fmt(b.valor)}
            {sufixo && <small>{sufixo}</small>}
          </span>
        </div>
      ))}
      {c.referencia && (
        <figcaption>
          <span className="diag-ref-amostra" aria-hidden /> {c.referencia.rotulo}
        </figcaption>
      )}
    </figure>
  );
}

function Ponto({ p }: { p: PontoDiagnostico }) {
  const v = VISUAL[p.natureza];
  return (
    <article className={`diag-ponto tom-${v.tom}`}>
      <header className="diag-ponto-cab">
        <span className="diag-num">{p.numero}</span>
        <div className="diag-ponto-titulo">
          <span className={`diag-tag tom-${v.tom}`}>
            <Icone nome={v.icone} tamanho={13} /> {p.rotulo_natureza}
          </span>
          <h4>{p.titulo}</h4>
        </div>
        <div className="diag-ponto-valor">
          <strong>{reais(p.valor_centavos)}</strong>
          <span>{p.legenda}</span>
        </div>
      </header>
      {p.recomendacao && (
        <p className="diag-recomendacao">
          <span>Recomendação</span>
          <strong>{p.recomendacao}</strong>
        </p>
      )}
      <p className="diag-resumo">{p.resumo}</p>
      {p.detalhe && <p className="diag-detalhe">{p.detalhe}</p>}
      {p.comparacao && <Grafico c={p.comparacao} />}
      <div className="diag-passo">
        <Icone nome="chevron" tamanho={16} />
        <div>
          <span>Próximo passo · {p.quando}</span>
          <p>{p.proximo_passo}</p>
        </div>
      </div>
      <p className="diag-ver-conta">A conta deste valor está no anexo, item {p.numero}.</p>
    </article>
  );
}

function Documento({ d }: { d: TDiagnostico }) {
  const m = d.manchete;
  const temPontos = d.pontos.length > 0;
  return (
    <article className="diag-doc">
      <header className="diag-capa">
        <div className="diag-capa-topo">
          <span className="diag-escritorio">{d.escritorio}</span>
          <span>{data(d.gerado_em)}</span>
        </div>
        <span className="diag-sobretitulo">Diagnóstico financeiro e tributário</span>
        <h2 className="diag-titulo">{d.cliente}</h2>
        <p className="diag-sub">{[d.cnpj && `CNPJ ${d.cnpj}`, `Base: dados até ${competenciaLonga(d.competencia)}`].filter(Boolean).join(" · ")}</p>
        <div className="diag-manchete">
          <span className="diag-manchete-rotulo">{m.rotulo}</span>
          {m.valor_centavos !== null && (
            <strong className="diag-manchete-valor">
              {reais(m.valor_centavos)}
              {m.legenda && <small> {m.legenda}</small>}
            </strong>
          )}
          <p>{m.texto}</p>
        </div>
      </header>

      {d.destaques.length > 0 && (
        <section className="diag-secao">
          <h3 className="diag-h">Em resumo</h3>
          <div className="diag-destaques">
            {d.destaques.map((x) => {
              const v = visualDestaque(x.rotulo);
              return (
                <div key={x.rotulo} className={`tom-${v.tom}`}>
                  <span className="diag-destaque-rotulo">{x.rotulo}</span>
                  <strong>{reais(x.valor_centavos)}</strong>
                  <span className="diag-destaque-legenda">{x.legenda}</span>
                </div>
              );
            })}
          </div>
        </section>
      )}

      {temPontos && (
        <section className="diag-secao">
          <h3 className="diag-h">Plano de ação</h3>
          <ol className="diag-plano">
            {d.pontos.map((p) => {
              const v = VISUAL[p.natureza];
              return (
                <li key={p.numero} className={`tom-${v.tom}`}>
                  <span className="diag-num">{p.numero}</span>
                  <div className="diag-plano-acao">
                    <strong>{p.acao}</strong>
                    <span>{p.rotulo_natureza}</span>
                  </div>
                  <span className="diag-quando">
                    <Icone nome="relogio" tamanho={13} /> {p.quando}
                  </span>
                  <span className="diag-plano-valor">
                    <strong>{reais(p.valor_centavos)}</strong>
                    <span>{p.legenda}</span>
                  </span>
                </li>
              );
            })}
          </ol>
        </section>
      )}

      {temPontos ? (
        <section className="diag-secao">
          <h3 className="diag-h">Em detalhe</h3>
          <div className="diag-pontos">
            {d.pontos.map((p) => (
              <Ponto key={p.numero} p={p} />
            ))}
          </div>
        </section>
      ) : (
        <div className="diag-vazio">
          <Icone nome="conferido" tamanho={28} />
          <p>
            Com os dados até {competenciaLonga(d.competencia)}, a conta não encontrou economia, caixa a recuperar nem risco. O escritório segue acompanhando mês a
            mês.
          </p>
        </div>
      )}

      <section className="diag-contato">
        <div>
          <span className="diag-contato-rotulo">Vamos conversar?</span>
          <p>{temPontos ? "O escritório explica cada ponto e cuida dos próximos passos com você." : "O escritório está à disposição para qualquer dúvida."}</p>
        </div>
        <div className="diag-contato-quem">
          <strong>{d.preparado_por}</strong>
          <span>{d.escritorio}</span>
          {d.contato && <span>{d.contato}</span>}
        </div>
      </section>

      {temPontos && (
        <section className="diag-anexo">
          <h3 className="diag-h">Anexo: como chegamos a cada número</h3>
          {d.pontos.map((p) => (
            <div className="diag-anexo-item" key={p.numero}>
              <h4>
                {p.numero}. {p.titulo}
              </h4>
              <ol>
                {p.passos.map((x) => (
                  <li key={x}>{x}</li>
                ))}
              </ol>
              {p.premissas.length > 0 && (
                <>
                  <span className="diag-anexo-rotulo">Premissas</span>
                  <ul>
                    {p.premissas.map((x) => (
                      <li key={x}>{x}</li>
                    ))}
                  </ul>
                </>
              )}
            </div>
          ))}
        </section>
      )}

      <footer className="diag-rodape">
        <p>
          Cada valor foi calculado em código a partir dos dados da empresa, com a conta no anexo. É uma estimativa para decidir com o escritório, não uma
          garantia de resultado.
        </p>
        <p className="diag-marca">Contas feitas com a Ledvia: a conta aparece.</p>
      </footer>
    </article>
  );
}
