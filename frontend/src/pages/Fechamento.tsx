import { useEffect, useState } from "react";
import { Link, useSearchParams } from "react-router-dom";

const LOCAL = import.meta.env.VITE_LOCAL === "1";
import { api, textoErro, type Cliente, type Fechamento as TFechamento } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaAnterior, competenciaLonga, dataHora, inteiro, moeda, pct, rotuloModelo, variacao, qtd } from "../format";
import { Icone } from "../components/Icone";
import { SeloConferencia } from "../components/Conferencia";
import { PonteResultado, PorQueMudou, ValorComRecibo } from "../components/Recibo";
import { useAcesso } from "../components/Acesso";
import { DEMO } from "../demo/mock";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, SeletorCompetencia, Skeleton, Spinner, Vazio, type Tom } from "../components/ui";

const SEVERIDADE: Record<string, { tom: Tom; rotulo: string }> = {
  alta: { tom: "critico", rotulo: "Alta" },
  media: { tom: "atencao", rotulo: "Média" },
  baixa: { tom: "info", rotulo: "Baixa" },
};

/** Variação com seta + sinal. `bomQuandoSobe` define a cor (sempre acompanhada de seta e texto). */
function Variacao({ v, bomQuandoSobe = true }: { v: number | null | undefined; bomQuandoSobe?: boolean }) {
  if (v === null || v === undefined || !Number.isFinite(v)) return <span className="suave">—</span>;
  if (Math.abs(v) < 0.0005) return <span className="var var-neutra">{variacao(0)}</span>;
  const sobe = v > 0;
  const bom = sobe === bomQuandoSobe;
  return (
    <span className={`var ${bom ? "var-boa" : "var-ruim"}`}>
      <Icone nome={sobe ? "seta_cima" : "seta_baixo"} tamanho={13} titulo={sobe ? "aumento" : "queda"} />
      {variacao(v)}
    </span>
  );
}

function ehDespesa(grupo: string): boolean {
  return /despesa|custo|deduc|dedução|imposto|tribut/i.test(grupo);
}

/** Versão em texto simples, pronta para e-mail/WhatsApp. */
export function textoResumo(f: TFechamento, cliente: Cliente): string {
  const m = f.metricas;
  const e = f.explicacao;
  const linhas: string[] = [];
  linhas.push(`Fechamento de ${competenciaLonga(f.competencia)} — ${cliente.nome}`);
  linhas.push("");
  if (e.resumo_executivo) {
    linhas.push(e.resumo_executivo.trim());
    linhas.push("");
  }
  linhas.push("Números do mês:");
  for (const l of m.dre) {
    const v = l.variacao_pct !== null && l.variacao_pct !== undefined ? ` (${variacao(l.variacao_pct)} vs mês anterior)` : "";
    linhas.push(`• ${l.rotulo}: ${moeda(l.valor)}${v}`);
  }
  linhas.push(`• Resultado: ${moeda(m.resultado)}${m.margem !== null && m.margem !== undefined ? ` — margem ${pct(m.margem)}` : ""}`);
  linhas.push(`• Caixa: entradas ${moeda(m.caixa.entradas)}, saídas ${moeda(m.caixa.saidas)}, saldo ${moeda(m.caixa.saldo)}`);
  if (m.a_receber_vencido.qtd > 0) linhas.push(`• A receber vencido: ${moeda(m.a_receber_vencido.valor)} (${m.a_receber_vencido.qtd} títulos)`);
  if (m.a_pagar_vencido.qtd > 0) linhas.push(`• A pagar vencido: ${moeda(m.a_pagar_vencido.valor)} (${m.a_pagar_vencido.qtd} títulos)`);
  if (e.destaques.length) {
    linhas.push("", "Destaques:");
    for (const d of e.destaques) linhas.push(`• ${d.titulo}: ${d.explicacao}`);
  }
  if (e.alertas.length) {
    linhas.push("", "Pontos de atenção:");
    for (const a of e.alertas) {
      linhas.push(`• [${SEVERIDADE[a.severidade]?.rotulo ?? a.severidade}] ${a.titulo} — ${a.detalhe}${a.acao_sugerida ? ` Sugestão: ${a.acao_sugerida}` : ""}`);
    }
  }
  if (e.perguntas_para_o_cliente.length) {
    linhas.push("", "Precisamos que você nos confirme:");
    e.perguntas_para_o_cliente.forEach((p, i) => linhas.push(`${i + 1}. ${p}`));
  }
  if (e.pendencias.length) {
    linhas.push("", "Pendências:");
    for (const p of e.pendencias) linhas.push(`• ${p}`);
  }
  return linhas.join("\n");
}

async function copiar(texto: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(texto);
    return;
  }
  const ta = document.createElement("textarea");
  ta.value = texto;
  ta.style.position = "fixed";
  ta.style.opacity = "0";
  document.body.appendChild(ta);
  ta.select();
  document.execCommand("copy");
  ta.remove();
}

/** "Este alerta gerou ação?": um clique, conta no painel do piloto. */
function RetornoAlerta({ clienteId, referencia }: { clienteId: number; referencia: string }) {
  const [marcado, setMarcado] = useState<"" | "sim" | "nao" | "erro">("");
  async function marcar(gerou: boolean) {
    try {
      await api.eventoPiloto(gerou ? "alerta_gerou_acao" : "alerta_sem_acao", clienteId, referencia);
      setMarcado(gerou ? "sim" : "nao");
    } catch {
      setMarcado("erro");
    }
  }
  if (marcado === "sim" || marcado === "nao") return <p className="suave alerta-retorno">Obrigado: registrado como {marcado === "sim" ? "gerou ação" : "sem ação"}.</p>;
  return (
    <p className="alerta-retorno nao-imprimir">
      <span className="suave">Este alerta gerou ação?</span>
      <button type="button" className="btn btn-sec btn-sm" onClick={() => marcar(true)}>Sim</button>
      <button type="button" className="btn btn-sec btn-sm" onClick={() => marcar(false)}>Não</button>
      {marcado === "erro" && <span className="suave">não foi possível registrar</span>}
    </p>
  );
}

/** Faixa de revisão: o rascunho vira o número oficial quando o contador revisa. */
function Revisao({ f, cliente, aoAtualizar }: { f: TFechamento; cliente: Cliente; aoAtualizar: (f: TFechamento) => void }) {
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const [abrindo, setAbrindo] = useState(false);
  const [nota, setNota] = useState("");
  const [minutos, setMinutos] = useState("");
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [avisos, setAvisos] = useState<number | null>(null);

  async function executar(acao: () => Promise<TFechamento & { avisos_enfileirados?: number }>) {
    setOcupado(true);
    setErro(null);
    try {
      const f = await acao();
      setAvisos(f.avisos_enfileirados ?? null);
      aoAtualizar(f);
      setAbrindo(false);
      setNota("");
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  if (f.status === "revisado") {
    return (
      <div className="revisao revisado">
        <Icone nome="conferido" tamanho={16} />
        <div>
          <strong>Revisado por {f.revisado_por}</strong> em {dataHora(f.revisado_em)}. Este é o número oficial do mês:
          o FP&amp;A usa esta DRE como realizado{ehCliente ? "" : " e o cliente já pode ver o fechamento"}.
          {f.nota_revisao && <p className="nota-revisao">“{f.nota_revisao}”</p>}
          {avisos !== null && !ehCliente && (
            <p className="nota-revisao">
              {avisos > 0
                ? `${avisos} ${avisos === 1 ? "aviso por e-mail entrou" : "avisos por e-mail entraram"} na fila para o cliente.`
                : "Nenhum acesso de cliente cadastrado para esta empresa: crie um em Equipe e acesso para avisá-la."}
            </p>
          )}
        </div>
        {!ehCliente && (
          <button type="button" className="btn btn-sec btn-sm nao-imprimir" disabled={ocupado} onClick={() => executar(() => api.reabrirFechamento(cliente.id, f.competencia))}>
            Reabrir
          </button>
        )}
        {erro && <CaixaErro mensagem={erro} />}
      </div>
    );
  }
  if (ehCliente) return null;
  if (f.desatualizado) {
    return (
      <div className="revisao rascunho desatualizado nao-imprimir" role="alert">
        <Icone nome="alerta" tamanho={16} />
        <div>
          <strong>Os lançamentos mudaram depois deste rascunho.</strong> Os números e o texto abaixo são de {dataHora(f.gerado_em)}.
          Gere de novo para conferir os valores de agora; até lá, o mês não pode ser marcado como revisado.
        </div>
        <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={() => executar(() => api.gerarFechamento(cliente.id, f.competencia))}>
          {ocupado ? <Spinner rotulo="Gerando…" /> : "Gerar de novo"}
        </button>
        {erro && <CaixaErro mensagem={erro} />}
      </div>
    );
  }
  return (
    <div className="revisao rascunho nao-imprimir">
      <Icone nome="info" tamanho={16} />
      <div>
        <strong>Rascunho.</strong> Confira os números e a explicação. Ao marcar como revisado, o fechamento fica congelado,
        passa a alimentar o FP&amp;A e aparece para o cliente.
        {abrindo && (
          <label className="campo nota-campo">
            <span>Nota da revisão (opcional)</span>
            <input value={nota} onChange={(e) => setNota(e.target.value)} placeholder="Ex.: conferido com o extrato e as NF-e" maxLength={500} />
          </label>
        )}
        {abrindo && (
          <label className="campo nota-campo">
            <span>Quantos minutos levou esta revisão? (opcional, mede o piloto)</span>
            <input type="number" min={1} max={600} value={minutos} onChange={(e) => setMinutos(e.target.value)} placeholder="Ex.: 25" />
          </label>
        )}
      </div>
      {abrindo ? (
        <div className="acoes-linha">
          <button type="button" className="btn btn-sec btn-sm" onClick={() => setAbrindo(false)} disabled={ocupado}>Cancelar</button>
          <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={() => executar(() => api.revisarFechamento(cliente.id, f.competencia, nota, minutos ? Number(minutos) : null))}>
            {ocupado ? <Spinner rotulo="Salvando…" /> : "Confirmar revisão"}
          </button>
        </div>
      ) : (
        <button type="button" className="btn btn-pri btn-sm" onClick={() => setAbrindo(true)}>
          <Icone nome="conferido" tamanho={15} /> Marcar como revisado
        </button>
      )}
      {erro && <CaixaErro mensagem={erro} />}
    </div>
  );
}

function Relatorio({ f, cliente, aoAtualizar }: { f: TFechamento; cliente: Cliente; aoAtualizar: (f: TFechamento) => void }) {
  const [copiado, setCopiado] = useState<"" | "ok" | "erro">("");
  const [editando, setEditando] = useState(false);
  const [versaoHist, setVersaoHist] = useState(0);
  const ehCliente = useAcesso().usuario.papel === "cliente";
  useEffect(() => setEditando(false), [f.id]);
  const m = f.metricas;
  const e = f.explicacao;
  const ia = rotuloModelo(f.gerado_por) === "IA";

  async function aoCopiar() {
    try {
      await copiar(textoResumo(f, cliente));
      setCopiado("ok");
    } catch {
      setCopiado("erro");
    }
    setTimeout(() => setCopiado(""), 2500);
  }

  return (
    <article className="relatorio">
      <header className="rel-cab">
        <div>
          <p className="rel-sobre">Fechamento mensal</p>
          <h2>
            {cliente.nome} · {competenciaLonga(f.competencia)}
          </h2>
          <p className="suave">
            <span className={`badge ${ia ? "badge-ia" : "badge-neutro"}`} title={f.gerado_por}>
              <Icone nome={ia ? "assistente" : "fechamento"} tamanho={13} />
              {ia ? "IA" : "Regras"}
            </span>{" "}
            Gerado em {dataHora(f.gerado_em)}
            {ia && <span> · {f.gerado_por}</span>}
          </p>
          <SeloConferencia v={f.verificacao} />
        </div>
        <div className="rel-acoes nao-imprimir">
          <button type="button" className="btn btn-sec btn-sm" onClick={aoCopiar}>
            <Icone nome={copiado === "ok" ? "ok" : "copiar"} tamanho={15} />
            {copiado === "ok" ? "Copiado!" : copiado === "erro" ? "Não foi possível copiar" : "Copiar resumo"}
          </button>
          <button type="button" className="btn btn-sec btn-sm" onClick={() => window.print()}>
            <Icone nome="imprimir" tamanho={15} /> Imprimir
          </button>
          {!ehCliente && f.status === "rascunho" && !editando && (
            <button type="button" className="btn btn-sec btn-sm" onClick={() => setEditando(true)}>
              <Icone nome="plano" tamanho={15} /> Editar texto
            </button>
          )}
        </div>
      </header>
      <Revisao f={f} cliente={cliente} aoAtualizar={aoAtualizar} />
      {editando && (
        <EditorExplicacao
          f={f}
          cliente={cliente}
          aoCancelar={() => setEditando(false)}
          aoSalvar={(n) => { aoAtualizar(n); setEditando(false); setVersaoHist((v) => v + 1); }}
        />
      )}

      {!editando && e.resumo_executivo && (
        <section className="rel-secao rel-resumo">
          <h3>Resumo executivo</h3>
          {e.resumo_executivo.split(/\n{2,}/).map((p, i) => <p key={i}>{p}</p>)}
        </section>
      )}

      {!editando && e.alertas.length > 0 && (
        <section className="rel-secao">
          <h3>Alertas</h3>
          <ul className="alertas">
            {e.alertas.map((a, i) => {
              const s = SEVERIDADE[a.severidade] ?? { tom: "neutro" as Tom, rotulo: a.severidade };
              return (
                <li key={i} className={`alerta alerta-${s.tom}`}>
                  <Badge tom={s.tom}>{s.rotulo}</Badge>
                  <div>
                    <strong>{a.titulo}</strong>
                    {a.detalhe && <p>{a.detalhe}</p>}
                    {a.acao_sugerida && (
                      <p className="acao">
                        <span>Ação sugerida:</span> {a.acao_sugerida}
                      </p>
                    )}
                    {!ehCliente && !LOCAL && !DEMO && <RetornoAlerta clienteId={cliente.id} referencia={`fechamento:${f.id}:alerta:${i}`} />}
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      )}

      <section className="rel-secao">
        <h3>DRE gerencial</h3>
        <div className="tabela-rolagem">
          <table className="tabela">
            <thead>
              <tr>
                <th>Conta</th>
                <th className="num">{competencia(f.competencia)}</th>
                <th className="num">Mês anterior</th>
                <th className="num">Variação</th>
              </tr>
            </thead>
            <tbody>
              {m.dre.map((l) => (
                <tr key={l.grupo}>
                  <td>{l.rotulo}</td>
                  <td className="num">
                    <ValorComRecibo cliente={cliente.id} comp={f.competencia} grupo={l.grupo} rotulo={l.rotulo} valor={l.valor} />
                  </td>
                  <td className="num suave">{moeda(l.anterior)}</td>
                  <td className="num">
                    <Variacao v={l.variacao_pct} bomQuandoSobe={!ehDespesa(l.grupo)} />
                  </td>
                </tr>
              ))}
            </tbody>
            <tfoot>
              <tr>
                <th scope="row">Resultado</th>
                <td className={`num${m.resultado < 0 ? " negativo" : ""}`}>{moeda(m.resultado)}</td>
                <td className="num suave" colSpan={2}>
                  margem {pct(m.margem)}
                </td>
              </tr>
            </tfoot>
          </table>
        </div>
        <p className="suave nao-imprimir dica-recibo">Clique em um valor para ver os lançamentos que o compõem e o registro original de cada um.</p>
      </section>

      <section className="rel-secao">
        <h3>Ponte do resultado</h3>
        <p className="suave">O que mudou o resultado em relação ao mês anterior, grupo a grupo.</p>
        <PonteResultado cliente={cliente.id} comp={f.competencia} />
      </section>

      <section className="rel-secao">
        <h3>Por que mudou</h3>
        <p className="suave">A mesma variação, nas causas: vendas, valor médio, custos fora da proporção e as contas que mais mexeram. A soma fecha ao centavo.</p>
        <PorQueMudou cliente={cliente.id} comp={f.competencia} />
      </section>

      <div className="rel-grade">
        <section className="rel-secao">
          <h3>Caixa e vencidos</h3>
          <dl className="lista-def">
            <div><dt>Entradas</dt><dd>{moeda(m.caixa.entradas)}</dd></div>
            <div><dt>Saídas</dt><dd>{moeda(m.caixa.saidas)}</dd></div>
            <div className="forte"><dt>Saldo do mês</dt><dd className={m.caixa.saldo < 0 ? "negativo" : undefined}>{moeda(m.caixa.saldo)}</dd></div>
            <div><dt>A receber vencido</dt><dd>{moeda(m.a_receber_vencido.valor)} <small className="suave">({inteiro(m.a_receber_vencido.qtd)} títulos)</small></dd></div>
            <div><dt>A pagar vencido</dt><dd>{moeda(m.a_pagar_vencido.valor)} <small className="suave">({inteiro(m.a_pagar_vencido.qtd)} títulos)</small></dd></div>
          </dl>

        </section>

        <section className="rel-secao">
          <h3>Notas fiscais × receita</h3>
          <dl className="lista-def">
            <div><dt>Vendas nas notas fiscais</dt><dd>{moeda(m.notas_vs_receita.notas_saida)}</dd></div>
            <div><dt>Receita lançada</dt><dd>{moeda(m.notas_vs_receita.receita_lancada)}</dd></div>
            <div className="forte">
              <dt>Diferença</dt>
              <dd>
                {moeda(m.notas_vs_receita.diferenca)}{" "}
                {Math.abs(m.notas_vs_receita.diferenca) >= 0.01 ? <Badge tom="atencao">Divergente</Badge> : <Badge tom="bom">Confere</Badge>}
              </dd>
            </div>
          </dl>
          {!ehCliente && m.notas_vs_receita.notas_saida > 0 && <Link className="link nao-imprimir" to="/notas">Ver nota a nota</Link>}
        </section>
      </div>

      <div className="rel-grade">
        <section className="rel-secao">
          <h3>Maiores despesas</h3>
          {m.maiores_despesas.length === 0 ? (
            <p className="suave">Nenhuma despesa no mês.</p>
          ) : (
            <table className="tabela">
              <thead>
                <tr>
                  <th>Categoria</th>
                  <th className="num">Valor</th>
                  <th className="num">Variação</th>
                </tr>
              </thead>
              <tbody>
                {m.maiores_despesas.map((d, i) => (
                  <tr key={i}>
                    <td>{d.categoria}</td>
                    <td className="num">{moeda(d.valor)}</td>
                    <td className="num"><Variacao v={d.variacao_pct} bomQuandoSobe={false} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </section>

        <section className="rel-secao">
          <h3>Concentração de receita</h3>
          {m.concentracao_receita.length === 0 ? (
            <p className="suave">Sem receita identificada por cliente.</p>
          ) : (
            <table className="tabela">
              <thead>
                <tr>
                  <th>Cliente</th>
                  <th className="num">Valor</th>
                  <th className="num">Participação</th>
                </tr>
              </thead>
              <tbody>
                {m.concentracao_receita.map((c, i) => (
                  <tr key={i}>
                    <td>{c.contraparte}</td>
                    <td className="num">{moeda(c.valor)}</td>
                    <td className="num">
                      <span className="barra-part" aria-hidden="true">
                        <span style={{ width: `${Math.min(100, Math.max(0, c.participacao * 100))}%` }} />
                      </span>
                      {pct(c.participacao)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </section>
      </div>

      {!editando && e.destaques.length > 0 && (
        <section className="rel-secao">
          <h3>Destaques</h3>
          <ul className="destaques">
            {e.destaques.map((d, i) => (
              <li key={i}>
                <strong>{d.titulo}</strong>
                <p>{d.explicacao}</p>
              </li>
            ))}
          </ul>
        </section>
      )}

      {!editando && <div className="rel-grade">
        {e.perguntas_para_o_cliente.length > 0 && (
          <section className="rel-secao">
            <h3>Perguntas para o cliente</h3>
            <ol className="lista">
              {e.perguntas_para_o_cliente.map((p, i) => <li key={i}>{p}</li>)}
            </ol>
          </section>
        )}
        {e.pendencias.length > 0 && (
          <section className="rel-secao">
            <h3>Pendências</h3>
            <ul className="lista">
              {e.pendencias.map((p, i) => <li key={i}>{p}</li>)}
            </ul>
          </section>
        )}
      </div>}

      <section className="rel-secao rel-qualidade">
        <h3>Qualidade dos dados</h3>
        <p className="suave">
          {inteiro(m.qualidade.sem_categoria)} sem categoria · {qtd(m.qualidade.movimentos_nao_conciliados, "movimento não conciliado", "movimentos não conciliados")} ·{" "}
          {qtd(m.qualidade.duplicidades_suspeitas, "duplicidade suspeita", "duplicidades suspeitas")}
        </p>
      </section>
      {!ehCliente && <HistoricoEdicoes key={`${f.id}-${versaoHist}`} cliente={cliente.id} competencia={f.competencia} />}
    </article>
  );
}

type Exp = TFechamento["explicacao"];

/** Edita o texto do rascunho. Os números continuam os do motor; os citados no texto são conferidos de novo ao salvar. */
function EditorExplicacao({ f, cliente, aoCancelar, aoSalvar }: { f: TFechamento; cliente: Cliente; aoCancelar: () => void; aoSalvar: (f: TFechamento) => void }) {
  const [e, setE] = useState<Exp>(() => structuredClone(f.explicacao));
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);

  async function salvar() {
    setSalvando(true);
    setErro(null);
    try {
      aoSalvar(await api.editarExplicacao(cliente.id, f.competencia, e));
    } catch (err) {
      setErro(textoErro(err));
      setSalvando(false);
    }
  }
  const lista = (k: "perguntas_para_o_cliente" | "pendencias", rotulo: string) => (
    <fieldset className="editor-explicacao">
      <legend><strong>{rotulo}</strong></legend>
      {e[k].map((t, i) => (
        <div key={i} className="editor-item"><div className="linha">
          <input value={t} onChange={(ev) => setE({ ...e, [k]: e[k].map((x, j) => (j === i ? ev.target.value : x)) })} />
          <button type="button" className="btn btn-sec btn-sm" onClick={() => setE({ ...e, [k]: e[k].filter((_, j) => j !== i) })}>Remover</button>
        </div></div>
      ))}
      <button type="button" className="btn btn-sec btn-sm" onClick={() => setE({ ...e, [k]: [...e[k], ""] })}>Adicionar</button>
    </fieldset>
  );

  return (
    <section className="rel-secao editor-explicacao nao-imprimir">
      <h3>Editar texto do fechamento</h3>
      <p className="suave">Ajuste a redação antes de revisar. Os números da DRE, do caixa e dos vencidos não mudam; os valores citados no texto passam pela mesma conferência contra o motor. Cada edição fica no histórico.</p>
      <label className="campo"><span>Resumo executivo</span>
        <textarea rows={6} value={e.resumo_executivo} onChange={(ev) => setE({ ...e, resumo_executivo: ev.target.value })} />
      </label>
      <fieldset className="editor-explicacao">
        <legend><strong>Alertas</strong></legend>
        {e.alertas.map((a, i) => (
          <div key={i} className="editor-item">
            <div className="linha">
              <input value={a.titulo} placeholder="Título" onChange={(ev) => setE({ ...e, alertas: e.alertas.map((x, j) => (j === i ? { ...x, titulo: ev.target.value } : x)) })} />
              <select value={a.severidade} onChange={(ev) => setE({ ...e, alertas: e.alertas.map((x, j) => (j === i ? { ...x, severidade: ev.target.value as typeof a.severidade } : x)) })}>
                <option value="alta">Alta</option><option value="media">Média</option><option value="baixa">Baixa</option>
              </select>
              <button type="button" className="btn btn-sec btn-sm" onClick={() => setE({ ...e, alertas: e.alertas.filter((_, j) => j !== i) })}>Remover</button>
            </div>
            <textarea rows={2} value={a.detalhe} placeholder="Detalhe" onChange={(ev) => setE({ ...e, alertas: e.alertas.map((x, j) => (j === i ? { ...x, detalhe: ev.target.value } : x)) })} />
            <input value={a.acao_sugerida} placeholder="Ação sugerida" onChange={(ev) => setE({ ...e, alertas: e.alertas.map((x, j) => (j === i ? { ...x, acao_sugerida: ev.target.value } : x)) })} />
          </div>
        ))}
      </fieldset>
      <fieldset className="editor-explicacao">
        <legend><strong>Destaques</strong></legend>
        {e.destaques.map((d, i) => (
          <div key={i} className="editor-item">
            <div className="linha">
              <input value={d.titulo} onChange={(ev) => setE({ ...e, destaques: e.destaques.map((x, j) => (j === i ? { ...x, titulo: ev.target.value } : x)) })} />
              <button type="button" className="btn btn-sec btn-sm" onClick={() => setE({ ...e, destaques: e.destaques.filter((_, j) => j !== i) })}>Remover</button>
            </div>
            <textarea rows={2} value={d.explicacao} onChange={(ev) => setE({ ...e, destaques: e.destaques.map((x, j) => (j === i ? { ...x, explicacao: ev.target.value } : x)) })} />
          </div>
        ))}
      </fieldset>
      {lista("perguntas_para_o_cliente", "Perguntas para o cliente")}
      {lista("pendencias", "Pendências")}
      {erro && <CaixaErro mensagem={erro} />}
      <div className="acoes-linha">
        <button type="button" className="btn btn-sec" onClick={aoCancelar} disabled={salvando}>Cancelar</button>
        <button type="button" className="btn btn-pri" onClick={salvar} disabled={salvando}>{salvando ? <Spinner rotulo="Salvando…" /> : "Salvar texto"}</button>
      </div>
    </section>
  );
}

function HistoricoEdicoes({ cliente, competencia: comp }: { cliente: number; competencia: string }) {
  const h = useAssincrono(() => api.edicoes(cliente, comp), [cliente, comp]);
  if (!h.dados || h.dados.length === 0) return null;
  return (
    <section className="rel-secao nao-imprimir">
      <h3>Histórico de edições do texto</h3>
      <ol className="historico-edicoes">
        {h.dados.map((ed) => (
          <li key={ed.id}>
            <strong>{ed.usuario_nome}</strong> em {dataHora(ed.editado_em)}
            {ed.verificacao && ed.verificacao.nao_verificados.length > 0 && <> · <Badge tom="critico">{qtd(ed.verificacao.nao_verificados.length, "número sem origem", "números sem origem")}</Badge></>}
            {ed.explicacao_antes.resumo_executivo !== ed.explicacao_depois.resumo_executivo && (
              <details><summary className="suave">Resumo executivo alterado</summary>
                <p><del>{ed.explicacao_antes.resumo_executivo}</del></p>
                <p><ins>{ed.explicacao_depois.resumo_executivo}</ins></p>
              </details>
            )}
          </li>
        ))}
      </ol>
    </section>
  );
}

export function Fechamento() {
  const { cliente, selecao } = useEstado();
  const id = cliente?.id ?? null;
  const lista = useAssincrono(id !== null ? () => api.fechamentos(id) : null, [id]);
  const [params] = useSearchParams();
  const pedida = params.get("competencia");
  const [comp, setComp] = useState(pedida ?? competenciaAnterior());
  const [selId, setSelId] = useState<number | null>(null);
  const [gerando, setGerando] = useState(false);
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const [erroGerar, setErroGerar] = useState<string | null>(null);

  useEffect(() => {
    setSelId(null);
    setErroGerar(null);
  }, [id]);

  if (selecao === "todos") return <PrecisaCliente titulo="Fechamento" />;
  if (!cliente) return null;

  const fechamentos = lista.dados ?? [];
  const atual = fechamentos.find((f) => f.id === selId) ?? (pedida ? fechamentos.find((f) => f.competencia === pedida) : undefined) ?? fechamentos[0] ?? null;

  async function gerar() {
    if (id === null) return;
    setGerando(true);
    setErroGerar(null);
    try {
      const f = await api.gerarFechamento(id, comp);
      lista.definir((l) => [f, ...(l ?? []).filter((x) => x.id !== f.id)]);
      setSelId(f.id);
    } catch (e) {
      setErroGerar(textoErro(e));
    } finally {
      setGerando(false);
    }
  }

  return (
    <div className="pagina">
      <header className="pagina-cab nao-imprimir">
        <div>
          <h1>Fechamento mensal</h1>
          <p className="suave">{cliente.nome} · números calculados na base e explicados pela IA</p>
        </div>
        <div className="acoes-linha">
          <SeletorCompetencia valor={comp} aoMudar={setComp} />
          {!ehCliente && (
            <button type="button" className="btn btn-pri" onClick={gerar} disabled={gerando}>
              {gerando ? <Spinner rotulo="Gerando…" /> : <><Icone nome="assistente" tamanho={15} /> Gerar fechamento</>}
            </button>
          )}
        </div>
      </header>

      {erroGerar && <div className="nao-imprimir"><CaixaErro mensagem={erroGerar} /></div>}
      {gerando && (
        <div className="aviso-gerando nao-imprimir" role="status">
          <Spinner /> Calculando DRE, caixa e vencidos de {competencia(comp)} e escrevendo a explicação… pode levar alguns segundos.
        </div>
      )}

      <div className="fech-layout">
        <aside className="fech-lista nao-imprimir" aria-label="Fechamentos anteriores">
          <h2>Anteriores</h2>
          {lista.carregando && !lista.dados && (
            <>
              <Skeleton altura={38} />
              <Skeleton altura={38} />
              <Skeleton altura={38} />
            </>
          )}
          {lista.erro && <CaixaErro mensagem={lista.erro} aoTentar={lista.recarregar} />}
          {lista.dados && fechamentos.length === 0 && (
            <p className="suave">{ehCliente ? "Nenhum fechamento revisado pelo escritório ainda." : "Nenhum fechamento gerado ainda."}</p>
          )}
          <ul>
            {fechamentos.map((f) => (
              <li key={f.id}>
                <button type="button" className={`fech-item${atual?.id === f.id ? " ativo" : ""}`} onClick={() => setSelId(f.id)}>
                  <span>{competencia(f.competencia)}</span>
                  <small>
                    {f.status === "revisado" ? "Revisado" : "Rascunho"} · {rotuloModelo(f.gerado_por)} · {dataHora(f.gerado_em)}
                  </small>
                </button>
              </li>
            ))}
          </ul>
        </aside>

        <div className="fech-conteudo">
          {atual ? (
            <Relatorio
              f={atual}
              cliente={cliente}
              aoAtualizar={(n) => lista.definir((l) => (l ?? []).map((x) => (x.id === n.id ? n : x)))}
            />
          ) : (
            !lista.carregando &&
            !lista.erro && (
              ehCliente ? (
                <Vazio titulo="Ainda não há fechamento revisado" icone="fechamento">
                  <p>O escritório publica aqui cada fechamento mensal depois de revisar os números.</p>
                </Vazio>
              ) : (
                <Vazio titulo="Gere o primeiro fechamento" icone="fechamento">
                  <p>Escolha a competência e clique em “Gerar fechamento”. A IA explica o mês em linguagem simples, aponta alertas e sugere perguntas para o cliente.</p>
                </Vazio>
              )
            )
          )}
        </div>
      </div>
    </div>
  );
}
