import { useState } from "react";
import { Navigate } from "react-router-dom";
import { toast } from "sonner";
import { Download } from "lucide-react";
import { api, textoErro, type CampoPgdas, type LinhaDefis, type MemoriaPgdas, type RascunhoDefis } from "../api";
import { useAcesso } from "../components/Acesso";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaAnterior, competenciaLonga, data, dataHora, moeda } from "../format";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { Badge, CaixaErro, Cartao, SeletorCompetencia, Skeleton, Vazio } from "../components/ui";

const reais = (c: number | null | undefined) => (c == null ? "—" : moeda(c / 100));
/** Alíquota efetiva com quatro casas, como o motor calculou (0,061234 → 6,1234%). */
const aliquota = (f: number) => `${(f * 100).toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 4 })}%`;

/** Memória do PGDAS-D do mês e rascunho da DEFIS do ano: o que se digita no portal do Simples, campo a
 * campo, com a conta. Toda conta é do motor; a tela só mostra. Só o escritório. */
export function Pgdas() {
  const { usuario } = useAcesso();
  const { cliente, selecao } = useEstado();
  const [mes, setMes] = useState(competenciaAnterior);
  const [aba, setAba] = useState<"pgdas" | "defis">("pgdas");
  const id = cliente?.id ?? null;
  const ano = Number(mes.slice(0, 4));
  const simples = !!cliente && (cliente.regime_tributario == null || cliente.regime_tributario === "simples_nacional");
  const m = useAssincrono(id !== null && simples && aba === "pgdas" ? () => api.memoriaPgdas(id, mes) : null, [id, mes, aba, simples]);
  const d = useAssincrono(id !== null && simples && aba === "defis" ? () => api.defis(id, ano) : null, [id, ano, aba, simples]);
  if (usuario.papel === "cliente") return <Navigate to="/" replace />;
  if (selecao === "todos") return <PrecisaCliente titulo="PGDAS-D e DEFIS" />;
  if (!cliente) return null;

  async function baixar(formato: "xlsx" | "pdf") {
    try {
      await api.baixarPgdas(cliente!.id, aba, aba === "pgdas" ? mes : String(ano), formato);
    } catch (e) {
      toast.error(textoErro(e));
    }
  }

  return (
    <div className="pagina pgdas">
      <header className="pagina-cab">
        <div>
          <h1>PGDAS-D e DEFIS</h1>
          <p className="suave">{aba === "pgdas" ? `O que digitar no PGDAS-D de ${competenciaLonga(mes)}` : `Rascunho da DEFIS de ${ano}`} · {cliente.nome}</p>
        </div>
        <SeletorCompetencia valor={mes} aoMudar={setMes} rotulo={aba === "pgdas" ? "Competência" : "Ano (pelo mês)"} />
      </header>
      <div className="pgdas-abas" role="tablist" aria-label="Documento">
        <button type="button" role="tab" aria-selected={aba === "pgdas"} className={aba === "pgdas" ? "ativo" : undefined} onClick={() => setAba("pgdas")}>Memória do PGDAS-D</button>
        <button type="button" role="tab" aria-selected={aba === "defis"} className={aba === "defis" ? "ativo" : undefined} onClick={() => setAba("defis")}>Rascunho da DEFIS</button>
        {simples && <span className="pgdas-baixar">
          <button type="button" className="btn btn-sec" onClick={() => baixar("xlsx")}><Download size={15} aria-hidden="true" /> Excel</button>
          <button type="button" className="btn btn-sec" onClick={() => baixar("pdf")}><Download size={15} aria-hidden="true" /> PDF</button>
        </span>}
      </div>
      {!simples ? (
        <Vazio titulo="Só para empresas do Simples Nacional">A memória do PGDAS-D e a DEFIS valem para o Simples. Este cliente está em outro regime.</Vazio>
      ) : aba === "pgdas" ? (
        <>
          {m.erro && <CaixaErro mensagem={m.erro} aoTentar={m.recarregar} />}
          {!m.dados && !m.erro && <Skeleton altura={360} />}
          {m.dados && <Memoria m={m.dados} />}
        </>
      ) : (
        <>
          {d.erro && <CaixaErro mensagem={d.erro} aoTentar={d.recarregar} />}
          {!d.dados && !d.erro && <Skeleton altura={360} />}
          {d.dados && <Defis f={d.dados} />}
        </>
      )}
    </div>
  );
}

function Situacao({ aprovado, previa, oque }: { aprovado: [string, string] | null; previa: boolean; oque: string }) {
  if (previa || !aprovado)
    return (
      <p className="aviso-previa" role="status">
        <strong>PRÉVIA.</strong> {oque} Os valores podem mudar até o contador aprovar. Confira antes de transmitir.
      </p>
    );
  return <p className="pgdas-aprovado"><Badge tom="bom">Aprovado</Badge> por {aprovado[0]} em {dataHora(aprovado[1])}</p>;
}

function Campos({ campos }: { campos: CampoPgdas[] }) {
  const grupos = [...new Set(campos.map((c) => c.grupo))];
  return (
    <>
      {grupos.map((g) => (
        <Cartao key={g} titulo={g}>
          <ul className="pgdas-campos">
            {campos.filter((c) => c.grupo === g).map((c, i) => (
              <li key={i} className={c.campo === "Total do DAS" ? "total" : undefined}>
                <div className="pgdas-linha">
                  <span>{c.campo}</span>
                  <span className="num">{c.centavos != null ? reais(c.centavos) : c.texto ?? "—"}</span>
                </div>
                <details>
                  <summary>Ver a conta</summary>
                  <p>{c.conta}</p>
                  <small className="suave">De onde vem: {c.origem}</small>
                </details>
              </li>
            ))}
          </ul>
        </Cartao>
      ))}
    </>
  );
}

function Memoria({ m }: { m: MemoriaPgdas }) {
  return (
    <>
      <Situacao aprovado={m.aprovado} previa={m.previa} oque={`${competencia(m.competencia)} ainda não foi aprovado.`} />
      <div className="tiles">
        <div className="tile"><span className="tile-rotulo">Receita do mês</span><span className="tile-valor">{reais(m.receita_interna_centavos + m.receita_externa_centavos)}</span></div>
        <div className="tile"><span className="tile-rotulo">RBT12</span><span className="tile-valor">{reais(m.rbt12_centavos)}</span></div>
        <div className="tile"><span className="tile-rotulo">DAS (soma dos tributos)</span><span className="tile-valor">{reais(m.das_centavos)}</span></div>
        <div className="tile"><span className="tile-rotulo">Anexo</span><span className="tile-valor">{m.anexo}</span></div>
      </div>
      {m.arredondamento_centavos !== 0 && (
        <p className="nota-pagina">
          A tela de Impostos mostra {reais(m.das_separado_centavos ?? m.das_estimado_centavos)}: lá o arredondamento é feito no total; aqui, tributo a tributo, como o
          PGDAS-D faz (diferença de {reais(Math.abs(m.arredondamento_centavos))}, a confirmar).
        </p>
      )}
      <Campos campos={m.campos} />
      <Cartao titulo="Atividades no PGDAS-D">
        {m.atividades.length === 0 ? (
          <Vazio titulo="Sem receita no mês" />
        ) : (
          <div className="tabela-rolagem">
            <table className="tabela pgdas-atividades">
              <thead>
                <tr>
                  <th>Atividade</th>
                  <th>Anexo</th>
                  <th className="num">Receita</th>
                  <th className="num">Alíquota efetiva</th>
                  {m.por_tributo.map((t) => <th key={t.tributo} className="num">{t.tributo}</th>)}
                  <th className="num">DAS</th>
                </tr>
              </thead>
              <tbody>
                {m.atividades.map((a, i) => (
                  <tr key={i}>
                    <td>
                      <span className="pgdas-ativ">{a.descricao}</span>
                      {a.marcacoes.length > 0 && <small className="suave bloco">{a.marcacoes.join("; ")}</small>}
                    </td>
                    <td>{a.anexo}</td>
                    <td className="num">{reais(a.receita_centavos)}</td>
                    <td className="num">{aliquota(a.aliquota_efetiva)}</td>
                    {m.por_tributo.map((t) => {
                      const x = a.tributos.find((y) => y.tributo === t.tributo);
                      return <td key={t.tributo} className="num">{!x ? "—" : x.fora ? <small className="suave">já recolhido</small> : reais(x.centavos)}</td>;
                    })}
                    <td className="num">{reais(a.das_centavos)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Cartao>
      <Cartao titulo="O que a Ledvia ainda não separa">
        <p className="suave">Se a empresa tiver algum destes casos, o campo é preenchido no escritório; a Ledvia não calcula.</p>
        <ul className="pgdas-lista">{m.nao_separa.map((t, i) => <li key={i}>{t}</li>)}</ul>
        {m.a_conferir.length > 0 && (
          <>
            <h3>A conferir</h3>
            <ul className="pgdas-lista">{m.a_conferir.map((t, i) => <li key={i}>{t}</li>)}</ul>
          </>
        )}
        {m.avisos.length > 0 && (
          <>
            <h3>Avisos da conta</h3>
            <ul className="pgdas-lista">{m.avisos.map((t, i) => <li key={i}>{t}</li>)}</ul>
          </>
        )}
      </Cartao>
    </>
  );
}

function ValorDefis({ l }: { l: LinhaDefis }) {
  if (l.centavos != null) return <span className="num">{reais(l.centavos)}</span>;
  if (l.texto) return <span>{l.texto}</span>;
  return <Badge tom="atencao">Preencher no escritório</Badge>;
}

function Defis({ f }: { f: RascunhoDefis }) {
  const previa = f.previa || f.meses_aprovados < 12;
  return (
    <>
      <Situacao aprovado={previa ? null : f.aprovado} previa={previa} oque={`${f.meses_aprovados} dos 12 meses de ${f.ano} estão aprovados.`} />
      <p className="nota-pagina">Entrega até {data(f.prazo)}. {f.prazo_regra}</p>
      {f.quadros.map((q) => (
        <Cartao key={q.titulo} titulo={q.titulo}>
          <ul className="pgdas-campos">
            {q.linhas.map((l, i) => (
              <li key={i}>
                <div className="pgdas-linha">
                  <span>{l.campo}{l.quem === "ledvia" && <small className="suave bloco">calculado pela Ledvia</small>}</span>
                  <ValorDefis l={l} />
                </div>
                {l.conta && (
                  <details>
                    <summary>{l.quem === "ledvia" ? "Ver a conta" : "Por que fica com o escritório"}</summary>
                    <p>{l.conta}</p>
                  </details>
                )}
              </li>
            ))}
          </ul>
        </Cartao>
      ))}
      <Cartao titulo="Receita e DAS mês a mês">
        <div className="tabela-rolagem">
          <table className="tabela pgdas-meses">
            <thead>
              <tr>
                <th>Mês</th>
                <th className="num">Receita</th>
                <th className="num">Folha</th>
                <th className="num">DAS</th>
                <th className="num">IRPJ no DAS</th>
                <th>Situação</th>
              </tr>
            </thead>
            <tbody>
              {f.meses.map((x) => (
                <tr key={x.mes}>
                  <td>{competencia(x.mes)}</td>
                  <td className="num">{reais(x.receita_centavos)}</td>
                  <td className="num">{reais(x.folha_centavos)}</td>
                  <td className="num">{reais(x.das_centavos)}</td>
                  <td className="num">{reais(x.irpj_centavos)}</td>
                  <td>{x.aprovado ? <Badge tom="bom">Aprovado</Badge> : <Badge tom="neutro">Prévia</Badge>}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Cartao>
      {f.avisos.length > 0 && (
        <Cartao titulo="Avisos">
          <ul className="pgdas-lista">{f.avisos.map((t, i) => <li key={i}>{t}</li>)}</ul>
        </Cartao>
      )}
    </>
  );
}
