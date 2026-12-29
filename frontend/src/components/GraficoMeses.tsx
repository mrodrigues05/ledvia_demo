import { Bar, BarChart, Cell, LabelList, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { PontoSerie } from "../api";
import { competencia, moeda } from "../format";

/** "12,3 mil": só o rótulo curto em cima da barra; o valor inteiro está na dica e na tabela. */
const curto = (v: number) => `${(v / 1000).toLocaleString("pt-BR", { maximumFractionDigits: 1 })} mil`;

function Dica({ active, payload }: { active?: boolean; payload?: readonly { payload?: PontoSerie }[] }) {
  const p = active ? payload?.[0]?.payload : undefined;
  if (!p) return null;
  return (
    <div className="graf-dica">
      <strong>{competencia(p.competencia)}</strong>
      <span>{p.resultado < 0 ? "Prejuízo" : "Lucro"} <span className="num">{moeda(Math.abs(p.resultado))}</span></span>
    </div>
  );
}

/** Lucro ou prejuízo dos últimos meses (recharts, carregado só quando a tela pede). O prejuízo é listrado: não depende da cor. */
export default function GraficoMeses({ serie, atual }: { serie: PontoSerie[]; atual: string }) {
  const dados = serie.map((p) => ({ ...p, mes: competencia(p.competencia).slice(0, 3) }));
  return (
    <ResponsiveContainer width="100%" height="100%">
      <BarChart data={dados} margin={{ top: 24, right: 4, left: 4, bottom: 0 }} accessibilityLayer={false}>
        <defs>
          <pattern id="meu-listra" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
            <rect width="2" height="5" className="graf-listra" />
          </pattern>
        </defs>
        <XAxis dataKey="mes" axisLine={false} tickLine={false} interval={0} tick={{ className: "graf-eixo" }} />
        <YAxis hide domain={[(m: number) => Math.min(0, m), (m: number) => Math.max(0, m)]} />
        <Tooltip content={<Dica />} cursor={{ className: "graf-cursor" }} isAnimationActive={false} />
        <Bar dataKey="resultado" radius={4} isAnimationActive={false} maxBarSize={56}>
          {dados.map((p) => (
            <Cell key={p.competencia} className={`graf-barra${p.competencia === atual ? " atual" : ""}${p.resultado < 0 ? " prejuizo" : ""}`} />
          ))}
          <LabelList
            dataKey="resultado"
            content={(l) => {
              const v = Number(l.value), x = Number(l.x) + Number(l.width) / 2, y = Number(l.y) + (v < 0 ? Number(l.height) + 14 : -6);
              return <text x={x} y={y} textAnchor="middle" className="graf-rotulo">{curto(v)}</text>;
            }}
          />
        </Bar>
      </BarChart>
    </ResponsiveContainer>
  );
}
