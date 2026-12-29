import { ValorAnimado } from "../components/Valor";
import { useState } from "react";
import { Link } from "react-router-dom";
import { api, type PontoSerie } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaLonga, diaMes, moeda, mudouDesde, pct, qtd } from "../format";
import { AvisoCorrecao, AvisoPrevia, comoAprovado, useMesAprovado } from "../components/MesAprovado";
import { ReciboModal } from "../components/Recibo";
import { CaixaErro, Skeleton, Vazio } from "../components/ui";
import { LOCAL } from "../local/servidor";

/** Lucro ou prejuízo dos últimos meses. O prejuízo é listrado: não depende da cor. */
function Barras({ serie, atual }: { serie: PontoSerie[]; atual: string }) {
  const max = Math.max(...serie.map((p) => Math.abs(p.resultado)), 1);
  return (
    <div className="meu-barras" role="img" aria-label={serie.map((p) => `${competencia(p.competencia)}: ${p.resultado < 0 ? "prejuízo" : "lucro"} de ${moeda(Math.abs(p.resultado))}`).join("; ")}>
      {serie.map((p) => (
        <div key={p.competencia} className={`${p.competencia === atual ? "atual" : ""}${p.resultado < 0 ? " prejuizo" : ""}`} title={moeda(p.resultado)}>
          {Math.round(p.resultado / 1000).toLocaleString("pt-BR")} mil
          <i><b style={{ height: `${Math.max(2, (Math.abs(p.resultado) / max) * 100)}%` }} /></i>
          {competencia(p.competencia).slice(0, 3)}
        </div>
      ))}
    </div>
  );
}

/** Início do cliente: o mês que o contador aprovou, em palavras do dono da empresa. */
export function MeuMes() {
  const { cliente } = useEstado();
  const id = cliente?.id ?? null;
  const mes = useMesAprovado();
  const [verPrevia, setVerPrevia] = useState(false);
  const [conta, setConta] = useState<{ grupo: string; rotulo: string } | null>(null);
  const novo = useAssincrono(id !== null ? () => api.resumo(id) : null, [id]);
  const emAndamento = novo.dados && mes.previa(novo.dados.competencia) ? novo.dados.competencia : null;
  // sem mês aprovado, só existe a prévia
  const comp = verPrevia || !mes.ultimo ? novo.dados?.competencia ?? "" : mes.ultimo;
  const r = useAssincrono(id !== null && mes.pronto && comp ? () => api.resumo(id, comp) : null, [id, mes.pronto, comp]);
  const causa = useAssincrono(id !== null && mes.pronto && comp ? () => api.porQueMudou(id, comp) : null, [id, mes.pronto, comp]);
  const porDia = useAssincrono(id !== null && !LOCAL ? () => api.resultadoPorDia(id, "dia") : null, [id]);
  const pedidos = useAssincrono(id !== null && !LOCAL ? () => api.pedidos(id) : null, [id]);
  if (!cliente || id === null) return null;
  const { resumo: d, mudou } = r.dados ? comoAprovado(r.dados, mes.aprovados) : { resumo: null, mudou: false };
  const erro = r.erro ?? novo.erro;
  if (erro) return <div className="pagina"><CaixaErro mensagem={erro} aoTentar={r.erro ? r.recarregar : novo.recarregar} /></div>;
  if (!d) return <div className="pagina"><div className="meu"><Skeleton altura={90} /><Skeleton altura={120} /><Skeleton altura={200} /></div></div>;
  if (d.serie.length === 0)
    return (
      <div className="pagina">
        <Vazio titulo="Ainda não há números por aqui" icone="fontes">
          <p>Envie suas planilhas, extratos ou notas, e o seu contador monta o mês.</p>
          <Link to="/fontes" className="btn btn-pri">Enviar documentos</Link>
        </Vazio>
      </div>
    );
  // a maior causa que empurrou o resultado para o mesmo lado da mudança (a lista já vem da maior para a menor)
  const pq = causa.dados?.competencia === d.competencia && Math.abs(causa.dados.resultado_atual - d.resultado) < 0.005 ? causa.dados : null;
  const pesou = pq?.causas.find((c) => c.tipo !== "outras" && Math.sign(c.efeito) === Math.sign(pq.variacao));
  const abertos = (pedidos.dados ?? []).filter((p) => p.status === "enviado");
  const faltam = abertos.reduce((s, p) => s + (p.valor?.itens_faltando ?? p.itens.length), 0);
  // o mês que ainda está correndo; o completo já é o de cima
  const emCurso = porDia.dados && porDia.dados.situacao !== "completo" && porDia.dados.dado_ate ? porDia.dados : null;
  const caixa = d.caixa_entradas - d.caixa_saidas;
  const linha = (rotulo: string, valor: number, sub: string, grupo?: string) => {
    const corpo = <><span>{grupo ? <strong>{rotulo}</strong> : rotulo}<small>{sub}</small></span><span className={`num${valor < 0 ? " negativo" : ""}`}>{moeda(valor)}</span></>;
    return <li key={rotulo}>{grupo ? <button type="button" onClick={() => setConta({ grupo, rotulo })}>{corpo}</button> : <div>{corpo}</div>}</li>;
  };

  return (
    <div className="pagina">
      <div className="meu">
        <header>
          <p className="suave">{competenciaLonga(d.competencia)}{mes.previa(d.competencia) ? "" : " · revisado pelo seu contador"}</p>
          <h1>{d.resultado < 0 ? "Prejuízo" : "Lucro"} de <ValorAnimado v={Math.abs(d.resultado)} /></h1>
          <p className="meu-frase">
            {pq && Math.abs(pq.variacao) >= 0.005
              ? `${mudouDesde(d.resultado, pq.variacao, competenciaLonga(pq.competencia_anterior))}${pesou ? ` O que mais pesou: ${pesou.titulo[0].toLowerCase()}${pesou.titulo.slice(1)}.` : ""}`
              : `De cada R$ 100 vendidos, ${d.resultado < 0 ? "faltaram" : "sobraram"} ${moeda(Math.abs(d.margem) * 100)}.`}
          </p>
        </header>
        {mes.previa(d.competencia) && <AvisoPrevia comp={d.competencia} />}
        {(() => {
          const f = mes.aprovados.find((x) => x.status === "revisado" && x.competencia === d.competencia);
          return f ? <AvisoCorrecao f={f} /> : null;
        })()}
        {mudou && <p className="aviso-previa" role="status">Entraram mudanças depois da revisão. Aqui valem os números que o seu contador aprovou; a conta de cada número já mostra os lançamentos de agora.</p>}
        {emAndamento && mes.ultimo && (
          <p>
            <button type="button" className="link" onClick={() => setVerPrevia(!verPrevia)}>
              {verPrevia ? `Voltar para ${competencia(mes.ultimo)}, já revisado` : `Ver a prévia de ${competencia(emAndamento)}, ainda não revisada`}
            </button>
          </p>
        )}
        <Barras serie={d.serie.slice(-6)} atual={d.competencia} />
        {emCurso && (
          <section>
            <h2>Dia a dia de {competenciaLonga(emCurso.competencia)}</h2>
            <ul className="meu-lista">
              <li>
                <Link to="/dia-a-dia">
                  <span>
                    <strong>Até {diaMes(emCurso.dado_ate)}, {emCurso.acumulado_ate_o_dado < 0 ? "prejuízo" : "lucro"}</strong>
                    <small>Prévia.{emCurso.projecao && ` Deve terminar com ${emCurso.projecao.resultado < 0 ? "prejuízo" : "lucro"} de ${moeda(Math.abs(emCurso.projecao.resultado))}.`} Os gastos fixos entram um pouco por dia.</small>
                  </span>
                  <span className={`num${emCurso.acumulado_ate_o_dado < 0 ? " negativo" : ""}`}>{moeda(Math.abs(emCurso.acumulado_ate_o_dado))}</span>
                </Link>
              </li>
            </ul>
          </section>
        )}
        {faltam > 0 && (
          <section>
            <h2>Seu contador precisa de você</h2>
            <ul className="meu-lista">
              <li><Link to="/pendencias"><span><strong>Responder {qtd(faltam, "pergunta", "perguntas")}</strong><small>{abertos[0].assunto}</small></span><span className="num">{moeda(abertos.reduce((s, p) => s + (p.valor?.faltando ?? 0), 0))}</span></Link></li>
            </ul>
          </section>
        )}
        <section>
          <h2>De onde veio</h2>
          <ul className="meu-lista">
            {linha("Vendas e outras receitas", d.receita, "toque para ver a conta", "receita")}
            {linha("Custos e despesas", d.despesa, "toque para ver a conta", "despesa")}
            {linha(d.resultado < 0 ? "Prejuízo" : "Lucro", d.resultado, `${pct(d.margem)} do que entrou em vendas`)}
          </ul>
        </section>
        <section>
          <h2>Dinheiro</h2>
          <ul className="meu-lista">
            {linha("Entrou menos saiu", caixa, `entraram ${moeda(d.caixa_entradas)} e saíram ${moeda(d.caixa_saidas)}`)}
            {linha("Clientes em atraso", d.a_receber_vencido, "o que já venceu e ainda não foi recebido")}
            {linha("Suas contas em atraso", d.a_pagar_vencido, "o que já venceu e ainda não foi pago")}
          </ul>
        </section>
        <p><Link className="link" to="/fechamento">Ver o resultado detalhado</Link></p>
      </div>
      {conta && <ReciboModal cliente={id} comp={d.competencia} grupo={conta.grupo} rotulo={conta.rotulo} aoFechar={() => setConta(null)} />}
    </div>
  );
}
