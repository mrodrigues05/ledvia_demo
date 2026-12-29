import { ValorAnimado } from "../components/Valor";
import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { api, type AchadoConferencia, type PontoSerie, type Resumo } from "../api";
import { useEstado, useIaLigada } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, inteiro, moeda, pct, variacao } from "../format";
import { Icone } from "../components/Icone";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { ReciboModal } from "../components/Recibo";
import { textoAviso } from "../components/AvisosDoMes";
import { OportunidadeItem } from "../components/OportunidadeItem";
import { LOCAL } from "../local/servidor";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Vazio } from "../components/ui";

/** As oportunidades abertas do cliente no mês, calculadas pelo servidor (só para o escritório). */
function OportunidadesCliente({ id, comp }: { id: number; comp: string }) {
  const res = useAssincrono(() => api.oportunidadesCliente(id, comp || undefined), [id, comp]);
  const abertas = (res.dados?.itens ?? []).filter((o) => !o.decisao);
  if (res.erro || abertas.length === 0) return null;
  return (
    <Cartao
      titulo={`Oportunidades deste cliente (${abertas.length})`}
      acao={
        <Link to="/oportunidades" className="link">
          Ver todas →
        </Link>
      }
      className="oport-compacta"
    >
      <div className="oport-lista">
        {abertas.slice(0, 3).map((o) => (
          <OportunidadeItem key={o.chave} o={o} compacto aoMudar={() => res.recarregar()} />
        ))}
      </div>
    </Cartao>
  );
}

/** O maior aviso do mês em curso; a lista com a conta está no Dia a dia. */
function AvisoDoMes({ id }: { id: number }) {
  const a = useAssincrono(() => api.avisosDoMes(id), [id]).dados;
  const texto = a && textoAviso({ competencia: a.competencia, qtd: a.avisos.length, maior: a.avisos[0] ?? null });
  return texto && <p><Link className="link aviso-mes" to="/dia-a-dia">{texto}</Link></p>;
}

export const PERGUNTAS_RAPIDAS = [
  "Por que o resultado caiu este mês?",
  "Quem está devendo para este cliente?",
  "Qual a maior despesa do ano?",
];

function variacaoRel(atual: number, anterior: number | undefined): number | null {
  if (anterior === undefined || anterior === 0) return null;
  return (atual - anterior) / Math.abs(anterior);
}

function Delta({ v, rotuloAnterior }: { v: number | null; rotuloAnterior: string }) {
  if (v === null) return <span className="tile-delta">sem comparação com {rotuloAnterior}</span>;
  const sobe = v > 0.0005;
  const desce = v < -0.0005;
  return (
    <span className="tile-delta">
      {sobe && <Icone nome="seta_cima" tamanho={13} titulo="aumento" />}
      {desce && <Icone nome="seta_baixo" tamanho={13} titulo="queda" />}
      {variacao(v)} vs {rotuloAnterior}
    </span>
  );
}

function Tile({ rotulo, valor, linha, destaque }: { rotulo: string; valor: number; linha: React.ReactNode; destaque?: "neg" }) {
  return (
    <div className="tile">
      <span className="tile-rotulo">{rotulo}</span>
      <span className={`tile-valor${destaque === "neg" ? " negativo" : ""}`}><ValorAnimado v={valor} /></span>
      {linha}
    </div>
  );
}

function Tiles({ r, id }: { r: Resumo; id: number }) {
  const [conta, setConta] = useState<{ grupo: string; rotulo: string } | null>(null);
  const verConta = (grupo: string, rotulo: string) => (
    <button type="button" className="link tile-conta" onClick={() => setConta({ grupo, rotulo })} aria-label={`Ver a conta: ${rotulo}`}>Ver a conta</button>
  );
  const idx = r.serie.findIndex((p) => p.competencia === r.competencia);
  const ant: PontoSerie | undefined = idx > 0 ? r.serie[idx - 1] : undefined;
  const rotAnt = ant ? competencia(ant.competencia) : "mês anterior";
  const caixa = r.caixa_entradas - r.caixa_saidas;
  return (
    <div className="tiles">
      <Tile rotulo="Receita" valor={r.receita} linha={<><Delta v={variacaoRel(r.receita, ant?.receita)} rotuloAnterior={rotAnt} />{verConta("receita", "Receita")}</>} />
      <Tile rotulo="Despesa" valor={r.despesa} linha={<><Delta v={variacaoRel(r.despesa, ant?.despesa)} rotuloAnterior={rotAnt} />{verConta("despesa", "Despesa")}</>} />
      <Tile
        rotulo="Resultado"
        valor={r.resultado}
        destaque={r.resultado < 0 ? "neg" : undefined}
        linha={<><span className="tile-delta">Receita menos despesa · margem {pct(r.margem)}</span><Link className="link tile-conta" to={`/fechamento?competencia=${r.competencia}`}>Ver a DRE</Link></>}
      />
      <Tile
        rotulo="Caixa do mês"
        valor={caixa}
        destaque={caixa < 0 ? "neg" : undefined}
        linha={
          <span className="tile-delta">
            Entradas {moeda(r.caixa_entradas)} · Saídas {moeda(r.caixa_saidas)}
          </span>
        }
      />
      <Tile rotulo="Vencido a receber" valor={r.a_receber_vencido} linha={<span className="tile-delta">títulos em atraso de clientes</span>} />
      <Tile rotulo="Vencido a pagar" valor={r.a_pagar_vencido} linha={<span className="tile-delta">contas em atraso</span>} />
      {conta && <ReciboModal cliente={id} comp={r.competencia} grupo={conta.grupo} rotulo={conta.rotulo} aoFechar={() => setConta(null)} />}
    </div>
  );
}

function TabelaSerie({ serie, atual }: { serie: PontoSerie[]; atual: string }) {
  if (serie.length === 0) return <p className="suave">Ainda não há meses com dados.</p>;
  const totais = serie.reduce((a, p) => ({ r: a.r + p.receita, d: a.d + p.despesa, s: a.s + p.resultado }), { r: 0, d: 0, s: 0 });
  return (
    <div className="tabela-rolagem">
      <table className="tabela">
        <thead>
          <tr>
            <th>Mês</th>
            <th className="num">Receita</th>
            <th className="num">Despesa</th>
            <th className="num">Resultado</th>
          </tr>
        </thead>
        <tbody>
          {serie.map((p) => (
            <tr key={p.competencia} className={p.competencia === atual ? "linha-atual" : undefined}>
              <td>{competencia(p.competencia)}</td>
              <td className="num">{moeda(p.receita)}</td>
              <td className="num">{moeda(p.despesa)}</td>
              <td className={`num${p.resultado < 0 ? " negativo" : ""}`}>{moeda(p.resultado)}</td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr>
            <th scope="row">Total</th>
            <td className="num">{moeda(totais.r)}</td>
            <td className="num">{moeda(totais.d)}</td>
            <td className={`num${totais.s < 0 ? " negativo" : ""}`}>{moeda(totais.s)}</td>
          </tr>
        </tfoot>
      </table>
    </div>
  );
}

/** Achados graves da conferência de Fontes que valem para o mês (ou para qualquer mês, como data impossível). */
export function achadosGraves(achados: AchadoConferencia[], comp: string): AchadoConferencia[] {
  return achados.filter((a) => a.gravidade === "alta" && (!a.meses?.length || a.meses.includes(comp)));
}

/** Um achado grave da conferência (data em 2062, extrato que não fecha) não pode passar por "tudo em ordem". */
export function Qualidade({ q, duplicidades, semGrupo, graves = [] }: { q: Resumo["qualidade"]; duplicidades: number; semGrupo: number; graves?: AchadoConferencia[] }) {
  const ok = semGrupo === 0 && q.sem_categoria === 0 && q.movimentos_nao_conciliados === 0 && duplicidades === 0 && graves.length === 0;
  return (
    <Cartao titulo="Qualidade dos dados" acao={<Link to="/fontes" className="link">Ver fontes →</Link>}>
      <div className="qualidade">
        {ok ? <Badge tom="bom">Tudo em ordem</Badge> : <Badge tom="atencao">Requer atenção</Badge>}
        {graves.length > 0 && (
          <ul className="qualidade-graves">
            {graves.map((a, i) => (
              <li key={i}>
                <div className="porque-linha">
                  <Link to="/fontes" className="link">{a.titulo}</Link>
                  <strong className="num">{moeda(a.centavos / 100)}</strong>
                </div>
                <span className="suave">{a.mensagem}</span>
              </li>
            ))}
          </ul>
        )}
        <dl className="lista-def">
          <div>
            <dt>Lançamentos sem categoria</dt>
            <dd>{inteiro(q.sem_categoria)}</dd>
          </div>
          {semGrupo > 0 && (
            <div>
              <dt><Link to="/plano-contas" className="link">Contas sem grupo da DRE</Link></dt>
              <dd>{inteiro(semGrupo)}</dd>
            </div>
          )}
          <div>
            <dt>Movimentos não conciliados</dt>
            <dd>{inteiro(q.movimentos_nao_conciliados)}</dd>
          </div>
          <div>
            <dt>Possíveis duplicidades entre fontes</dt>
            <dd>{inteiro(duplicidades)}</dd>
          </div>
        </dl>
      </div>
    </Cartao>
  );
}

export function Painel() {
  const { cliente, selecao } = useEstado();
  const iaLigada = useIaLigada();
  const navegar = useNavigate();
  const [comp, setComp] = useState("");
  const id = cliente?.id ?? null;
  const res = useAssincrono(id !== null ? () => api.resumo(id, comp || undefined) : null, [id, comp]);
  // uma venda sem grupo fica fora da receita bruta e do imposto: não pode passar por "tudo em ordem"
  const plano = useAssincrono(id !== null && !LOCAL ? () => api.planoContas(id) : null, [id]);
  const semGrupo = (plano.dados?.contas ?? []).filter((c) => c.grupo === "nao_classificado" && c.lancamentos > 0).length;
  const dup = useAssincrono(id !== null ? () => api.duplicidades(id) : null, [id]);
  const conf = useAssincrono(id !== null && !LOCAL ? () => api.conferencia(id) : null, [id]);

  if (selecao === "todos") return <PrecisaCliente titulo="Painel" />;
  if (!cliente) return null;

  const r = res.dados;
  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Painel{r ? ` · ${competencia(r.competencia)}` : ""}</h1>
        </div>
        <SeletorCompetencia valor={comp || r?.competencia || ""} aoMudar={setComp} />
      </header>

      {iaLigada && (
      <div className="chips" aria-label="Perguntas rápidas">
        <span className="chips-rotulo">
          <Icone nome="assistente" tamanho={15} /> Pergunte:
        </span>
        {PERGUNTAS_RAPIDAS.map((p) => (
          <button key={p} type="button" className="chip" onClick={() => navegar("/assistente", { state: { pergunta: p } })}>
            {p}
          </button>
        ))}
      </div>
      )}

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}

      {res.carregando && !r && (
        <div className="tiles">
          {Array.from({ length: 6 }, (_, i) => (
            <div className="tile" key={i}>
              <Skeleton altura={12} largura="50%" />
              <Skeleton altura={28} largura="80%" />
              <Skeleton altura={12} largura="60%" />
            </div>
          ))}
        </div>
      )}

      {r && (
        <div className={`pilha${res.carregando ? " atualizando" : ""}`}>
          {r.serie.length === 0 && r.receita === 0 && r.despesa === 0 ? (
            <Vazio titulo="Sem dados para este cliente ainda" icone="fontes">
              <p>
                A DRE sai dos lançamentos: envie a planilha ou conecte o ERP. O extrato OFX confere os lançamentos, mas sozinho não monta o mês.
              </p>
              {!LOCAL && (
                <p className="suave">
                  Só tem o extrato? Em <Link className="link" to="/ajustes">Ajustes</Link>, escolha o mês e lance os movimentos dele.
                </p>
              )}
              <Link to="/fontes" className="btn btn-pri">Ir para Fontes de dados</Link>
            </Vazio>
          ) : (
            <>
              {!LOCAL && <AvisoDoMes key={cliente.id} id={cliente.id} />}
              <Tiles r={r} id={cliente.id} />
              {!LOCAL && <OportunidadesCliente id={cliente.id} comp={comp || r.competencia} />}
              <div className="grade-2">
                <Cartao titulo="Últimos 12 meses">
                  <TabelaSerie serie={r.serie} atual={r.competencia} />
                </Cartao>
                <Qualidade q={r.qualidade} duplicidades={dup.dados?.pares.length ?? 0} semGrupo={semGrupo} graves={achadosGraves(conf.dados?.achados ?? [], r.competencia)} />
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}
