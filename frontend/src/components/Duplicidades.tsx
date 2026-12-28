// Duplicidade ENTRE fontes: o mesmo dinheiro chegando por dois caminhos
// (planilha e ERP, contas a pagar e livro caixa). A regra (código) encontra
// os pares; o contador decide. Nada sai da DRE sozinho.

import { useState } from "react";
import { api, textoErro, type LadoDuplicidade } from "../api";
import { useAssincrono } from "../hooks";
import { data, dataHora, moeda, inteiro } from "../format";
import { Badge, CaixaErro, Cartao, Skeleton } from "./ui";

function Lado({ l, sugerido }: { l: LadoDuplicidade; sugerido: boolean }) {
  return (
    <div className="dup-lado">
      <div className="imp-etapa-cab">
        <strong>{l.fonte}</strong>
        {sugerido && <Badge tom="atencao" semIcone>regra sugere ignorar</Badge>}
      </div>
      <small className="suave bloco">
        {data(l.data)} · {moeda(l.valor)}
        {l.categoria ? ` · ${l.categoria}` : ""}
        {l.contraparte ? ` · ${l.contraparte}` : ""}
      </small>
      <span>{l.descricao ?? "—"}</span>
    </div>
  );
}

export function Duplicidades({ clienteId, aoMudar }: { clienteId: number; aoMudar?: () => void }) {
  const d = useAssincrono(() => api.duplicidades(clienteId), [clienteId]);
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

  async function agir(f: () => Promise<void>) {
    setOcupado(true);
    setErro(null);
    try {
      await f();
      d.recarregar();
      aoMudar?.();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  const pares = d.dados?.pares ?? [];
  const decisoes = d.dados?.decisoes ?? [];
  if (d.carregando && !d.dados) return <Skeleton altura={60} />;
  if (!d.dados || (pares.length === 0 && decisoes.length === 0)) return null;

  return (
    <Cartao titulo={`Possíveis duplicidades${pares.length ? ` (${pares.length})` : ""}`}>
      <p className="suave">
        A mesma linha repetida numa fonte (mesma data, valor, histórico e contraparte), ou mesmo tipo, mesmo valor ao centavo e datas a até{" "}
        {d.dados.dias_de_tolerancia} dias vindos de fontes diferentes. Se for o mesmo dinheiro, ignore um dos lados: ele sai da DRE e a decisão
        vale nas próximas sincronizações.
      </p>
      {erro && <CaixaErro mensagem={erro} />}
      {d.erro && <CaixaErro mensagem={d.erro} aoTentar={d.recarregar} />}
      {pares.length === 0 && <p className="suave">Nenhum par pendente.</p>}
      <ul className="dup-lista">
        {pares.map((p) => {
          const ignorar = p.sugerido_ignorar;
          const manter = ignorar === p.a.id ? p.b.id : p.a.id;
          const nomeIgnorar = ignorar === p.a.id ? p.a.fonte : p.b.fonte;
          const rotulo = p.mesma_fonte ? "É duplicado: ignorar a cópia" : `É o mesmo: ignorar o de ${nomeIgnorar}`;
          return (
            <li key={`${p.a.id}-${p.b.id}`} className="dup-par">
              <Lado l={p.a} sugerido={ignorar === p.a.id} />
              <Lado l={p.b} sugerido={ignorar === p.b.id} />
              <div className="acoes-linha">
                <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={() => agir(() => api.ignorarDuplicado(clienteId, ignorar, manter))}>
                  {rotulo}
                </button>
                {!p.mesma_fonte && (
                  <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => agir(() => api.ignorarDuplicado(clienteId, manter, ignorar))}>
                    Ignorar o outro
                  </button>
                )}
                <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => agir(() => api.naoEDuplicado(clienteId, p.a.id, p.b.id))}>
                  Não é duplicado
                </button>
              </div>
            </li>
          );
        })}
      </ul>
      {decisoes.length > 0 && (
        <details className="avisos">
          <summary>{decisoes.length === 1 ? "1 decisão tomada" : `${inteiro(decisoes.length)} decisões tomadas`}</summary>
          <ul>
            {decisoes.map((x) => (
              <li key={x.id}>
                {x.decisao === "ignorar" ? "Ignorado" : "Não é duplicado"}: {x.descricao ?? `lançamento ${x.lancamento_id}`} ({moeda(x.valor)}) · {x.decidido_por ?? "—"} · {dataHora(x.decidido_em)}{" "}
                <button type="button" className="btn-link" disabled={ocupado} onClick={() => agir(() => api.desfazerDuplicidade(clienteId, x.id))}>
                  desfazer
                </button>
              </li>
            ))}
          </ul>
        </details>
      )}
    </Cartao>
  );
}
