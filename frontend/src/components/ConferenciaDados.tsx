// Conferência de qualidade dos dados e exclusões na origem: o que parece errado na base do
// cliente, com o valor em reais e a conta. Calculado em código depois de cada leitura;
// nada muda sem alguém aceitar (saldo inicial, exclusões suspensas, desfazer).

import { useState } from "react";
import { api, textoErro, type AchadoConferencia, type Conferencia, type ExclusaoOrigem } from "../api";
import { useAssincrono } from "../hooks";
import { data, dataHora, moeda, qtd } from "../format";
import { Badge, CaixaErro, Cartao, Skeleton } from "./ui";

const TOM = { alta: "critico", media: "atencao", info: "info" } as const;
const ROTULO = { alta: "Alta", media: "Atenção", info: "Info" } as const;

function Achado({ a, aoAplicar, ocupado }: { a: AchadoConferencia; aoAplicar: (a: AchadoConferencia) => void; ocupado: boolean }) {
  const [aberto, setAberto] = useState(false);
  return (
    <li className="conf-item">
      <div className="conf-cab">
        <Badge tom={TOM[a.gravidade] ?? "info"}>{ROTULO[a.gravidade] ?? a.gravidade}</Badge>
        <strong>{a.titulo}</strong>
        <span className="num conf-valor">{moeda(a.centavos / 100)}</span>
      </div>
      <p>{a.mensagem}</p>
      <div className="conf-acoes">
        <button type="button" className="link" onClick={() => setAberto(!aberto)} aria-expanded={aberto}>
          {aberto ? "Esconder a conta" : "Ver a conta"}
        </button>
        {a.acao?.tipo === "saldo_inicial" && (
          <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={() => aoAplicar(a)}>
            Usar saldo inicial de {moeda(a.acao.valor)}
          </button>
        )}
      </div>
      {aberto && (
        <ol className="conf-conta">
          {a.conta.map((p, i) => <li key={i}>{p}</li>)}
        </ol>
      )}
    </li>
  );
}

const SITUACAO = {
  cancelada: { tom: "neutro", rotulo: "Saiu das contas" },
  suspensa: { tom: "atencao", rotulo: "Suspensa: nada alterado" },
  voltou: { tom: "bom", rotulo: "Reapareceu na fonte" },
  desfeita: { tom: "info", rotulo: "Mantida pelo escritório" },
} as const;

function Exclusoes({ itens, clienteId, aoMudar }: { itens: ExclusaoOrigem[]; clienteId: number; aoMudar: () => void }) {
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const suspensas = itens.filter((x) => x.situacao === "suspensa");
  const porLeitura = new Map<number, ExclusaoOrigem[]>();
  for (const x of suspensas) if (x.ingestao_id != null) porLeitura.set(x.ingestao_id, [...(porLeitura.get(x.ingestao_id) ?? []), x]);
  const resolvidas = itens.filter((x) => x.situacao !== "suspensa");
  const recentes = resolvidas.slice(0, 8);
  const fora = itens.filter((x) => x.situacao === "cancelada");

  async function agir(f: () => Promise<unknown>) {
    setOcupado(true);
    setErro(null);
    try {
      await f();
      aoMudar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  return (
    <div className="conf-exclusoes">
      <h3>Excluídos no sistema de origem</h3>
      {fora.length > 0 && (
        <p className="suave">
          {fora.length === 1 ? "1 lançamento saiu" : `${fora.length} lançamentos saíram`} das contas ({moeda(fora.reduce((s, x) => s + x.valor, 0))}) porque
          não vêm mais da fonte. Se voltarem a aparecer, voltam sozinhos.
        </p>
      )}
      {erro && <CaixaErro mensagem={erro} />}
      {[...porLeitura.entries()].map(([ing, xs]) => (
        <div key={ing} className="conf-suspensas">
          <p>
            <strong>{qtd(xs.length, "lançamento", "lançamentos")} ({moeda(xs.reduce((s, x) => s + x.valor, 0))}) não {xs.length === 1 ? "veio" : "vieram"} da fonte em {dataHora(xs[0].criado_em)}.</strong>{" "}
            Foi muita coisa de uma vez: parece falha da fonte, então nada foi alterado. Se foram mesmo excluídos no ERP, aplique.
          </p>
          <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => void agir(() => api.aplicarExclusoes(clienteId, ing))}>
            Foram excluídos: tirar das contas
          </button>
        </div>
      ))}
      {recentes.length > 0 && (
        <ul className="conf-lista">
          {recentes.map((x) => (
            <li key={x.id}>
              <div className="porque-linha">
                <span>
                  {x.descricao ?? "Lançamento"} · {x.fonte}
                  {x.data_vencimento ? ` · vence ${data(x.data_vencimento)}` : ""}
                </span>
                <span className="num">{moeda(x.valor)}</span>
              </div>
              <div className="conf-acoes">
                <Badge tom={SITUACAO[x.situacao].tom} semIcone>{SITUACAO[x.situacao].rotulo}</Badge>
                {x.situacao === "cancelada" && (
                  <button type="button" className="link" disabled={ocupado} onClick={() => void agir(() => api.desfazerExclusao(clienteId, x.id))}>
                    Não foi excluído
                  </button>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
      {resolvidas.length > recentes.length && <small className="suave">e mais {resolvidas.length - recentes.length} anteriores</small>}
    </div>
  );
}

/** `semDados`: nenhuma leitura ainda. "Tudo confere" sobre uma base vazia enganaria. */
export function ConferenciaDados({ clienteId, semDados = false }: { clienteId: number; semDados?: boolean }) {
  const c = useAssincrono(() => api.conferencia(clienteId), [clienteId]);
  const ex = useAssincrono(() => api.exclusoesOrigem(clienteId), [clienteId]);
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

  async function rodar(f: () => Promise<unknown>) {
    setOcupado(true);
    setErro(null);
    try {
      const r = await f();
      if (r && typeof r === "object" && "achados" in r) c.definir(() => r as Conferencia);
      else c.recarregar();
      ex.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  const achados = c.dados?.achados ?? [];
  const exclusoes = ex.dados?.itens ?? [];
  return (
    <Cartao
      titulo="Conferência dos dados"
      acao={
        <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => void rodar(() => api.conferirDeNovo(clienteId))}>
          Conferir agora
        </button>
      }
    >
      {c.carregando && !c.dados && <Skeleton altura={60} />}
      {c.erro && <CaixaErro mensagem={c.erro} aoTentar={c.recarregar} />}
      {erro && <CaixaErro mensagem={erro} />}
      {c.dados && (
        <>
          <p className="suave">
            Roda depois de cada leitura: o extrato bate com o saldo do banco, datas impossíveis, valores fora do padrão da conta, mês que veio
            incompleto e totais mensais. {c.dados.calculado_em ? `Última conferência: ${dataHora(c.dados.calculado_em)}.` : ""}
          </p>
          {semDados ? (
            <p className="suave">Ainda não há dados deste cliente para conferir. Envie o primeiro arquivo acima.</p>
          ) : achados.length === 0 ? (
            <p className="conf-ok">
              <Badge tom="bom">Tudo confere</Badge> nenhum problema encontrado nos dados deste cliente.
            </p>
          ) : (
            <ul className="conf-achados">
              {achados.map((a, i) => (
                <Achado
                  key={`${a.regra}-${i}`}
                  a={a}
                  ocupado={ocupado}
                  aoAplicar={(x) => x.acao && void rodar(() => api.definirSaldoInicial(clienteId, x.acao!.conta_bancaria_id, x.acao!.valor))}
                />
              ))}
            </ul>
          )}
        </>
      )}
      {exclusoes.length > 0 && <Exclusoes itens={exclusoes} clienteId={clienteId} aoMudar={() => { ex.recarregar(); c.recarregar(); }} />}
    </Cartao>
  );
}
