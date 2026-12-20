import { useState } from "react";
import { api, type LinhaRecibo, type Ponte as TPonte } from "../api";
import { useAssincrono } from "../hooks";
import { competencia, data, dataHora, inteiro, moeda, qtd } from "../format";
import { Icone } from "./Icone";
import { Badge, CaixaErro, Modal, Skeleton } from "./ui";

/** Valor clicável que abre o recibo do número (os lançamentos que o compõem). */
export function ValorComRecibo({ cliente, comp, grupo, rotulo, valor }: { cliente: number; comp: string; grupo: string; rotulo: string; valor: number }) {
  const [aberto, setAberto] = useState(false);
  return (
    <>
      <button type="button" className="valor-recibo" onClick={() => setAberto(true)} title={`De onde vem: ${rotulo}`}>
        {moeda(valor)}
      </button>
      {aberto && <ReciboModal cliente={cliente} comp={comp} grupo={grupo} rotulo={rotulo} aoFechar={() => setAberto(false)} />}
    </>
  );
}

export function ReciboModal({ cliente, comp, grupo, rotulo, aoFechar }: { cliente: number; comp: string; grupo: string; rotulo: string; aoFechar: () => void }) {
  const r = useAssincrono(() => api.recibo(cliente, comp, grupo), [cliente, comp, grupo]);
  const [sel, setSel] = useState<LinhaRecibo | null>(null);
  return (
    <Modal titulo={`${rotulo} · ${competencia(comp)}`} aoFechar={aoFechar}>
      <div className="recibo">
        {r.carregando && !r.dados && <Skeleton altura={120} />}
        {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
        {r.dados && (
          <>
            <div className="recibo-total">
              <div>
                <span className="suave">Total</span>
                <strong>{moeda(r.dados.total)}</strong>
                <span className="suave">{qtd(r.dados.qtd, "lançamento", "lançamentos")}</span>
              </div>
              {r.dados.confere ? (
                <Badge tom="bom">Soma confere com a DRE</Badge>
              ) : (
                <Badge tom="critico">Soma não confere com a DRE</Badge>
              )}
            </div>
            <p className="suave recibo-formula">
              <Icone nome="formula" tamanho={13} /> {r.dados.formula}
            </p>
            {sel ? (
              <OrigemLancamento cliente={cliente} linha={sel} aoVoltar={() => setSel(null)} />
            ) : (
              <div className="tabela-rolagem recibo-lista">
                <table className="tabela">
                  <thead>
                    <tr>
                      <th>Data</th>
                      <th>Descrição</th>
                      <th>Fonte</th>
                      <th className="num">Valor</th>
                    </tr>
                  </thead>
                  <tbody>
                    {r.dados.lancamentos.map((l) => (
                      <tr key={l.id} className="linha-clicavel" onClick={() => setSel(l)} tabIndex={0} onKeyDown={(e) => e.key === "Enter" && setSel(l)}>
                        <td>{data(l.data_competencia)}</td>
                        <td>
                          {l.descricao ?? "—"}
                          <small className="suave bloco">
                            {[l.contraparte, l.categoria].filter(Boolean).join(" · ")}
                          </small>
                        </td>
                        <td className="suave">{l.fonte}</td>
                        <td className="num">{moeda(l.valor)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                {r.dados.lancamentos.length < r.dados.qtd && (
                  <p className="suave">Mostrando os {r.dados.lancamentos.length} maiores; o total cobre todos os {inteiro(r.dados.qtd)}.</p>
                )}
              </div>
            )}
          </>
        )}
      </div>
    </Modal>
  );
}

function OrigemLancamento({ cliente, linha, aoVoltar }: { cliente: number; linha: LinhaRecibo; aoVoltar: () => void }) {
  const o = useAssincrono(() => api.origem(cliente, linha.id), [cliente, linha.id]);
  return (
    <div className="origem">
      <button type="button" className="btn btn-sec btn-sm" onClick={aoVoltar}>
        ← Voltar aos lançamentos
      </button>
      <h3>
        {linha.descricao ?? "Lançamento"} · {moeda(linha.valor)}
      </h3>
      {o.carregando && !o.dados && <Skeleton altura={80} />}
      {o.erro && <CaixaErro mensagem={o.erro} />}
      {o.dados && (
        <>
          <dl className="origem-dados">
            <dt>Fonte</dt>
            <dd>{o.dados.lancamento.fonte}</dd>
            {o.dados.entidade && (
              <>
                <dt>Registro</dt>
                <dd>
                  {o.dados.entidade} · {o.dados.id_externo}
                </dd>
              </>
            )}
            {o.dados.recebido_em && (
              <>
                <dt>Recebido em</dt>
                <dd>{dataHora(o.dados.recebido_em)}</dd>
              </>
            )}
          </dl>
          {o.dados.payload ? (
            <>
              <p className="suave">Exatamente como veio da fonte:</p>
              <pre className="origem-payload">{JSON.stringify(o.dados.payload, null, 2)}</pre>
            </>
          ) : (
            <p className="suave">Este lançamento não tem registro bruto associado.</p>
          )}
        </>
      )}
    </div>
  );
}

/** Ponte do resultado: do mês anterior ao atual, grupo a grupo (cascata). */
export function PonteResultado({ cliente, comp }: { cliente: number; comp: string }) {
  const p = useAssincrono(() => api.ponte(cliente, comp), [cliente, comp]);
  if (p.carregando && !p.dados) return <Skeleton altura={160} />;
  if (p.erro) return <p className="suave">{p.erro}</p>;
  if (!p.dados) return null;
  return <Cascata p={p.dados} />;
}

export function Cascata({ p }: { p: TPonte }) {
  // posições acumuladas (início → fim de cada barra)
  let acum = p.resultado_anterior;
  const barras = p.passos.map((s) => {
    const de = acum;
    acum += s.efeito;
    return { ...s, de, ate: acum };
  });
  const valores = [p.resultado_anterior, p.resultado_atual, 0, ...barras.flatMap((b) => [b.de, b.ate])];
  const min = Math.min(...valores);
  const max = Math.max(...valores);
  const amplitude = max - min || 1;
  const x = (v: number) => ((v - min) / amplitude) * 100;
  const Barra = ({ de, ate, classe }: { de: number; ate: number; classe: string }) => (
    <div className="cascata-trilho">
      <div className="cascata-zero" style={{ left: `${x(0)}%` }} />
      <div className={`cascata-barra ${classe}`} style={{ left: `${Math.min(x(de), x(ate))}%`, width: `max(3px, ${Math.abs(x(ate) - x(de))}%)` }} />
    </div>
  );
  return (
    <div className="cascata" role="table" aria-label="Ponte do resultado">
      <div className="cascata-linha cascata-total" role="row">
        <span role="cell">Resultado de {competencia(p.competencia_anterior)}</span>
        <Barra de={0} ate={p.resultado_anterior} classe="total" />
        <span role="cell" className="num">{moeda(p.resultado_anterior)}</span>
      </div>
      {barras.map((b) => (
        <div className="cascata-linha" role="row" key={b.grupo} title={`${b.rotulo}: ${moeda(b.anterior)} → ${moeda(b.atual)}`}>
          <span role="cell">{b.rotulo}</span>
          <Barra de={b.de} ate={b.ate} classe={b.efeito >= 0 ? "sobe" : "desce"} />
          <span role="cell" className={`num ${b.efeito >= 0 ? "positivo" : "negativo"}`}>
            {b.efeito >= 0 ? "▲ +" : "▼ "}
            {moeda(b.efeito)}
          </span>
        </div>
      ))}
      <div className="cascata-linha cascata-total" role="row">
        <span role="cell">Resultado de {competencia(p.competencia)}</span>
        <Barra de={0} ate={p.resultado_atual} classe="total" />
        <span role="cell" className={`num${p.resultado_atual < 0 ? " negativo" : ""}`}>{moeda(p.resultado_atual)}</span>
      </div>
      <p className="suave cascata-nota">
        {p.confere ? "✓ A soma dos efeitos fecha a diferença dos resultados ao centavo." : "A soma dos efeitos não fechou a diferença; verifique os dados."}
      </p>
    </div>
  );
}
