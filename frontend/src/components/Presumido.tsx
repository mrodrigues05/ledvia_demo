// Estimativa do Lucro Presumido no trimestre: o imposto, a conta e, para o escritório, o que
// já foi lançado. Toda conta é do motor; a tela só mostra.
import { useState } from "react";
import { api, textoErro, type AtividadePresumido, type PainelPresumido, type ParteAtividade } from "../api";
import { competencia, moeda } from "../format";
import { useAssincrono } from "../hooks";
import { useAcesso } from "./Acesso";
import { AvisosDaConta, SeloRegra } from "./AvisoRegra";
import { Icone } from "./Icone";
import { Badge, CaixaErro, Cartao, Skeleton, Spinner } from "./ui";

const reais = (c: number) => moeda(c / 100);
/** 3520 → "35,2%". */
const porcento = (pontos: number) => `${(pontos / 100).toLocaleString("pt-BR", { maximumFractionDigits: 2 })}%`;

/** `previa` diz, para o cliente final, os meses que o contador ainda não aprovou. */
export function Presumido({ id, comp, previa, versao, aoSalvar }: { id: number; comp: string; previa: (c: string) => boolean; versao: number; aoSalvar: () => void }) {
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const r = useAssincrono(() => api.presumido(id, comp), [id, comp, versao]);
  const [editando, setEditando] = useState(false);
  const d = r.dados;
  const abertos = (d?.estimativa?.meses ?? []).map((m) => m.competencia).filter((c) => c !== comp && previa(c));
  const sem = !!d && d.atividades.length === 0;
  return (
    <Cartao
      titulo={<>Impostos do Lucro Presumido <Badge tom="info" semIcone>estimativa</Badge> <Badge tom="neutro">a confirmar pelo contador</Badge></>}
      acao={!ehCliente && d && !editando && !sem ? <button type="button" className="btn btn-sec btn-sm" onClick={() => setEditando(true)}>Dados tributários</button> : undefined}
    >
      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {r.carregando && !d && !r.erro && <Skeleton altura={160} />}
      {d && !ehCliente && (editando || sem) && (
        <EditarAtividades
          id={id}
          opcoes={d.opcoes}
          atuais={d.atividades}
          aoSalvar={() => { setEditando(false); aoSalvar(); }}
          aoCancelar={sem ? undefined : () => setEditando(false)}
        />
      )}
      {sem && ehCliente && <p className="suave">O escritório ainda não informou a atividade da empresa.</p>}
      {abertos.length > 0 && (
        <p className="aviso-previa" role="status">
          <Icone nome="info" tamanho={16} />
          <span><strong>Prévia.</strong> A conta soma {abertos.map((c) => competencia(c)).join(" e ")}, que o seu contador ainda não aprovou.</span>
        </p>
      )}
      {d && !r.erro && <ContaPresumido d={d} cliente={ehCliente} />}
    </Cartao>
  );
}

/** Regras de docs/regras que a conta do Presumido usa (motor/src/formulas.rs). */
const REGRAS = ["presumido_irpj_csll", "presumido_acima_do_limite", "presumido_pis_cofins_cbs"];

/** O trimestre da competência (2027-02 → 2027-01 a 2027-03): o IRPJ e a CSLL são do trimestre. */
export function trimestreDe(c: string) {
  const [a, m] = c.split("-").map(Number);
  const ini = Math.floor((m - 1) / 3) * 3 + 1;
  const mm = (n: number) => `${a}-${String(n).padStart(2, "0")}`;
  return { de: mm(ini), ate: mm(ini + 2) };
}

export function ContaPresumido({ d, cliente = false }: { d: PainelPresumido; cliente?: boolean }) {
  const e = d.estimativa;
  if (!e) return null;
  // PIS/Cofins e CBS podem dividir o trimestre da virada
  const tributos = [...new Set(e.meses.map((m) => m.tributo))];
  return (
    <div className="das">
      <div className="das-numeros">
        <div className="das-destaque">
          <span className="suave">{e.trimestre}{e.completo ? "" : ", até agora"}</span>
          <strong>{reais(e.total_centavos)}</strong>
          <SeloRegra formulas={REGRAS} cliente={cliente} competencia={trimestreDe(e.competencia)} />
          <span className="suave">{e.periodo}</span>
        </div>
        <dl className="lista-def">
          <div><dt>Receita bruta do período</dt><dd>{reais(e.receita_centavos)}</dd></div>
          {e.outras_receitas_centavos > 0 && <div><dt>Outras receitas</dt><dd>{reais(e.outras_receitas_centavos)}</dd></div>}
          <div><dt>IRPJ{e.irpj.adicional_centavos > 0 && <span className="suave"> · com adicional de {reais(e.irpj.adicional_centavos)}</span>}</dt><dd>{reais(e.irpj.total_centavos)}</dd></div>
          <div><dt>CSLL</dt><dd>{reais(e.csll.total_centavos)}</dd></div>
          {tributos.map((t) => {
            const meses = e.meses.filter((m) => m.tributo === t);
            const fora = meses.every((m) => m.centavos === null);
            return (
              <div key={t}>
                <dt>{t} <span className="suave">· {meses.map((m) => competencia(m.competencia)).join(", ")}</span></dt>
                <dd>{fora ? "não estimada" : reais(meses.reduce((s, m) => s + (m.centavos ?? 0), 0))}</dd>
              </div>
            );
          })}
          {e.irpj.retido_centavos + e.csll.retido_centavos + e.retido.pis_cofins_centavos > 0 && (
            <div><dt>Retido na fonte pelos clientes</dt><dd>− {reais(e.irpj.retido_centavos + e.csll.retido_centavos + e.meses.reduce((s, m) => s + m.retido_centavos, 0))}</dd></div>
          )}
          {e.iss_centavos !== null && <div><dt>ISS{e.retido.iss_centavos > 0 && <span className="suave"> · já sem {reais(e.retido.iss_centavos)} retidos</span>}</dt><dd>{reais(e.iss_centavos)}</dd></div>}
          {e.a_pagar_centavos !== e.total_centavos && <div><dt><strong>A pagar nas guias</strong></dt><dd><strong>{reais(e.a_pagar_centavos)}</strong></dd></div>}
        </dl>
      </div>

      {d.lancado && (
        <>
          <h4>Já lançado no mesmo período</h4>
          <dl className="lista-def">
            <div><dt>IRPJ e CSLL</dt><dd>{reais(d.lancado.irpj_csll_centavos)} <span className="suave">· estimativa {reais(e.irpj.total_centavos + e.csll.total_centavos)}</span></dd></div>
            <div><dt>{tributos.join(" e ")}</dt><dd>{reais(d.lancado.pis_cofins_cbs_centavos)} <span className="suave">· estimativa {reais(e.meses.reduce((s, m) => s + (m.centavos ?? 0), 0))}</span></dd></div>
          </dl>
          <p className="suave">
            Soma das contas {d.lancado.contas.join(", ")}. Diferença não é valor a pagar nem a recuperar: a guia pode ser de outro período ou já ter retenções descontadas.
          </p>
        </>
      )}

      <details className="das-conta">
        <summary>Como o motor calculou</summary>
        {e.blocos.map((b) => (
          <div key={b.titulo}>
            <h4>{b.titulo}</h4>
            <ol className="das-passos">{b.passos.map((p, i) => <li key={i}>{p}</li>)}</ol>
          </div>
        ))}
        <h4>O que a conta supõe</h4>
        <ul className="das-passos">{e.premissas.map((p, i) => <li key={i}>{p}</li>)}</ul>
        <AvisosDaConta formulas={REGRAS} cliente={cliente} competencia={trimestreDe(e.competencia)} />
      </details>
      {e.avisos.length > 0 && (
        <ul className="das-avisos">
          {e.avisos.map((a, i) => <li key={i}><Icone nome="info" tamanho={13} /> {a}</li>)}
        </ul>
      )}
    </div>
  );
}

/** Uma linha da escolha: a parte fica em texto enquanto se digita. */
export interface LinhaAtividade { atividade: string; parte: string }

/** As linhas da tela → o que a API recebe, ou o que falta corrigir. */
export function lerAtividades(linhas: LinhaAtividade[]): ParteAtividade[] | string {
  const cheias = linhas.filter((l) => l.atividade);
  if (cheias.length === 0) return "Escolha a atividade.";
  if (cheias.length === 1) return [{ atividade: cheias[0].atividade, parte_pontos: 10_000 }];
  const partes = cheias.map((l) => ({ atividade: l.atividade, parte_pontos: Math.round(Number(l.parte.replace("%", "").replace(",", ".")) * 100) }));
  if (partes.some((p) => !(p.parte_pontos > 0))) return "Informe a parte da receita de cada atividade.";
  const soma = partes.reduce((s, p) => s + p.parte_pontos, 0);
  return soma === 10_000 ? partes : `As partes somam ${porcento(soma)}. Precisam somar 100%.`;
}

export const linhasDe = (atuais: ParteAtividade[]): LinhaAtividade[] =>
  atuais.length ? atuais.map((a) => ({ atividade: a.atividade, parte: String(a.parte_pontos / 100).replace(".", ",") })) : [{ atividade: "", parte: "100" }];

/** Uma linha por atividade, com a parte da receita quando há mais de uma. */
export function LinhasAtividade({ opcoes, linhas, aoMudar }: { opcoes: AtividadePresumido[]; linhas: LinhaAtividade[]; aoMudar: (l: LinhaAtividade[]) => void }) {
  const mudar = (i: number, m: Partial<LinhaAtividade>) => aoMudar(linhas.map((l, k) => (k === i ? { ...l, ...m } : l)));
  return (
    <>
      {linhas.map((l, i) => (
        <div className="acoes-linha atividade-linha" key={i}>
          <label className="campo">
            <span>Atividade</span>
            <select value={l.atividade} onChange={(e) => mudar(i, { atividade: e.target.value })}>
              <option value="">Escolha</option>
              {opcoes.filter((o) => o.chave === l.atividade || !linhas.some((x) => x.atividade === o.chave)).map((o) => (
                <option key={o.chave} value={o.chave}>{o.rotulo} (IRPJ {porcento(o.presuncao_irpj_pontos)}, CSLL {porcento(o.presuncao_csll_pontos)})</option>
              ))}
            </select>
          </label>
          {linhas.length > 1 && (
            <>
              <label className="campo atividade-parte">
                <span>Parte da receita (%)</span>
                <input inputMode="decimal" value={l.parte} onChange={(e) => mudar(i, { parte: e.target.value })} />
              </label>
              <button type="button" className="btn btn-sec btn-sm" onClick={() => aoMudar(linhas.filter((_, k) => k !== i))}>Tirar</button>
            </>
          )}
        </div>
      ))}
    </>
  );
}

function EditarAtividades({ id, opcoes, atuais, aoSalvar, aoCancelar }: {
  id: number;
  opcoes: AtividadePresumido[];
  atuais: ParteAtividade[];
  aoSalvar: () => void;
  aoCancelar?: () => void;
}) {
  const [linhas, setLinhas] = useState(() => linhasDe(atuais));
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  async function salvar() {
    const partes = lerAtividades(linhas);
    if (typeof partes === "string") return setErro(partes);
    setOcupado(true);
    setErro(null);
    try {
      await api.salvarAtividadesPresumido(id, partes);
      aoSalvar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  return (
    <div className="tributacao">
      <p className="suave">Informe a atividade da empresa. Ela define a parte da receita que a lei presume como lucro. Com mais de uma, diga quanto da receita é de cada.</p>
      <LinhasAtividade opcoes={opcoes} linhas={linhas} aoMudar={setLinhas} />
      <div className="acoes-linha">
        <button type="button" className="btn btn-pri btn-sm" onClick={salvar} disabled={ocupado}>{ocupado ? <Spinner rotulo="Salvando…" /> : "Salvar"}</button>
        {linhas.length < opcoes.length && <button type="button" className="btn btn-sec btn-sm" onClick={() => setLinhas((v) => [...v, { atividade: "", parte: "" }])}>Mais uma atividade</button>}
        {aoCancelar && <button type="button" className="btn btn-sec btn-sm" onClick={aoCancelar}>Cancelar</button>}
      </div>
      {erro && <CaixaErro mensagem={erro} />}
    </div>
  );
}
