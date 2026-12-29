import { ValorEntregue } from "../components/ValorEntregue";
// Piloto: os números que decidem continuar, ajustar ou parar. Tudo contado pelo
// servidor a partir do que já está registrado; o mês zero, os parâmetros e as
// ocorrências são as únicas entradas manuais. A capacidade (fechamentos a mais com a
// mesma equipe) e o preço por cliente fechado (teto e sobra) também vêm calculados do
// servidor, com a conta.
import { useEffect, useRef, useState, type FormEvent } from "react";
import {
  api,
  textoErro,
  type CapacidadePiloto,
  type ConfiguracaoPiloto,
  type CriterioPiloto,
  type ExtratoPiloto,
  type LinhaTaxa,
  type PainelPiloto,
  type PrecoPiloto,
  type TipoOcorrencia,
} from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competenciaLonga, data, dataHora, inteiro, moeda, numero, pct, qtd } from "../format";
import { ROTULO_ORIGEM } from "../components/agentes/RegistroIa";
import { Badge, CaixaErro, Cartao, Skeleton, Spinner, Vazio, type Tom } from "../components/ui";
import { Icone } from "../components/Icone";

const SITUACAO: Record<CriterioPiloto["situacao"], { tom: Tom; rotulo: string }> = {
  atingiu: { tom: "bom", rotulo: "Atingiu" },
  nao_atingiu: { tom: "atencao", rotulo: "Abaixo da meta" },
  sem_dados: { tom: "neutro", rotulo: "Sem dados" },
  parar: { tom: "critico", rotulo: "Parar" },
};

const VEREDITO: Record<PainelPiloto["veredito"], { tom: Tom; titulo: string; texto: string }> = {
  parar: { tom: "critico", titulo: "Parar e investigar", texto: "Um número errado chegou a um cliente. Pare o piloto e descubra a causa antes de seguir." },
  continuar: { tom: "bom", titulo: "Continuar", texto: "Todas as metas do período foram atingidas com amostra suficiente." },
  ajustar: { tom: "atencao", titulo: "Ajustar", texto: "Há metas abaixo do esperado. Decida o que muda antes do próximo ciclo." },
  medindo: { tom: "info", titulo: "Medindo", texto: "Ainda faltam dados para decidir." },
};

const ROTULO_OCORRENCIA: Record<TipoOcorrencia, string> = {
  numero_errado_ao_cliente: "Número errado chegou ao cliente",
  erro_pego_na_revisao: "Erro pego na revisão",
  outro: "Outro",
};

const ROTULO_TIPO_PROPOSTA: Record<string, string> = {
  reclassificar_conta: "Reclassificar conta",
  pedir_ao_cliente: "Pedir ao cliente",
  ignorar_duplicidade: "Ignorar duplicidade",
  gerar_fechamento: "Gerar fechamento",
  ajuste_contabil: "Ajuste do fechamento",
  agente_fechamento: "Agente de fechamento",
  chat: "Assistente",
  preparar_mes: "Preparar o mês",
  rotina: "Rotina",
};

function valorCriterio(c: CriterioPiloto): string {
  // amostra pequena: o valor parcial fica no detalhe, não em destaque
  if (c.valor === null || c.situacao === "sem_dados") return "—";
  return c.id === "numero_errado" ? inteiro(c.valor) : pct(c.valor);
}

function horas(v: number | null): string {
  if (v === null) return "—";
  return v < 1 ? `${Math.round(v * 60)} min` : `${numero(v)} h`;
}

export function Piloto() {
  const [de, setDe] = useState("");
  const [ate, setAte] = useState("");
  const p = useAssincrono(() => api.piloto(de || undefined, ate || undefined), [de, ate]);
  /** Cada clique em "Registrar o mês zero" abre o formulário lá embaixo. */
  const [abrirBase, setAbrirBase] = useState(0);
  const [baixando, setBaixando] = useState(false);
  const [erroCsv, setErroCsv] = useState<string | null>(null);

  async function exportar() {
    setBaixando(true);
    setErroCsv(null);
    try {
      await api.exportarPiloto(de || undefined, ate || undefined);
    } catch (e) {
      setErroCsv(textoErro(e));
    } finally {
      setBaixando(false);
    }
  }

  const d = p.dados;
  return (
    <div className="pagina acab">
      <header className="pagina-cab">
        <div>
          <h1>Resultados</h1>
          <p className="suave">O que decide continuar, ajustar ou parar. Tudo contado pelo sistema, nada estimado pela IA.</p>
        </div>
        <div className="acoes-linha piloto-periodo">
          <label className="campo">
            <span>De</span>
            <input type="date" value={de || d?.periodo.de || ""} onChange={(e) => setDe(e.target.value)} />
          </label>
          <label className="campo">
            <span>Até</span>
            <input type="date" value={ate || d?.periodo.ate || ""} onChange={(e) => setAte(e.target.value)} />
          </label>
          <button type="button" className="btn btn-sec btn-sm" onClick={exportar} disabled={baixando || !d}>
            {baixando ? <Spinner rotulo="Gerando…" /> : "Exportar CSV"}
          </button>
        </div>
      </header>
      {erroCsv && <CaixaErro mensagem={erroCsv} />}
      {p.erro && <CaixaErro mensagem={p.erro} aoTentar={p.recarregar} />}
      {p.carregando && !d && <Skeleton altura={240} />}
      {d && (
        <>
          <Veredito d={d} aoRegistrar={() => setAbrirBase((n) => n + 1)} />
          <div className="piloto-criterios">
            {d.criterios.filter((c) => !c.interno).map((c) => (
              <div key={c.id} className={`piloto-criterio piloto-${SITUACAO[c.situacao].tom}`}>
                <div className="piloto-criterio-cab">
                  <span className="tile-rotulo">{c.nome}</span>
                  <Badge tom={SITUACAO[c.situacao].tom}>{SITUACAO[c.situacao].rotulo}</Badge>
                </div>
                <span className="tile-valor">{valorCriterio(c)}</span>
                <span className="suave">Meta: {c.meta}</span>
                {c.detalhe && <span className="suave">{c.detalhe}</span>}
              </div>
            ))}
          </div>
          <Capacidade c={d.capacidade} minimo={d.minimo_amostras} />
          <Preco p={d.preco} minimo={d.minimo_amostras} />
          <ValorEntregue />
          <div className="grade-2">
            <div>
              <Medidas d={d} />
              <Propostas d={d} />
              <OportunidadesPiloto d={d} />
              <Extrato e={d.extrato} preco={d.preco.preco} />
              <Clientes d={d} />
              {d.criterios.filter((c) => c.interno).map((c) => (
                <p key={c.id} className="suave piloto-interno">
                  Interno da Ledvia, fora do veredito: {c.nome}
                  {c.situacao === "sem_dados" ? "" : ` ${valorCriterio(c)}`} (meta {c.meta}){c.detalhe ? `; ${c.detalhe}` : ""}.
                </p>
              ))}
            </div>
            <div className="pilha">
              <MesZero key={abrirBase} aberto={abrirBase > 0} d={d} aoMudar={p.recarregar} />
              <Ocorrencias d={d} aoMudar={p.recarregar} />
              <Parametros c={d.configuracao} aoMudar={p.recarregar} />
            </div>
          </div>
        </>
      )}
    </div>
  );
}

function Veredito({ d, aoRegistrar }: { d: PainelPiloto; aoRegistrar: () => void }) {
  const v = VEREDITO[d.veredito];
  // quais critérios explicam o veredito
  const quais = d.criterios.filter((c) => !c.interno && c.situacao === ({ medindo: "sem_dados", ajustar: "nao_atingiu", parar: "parar", continuar: null } as const)[d.veredito]).map((c) => c.nome);
  return (
    <div className={`piloto-veredito piloto-${v.tom}`} role="status">
      <Icone nome={d.veredito === "parar" ? "alerta" : d.veredito === "continuar" ? "ok" : "info"} tamanho={20} />
      <div>
        <strong>{v.titulo}</strong>
        <p>{v.texto}</p>
        {quais.length > 0 && <p>{d.veredito === "medindo" ? "Falta medir" : "Veja"}: {quais.join("; ")}.</p>}
        <p className="suave">
          {data(d.periodo.de)} a {data(d.periodo.ate)} ({d.periodo.dias} dias). Cada critério conta a partir de {d.minimo_amostras} casos.
        </p>
      </div>
      {d.linha_de_base.minutos_por_fechamento === null && d.veredito !== "parar" && (
        <button type="button" className="btn btn-pri btn-sm" onClick={aoRegistrar}>Registrar o mês zero</button>
      )}
    </div>
  );
}

function Capacidade({ c, minimo }: { c: CapacidadePiloto; minimo: number }) {
  if (c.situacao === "sem_dados") {
    return (
      <Cartao titulo="Fechamentos a mais com a mesma equipe">
        <p className="suave">
          Aparece com o mês zero e {minimo} revisões com minutos declarados. Falta: {c.detalhe}.
        </p>
      </Cartao>
    );
  }
  const base = c.origem_fechamentos === "carteira" ? `na carteira (${inteiro(c.fechamentos_mes)} fechamentos por mês)` : `nos ${inteiro(c.fechamentos_mes)} clientes da Ledvia`;
  return (
    <section className="piloto-capacidade" aria-label="Fechamentos a mais com a mesma equipe">
      <div className="tiles piloto-cap-tiles">
        <div className="tile">
          <span className="tile-rotulo">Fechamentos a mais por mês, mesma equipe</span>
          <span className="tile-valor">{c.a_mais ? `+${inteiro(c.a_mais)}` : "0"}</span>
          <span className="tile-delta">{base}</span>
        </div>
        <div className="tile">
          <span className="tile-rotulo">Honorários que cabem por mês</span>
          <span className="tile-valor">{moeda(c.receita_mes)}</span>
          <span className="tile-delta">{c.honorario === null ? "informe o honorário médio nos parâmetros" : `${inteiro(c.a_mais)} × ${moeda(c.honorario)}`}</span>
        </div>
        <div className="tile">
          <span className="tile-rotulo">Horas livres por mês</span>
          <span className="tile-valor">{numero(c.horas_livres_mes)} h</span>
          <span className="tile-delta">de {numero(c.horas_equipe_mes)} h de equipe hoje</span>
        </div>
        <div className="tile">
          <span className="tile-rotulo">Cenário conservador</span>
          <span className="tile-valor">{c.a_mais_conservador ? `+${inteiro(c.a_mais_conservador)}` : "0"}</span>
          <span className="tile-delta">
            {c.receita_mes_conservadora === null ? `com ${numero(c.minutos_conservador)} min por fechamento` : `${moeda(c.receita_mes_conservadora)} por mês`}
          </span>
        </div>
      </div>
      {c.situacao === "sem_ganho" && <p className="suave">Sem ganho ainda: {c.detalhe}.</p>}
      <details className="piloto-cap-conta">
        <summary>Ver a conta</summary>
        <ol>
          {c.passos.map((p) => <li key={p}>{p}</li>)}
        </ol>
        <p className="suave">É capacidade: o tempo que sobra no mesmo mês, com a mesma equipe. Vira receita quando o escritório o preenche com clientes novos.</p>
      </details>
    </section>
  );
}

const AVALIACAO: Record<NonNullable<PrecoPiloto["avaliacao"]>, { tom: Tom; texto: string }> = {
  dentro: { tom: "bom", texto: "Abaixo do teto: o escritório paga menos do que poupa, mesmo no cenário conservador." },
  acima_do_conservador: { tom: "atencao", texto: "Acima do valor no cenário conservador: em 1 de cada 4 revisões o escritório poupa menos do que paga." },
  acima_da_plataforma: { tom: "atencao", texto: "Acima do que o escritório já paga por cliente às plataformas." },
  acima_do_valor: { tom: "critico", texto: "Acima do valor do tempo poupado: o escritório pagaria mais do que poupa." },
};

/** 1,25 → "1 h 15 min"; 0,5 → "30 min". */
function horasMin(h: number | null): string {
  if (h === null) return "—";
  const total = Math.round(h * 60);
  const [hh, mm] = [Math.floor(total / 60), total % 60];
  return hh === 0 ? `${mm} min` : mm === 0 ? `${hh} h` : `${hh} h ${mm} min`;
}

function Preco({ p, minimo }: { p: PrecoPiloto; minimo: number }) {
  if (p.situacao !== "calculado") {
    const horas = p.horas_poupadas ? ` Já medido: ${horasMin(p.horas_poupadas)} poupadas por cliente fechado.` : "";
    return (
      <Cartao titulo="Preço por cliente fechado">
        <p className="suave">
          {p.situacao === "sem_ganho"
            ? `Sem tempo poupado ainda: ${p.detalhe}.`
            : `Aparece com o mês zero, ${minimo} revisões com minutos declarados e o custo da hora da equipe.${horas} Falta: ${p.detalhe}.`}
        </p>
      </Cartao>
    );
  }
  const av = p.avaliacao ? AVALIACAO[p.avaliacao] : null;
  return (
    <section className="piloto-capacidade" aria-label="Preço por cliente fechado">
      <h2 className="piloto-secao">Preço por cliente fechado</h2>
      <div className="tiles piloto-preco-tiles">
        <div className="tile">
          <span className="tile-rotulo">Tempo poupado vale, por cliente fechado</span>
          <span className="tile-valor">{moeda(p.valor_cliente)}</span>
          <span className="tile-delta">{horasMin(p.horas_poupadas)} × {moeda(p.custo_hora)} por hora</span>
        </div>
        <div className="tile">
          <span className="tile-rotulo">Teto do preço</span>
          <span className="tile-valor">{moeda(p.teto)}</span>
          <span className="tile-delta">
            {p.adicional_plataforma === null ? "o valor no cenário conservador" : `menor entre ${moeda(p.valor_conservador)} (conservador) e ${moeda(p.adicional_plataforma)} das plataformas`}
          </span>
        </div>
        <div className="tile">
          <span className="tile-rotulo">Fica com o escritório, por cliente</span>
          <span className="tile-valor">{p.sobra_cliente === null ? "—" : moeda(p.sobra_cliente)}</span>
          <span className="tile-delta">{p.preco === null ? "informe o preço nos parâmetros" : `com o preço de ${moeda(p.preco)} (${pct(p.parcela ?? 0)} do valor)`}</span>
        </div>
      </div>
      {av && (
        <p className={`piloto-preco-aviso piloto-${av.tom}`}>
          <Badge tom={av.tom}>{av.tom === "bom" ? "Dentro" : "Acima"}</Badge> {av.texto}
        </p>
      )}
      <details className="piloto-cap-conta">
        <summary>Ver a conta</summary>
        <ol>
          {p.passos.map((t) => <li key={t}>{t}</li>)}
        </ol>
        <p className="suave">O valor é o custo do tempo da equipe que a Ledvia poupa; o escritório só paga pelo cliente cujo fechamento foi revisado na Ledvia no mês.</p>
      </details>
    </section>
  );
}

function Extrato({ e, preco }: { e: ExtratoPiloto[]; preco: number | null }) {
  return (
    <details className="recolhe">
      <summary><h2>Clientes fechados no período</h2> <span className="suave">{e.length === 0 ? "nenhum" : e.map((c) => `${competenciaLonga(c.competencia)}: ${qtd(c.fechados.length, "cliente", "clientes")}${c.total !== null ? `, ${moeda(c.total)}` : ""}`).join(" · ")}</span></summary>
      <p className="suave">Só os clientes com o mês revisado na Ledvia. É a lista da cobrança por cliente fechado; no piloto, não há cobrança.</p>
      {e.length === 0 && <Vazio titulo="Nenhum fechamento revisado no período." icone="fechamento" />}
      {e.map((c) => (
        <div key={c.competencia} className="piloto-extrato">
          <div className="piloto-extrato-cab">
            <strong>{competenciaLonga(c.competencia)}</strong>
            <span>
              {inteiro(c.fechados.length)} {c.fechados.length === 1 ? "cliente fechado" : "clientes fechados"}
              {c.total !== null && preco !== null && ` × ${moeda(preco)} = ${moeda(c.total)}`}
            </span>
          </div>
          <ul className="piloto-lista">
            {c.fechados.map((f) => (
              <li key={f.cliente_id}>
                <span>{f.cliente}</span>
                <span className="suave">revisado {f.revisado_por ? `por ${f.revisado_por} ` : ""}em {dataHora(f.revisado_em)}</span>
              </li>
            ))}
          </ul>
          {c.fora.length > 0 && (
            <details className="piloto-extrato-fora">
              <summary>Não entram ({inteiro(c.fora.length)})</summary>
              <ul className="piloto-lista">
                {c.fora.map((f) => (
                  <li key={f.cliente_id}>
                    <span>{f.cliente}</span>
                    <span className="suave">{f.motivo}</span>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </div>
      ))}
    </details>
  );
}

function Medidas({ d }: { d: PainelPiloto }) {
  const f = d.fechamentos;
  return (
    <details className="recolhe">
      <summary><h2>Fechamentos e IA no período</h2> <span className="suave">{inteiro(f.revisados)} de {inteiro(f.gerados)} revisados</span>{d.ia.erros > 0 && <> <Badge tom="atencao">{qtd(d.ia.erros, "chamada à IA com erro", "chamadas à IA com erro")}</Badge></>}</summary>
      <dl className="lista-def">
        <div><dt>Fechamentos gerados / revisados</dt><dd>{inteiro(f.gerados)} / {inteiro(f.revisados)}</dd></div>
        <div><dt>Revisados sem editar o texto</dt><dd>{inteiro(f.sem_edicao)} ({pct(f.pct_sem_edicao)})</dd></div>
        <div><dt>Minutos de revisão declarados</dt><dd>{f.minutos_declarados.n === 0 ? "nenhum ainda" : `mediana ${numero(f.minutos_declarados.mediana)} min · p75 ${numero(f.minutos_declarados.p75)} min (${f.minutos_declarados.n})`}</dd></div>
        <div><dt>Mês zero</dt><dd>{d.linha_de_base.minutos_por_fechamento === null ? "não registrado" : `${numero(d.linha_de_base.minutos_por_fechamento)} min por fechamento`}</dd></div>
        <div><dt title={f.horas_ate_revisao.nota}>Tempo corrido até a revisão</dt><dd>mediana {horas(f.horas_ate_revisao.mediana)} · p75 {horas(f.horas_ate_revisao.p75)} <span className="suave">(não é esforço)</span></dd></div>
        <div><dt>Chamadas à IA / com erro</dt><dd>{inteiro(d.ia.chamadas)} / {inteiro(d.ia.erros)}</dd></div>
        <div><dt>Correções do verificador</dt><dd>{inteiro(d.ia.correcoes_do_verificador)} <span className="suave">(texto da IA que quebrou uma regra e voltou)</span></dd></div>
        <div><dt>Custo da IA</dt><dd>{d.ia.custo_reais === null ? "—" : `${moeda(d.ia.custo_reais)} · ${moeda(d.ia.custo_por_cnpj_mes_reais)} por CNPJ/mês (${d.ia.cnpjs} CNPJs)`}</dd></div>
        <div><dt>Alertas que geraram ação</dt><dd>{inteiro(d.eventos.alerta_gerou_acao ?? 0)} de {inteiro((d.eventos.alerta_gerou_acao ?? 0) + (d.eventos.alerta_sem_acao ?? 0))} marcados</dd></div>
        <div><dt>Planilhas importadas</dt><dd>{Object.keys(d.leitura).length === 0 ? "nenhuma" : Object.entries(d.leitura).map(([k, v]) => `${v} ${k}`).join(" · ")}</dd></div>
      </dl>
      {d.ia.por_origem.length > 0 && (
        <div className="tabela-rolagem">
          <table className="tabela tabela-compacta">
            <thead>
              <tr><th>Uso da IA</th><th className="num">Chamadas</th><th className="num">Custo (US$)</th></tr>
            </thead>
            <tbody>
              {d.ia.por_origem.map((o) => (
                <tr key={o.origem}>
                  <td>{ROTULO_ORIGEM[o.origem] ?? o.origem}</td>
                  <td className="num">{inteiro(o.chamadas)}</td>
                  <td className="num">{o.custo_usd === null ? "—" : numero(o.custo_usd)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </details>
  );
}

function TabelaTaxa({ titulo, linhas }: { titulo: string; linhas: LinhaTaxa[] }) {
  return (
    <table className="tabela tabela-compacta">
      <thead>
        <tr><th>{titulo}</th><th className="num">Total</th><th className="num">Aprovadas</th><th className="num">Recusadas</th><th className="num">Aprovação</th></tr>
      </thead>
      <tbody>
        {linhas.map((l) => (
          <tr key={l.nome}>
            <td>{ROTULO_TIPO_PROPOSTA[l.nome] ?? l.nome}</td>
            <td className="num">{inteiro(l.total)}</td>
            <td className="num">{inteiro(l.aprovadas)}</td>
            <td className="num">{inteiro(l.recusadas)}</td>
            <td className="num">{pct(l.taxa_aprovacao)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Propostas({ d }: { d: PainelPiloto }) {
  const q = d.propostas;
  return (
    <details className="recolhe">
      <summary><h2>Propostas dos agentes</h2> <span className="suave">{inteiro(q.total)} no período</span>{q.falharam > 0 && <> <Badge tom="atencao">{qtd(q.falharam, "falhou", "falharam")}</Badge></>}</summary>
      <p className="suave">
        {inteiro(q.total)} no período: {inteiro(q.aprovadas)} aprovadas, {inteiro(q.recusadas)} recusadas, {inteiro(q.falharam)} falharam, {inteiro(q.pendentes)} pendentes.
        {q.horas_ate_decisao_mediana !== null && ` Mediana até a decisão: ${horas(q.horas_ate_decisao_mediana)}.`}
      </p>
      {q.total > 0 && (
        <div className="tabela-rolagem">
          <TabelaTaxa titulo="Tipo" linhas={q.por_tipo} />
          <TabelaTaxa titulo="Quem propôs" linhas={q.por_origem} />
        </div>
      )}
    </details>
  );
}

function OportunidadesPiloto({ d }: { d: PainelPiloto }) {
  const o = d.oportunidades;
  return (
    <details className="recolhe">
      <summary><h2>Oportunidades levadas ao cliente</h2> <span className="suave">{inteiro(o.aceitas)} no período</span></summary>
      <p className="suave">
        {inteiro(o.aceitas)} levadas ao cliente e {inteiro(o.descartadas)} descartadas no período.
      </p>
      <dl className="lista-def">
        <div>
          <dt>Economia por ano</dt>
          <dd>{moeda(o.economia_anual_reais)}</dd>
        </div>
        <div>
          <dt>Imposto a recuperar</dt>
          <dd>{moeda(o.imposto_reais)}</dd>
        </div>
        <div>
          <dt>Caixa a recuperar</dt>
          <dd>{moeda(o.caixa_reais)}</dd>
        </div>
        <div>
          <dt>Gastos conferidos</dt>
          <dd>{moeda(o.pontual_reais)}</dd>
        </div>
        <div>
          <dt>Risco evitado</dt>
          <dd>{moeda(o.risco_reais)}</dd>
        </div>
      </dl>
    </details>
  );
}

function Clientes({ d }: { d: PainelPiloto }) {
  return (
    <details className="recolhe">
      <summary><h2>Por cliente</h2> <span className="suave">{inteiro(d.clientes.length)}</span></summary>
      <div className="tabela-rolagem">
        <table className="tabela tabela-compacta">
          <thead>
            <tr>
              <th>Cliente</th>
              <th className="num">Revisados</th>
              <th className="num">Sem edição</th>
              <th className="num">Min. revisão</th>
              <th className="num">Mês zero</th>
              <th className="num">Propostas (✓/✗)</th>
              <th className="num">Custo IA</th>
            </tr>
          </thead>
          <tbody>
            {d.clientes.map((c) => (
              <tr key={c.cliente_id}>
                <td>{c.cliente}</td>
                <td className="num">{inteiro(c.revisados)}</td>
                <td className="num">{inteiro(c.sem_edicao)}</td>
                <td className="num">{c.minutos_mediana === null ? "—" : numero(c.minutos_mediana)}</td>
                <td className="num">{c.base_minutos === null ? "—" : numero(c.base_minutos)}</td>
                <td className="num">{c.propostas_aprovadas} / {c.propostas_recusadas}</td>
                <td className="num">{c.custo_ia_reais === null ? "—" : moeda(c.custo_ia_reais)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </details>
  );
}

function useEnvio(aoMudar: () => void) {
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  async function enviar(acao: () => Promise<unknown>, depois?: () => void) {
    setOcupado(true);
    setErro(null);
    try {
      await acao();
      depois?.();
      aoMudar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  return { ocupado, erro, enviar };
}

function MesZero({ d, aberto, aoMudar }: { d: PainelPiloto; aberto: boolean; aoMudar: () => void }) {
  const { clientes } = useEstado();
  // aberto pelo botão do topo: leva até o formulário
  const topo = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!aberto) return;
    topo.current?.scrollIntoView({ block: "center" });
    topo.current?.focus({ preventScroll: true });
  }, [aberto]);
  const [minutos, setMinutos] = useState("");
  const [cliente, setCliente] = useState("");
  const [competencia, setCompetencia] = useState("");
  const [obs, setObs] = useState("");
  const { ocupado, erro, enviar } = useEnvio(aoMudar);

  function salvar(e: FormEvent) {
    e.preventDefault();
    enviar(
      () => api.registrarLinhaDeBase({ minutos_por_fechamento: Number(minutos), cliente_id: cliente ? Number(cliente) : null, competencia: competencia || null, observacao: obs || null }),
      () => { setMinutos(""); setObs(""); },
    );
  }

  return (
    <Cartao titulo="Mês zero">
      <p className="suave">Quanto tempo um fechamento leva hoje, sem a Ledvia, cronometrado.</p>
      <details className="recolhe-acoes" open={aberto}>
        <summary ref={topo}>Registrar o mês zero</summary>
        <form className="grade-form" onSubmit={salvar}>
          <label className="campo">
            <span>Minutos por fechamento</span>
            <input type="number" min={1} max={6000} required value={minutos} onChange={(e) => setMinutos(e.target.value)} />
          </label>
          <label className="campo">
            <span>Mês medido</span>
            <input type="month" value={competencia} onChange={(e) => setCompetencia(e.target.value)} />
          </label>
          <label className="campo">
            <span>Cliente (opcional)</span>
            <select value={cliente} onChange={(e) => setCliente(e.target.value)}>
              <option value="">Média do escritório</option>
              {clientes.map((c) => <option key={c.id} value={c.id}>{c.nome}</option>)}
            </select>
          </label>
          <label className="campo">
            <span>Observação</span>
            <input value={obs} maxLength={500} onChange={(e) => setObs(e.target.value)} placeholder="Ex.: inclui conciliação" />
          </label>
          <button type="submit" className="btn btn-sec btn-sm" disabled={ocupado}>{ocupado ? <Spinner rotulo="Salvando…" /> : "Registrar"}</button>
        </form>
      </details>
      {erro && <CaixaErro mensagem={erro} />}
      {d.linha_de_base.registros.length > 0 && (
        <ul className="piloto-lista">
          {d.linha_de_base.registros.map((r) => (
            <li key={r.id}>
              <span>
                <strong>{r.minutos_por_fechamento} min</strong> · {r.cliente ?? "escritório"}{r.competencia ? ` · ${r.competencia}` : ""}
                {r.observacao && <span className="suave"> · {r.observacao}</span>}
              </span>
              <button type="button" className="btn-icone" aria-label="Apagar registro" disabled={ocupado} onClick={() => enviar(() => api.apagarLinhaDeBase(r.id))}>
                <Icone nome="fechar" tamanho={14} />
              </button>
            </li>
          ))}
        </ul>
      )}
    </Cartao>
  );
}

function Ocorrencias({ d, aoMudar }: { d: PainelPiloto; aoMudar: () => void }) {
  const { clientes } = useEstado();
  const [tipo, setTipo] = useState<TipoOcorrencia>("erro_pego_na_revisao");
  const [descricao, setDescricao] = useState("");
  const [cliente, setCliente] = useState("");
  const { ocupado, erro, enviar } = useEnvio(aoMudar);

  function salvar(e: FormEvent) {
    e.preventDefault();
    enviar(() => api.registrarOcorrencia({ tipo, descricao, cliente_id: cliente ? Number(cliente) : null }), () => setDescricao(""));
  }

  return (
    <Cartao titulo="Ocorrências de qualidade">
      <p className="suave">Um número errado que chega ao cliente interrompe o piloto.</p>
      <details className="recolhe-acoes">
        <summary>Registrar um erro, mesmo pego na revisão</summary>
        <form className="grade-form" onSubmit={salvar}>
          <label className="campo">
            <span>Tipo</span>
            <select value={tipo} onChange={(e) => setTipo(e.target.value as TipoOcorrencia)}>
              {Object.entries(ROTULO_OCORRENCIA).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
            </select>
          </label>
          <label className="campo">
            <span>Cliente</span>
            <select value={cliente} onChange={(e) => setCliente(e.target.value)}>
              <option value="">—</option>
              {clientes.map((c) => <option key={c.id} value={c.id}>{c.nome}</option>)}
            </select>
          </label>
          <label className="campo piloto-largo">
            <span>O que aconteceu</span>
            <textarea rows={2} required maxLength={2000} value={descricao} onChange={(e) => setDescricao(e.target.value)} />
          </label>
          <button type="submit" className="btn btn-sec btn-sm" disabled={ocupado}>{ocupado ? <Spinner rotulo="Salvando…" /> : "Registrar"}</button>
        </form>
      </details>
      {erro && <CaixaErro mensagem={erro} />}
      {d.ocorrencias.length > 0 && (
        <ul className="piloto-lista">
          {d.ocorrencias.map((o) => (
            <li key={o.id}>
              <span>
                <Badge tom={o.tipo === "numero_errado_ao_cliente" ? "critico" : o.tipo === "erro_pego_na_revisao" ? "atencao" : "neutro"}>{ROTULO_OCORRENCIA[o.tipo]}</Badge>{" "}
                {o.descricao}
                <span className="suave"> · {o.cliente ?? "sem cliente"} · {o.registrada_por ?? ""} · {dataHora(o.registrada_em)}</span>
              </span>
            </li>
          ))}
        </ul>
      )}
    </Cartao>
  );
}

function Parametros({ c, aoMudar }: { c: ConfiguracaoPiloto; aoMudar: () => void }) {
  const [f, setF] = useState({
    inicio: c.inicio ?? "",
    mensalidade: c.mensalidade_centavos === null ? "" : String(c.mensalidade_centavos / 100),
    cotacao: String(c.cotacao_dolar),
    queda: String(Math.round(c.meta_queda_tempo * 100)),
    sem: String(Math.round(c.meta_sem_edicao * 100)),
    aprov: String(Math.round(c.meta_aprovacao * 100)),
    custo: String(Math.round(c.meta_custo * 100)),
    fechamentos: c.fechamentos_mes === null ? "" : String(c.fechamentos_mes),
    honorario: c.honorario_centavos === null ? "" : String(c.honorario_centavos / 100),
    custoHora: c.custo_hora_centavos === null ? "" : String(c.custo_hora_centavos / 100),
    adicional: c.adicional_plataforma_centavos === null ? "" : String(c.adicional_plataforma_centavos / 100),
  });
  const { ocupado, erro, enviar } = useEnvio(aoMudar);
  const campo = (k: keyof typeof f) => ({ value: f[k], onChange: (e: { target: { value: string } }) => setF({ ...f, [k]: e.target.value }) });

  function salvar(e: FormEvent) {
    e.preventDefault();
    const centavos = (t: string) => (t.trim() ? Math.round(Number(t.replace(/\./g, "").replace(",", ".")) * 100) : null);
    const mensalidade = centavos(f.mensalidade);
    enviar(() =>
      api.configurarPiloto({
        inicio: f.inicio || null,
        mensalidade_centavos: mensalidade,
        cotacao_dolar: Number(f.cotacao.replace(",", ".")),
        meta_queda_tempo: Number(f.queda) / 100,
        meta_sem_edicao: Number(f.sem) / 100,
        meta_aprovacao: Number(f.aprov) / 100,
        meta_custo: Number(f.custo) / 100,
        fechamentos_mes: f.fechamentos.trim() ? Math.round(Number(f.fechamentos)) : null,
        honorario_centavos: centavos(f.honorario),
        custo_hora_centavos: centavos(f.custoHora),
        adicional_plataforma_centavos: centavos(f.adicional),
      }),
    );
  }

  return (
    <details className="recolhe">
      <summary><h2>Parâmetros do piloto</h2></summary>
      <form className="grade-form" onSubmit={salvar}>
        <label className="campo"><span>Início do piloto</span><input type="date" {...campo("inicio")} /></label>
        <label className="campo"><span>Fechamentos por mês hoje (carteira inteira)</span><input type="number" min={1} max={100000} {...campo("fechamentos")} placeholder="Ex.: 120" /></label>
        <label className="campo"><span>Honorário médio por cliente (R$ por mês)</span><input inputMode="decimal" {...campo("honorario")} placeholder="Ex.: 900" /></label>
        <label className="campo"><span>Queda no tempo (meta, %)</span><input type="number" min={0} max={100} required {...campo("queda")} /></label>
        <label className="campo"><span>Sem edição (meta, %)</span><input type="number" min={0} max={100} required {...campo("sem")} /></label>
        <label className="campo"><span>Aprovação de propostas (meta, %)</span><input type="number" min={0} max={100} required {...campo("aprov")} /></label>
        <label className="campo"><span>Custo da hora da equipe (R$)</span><input inputMode="decimal" {...campo("custoHora")} placeholder="Ex.: 90" /></label>
        <label className="campo"><span>Já pagam às plataformas, por cliente (R$ por mês)</span><input inputMode="decimal" {...campo("adicional")} placeholder="Ex.: 130" /></label>
        <label className="campo"><span>Preço da Ledvia por cliente fechado (R$)</span><input inputMode="decimal" {...campo("mensalidade")} placeholder="Ex.: 40" /></label>
        <label className="campo"><span>Custo da IA (teto, % do preço da Ledvia)</span><input type="number" min={0} max={100} required {...campo("custo")} /></label>
        <label className="campo"><span>Cotação do dólar (R$)</span><input inputMode="decimal" required {...campo("cotacao")} /></label>
        <button type="submit" className="btn btn-pri btn-sm" disabled={ocupado}>{ocupado ? <Spinner rotulo="Salvando…" /> : "Salvar"}</button>
      </form>
      {erro && <CaixaErro mensagem={erro} />}
    </details>
  );
}
