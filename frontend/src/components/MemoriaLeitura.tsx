// O que o escritório já ensinou à Ledvia: a leitura de cada estrutura de
// planilha (o mês seguinte é lido sem IA) e os arquivos originais de cada
// cliente (dá para reler com a leitura atual).

import { useState } from "react";
import { api, textoErro } from "../api";
import { useAssincrono } from "../hooks";
import { dataHora, inteiro, qtd } from "../format";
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

export function ArquivosDoCliente({ clienteId, aoReler }: { clienteId: number; aoReler?: () => void }) {
  const a = useAssincrono(() => api.arquivosDoCliente(clienteId), [clienteId]);
  const [relendo, setRelendo] = useState<number | null>(null);
  const [msg, setMsg] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  if (!a.dados || a.dados.length === 0) return null;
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
      <p className="suave">Guardamos o arquivo exatamente como chegou. Releia depois de esquecer uma leitura ou corrigir o plano de contas.</p>
      {erro && <CaixaErro mensagem={erro} />}
      {msg && <p>{msg}</p>}
      <ul className="fontes-lista">
        {a.dados.map((x) => (
          <li key={x.id}>
            <div>
              <strong>{x.nome}</strong>
              <small className="suave bloco">
                {inteiro(Math.ceil(x.tamanho / 1024))} KB · {x.enviado_por ?? "—"} · {dataHora(x.enviado_em)}
              </small>
            </div>
            <button type="button" className="btn btn-sec btn-sm" disabled={relendo !== null} onClick={() => reler(x.id)}>
              {relendo === x.id ? "Relendo…" : "Reler"}
            </button>
          </li>
        ))}
      </ul>
    </Cartao>
  );
}
