import { useNavigate } from "react-router-dom";
import { api } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, moeda, pct } from "../format";
import { Icone } from "../components/Icone";
import { Badge, CaixaErro, Cartao, Skeleton, Vazio } from "../components/ui";

/** Carteira do escritório: quem precisa de atenção primeiro, e por quê. */
export function Carteira() {
  const res = useAssincrono(() => api.carteira(), []);
  const { selecionar } = useEstado();
  const navegar = useNavigate();
  const linhas = res.dados ?? [];
  const criticos = linhas.filter((l) => l.sinais.some((s) => s.tom === "critico")).length;
  const revisar = linhas.filter((l) => l.fechamento !== "revisado").length;

  function abrir(id: number, para: string) {
    selecionar(id);
    navegar(para);
  }

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Carteira</h1>
          <p className="suave">Todos os clientes do escritório, de quem precisa de atenção para quem está em dia</p>
        </div>
      </header>

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {res.dados && (
        <div className="carteira-resumo">
          <div><strong>{linhas.length}</strong><span>clientes</span></div>
          <div className={criticos ? "tom-critico" : ""}><strong>{criticos}</strong><span>com ponto crítico</span></div>
          <div className={revisar ? "tom-atencao" : ""}><strong>{revisar}</strong><span>fechamentos a gerar ou revisar</span></div>
        </div>
      )}

      <Cartao titulo="Prioridades">
        {res.carregando && !res.dados ? (
          <Skeleton altura={200} />
        ) : linhas.length === 0 ? (
          <Vazio titulo="Nenhum cliente ainda" icone="pessoa" />
        ) : (
          <ul className="carteira-lista">
            {linhas.map((l) => (
              <li key={l.cliente_id} className="carteira-item">
                <div className="carteira-cab">
                  <button type="button" className="carteira-nome" onClick={() => abrir(l.cliente_id, "/")}>
                    {l.nome}
                  </button>
                  <span className="suave">{competencia(l.competencia)}</span>
                  {l.sinais.length === 0 ? (
                    <Badge tom="bom">Em dia</Badge>
                  ) : l.sinais.some((s) => s.tom === "critico") ? (
                    <Badge tom="critico">Crítico</Badge>
                  ) : (
                    <Badge tom="atencao">Atenção</Badge>
                  )}
                </div>
                <dl className="carteira-numeros">
                  <div><dt>Receita</dt><dd className="mono">{moeda(l.receita)}</dd></div>
                  <div><dt>Resultado</dt><dd className={`mono ${l.resultado < 0 ? "negativo" : ""}`}>{moeda(l.resultado)}</dd></div>
                  <div><dt>Margem</dt><dd className="mono">{pct(l.margem)}</dd></div>
                  <div><dt>A receber vencido</dt><dd className="mono">{moeda(l.a_receber_vencido)}</dd></div>
                </dl>
                {l.sinais.length > 0 && (
                  <ul className="carteira-sinais">
                    {l.sinais.map((s) => (
                      <li key={s.texto} className={`tom-${s.tom}`}>
                        <Icone nome={s.tom === "critico" ? "alerta" : "info"} tamanho={14} /> {s.texto}
                      </li>
                    ))}
                  </ul>
                )}
                <div className="carteira-acoes">
                  <button type="button" className="btn btn-sec btn-sm" onClick={() => abrir(l.cliente_id, "/fechamento")}>Fechamento</button>
                  <button type="button" className="btn btn-sec btn-sm" onClick={() => abrir(l.cliente_id, "/fpa")}>FP&amp;A</button>
                  {l.fontes_com_problema > 0 && (
                    <button type="button" className="btn btn-sec btn-sm" onClick={() => abrir(l.cliente_id, "/fontes")}>Fontes</button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
      </Cartao>
      <p className="nota-pagina">
        Os sinais são regras fixas sobre os números do motor: prejuízo; margem abaixo de 5%; vencidos a receber acima de 10% da
        receita (crítico acima de 30%); fonte com erro ou desatualizada; fechamento não gerado ou não revisado; pendências de dados.
      </p>
    </div>
  );
}
