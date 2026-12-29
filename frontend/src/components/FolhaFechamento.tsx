// O relatório do mês como sai no papel e no PDF (impressão do navegador). Só aparece ao imprimir.
// Cada página repete o cabeçalho (escritório, empresa, mês) e, se for o caso, o aviso de prévia:
// o cabeçalho é o <thead> de uma tabela, que o navegador repete a cada página.
import { useEffect, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { Cliente, Fechamento, PorQueMudou } from "../api";
import { cnpj, competencia, competenciaLonga, dataHora, moeda, moedaComSinal, pct, qtd, variacao } from "../format";

const PREVIA = "Prévia, ainda não revisada pelo contador";
const SEVERIDADE: Record<string, string> = { alta: "Alta", media: "Média", baixa: "Baixa" };

/** "2026-11" → "2026-10". */
export function mesAntes(c: string): string {
  const [a, m] = c.split("-").map(Number);
  return m === 1 ? `${a - 1}-12` : `${a}-${String(m - 1).padStart(2, "0")}`;
}

/** Nome sugerido ao salvar em PDF. */
export function nomePdf(cliente: string, comp: string, previa: boolean): string {
  const nome = cliente.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  return `fechamento-${nome || "cliente"}-${comp}${previa ? "-previa" : ""}`;
}

/** "12345678000190" → "12.345.678/0001-90"; outro tamanho sai como veio. */
export { cnpj };

function Bloco({ titulo, children }: { titulo: string; children: ReactNode }) {
  return (
    <tr>
      <td>
        <section className="folha-bloco">
          <h2>{titulo}</h2>
          {children}
        </section>
      </td>
    </tr>
  );
}

/** O topo de cada página: a marca do escritório, a empresa e, se for o caso, o aviso de prévia. */
export function CabecalhoFolha({ nome, logo, direita, previa }: { nome: string; logo: string | null; direita: string; previa: boolean }) {
  return (
    <>
      <div className="folha-cab">
        <span className="folha-marca">
          {logo && <img src={logo} alt="" />}
          <strong>{nome}</strong>
        </span>
        <span>{direita}</span>
      </div>
      {previa && <p className="folha-previa">{PREVIA}</p>}
    </>
  );
}

export function FolhaFechamento({ f, cliente, marca, porQue }: { f: Fechamento; cliente: Cliente; marca: { nome: string; logo: string | null }; porQue: PorQueMudou | null }) {
  const m = f.metricas;
  const e = f.explicacao;
  const previa = f.status !== "revisado";
  const antes = mesAntes(f.competencia);
  const nome = nomePdf(cliente.nome, f.competencia, previa);
  // o título da página vira o nome do arquivo ao salvar em PDF
  useEffect(() => {
    let anterior = document.title;
    const abrir = () => {
      anterior = document.title;
      document.title = nome;
    };
    const fechar = () => {
      document.title = anterior;
    };
    window.addEventListener("beforeprint", abrir);
    window.addEventListener("afterprint", fechar);
    return () => {
      window.removeEventListener("beforeprint", abrir);
      window.removeEventListener("afterprint", fechar);
    };
  }, [nome]);
  const outroResultado = porQue !== null && Math.abs(porQue.resultado_atual - m.resultado) >= 0.005;
  const mudouDepois = !previa && porQue !== null && (outroResultado || f.mudou_depois?.dre === true);

  return createPortal(
    <div className="folha">
      <table className="folha-paginas" role="presentation">
        <thead>
          <tr>
            <td>
              <CabecalhoFolha nome={marca.nome} logo={marca.logo} direita={`${cliente.nome} · ${competencia(f.competencia)}`} previa={previa} />
            </td>
          </tr>
        </thead>
        <tbody>
          <tr>
            <td>
              <header className="folha-titulo">
                <h1>Fechamento de {competenciaLonga(f.competencia)}</h1>
                <p>{[cliente.nome, cliente.cnpj && `CNPJ ${cnpj(cliente.cnpj)}`].filter(Boolean).join(" · ")}</p>
                {!previa && <p>Revisado por {f.revisado_por} em {dataHora(f.revisado_em)}</p>}
                {f.desatualizado && <p className="folha-previa">Os lançamentos ou as notas mudaram depois deste rascunho: gere o fechamento de novo antes de enviar.</p>}
              </header>
              <dl className="folha-numeros">
                <div><dt>{m.resultado < 0 ? "Prejuízo do mês" : "Lucro do mês"}</dt><dd><span className="total-final"><span>{moeda(m.resultado)}</span></span></dd></div>
                <div><dt>Margem</dt><dd>{pct(m.margem)}</dd></div>
                <div><dt>Saldo de caixa do mês</dt><dd>{moeda(m.caixa.saldo)}</dd></div>
              </dl>
            </td>
          </tr>
          {e.resumo_executivo && (
            <Bloco titulo="O que aconteceu">
              {e.resumo_executivo.split(/\n{2,}/).map((p, i) => <p key={i}>{p}</p>)}
            </Bloco>
          )}
          <Bloco titulo="Resultado do mês (DRE)">
            <table className="folha-tab">
              <thead>
                <tr><th>Conta</th><th className="num">{competencia(f.competencia)}</th><th className="num">{competencia(antes)}</th><th className="num">Variação</th></tr>
              </thead>
              <tbody>
                {m.dre.map((l) => (
                  <tr key={l.grupo}><td>{l.rotulo}</td><td className="num">{moeda(l.valor)}</td><td className="num">{moeda(l.anterior)}</td><td className="num">{variacao(l.variacao_pct)}</td></tr>
                ))}
              </tbody>
              <tfoot>
                <tr>
                  <th scope="row">{m.resultado < 0 ? "Prejuízo" : "Lucro"}</th>
                  <td className="num total-final"><span>{moeda(m.resultado)}</span></td>
                  <td className="num">{porQue ? moeda(porQue.resultado_anterior) : ""}</td>
                  <td className="num">margem {pct(m.margem)}</td>
                </tr>
              </tfoot>
            </table>
          </Bloco>
          <Bloco titulo={`O que mudou em relação a ${competenciaLonga(antes)}`}>
            {!porQue ? (
              <p>As causas não carregaram. Abra o fechamento de novo antes de imprimir.</p>
            ) : !previa && outroResultado ? (
              // como na tela: dados novos depois da aprovação; vale o aprovado até reabrir
              <>
                <p>Resultado aprovado: {moeda(m.resultado)}, {moedaComSinal(m.resultado - porQue.resultado_anterior)} contra {moeda(porQue.resultado_anterior)} em {competencia(porQue.competencia_anterior)}.</p>
                <p className="folha-previa">Há dados novos depois da aprovação. Para ver as causas com eles, reabra o mês e gere de novo; até lá vale o número aprovado.</p>
              </>
            ) : (
              <>
                <p>{porQue.resumo}</p>
                {mudouDepois && <p className="folha-previa">Os lançamentos mudaram depois da aprovação: as causas usam os de agora; o resultado é o mesmo, mas algum valor está em outra linha da DRE.</p>}
                {porQue.causas.length > 0 && (
                  <table className="folha-tab">
                    <thead><tr><th>Causa</th><th className="num">Efeito no resultado</th></tr></thead>
                    <tbody>
                      {porQue.causas.map((c, i) => (
                        <tr key={i}>
                          <td><strong>{c.titulo}</strong><small>{c.detalhe}</small></td>
                          <td className="num">{c.efeito > 0 ? "+" : ""}{moeda(c.efeito)}</td>
                        </tr>
                      ))}
                    </tbody>
                    <tfoot>
                      <tr><th scope="row">Diferença no resultado</th><td className="num total-final"><span>{porQue.variacao > 0 ? "+" : ""}{moeda(porQue.variacao)}</span></td></tr>
                    </tfoot>
                  </table>
                )}
              </>
            )}
          </Bloco>
          <Bloco titulo="Caixa e vencidos">
            <table className="folha-tab">
              <tbody>
                <tr><td>Entradas</td><td className="num">{moeda(m.caixa.entradas)}</td></tr>
                <tr><td>Saídas</td><td className="num">{moeda(m.caixa.saidas)}</td></tr>
                <tr><td><strong>Saldo do mês</strong></td><td className="num"><strong>{moeda(m.caixa.saldo)}</strong></td></tr>
                <tr><td>A receber vencido ({qtd(m.a_receber_vencido.qtd, "título", "títulos")})</td><td className="num">{moeda(m.a_receber_vencido.valor)}</td></tr>
                <tr><td>A pagar vencido ({qtd(m.a_pagar_vencido.qtd, "título", "títulos")})</td><td className="num">{moeda(m.a_pagar_vencido.valor)}</td></tr>
              </tbody>
            </table>
          </Bloco>
          {e.destaques.length > 0 && (
            <Bloco titulo="Destaques">
              <ul>{e.destaques.map((d, i) => <li key={i}><strong>{d.titulo}</strong>: {d.explicacao}</li>)}</ul>
            </Bloco>
          )}
          {e.alertas.length > 0 && (
            <Bloco titulo="Pontos de atenção">
              <ul>
                {e.alertas.map((a, i) => (
                  <li key={i}><strong>{a.titulo}</strong> ({SEVERIDADE[a.severidade] ?? a.severidade}). {a.detalhe}{a.acao_sugerida && ` Ação sugerida: ${a.acao_sugerida}`}</li>
                ))}
              </ul>
            </Bloco>
          )}
          {e.perguntas_para_o_cliente.length > 0 && (
            <Bloco titulo="Precisamos que você confirme"><ol>{e.perguntas_para_o_cliente.map((p, i) => <li key={i}>{p}</li>)}</ol></Bloco>
          )}
          {e.pendencias.length > 0 && (
            <Bloco titulo="Pendências"><ul>{e.pendencias.map((p, i) => <li key={i}>{p}</li>)}</ul></Bloco>
          )}
          <tr>
            <td><p className="folha-rodape">Números calculados a partir dos lançamentos do mês. Gerado em {dataHora(f.gerado_em)}. Preparado com Ledvia.</p></td>
          </tr>
        </tbody>
      </table>
    </div>,
    document.body,
  );
}
