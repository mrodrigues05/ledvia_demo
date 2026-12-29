import { useEffect, useState } from "react";
import { toast } from "sonner";
import { ErroApi, api, textoErro, type Cenario, type Simulacao, type SimulacaoReforma } from "../api";
import { LOCAL } from "../local/servidor";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaAnterior, moeda, pct } from "../format";
import { useAcesso } from "../components/Acesso";
import { AvisoPrevia, useMesAprovado } from "../components/MesAprovado";
import { DasSeparado } from "../components/DasSeparado";
import { CompararRegimes } from "../components/CompararRegimes";
import { Presumido } from "../components/Presumido";
import { Mei } from "../components/Mei";
import { AvisosDaConta, SeloRegra } from "../components/AvisoRegra";
import { ANEXOS } from "../components/anexos";
import { Icone } from "../components/Icone";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Spinner } from "../components/ui";

/** A simulação da reforma vale para o ano das alíquotas: a competência do selo é o ano inteiro. */
const anoSimulado = (ano: number) => ({ de: `${ano}-01`, ate: `${ano}-12` });

/** Impostos (DAS do Simples) e simulação "e se". Toda conta é do motor; a tela só mostra. */
export function Cenarios() {
  const { cliente, selecao, recarregarClientes } = useEstado();
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const mes = useMesAprovado();
  const [escolha, setComp] = useState("");
  // salvar os dados tributários num cartão recalcula os outros
  const [versao, setVersao] = useState(0);
  const mudou = () => {
    setVersao((v) => v + 1);
    // sem regime no cadastro, informar o anexo pode defini-lo (versão local)
    if (!cliente?.regime_tributario) void recarregarClientes();
  };
  const comp = escolha || (mes.pronto && (mes.ultimo || competenciaAnterior())) || "";
  if (selecao === "todos") return <PrecisaCliente titulo="Impostos e cenários" />;
  if (!cliente || !comp) return null;
  return (
    <div className="pagina pagina-analise">
      <header className="pagina-cab">
        <div>
          <p className="analise-sobre">{cliente.nome} · {ehCliente ? "E se…" : "Impostos e cenários"}</p>
          <h1>{ehCliente ? "E se…" : "Impostos e cenários"}</h1>
          <p className="suave">Estimativas calculadas a partir do resultado do mês</p>
        </div>
        <SeletorCompetencia valor={comp} aoMudar={setComp} />
      </header>
      {mes.previa(comp) && <AvisoPrevia comp={comp} />}
      {/* o DAS só existe no Simples; sem regime informado, o cartão pede o anexo */}
      {cliente.regime_tributario == null || cliente.regime_tributario === "simples_nacional" ? (
        <Simples key={`s-${cliente.id}`} id={cliente.id} comp={comp} aoSalvar={mudou} />
      ) : cliente.regime_tributario === "lucro_presumido" ? (
        <Presumido key={`p-${cliente.id}`} id={cliente.id} comp={comp} previa={mes.previa} versao={versao} aoSalvar={mudou} />
      ) : cliente.regime_tributario === "mei" ? (
        <Mei key={`m-${cliente.id}`} id={cliente.id} comp={comp} versao={versao} aoSalvar={mudou} />
      ) : (
        <Cartao titulo="Impostos">
          <p className="suave">
            {cliente.nome} está no {cliente.regime_tributario === "lucro_real" ? "Lucro Real" : "regime informado"}.
            A estimativa deste regime ainda não está no motor (hoje: Simples Nacional, Lucro Presumido e MEI). Os cenários abaixo valem para qualquer regime.
          </p>
        </Cartao>
      )}
      {!LOCAL && !ehCliente && cliente.regime_tributario === "simples_nacional" && <DasSeparado key={`d-${cliente.id}`} id={cliente.id} comp={comp} />}
      {!LOCAL && !ehCliente && cliente.regime_tributario === "simples_nacional" && <Reforma key={`r-${cliente.id}`} id={cliente.id} comp={comp} />}
      {!ehCliente && (cliente.regime_tributario === "simples_nacional" || cliente.regime_tributario === "lucro_presumido") && (
        <CompararRegimes key={`c-${cliente.id}`} id={cliente.id} comp={comp} previa={mes.previa} versao={versao} aoSalvar={mudou} />
      )}
      <ESe key={`e-${cliente.id}`} id={cliente.id} comp={comp} />
    </div>
  );
}

function Simples({ id, comp, aoSalvar }: { id: number; comp: string; aoSalvar: () => void }) {
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const [folha, setFolha] = useState<string>("");
  const folhaNum = folha.trim() ? Number(folha.replace(/\./g, "").replace(",", ".")) : null;
  const e = useAssincrono(() => api.simples(id, comp, folhaNum != null && !Number.isNaN(folhaNum) ? folhaNum : null), [id, comp, folhaNum]);
  const semAnexo = e.erro && e.erro.toLowerCase().includes("anexo");
  const [editando, setEditando] = useState(false);
  const regras = e.dados?.fator_r ? ["simples_das", "fator_r"] : ["simples_das"];

  return (
    <Cartao
      titulo={<>DAS do Simples Nacional <Badge tom="info" semIcone>estimativa</Badge></>}
      acao={!ehCliente && !editando && !semAnexo ? <button type="button" className="btn btn-sec btn-sm" onClick={() => setEditando(true)}>Dados tributários</button> : undefined}
    >
      {(editando || (semAnexo && !ehCliente)) && (
        <Tributacao id={id} atual={e.dados} aoSalvar={() => { setEditando(false); e.recarregar(); aoSalvar(); }} aoCancelar={semAnexo ? undefined : () => setEditando(false)} />
      )}
      {semAnexo && ehCliente && <p className="suave">O escritório ainda não informou o anexo do Simples Nacional da empresa.</p>}
      {e.erro && !semAnexo && <CaixaErro mensagem={e.erro} aoTentar={e.recarregar} />}
      {e.carregando && !e.dados && !e.erro && <Skeleton altura={120} />}
      {e.dados && !semAnexo && (
        <div className="das">
          <div className="das-numeros">
            <div className="das-destaque">
              <span className="suave">DAS estimado de {competencia(e.dados.competencia)}</span>
              <strong>{moeda(e.dados.das_estimado)}</strong>
              <SeloRegra formulas={regras} cliente={ehCliente} competencia={e.dados.competencia} afetadas={e.dados.regras_afetadas} />
            </div>
            <dl className="lista-def">
              <div><dt>Receita bruta do mês</dt><dd>{moeda(e.dados.receita_mes)}</dd></div>
              <div><dt>{ehCliente ? "Vendas em 12 meses" : "Receita bruta em 12 meses (RBT12)"}</dt><dd>{moeda(e.dados.rbt12)}</dd></div>
              <div><dt>Anexo aplicado · faixa</dt><dd>{e.dados.anexo_aplicado} · {e.dados.faixa}ª</dd></div>
              <div className="forte"><dt>Alíquota efetiva</dt><dd>{(e.dados.aliquota_efetiva * 100).toFixed(2).replace(".", ",")}%</dd></div>
            </dl>
          </div>
          {e.dados.fator_r && (
            <div className="das-fator">
              <label className="campo">
                <span>Folha de 12 meses (opcional, R$)</span>
                <input
                  inputMode="decimal"
                  placeholder={moeda(e.dados.fator_r.folha_12m)}
                  value={folha}
                  onChange={(ev) => setFolha(ev.target.value)}
                />
                <small className="suave">
                  {e.dados.fator_r.informada
                    ? "Usando a folha informada."
                    : e.dados.fator_r.categorias_folha.length
                      ? `Somada de: ${e.dados.fator_r.categorias_folha.join(", ")}.`
                      : "Nenhuma categoria de folha encontrada."}
                </small>
              </label>
            </div>
          )}
          <h4>Como o motor calculou</h4>
          <ol className="das-passos">
            {e.dados.passos.map((p, i) => <li key={i}>{p}</li>)}
          </ol>
          {e.dados.avisos.length > 0 && (
            <ul className="das-avisos">
              {e.dados.avisos.map((a, i) => <li key={i}><Icone nome="info" tamanho={13} /> {a}</li>)}
            </ul>
          )}
          <AvisosDaConta formulas={regras} cliente={ehCliente} competencia={e.dados.competencia} afetadas={e.dados.regras_afetadas} />
        </div>
      )}
    </Cartao>
  );
}

function Tributacao({ id, atual, aoSalvar, aoCancelar }: { id: number; atual: { anexo_configurado: string; fator_r: unknown } | null; aoSalvar: () => void; aoCancelar?: () => void }) {
  const [anexo, setAnexo] = useState(atual?.anexo_configurado ?? "");
  const [fatorR, setFatorR] = useState(!!atual?.fator_r);
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  async function salvar() {
    setOcupado(true);
    setErro(null);
    try {
      await api.salvarTributacao(id, anexo || null, fatorR);
      aoSalvar();
      toast.success("Dados tributários salvos");
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  return (
    <div className="tributacao">
      <p className="suave">Informe o anexo do Simples Nacional da atividade principal. Marque o fator R quando a atividade pode ir do Anexo V para o III conforme a folha.</p>
      <div className="acoes-linha">
        <label className="campo">
          <span>Anexo</span>
          <select value={anexo} onChange={(e) => setAnexo(e.target.value)}>
            <option value="">Não informado</option>
            {ANEXOS.map(([v, r]) => <option key={v} value={v}>{r}</option>)}
          </select>
        </label>
        <label className="papel-opcao">
          <input type="checkbox" checked={fatorR} onChange={(e) => setFatorR(e.target.checked)} /> Sujeita ao fator R
        </label>
        <button type="button" className="btn btn-pri btn-sm" onClick={salvar} disabled={ocupado}>
          {ocupado ? <Spinner rotulo="Salvando…" /> : "Salvar"}
        </button>
        {aoCancelar && <button type="button" className="btn btn-sec btn-sm" onClick={aoCancelar}>Cancelar</button>}
      </div>
      {erro && <CaixaErro mensagem={erro} />}
    </div>
  );
}

const INDICACAO: Record<SimulacaoReforma["indicacao"], { rotulo: string; tom: "bom" | "atencao" | "info" }> = {
  ficar_no_das: { rotulo: "Ficar no DAS", tom: "info" },
  optar_por_fora: { rotulo: "Optar por fora", tom: "bom" },
  avaliar_com_clientes: { rotulo: "Avaliar com os clientes", tom: "atencao" },
  confirmar_vendas: { rotulo: "Confirmar os compradores", tom: "atencao" },
};

const numeroBr = (t: string) => (t.trim() ? Number(t.replace(",", ".")) : null);

/** Reforma tributária: IBS/CBS dentro do DAS ou por fora. O motor faz a conta e cita a lei. */
function Reforma({ id, comp }: { id: number; comp: string }) {
  const [b2b, setB2b] = useState(50);
  const [b2bMexido, setB2bMexido] = useState(false);
  const [cbs, setCbs] = useState("");
  const [ibs, setIbs] = useState("");
  const [consulta, setConsulta] = useState<{ b2b: number | null; cbs: number | null; ibs: number | null }>({ b2b: null, cbs: null, ibs: null });
  const [aberto, setAberto] = useState<"conta" | "lei" | null>(null);
  useEffect(() => {
    const t = setTimeout(() => {
      const c = numeroBr(cbs);
      const i = numeroBr(ibs);
      setConsulta({ b2b: b2bMexido ? b2b : null, cbs: c != null && !Number.isNaN(c) ? c : null, ibs: i != null && !Number.isNaN(i) ? i : null });
    }, 250);
    return () => clearTimeout(t);
  }, [b2b, b2bMexido, cbs, ibs]);
  const r = useAssincrono(() => api.reforma(id, comp, consulta), [id, comp, consulta]);
  const s = r.dados;
  const ind = s ? INDICACAO[s.indicacao] : null;
  // sem mexer no deslizante, a conta usa o meio da faixa dos compradores
  const parte = b2bMexido || !s ? b2b : Math.round(s.fracao_b2b * 100);
  const p = (v: number, casas = 2) => `${(v * 100).toFixed(casas).replace(".", ",")}%`;

  return (
    <Cartao titulo={<>Reforma tributária: IBS/CBS no DAS ou por fora <Badge tom="info" semIcone>{s?.parametros.ano ?? 2027}</Badge> {r.carregando && s && <Spinner />}</>}>
      {r.erro && (r.erro.toLowerCase().includes("anexo") ? <p className="suave">Informe o anexo do Simples em “Dados tributários” para simular.</p> : <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />)}
      {r.carregando && !s && !r.erro && <Skeleton altura={160} />}
      {s && ind && (
        <div className="ese">
          <div className="ese-controles">
            <label className="deslizante">
              <span>Vendas a empresas que tomam crédito <strong>{parte}%</strong></span>
              <input type="range" min={0} max={100} step={10} value={parte} onChange={(e) => { setB2b(Number(e.target.value)); setB2bMexido(true); }} />
              {!b2bMexido && <small className="suave">Estimada pelos compradores. Quem está no Simples não toma crédito cheio: confirme o regime dos maiores e ajuste.</small>}
            </label>
            <div className="reforma-aliquotas">
              <label className="campo"><span>CBS (%)</span><input inputMode="decimal" placeholder={p(s.parametros.cbs).replace("%", "")} value={cbs} onChange={(e) => setCbs(e.target.value)} /></label>
              <label className="campo"><span>IBS (%)</span><input inputMode="decimal" placeholder={p(s.parametros.ibs).replace("%", "")} value={ibs} onChange={(e) => setIbs(e.target.value)} /></label>
            </div>
            <small className="suave">Anexo {s.anexo}, faixa {s.faixa}: alíquota efetiva {p(s.aliquota_efetiva)}; CBS+IBS ficam com {p(s.fatia_cbs_ibs)} do DAS.</small>
          </div>
          <div>
            <div className="ese-cards">
              <div>
                <span className="suave">{s.dentro.nome}: custo em 12 meses</span>
                <strong>{moeda(s.dentro.custo_empresa)}</strong>
                <small className="suave">crédito dos clientes, com {parte}%: {moeda(s.dentro.credito_clientes)}</small>
              </div>
              <div>
                <span className="suave">{s.por_fora.nome}: custo em 12 meses</span>
                <strong>{moeda(s.por_fora.custo_empresa)}</strong>
                <small className="suave">crédito dos clientes, com {parte}%: {moeda(s.por_fora.credito_clientes)}</small>
              </div>
            </div>
            <p className="reforma-indicacao"><Badge tom={ind.tom}>{ind.rotulo}</Badge> <SeloRegra formulas={["reforma_das_ou_por_fora"]} competencia={anoSimulado(s.parametros.ano)} /> {s.resumo}</p>
            <div className="acoes-linha">
              <button type="button" className="link" onClick={() => setAberto(aberto === "conta" ? null : "conta")}>{aberto === "conta" ? "Fechar a conta" : "Ver a conta"}</button>
              <button type="button" className="link" onClick={() => setAberto(aberto === "lei" ? null : "lei")}>{aberto === "lei" ? "Fechar a legislação" : `Legislação citada (${s.legislacao.length})`}</button>
            </div>
            {aberto === "conta" && (
              <div className="oport-conta">
                <ol>{s.passos.map((x, i) => <li key={i}>{x}</li>)}</ol>
                <ul>{s.premissas.map((x, i) => <li key={i}>{x}</li>)}</ul>
                <AvisosDaConta formulas={["reforma_das_ou_por_fora"]} competencia={anoSimulado(s.parametros.ano)} />
              </div>
            )}
            {aberto === "lei" && (
              <ul className="reforma-lei">
                {s.legislacao.map((l, i) => (
                  <li key={i}>
                    <a href={l.link} target="_blank" rel="noreferrer"><strong>{l.norma}, {l.dispositivo}</strong></a>
                    <span>{l.resumo}</span>
                  </li>
                ))}
                <li className="suave">Resumos nossos, não o texto da lei. Confira com um especialista tributário antes de recomendar.</li>
              </ul>
            )}
          </div>
        </div>
      )}
    </Cartao>
  );
}

function Deslizante({ rotulo, valor, aoMudar, min = -50, max = 50 }: { rotulo: string; valor: number; aoMudar: (v: number) => void; min?: number; max?: number }) {
  return (
    <label className="deslizante">
      <span>
        {rotulo} <strong>{valor > 0 ? "+" : ""}{valor}%</strong>
      </span>
      <input type="range" min={min} max={max} step={5} value={valor} onChange={(e) => aoMudar(Number(e.target.value))} />
    </label>
  );
}

function ESe({ id, comp }: { id: number; comp: string }) {
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const [receita, setReceita] = useState(0);
  const [acompanham, setAcompanham] = useState(true);
  const [custos, setCustos] = useState(0);
  const [despesas, setDespesas] = useState(0);
  const [novaDespesa, setNovaDespesa] = useState("");
  const [sim, setSim] = useState<Simulacao | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [calculando, setCalculando] = useState(false);

  useEffect(() => {
    const nova = Number(novaDespesa.replace(/\./g, "").replace(",", ".")) || 0;
    const cenario: Cenario = {
      receita_pct: receita / 100,
      custos_acompanham_receita: acompanham,
      ajustes: [
        ...(custos ? [{ grupo: "custos", pct: custos / 100 }] : []),
        ...(despesas || nova ? [{ grupo: "despesas_operacionais", pct: despesas / 100, valor: nova }] : []),
      ],
    };
    let vivo = true;
    const t = setTimeout(async () => {
      setCalculando(true);
      try {
        const r = await api.simular(id, comp, cenario);
        if (vivo) { setSim(r); setErro(null); }
      } catch (e) {
        if (vivo) setErro(e instanceof ErroApi ? e.message : textoErro(e));
      } finally {
        if (vivo) setCalculando(false);
      }
    }, 250);
    return () => { vivo = false; clearTimeout(t); };
  }, [id, comp, receita, acompanham, custos, despesas, novaDespesa]);

  const zerar = () => { setReceita(0); setCustos(0); setDespesas(0); setNovaDespesa(""); setAcompanham(true); };
  const dif = sim ? sim.resultado_simulado - sim.resultado_base : 0;

  return (
    <Cartao titulo={<>E se…? {calculando && <Spinner />}</>} acao={<button type="button" className="btn btn-sec btn-sm" onClick={zerar}>Zerar</button>}>
      <div className="ese">
        <div className="ese-controles">
          <Deslizante rotulo="Receita" valor={receita} aoMudar={setReceita} />
          <label className="papel-opcao">
            <input type="checkbox" checked={acompanham} onChange={(e) => setAcompanham(e.target.checked)} /> Deduções e custos acompanham a receita
          </label>
          <Deslizante rotulo="Custos (além disso)" valor={custos} aoMudar={setCustos} />
          <Deslizante rotulo="Despesas operacionais" valor={despesas} aoMudar={setDespesas} />
          <label className="campo">
            <span>Nova despesa fixa no mês (R$)</span>
            <input inputMode="decimal" placeholder="0,00" value={novaDespesa} onChange={(e) => setNovaDespesa(e.target.value)} />
          </label>
        </div>
        <div className="ese-resultado">
          {erro && <CaixaErro mensagem={erro} />}
          {!sim && !erro && <Skeleton altura={160} />}
          {sim && (
            <>
              <div className="ese-cards">
                <div>
                  <span className="suave">Resultado</span>
                  <strong className={sim.resultado_simulado < 0 ? "negativo" : undefined}>{moeda(sim.resultado_simulado)}</strong>
                  <small className={dif > 0 ? "positivo" : dif < 0 ? "negativo" : "suave"}>
                    {dif === 0 ? "igual ao mês real" : `${dif > 0 ? "▲ +" : "▼ "}${moeda(dif)} vs real`}
                  </small>
                </div>
                <div>
                  <span className="suave">Margem</span>
                  <strong>{pct(sim.margem_simulada)}</strong>
                  <small className="suave">real {pct(sim.margem_base)}</small>
                </div>
                <div>
                  <span className="suave">{ehCliente ? "Quanto vender para empatar" : "Ponto de equilíbrio do mês"}</span>
                  <strong>{sim.ponto_equilibrio != null ? moeda(sim.ponto_equilibrio) : "—"}</strong>
                  <small className="suave">com os custos deste mês</small>
                </div>
                {sim.das_simulado != null && (
                  <div>
                    <span className="suave">DAS estimado</span>
                    <strong>{moeda(sim.das_simulado)}</strong>
                    <small className="suave">real {moeda(sim.das_base)}</small>
                  </div>
                )}
              </div>
              <div className="tabela-rolagem">
                <table className="tabela">
                  <thead>
                    <tr><th>Grupo</th><th className="num">Real</th><th className="num">Cenário</th><th className="num">Diferença</th></tr>
                  </thead>
                  <tbody>
                    {sim.linhas.map((l) => (
                      <tr key={l.grupo}>
                        <td>{l.rotulo}</td>
                        <td className="num suave">{moeda(l.base)}</td>
                        <td className="num">{moeda(l.simulado)}</td>
                        <td className="num">{l.diferenca === 0 ? "—" : moeda(l.diferenca)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <ul className="das-avisos">
                {sim.premissas.map((p, i) => <li key={i}><Icone nome="formula" tamanho={13} /> {p}</li>)}
              </ul>
            </>
          )}
        </div>
      </div>
    </Cartao>
  );
}
