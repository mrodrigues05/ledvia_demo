import { useEffect, useState } from "react";
import { ErroApi, api, textoErro, type Cenario, type Simulacao } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaAnterior, moeda, pct } from "../format";
import { useAcesso } from "../components/Acesso";
import { Icone } from "../components/Icone";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Spinner } from "../components/ui";

const ANEXOS: [string, string][] = [
  ["I", "I · Comércio"],
  ["II", "II · Indústria"],
  ["III", "III · Serviços (instalação, manutenção, agências...)"],
  ["IV", "IV · Serviços (limpeza, vigilância, obras, advocacia)"],
  ["V", "V · Serviços (tecnologia, engenharia, auditoria...)"],
];

/** Impostos (DAS do Simples) e simulação "e se". Toda conta é do motor; a tela só mostra. */
export function Cenarios() {
  const { cliente, selecao } = useEstado();
  const [comp, setComp] = useState(competenciaAnterior());
  if (selecao === "todos") return <PrecisaCliente titulo="Impostos e cenários" />;
  if (!cliente) return null;
  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Impostos e cenários</h1>
          <p className="suave">{cliente.nome} · estimativas calculadas pelo motor a partir da DRE do mês</p>
        </div>
        <SeletorCompetencia valor={comp} aoMudar={setComp} />
      </header>
      <Simples key={`s-${cliente.id}`} id={cliente.id} comp={comp} />
      <ESe key={`e-${cliente.id}`} id={cliente.id} comp={comp} />
    </div>
  );
}

function Simples({ id, comp }: { id: number; comp: string }) {
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const [folha, setFolha] = useState<string>("");
  const folhaNum = folha.trim() ? Number(folha.replace(/\./g, "").replace(",", ".")) : null;
  const e = useAssincrono(() => api.simples(id, comp, folhaNum != null && !Number.isNaN(folhaNum) ? folhaNum : null), [id, comp, folhaNum]);
  const semAnexo = e.erro && e.erro.toLowerCase().includes("anexo");
  const [editando, setEditando] = useState(false);

  return (
    <Cartao
      titulo={<>DAS do Simples Nacional <Badge tom="info" semIcone>estimativa</Badge></>}
      acao={!ehCliente && !editando && !semAnexo ? <button type="button" className="btn btn-sec btn-sm" onClick={() => setEditando(true)}>Dados tributários</button> : undefined}
    >
      {(editando || (semAnexo && !ehCliente)) && (
        <Tributacao id={id} atual={e.dados} aoSalvar={() => { setEditando(false); e.recarregar(); }} aoCancelar={semAnexo ? undefined : () => setEditando(false)} />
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
            </div>
            <dl className="lista-def">
              <div><dt>Receita bruta do mês</dt><dd>{moeda(e.dados.receita_mes)}</dd></div>
              <div><dt>RBT12</dt><dd>{moeda(e.dados.rbt12)}</dd></div>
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

function Deslizante({ rotulo, valor, aoMudar, min = -50, max = 50 }: { rotulo: string; valor: number; aoMudar: (v: number) => void; min?: number; max?: number }) {
  return (
    <label className="deslizante">
      <span>
        {rotulo} <strong>{valor > 0 ? "+" : ""}{valor}%</strong>
      </span>
      <input type="range" min={min} max={max} step={1} value={valor} onChange={(e) => aoMudar(Number(e.target.value))} />
    </label>
  );
}

function ESe({ id, comp }: { id: number; comp: string }) {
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
                  <span className="suave">Ponto de equilíbrio</span>
                  <strong>{sim.ponto_equilibrio != null ? moeda(sim.ponto_equilibrio) : "—"}</strong>
                  <small className="suave">receita bruta que zera o resultado</small>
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
