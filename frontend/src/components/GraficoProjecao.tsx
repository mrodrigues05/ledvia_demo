import { Bar, Cell, ComposedChart, ErrorBar, ReferenceLine, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { PontoProjecao } from "../api";
import { competencia, moeda } from "../format";

type Ponto = PontoProjecao & { mes: string; erro: number | null };

function Dica({ active, payload }: { active?: boolean; payload?: readonly { payload?: Ponto }[] }) {
  const p = active ? payload?.[0]?.payload : undefined;
  if (!p) return null;
  return (
    <div className="graf-dica">
      <strong>{competencia(p.competencia)} · {p.projetado ? "projetado" : "realizado"}</strong>
      <span className="num">{moeda(p.resultado)}{p.projetado ? ` (± ${moeda(p.faixa)})` : ""}</span>
    </div>
  );
}

/** Resultado realizado e projetado (recharts, carregado só quando a tela pede). Projetado é tracejado; prejuízo, vermelho e listrado. */
export default function GraficoProjecao({ pontos }: { pontos: PontoProjecao[] }) {
  const dados: Ponto[] = pontos.map((p) => ({ ...p, mes: competencia(p.competencia), erro: p.projetado ? p.faixa : null }));
  return (
    <ResponsiveContainer width="100%" height="100%">
      <ComposedChart data={dados} margin={{ top: 12, right: 4, left: 4, bottom: 0 }} accessibilityLayer={false}>
        <XAxis dataKey="mes" axisLine={false} tickLine={false} interval="preserveStartEnd" tick={{ className: "graf-eixo" }} />
        <YAxis hide domain={[(m: number) => Math.min(0, m), (m: number) => Math.max(0, m)]} />
        <ReferenceLine y={0} className="graf-zero" />
        <Tooltip content={<Dica />} cursor={{ className: "graf-cursor" }} isAnimationActive={false} />
        <Bar dataKey="resultado" radius={4} isAnimationActive={false} maxBarSize={34}>
          {dados.map((p) => (
            <Cell key={p.competencia} className={p.projetado ? "g-proj" : p.resultado < 0 ? "g-neg" : "g-real"} />
          ))}
          <ErrorBar dataKey="erro" width={0} stroke="var(--texto-3)" strokeWidth={2} />
        </Bar>
      </ComposedChart>
    </ResponsiveContainer>
  );
}
