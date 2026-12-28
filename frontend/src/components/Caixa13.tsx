import { useState } from "react";
import { api, type PrevisaoCaixa, type SemanaCaixa } from "../api";
import { useAssincrono } from "../hooks";
import { data, moeda, qtd } from "../format";
import { Badge, Skeleton } from "./ui";

const ORIGEM: Record<string, string> = { titulo: "título lançado", mensal: "conta mensal", frequente: "média semanal", espalhada: "espalhada pelos dias" };

/** dd/mm */
function dm(iso: string): string {
  return data(iso).slice(0, 5);
}

/** Saldo no fim de cada semana: barras a partir do zero; negativo em vermelho.
 *  Sem extrato não há saldo de partida: mostra o acumulado de entradas menos saídas, em cor neutra. */
function Grafico({ p, sel, aoEscolher }: { p: PrevisaoCaixa; sel: number | null; aoEscolher: (n: number) => void }) {
  const L = 920;
  const A = 230;
  const topo = 14;
  const base = 24;
  const vals = p.semanas.map((w) => w.saldo_final);
  const alto = Math.max(...vals, p.saldo_atual, 0);
  const baixo = Math.min(...vals, 0);
  const amp = alto - baixo || 1;
  const y = (v: number) => topo + ((alto - v) / amp) * (A - topo - base);
  const passo = L / p.semanas.length;
  const larg = Math.min(30, passo * 0.6);
  const zero = y(0);
  return (
    <figure className="fpa-grafico caixa-grafico">
      <svg viewBox={`0 0 ${L} ${A}`} role="img" aria-label={p.tem_saldo ? "Saldo previsto no fim de cada semana" : "Entradas menos saídas acumuladas por semana"}>
        <line x1={0} x2={L} y1={zero} y2={zero} className="g-zero" />
        {p.semanas.map((w, i) => {
          const cx = passo * i + passo / 2;
          const y0 = Math.min(zero, y(w.saldo_final));
          const h = Math.max(Math.abs(y(w.saldo_final) - zero), 1.5);
          const classe = !p.tem_saldo ? (w.saldo_final < 0 ? "g-acum-neg" : "g-real") : w.saldo_final < 0 ? "g-neg" : "g-real";
          return (
            <g key={w.semana} onClick={() => aoEscolher(w.semana)} className="caixa-barra">
              <title>{`Semana de ${dm(w.inicio)}: entra ${moeda(w.entradas)}, sai ${moeda(w.saidas)}, ${p.tem_saldo ? "saldo" : "acumulado"} ${moeda(w.saldo_final)}`}</title>
              <rect x={cx - passo / 2} y={0} width={passo} height={A} className={sel === w.semana ? "caixa-sel" : "caixa-alvo"} />
              <rect x={cx - larg / 2} y={y0} width={larg} height={h} rx={4} className={classe} />
              {(i % 2 === 0 || p.semanas.length <= 8) && (
                <text x={cx} y={A - 6} textAnchor="middle" className="g-eixo">{dm(w.inicio)}</text>
              )}
            </g>
          );
        })}
      </svg>
      <figcaption className="fpa-legenda">
        {p.tem_saldo ? (
          <>
            <span><i className="lg-real" /> Saldo no fim da semana</span>
            {vals.some((v) => v < 0) && <span><i className="lg-neg" /> No vermelho</span>}
          </>
        ) : (
          <>
            <span><i className="lg-real" /> Entradas menos saídas, acumulado desde hoje</span>
            {vals.some((v) => v < 0) && <span><i className="lg-acum-neg" /> Saiu mais do que entrou (sem saldo de partida)</span>}
          </>
        )}
      </figcaption>
    </figure>
  );
}

function Itens({ w }: { w: SemanaCaixa }) {
  if (w.itens.length === 0) return <p className="suave">Nada previsto nesta semana.</p>;
  return (
    <ul className="caixa-itens">
      {w.itens.map((it, i) => (
        <li key={i}>
          <div className="porque-linha">
            <span>
              <span className="suave">{dm(it.data)}</span> {it.descricao} <Badge tom="neutro" semIcone>{ORIGEM[it.origem] ?? it.origem}</Badge>
            </span>
            <span className={`num ${it.sentido === "entrada" ? "positivo" : "negativo"}`}>
              {it.sentido === "entrada" ? "+" : "−"}{moeda(it.valor)}
            </span>
          </div>
          <span className="suave">{it.regra}</span>
        </li>
      ))}
      {(w.outros_qtd ?? 0) > 0 && (
        <li className="suave">
          Mais {qtd(w.outros_qtd ?? 0, "item menor", "itens menores")}:
          {(w.outros_entradas ?? 0) > 0 && <> entradas de {moeda(w.outros_entradas ?? 0)}</>}
          {(w.outros_entradas ?? 0) > 0 && (w.outros_saidas ?? 0) > 0 && ";"}
          {(w.outros_saidas ?? 0) > 0 && <> saídas de {moeda(w.outros_saidas ?? 0)}</>}
          {" "}(já somados nos totais da semana).
        </li>
      )}
    </ul>
  );
}

/** Caixa das próximas 13 semanas: a conta é do motor; aqui só se mostra. */
export function Caixa13({ cliente }: { cliente: number }) {
  const r = useAssincrono(() => api.caixa13(cliente), [cliente]);
  const [sel, setSel] = useState<number | null>(null);
  if (r.carregando && !r.dados) return <Skeleton altura={220} />;
  if (r.erro) return <p className="suave">{r.erro}</p>;
  const p = r.dados;
  if (!p) return null;
  const escolhida = p.semanas.find((w) => w.semana === sel) ?? null;
  const alternar = (n: number) => setSel(sel === n ? null : n);
  return (
    <div className="caixa13">
      <div className={`caixa-manchete ${p.falta > 0 ? "falta" : p.tem_saldo ? "ok" : ""}`}>
        <strong>{p.resumo}</strong>
        <span className="suave">
          {p.tem_saldo ? `Saldo de partida: ${moeda(p.saldo_atual)} no extrato em ${data(p.data_base)}.` : `Último pagamento lançado: ${data(p.data_base)}.`}
        </span>
      </div>
      {(p.hipoteses ?? []).length > 0 && (
        <div className="caixa-hipotese">
          <strong>Hipótese desta previsão</strong>
          <ul>
            {(p.hipoteses ?? []).map((h, i) => <li key={i}>{h}</li>)}
          </ul>
        </div>
      )}
      {p.alavancas.length > 0 && (
        <ul className="caixa-alavancas">
          {p.alavancas.map((a, i) => <li key={i}>{a}</li>)}
        </ul>
      )}
      <Grafico p={p} sel={sel} aoEscolher={alternar} />
      <div className="tabela-rolavel">
        <table className="tabela tabela-compacta caixa-tabela">
          <thead>
            <tr>
              <th>Semana</th>
              <th className="num col-larga">Entradas</th>
              <th className="num col-larga">Saídas</th>
              <th className="num">{p.tem_saldo ? "Saldo no fim" : "Acumulado"}</th>
            </tr>
          </thead>
          <tbody>
            {p.semanas.map((w) => (
              <tr
                key={w.semana}
                className={`clicavel${sel === w.semana ? " selecionada" : ""}${w.semana === p.semana_menor && p.falta > 0 ? " pior" : ""}`}
                onClick={() => alternar(w.semana)}
                tabIndex={0}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    alternar(w.semana);
                  }
                }}
                aria-expanded={sel === w.semana}
              >
                <td>
                  {dm(w.inicio)}
                  <span className="so-largo"> a {dm(w.fim)}</span>
                </td>
                <td className="num col-larga">{moeda(w.entradas)}</td>
                <td className="num col-larga">{moeda(w.saidas)}</td>
                <td className={`num${p.tem_saldo && w.saldo_final < 0 ? " negativo" : ""}`}>{moeda(w.saldo_final)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {escolhida ? (
        <div className="caixa-semana">
          <h4>
            Semana de {dm(escolhida.inicio)} a {dm(escolhida.fim)}: o que entra e o que sai
          </h4>
          <p className="suave caixa-semana-total">
            Entra {moeda(escolhida.entradas)} · sai {moeda(escolhida.saidas)} · {p.tem_saldo ? "saldo no fim" : "acumulado"} {moeda(escolhida.saldo_final)}
          </p>
          <Itens w={escolhida} />
        </div>
      ) : (
        <p className="suave">Clique numa semana para ver cada valor e a regra que o colocou ali.</p>
      )}
      {p.duvidosos.length > 0 && (
        <details className="fpa-metodo">
          <summary>Fora da previsão: {moeda(p.total_duvidoso)} a receber vencidos há mais de 30 dias</summary>
          <ul className="caixa-itens">
            {p.duvidosos.map((d, i) => (
              <li key={i}>
                <div className="porque-linha">
                  <span>{d.descricao}</span>
                  <span className="num">{moeda(d.valor)}</span>
                </div>
                <span className="suave">{d.regra}</span>
              </li>
            ))}
            {(p.duvidosos_qtd ?? 0) > p.duvidosos.length && (
              <li className="suave">Mais {qtd((p.duvidosos_qtd ?? 0) - p.duvidosos.length, "título menor, já somado", "títulos menores, já somados")} no total acima.</li>
            )}
          </ul>
        </details>
      )}
      <details className="fpa-metodo">
        <summary>Como a previsão é feita</summary>
        <ul>
          {p.premissas.map((x, i) => <li key={i}>{x}</li>)}
        </ul>
      </details>
    </div>
  );
}
