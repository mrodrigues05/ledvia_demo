// Saúde dos dados da carteira: o que está errado ou parado nos dados de cada cliente, com o
// R$ em jogo. Tudo vem do que o código já calculou (saúde das fontes, conferência gravada a
// cada leitura, exclusões suspensas); a tela só junta e ordena.

import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { api, type ProblemaDados } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { dataHora, moeda } from "../format";
import { Icone } from "../components/Icone";
import { Badge, CaixaErro, Cartao, Skeleton, Vazio } from "../components/ui";

const TOM = { critico: "critico", atencao: "atencao", info: "info" } as const;
const ORIGEM = { fonte: "Fonte", conferencia: "Conferência", exclusoes: "Exclusões" } as const;

function Problema({ p }: { p: ProblemaDados }) {
  return (
    <li className={`saude-prob tom-${p.gravidade}`}>
      <div className="porque-linha">
        <span>
          <Badge tom={TOM[p.gravidade]} semIcone>{ORIGEM[p.origem]}</Badge> <strong>{p.titulo}</strong>
        </span>
        {p.centavos != null && p.centavos > 0 && <span className="num">{moeda(p.centavos / 100)}</span>}
      </div>
      <small className="suave">{p.detalhe}</small>
    </li>
  );
}

export function SaudeDados() {
  const res = useAssincrono(() => api.saudeDados(), []);
  const { selecionar } = useEstado();
  const navegar = useNavigate();
  const [todos, setTodos] = useState(false);
  const d = res.dados;
  const comProblema = (d?.clientes ?? []).filter((c) => c.estado !== "ok");
  const lista = todos ? d?.clientes ?? [] : comProblema;

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Saúde dos dados</h1>
          <p className="suave">O que está errado ou parado nos dados de cada cliente, antes de virar número errado no fechamento</p>
        </div>
      </header>

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {res.carregando && !d && <Skeleton altura={120} />}
      {d && (
        <>
          {d.conferindo && (
            <p className="suave">
              <Icone nome="sync" tamanho={14} /> Conferindo os clientes que ainda não tinham conferência.{" "}
              <button type="button" className="link" onClick={res.recarregar}>Atualizar</button>
            </p>
          )}
          <div className="carteira-resumo quatro">
            <div><strong>{d.resumo.clientes}</strong><span>clientes</span></div>
            <div className={d.resumo.critico ? "tom-critico" : ""}><strong>{d.resumo.critico}</strong><span>com problema crítico</span></div>
            <div className={d.resumo.atencao ? "tom-atencao" : ""}><strong>{d.resumo.atencao}</strong><span>pedem atenção</span></div>
            <div className={d.resumo.centavos ? "tom-atencao" : ""}>
              <strong>{moeda(d.resumo.centavos / 100)}</strong>
              <span>em dados a conferir</span>
            </div>
          </div>

          <Cartao titulo="Backup">
            {d.backup.replica_externa ? (
              <p className="conf-ok">
                <Badge tom="bom">Réplica fora do servidor</Badge> cada mudança sobe para {d.backup.destino} em poucos segundos; 14 dias para trás.
              </p>
            ) : (
              <p className="conf-ok">
                <Badge tom="atencao">Só neste servidor</Badge> se o servidor se perder, as cópias vão junto. Defina LITESTREAM_REPLICA_URL (README, seção Backup).
              </p>
            )}
            {d.backup.arquivos &&
              (d.backup.arquivos.fora_do_servidor ? (
                <p className="conf-ok">
                  <Badge tom="bom">Arquivos originais fora do servidor</Badge> planilhas e extratos enviados ficam em {d.backup.arquivos.destino}.
                </p>
              ) : (
                <p className="conf-ok">
                  <Badge tom="atencao">Arquivos originais só neste servidor</Badge> planilhas e extratos enviados ficam numa pasta local. Defina
                  ARQUIVOS_URL ou LITESTREAM_REPLICA_URL (README, seção Backup).
                </p>
              ))}
          </Cartao>

          <Cartao
            titulo={todos ? "Todos os clientes" : "Clientes com problema"}
            acao={
              <button type="button" className="btn btn-sec btn-sm" onClick={() => setTodos(!todos)}>
                {todos ? "Só com problema" : `Ver todos (${d.clientes.length})`}
              </button>
            }
          >
            {lista.length === 0 ? (
              <Vazio titulo="Dados em dia" icone="conferido">
                Fontes atualizadas e nenhum problema na última conferência de cada cliente.
              </Vazio>
            ) : (
              <ul className="carteira-lista">
                {lista.map((c) => (
                  <li key={c.cliente_id} className="carteira-item">
                    <div className="carteira-cab">
                      <button
                        type="button"
                        className="carteira-nome"
                        onClick={() => {
                          selecionar(c.cliente_id);
                          navegar("/fontes");
                        }}
                      >
                        {c.nome}
                      </button>
                      {c.estado === "ok" ? <Badge tom="bom">Em dia</Badge> : c.estado === "critico" ? <Badge tom="critico">Crítico</Badge> : <Badge tom="atencao">Atenção</Badge>}
                      {c.centavos > 0 && <span className="num saude-total">{moeda(c.centavos / 100)}</span>}
                    </div>
                    {c.problemas.length > 0 && (
                      <ul className="saude-probs">
                        {c.problemas.map((p, i) => <Problema key={`${p.origem}-${i}`} p={p} />)}
                      </ul>
                    )}
                    <div className="carteira-acoes saude-acoes">
                      <small className="suave">{c.conferido_em ? `Conferido em ${dataHora(c.conferido_em)}` : "Ainda não conferido"}</small>
                      <button
                        type="button"
                        className="btn btn-sec btn-sm"
                        onClick={() => {
                          selecionar(c.cliente_id);
                          navegar("/fontes");
                        }}
                      >
                        <Icone nome="fontes" tamanho={14} /> Resolver em Fontes
                      </button>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </Cartao>
          <p className="suave">
            Os sócios recebem um e-mail quando aparece um problema novo: achado grave na conferência, lançamentos que somem da fonte de uma vez
            ou fonte parada (verificado de hora em hora). Fonte com erro avisa na própria falha.
          </p>
        </>
      )}
    </div>
  );
}
