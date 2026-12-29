// DAS com as receitas separadas: o que as notas mostram que já foi recolhido antes, contra o
// DAS lançado. Toda conta é do motor; a tela só mostra.
import { Link } from "react-router-dom";
import { api, type SeparacaoDas } from "../api";
import { competencia, inteiro, moeda, qtd } from "../format";
import { useAssincrono } from "../hooks";
import { Badge, CaixaErro, Cartao, Skeleton } from "./ui";
import { Icone } from "./Icone";
import { AvisosDaConta, SeloRegra } from "./AvisoRegra";

const reais = (c: number) => moeda(c / 100);

function Situacao({ m }: { m: SeparacaoDas }) {
  switch (m.situacao) {
    case "pago_a_mais":
      return <Badge tom="atencao">{reais(m.a_mais_centavos)} a mais</Badge>;
    case "ja_separado":
      return <Badge tom="bom">Já separado</Badge>;
    case "das_nao_bate":
      return <Badge tom="atencao">DAS lançado não bate</Badge>;
    case "guia_sem_mes":
      return <Badge tom="atencao">A conferir: guia sem o mês</Badge>;
    case "sem_das_lancado":
      return <Badge tom="neutro">DAS não lançado</Badge>;
    default:
      return <Badge tom="neutro">Nada a separar</Badge>;
  }
}

/** Do primeiro ao último mês com nota: o valor "a mais" soma todos eles. */
const periodoDe = (meses: string[], comp: string) => (meses.length ? { de: [...meses].sort()[0], ate: [...meses].sort()[meses.length - 1] } : comp);

export function DasSeparado({ id, comp }: { id: number; comp: string }) {
  const r = useAssincrono(() => api.dasSeparado(id, comp), [id, comp]);
  if (r.erro?.toLowerCase().includes("anexo")) return null; // o cartão do DAS já pede o anexo
  const h = r.dados?.historico;
  const m = r.dados?.mes;
  return (
    <Cartao titulo={<>Receitas separadas no DAS <Badge tom="info" semIcone>a validar</Badge></>}>
      {r.erro ? (
        <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />
      ) : r.carregando && !r.dados ? (
        <Skeleton altura={160} />
      ) : !h ? (
        <p className="suave">
          Envie os XML das notas para saber se o DAS cobrou de novo o que já veio recolhido: ICMS por substituição tributária, PIS e Cofins monofásicos e ISS retido.{" "}
          <Link to="/fontes">Enviar notas</Link>
        </p>
      ) : (
        <div className="das">
          {h.a_mais_centavos > 0 ? (
            <div className="das-numeros">
              <div className="das-destaque">
                <span className="suave">Possivelmente pago a mais</span>
                <strong>{reais(h.a_mais_centavos)}</strong>
                <SeloRegra formulas={["das_separado"]} competencia={periodoDe(h.meses.map((x) => x.competencia), comp)} />
                <span className="suave">em {qtd(h.meses_a_mais, "mês", "meses")} com nota</span>
              </div>
              <dl className="lista-def">
                {h.por_tributo.map((t) => (
                  <div key={t.tributo}><dt>{t.tributo} <span className="suave">· {t.quem_devolve}</span></dt><dd>{reais(t.centavos)}</dd></div>
                ))}
              </dl>
            </div>
          ) : (
            <p className="suave">
              {h.sem_das_centavos > 0
                ? `As notas têm ${reais(h.sem_das_centavos)} de tributo já recolhido antes. Lance o DAS pago em cada mês para comparar.`
                : h.meses_nao_bate > 0 || (h.meses_guia_sem_mes ?? 0) > 0
                  ? "Nenhum valor a recuperar com o que está lançado."
                  : "O DAS lançado não passa da conta com as receitas separadas."}
            </p>
          )}

          {m ? (
            <>
              <h4>{competencia(m.competencia)} <Situacao m={m} /></h4>
              <div className="tabela-rolagem">
                <table className="tabela">
                  <thead>
                    <tr><th>Receita</th><th className="num">Valor</th><th className="num so-largo">DAS cheio</th><th className="num">Já recolhido</th><th className="num so-largo">DAS separado</th></tr>
                  </thead>
                  <tbody>
                    {m.classes.map((c) => (
                      <tr key={c.anexo + c.rotulo}>
                        <td>{c.rotulo}<br /><small className="suave">Anexo {c.anexo}{c.fora.length > 0 && ` · sai ${c.fora.map((f) => f.tributo).join(", ")}`}</small></td>
                        <td className="num">{reais(c.receita_centavos)}</td>
                        <td className="num so-largo">{reais(c.cheio_centavos)}</td>
                        <td className="num">{c.fora_centavos > 0 ? `− ${reais(c.fora_centavos)}` : "—"}</td>
                        <td className="num so-largo">{reais(c.das_centavos)}</td>
                      </tr>
                    ))}
                  </tbody>
                  <tfoot>
                    <tr>
                      <td>Total do mês</td>
                      <td className="num">{reais(m.receita_centavos)}</td>
                      <td className="num so-largo">{reais(m.cheio_centavos)}</td>
                      <td className="num">{m.fora_centavos > 0 ? `− ${reais(m.fora_centavos)}` : "—"}</td>
                      <td className="num so-largo">{reais(m.separado_centavos)}</td>
                    </tr>
                  </tfoot>
                </table>
              </div>
              {m.conferir.length > 0 && (
                <ul className="das-avisos">
                  {m.conferir.map((c) => (
                    <li key={c.motivo}><Icone nome="alerta" tamanho={13} /> A conferir, fora do valor: {c.motivo}. {reais(c.receita_centavos)} em vendas, {reais(c.centavos)} de tributo.</li>
                  ))}
                </ul>
              )}
              <details className="das-conta">
                <summary>Ver a conta de {competencia(m.competencia)}</summary>
                <ol className="das-passos">{m.passos.map((p) => <li key={p}>{p}</li>)}</ol>
                <AvisosDaConta formulas={["das_separado"]} competencia={m.competencia} />
              </details>
            </>
          ) : (
            <p className="suave">Nenhuma nota com itens em {competencia(comp)}.</p>
          )}

          {h.meses.length > 1 && (
            <details className="das-conta">
              <summary>Mês a mês ({inteiro(h.meses.length)})</summary>
              <div className="tabela-rolagem">
                <table className="tabela tabela-compacta">
                  <thead><tr><th>Mês</th><th className="num">DAS lançado</th><th className="num">Separado</th><th className="num">A mais</th></tr></thead>
                  <tbody>
                    {[...h.meses].reverse().map((x) => (
                      <tr key={x.competencia}>
                        <td>{competencia(x.competencia)}</td>
                        <td className="num">{x.lancado_centavos == null ? "—" : reais(x.lancado_centavos)}</td>
                        <td className="num">{reais(x.separado_centavos)}</td>
                        <td className="num">{x.a_mais_centavos > 0 ? reais(x.a_mais_centavos) : "—"}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </details>
          )}

          <ul className="das-avisos">
            <li><Icone nome="info" tamanho={13} /> Conta pela LC 123/2006 e pela Resolução CGSN 140/2018, art. 25. Confira o PGDAS-D declarado e valide com um contador antes de retificar.</li>
            {h.meses_nao_bate > 0 && <li><Icone nome="alerta" tamanho={13} /> Fora do valor: {qtd(h.meses_nao_bate, "mês", "meses")} com DAS lançado mais de 10% acima da conta cheia. Confira se há guia em dobro ou receita que falta.</li>}
            {(h.meses_guia_sem_mes ?? 0) > 0 && <li><Icone nome="alerta" tamanho={13} /> A conferir, fora do valor: {qtd(h.meses_guia_sem_mes ?? 0, "mês", "meses")} com guia que não diz o mês de apuração. Ela pode ser do mês anterior.</li>}
            {m?.avisos.map((a) => <li key={a}><Icone nome="info" tamanho={13} /> {a}</li>)}
          </ul>
        </div>
      )}
    </Cartao>
  );
}
