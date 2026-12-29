import { useState } from "react";
import { Link, Navigate, useSearchParams } from "react-router-dom";
import { api, textoErro, type Balancete, type LinhaBalancete, type PreparoDominio } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competenciaLonga, data, dataHora, documentoFiscal, inteiro, moeda, qtd } from "../format";
import { toast } from "sonner";
import { ValorAnimado } from "../components/Valor";
import { Moeda } from "../components/MoedaTabela";
import { useAcesso } from "../components/Acesso";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Spinner, Vazio } from "../components/ui";

type Aba = "balancete" | "razao" | "diario" | "dominio";

const CLASSE: Record<string, string> = { ativo: "Ativo", passivo: "Passivo", patrimonio: "Patrimônio líquido", resultado: "Resultado" };
const EVENTO: Record<string, string> = { abertura: "Abertura", competencia: "Competência", pagamento: "Pagamento" };

/** Saldo com a natureza da conta: "1.234,00 D" / "1.234,00 C". */
function saldo(v: number, natureza: string): string {
  if (Math.abs(v) < 0.005) return "—";
  const lado = v >= 0 ? natureza : natureza === "D" ? "C" : "D";
  return `${moeda(Math.abs(v))} ${lado}`;
}

function periodo(de: string, ate: string): string {
  return de === ate ? competenciaLonga(de) : `${competenciaLonga(de)} a ${competenciaLonga(ate)}`;
}

/** Quantos meses do período (AAAA-MM, com as duas pontas) o contador ainda não aprovou. */
export function semAprovacao(de: string, ate: string, aprovados: string[]): number {
  const n = (c: string) => +c.slice(0, 4) * 12 + +c.slice(5, 7);
  return Math.max(0, n(ate) - n(de) + 1 - new Set(aprovados.filter((c) => c >= de && c <= ate)).size);
}

/** Diário, balancete e razão em partidas dobradas, gerados em código a partir dos títulos. */
export function Contabilidade() {
  const { usuario } = useAcesso();
  const { cliente, selecao } = useEstado();
  const id = cliente?.id ?? null;
  // quem chega de um aviso quer os lançamentos daquele mês
  const pedido = useSearchParams()[0].get("competencia") ?? "";
  const [aba, setAba] = useState<Aba>(pedido ? "diario" : "balancete");
  // vazio = a API escolhe o último mês fechado
  const [de, setDe] = useState(pedido);
  const [ate, setAte] = useState(pedido);
  const [conta, setConta] = useState<string | null>(null);

  const bal = useAssincrono(id !== null ? () => api.balancete(id, de || undefined, ate || undefined) : null, [id, de, ate]);

  const fechamentos = useAssincrono(id !== null ? () => api.fechamentos(id) : null, [id]);

  if (usuario.papel === "cliente") return <Navigate to="/" replace />;
  if (selecao === "todos") return <PrecisaCliente titulo="Contabilidade" />;
  if (!cliente || id === null) return null;

  const deEf = de || bal.dados?.de || "";
  const ateEf = ate || bal.dados?.ate || "";

  const previa = fechamentos.dados !== null && deEf && ateEf ? semAprovacao(deEf, ateEf, fechamentos.dados.filter((f) => f.status === "revisado").map((f) => f.competencia)) : 0;

  // sempre os dois lados: o período fica explícito, não depende do padrão do servidor
  function mudarPeriodo(novoDe: string, novoAte: string) {
    setDe(novoDe);
    setAte(novoAte);
  }

  function abrirRazao(codigo: string) {
    setConta(codigo);
    setAba("razao");
  }

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Contabilidade</h1>
          <p className="suave">
            {cliente.nome}
            {deEf && ` · ${periodo(deEf, ateEf)}`}
            {previa > 0 && <> · <strong>Prévia: {deEf === ateEf ? "mês ainda não aprovado" : `${qtd(previa, "mês ainda não aprovado", "meses ainda não aprovados")} no período`}</strong></>}
          </p>
        </div>
        <div className="contabil-periodo">
          <SeletorCompetencia rotulo="De" valor={deEf} aoMudar={(v) => mudarPeriodo(v, ateEf && v > ateEf ? v : ateEf || v)} />
          <SeletorCompetencia rotulo="Até" valor={ateEf} aoMudar={(v) => mudarPeriodo(deEf && v < deEf ? v : deEf || v, v)} />
        </div>
      </header>

      <div className="segmentado" role="tablist" aria-label="Relatório">
        {(["balancete", "razao", "diario", "dominio"] as const).map((a) => (
          <button key={a} type="button" role="tab" aria-selected={aba === a} className={aba === a ? "ativo" : ""} onClick={() => setAba(a)}>
            {a === "balancete" ? "Balancete" : a === "razao" ? "Razão" : a === "diario" ? "Diário" : "Exportar para o Domínio"}
          </button>
        ))}
      </div>

      {bal.erro && <CaixaErro mensagem={bal.erro} aoTentar={bal.recarregar} />}

      {aba === "balancete" &&
        (bal.carregando && !bal.dados ? (
          <Skeleton altura={320} />
        ) : bal.dados ? (
          <PainelBalancete b={bal.dados} aoAbrir={abrirRazao} />
        ) : null)}

      {aba === "razao" && (
        <PainelRazao
          cliente={id}
          de={deEf}
          ate={ateEf}
          contas={(bal.dados?.linhas ?? []).filter((l) => !l.sintetica)}
          conta={conta}
          aoEscolher={setConta}
        />
      )}

      {aba === "diario" && deEf && <PainelDiario cliente={id} de={deEf} ate={ateEf} aoAbrir={abrirRazao} />}

      {aba === "dominio" && ateEf && <PainelDominio key={`${id}|${ateEf}`} cliente={id} competencia={ateEf} />}

      <div>
        <p className="suave">As regras de lançamento são um ponto de partida: valide com o contador responsável antes de usar para fins fiscais.</p>
        <details className="recolhe-acoes">
          <summary>Como os lançamentos são feitos</summary>
          <p className="nota-pagina">
            Cada título vira lançamentos em partidas dobradas: na competência, contra Clientes ou Fornecedores; no pagamento,
            contra o banco. O plano de contas segue os grupos da DRE. Nada é digitado à mão, então balancete, DRE e títulos em
            aberto sempre batem. As conferências do balancete provam isso.
          </p>
        </details>
      </div>
    </div>
  );
}

function PainelBalancete({ b, aoAbrir }: { b: Balancete; aoAbrir: (codigo: string) => void }) {
  const [soMovimento, setSoMovimento] = useState(true);
  const falhas = b.conferencias.filter((c) => !c.ok);
  const certas = b.conferencias.filter((c) => c.ok);
  const linhas = b.linhas.filter(
    (l) => !soMovimento || l.sintetica || Math.abs(l.saldo_anterior) + Math.abs(l.debitos) + Math.abs(l.creditos) + Math.abs(l.saldo_final) >= 0.005,
  );
  return (
    <>
      {falhas.length > 0 && (
        <Cartao titulo={`${qtd(falhas.length, "conferência", "conferências")} para olhar`}>
          <ul className="contabil-conferencias">
            {falhas.map((c) => {
              const conta = b.linhas.find((l) => !l.sintetica && c.detalhe.includes(`(conta ${l.codigo})`));
              return (
                <li key={c.nome}>
                  <Badge tom="atencao">{c.nome}</Badge>
                  <span className="suave">{c.detalhe}</span>
                  {conta && <button type="button" className="link" onClick={() => aoAbrir(conta.codigo)}>Ver os lançamentos</button>}
                  {c.nome === "Pagamentos com conta bancária" && <Link className="link" to="/ajustes">Resolver em Ajustes (Rodar o agente)</Link>}
                </li>
              );
            })}
          </ul>
        </Cartao>
      )}

      <div className="tiles contabil-tiles">
        <Kpi rotulo="Ativo" valor={b.ativo} />
        <Kpi rotulo="Passivo" valor={b.passivo} />
        <Kpi
          rotulo="Patrimônio líquido"
          valor={b.patrimonio_liquido + b.resultado_exercicio}
          linha={`inclui ${moeda(b.resultado_exercicio)} de resultado do exercício`}
        />
        <Kpi rotulo="Resultado do período" valor={b.resultado} />
      </div>

      {certas.length > 0 && (
        <details className="recolhe">
          <summary><h2>{falhas.length === 0 ? "Conferências: tudo fecha" : `${qtd(certas.length, "conferência fecha", "conferências fecham")}`}</h2></summary>
          <ul className="contabil-conferencias">
            {certas.map((c) => (
              <li key={c.nome}>
                <Badge tom="bom">{c.nome}</Badge>
                <span className="suave">{c.detalhe}</span>
              </li>
            ))}
          </ul>
        </details>
      )}

      <Cartao
        titulo="Balancete de verificação"
        acao={
          <label className="check">
            <input type="checkbox" checked={soMovimento} onChange={(e) => setSoMovimento(e.target.checked)} />
            Só contas com saldo ou movimento
          </label>
        }
      >
        <div className="tabela-rolagem contabil-rolagem">
          <table className="tabela contabil-tabela">
            <thead>
              <tr>
                <th>Conta</th>
                <th className="num">Saldo anterior</th>
                <th className="num">Débitos</th>
                <th className="num">Créditos</th>
                <th className="num">Saldo final</th>
              </tr>
            </thead>
            <tbody>
              {linhas.map((l) => (
                <LinhaConta key={l.codigo} l={l} aoAbrir={aoAbrir} />
              ))}
            </tbody>
            <tfoot>
              <tr>
                <th>Total dos lançamentos</th>
                <th />
                <th className="num"><Moeda v={b.total_debitos} /></th>
                <th className="num"><Moeda v={b.total_creditos} /></th>
                <th />
              </tr>
            </tfoot>
          </table>
        </div>
      </Cartao>
    </>
  );
}

function Kpi({ rotulo, valor, linha }: { rotulo: string; valor: number; linha?: string }) {
  return (
    <div className="tile">
      <span className="tile-rotulo">{rotulo}</span>
      <span className={`tile-valor${valor < 0 ? " negativo" : ""}`}><ValorAnimado v={valor} /></span>
      {linha && <span className="tile-delta">{linha}</span>}
    </div>
  );
}

function LinhaConta({ l, aoAbrir }: { l: LinhaBalancete; aoAbrir: (codigo: string) => void }) {
  return (
    <tr className={l.sintetica ? `sintetica nivel-${Math.min(l.nivel, 3)}` : ""}>
      <td style={{ paddingLeft: 8 + (l.nivel - 1) * 14 }}>
        <span className="contabil-codigo">{l.codigo}</span>{" "}
        {l.sintetica ? (
          l.nome
        ) : (
          <button type="button" className="link" onClick={() => aoAbrir(l.codigo)} title="Abrir o razão desta conta">
            {l.nome}
          </button>
        )}
      </td>
      <td className="num">{saldo(l.saldo_anterior, l.natureza)}</td>
      <td className="num">{l.debitos ? <Moeda v={l.debitos} /> : "—"}</td>
      <td className="num">{l.creditos ? <Moeda v={l.creditos} /> : "—"}</td>
      <td className="num">{saldo(l.saldo_final, l.natureza)}</td>
    </tr>
  );
}

function PainelRazao({
  cliente,
  de,
  ate,
  contas,
  conta,
  aoEscolher,
}: {
  cliente: number;
  de: string;
  ate: string;
  contas: LinhaBalancete[];
  conta: string | null;
  aoEscolher: (c: string) => void;
}) {
  const escolhida = conta ?? contas.find((c) => c.classe === "ativo")?.codigo ?? null;
  const r = useAssincrono(escolhida && de ? () => api.razao(cliente, escolhida, de, ate) : null, [cliente, escolhida, de, ate]);
  const nat = r.dados?.conta.natureza ?? "D";
  return (
    <Cartao
      titulo="Razão"
      acao={
        <select className="sel-grupo" aria-label="Conta" value={escolhida ?? ""} onChange={(e) => aoEscolher(e.target.value)}>
          {Object.entries(CLASSE).map(([classe, rotulo]) => {
            const doGrupo = contas.filter((c) => c.classe === classe);
            return doGrupo.length === 0 ? null : (
              <optgroup key={classe} label={rotulo}>
                {doGrupo.map((c) => (
                  <option key={c.codigo} value={c.codigo}>
                    {c.codigo} {c.nome}
                  </option>
                ))}
              </optgroup>
            );
          })}
        </select>
      }
    >
      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {!escolhida ? (
        <Vazio titulo="Sem contas no período" />
      ) : r.carregando && !r.dados ? (
        <Skeleton altura={240} />
      ) : r.dados ? (
        <>
          <dl className="contabil-resumo lista-def">
            <div><dt>Saldo anterior</dt><dd>{saldo(r.dados.saldo_anterior, nat)}</dd></div>
            <div><dt>Débitos</dt><dd><Moeda v={r.dados.debitos} /></dd></div>
            <div><dt>Créditos</dt><dd><Moeda v={r.dados.creditos} /></dd></div>
            <div><dt>Saldo final</dt><dd>{saldo(r.dados.saldo_final, nat)}</dd></div>
          </dl>
          {r.dados.linhas.length === 0 ? (
            <Vazio titulo="Sem movimento no período" icone="conferido" />
          ) : (
            <div className="tabela-rolagem contabil-rolagem">
              <table className="tabela contabil-tabela">
                <thead>
                  <tr>
                    <th>Data</th>
                    <th>Histórico</th>
                    <th>Contrapartida</th>
                    <th className="num">Débito</th>
                    <th className="num">Crédito</th>
                    <th className="num">Saldo</th>
                  </tr>
                </thead>
                <tbody>
                  {r.dados.linhas.map((l, i) => (
                    <tr key={i}>
                      <td className="contabil-data">{data(l.data)}</td>
                      <td>{l.historico}</td>
                      <td className="suave">{l.contrapartida}</td>
                      <td className="num">{l.debito ? <Moeda v={l.debito} /> : ""}</td>
                      <td className="num">{l.credito ? <Moeda v={l.credito} /> : ""}</td>
                      <td className="num">{saldo(l.saldo, nat)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {(!r.dados.linhas_completas || r.dados.total_linhas > r.dados.linhas.length) && (
            <p className="suave">
              Mostrando as primeiras {inteiro(r.dados.linhas.length)} linhas. Os totais acima consideram o período inteiro;
              diminua o período para ver o resto.
            </p>
          )}
        </>
      ) : null}
    </Cartao>
  );
}

const POR_PAGINA = 200;

function PainelDiario({ cliente, de, ate, aoAbrir }: { cliente: number; de: string; ate: string; aoAbrir: (codigo: string) => void }) {
  const [inicio, setInicio] = useState(0);
  const [chave, setChave] = useState(`${de}|${ate}`);
  if (chave !== `${de}|${ate}`) {
    setChave(`${de}|${ate}`);
    setInicio(0);
  }
  const d = useAssincrono(() => api.diario(cliente, de, ate, inicio), [cliente, de, ate, inicio]);
  return (
    <Cartao titulo={d.dados ? `Diário · ${qtd(d.dados.total, "lançamento", "lançamentos")}` : "Diário"}>
      {d.erro && <CaixaErro mensagem={d.erro} aoTentar={d.recarregar} />}
      {d.carregando && !d.dados ? (
        <Skeleton altura={240} />
      ) : d.dados && d.dados.lancamentos.length === 0 ? (
        <Vazio titulo="Sem lançamentos no período" />
      ) : d.dados ? (
        <>
          <div className="tabela-rolagem contabil-rolagem">
            <table className="tabela contabil-tabela contabil-diario">
              <thead>
                <tr>
                  <th className="num">Nº</th>
                  <th>Data</th>
                  <th>Conta</th>
                  <th className="num">Débito</th>
                  <th className="num">Crédito</th>
                </tr>
              </thead>
              {d.dados.lancamentos.map((l) => (
                <tbody key={l.numero}>
                  <tr className="contabil-historico">
                    <td className="num suave">{l.numero}</td>
                    <td className="contabil-data">{data(l.data)}</td>
                    <td colSpan={3}>
                      <span className="suave">{EVENTO[l.evento] ?? l.evento} · </span>
                      {l.historico}
                    </td>
                  </tr>
                  {l.partidas.map((p, i) => (
                    <tr key={i}>
                      <td />
                      <td />
                      <td className={p.credito ? "contabil-credito" : ""}>
                        <button type="button" className="link" onClick={() => aoAbrir(p.conta)}>
                          <span className="contabil-codigo">{p.conta}</span> {p.nome}
                        </button>
                      </td>
                      <td className="num">{p.debito ? <Moeda v={p.debito} /> : ""}</td>
                      <td className="num">{p.credito ? <Moeda v={p.credito} /> : ""}</td>
                    </tr>
                  ))}
                </tbody>
              ))}
            </table>
          </div>
          {d.dados.total > POR_PAGINA && (
            <div className="paginacao">
              <button type="button" className="btn btn-sec btn-sm" disabled={inicio === 0} onClick={() => setInicio(Math.max(0, inicio - POR_PAGINA))}>
                Anteriores
              </button>
              <span className="suave">
                {inteiro(inicio + 1)}–{inteiro(Math.min(inicio + POR_PAGINA, d.dados.total))} de {inteiro(d.dados.total)}
              </span>
              <button type="button" className="btn btn-sec btn-sm" disabled={inicio + POR_PAGINA >= d.dados.total} onClick={() => setInicio(inicio + POR_PAGINA)}>
                Próximos
              </button>
            </div>
          )}
        </>
      ) : null}
    </Cartao>
  );
}

/** Exportação para o Domínio: de-para das contas (uma vez por cliente) e o arquivo do mês. */
function PainelDominio({ cliente, competencia }: { cliente: number; competencia: string }) {
  const p = useAssincrono(() => api.dominio(cliente, competencia), [cliente, competencia]);
  const [codigos, setCodigos] = useState<Record<string, string>>({});
  const [ocupado, setOcupado] = useState<"salvar" | "baixar" | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [salvo, setSalvo] = useState(false);
  const d: PreparoDominio | null = p.dados;
  const codigo = (conta: string, atual: string | null) => codigos[conta] ?? atual ?? "";
  const alterados = d ? d.contas.filter((c) => codigos[c.conta] !== undefined && codigos[c.conta] !== (c.codigo_dominio ?? "")) : [];

  async function salvar() {
    if (!d) return;
    setOcupado("salvar");
    setErro(null);
    try {
      // as que mudaram de nome vão junto: confirmar o código grava o nome novo
      const itens = d.contas
        .filter((c) => codigos[c.conta] !== undefined || c.mudou)
        .map((c) => ({ conta: c.conta, nome: c.nome, codigo: codigo(c.conta, c.codigo_dominio).trim() }));
      await api.salvarDeparaDominio(cliente, itens);
      setCodigos({});
      setSalvo(true);
      toast.success("Códigos do Domínio salvos");
      p.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(null);
    }
  }

  async function baixar() {
    if (!d) return;
    setOcupado("baixar");
    setErro(null);
    try {
      const cnpj = documentoFiscal(d.cnpj);
      await api.exportarDominio(cliente, competencia, `dominio-${cnpj}-${competencia}.txt`);
      p.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(null);
    }
  }

  if (p.erro) return <CaixaErro mensagem={p.erro} aoTentar={p.recarregar} />;
  if (!d) return <Skeleton altura={320} />;
  const sem = d.contas.filter((c) => !c.codigo_dominio || c.mudou).length;
  const anterior = d.ja_exportado[0];
  return (
    <div className="pilha">
      <Cartao titulo={`Arquivo de ${competenciaLonga(competencia)} para o Domínio`}>
        <div className="dominio-resumo">
          <div>
            <span className="tile-rotulo">Lançamentos</span>
            <strong>{inteiro(d.lancamentos)}</strong>
          </div>
          <div>
            <span className="tile-rotulo">Lotes no arquivo</span>
            <strong>{inteiro(d.lotes)}</strong>
          </div>
          <div>
            <span className="tile-rotulo">Total</span>
            <strong>{moeda(d.total)}</strong>
          </div>
          <div>
            <span className="tile-rotulo">Fechamento</span>
            <strong>{d.fechamento === "revisado" ? `revisado em ${data(d.revisado_em ?? "")}` : d.fechamento ? "gerado, sem revisão" : "não gerado"}</strong>
          </div>
        </div>
        {d.pronto ? (
          <p className="dominio-status dominio-ok">
            <Badge tom="bom">Pronto</Badge> Fechamento revisado, CNPJ e todas as contas com código do Domínio.
          </p>
        ) : (
          <ul className="dominio-pendencias">
            {d.pendencias.map((t) => (
              <li key={t}>{t[0].toUpperCase() + t.slice(1)}.</li>
            ))}
          </ul>
        )}
        {anterior && (
          <p className="dominio-status dominio-aviso">
            <Badge tom="atencao">Já exportado</Badge> Este mês saiu em {dataHora(anterior.gerado_em)}
            {anterior.gerado_por ? ` por ${anterior.gerado_por}` : ""} ({inteiro(anterior.lotes)} lotes, {moeda(anterior.total)}). Importar de novo duplica os lançamentos no Domínio.
          </p>
        )}
        {d.avisos.map((a) => (
          <p key={a} className="suave dominio-nota">{a}</p>
        ))}
        {d.abertura_fora > 0 && <p className="suave dominio-nota">Saldos de abertura ficam fora: no Domínio, o saldo já existe.</p>}
        <div className="acoes-linha">
          {d.fechamento !== "revisado" && (
            <Link to={`/fechamento?competencia=${competencia}`} className="btn btn-pri">{d.fechamento ? "Revisar o fechamento" : "Gerar o fechamento"}</Link>
          )}
          <button type="button" className={`btn ${d.pronto ? "btn-pri" : "btn-sec"}`} disabled={!d.pronto || ocupado !== null} onClick={baixar}>
            {ocupado === "baixar" ? <Spinner rotulo="Gerando…" /> : "Baixar arquivo para o Domínio"}
          </button>
        </div>
        {erro && <CaixaErro mensagem={erro} />}
        <details className="dominio-como">
          <summary>Como importar no Domínio</summary>
          <ol>
            <li>No Domínio, confira se {competenciaLonga(competencia)} ainda não tem esses lançamentos: importar duas vezes duplica.</li>
            <li>Utilitários → Importação → Importação Padrão, leiaute "Domínio Sistemas com Separador", conjunto de lançamentos contábeis em lote.</li>
            <li>Escolha o arquivo baixado e confira o total importado: {moeda(d.total)} em {qtd(d.lotes, "lançamento", "lançamentos")}.</li>
          </ol>
          <p className="suave">Leiaute "Domínio Sistemas com Separador", um lote por par débito/crédito.</p>
          <p className="suave">O caminho do menu pode variar com a versão do Domínio. Na primeira importação, faça numa empresa de teste.</p>
        </details>
      </Cartao>

      <details className="recolhe" open={sem > 0 || salvo || Object.keys(codigos).length > 0}>
        <summary><h2>Código de cada conta no Domínio</h2> {sem > 0 ? <Badge tom="atencao">{inteiro(sem)} sem código</Badge> : <span className="suave">todas com código</span>}</summary>
        <p className="suave">O código reduzido, uma vez por cliente. Se a conta mudar de nome ou de grupo, pede de novo.</p>
        <div className="tabela-rolagem">
          <table className="tabela tabela-compacta dominio-tabela">
            <thead>
              <tr>
                <th>Conta na Ledvia</th>
                <th className="num dominio-mov">Débitos</th>
                <th className="num dominio-mov">Créditos</th>
                <th>Código no Domínio</th>
              </tr>
            </thead>
            <tbody>
              {d.contas.map((c) => (
                <tr key={c.conta}>
                  <td>
                    <span className="contabil-codigo">{c.conta}</span> {c.nome}
                    {c.a_classificar && <Badge tom="atencao">a classificar</Badge>}
                    {c.mudou && <Badge tom="atencao">mudou de nome</Badge>}
                  </td>
                  <td className="num dominio-mov">{c.debitos ? <Moeda v={c.debitos} /> : ""}</td>
                  <td className="num dominio-mov">{c.creditos ? <Moeda v={c.creditos} /> : ""}</td>
                  <td>
                    <input
                      className="dominio-codigo"
                      inputMode="numeric"
                      aria-label={`Código no Domínio de ${c.nome}`}
                      placeholder="Ex.: 55"
                      value={codigo(c.conta, c.codigo_dominio)}
                      onChange={(e) => {
                        setSalvo(false);
                        setCodigos({ ...codigos, [c.conta]: e.target.value });
                      }}
                    />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className="acoes-linha">
          <button type="button" className={`btn ${d.fechamento === "revisado" && !d.pronto ? "btn-pri" : "btn-sec"}`} disabled={ocupado !== null || (alterados.length === 0 && !d.contas.some((c) => c.mudou))} onClick={salvar}>
            {ocupado === "salvar" ? <Spinner rotulo="Salvando…" /> : "Salvar códigos"}
          </button>
          {salvo && alterados.length === 0 && <span className="suave">Códigos salvos.</span>}
        </div>
      </details>
    </div>
  );
}
