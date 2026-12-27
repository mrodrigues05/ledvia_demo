// Cada chamada à IA do escritório: o que pediu, quanto demorou, por que parou,
// quais ferramentas usou, custo estimado e erro. Base para melhorar os agentes.

import { useState } from "react";
import { api } from "../../api";
import { useAssincrono } from "../../hooks";
import { dataHora, inteiro, nomeFerramenta, pct } from "../../format";
import { Badge, CaixaErro, Cartao, Skeleton } from "../ui";
import { Icone } from "../Icone";

export const ROTULO_ORIGEM: Record<string, string> = {
  chat: "Assistente",
  fechamento: "Fechamento",
  fechamento_correcao: "Fechamento (correção)",
  leitura_planilha: "Leitura de planilha",
  classificacao_planilha: "Classificação de contas",
  correcao_planilha: "Leitura (autocorreção)",
  preparar_mes: "Preparar o mês",
  rotina: "Rotina",
};

function segundos(ms: number | null) {
  return ms === null ? "—" : `${(ms / 1000).toLocaleString("pt-BR", { maximumFractionDigits: 1 })} s`;
}
function dolar(v: number | null) {
  return v === null ? "—" : `US$ ${v.toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 4 })}`;
}

export function RegistroIa() {
  const [origem, setOrigem] = useState<string>("");
  const r = useAssincrono(() => api.registroIa(origem || undefined), [origem]);
  return (
    <Cartao
      titulo="Registro da IA"
      acao={
        <button type="button" className="btn-icone" onClick={r.recarregar} aria-label="Atualizar">
          <Icone nome="sync" tamanho={16} />
        </button>
      }
    >
      <p className="suave">Cada chamada ao modelo, com tempo, motivo da parada, ferramentas pedidas e custo estimado (preço de lista; a fatura oficial é a do Console).</p>
      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {r.carregando && !r.dados && <Skeleton altura={120} />}
      {r.dados && (
        <>
          <h3>Últimos 30 dias</h3>
          {r.dados.resumo_30d.length === 0 ? (
            <p className="suave">Nenhuma chamada à IA ainda.</p>
          ) : (
            <div className="tabela-rolagem">
              <table className="tabela tabela-compacta">
                <thead>
                  <tr>
                    <th>Origem</th>
                    <th className="num">Chamadas</th>
                    <th className="num">Erros</th>
                    <th className="num">Tempo p50</th>
                    <th className="num">Tempo p95</th>
                    <th className="num">Tokens (entrada / saída)</th>
                    <th className="num">Cache</th>
                    <th className="num">Custo</th>
                  </tr>
                </thead>
                <tbody>
                  {r.dados.resumo_30d.map((x) => (
                    <tr key={x.origem}>
                      <td>{ROTULO_ORIGEM[x.origem] ?? x.origem}</td>
                      <td className="num">{inteiro(x.chamadas)}</td>
                      <td className="num">{x.erros > 0 ? <Badge tom="critico" semIcone>{x.erros}</Badge> : 0}</td>
                      <td className="num">{segundos(x.p50_ms)}</td>
                      <td className="num">{segundos(x.p95_ms)}</td>
                      <td className="num">{inteiro(x.tokens_entrada)} / {inteiro(x.tokens_saida)}</td>
                      <td className="num">{x.taxa_cache === null ? "—" : pct(x.taxa_cache)}</td>
                      <td className="num">{dolar(x.custo_usd)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          <div className="registro-cab">
            <h3>Regras que a IA segue</h3>
          </div>
          <p className="suave">
            O sistema confere cada resposta do assistente e cada texto de fechamento, sem gastar com IA. A contagem é de respostas que quebraram a regra em 30 dias.
          </p>
          <div className="tabela-rolagem">
            <table className="tabela tabela-compacta">
              <thead>
                <tr>
                  <th>Regra</th>
                  <th>Se quebrar no assistente</th>
                  <th className="num">Quebras</th>
                </tr>
              </thead>
              <tbody>
                {r.dados.regras.map((x) => (
                  <tr key={x.id}>
                    <td>
                      {x.nome}
                      <small className="suave bloco">{x.texto}</small>
                    </td>
                    <td>{x.acao === "refazer" ? "A IA refaz; se repetir, a resposta não aparece" : "A resposta aparece com um aviso"}</td>
                    <td className="num">{x.falhas_30d > 0 ? <Badge tom="atencao" semIcone>{x.falhas_30d}</Badge> : 0}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {(r.dados.chamadas.length > 0 || origem) && (
            <>
          <div className="registro-cab">
            <h3>Chamadas recentes</h3>
            <label className="imp-filtro">
              <span>Origem</span>
              <select value={origem} onChange={(e) => setOrigem(e.target.value)}>
                <option value="">Todas</option>
                {Object.entries(ROTULO_ORIGEM).map(([k, v]) => (
                  <option key={k} value={k}>{v}</option>
                ))}
              </select>
            </label>
          </div>
          {r.dados.chamadas.length === 0 ? (
            <p className="suave">Nenhuma chamada desta origem.</p>
          ) : (
          <div className="tabela-rolagem imp-contas">
            <table className="tabela tabela-compacta">
              <thead>
                <tr>
                  <th>Quando</th>
                  <th>Origem</th>
                  <th>Cliente / referência</th>
                  <th className="num">Tempo</th>
                  <th>Parada</th>
                  <th>Ferramentas</th>
                  <th className="num">Tokens</th>
                  <th className="num">Custo</th>
                </tr>
              </thead>
              <tbody>
                {r.dados.chamadas.map((c) => (
                  <tr key={c.id}>
                    <td>{dataHora(c.criado_em)}</td>
                    <td>{ROTULO_ORIGEM[c.origem] ?? c.origem}</td>
                    <td>
                      {c.cliente ?? "—"}
                      {c.referencia && <small className="suave bloco">{c.referencia}</small>}
                    </td>
                    <td className="num">{segundos(c.duracao_ms)}</td>
                    <td>
                      {c.erro ? <Badge tom="critico">{c.erro.slice(0, 80)}</Badge> : (c.parada ?? "—")}
                      {c.regras.length > 0 && (
                        <span className="bloco">
                          <Badge tom="atencao">Quebrou: {c.regras.join(", ")}</Badge>
                        </span>
                      )}
                    </td>
                    <td>{c.ferramentas.length ? c.ferramentas.map(nomeFerramenta).join(", ") : "—"}</td>
                    <td className="num">{inteiro(c.tokens_entrada + c.tokens_cache_lido)} / {inteiro(c.tokens_saida)}</td>
                    <td className="num">{dolar(c.custo_usd)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          )}
            </>
          )}
        </>
      )}
    </Cartao>
  );
}
