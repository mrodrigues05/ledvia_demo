import { useNavigate } from "react-router-dom";
import { api } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, inteiro, moeda, pct, qtd } from "../format";
import { Icone } from "../components/Icone";
import { Badge, CaixaErro, Cartao, Skeleton, Vazio } from "../components/ui";
import { useAcesso } from "../components/Acesso";

/** O que o Ledvia entregou ao escritório (só sócio). Números do motor, premissa explícita. */
function ValorEntregue() {
  const op = useAssincrono(() => api.operacao(), []);
  if (!op.dados) return null;
  const v = op.dados.valor;
  const ia = v.ia_30d;
  const emailsFalhos = op.dados.emails_sistema["falhou"] ?? 0;
  const semReplica = op.dados.backup?.replica_externa === false;
  return (
    <Cartao titulo="Valor entregue">
      <div className="ese-cards">
        <div>
          <span className="suave">Fechamentos revisados</span>
          <strong>{inteiro(v.fechamentos_revisados)}</strong>
          <small className="suave">{v.pct_aprovados_sem_edicao != null ? `${pct(v.pct_aprovados_sem_edicao)} aprovados sem editar o texto` : "nenhum ainda"}</small>
        </div>
        <div>
          <span className="suave">Horas poupadas (estimativa)</span>
          <strong>{v.horas_poupadas_estimadas.toLocaleString("pt-BR")} h</strong>
          <small className="suave" title={v.premissa_horas}>{v.premissa_horas.split(" (")[0]}</small>
        </div>
        <div>
          <span className="suave">IA nos últimos 30 dias</span>
          <strong>{qtd(ia.chamadas, "chamada", "chamadas")}</strong>
          <small className="suave">
            {ia.custo_estimado_usd != null ? `≈ US$ ${ia.custo_estimado_usd.toFixed(2).replace(".", ",")} (preço de lista)` : "custo: modelo sem preço cadastrado"}
          </small>
        </div>
        <div>
          <span className="suave">Correções do verificador</span>
          <strong>{inteiro(ia.correcoes_do_verificador)}</strong>
          <small className="suave">vezes que a IA citou número sem origem e refez o texto</small>
        </div>
      </div>
      {(op.dados.fontes.com_erro > 0 || emailsFalhos > 0 || semReplica) && (
        <p className="suave">
          {op.dados.fontes.com_erro > 0 && <Badge tom="critico">{op.dados.fontes.com_erro} fonte(s) com erro</Badge>}{" "}
          {emailsFalhos > 0 && <Badge tom="atencao">{emailsFalhos} e-mail(s) não enviados</Badge>}{" "}
          {semReplica && (
            <span title="Defina LITESTREAM_REPLICA_URL no servidor (README, seção Backup)">
              <Badge tom="atencao">Backup só neste servidor: sem cópia fora dele</Badge>
            </span>
          )}
        </p>
      )}
    </Cartao>
  );
}

/** Carteira do escritório: quem precisa de atenção primeiro, e por quê. */
export function Carteira() {
  const ehSocio = useAcesso().usuario.papel === "socio";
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

      {ehSocio && <ValorEntregue />}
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
                  <div><dt>Receita</dt><dd className="num">{moeda(l.receita)}</dd></div>
                  <div><dt>Resultado</dt><dd className={`num ${l.resultado < 0 ? "negativo" : ""}`}>{moeda(l.resultado)}</dd></div>
                  <div><dt>Margem</dt><dd className="num">{pct(l.margem)}</dd></div>
                  <div><dt>A receber vencido</dt><dd className="num">{moeda(l.a_receber_vencido)}</dd></div>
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
