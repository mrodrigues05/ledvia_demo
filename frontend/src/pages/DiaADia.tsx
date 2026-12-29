import { useState, type KeyboardEvent, type ReactNode } from "react";
import { api, type ContaDiaria, type PeriodoDiario, type ResultadoDiario, type TipoPeriodo } from "../api";
import { useAcesso } from "../components/Acesso";
import { ItensDeAviso, NotaDosAvisos } from "../components/AvisosDoMes";
import { Icone } from "../components/Icone";
import { AvisoPrevia } from "../components/MesAprovado";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, Modal, SeletorCompetencia, Skeleton } from "../components/ui";
import { useEstado } from "../estado";
import { competencia, competenciaLonga, diaMes, marcasEixo, moeda, moedaComSinal, qtd } from "../format";
import { useAssincrono } from "../hooks";

const PERIODOS: [TipoPeriodo, string][] = [["dia", "Dia"], ["semana", "Semana"], ["quinzena", "Quinzena"], ["mes", "Mês"]];
const ESTADO: Record<PeriodoDiario["estado"], string> = { com_dado: "Com dado", sem_lancamento: "Sem lançamento", parcial: "Parte prevista", previsto: "Previsto" };
/** As palavras do dono para os rótulos do motor. */
const DO_DONO: Record<string, string> = { "Receita prevista do mês": "Vendas previstas para o mês", "Custo variável": "Custo das vendas", "Custo fixo": "Gastos fixos", "Fora do padrão": "Gastos fora do padrão" };
const compacto = new Intl.NumberFormat("pt-BR", { notation: "compact", maximumFractionDigits: 1 });

type Conta = Pick<ContaDiaria, "titulo" | "passos" | "premissas"> & { valor: string; partes?: ContaDiaria[] };
type VerConta = (c: Conta) => void;

function nomePeriodo(p: PeriodoDiario): string {
  return p.inicio === p.fim ? diaMes(p.inicio) : `${diaMes(p.inicio).slice(0, 2)} a ${diaMes(p.fim)}`;
}
function Passos({ passos, premissas }: Pick<Conta, "passos" | "premissas">) {
  return (
    <>
      <ol className="bm-passos">{passos.map((p, i) => <li key={i}>{p}</li>)}</ol>
      {premissas.map((p, i) => <p key={i} className="suave dia-premissa">{p}</p>)}
    </>
  );
}

function Numero({ rotulo, valor, negativo, principal, children, aoVer }: { rotulo: string; valor: string; negativo?: boolean; principal?: boolean; children?: ReactNode; aoVer?: () => void }) {
  return (
    <div className="tile">
      <span className="tile-rotulo">{rotulo}</span>
      <span className={`tile-valor${principal ? " dia-principal" : ""}${negativo ? " negativo" : ""}`}>{valor}</span>
      {children && <span className="tile-delta">{children}</span>}
      {aoVer && <button type="button" className="link tile-conta" aria-label={`Ver a conta: ${rotulo}`} onClick={aoVer}>Ver a conta</button>}
    </div>
  );
}

/** Onde o mês está, onde deve terminar e quando se paga. */
function Numeros({ r, dono, ver }: { r: ResultadoDiario; dono: boolean; ver: VerConta }) {
  const conta = (chave: string) => r.contas.find((c) => c.chave === chave);
  const ate = r.dado_ate ? diaMes(r.dado_ate) : null;
  const completo = r.situacao === "completo";
  // para o dono, "lucro" ou "prejuízo" em palavra; para o contador, o sinal
  const nome = (v: number) => (dono ? (v < 0 ? "prejuízo de" : "lucro de") : "resultado de");
  const valor = (v: number) => moeda(dono ? Math.abs(v) : v);
  const abrir = (chave: string, extra: string[] = [], partes?: ContaDiaria[]) => {
    const c = conta(chave);
    return c && (() => ver({ titulo: c.titulo, valor: moeda(c.valor), passos: [...c.passos, ...extra], premissas: c.premissas, partes }));
  };
  const partes = r.contas.filter((c) => c.chave !== "acumulado" && c.chave !== "resultado");
  const fontes = r.fontes.filter((f) => f.ate).map((f) => `${f.nome}: dado até ${diaMes(f.ate)}.`);
  const p = r.projecao;
  const e = r.equilibrio;
  const verEquilibrio = e.passos.length > 0 ? () => ver({ titulo: "Quando o mês se paga", valor: e.data ? diaMes(e.data) : "não se paga", passos: e.passos, premissas: [e.texto] }) : undefined;
  return (
    <div className="tiles dia-numeros">
      {completo ? (
        <Numero principal rotulo={`O mês terminou com ${nome(r.total.resultado)}`} valor={valor(r.total.resultado)} negativo={r.total.resultado < 0} aoVer={abrir("acumulado", fontes, partes)}>
          {ate && `último lançamento em ${ate}`}
        </Numero>
      ) : ate ? (
        <Numero principal rotulo={`Até ${ate}, ${nome(r.acumulado_ate_o_dado)}`} valor={valor(r.acumulado_ate_o_dado)} negativo={r.acumulado_ate_o_dado < 0} aoVer={abrir("acumulado", fontes)}>
          {ate} é o último dia com dado. {dono ? "Aluguel, salários e outros gastos fixos entram um pouco por dia." : "Custo fixo repartido por dia."}
        </Numero>
      ) : (
        <Numero principal rotulo="Até agora" valor="Sem lançamentos">Ainda não chegou dado deste mês.</Numero>
      )}
      {!completo && (p ? (
        <Numero rotulo={`Deve terminar com ${nome(p.resultado)}`} valor={valor(p.resultado)} negativo={p.resultado < 0} aoVer={abrir("resultado", [], partes)}>
          {p.minimo !== null && p.maximo !== null
            ? `Entre ${moeda(p.minimo)} e ${moeda(p.maximo)}. Testamos esta conta em ${qtd(p.testes.length, "mês anterior", "meses anteriores")}: em metade deles, errou até ${moeda(p.erro_mediano)}.`
            : `Sem faixa. ${p.sem_faixa ?? ""}`}
        </Numero>
      ) : (
        <Numero rotulo="Onde deve terminar" valor="Sem previsão">{r.sem_projecao}</Numero>
      ))}
      {e.estado === "ja_se_pagou" && (
        <Numero rotulo="O mês se pagou em" valor={diaMes(e.data)} aoVer={verEquilibrio}>As vendas cobriram {moeda(e.a_cobrir)} de gastos fixos e fora do padrão.</Numero>
      )}
      {e.estado === "previsto" && (
        <Numero rotulo="O mês deve se pagar em" valor={diaMes(e.data)} aoVer={verEquilibrio}>Falta vender {moeda(e.falta_vender)}. Aqui contam os gastos fixos e fora do padrão do mês inteiro ({moeda(e.a_cobrir)}), não só a parte até {ate}.</Numero>
      )}
      {e.estado === "nao_se_paga" && (
        <Numero rotulo="Quando o mês se paga" valor={completo ? "Não se pagou" : "Não se paga neste ritmo"} aoVer={verEquilibrio}>
          {e.falta_vender === null ? e.texto : `${completo ? "Faltou" : "Falta"} vender ${moeda(e.falta_vender)}.`}
        </Numero>
      )}
      {e.estado === "sem_base" && <Numero rotulo="Quando o mês se paga" valor="Sem base">{e.texto}</Numero>}
    </div>
  );
}

function Mudanca({ r, dono }: { r: ResultadoDiario; dono: boolean }) {
  const m = r.mudanca;
  if (!m) return null;
  return (
    <Cartao titulo={`O que mudou de ${diaMes(m.data_anterior)} para ${diaMes(m.data)}`}>
      <p>
        {m.variacao === 0
          ? `A previsão do mês continua em ${moeda(m.projecao)}.`
          : `A previsão do mês ${m.variacao > 0 ? "subiu" : "caiu"} ${moeda(Math.abs(m.variacao))}: foi de ${moeda(m.projecao_anterior)} para ${moeda(m.projecao)}.`}
      </p>
      <div className="dia-duas">
        {m.causas.length > 0 && (
          <div>
            <h3>Por que mudou</h3>
            <dl className="lista-def">
              {m.causas.map((c) => <div key={c.rotulo}><dt>{(dono && DO_DONO[c.rotulo]) || c.rotulo}</dt><dd>{moedaComSinal(c.efeito)}</dd></div>)}
              <div className="forte"><dt>Mudança na previsão</dt><dd>{moedaComSinal(m.variacao)}</dd></div>
            </dl>
          </div>
        )}
        <div>
          <h3>Maiores lançamentos de {diaMes(m.data)}</h3>
          {m.lancamentos.length === 0 ? <p className="suave">Nenhum lançamento neste dia.</p> : (
            <dl className="lista-def">
              {m.lancamentos.map((l, i) => <div key={i}><dt>{l.descricao}</dt><dd>{moedaComSinal(l.tipo === "receita" ? l.valor : -l.valor)}</dd></div>)}
            </dl>
          )}
        </div>
      </div>
    </Cartao>
  );
}

/** O resultado acumulado no fim de cada período. A situação aparece no preenchimento da coluna, não só na cor. */
function Grafico({ r }: { r: ResultadoDiario }) {
  const ps = r.periodos;
  const [sel, setSel] = useState<number | null>(null);
  const ultimoComDado = ps.reduce((a, p, i) => (p.estado === "previsto" ? a : i), -1);
  const i = Math.min(sel ?? (ultimoComDado < 0 ? ps.length : ultimoComDado), ps.length - 1);
  const atual = ps[i];
  const faixa = r.projecao?.minimo != null && r.projecao.maximo != null ? { min: r.projecao.minimo, max: r.projecao.maximo } : null;
  const marcas = marcasEixo([0, ...ps.map((p) => p.acumulado), ...(faixa ? [faixa.min, faixa.max] : [])]);
  const [base, topo] = [marcas[0], marcas[marcas.length - 1]];
  const y = (v: number) => ((v - base) / (topo - base)) * 100;
  const presentes = (Object.keys(ESTADO) as PeriodoDiario["estado"][]).filter((e) => ps.some((p) => p.estado === e));
  const mostraRotulo = (k: number) => ps.length <= 6 || k === 0 || (k + 1) % 5 === 0;
  const dia = (iso: string) => Number(iso.slice(8, 10));
  function tecla(ev: KeyboardEvent) {
    const passo = ev.key === "ArrowRight" ? 1 : ev.key === "ArrowLeft" ? -1 : 0;
    if (!passo) return;
    ev.preventDefault();
    setSel(Math.max(0, Math.min(ps.length - 1, i + passo)));
  }
  return (
    <figure className="dia-grafico">
      <p className="dia-leitura" aria-live="polite">
        <strong>{moeda(atual.acumulado)}</strong> acumulados até {diaMes(atual.fim)} · {atual.inicio === atual.fim ? "no dia" : `de ${nomePeriodo(atual)}`}: {moedaComSinal(atual.resultado)} · {ESTADO[atual.estado].toLowerCase()}
      </p>
      <div className="dia-area" tabIndex={0} role="group" aria-label="Resultado acumulado no mês. Use as setas para passar pelos períodos; a tabela abaixo tem os mesmos valores." onKeyDown={tecla} onPointerLeave={(ev) => ev.pointerType === "mouse" && setSel(null)}>
        <div className="dia-eixo" aria-hidden="true">
          {marcas.map((m) => <span key={m} style={{ bottom: `${y(m)}%` }}>{compacto.format(m)}</span>)}
        </div>
        <div className="dia-plano" aria-hidden="true">
          {marcas.map((m) => <i key={m} className={`dia-fio${m === 0 ? " zero" : ""}`} style={{ bottom: `${y(m)}%` }} />)}
          {ps.map((p, k) => (
            <div key={p.inicio} className={`dia-coluna${k === i ? " atual" : ""}`} onPointerEnter={() => setSel(k)} onPointerDown={() => setSel(k)}>
              <b className={`dia-${p.estado}`} style={{ bottom: `${y(Math.min(0, p.acumulado))}%`, height: `${Math.abs(y(p.acumulado) - y(0))}%` }} />
              {faixa && k === ps.length - 1 && <i className="dia-faixa" style={{ bottom: `${y(faixa.min)}%`, height: `${y(faixa.max) - y(faixa.min)}%` }} />}
              {mostraRotulo(k) && <span>{p.inicio === p.fim ? dia(p.inicio) : `${dia(p.inicio)} a ${dia(p.fim)}`}</span>}
            </div>
          ))}
        </div>
      </div>
      <figcaption className="fpa-legenda">
        {presentes.map((e) => <span key={e}><i className={`dia-${e}`} /> {ESTADO[e]}</span>)}
        {faixa && <span><i className="lg-faixa" /> Faixa do fim do mês</span>}
      </figcaption>
    </figure>
  );
}

function Tabela({ r, dono, ver }: { r: ResultadoDiario; dono: boolean; ver: VerConta }) {
  const [previstos, setPrevistos] = useState(false);
  // por dia, os previstos são muitas linhas quase iguais: ficam a um toque
  const escondidos = r.periodo === "dia" && !previstos && r.dado_ate ? r.periodos.filter((p) => p.estado === "previsto").length : 0;
  const linhas = escondidos ? r.periodos.filter((p) => p.estado !== "previsto") : r.periodos;
  const t = r.total;
  const num = (v: number, largo?: boolean) => <td className={`num${largo ? " so-largo" : ""}${v < 0 ? " negativo" : ""}`}>{moeda(v)}</td>;
  return (
    <>
      <div className="tabela-rolagem">
        <table className="tabela dia-tabela">
          <thead>
            <tr>
              <th>Período</th>
              <th>Situação</th>
              <th className="num so-largo">{dono ? "Vendas e outras receitas" : "Receita"}</th>
              <th className="num so-largo">{dono ? "Custo das vendas" : "Custo variável"}</th>
              <th className="num so-largo">Imposto</th>
              <th className="num so-largo">{dono ? "Gastos fixos" : "Custo fixo"}</th>
              <th className="num so-largo">Fora do padrão</th>
              <th className="num">Resultado</th>
              <th className="num">Acumulado</th>
            </tr>
          </thead>
          <tbody>
            {linhas.map((p) => (
              <tr key={p.inicio}>
                <td className="dia-periodo">{nomePeriodo(p)}</td>
                <td><span className="dia-situacao"><i className={`dia-${p.estado}`} aria-hidden="true" />{ESTADO[p.estado]}</span></td>
                {num(p.receita, true)}
                {num(p.custo_variavel, true)}
                {num(p.imposto, true)}
                {num(p.custo_fixo, true)}
                {num(p.fora_do_padrao, true)}
                <td className="num">
                  <button type="button" className="valor-recibo" aria-label={`Ver a conta de ${nomePeriodo(p)}: ${moeda(p.resultado)}`}
                    onClick={() => ver({ titulo: `Resultado de ${nomePeriodo(p)}`, valor: moeda(p.resultado), passos: p.passos, premissas: [] })}>
                    {moeda(p.resultado)}
                  </button>
                </td>
                {num(p.acumulado)}
              </tr>
            ))}
          </tbody>
          <tfoot>
            <tr>
              <th scope="row" colSpan={2}>{r.situacao === "completo" ? "Mês" : r.projecao ? "Mês, com o previsto" : "Até o último dia com dado"}</th>
              {num(t.receita, true)}
              {num(t.custo_variavel, true)}
              {num(t.imposto, true)}
              {num(t.custo_fixo, true)}
              {num(t.fora_do_padrao, true)}
              {num(t.resultado)}
              {num(t.resultado)}
            </tr>
          </tfoot>
        </table>
      </div>
      <p className="dia-pe suave">
        <span>Toque num resultado para ver a conta.</span>
        {(escondidos > 0 || previstos) && r.periodo === "dia" && (
          <button type="button" className="link" onClick={() => setPrevistos(!previstos)}>{previstos ? "Esconder os dias previstos" : `Mostrar ${qtd(escondidos, "dia previsto", "dias previstos")}`}</button>
        )}
      </p>
    </>
  );
}

function ForaDoPadrao({ r, ver }: { r: ResultadoDiario; ver: VerConta }) {
  const total = r.contas.find((c) => c.chave === "fora_do_padrao");
  // sem histórico não dá para saber: o motivo já está nos avisos
  if (r.sem_projecao) return null;
  return (
    <Cartao
      titulo="Gastos fora do padrão"
      acao={total && r.fora_do_padrao.length > 0 && <button type="button" className="link" aria-label="Ver a conta dos gastos fora do padrão" onClick={() => ver({ ...total, valor: moeda(total.valor) })}>Ver a conta de {moeda(total.valor)}</button>}
    >
      {r.fora_do_padrao.length === 0 ? <p className="suave">Nenhum neste mês{r.dado_ate && r.situacao !== "completo" ? `, até ${diaMes(r.dado_ate)}` : ""}.</p> : (
        <ul className="meu-lista">
          {r.fora_do_padrao.map((f, i) => (
            <li key={i}><div><span><strong>{f.conta}</strong><small>{diaMes(f.data)}. {f.motivo}</small></span><span className="num">{moeda(f.valor)}</span></div></li>
          ))}
        </ul>
      )}
    </Cartao>
  );
}

function Tela({ id, dono }: { id: number; dono: boolean }) {
  const [comp, setComp] = useState("");
  const [periodo, setPeriodo] = useState<TipoPeriodo>("dia");
  const [conta, setConta] = useState<Conta | null>(null);
  const porDia = useAssincrono(() => api.resultadoPorDia(id, "dia", comp || undefined), [id, comp]);
  const r = porDia.erro ? null : porDia.dados;
  const mes = r?.competencia ?? "";
  const outro = useAssincrono(mes && periodo !== "dia" ? () => api.resultadoPorDia(id, periodo, mes) : null, [id, mes, periodo]);
  const agrupado = periodo === "dia" ? r : outro.dados?.competencia === mes ? outro.dados : null;
  const longo = competenciaLonga(mes);
  // só o escritório vê, e só no mês em curso
  const buscados = useAssincrono(dono ? null : () => api.avisosDoMes(id), [id, dono]);
  const avisos = buscados.dados?.competencia === mes ? buscados.dados : null;
  return (
    <div className="pagina pagina-analise">
      <header className="pagina-cab">
        <h1 className="dia-titulo">Dia a dia{mes && ` · ${competencia(mes)}`} {r?.previa && <Badge tom="atencao">prévia</Badge>}</h1>
        <SeletorCompetencia valor={comp || mes} aoMudar={setComp} />
      </header>
      {porDia.erro && <CaixaErro mensagem={porDia.erro} aoTentar={porDia.recarregar} />}
      {!r && !porDia.erro && <><Skeleton altura={90} /><Skeleton altura={260} /></>}
      {r && (
        <div className={`pilha${porDia.carregando ? " atualizando" : ""}`}>
          {r.previa && dono && <AvisoPrevia comp={mes} />}
          {(r.situacao === "faltam_dados" || r.avisos.length > 0 || !!avisos?.avisos.length) && (
            <ul className="dia-avisos">
              {[...(r.situacao === "faltam_dados" ? [`${longo[0].toUpperCase()}${longo.slice(1)} já terminou, mas ${r.dado_ate ? `o dado para em ${diaMes(r.dado_ate)}` : "nenhum dado chegou"}. O resto ainda é previsão.`] : []), ...r.avisos].map((a, i) => (
                <li key={i}><Icone nome="alerta" tamanho={16} titulo="Atenção" /><span>{a}</span></li>
              ))}
              {avisos && <ItensDeAviso a={avisos} />}
            </ul>
          )}
          {avisos && <NotaDosAvisos a={avisos} />}
          {buscados.erro && <p className="suave">Os avisos do mês não carregaram. <button type="button" className="link" onClick={buscados.recarregar}>Tentar de novo</button></p>}
          <Numeros r={r} dono={dono} ver={setConta} />
          <Mudanca r={r} dono={dono} />
          <Cartao
            titulo="Resultado acumulado no mês"
            acao={
              <div className="segmentado" role="group" aria-label="Agrupar por">
                {PERIODOS.map(([p, rotulo]) => (
                  <button key={p} type="button" className={periodo === p ? "ativo" : ""} aria-pressed={periodo === p} onClick={() => setPeriodo(p)}>{rotulo}</button>
                ))}
              </div>
            }
          >
            {periodo !== "dia" && outro.erro ? <CaixaErro mensagem={outro.erro} aoTentar={outro.recarregar} /> : !agrupado ? <Skeleton altura={260} /> : (
              <div className={agrupado.periodo !== periodo ? "atualizando" : undefined}>
                {agrupado.periodos.length > 1 && <Grafico key={agrupado.periodo + mes} r={agrupado} />}
                <Tabela r={agrupado} dono={dono} ver={setConta} />
              </div>
            )}
          </Cartao>
          <ForaDoPadrao r={r} ver={setConta} />
        </div>
      )}
      {conta && (
        <Modal titulo={conta.titulo} aoFechar={() => setConta(null)}>
          <p className="tile-valor dia-principal">{conta.valor}</p>
          {r?.previa && <p className="suave">Prévia: pode mudar até o contador aprovar o mês.</p>}
          <Passos {...conta} />
          {conta.partes?.map((p) => (
            <details key={p.chave} className="fpa-metodo">
              <summary>{p.titulo}: {moeda(p.valor)}</summary>
              <Passos {...p} />
            </details>
          ))}
        </Modal>
      )}
    </div>
  );
}

/** O mês visto por dia, semana, quinzena ou mês. As contas são do motor (`motor::diario`); aqui só se mostra. */
export function DiaADia() {
  const { cliente, selecao } = useEstado();
  const dono = useAcesso().usuario.papel === "cliente";
  if (selecao === "todos") return <PrecisaCliente titulo="Dia a dia" />;
  return cliente && <Tela key={cliente.id} id={cliente.id} dono={dono} />;
}
