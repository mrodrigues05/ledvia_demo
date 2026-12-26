import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { api, textoErro, type LoteFechamento } from "../api";
import { useEstado } from "../estado";
import { useAcesso } from "../components/Acesso";
import { useAssincrono } from "../hooks";
import { competencia, competenciaAnterior, dataHora, rotuloModelo, qtd } from "../format";
import { Icone } from "../components/Icone";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Spinner } from "../components/ui";

const STATUS: Record<string, { tom: "bom" | "atencao" | "neutro"; rotulo: string }> = {
  sem_fechamento: { tom: "neutro", rotulo: "Não gerado" },
  rascunho: { tom: "atencao", rotulo: "Rascunho" },
  revisado: { tom: "bom", rotulo: "Revisado" },
};

/** Fila do mês: gerar todos os rascunhos de uma vez e revisar um a um. */
export function FilaFechamentos() {
  const { usuario } = useAcesso();
  const { selecionar } = useEstado();
  const navegar = useNavigate();
  const [comp, setComp] = useState(competenciaAnterior());
  const fila = useAssincrono(() => api.filaFechamentos(comp), [comp]);
  const [lote, setLote] = useState<LoteFechamento | null>(null);
  const [erro, setErro] = useState<string | null>(null);

  // acompanha o lote em andamento
  useEffect(() => {
    if (!lote || lote.concluido_em) return;
    const t = setInterval(async () => {
      try {
        const l = await api.lote(lote.id);
        setLote(l);
        if (l.concluido_em) fila.recarregar();
      } catch (e) {
        setErro(textoErro(e));
      }
    }, 1500);
    return () => clearInterval(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lote?.id, lote?.concluido_em]);

  async function gerarTodos() {
    setErro(null);
    try {
      setLote(await api.gerarLote(comp));
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  function abrir(id: number) {
    selecionar(id);
    navegar(`/fechamento?competencia=${comp}`);
  }

  const itens = fila.dados?.itens ?? [];
  const n = (s: string) => itens.filter((i) => i.status === s).length;
  const andamento = lote && !lote.concluido_em;

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Fila de fechamentos</h1>
          <p className="suave">Gere os rascunhos de todos os clientes de uma vez e revise na ordem: o que tem problema aparece primeiro</p>
        </div>
        <div className="acoes-linha">
          <SeletorCompetencia valor={comp} aoMudar={setComp} />
          <button type="button" className="btn btn-pri" onClick={gerarTodos} disabled={!!andamento}>
            {andamento ? <Spinner rotulo="Gerando…" /> : <><Icone nome="assistente" tamanho={15} /> Gerar todos os rascunhos</>}
          </button>
        </div>
      </header>
      {erro && <CaixaErro mensagem={erro} />}
      {lote && (
        <div className={`aviso-gerando${lote.concluido_em ? " concluido" : ""}`} role="status">
          {andamento ? <Spinner /> : <Icone nome="conferido" tamanho={16} />}
          {andamento
            ? `Gerando os rascunhos de ${competencia(lote.competencia)} para ${lote.total} clientes… você pode sair desta tela.`
            : `${lote.gerados} gerados, ${lote.pulados} já revisados (mantidos), ${lote.falhas} com falha.`}
          {lote.detalhes?.filter((d) => d.resultado === "falhou").map((d) => (
            <small key={d.cliente_id} className="bloco erro-acesso">{d.nome}: {d.erro}</small>
          ))}
        </div>
      )}

      {fila.dados && (
        <div className="carteira-resumo">
          <div className={n("sem_fechamento") ? "tom-atencao" : ""}><strong>{n("sem_fechamento")}</strong><span>não gerados</span></div>
          <div className={n("rascunho") ? "tom-atencao" : ""}><strong>{n("rascunho")}</strong><span>para revisar</span></div>
          <div><strong>{n("revisado")}</strong><span>revisados</span></div>
        </div>
      )}

      <Cartao titulo={`Clientes · ${competencia(comp)}`}>
        {fila.erro && <CaixaErro mensagem={fila.erro} aoTentar={fila.recarregar} />}
        {fila.carregando && !fila.dados && <Skeleton altura={120} />}
        {fila.dados && (
          <table className="tabela tabela-fila">
            <thead><tr><th>Cliente</th><th>Situação</th><th>Conferência</th><th className="num">Alertas</th><th className="num">Edições</th><th /></tr></thead>
            <tbody>
              {itens.map((i) => {
                const s = STATUS[i.status];
                return (
                  <tr key={i.cliente_id}>
                    <td>{i.cliente}</td>
                    <td>
                      <Badge tom={s.tom}>{s.rotulo}</Badge>
                      {i.gerado_em && <small className="suave bloco">{rotuloModelo(i.gerado_por ?? "")} · {dataHora(i.gerado_em)}{i.revisado_por ? ` · por ${i.revisado_por}` : ""}</small>}
                    </td>
                    <td>
                      {i.status === "sem_fechamento" ? "—" : i.numeros_sem_origem > 0
                        ? <Badge tom="critico">{qtd(i.numeros_sem_origem, "número sem origem", "números sem origem")}</Badge>
                        : <Badge tom="bom">Números conferidos</Badge>}
                    </td>
                    <td className="num">
                      {i.status === "sem_fechamento" ? "—" : (
                        <span className="fila-alertas">
                          {i.alertas_altos > 0 && <Badge tom="critico">{qtd(i.alertas_altos, "alto", "altos")}</Badge>}
                          {qtd(i.alertas, "alerta", "alertas")}
                        </span>
                      )}
                    </td>
                    <td className="num">{i.status === "sem_fechamento" ? "—" : i.edicoes}</td>
                    <td className="num"><button type="button" className="btn btn-sec btn-sm" onClick={() => abrir(i.cliente_id)}>Abrir</button></td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </Cartao>

      <ConfiguracaoAutomatica podeEditar={usuario.papel === "socio"} />
    </div>
  );
}

function ConfiguracaoAutomatica({ podeEditar }: { podeEditar: boolean }) {
  const conf = useAssincrono(() => api.configuracaoEscritorio(), []);
  const [dia, setDia] = useState<string>("");
  const [salvo, setSalvo] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  useEffect(() => {
    if (conf.dados) setDia(conf.dados.dia_fechamento_auto ? String(conf.dados.dia_fechamento_auto) : "");
  }, [conf.dados]);

  async function salvar() {
    setErro(null);
    try {
      const c = await api.salvarConfiguracaoEscritorio({ dia_fechamento_auto: dia ? Number(dia) : null });
      conf.definir(() => c);
      setSalvo(true);
      setTimeout(() => setSalvo(false), 2000);
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  return (
    <Cartao titulo="Geração automática">
      <p className="suave">
        No dia escolhido de cada mês, a Ledvia gera sozinha os rascunhos do mês anterior para todos os clientes (os já revisados ficam como estão).
        Os números saem do motor; a revisão continua com a equipe.
      </p>
      <div className="acoes-linha">
        <label className="campo"><span>Dia do mês</span>
          <select value={dia} onChange={(e) => setDia(e.target.value)} disabled={!podeEditar}>
            <option value="">Desligado</option>
            {Array.from({ length: 28 }, (_, i) => i + 1).map((d) => <option key={d} value={d}>Dia {d}</option>)}
          </select>
        </label>
        {podeEditar && <button type="button" className="btn btn-sec" onClick={salvar}>{salvo ? "Salvo" : "Salvar"}</button>}
        {!podeEditar && <small className="suave">Só o sócio muda esta configuração.</small>}
      </div>
      {erro && <CaixaErro mensagem={erro} />}
    </Cartao>
  );
}
