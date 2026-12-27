import { Benchmark } from "../components/Benchmark";
import { Caixa13 } from "../components/Caixa13";
import { useAcesso } from "../components/Acesso";
import { LOCAL } from "../local/servidor";
import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { api, textoErro, type LeituraFpa, type LinhaOrcamento, type PontoProjecao, type TomInsight } from "../api";
import { useEstado, useIaLigada } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaLonga, moeda, pct, variacao, qtd } from "../format";
import { Icone } from "../components/Icone";
import { ValorComRecibo } from "../components/Recibo";
import { AvisoPrevia, useMesAprovado } from "../components/MesAprovado";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, Modal, SeletorCompetencia, Skeleton, Spinner, type Tom } from "../components/ui";

export const PERGUNTAS_FPA = [
  "Por que o resultado ficou abaixo do esperado?",
  "O caixa aguenta os próximos 3 meses?",
  "Onde cortar para ganhar folga no ponto de equilíbrio?",
];

const ROTULO_TOM: Record<TomInsight, string> = { critico: "Crítico", atencao: "Atenção", bom: "Bom", neutro: "Projeção" };
const TOM_BADGE: Record<TomInsight, Tom> = { critico: "critico", atencao: "atencao", bom: "bom", neutro: "info" };

function dias(v: number | null): string {
  return v === null ? "—" : `${Math.round(v)} dias`;
}

// ---------------------------------------------------------------- leitura rápida

function LeituraRapida({ l }: { l: LeituraFpa }) {
  return (
    <section className="fpa-leitura" aria-label="Leitura rápida">
      <header className="fpa-leitura-cab">
        <h3>Leitura rápida · {competenciaLonga(l.competencia)}</h3>
      </header>
      <ul className="fpa-insights">
        {l.insights.map((i) => (
          <li key={i.titulo}>
            <Badge tom={TOM_BADGE[i.tom]}>{ROTULO_TOM[i.tom]}</Badge>
            <div>
              <strong>{i.titulo}</strong>
              <p>{i.texto}</p>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

// ---------------------------------------------------------------- indicadores

function Indicadores({ l, ehCliente }: { l: LeituraFpa; ehCliente: boolean }) {
  const t = l.totais;
  const ind = l.indicadores;
  const ultimo = l.projecao.filter((p) => p.projetado).at(-1);
  const base = l.orcamento_origem === "manual" ? "o orçado" : "a média de 3 meses";
  return (
    <div className="tiles fpa-tiles">
      <div className="tile">
        <span className="tile-rotulo">{ehCliente ? "Lucro ou prejuízo" : "Resultado do mês"}</span>
        <span className="tile-valor">{moeda(t.resultado_realizado)}</span>
        <span className="tile-delta">
          {t.desvio_resultado >= 0 ? "+" : "−"}
          {moeda(Math.abs(t.desvio_resultado))} vs {base}
        </span>
      </div>
      <div className="tile">
        <span className="tile-rotulo">{ehCliente ? "Quanto vender para empatar" : "Ponto de equilíbrio"}</span>
        <span className="tile-valor">{ind.ponto_equilibrio === null ? "—" : moeda(ind.ponto_equilibrio)}</span>
        <span className="tile-delta">
          {ind.folga_equilibrio === null ? "por mês, na média de 3 meses" : `média de 3 meses · folga de ${pct(ind.folga_equilibrio)}`}
        </span>
      </div>
      <div className="tile">
        <span className="tile-rotulo">Caixa em {ultimo ? competencia(ultimo.competencia) : "3 meses"}</span>
        <span className={`tile-valor${(ultimo?.caixa ?? 0) < 0 ? " negativo" : ""}`}>{ultimo?.caixa == null ? "—" : moeda(ultimo.caixa)}</span>
        <span className="tile-delta">{ind.caixa === null ? "sem extrato bancário" : `hoje ${moeda(ind.caixa)}`}</span>
      </div>
      <div className="tile">
        <span className="tile-rotulo">Prazo para receber</span>
        <span className="tile-valor">{dias(ind.prazo_recebimento_dias)}</span>
        <span className="tile-delta">e {dias(ind.prazo_pagamento_dias)} para pagar · margem bruta {pct(ind.margem_bruta)}</span>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- orçado x realizado

/** Desvio colorido pelo EFEITO (não pelo sinal): despesa acima do orçado é ruim. */
function Desvio({ l }: { l: LinhaOrcamento }) {
  const rotulo = l.efeito === "favoravel" ? "favorável" : l.efeito === "desfavoravel" ? "desfavorável" : "no esperado";
  return (
    <span className={`desvio desvio-${l.efeito}`} title={rotulo}>
      {l.efeito !== "neutro" ? <Icone nome={l.desvio > 0 ? "seta_cima" : "seta_baixo"} tamanho={13} titulo={rotulo} /> : <span />}
      {moeda(l.desvio)}
      {l.desvio_pct !== null && <small>{variacao(l.desvio_pct)}</small>}
    </span>
  );
}

function TabelaOrcamento({ l, id }: { l: LeituraFpa; id: number }) {
  const t = l.totais;
  return (
    <div className="tabela-rolagem">
      <table className="tabela">
        <thead>
          <tr>
            <th>Grupo</th>
            <th className="num">{l.orcamento_origem === "manual" ? "Orçado" : "Referência"}</th>
            <th className="num">Realizado</th>
            <th className="num">Desvio</th>
          </tr>
        </thead>
        <tbody>
          {l.orcado_vs_realizado.map((x) => (
            <tr key={x.grupo}>
              <td>{x.rotulo}</td>
              <td className="num">{moeda(x.orcado)}</td>
              <td className="num"><ValorComRecibo cliente={id} comp={l.competencia} grupo={x.grupo} rotulo={x.rotulo} valor={x.realizado} /></td>
              <td className="num"><Desvio l={x} /></td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr>
            <th scope="row">Resultado</th>
            <td className="num">{moeda(t.resultado_orcado)}</td>
            <td className={`num${t.resultado_realizado < 0 ? " negativo" : ""}`}>{moeda(t.resultado_realizado)}</td>
            <td className={`num${t.desvio_resultado < 0 ? " negativo" : ""}`}>{moeda(t.desvio_resultado)}</td>
          </tr>
        </tfoot>
      </table>
      <p className="fpa-legenda-desvio">
        Toque no realizado para ver a conta. Em vermelho, o que piorou o resultado: receita abaixo ou despesa acima do esperado.
      </p>
    </div>
  );
}

// ---------------------------------------------------------------- projeção

/** Barras de resultado: realizado (sólido) e projetado (contorno tracejado + faixa). */
function GraficoProjecao({ pontos }: { pontos: PontoProjecao[] }) {
  const L = 560;
  const A = 190;
  const topo = 18;
  const base = 22;
  const alto = Math.max(...pontos.map((p) => p.resultado + p.faixa), 0);
  const baixo = Math.min(...pontos.map((p) => p.resultado - p.faixa), 0);
  const amp = alto - baixo || 1;
  const y = (v: number) => topo + ((alto - v) / amp) * (A - topo - base);
  const passo = L / pontos.length;
  const larg = Math.min(34, passo * 0.56);
  const zero = y(0);
  return (
    <figure className="fpa-grafico">
      <svg viewBox={`0 0 ${L} ${A}`} role="img" aria-label="Resultado mensal realizado e projetado">
        <line x1={0} x2={L} y1={zero} y2={zero} className="g-zero" />
        {pontos.map((p, i) => {
          const cx = passo * i + passo / 2;
          const y0 = Math.min(zero, y(p.resultado));
          const h = Math.max(Math.abs(y(p.resultado) - zero), 1.5);
          return (
            <g key={p.competencia}>
              <title>
                {`${competencia(p.competencia)} · ${p.projetado ? "projetado" : "realizado"}: ${moeda(p.resultado)}${p.projetado ? ` (± ${moeda(p.faixa)})` : ""}`}
              </title>
              <rect x={cx - passo / 2} y={0} width={passo} height={A} fill="transparent" />
              {p.projetado && <line x1={cx} x2={cx} y1={y(p.resultado + p.faixa)} y2={y(p.resultado - p.faixa)} className="g-faixa" />}
              <rect x={cx - larg / 2} y={y0} width={larg} height={h} rx={4} className={p.projetado ? "g-proj" : p.resultado < 0 ? "g-neg" : "g-real"} />
              <text x={cx} y={A - 6} textAnchor="middle" className="g-eixo">{competencia(p.competencia)}</text>
            </g>
          );
        })}
      </svg>
      <figcaption className="fpa-legenda">
        <span><i className="lg-real" /> Realizado</span>
        <span><i className="lg-proj" /> Projetado</span>
        <span><i className="lg-faixa" /> Faixa de incerteza</span>
      </figcaption>
    </figure>
  );
}

function Projecao({ l }: { l: LeituraFpa }) {
  const futuros = l.projecao.filter((p) => p.projetado);
  return (
    <>
      <GraficoProjecao pontos={l.projecao} />
      <table className="tabela tabela-compacta">
        <thead>
          <tr>
            <th>Mês</th>
            <th className="num">Receita</th>
            <th className="num">Despesa</th>
            <th className="num">Resultado</th>
            <th className="num">Caixa</th>
          </tr>
        </thead>
        <tbody>
          {futuros.map((p) => (
            <tr key={p.competencia}>
              <td>{competencia(p.competencia)}</td>
              <td className="num">{moeda(p.receita)}</td>
              <td className="num">{moeda(p.despesa)}</td>
              <td className={`num${p.resultado < 0 ? " negativo" : ""}`}>{moeda(p.resultado)}</td>
              <td className={`num${(p.caixa ?? 0) < 0 ? " negativo" : ""}`}>{p.caixa === null ? "—" : moeda(p.caixa)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <details className="fpa-metodo">
        <summary>Como a projeção é feita</summary>
        <p>{l.metodo_projecao}</p>
      </details>
    </>
  );
}

// ---------------------------------------------------------------- orçamento

function EditorOrcamento({ l, aoSalvar, aoFechar }: { l: LeituraFpa; aoSalvar: (x: LeituraFpa) => void; aoFechar: () => void }) {
  const [valores, setValores] = useState<Record<string, string>>(
    Object.fromEntries(l.orcado_vs_realizado.map((x) => [x.grupo, x.orcado.toFixed(2)])),
  );
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const { cliente } = useEstado();

  async function salvar() {
    if (!cliente) return;
    setSalvando(true);
    setErro(null);
    try {
      const linhas = Object.entries(valores).map(([grupo, v]) => ({ grupo, valor: Number(v.replace(",", ".")) || 0 }));
      aoSalvar(await api.salvarOrcamento(cliente.id, l.competencia, linhas));
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setSalvando(false);
    }
  }

  return (
    <Modal titulo={`Orçamento de ${competenciaLonga(l.competencia)}`} aoFechar={aoFechar}>
      <p className="suave">
        {l.orcamento_origem === "manual"
          ? "Valores mensais por grupo da DRE. Salvar substitui o orçamento do mês."
          : "Sem orçamento carregado, a Ledvia usa a média dos 3 meses anteriores. Ajuste e salve para usar o seu orçado."}
      </p>
      <div className="form-coluna fpa-form">
        {l.orcado_vs_realizado.map((x) => (
          <label key={x.grupo} className="campo">
            <span>{x.rotulo}</span>
            <input inputMode="decimal" value={valores[x.grupo] ?? ""} onChange={(e) => setValores({ ...valores, [x.grupo]: e.target.value })} />
          </label>
        ))}
      </div>
      {erro && <CaixaErro mensagem={erro} />}
      <div className="acoes-linha fim">
        <button type="button" className="btn btn-sec" onClick={aoFechar}>Cancelar</button>
        <button type="button" className="btn btn-pri" onClick={() => void salvar()} disabled={salvando}>
          {salvando ? "Salvando…" : "Salvar orçamento"}
        </button>
      </div>
    </Modal>
  );
}

// ---------------------------------------------------------------- página

export function Fpa() {
  const { cliente, selecao } = useEstado();
  const papel = useAcesso().usuario.papel;
  const iaLigada = useIaLigada();
  const navegar = useNavigate();
  const mes = useMesAprovado();
  const [escolha, setComp] = useState("");
  const comp = escolha || mes.ultimo;
  const [editando, setEditando] = useState(false);
  const [salvo, setSalvo] = useState<LeituraFpa | null>(null);
  const id = cliente?.id ?? null;
  const res = useAssincrono(id !== null && mes.pronto ? () => api.fpa(id, comp || undefined) : null, [id, comp, mes.pronto]);
  const [importando, setImportando] = useState(false);
  const [avisoImport, setAvisoImport] = useState<{ ok: boolean; texto: string } | null>(null);

  async function importar(arquivo: File) {
    if (id === null) return;
    setImportando(true);
    setAvisoImport(null);
    try {
      const r = await api.importarOrcamento(id, arquivo);
      setAvisoImport({ ok: true, texto: `Orçamento importado: ${qtd(r.linhas, "linha", "linhas")} em ${qtd(r.meses.length, "mês", "meses")} (${r.meses.map(competencia).join(", ")}).` });
      setSalvo(null);
      res.recarregar();
    } catch (e) {
      setAvisoImport({ ok: false, texto: textoErro(e) });
    } finally {
      setImportando(false);
    }
  }

  if (selecao === "todos") return <PrecisaCliente titulo="Planejamento" />;
  if (!cliente) return null;

  const l = salvo && salvo.competencia === (comp || res.dados?.competencia) ? salvo : res.dados;
  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Planejamento</h1>
          <p className="suave">
            O que era esperado, o que aconteceu e o que vem nos próximos meses
          </p>
        </div>
        <div className="acoes-linha">
          <SeletorCompetencia valor={comp || l?.competencia || ""} aoMudar={(c) => { setSalvo(null); setComp(c); }} />
          <button type="button" className="btn btn-sec" disabled={!l} onClick={() => setEditando(true)}>
            Editar orçamento
          </button>
          <label className={`btn btn-sec${importando ? " desabilitado" : ""}`}>
            {importando ? <Spinner rotulo="Importando…" /> : <><Icone nome="planilha" tamanho={15} /> Importar planilha</>}
            <input
              type="file"
              className="sr-only"
              accept=".csv,.xlsx,.xls"
              disabled={importando}
              onChange={(e) => {
                const f = e.target.files?.[0];
                e.target.value = "";
                if (f) importar(f);
              }}
            />
          </label>
        </div>
      </header>

      {avisoImport && (
        <div className={`aviso-import ${avisoImport.ok ? "ok" : "erro"}`} role="status">
          {avisoImport.texto}
          {!avisoImport.ok && (
            <small> Formatos aceitos: colunas competência, grupo e valor; ou grupo na primeira coluna e um mês por coluna (jan/2027, 2027-01…).</small>
          )}
        </div>
      )}

      {iaLigada && (
      <div className="chips" aria-label="Perguntas rápidas">
        <span className="chips-rotulo">
          <Icone nome="assistente" tamanho={15} /> Pergunte:
        </span>
        {PERGUNTAS_FPA.map((p) => (
          <button key={p} type="button" className="chip" onClick={() => navegar("/assistente", { state: { pergunta: p } })}>
            {p}
          </button>
        ))}
      </div>
      )}

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {res.carregando && !l && (
        <div className="pilha">
          <Skeleton altura={140} />
          <Skeleton altura={110} />
        </div>
      )}

      {l && (
        <div className={`pilha${res.carregando ? " atualizando" : ""}`}>
          {mes.previa(l.competencia) && <AvisoPrevia comp={l.competencia} />}
          <LeituraRapida l={l} />
          <Indicadores l={l} ehCliente={papel === "cliente"} />
          <div className="grade-fpa">
            <Cartao
              titulo="Orçado x realizado"
              className="fpa-orcado"
              acao={
                <span className="selos">
                  <Badge tom={l.orcamento_origem === "manual" ? "bom" : "neutro"} semIcone>
                    {l.orcamento_origem === "manual" ? "orçamento carregado" : "referência: média de 3 meses"}
                  </Badge>
                  <Badge tom={l.realizado_origem === "fechamento_revisado" ? "bom" : "neutro"} semIcone>
                    {l.realizado_origem === "fechamento_revisado" ? "realizado: fechamento revisado" : "realizado: base atual"}
                  </Badge>
                </span>
              }
            >
              <TabelaOrcamento l={l} id={cliente.id} />
            </Cartao>
            <Cartao
              titulo="Projeção · próximos 3 meses"
              acao={l.sazonal ? <Badge tom="info" semIcone>com sazonalidade</Badge> : undefined}
            >
              <Projecao l={l} />
            </Cartao>
          </div>
          <Cartao titulo="Caixa das próximas 13 semanas">
            <Caixa13 key={cliente.id} cliente={cliente.id} />
          </Cartao>
          {!LOCAL && (
            <Cartao titulo="Comparação com empresas do mesmo CNAE">
              <Benchmark key={cliente.id} cliente={cliente.id} ehCliente={papel === "cliente"} ehSocio={papel === "socio"} />
            </Cartao>
          )}
        </div>
      )}

      {editando && l && (
        <EditorOrcamento
          l={l}
          aoFechar={() => setEditando(false)}
          aoSalvar={(x) => {
            setSalvo(x);
            setEditando(false);
          }}
        />
      )}
    </div>
  );
}
