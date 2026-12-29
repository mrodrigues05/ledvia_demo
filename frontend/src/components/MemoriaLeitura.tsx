// O que o escritório já ensinou à Ledvia: a leitura de cada estrutura de
// planilha (o mês seguinte é lido sem IA) e os arquivos originais de cada
// cliente (dá para reler com a leitura atual).

import { useState } from "react";
import { Link } from "react-router-dom";
import { api, textoErro, type PreviaDesfazer } from "../api";
import { useAssincrono } from "../hooks";
import { competencia, data, dataHora, inteiro, moeda, qtd } from "../format";
import { Badge, CaixaErro, Cartao } from "./ui";

const ORIGEM: Record<string, string> = { ia: "lida pela IA", regras: "lida por regras", contador: "ajustada pelo contador" };

export function LeiturasLembradas() {
  const l = useAssincrono(() => api.leituras(), []);
  const [erro, setErro] = useState<string | null>(null);
  if (!l.dados || l.dados.length === 0) return null;
  async function esquecer(id: number) {
    setErro(null);
    try {
      await api.esquecerLeitura(id);
      l.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    }
  }
  return (
    <Cartao titulo={`Leituras lembradas (${l.dados.length})`}>
      <p className="suave">
        Cada estrutura de planilha que o escritório já enviou. Quando chega o relatório do mês seguinte, com a mesma estrutura, o motor aplica a mesma
        leitura direto: sem chamar a IA, mais rápido e sempre do mesmo jeito. Esqueça uma leitura para que a IA leia de novo.
      </p>
      {erro && <CaixaErro mensagem={erro} />}
      <ul className="fontes-lista">
        {l.dados.map((x) => (
          <li key={x.id}>
            <div>
              <strong>{x.exemplo ?? "planilha"}</strong>
              <small className="suave bloco">
                {ORIGEM[x.origem] ?? x.origem} · usada {qtd(x.usos, "vez", "vezes")} desde então · {dataHora(x.usada_em ?? x.criada_em)}
              </small>
            </div>
            <Badge tom={x.origem === "ia" ? "ia" : "neutro"} semIcone>{x.origem}</Badge>
            <button type="button" className="btn btn-sec btn-sm" onClick={() => esquecer(x.id)}>Esquecer</button>
          </li>
        ))}
      </ul>
    </Cartao>
  );
}

/** O que sai ao desfazer a importação de um arquivo, com a confirmação. Nada muda antes de "Desfazer". */
function Desfazer({ clienteId, previa: p, aoDesfazer, aoCancelar }: { clienteId: number; previa: PreviaDesfazer; aoDesfazer: (msg: string) => void; aoCancelar: () => void }) {
  const [editados, setEditados] = useState(false);
  const [ciente, setCiente] = useState(false);
  const [indo, setIndo] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const total = p.lancamentos + p.editados.length;
  const nada = p.lancamentos === 0 && p.editados.length === 0;
  const junto = [
    p.conciliacoes > 0 && `${qtd(p.conciliacoes, "conciliação com o extrato (o movimento volta a ficar sem conciliar)", "conciliações com o extrato (os movimentos voltam a ficar sem conciliar)")}`,
    p.duplicidades > 0 && qtd(p.duplicidades, "decisão de duplicidade", "decisões de duplicidade"),
    p.categorias.length > 0 && `${qtd(p.categorias.length, "conta do plano usada só aqui", "contas do plano usadas só aqui")} (${p.categorias.join(", ")})`,
  ].filter((x): x is string => typeof x === "string");
  const podeIr = !nada && (p.aprovados.length === 0 || ciente) && (p.lancamentos > 0 || editados);
  async function ir() {
    setIndo(true);
    setErro(null);
    try {
      const r = await api.desfazerImportacao(clienteId, p.arquivo_id, { lancamentos: total, apagar_editados: editados, ciente_aprovados: ciente });
      aoDesfazer(
        `Importação de ${p.arquivo} desfeita: ${qtd(r.apagados, "lançamento saiu", "lançamentos saíram")}` +
          (r.editados_mantidos > 0 ? `; ${qtd(r.editados_mantidos, "editado à mão ficou", "editados à mão ficaram")}` : "") +
          (r.previa.aprovados.length ? `. ${r.previa.aprovados.map(competencia).join(", ")} segue aprovado com o número antigo: reabra em Fechamento.` : "."),
      );
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setIndo(false);
    }
  }
  return (
    <div className="desfazer" role="region" aria-label={`Desfazer a importação de ${p.arquivo}`}>
      {nada ? (
        <p>Nenhum lançamento deste cliente veio só de {p.arquivo}{p.ficam > 0 && ` (${qtd(p.ficam, "lançamento também está", "lançamentos também estão")} em outro arquivo e fica)`}.</p>
      ) : (
        <>
          <p>
            <strong>{p.lancamentos === 1 ? "Sai" : "Saem"} {qtd(p.lancamentos, "lançamento", "lançamentos")} que {p.lancamentos === 1 ? "veio" : "vieram"} de {p.arquivo}</strong>: entradas{" "}
            <span className="num">{moeda(p.entradas)}</span>, saídas <span className="num">{moeda(p.saidas)}</span>. O resultado muda em{" "}
            <span className="num">{moeda(-p.resultado)}</span>.
          </p>
          {p.meses.length > 0 && (
            <ul>
              {p.meses.map((m) => (
                <li key={m.competencia}>
                  {competencia(m.competencia)}: {qtd(m.lancamentos, "lançamento", "lançamentos")}, entradas {moeda(m.entradas)}, saídas {moeda(m.saidas)}
                  {m.aprovado && " · mês aprovado"}
                </li>
              ))}
            </ul>
          )}
          <p className="suave">
            {junto.length > 0 && `Saem junto: ${junto.join("; ")}. `}Os totais do mês são refeitos.
            {p.ficam > 0 && ` ${qtd(p.ficam, "lançamento também está", "lançamentos também estão")} em outro arquivo e fica.`}
          </p>
          {p.removidos_pelo_envio > 0 && (
            <p className="suave">
              Este envio tirou {qtd(p.removidos_pelo_envio, "lançamento", "lançamentos")} de envios anteriores. Desfazer não os traz de volta: se precisar, envie de novo o arquivo certo.
            </p>
          )}
          {p.editados.length > 0 && (
            <div className="imp-aviso" role="status">
              <p>
                <strong>{qtd(p.editados.length, "lançamento deste arquivo foi editado", "lançamentos deste arquivo foram editados")} à mão.</strong> Sem marcar abaixo, {p.editados.length === 1 ? "ele fica" : "eles ficam"}.
              </p>
              <ul>
                {p.editados.slice(0, 8).map((x) => (
                  <li key={x.id}>
                    {data(x.data)} · {x.descricao} · {moeda(x.tipo === "receita" ? x.valor : -x.valor)} · {x.motivo}
                  </li>
                ))}
              </ul>
              <label>
                <input type="checkbox" checked={editados} onChange={(e) => setEditados(e.target.checked)} /> Apagar também {p.editados.length === 1 ? "o editado" : `os ${p.editados.length} editados`}
              </label>
            </div>
          )}
          {p.aprovados.length > 0 && (
            <div className="imp-aviso imp-aviso-forte" role="alert">
              <p>
                <strong>{p.aprovados.map(competencia).join(", ")} já {p.aprovados.length === 1 ? "está aprovado" : "estão aprovados"}.</strong> O número aprovado, que o cliente vê, não muda
                ao desfazer. Para corrigir, reabra o mês em <Link to="/fechamento">Fechamento</Link>, gere de novo e aprove outra vez.
              </p>
              <label>
                <input type="checkbox" checked={ciente} onChange={(e) => setCiente(e.target.checked)} /> Vi que o mês aprovado precisa ser reaberto
              </label>
            </div>
          )}
          <p className="suave">Fica registrado na auditoria, com quem desfez e quanto saiu.</p>
        </>
      )}
      {erro && <CaixaErro mensagem={erro} />}
      <div className="acoes-linha">
        {!nada && (
          <button type="button" className="btn btn-perigo btn-sm" disabled={!podeIr || indo} onClick={() => void ir()}>
            {indo ? "Desfazendo…" : `Desfazer: tirar ${qtd(p.lancamentos + (editados ? p.editados.length : 0), "lançamento", "lançamentos")}`}
          </button>
        )}
        <button type="button" className="btn btn-sec btn-sm" disabled={indo} onClick={aoCancelar}>{nada ? "Fechar" : "Cancelar"}</button>
      </div>
    </div>
  );
}

// o aviso de importação desfeita sobrevive à lista ser montada de novo (a tela de Fontes recarrega depois de desfazer)
let desfeita: { clienteId: number; msg: string } | null = null;

export function ArquivosDoCliente({ clienteId, aoReler }: { clienteId: number; aoReler?: () => void }) {
  const a = useAssincrono(() => api.arquivosDoCliente(clienteId), [clienteId]);
  const [desfazendo, setDesfazendo] = useState<PreviaDesfazer | null>(null);
  const [vendo, setVendo] = useState<number | null>(null);
  const [relendo, setRelendo] = useState<number | null>(null);
  const [msg, setMsgLocal] = useState<string | null>(() => (desfeita?.clienteId === clienteId ? desfeita.msg : null));
  const setMsg = (m: string | null) => {
    desfeita = null;
    setMsgLocal(m);
  };
  const [erro, setErro] = useState<string | null>(null);
  if (!a.dados || (a.dados.length === 0 && !msg)) return null;
  async function verDesfazer(id: number) {
    setVendo(id);
    setErro(null);
    setMsg(null);
    try {
      setDesfazendo(await api.previaDesfazer(clienteId, id));
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setVendo(null);
    }
  }
  async function reler(id: number) {
    setRelendo(id);
    setErro(null);
    setMsg(null);
    try {
      const r = await api.reler(id);
      const e = r.empresas.find((x) => x.cliente_id === clienteId) ?? r.empresas[0];
      setMsg(`${r.arquivo} relido (${r.leitura_por === "memoria" ? "leitura lembrada" : r.leitura_por === "ia" ? "leitura da IA" : "regras"}): ${qtd(e?.conferencia.linhas ?? 0, "lançamento", "lançamentos")}, ${qtd(e?.ingestao.brutos_novos ?? 0, "linha", "linhas")} com versão nova.`);
      a.recarregar();
      aoReler?.();
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setRelendo(null);
    }
  }
  return (
    <Cartao titulo="Arquivos originais">
      <p className="suave">
        Guardamos o arquivo exatamente como chegou. Releia depois de esquecer uma leitura ou corrigir o plano de contas. Arquivo gravado no cliente errado: desfaça a
        importação (antes de tirar, mostramos quantos lançamentos e quanto sai).
      </p>
      {erro && <CaixaErro mensagem={erro} />}
      {msg && <p>{msg}</p>}
      <ul className="fontes-lista">
        {a.dados.map((x) => (
          <li key={x.id} className="com-desfazer">
            <div>
              <strong>{x.nome}</strong>
              <small className="suave bloco">
                {inteiro(Math.ceil(x.tamanho / 1024))} KB · {x.enviado_por ?? "—"} · {dataHora(x.enviado_em)}
              </small>
            </div>
            <span className="arquivo-acoes">
              <button type="button" className="btn btn-sec btn-sm" disabled={relendo !== null || desfazendo !== null} onClick={() => reler(x.id)}>
                {relendo === x.id ? "Relendo…" : "Reler"}
              </button>
              <button type="button" className="btn btn-perigo-contorno btn-sm" disabled={relendo !== null || desfazendo !== null || vendo !== null} onClick={() => void verDesfazer(x.id)}>
                {vendo === x.id ? "Conferindo…" : "Desfazer esta importação"}
              </button>
            </span>
            {desfazendo?.arquivo_id === x.id && (
              <Desfazer
                clienteId={clienteId}
                previa={desfazendo}
                aoCancelar={() => setDesfazendo(null)}
                aoDesfazer={(m) => {
                  setDesfazendo(null);
                  setMsg(m);
                  desfeita = { clienteId, msg: m };
                  a.recarregar();
                  aoReler?.();
                }}
              />
            )}
          </li>
        ))}
      </ul>
    </Cartao>
  );
}
