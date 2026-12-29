import { useEffect, useState } from "react";
import { Navigate } from "react-router-dom";
import { api, textoErro, type DetalhePapel, type PapelTrabalho, type SituacaoPapel } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competenciaLonga, data, dataHora, moeda, paraCentavos } from "../format";
import { useAcesso } from "../components/Acesso";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { toast } from "sonner";
import { Moeda } from "../components/MoedaTabela";
import { NumeroAnimado, ValorAnimado } from "../components/Valor";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Vazio, type Tom } from "../components/ui";

const SITUACAO: Record<SituacaoPapel, { rotulo: string; tom: Tom }> = {
  revisado: { rotulo: "Revisado", tom: "bom" },
  preparado: { rotulo: "Preparado", tom: "info" },
  conciliado: { rotulo: "Conciliado", tom: "neutro" },
  com_diferenca: { rotulo: "Com diferença", tom: "atencao" },
  sem_suporte: { rotulo: "Sem documento", tom: "atencao" },
  desatualizado: { rotulo: "Desatualizado", tom: "critico" },
};

const DOCUMENTO: Record<PapelTrabalho["tipo_suporte"], string> = {
  extrato: "Extrato bancário",
  titulos_receber: "Títulos a receber em aberto",
  titulos_pagar: "Títulos a pagar em aberto",
  informado: "Documento informado",
};

const reais = (c: number | null | undefined) => (c == null ? "—" : moeda(c / 100));

/** Papéis de trabalho: a conciliação de cada conta patrimonial no fim do mês, preparada e revisada. */
export function Papeis() {
  const { usuario } = useAcesso();
  const { cliente } = useEstado();
  const [comp, setComp] = useState("");
  const [aberta, setAberta] = useState<string | null>(null);
  const [versao, setVersao] = useState(0);
  const r = useAssincrono(async () => {
    if (!cliente) return null;
    const d = await api.papeis(cliente.id, comp || undefined);
    if (!comp) setComp(d.competencia);
    return d;
  }, [cliente?.id, comp, versao]);

  useEffect(() => setAberta(null), [cliente?.id, comp]);

  if (usuario.papel === "cliente") return <Navigate to="/" replace />;
  if (!cliente) return <PrecisaCliente titulo="Papéis de trabalho" />;

  const d = r.dados;
  const t = d?.totais;
  const maior = t?.maior_nao_explicada ?? 0;
  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Papéis de trabalho</h1>
          <p className="suave">
            {cliente.nome}
            {comp && ` · ${competenciaLonga(comp)}`}
          </p>
        </div>
        <div className="checklist-cab-acoes nao-imprimir">
          <button type="button" className="btn btn-sec btn-sm" onClick={() => window.print()}>
            Imprimir
          </button>
          <SeletorCompetencia valor={comp} aoMudar={setComp} />
        </div>
      </header>

      <p className="nota-pagina nao-imprimir">
        Uma folha por conta do ativo, passivo e PL: <strong>saldo contábil = documento + itens de conciliação + diferença não explicada</strong>.
        O documento vem da base quando ela o tem (extrato para os bancos, títulos em aberto para Clientes e Fornecedores); nas demais contas, informe
        o saldo do documento. Prepare quando a diferença estiver explicada; outra pessoa da equipe revisa (num escritório de uma pessoa só, você mesmo revisa e fica registrado). Se um número mudar depois, o papel fica
        desatualizado.
      </p>

      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {!d || !t ? (
        !r.erro && <Skeleton altura={300} />
      ) : (
        <>
          <div className="tiles checklist-tiles">
            <div className="tile">
              <span className="tile-rotulo">Contas revisadas</span>
              <span className="tile-valor">
                <NumeroAnimado v={t.revisadas} /> de {t.contas}
              </span>
            </div>
            <div className="tile">
              <span className="tile-rotulo">Maior diferença não explicada</span>
              <span className={`tile-valor${maior ? " negativo" : ""}`}><ValorAnimado v={maior / 100} /></span>
            </div>
            <div className="tile">
              <span className="tile-rotulo">Sem documento</span>
              <span className="tile-valor"><NumeroAnimado v={t.sem_suporte} /></span>
            </div>
            <div className="tile">
              <span className="tile-rotulo">Desatualizados</span>
              <span className={`tile-valor${t.desatualizadas ? " negativo" : ""}`}><NumeroAnimado v={t.desatualizadas} /></span>
            </div>
          </div>

          <Cartao titulo={`Contas em ${competenciaLonga(d.competencia)}`}>
            {d.papeis.length === 0 ? (
              <Vazio titulo="Nenhuma conta patrimonial com saldo neste mês" />
            ) : (
              <div className="tabela-rolagem">
                <table className="tabela papeis-tabela">
                  <thead>
                    <tr>
                      <th>Conta</th>
                      <th className="num">Saldo contábil</th>
                      <th>Documento</th>
                      <th className="num">Itens</th>
                      <th className="num">Não explicada</th>
                      <th>Situação</th>
                    </tr>
                  </thead>
                  <tbody>
                    {d.papeis.map((p) => (
                      <tr key={p.conta} className={aberta === p.conta ? "selecionada" : ""}>
                        <td>
                          <button type="button" className="link" onClick={() => setAberta(aberta === p.conta ? null : p.conta)} aria-expanded={aberta === p.conta}>
                            <span className="contabil-codigo">{p.conta}</span> {p.nome}
                          </button>
                        </td>
                        <td className="num"><Moeda v={p.saldo_contabil == null ? null : p.saldo_contabil / 100} /></td>
                        <td>
                          <span className="suave">{DOCUMENTO[p.tipo_suporte]}</span>
                          {p.suporte != null && <> · {reais(p.suporte)}</>}
                        </td>
                        <td className="num">{p.itens_automaticos + p.itens_manuais ? reais(p.itens_automaticos + p.itens_manuais) : "—"}</td>
                        <td className={`num${p.nao_explicada ? " negativo" : ""}`}><Moeda v={p.nao_explicada == null ? null : p.nao_explicada / 100} /></td>
                        <td>
                          <Badge tom={SITUACAO[p.situacao].tom}>{SITUACAO[p.situacao].rotulo}</Badge>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Cartao>

          {aberta && <Folha key={`${aberta}-${d.competencia}`} cliente={cliente.id} conta={aberta} comp={d.competencia} usuario={usuario.nome} aoMudar={() => setVersao((v) => v + 1)} />}
        </>
      )}
    </div>
  );
}

function Folha({ cliente, conta, comp, usuario, aoMudar }: { cliente: number; conta: string; comp: string; usuario: string; aoMudar: () => void }) {
  const r = useAssincrono(() => api.papel(cliente, conta, comp), [cliente, conta, comp]);
  const [atual, setAtual] = useState<DetalhePapel | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [suporte, setSuporte] = useState("");
  const [fonte, setFonte] = useState("");
  const [nota, setNota] = useState("");
  const [item, setItem] = useState({ descricao: "", valor: "" });
  const d = atual ?? r.dados;

  useEffect(() => {
    if (!r.dados) return;
    const p = r.dados.papel;
    setSuporte(p.tipo_suporte === "informado" && p.suporte != null ? (p.suporte / 100).toFixed(2).replace(".", ",") : "");
    setFonte(p.fonte_suporte ?? "");
    setNota(p.nota ?? "");
  }, [r.dados]);

  async function executar(f: () => Promise<DetalhePapel>, sucesso?: string) {
    setErro(null);
    setOcupado(true);
    try {
      setAtual(await f());
      aoMudar();
      if (sucesso) toast.success(sucesso);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  if (r.erro) return <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />;
  if (!d) return <Skeleton altura={280} />;
  const p = d.papel;
  const itens = p.itens_automaticos + p.itens_manuais;
  const s = SITUACAO[p.situacao];
  const podeRevisar = p.situacao === "preparado" && (d.equipe_unica || p.preparado_por !== usuario);

  return (
    <Cartao
      titulo={`${p.conta} · ${p.nome}`}
      acao={<Badge tom={s.tom}>{s.rotulo}</Badge>}
    >
      <div className="papel-equacao" aria-label="Conciliação">
        <div>
          <span>Saldo contábil</span>
          <strong>{reais(p.saldo_contabil)}</strong>
        </div>
        <b>=</b>
        <div>
          <span>{DOCUMENTO[p.tipo_suporte]}</span>
          <strong>{reais(p.suporte)}</strong>
        </div>
        <b>+</b>
        <div>
          <span>Itens de conciliação</span>
          <strong>{reais(itens)}</strong>
        </div>
        <b>+</b>
        <div className={p.nao_explicada ? "falta" : ""}>
          <span>Não explicada</span>
          <strong>{reais(p.nao_explicada)}</strong>
        </div>
      </div>
      <p className="suave papel-origem">
        {p.tipo_suporte === "extrato" && (
          <>Saldo inicial mais os movimentos até {data(fimDoMes(comp))} do extrato de {d.contas_do_extrato.join(" e ")}. A conta do ERP e a do extrato são a mesma porque os movimentos conciliados caem nos títulos dela.</>
        )}
        {(p.tipo_suporte === "titulos_receber" || p.tipo_suporte === "titulos_pagar") && (
          <>Soma dos títulos com competência até {data(fimDoMes(comp))} ainda não pagos naquela data.</>
        )}
        {p.tipo_suporte === "informado" && <>Esta conta não tem documento na base: informe o saldo do documento (contrato, relatório, contagem) e de onde ele vem.</>}
      </p>

      {erro && <CaixaErro mensagem={erro} />}

      {p.tipo_suporte === "informado" && (
        <form
          className="papel-form nao-imprimir"
          onSubmit={(e) => {
            e.preventDefault();
            const c = suporte.trim() ? paraCentavos(suporte) : null;
            if (suporte.trim() && c == null) return setErro("valor do documento inválido");
            executar(() => api.editarPapel(cliente, conta, comp, { suporte_centavos: c, fonte_suporte: fonte }));
          }}
        >
          <label>
            <span>Saldo do documento (R$)</span>
            <input value={suporte} onChange={(e) => setSuporte(e.target.value)} inputMode="decimal" placeholder="0,00" />
          </label>
          <label className="papel-form-largo">
            <span>Documento</span>
            <input value={fonte} onChange={(e) => setFonte(e.target.value)} maxLength={200} placeholder="ex.: contrato social, relatório do banco de 30/11" />
          </label>
          <button type="submit" className="btn btn-sec btn-sm" disabled={ocupado}>
            Salvar documento
          </button>
        </form>
      )}
      {p.tipo_suporte === "informado" && p.fonte_suporte && <p className="papel-imprimir-so">Documento: {p.fonte_suporte}</p>}

      {d.aging.length > 0 && (
        <div className="papel-duas">
          <div>
            <h3 className="papel-sub">Por vencimento</h3>
            <table className="tabela">
              <tbody>
                {d.aging.map((f) => (
                  <tr key={f.chave}>
                    <td>{f.rotulo}</td>
                    <td className="num suave">{f.qtd}</td>
                    <td className="num"><Moeda v={f.centavos == null ? null : f.centavos / 100} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div>
            <h3 className="papel-sub">Maiores saldos em aberto</h3>
            <table className="tabela">
              <tbody>
                {d.contrapartes.map((f) => (
                  <tr key={f.rotulo}>
                    <td>{f.rotulo}</td>
                    <td className="num suave">{f.qtd}</td>
                    <td className="num"><Moeda v={f.centavos == null ? null : f.centavos / 100} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {d.automaticos.length > 0 && (
        <>
          <h3 className="papel-sub">
            Itens encontrados pela base ({p.qtd_itens_automaticos}, somando {reais(p.itens_automaticos)})
          </h3>
          <p className="suave papel-legenda">Positivo: o livro tem a mais que o extrato. Negativo: o extrato tem a mais que o livro.</p>
          <div className="tabela-rolagem">
            <table className="tabela">
              <thead>
                <tr>
                  <th>Data</th>
                  <th>Motivo</th>
                  <th>Descrição</th>
                  <th className="num">Valor</th>
                </tr>
              </thead>
              <tbody>
                {d.automaticos.map((i, k) => (
                  <tr key={k}>
                    <td>{data(i.data)}</td>
                    <td>{i.motivo}</td>
                    <td className="suave">{i.descricao}</td>
                    <td className="num"><Moeda v={i.centavos == null ? null : i.centavos / 100} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {d.automaticos.length < p.qtd_itens_automaticos && <p className="suave">Mostrando os {d.automaticos.length} maiores.</p>}
        </>
      )}

      <h3 className="papel-sub">Itens lançados pela equipe</h3>
      {d.itens.length > 0 && (
        <table className="tabela">
          <tbody>
            {d.itens.map((i) => (
              <tr key={i.id}>
                <td>{i.descricao}</td>
                <td className="suave">
                  {i.criado_por} · {dataHora(i.criado_em)}
                </td>
                <td className="num"><Moeda v={i.centavos == null ? null : i.centavos / 100} /></td>
                <td className="nao-imprimir">
                  <button type="button" className="link" disabled={ocupado} onClick={() => executar(() => api.removerItemPapel(cliente, conta, comp, i.id))}>
                    apagar
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <form
        className="papel-form nao-imprimir"
        onSubmit={(e) => {
          e.preventDefault();
          const c = paraCentavos(item.valor);
          if (!item.descricao.trim() || !c) return setErro("descreva o item e informe um valor diferente de zero");
          executar(async () => {
            const novo = await api.itemPapel(cliente, conta, comp, item.descricao.trim(), c);
            setItem({ descricao: "", valor: "" });
            return novo;
          });
        }}
      >
        <label className="papel-form-largo">
          <span>Descrição</span>
          <input value={item.descricao} onChange={(e) => setItem({ ...item, descricao: e.target.value })} maxLength={200} placeholder="ex.: cheque emitido em 30/11 ainda não compensado" />
        </label>
        <label>
          <span>Valor (R$, + o livro tem a mais)</span>
          <input value={item.valor} onChange={(e) => setItem({ ...item, valor: e.target.value })} inputMode="decimal" placeholder="0,00" />
        </label>
        <button type="submit" className="btn btn-sec btn-sm" disabled={ocupado}>
          Adicionar item
        </button>
      </form>

      <h3 className="papel-sub">Nota</h3>
      <form
        className="papel-nota nao-imprimir"
        onSubmit={(e) => {
          e.preventDefault();
          executar(() => api.editarPapel(cliente, conta, comp, { nota }));
        }}
      >
        <textarea rows={2} maxLength={1000} value={nota} onChange={(e) => setNota(e.target.value)} placeholder="O que foi conferido; por que aceitar uma diferença que sobrou" aria-label="Nota" />
        <button type="submit" className="btn btn-sec btn-sm" disabled={ocupado || nota === (p.nota ?? "")}>
          Salvar nota
        </button>
      </form>
      {p.nota && <p className="papel-imprimir-so">{p.nota}</p>}

      <div className="papel-assinaturas">
        <div>
          <span className="suave">Preparado por</span>
          <strong>{p.preparado_por ? `${p.preparado_por} · ${dataHora(p.preparado_em)}` : "—"}</strong>
        </div>
        <div>
          <span className="suave">Revisado por</span>
          <strong>{p.revisado_por ? `${p.revisado_por} · ${dataHora(p.revisado_em)}` : "—"}</strong>
          {p.revisado_pelo_mesmo && <span className="suave">revisado pelo mesmo usuário (escritório de uma pessoa só)</span>}
        </div>
        <div className="papel-botoes nao-imprimir">
          {(p.situacao === "conciliado" || p.situacao === "com_diferenca" || p.situacao === "desatualizado") && (
            <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={() => executar(() => api.assinarPapel(cliente, conta, comp, "preparar"), "Papel preparado")}>
              {p.situacao === "desatualizado" ? "Preparar de novo" : "Preparar"}
            </button>
          )}
          {p.situacao === "preparado" && (
            <button
              type="button"
              className="btn btn-pri btn-sm"
              disabled={ocupado || !podeRevisar}
              title={podeRevisar ? (d.equipe_unica && p.preparado_por === usuario ? "Escritório de uma pessoa só: a revisão fica registrada como feita pelo mesmo usuário" : undefined) : "A revisão é de outra pessoa da equipe"}
              onClick={() => executar(() => api.assinarPapel(cliente, conta, comp, "revisar"), "Papel revisado")}
            >
              Revisar
            </button>
          )}
          {p.preparado_por && (
            <button type="button" className="btn btn-sec btn-sm" disabled={ocupado} onClick={() => executar(() => api.assinarPapel(cliente, conta, comp, "reabrir"))}>
              Reabrir
            </button>
          )}
        </div>
      </div>
      {p.situacao === "preparado" && !podeRevisar && <p className="suave">Aguardando a revisão de outra pessoa da equipe.</p>}
      {p.situacao === "com_diferenca" && <p className="suave">Para preparar com diferença, explique na nota por que ela pode ficar.</p>}
    </Cartao>
  );
}

function fimDoMes(comp: string): string {
  const [a, m] = comp.split("-").map(Number);
  const d = new Date(Date.UTC(a, m, 0));
  return d.toISOString().slice(0, 10);
}
