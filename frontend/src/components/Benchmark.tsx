import { useState } from "react";
import { api, textoErro, type Benchmark as Dados, type IndicadorBenchmark } from "../api";
import { useAssincrono } from "../hooks";
import { competenciaLonga, moeda, pct } from "../format";
import { Badge, Skeleton, Spinner } from "./ui";

const NIVEL: Record<string, string> = { subclasse: "mesma subclasse", classe: "mesma classe", grupo: "mesmo grupo", divisao: "mesma divisão" };

/** Faixa do grupo (p25 a p75), traço na mediana e ponto na empresa. */
function Faixa({ i }: { i: IndicadorBenchmark }) {
  const vals = [i.p25, i.p75, i.mediana, i.empresa];
  const min = Math.min(...vals);
  const max = Math.max(...vals);
  const folga = (max - min) * 0.15 || 0.01;
  const ini = min - folga;
  const amp = max + folga - ini;
  const x = (v: number) => `${((v - ini) / amp) * 100}%`;
  const pior = i.impacto_mensal !== null;
  return (
    <div
      className="bm-faixa"
      role="img"
      aria-label={`${i.rotulo}: empresa ${pct(i.empresa)}, mediana ${pct(i.mediana)}, metade do grupo entre ${pct(i.p25)} e ${pct(i.p75)}`}
      title={`Empresa ${pct(i.empresa)} · mediana ${pct(i.mediana)} · metade do grupo entre ${pct(Math.min(i.p25, i.p75))} e ${pct(Math.max(i.p25, i.p75))}`}
    >
      <span className="bm-trilho" />
      <span className="bm-quartis" style={{ left: x(Math.min(i.p25, i.p75)), width: `calc(${x(Math.max(i.p25, i.p75))} - ${x(Math.min(i.p25, i.p75))})` }} />
      <span className="bm-mediana" style={{ left: x(i.mediana) }} />
      <span className={`bm-ponto${pior ? " pior" : ""}`} style={{ left: x(i.empresa) }} />
    </div>
  );
}

function Linha({ i }: { i: IndicadorBenchmark }) {
  const [aberto, setAberto] = useState(false);
  return (
    <li className="bm-linha">
      <div className="bm-topo">
        <strong>{i.rotulo}</strong>
        <Faixa i={i} />
        <span className="bm-valores num">
          {pct(i.empresa)} <span className="suave">· mediana {pct(i.mediana)}</span>
        </span>
        <span className="bm-impacto num">
          {i.impacto_mensal !== null ? (
            <strong className="negativo">{moeda(i.impacto_mensal)}/mês</strong>
          ) : (
            <span className="suave">melhor que {Math.round(i.supera * 100)}% do grupo</span>
          )}
        </span>
      </div>
      <p className="bm-frase">
        {i.impacto_mensal !== null && <>{i.frase} </>}
        <button type="button" className="link" onClick={() => setAberto(!aberto)} aria-expanded={aberto}>
          {aberto ? "Esconder a conta" : "Ver a conta"}
        </button>
      </p>
      {aberto && (
        <ol className="bm-passos">
          {i.passos.map((p, k) => <li key={k}>{p}</li>)}
        </ol>
      )}
    </li>
  );
}

function Cnae({ id, b, aoSalvar }: { id: number; b: Dados; aoSalvar: (d: Dados) => void }) {
  const [valor, setValor] = useState(b.cnae_formatado ?? "");
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  return (
    <form
      className="bm-cnae"
      onSubmit={async (ev) => {
        ev.preventDefault();
        setSalvando(true);
        setErro(null);
        try {
          aoSalvar(await api.definirCnae(id, valor));
        } catch (e) {
          setErro(textoErro(e));
        } finally {
          setSalvando(false);
        }
      }}
    >
      <label>
        CNAE principal
        <input value={valor} onChange={(e) => setValor(e.target.value)} placeholder="1091-1/02" inputMode="numeric" maxLength={12} />
      </label>
      <button type="submit" className="botao botao-secundario" disabled={salvando}>
        {salvando ? <Spinner /> : "Salvar"}
      </button>
      {erro && <span className="negativo">{erro}</span>}
    </form>
  );
}

/** Comparação com empresas do mesmo CNAE: as contas são do motor; aqui só se mostra. */
export function Benchmark({ cliente: id, ehCliente, ehSocio }: { cliente: number; ehCliente: boolean; ehSocio: boolean }) {
  const r = useAssincrono(() => api.benchmark(id), [id]);
  const [editando, setEditando] = useState(false);
  const [rede, setRede] = useState<boolean | null>(null);
  if (r.carregando && !r.dados) return <Skeleton altura={180} />;
  if (r.erro) return <p className="suave">{r.erro}</p>;
  const b = r.dados;
  if (!b) return null;
  const naRede = rede ?? b.rede;
  const salvo = (d: Dados) => {
    r.definir(() => d);
    setEditando(false);
  };
  const semCnae = !b.cnae;
  const destaque = b.indicadores.filter((i) => i.chave !== "margem_liquida" && i.impacto_mensal !== null).sort((a, c) => (c.impacto_mensal ?? 0) - (a.impacto_mensal ?? 0))[0];
  return (
    <div className="bm">
      <div className={`caixa-manchete${destaque ? " atencao" : b.nivel ? " ok" : ""}`}>
        <strong>{b.resumo}</strong>
        {b.nivel && (
          <span className="suave">
            CNAE {b.cnae_formatado} · grupo: {b.empresas} empresas da {NIVEL[b.nivel]}{b.nivel !== "subclasse" ? ` (${b.codigo})` : ""} · {b.de && b.ate ? `${competenciaLonga(b.de)} a ${competenciaLonga(b.ate)}` : ""} · receita média de {moeda(b.receita_media_mensal)}/mês
          </span>
        )}
      </div>
      {b.composicao.referencia > 0 && (
        <p className="bm-aviso">
          <Badge tom="atencao">demonstração</Badge> {b.composicao.referencia} das {b.empresas} empresas do grupo são fictícias, da base de demonstração. Com clientes reais do mesmo ramo, a comparação usa a carteira{naRede ? " e a rede" : ""}.
        </p>
      )}
      {b.indicadores.length > 0 && (
        <>
          <ul className="bm-lista">
            {b.indicadores.map((i) => <Linha key={i.chave} i={i} />)}
          </ul>
          <p className="bm-legenda suave">
            <span><i className="bm-lg-faixa" /> metade do meio do grupo</span>
            <span><i className="bm-lg-mediana" /> mediana</span>
            <span><i className="bm-lg-ponto" /> empresa</span>
            <span>Valores em R$: quanto a mais sobraria por mês se o indicador estivesse na mediana.</span>
          </p>
        </>
      )}
      {!ehCliente && (semCnae || editando) && <Cnae id={id} b={b} aoSalvar={salvo} />}
      <div className="bm-rodape">
        {!ehCliente && !semCnae && !editando && (
          <button type="button" className="link" onClick={() => setEditando(true)}>Alterar o CNAE</button>
        )}
        {ehSocio && (
          <label className="bm-rede">
            <input
              type="checkbox"
              checked={naRede}
              onChange={async (e) => {
                const v = e.target.checked;
                setRede(v);
                try {
                  await api.salvarConfiguracaoEscritorio({ benchmark_rede: v });
                  r.recarregar();
                } catch {
                  setRede(!v);
                }
              }}
            />
            Participar da rede de comparação: empresta os totais anônimos da carteira e compara com os de outros escritórios participantes
          </label>
        )}
      </div>
      <details className="bm-premissas">
        <summary>Premissas</summary>
        <ul>
          {b.premissas.map((p, k) => <li key={k}>{p}</li>)}
        </ul>
      </details>
    </div>
  );
}
