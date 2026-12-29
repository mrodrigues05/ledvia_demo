import { useEffect, useState } from "react";
import { Navigate } from "react-router-dom";
import { api, textoErro, type EspecieAjuste, type ItemAjuste, type PainelAjustes } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competenciaLonga, data, dataHora, moeda } from "../format";
import { useAcesso } from "../components/Acesso";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { toast } from "sonner";
import { Moeda } from "../components/MoedaTabela";
import { NumeroAnimado, ValorAnimado } from "../components/Valor";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Vazio } from "../components/ui";

const ESPECIE: Record<EspecieAjuste, string> = {
  lancar_movimento: "Lançar movimento do extrato",
  conciliar: "Conciliar com título pago",
  definir_conta: "Pôr o título na conta do extrato",
  provisionar: "Provisionar despesa recorrente",
  estornar_provisao: "Estornar provisão",
};

const reais = (c: number) => moeda(c / 100);
const NOVA = "nova";

/** Ajustes do fechamento: o agente confere o mês e propõe lançamentos; o escritório aprova. */
export function Ajustes() {
  const { usuario } = useAcesso();
  const { cliente } = useEstado();
  const [comp, setComp] = useState("");
  const [versao, setVersao] = useState(0);
  const [atual, setAtual] = useState<PainelAjustes | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [aviso, setAviso] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState<string | null>(null);
  // categoria escolhida por item (id da categoria ou "nova")
  const [escolha, setEscolha] = useState<Record<string, string>>({});
  const r = useAssincrono(async () => {
    if (!cliente) return null;
    const d = await api.ajustes(cliente.id, comp || undefined);
    if (!comp) setComp(d.competencia);
    return d;
  }, [cliente?.id, comp, versao]);

  useEffect(() => {
    setAtual(null);
    setEscolha({});
    setAviso(null);
    setErro(null);
  }, [cliente?.id, comp]);
  useEffect(() => setAtual(null), [r.dados]);

  if (usuario.papel === "cliente") return <Navigate to="/" replace />;
  if (!cliente) return <PrecisaCliente titulo="Ajustes do fechamento" />;

  const d = atual ?? r.dados;
  const id = cliente.id;

  async function agir(chave: string, f: () => Promise<unknown>, sucesso?: string) {
    setErro(null);
    setAviso(null);
    setOcupado(chave);
    try {
      await f();
      setVersao((v) => v + 1);
      if (sucesso) toast.success(sucesso);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(null);
    }
  }

  async function rodarAgente() {
    if (!d) return;
    setErro(null);
    setAviso(null);
    setOcupado("agente");
    try {
      const res = await api.rodarAgenteAjustes(id, d.competencia);
      setAtual(res.painel);
      const n = res.propostas_novas;
      setAviso(
        (n === 0 ? "Nenhum ajuste novo para propor." : n === 1 ? "1 ajuste proposto para aprovação." : `${n} ajustes propostos para aprovação.`) +
          (res.nao_propostos.length ? ` Não deu para propor: ${res.nao_propostos.join("; ")}` : ""),
      );
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(null);
    }
  }

  /** O ajuste com a categoria escolhida na tela (se mudou). */
  function ajusteDe(it: ItemAjuste) {
    const e = escolha[it.chave];
    if (e === undefined || e === NOVA) return it.ajuste;
    const { nova_categoria: _nova, ...resto } = it.ajuste;
    return { ...resto, categoria_id: e ? Number(e) : null };
  }

  const pendentes = d?.itens.filter((i) => i.proposta?.estado === "pendente") ?? [];
  const t = d?.totais;

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Ajustes do fechamento</h1>
          <p className="suave">
            {cliente.nome}
            {comp && ` · ${competenciaLonga(comp)}`}
          </p>
        </div>
        <div className="checklist-cab-acoes">
          <button type="button" className="btn btn-pri btn-sm" onClick={rodarAgente} disabled={!d || !!d.bloqueio || ocupado !== null}>
            {ocupado === "agente" ? "Conferindo…" : "Rodar o agente"}
          </button>
          <SeletorCompetencia valor={comp} aoMudar={setComp} />
        </div>
      </header>

      <p className="nota-pagina">
        O agente confere o extrato, os títulos e as despesas recorrentes do mês e propõe os lançamentos de ajuste. Cada valor vem da base, com o
        cálculo ao lado; nada entra no livro sem aprovação, e o que foi aprovado pode ser desfeito enquanto o fechamento não for revisado.
      </p>

      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {erro && <CaixaErro mensagem={erro} />}
      {aviso && (
        <p className="ajustes-aviso" role="status">
          {aviso}
        </p>
      )}
      {!d || !t ? (
        !r.erro && <Skeleton altura={300} />
      ) : (
        <>
          {d.bloqueio && <p className="ajustes-aviso">{d.bloqueio.charAt(0).toUpperCase() + d.bloqueio.slice(1)}.</p>}
          <div className="tiles checklist-tiles">
            <div className="tile">
              <span className="tile-rotulo">Encontrados pelo agente</span>
              <span className="tile-valor"><NumeroAnimado v={t.encontrados} /></span>
              <span className="tile-sub suave">{t.prontos === 1 ? "1 pronto" : `${t.prontos} prontos`} para propor</span>
            </div>
            <div className="tile">
              <span className="tile-rotulo">Aguardando aprovação</span>
              <span className="tile-valor"><NumeroAnimado v={t.pendentes} /></span>
            </div>
            <div className="tile">
              <span className="tile-rotulo">Efeito no resultado a decidir</span>
              <span className={`tile-valor${t.efeito_a_decidir < 0 ? " negativo" : ""}`}><ValorAnimado v={t.efeito_a_decidir / 100} /></span>
            </div>
            <div className="tile">
              <span className="tile-rotulo">Aplicados no mês</span>
              <span className="tile-valor"><NumeroAnimado v={t.aplicados} /></span>
              <span className="tile-sub suave">{reais(t.efeito_aplicado)} no resultado</span>
            </div>
          </div>

          <Cartao
            titulo={`Ajustes de ${competenciaLonga(d.competencia)}`}
            acao={
              pendentes.length > 1 ? (
                <button
                  type="button"
                  className="btn btn-sec btn-sm"
                  disabled={ocupado !== null}
                  onClick={() =>
                    agir("todos", async () => {
                      for (const p of pendentes) await api.aprovarAcao(p.proposta!.id);
                    }, "Ajustes aprovados")
                  }
                >
                  Aprovar os {pendentes.length} pendentes
                </button>
              ) : undefined
            }
          >
            {d.itens.length === 0 ? (
              <Vazio titulo={d.bloqueio ? "Fechamento revisado" : "Nada a ajustar neste mês"} />
            ) : (
              <ul className="ajustes-lista">
                {d.itens.map((it) => {
                  const p = it.proposta;
                  const comCategoria = it.especie === "lancar_movimento" || it.especie === "provisionar";
                  const opcoes = d.categorias.filter((c) => c.tipo === (it.tipo_lancamento ?? "despesa"));
                  const temNova = "nova_categoria" in it.ajuste && it.ajuste.nova_categoria != null;
                  const valorSel = escolha[it.chave] ?? (temNova ? NOVA : it.ajuste.categoria_id != null ? String(it.ajuste.categoria_id) : "");
                  const semCategoria = comCategoria && valorSel === "";
                  const podeMudar = !p || p.estado !== "executando";
                  return (
                    <li key={it.chave} className="ajuste-item">
                      <div className="ajuste-cab">
                        <div>
                          <span className="ajuste-especie">{ESPECIE[it.especie]}</span>
                          <strong>{it.descricao}</strong>
                          <span className="suave">
                            {" "}
                            · {data(it.data)}
                            {it.conta && ` · ${it.conta}`}
                          </span>
                        </div>
                        <div className="ajuste-valores">
                          <span className="num">{reais(it.centavos)}</span>
                          <span className={`suave num${it.efeito < 0 ? " negativo" : ""}`}>{it.efeito === 0 ? "não mexe no resultado" : `${reais(it.efeito)} no resultado`}</span>
                        </div>
                      </div>
                      <p className="ajuste-motivo">{it.motivo}.</p>
                      {it.resposta_cliente && (
                        <p className="ajuste-resposta">
                          <span className="suave">O cliente respondeu no pedido:</span> “{it.resposta_cliente}”
                        </p>
                      )}
                      {it.calculo.length > 0 && (
                        <ul className="ajuste-calculo">
                          {it.calculo.map((l) => (
                            <li key={l}>{l}</li>
                          ))}
                        </ul>
                      )}
                      <div className="ajuste-acoes">
                        {comCategoria && (
                          <label className="ajuste-categoria">
                            <span className="suave">Categoria</span>
                            <select
                              value={valorSel}
                              disabled={!podeMudar || ocupado !== null || !!d.bloqueio}
                              onChange={(e) => {
                                const v = e.target.value;
                                setEscolha({ ...escolha, [it.chave]: v });
                                if (p?.estado === "pendente" && v !== NOVA) agir(it.chave, () => api.categoriaAjuste(id, p.id, v ? Number(v) : null));
                              }}
                            >
                              <option value="">Sem categoria</option>
                              {temNova && <option value={NOVA}>{it.categoria}</option>}
                              {opcoes.map((c) => (
                                <option key={c.id} value={c.id}>
                                  {c.nome}
                                </option>
                              ))}
                            </select>
                          </label>
                        )}
                        <span className="ajuste-estado">
                          {p?.estado === "pendente" && <Badge tom="info">Aguardando aprovação</Badge>}
                          {p?.estado === "recusada" && <Badge tom="neutro">Recusado</Badge>}
                          {p?.estado === "falhou" && <Badge tom="critico">Falhou{p.erro ? `: ${p.erro}` : ""}</Badge>}
                          {!p && !it.pronto && <Badge tom="atencao">{it.resposta_cliente ? "Escolha a categoria pela resposta do cliente" : "Escolha a categoria ou pergunte ao cliente"}</Badge>}
                        </span>
                        {!d.bloqueio && (
                          <span className="ajuste-botoes">
                            {p?.estado === "pendente" ? (
                              <>
                                <button type="button" className="btn btn-pri btn-sm" disabled={ocupado !== null} onClick={() => agir(it.chave, () => api.aprovarAcao(p.id), "Ajuste aprovado")}>
                                  Aprovar
                                </button>
                                <button type="button" className="btn btn-sec btn-sm" disabled={ocupado !== null} onClick={() => agir(it.chave, () => api.recusarAcao(p.id))}>
                                  Recusar
                                </button>
                              </>
                            ) : (
                              <button
                                type="button"
                                className="btn btn-sec btn-sm"
                                disabled={ocupado !== null || semCategoria}
                                title={semCategoria ? "Escolha a categoria antes de propor" : undefined}
                                onClick={() => agir(it.chave, () => api.proporAjuste(id, ajusteDe(it)))}
                              >
                                {p ? "Propor de novo" : "Propor"}
                              </button>
                            )}
                          </span>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </Cartao>

          {d.avisos.length > 0 && (
            <Cartao titulo="O agente viu, mas não vira ajuste">
              <ul className="ajustes-avisos">
                {d.avisos.map((a) => (
                  <li key={a}>{a}</li>
                ))}
              </ul>
            </Cartao>
          )}

          <Cartao titulo={`Aplicados em ${competenciaLonga(d.competencia)}`}>
            {d.aplicados.length === 0 ? (
              <Vazio titulo="Nenhum ajuste aplicado neste mês" />
            ) : (
              <div className="tabela-rolagem">
                <table className="tabela">
                  <thead>
                    <tr>
                      <th>Ajuste</th>
                      <th className="num">No resultado</th>
                      <th>Aprovado por</th>
                      <th />
                    </tr>
                  </thead>
                  <tbody>
                    {d.aplicados.map((a) => (
                      <tr key={a.id} className={a.desfeito_em ? "ajuste-desfeito" : ""}>
                        <td>
                          <span className="ajuste-especie">{ESPECIE[a.especie]}</span>
                          {a.descricao}
                        </td>
                        <td className={`num${a.centavos < 0 ? " negativo" : ""}`}>{a.centavos ? <Moeda v={a.centavos / 100} /> : "—"}</td>
                        <td className="suave">
                          {a.aprovado_por} · {dataHora(a.aprovado_em)}
                          {a.desfeito_em && (
                            <>
                              <br />
                              desfeito por {a.desfeito_por} · {dataHora(a.desfeito_em)}
                            </>
                          )}
                        </td>
                        <td>
                          {!a.desfeito_em && !d.bloqueio && (
                            <button type="button" className="link" disabled={ocupado !== null} onClick={() => agir(`d${a.id}`, () => api.desfazerAjuste(id, a.id))}>
                              desfazer
                            </button>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Cartao>
        </>
      )}
    </div>
  );
}
