import { useState } from "react";
import { Navigate } from "react-router-dom";
import { api, textoErro, type ContaGerencial } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { inteiro, moeda } from "../format";
import { useAcesso } from "../components/Acesso";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, Skeleton, Vazio } from "../components/ui";

/** De-para categoria → grupo da DRE. A escolha do contador vale para sempre. */
export function PlanoContas() {
  const { usuario } = useAcesso();
  const { cliente, selecao } = useEstado();
  const id = cliente?.id ?? null;
  const res = useAssincrono(id !== null ? () => api.planoContas(id) : null, [id]);
  const [contas, setContas] = useState<Record<number, ContaGerencial>>({});
  const [salvando, setSalvando] = useState<number | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [filtro, setFiltro] = useState<"todas" | "pendentes" | "manuais">("todas");

  if (usuario.papel === "cliente") return <Navigate to="/" replace />;
  if (selecao === "todos") return <PrecisaCliente titulo="Plano de contas" />;
  if (!cliente) return null;

  async function mudar(c: ContaGerencial, grupo: string | null) {
    if (id === null) return;
    setSalvando(c.id);
    setErro(null);
    try {
      const nova = await api.reclassificar(id, c.id, grupo);
      setContas((m) => ({ ...m, [c.id]: nova }));
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setSalvando(null);
    }
  }

  const lista = (res.dados?.contas ?? []).map((c) => contas[c.id] ?? c);
  const pendentes = lista.filter((c) => c.grupo === "nao_classificado").length;
  const visiveis = lista.filter((c) =>
    filtro === "pendentes" ? c.grupo === "nao_classificado" : filtro === "manuais" ? c.manual : true,
  );

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Plano de contas</h1>
          <p className="suave">{cliente.nome} · em que linha da DRE cada categoria entra</p>
        </div>
      </header>

      <p className="nota-pagina">
        A Ledvia sugere o grupo pelo nome da categoria. Quando você escolhe outro, a escolha fica marcada como sua e
        nenhuma sincronização a desfaz. A DRE, o fechamento e o FP&amp;A passam a usar o novo grupo na hora.
      </p>

      {erro && <CaixaErro mensagem={erro} />}
      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}

      <Cartao
        titulo="Categorias"
        acao={
          <div className="segmentado" role="group" aria-label="Filtro">
            {(["todas", "pendentes", "manuais"] as const).map((f) => (
              <button key={f} type="button" className={filtro === f ? "ativo" : ""} aria-pressed={filtro === f} onClick={() => setFiltro(f)}>
                {f === "todas" ? "Todas" : f === "pendentes" ? `Não classificadas (${pendentes})` : "Ajustadas por você"}
              </button>
            ))}
          </div>
        }
      >
        {res.carregando && !res.dados ? (
          <Skeleton altura={220} />
        ) : visiveis.length === 0 ? (
          <Vazio titulo={filtro === "pendentes" ? "Tudo classificado" : "Nada por aqui"} icone="conferido" />
        ) : (
          <div className="rolagem-tabela">
            <table className="tabela plano-contas">
              <thead>
                <tr>
                  <th>Categoria</th>
                  <th>Tipo</th>
                  <th className="direita">Lançamentos</th>
                  <th className="direita">Total</th>
                  <th>Grupo da DRE</th>
                  <th>Origem</th>
                </tr>
              </thead>
              <tbody>
                {visiveis.map((c) => (
                  <tr key={c.id}>
                    <td>{c.nome}</td>
                    <td className="suave">{c.tipo === "receita" ? "Receita" : "Despesa"}</td>
                    <td className="direita mono">{inteiro(c.lancamentos)}</td>
                    <td className="direita mono">{moeda(c.total)}</td>
                    <td>
                      <select
                        className="sel-grupo"
                        aria-label={`Grupo da DRE de ${c.nome}`}
                        value={c.grupo}
                        disabled={salvando === c.id}
                        onChange={(e) => mudar(c, e.target.value)}
                      >
                        {res.dados?.grupos.map((g) => (
                          <option key={g.grupo} value={g.grupo}>{g.rotulo}</option>
                        ))}
                      </select>
                    </td>
                    <td>
                      {c.manual ? (
                        <span className="origem-conta">
                          <Badge tom="info" semIcone>Ajustada</Badge>
                          <button type="button" className="link" onClick={() => mudar(c, null)} disabled={salvando === c.id}>
                            voltar à sugestão
                          </button>
                        </span>
                      ) : c.grupo === "nao_classificado" ? (
                        <Badge tom="atencao">Pendente</Badge>
                      ) : (
                        <Badge tom="neutro" semIcone>Sugestão</Badge>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Cartao>
    </div>
  );
}
