// Diagnóstico do cliente: a página que o escritório leva ao cliente, com a decisão da
// janela do Simples e as oportunidades em R$. O servidor monta tudo (valores, textos,
// destaques e a versão em texto); aqui só se mostra, imprime e copia.
import { useState } from "react";
import { Navigate } from "react-router-dom";
import { api, textoErro, type CarteiraDiagnostico, type Diagnostico as TDiagnostico, type Oportunidade } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competenciaLonga, data, moeda, qtd } from "../format";
import { useAcesso } from "../components/Acesso";
import { CaixaErro, Cartao, Skeleton, Vazio } from "../components/ui";
import { Icone } from "../components/Icone";
import { NATUREZA } from "../components/OportunidadeItem";
import { INDICACAO } from "../components/DecisaoReforma";

const reais = (centavos: number) => moeda(centavos / 100);
/** Só a primeira letra: "Ficar no DAS" → "ficar no DAS". */
const minuscula = (t: string) => t.charAt(0).toLowerCase() + t.slice(1);

export function Diagnostico() {
  const { usuario } = useAcesso();
  const { cliente, selecao, selecionar } = useEstado();
  if (usuario.papel === "cliente") return <Navigate to="/" replace />;
  const carteira = selecao === "todos" || !cliente;
  return carteira ? <Carteira aoAbrir={(id) => selecionar(id)} /> : <DoCliente key={cliente.id} id={cliente.id} aoVoltar={() => selecionar("todos")} />;
}

function Carteira({ aoAbrir }: { aoAbrir: (id: number) => void }) {
  const res = useAssincrono(() => api.diagnosticos(), []);
  const c: CarteiraDiagnostico | null = res.dados;
  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Diagnóstico do cliente</h1>
          <p className="suave">
            Uma página por cliente, para levar a ele: a decisão da janela do Simples e as oportunidades em R$, cada uma com a conta. Escolha o cliente, revise e
            imprima ou copie.
          </p>
        </div>
      </header>
      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {!c ? (
        !res.erro && <Skeleton altura={220} />
      ) : (
        <Cartao titulo={`Carteira · ${qtd(c.itens.length, "cliente", "clientes")}`}>
          {c.itens.length === 0 ? (
            <Vazio titulo="Nenhum cliente" />
          ) : (
            <ul className="diag-carteira">
              {c.itens.map((l) => (
                <li key={l.cliente_id}>
                  <div className="diag-carteira-nome">
                    <strong>{l.cliente}</strong>
                    <span className="suave">
                      {l.destaques.length === 0
                        ? "nada a apontar no último mês fechado"
                        : [l.oportunidades > 0 && qtd(l.oportunidades, "oportunidade", "oportunidades"), l.reforma_indicacao && `decisão de março: ${minuscula(INDICACAO[l.reforma_indicacao].rotulo)}`]
                            .filter(Boolean)
                            .join(" · ")}
                    </span>
                  </div>
                  <div className="diag-carteira-valores">
                    {l.destaques.map((d) => (
                      <span key={d.rotulo}>
                        <span className="suave">{d.rotulo}</span> <strong>{reais(d.valor_centavos)}</strong>
                      </span>
                    ))}
                  </div>
                  <button type="button" className="btn btn-sec btn-sm" onClick={() => aoAbrir(l.cliente_id)}>
                    Abrir o diagnóstico
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Cartao>
      )}
    </div>
  );
}

function DoCliente({ id, aoVoltar }: { id: number; aoVoltar: () => void }) {
  const res = useAssincrono(() => api.diagnostico(id), [id]);
  const [copiado, setCopiado] = useState(false);
  const [textoAberto, setTextoAberto] = useState(false);
  const [marcando, setMarcando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const d = res.dados;
  const abertas: Oportunidade[] = d ? d.oportunidades.filter((o) => !o.decisao) : [];

  async function copiar() {
    if (!d) return;
    try {
      await navigator.clipboard.writeText(d.texto);
      setCopiado(true);
      setTimeout(() => setCopiado(false), 2000);
    } catch {
      setTextoAberto(true);
    }
  }

  async function marcarLevadas() {
    setMarcando(true);
    setErro(null);
    try {
      for (const o of abertas) await api.decidirOportunidade(o.cliente_id, o.chave, "aceita", o.competencia);
      res.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setMarcando(false);
    }
  }

  return (
    <div className="pagina diag-pagina">
      <header className="pagina-cab nao-imprimir">
        <div>
          <h1>Diagnóstico do cliente</h1>
          <p className="suave">O que levar a {d?.cliente ?? "este cliente"}. Revise abaixo: é assim que sai na impressão e no PDF.</p>
        </div>
        <div className="acoes-linha">
          <button type="button" className="btn btn-sec btn-sm" onClick={aoVoltar}>
            Ver a carteira
          </button>
          <button type="button" className="btn btn-sec btn-sm" disabled={!d} onClick={copiar}>
            <Icone nome="copiar" tamanho={15} /> {copiado ? "Copiado" : "Copiar o texto"}
          </button>
          <button type="button" className="btn btn-pri btn-sm" disabled={!d} onClick={() => window.print()}>
            <Icone nome="imprimir" tamanho={15} /> Imprimir ou salvar em PDF
          </button>
        </div>
      </header>

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {!d ? (
        !res.erro && <Skeleton altura={420} />
      ) : (
        <>
          {(d.avisos.length > 0 || textoAberto) && (
            <section className="diag-avisos nao-imprimir" aria-label="Antes de entregar">
              <strong>Antes de entregar (só o escritório vê)</strong>
              <ul>
                {d.avisos.map((a) => (
                  <li key={a}>{a}</li>
                ))}
              </ul>
              {abertas.length > 0 && (
                <button type="button" className="btn btn-sec btn-sm" disabled={marcando} onClick={marcarLevadas}>
                  {marcando ? "Marcando…" : `Marcar ${abertas.length === 1 ? "a oportunidade" : `as ${abertas.length}`} como levada${abertas.length === 1 ? "" : "s"} ao cliente`}
                </button>
              )}
              {erro && <p className="texto-erro">{erro}</p>}
              {textoAberto && (
                <label className="campo">
                  <span>O texto para copiar (selecione e copie)</span>
                  <textarea readOnly rows={8} value={d.texto} onFocus={(e) => e.currentTarget.select()} />
                </label>
              )}
            </section>
          )}
          <Documento d={d} />
        </>
      )}
    </div>
  );
}

function Conta({ passos, premissas }: { passos: string[]; premissas: string[] }) {
  return (
    <div className="diag-conta">
      <span className="diag-conta-rotulo">A conta</span>
      <ol>
        {passos.map((p) => (
          <li key={p}>{p}</li>
        ))}
      </ol>
      {premissas.length > 0 && (
        <ul>
          {premissas.map((p) => (
            <li key={p}>{p}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

function Documento({ d }: { d: TDiagnostico }) {
  let n = 0;
  const r = d.reforma;
  return (
    <article className="diag-doc">
      <header className="diag-cab">
        <span className="diag-escritorio">{d.escritorio}</span>
        <span className="suave">{data(d.gerado_em)}</span>
      </header>
      <h2 className="diag-titulo">Diagnóstico de {d.cliente}</h2>
      <p className="suave diag-sub">
        {[d.cnpj && `CNPJ ${d.cnpj}`, `Base: dados até ${competenciaLonga(d.competencia)}`, `Preparado por ${d.preparado_por}`].filter(Boolean).join(" · ")}
      </p>

      {d.destaques.length > 0 && (
        <div className="diag-destaques">
          {d.destaques.map((x) => (
            <div key={x.rotulo}>
              <span className="diag-destaque-rotulo">{x.rotulo}</span>
              <strong>{reais(x.valor_centavos)}</strong>
              <span className="suave">{x.legenda}</span>
            </div>
          ))}
        </div>
      )}

      {r && (
        <section className="diag-item">
          <div className="diag-item-valor">
            <strong>{reais(r.valor_centavos)}</strong>
            <span className="suave">{r.legenda}</span>
          </div>
          <div className="diag-item-corpo">
            <h3>
              {++n}. {r.titulo}
            </h3>
            <p className="diag-recomendacao">
              Recomendação: <strong>{r.recomendacao}</strong>
            </p>
            <p>{r.texto}</p>
            <p className="suave">{r.vendas_a_empresas}</p>
            <p>
              <strong>Próximo passo:</strong> {r.proximo_passo}
            </p>
            <Conta passos={r.passos} premissas={r.premissas} />
          </div>
        </section>
      )}

      {d.oportunidades.map((o) => (
        <section className="diag-item" key={o.chave}>
          <div className="diag-item-valor">
            <strong>{reais(o.valor_centavos)}</strong>
            <span className="suave">{NATUREZA[o.natureza].legenda}</span>
          </div>
          <div className="diag-item-corpo">
            <h3>
              {++n}. {o.titulo}
            </h3>
            <p>{o.resumo}</p>
            <Conta passos={o.passos} premissas={o.premissas} />
          </div>
        </section>
      ))}

      {n === 0 && <p className="diag-vazio">Nada a apontar com os dados até {competenciaLonga(d.competencia)}.</p>}

      <footer className="diag-rodape">
        <p>
          Cada valor foi calculado em código a partir dos dados da empresa, com a conta ao lado. É uma estimativa para decidir com o escritório, não uma garantia
          de resultado. Dúvidas: {d.escritorio}.
        </p>
        <p className="suave">Contas feitas com a Ledvia: a conta aparece.</p>
      </footer>
    </article>
  );
}
