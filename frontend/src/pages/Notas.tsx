// Notas fiscais × receita lançada: o que foi faturado e não entrou na receita, o que está na
// receita sem nota e a receita de nota cancelada, em reais e com a conta aberta. A ligação das
// notas com os lançamentos e todas as somas vêm do motor (motor::fiscal); a tela só mostra.

import { useState, type ReactNode } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { api, type NotaVenda, type ReceitaLancada } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaLonga, data, documentoFiscal, inteiro, moeda, qtd } from "../format";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { ValorAnimado } from "../components/Valor";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Vazio } from "../components/ui";

const reais = (c: number) => moeda(c / 100);

const FORA: Record<string, [string, string]> = {
  cancelada: ["cancelada", "canceladas"],
  substituida: ["substituída por outra", "substituídas por outras"],
  homologacao: ["de teste (homologação)", "de teste (homologação)"],
  nao_autorizada: ["não autorizada pela Sefaz", "não autorizadas pela Sefaz"],
  de_terceiros: ["de outra empresa: o CNPJ do cliente não aparece nela", "de outras empresas: o CNPJ do cliente não aparece nelas"],
  sem_valor: ["sem valor no XML", "sem valor no XML"],
};

const quem = (nome: string | null, doc: string | null) => (nome && nome !== doc ? nome : doc ? documentoFiscal(doc) : "Consumidor não identificado");
const modelo = (n: NotaVenda) => ({ nfce: "NFC-e", nfse: "NFS-e" })[n.modelo ?? ""] ?? "NF-e";

function Lista({ titulo, tom, centavos, total, explicacao, colunas, children }: { titulo: string; tom: "atencao" | "info"; centavos: number; total: number; explicacao: string; colunas: string[]; children: ReactNode[] }) {
  const [todos, setTodos] = useState(false);
  if (!total) return null;
  return (
    <Cartao titulo={<>{titulo} <Badge tom={tom} semIcone>{reais(centavos)}</Badge></>}>
      <p className="suave">{explicacao}</p>
      <div className="tabela-rolagem">
        <table className="tabela">
          <thead><tr>{colunas.map((c, i) => <th key={c} className={i >= 2 ? "num" : undefined}>{c}</th>)}</tr></thead>
          <tbody>{todos ? children : children.slice(0, 8)}</tbody>
        </table>
      </div>
      {children.length > 8 && (
        <button type="button" className="link" onClick={() => setTodos(!todos)}>
          {todos ? "Mostrar menos" : total > children.length ? `Mostrar as ${children.length} maiores` : `Mostrar todas (${inteiro(total)})`}
        </button>
      )}
    </Cartao>
  );
}

const linha = (id: number, dia: string, o_que: string, parte: string, valores: number[]) => (
  <tr key={id}>
    <td>{data(dia)}</td>
    <td>{o_que}<br /><small className="suave">{parte}</small></td>
    {valores.map((v, i) => <td key={i} className="num">{reais(v)}</td>)}
  </tr>
);

const linhaNota = (n: NotaVenda, valores = [n.centavos]) => linha(n.id, n.data, `${modelo(n)} ${n.numero ?? "sem número"}`, quem(n.nome, n.documento), valores);
const linhaReceita = (l: ReceitaLancada) => linha(l.id, l.data, l.descricao ?? l.documento ?? "Sem descrição", quem(l.contraparte, l.contraparte_documento), [l.centavos]);

/** O selo diz a causa, não o sinal da diferença: receita de nota cancelada não é nota faltando. */
export function causaDaDiferenca(c: { canceladas_lancadas: unknown[]; sem_nota: unknown[]; sem_lancamento: unknown[]; valor_diferente: unknown[] }): string {
  const causas = [
    c.sem_lancamento.length > 0 && "Falta receita",
    c.canceladas_lancadas.length > 0 && "Nota cancelada na receita",
    c.sem_nota.length > 0 && "Falta nota",
    c.valor_diferente.length > 0 && "Valor diferente",
  ].filter(Boolean) as string[];
  return causas.length === 1 ? causas[0] : causas.length > 1 ? `${causas.length} causas` : "A conferir";
}

export function Notas() {
  const { cliente } = useEstado();
  const [params] = useSearchParams();
  const [comp, setComp] = useState(params.get("competencia") ?? "");
  const r = useAssincrono(async () => {
    if (!cliente) return null;
    const d = await api.notasDoMes(cliente.id, comp || undefined);
    if (!comp) setComp(d.competencia);
    return d;
  }, [cliente?.id, comp]);

  if (!cliente) return <PrecisaCliente titulo="Notas fiscais" />;
  const d = r.dados;
  const c = d?.resumo;
  const semNotas = !!d && !!c && c.notas === 0 && !d.meses.length && !d.fora.length;

  return (
    <div className="pagina pagina-analise">
      <header className="pagina-cab">
        <div>
          <p className="analise-sobre">{cliente.nome} · Notas fiscais</p>
          <h1>Notas fiscais</h1>
          <p className="suave">{cliente.nome}{comp && ` · ${competenciaLonga(comp)}`}</p>
        </div>
        <SeletorCompetencia valor={comp} aoMudar={setComp} />
      </header>

      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {!d || !c ? (
        !r.erro && <Skeleton altura={280} />
      ) : semNotas ? (
        <Vazio titulo="Nenhuma nota fiscal ainda" icone="xml">
          <p>Envie os XML das notas, soltos ou num .zip, e veja aqui o que foi faturado e não está na receita. Vale NF-e, NFC-e e NFS-e, com os cancelamentos.</p>
          <Link className="btn btn-pri" to="/fontes">Enviar notas</Link>
        </Vazio>
      ) : (
        <>
          <div className="tiles checklist-tiles">
            <div className="tile">
              <span className="tile-rotulo">Vendas nas notas</span>
              <span className="tile-valor"><ValorAnimado v={c.notas_centavos / 100} /></span>
              <span className="tile-sub suave">{qtd(c.notas, "nota", "notas")}</span>
            </div>
            <div className="tile">
              <span className="tile-rotulo">Receita lançada</span>
              <span className="tile-valor"><ValorAnimado v={c.receita_centavos / 100} /></span>
              <span className="tile-sub suave">{qtd(c.receitas, "lançamento", "lançamentos")}</span>
            </div>
            <div className="tile">
              <span className="tile-rotulo">Diferença</span>
              <span className="tile-valor"><ValorAnimado v={c.diferenca_centavos / 100} /></span>
              <span className="tile-sub">
                {c.conta.length === 0 ? <Badge tom="bom">Confere ao centavo</Badge> : <Badge tom="atencao">{causaDaDiferenca(c)}</Badge>}
              </span>
            </div>
            <div className="tile">
              <span className="tile-rotulo">Compras nas notas</span>
              <span className="tile-valor"><ValorAnimado v={d.compras_centavos / 100} /></span>
              <span className="tile-sub suave">notas recebidas no mês</span>
            </div>
          </div>

          <Cartao titulo="De onde vem a diferença">
            {c.conta.length === 0 ? (
              <p className="suave">{c.notas ? `Cada uma das ${inteiro(c.notas)} notas tem a sua receita lançada, com o mesmo valor.` : "Nenhuma nota de venda neste mês."}</p>
            ) : (
              <dl className="lista-def">
                {c.conta.map((p) => <div key={p.rotulo}><dt>{p.rotulo}</dt><dd>{p.centavos > 0 ? "+ " : "− "}{reais(Math.abs(p.centavos))}</dd></div>)}
                <div className="forte"><dt>Notas menos receita</dt><dd>{reais(c.diferenca_centavos)}</dd></div>
              </dl>
            )}
            {c.devolucoes_centavos > 0 && <p className="suave">À parte: {reais(c.devolucoes_centavos)} em devoluções de venda, que reduzem a base do imposto.</p>}
            {d.fora.length > 0 && (
              <p className="suave">
                Fora da conta: {d.fora.map((f) => `${qtd(f.qtd, "nota", "notas")} ${(FORA[f.situacao] ?? [f.situacao, f.situacao])[f.qtd === 1 ? 0 : 1]} (${reais(f.centavos)})`).join("; ")}.
              </p>
            )}
          </Cartao>
          <Lista titulo="Notas sem receita lançada" tom="atencao" centavos={c.sem_lancamento_centavos} total={c.sem_lancamento.length} colunas={["Data", "Nota", "Valor"]}
            explicacao="Foram emitidas e não aparecem na receita: o resultado e o imposto estimado saem menores que o real.">
            {c.sem_lancamento.map((i) => d.notas[i]).filter(Boolean).map((n) => linhaNota(n))}
          </Lista>
          <Lista titulo="Receita de nota cancelada" tom="atencao" centavos={c.canceladas_lancadas_centavos} total={c.canceladas_lancadas.length} colunas={["Data", "Nota", "Receita lançada"]}
            explicacao="A nota foi cancelada, mas a venda continua lançada e entra na conta do imposto.">
            {c.canceladas_lancadas.filter((l) => d.notas[l.notas[0]]).map((l) => linhaNota(d.notas[l.notas[0]], [l.receita_centavos]))}
          </Lista>
          <Lista titulo="Notas lançadas com outro valor" tom="atencao" centavos={c.valor_diferente_centavos} total={c.valor_diferente.length} colunas={["Data", "Nota", "Na nota", "Na receita"]}
            explicacao="O número da nota está no lançamento, mas o valor não bate.">
            {c.valor_diferente.filter((l) => d.notas[l.notas[0]]).map((l) => linhaNota(d.notas[l.notas[0]], [l.notas_centavos, l.receita_centavos]))}
          </Lista>
          <Lista titulo="Receita sem nota" tom="info" centavos={c.sem_nota_centavos} total={c.sem_nota.length} colunas={["Data", "Lançamento", "Valor"]}
            explicacao="Falta enviar o XML ou falta emitir a nota.">
            {c.sem_nota.map((i) => d.lancamentos[i]).filter(Boolean).map(linhaReceita)}
          </Lista>
          <Cartao titulo="Mês a mês">
            <div className="tabela-rolagem">
              <table className="tabela tabela-compacta">
                <thead><tr><th>Mês</th><th className="num">Notas</th><th className="num so-largo">Receita</th><th className="num">Diferença</th></tr></thead>
                <tbody>
                  {[...d.meses].reverse().map((m) => (
                    <tr key={m.competencia} className={m.competencia === d.competencia ? "linha-atual" : undefined}>
                      <td><button type="button" className="link" onClick={() => setComp(m.competencia)}>{competencia(m.competencia)}</button></td>
                      <td className="num">{reais(m.notas_centavos)}</td>
                      <td className="num so-largo">{reais(m.receita_centavos)}</td>
                      <td className="num">{m.diferenca_centavos === 0 ? "confere" : reais(m.diferenca_centavos)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </Cartao>
          <p className="nota-pagina">
            A ligação usa o número da nota no lançamento; sem ele, o valor exato com até 5 dias de distância e o mesmo comprador; cupons são comparados
            pela soma do dia ou do mês. Venda, compra e devolução saem do CFOP de cada item.
          </p>
        </>
      )}
    </div>
  );
}
