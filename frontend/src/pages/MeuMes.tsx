import { ValorAnimado } from "../components/Valor";
import { lazy, Suspense, useState } from "react";
import { ArrowDownRight, ArrowRight, ArrowUpRight, Receipt } from "lucide-react";
import { Link } from "react-router-dom";
import { api, type PontoSerie } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaLonga, diaMes, moeda, mudouDesde, pct, qtd } from "../format";
import { AvisoCorrecao, AvisoPrevia, comoAprovado, useMesAprovado } from "../components/MesAprovado";
import { ReciboModal } from "../components/Recibo";
import { ContaDoImposto, useImpostoDoRegime } from "../components/ImpostoRegime";
import { CaixaErro, Modal, Skeleton, Vazio } from "../components/ui";
import { LOCAL } from "../local/servidor";

// recharts só desce quando a tela tem série: a primeira tela não espera por ele
const GraficoMeses = lazy(() => import("../components/GraficoMeses"));

/** Os últimos meses: gráfico para o olho e tabela para o leitor de tela. */
function Barras({ serie, atual }: { serie: PontoSerie[]; atual: string }) {
  return (
    <figure className="meu-grafico">
      <div className="meu-grafico-area" aria-hidden="true">
        <Suspense fallback={null}><GraficoMeses serie={serie} atual={atual} /></Suspense>
      </div>
      <table className="sr-only">
        <caption>Lucro ou prejuízo dos últimos meses</caption>
        <tbody>
          {serie.map((p) => (
            <tr key={p.competencia}><th scope="row">{competencia(p.competencia)}</th><td>{p.resultado < 0 ? "prejuízo" : "lucro"} {moeda(Math.abs(p.resultado))}</td></tr>
          ))}
        </tbody>
      </table>
    </figure>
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
  // a mesma estimativa da tela Pagar, para o mês que está na tela
  const simples = !!cliente && (cliente.regime_tributario == null || cliente.regime_tributario === "simples_nacional");
  const das = useAssincrono(id !== null && simples && mes.pronto && comp ? () => api.simples(id, comp) : null, [id, simples, mes.pronto, comp]);
  // Lucro Presumido e MEI: a conta do motor para o regime do cadastro
  const outro = useImpostoDoRegime(mes.pronto ? id : null, cliente?.regime_tributario, comp);
  const [contaImposto, setContaImposto] = useState(false);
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

  const varia = pq && Math.abs(pq.variacao) >= 0.005 ? pq.variacao : null;
  const Seta = varia !== null && varia < 0 ? ArrowDownRight : ArrowUpRight;
  const dasMes = das.dados?.competencia === d.competencia ? das.dados : null;

  return (
    <div className="pagina">
      <div className="meu meu-mes">
        <header className="meu-cab">
          <p className="suave">{competenciaLonga(d.competencia)}{mes.previa(d.competencia) ? "" : " · revisado pelo seu contador"}</p>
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
        <div className="meu-grade">
          <div className="meu-coluna">
            <section className="cartao meu-capa" aria-label="Resultado do mês">
              <h1><span className="meu-rotulo">{d.resultado < 0 ? "Prejuízo" : "Lucro"} de</span> <span className="meu-valor"><ValorAnimado v={Math.abs(d.resultado)} /></span></h1>
              {varia !== null && pq ? (
                <p className={`meu-variacao${varia < 0 ? " cai" : ""}`}>
                  <Seta size={18} strokeWidth={2} aria-hidden className="icone" />
                  <span>{mudouDesde(d.resultado, varia, competenciaLonga(pq.competencia_anterior))}</span>
                </p>
              ) : null}
              <p className="meu-frase">
                {varia !== null
                  ? pesou ? `O que mais pesou: ${pesou.titulo[0].toLowerCase()}${pesou.titulo.slice(1)}.` : `De cada R$ 100 vendidos, ${d.resultado < 0 ? "faltaram" : "sobraram"} ${moeda(Math.abs(d.margem) * 100)}.`
                  : `De cada R$ 100 vendidos, ${d.resultado < 0 ? "faltaram" : "sobraram"} ${moeda(Math.abs(d.margem) * 100)}.`}
              </p>
              <Barras serie={d.serie.slice(-6)} atual={d.competencia} />
            </section>
            {faltam > 0 && (
              <section className="cartao meu-acao">
                <div className="meu-acao-texto">
                  <span className="meu-acao-icone" aria-hidden><Receipt size={20} strokeWidth={1.75} /></span>
                  <div>
                    <h2>Seu contador precisa de você</h2>
                    <p className="suave">{abertos[0].assunto} · <span className="num">{moeda(abertos.reduce((s, p) => s + (p.valor?.faltando ?? 0), 0))}</span> sem explicação</p>
                  </div>
                </div>
                <Link to="/pendencias" className="btn btn-pri meu-acao-btn">Responder {qtd(faltam, "pergunta", "perguntas")}<ArrowRight size={18} aria-hidden className="icone" /></Link>
              </section>
            )}
            {emCurso && (
              <section className="cartao">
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
          </div>
          <div className="meu-coluna">
            <section className="cartao">
              <h2>De onde veio</h2>
              <ul className="meu-lista">
                {linha("Vendas e outras receitas", d.receita, "toque para ver a conta", "receita")}
                {linha("Custos e despesas", d.despesa, "toque para ver a conta", "despesa")}
                {linha(d.resultado < 0 ? "Prejuízo" : "Lucro", d.resultado, `${pct(d.margem)} do que entrou em vendas`)}
              </ul>
            </section>
            {dasMes && (
              <section className="cartao meu-das">
                <h2>Imposto do mês</h2>
                <p className="suave">Simples Nacional (DAS), estimativa</p>
                <p className="meu-das-valor num">{moeda(dasMes.das_estimado)}</p>
                <p className="suave">O valor final e o vencimento vêm na guia que o seu escritório envia.</p>
                <Link to="/pagar" className="btn btn-sec meu-das-btn">Ver em Pagar</Link>
              </section>
            )}
            {outro.imposto && outro.imposto.valor !== null && (
              <section className="cartao meu-das">
                <h2>Imposto do mês</h2>
                <p className="suave">{outro.imposto.titulo}, estimativa</p>
                <p className="meu-das-valor num">{moeda(outro.imposto.valor)}</p>
                <p className="suave">{outro.imposto.detalhe}. O valor final e o vencimento vêm na guia que o seu escritório envia.</p>
                <button type="button" className="btn btn-sec meu-das-btn" onClick={() => setContaImposto(true)}>Ver a conta</button>
              </section>
            )}
            <section className="cartao">
              <h2>Dinheiro</h2>
              <ul className="meu-lista">
                {linha("Entrou menos saiu", caixa, `entraram ${moeda(d.caixa_entradas)} e saíram ${moeda(d.caixa_saidas)}`)}
                {linha("Clientes em atraso", d.a_receber_vencido, "o que já venceu e ainda não foi recebido")}
                {linha("Suas contas em atraso", d.a_pagar_vencido, "o que já venceu e ainda não foi pago")}
              </ul>
            </section>
            <p><Link className="link" to="/fechamento">Ver o resultado detalhado</Link></p>
          </div>
        </div>
      </div>
      {contaImposto && outro.imposto && (
        <Modal titulo={outro.imposto.titulo} aoFechar={() => setContaImposto(false)}>
          <ContaDoImposto i={outro.imposto} />
        </Modal>
      )}
      {conta && <ReciboModal cliente={id} comp={d.competencia} grupo={conta.grupo} rotulo={conta.rotulo} aoFechar={() => setConta(null)} />}
    </div>
  );
}
