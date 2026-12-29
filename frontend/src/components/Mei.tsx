// MEI: o DAS-MEI fixo do mês, o limite de receita do ano e a declaração anual. Toda conta é do motor.
import { useState } from "react";
import { api, textoErro, type EstimativaMei, type PainelMei } from "../api";
import { moeda } from "../format";
import { useAssincrono } from "../hooks";
import { useAcesso } from "./Acesso";
import { Icone } from "./Icone";
import { Badge, CaixaErro, Cartao, Skeleton, Spinner, type Tom } from "./ui";

const reais = (c: number) => moeda(c / 100);
const data = (iso: string) => iso.split("-").reverse().join("/");

const SITUACAO: Record<EstimativaMei["situacao"], { texto: string; tom: Tom }> = {
  dentro: { texto: "dentro do limite", tom: "bom" },
  perto: { texto: "perto do limite", tom: "atencao" },
  ate20: { texto: "passou até 20%", tom: "atencao" },
  acima20: { texto: "passou mais de 20%", tom: "critico" },
};

export function Mei({ id, comp, versao, aoSalvar }: { id: number; comp: string; versao: number; aoSalvar: () => void }) {
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const r = useAssincrono(() => api.mei(id, comp), [id, comp, versao]);
  const [editando, setEditando] = useState(false);
  const d = r.dados;
  const sem = !!d && !d.atividade;
  return (
    <Cartao
      titulo={<>Impostos do MEI <Badge tom="info" semIcone>estimativa</Badge> <Badge tom="neutro">a confirmar pelo contador</Badge></>}
      acao={!ehCliente && d && !editando && !sem ? <button type="button" className="btn btn-sec btn-sm" onClick={() => setEditando(true)}>Atividade do MEI</button> : undefined}
    >
      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {r.carregando && !d && !r.erro && <Skeleton altura={160} />}
      {d && !ehCliente && (editando || sem) && (
        <EditarAtividade id={id} painel={d} aoSalvar={() => { setEditando(false); aoSalvar(); }} aoCancelar={sem ? undefined : () => setEditando(false)} />
      )}
      {sem && ehCliente && <p className="suave">O escritório ainda não informou a atividade do MEI.</p>}
      {d?.estimativa && <ContaMei e={d.estimativa} />}
    </Cartao>
  );
}

export function ContaMei({ e }: { e: EstimativaMei }) {
  const s = SITUACAO[e.situacao];
  const usado = e.limite_centavos > 0 ? Math.min(100, Math.round((e.receita_ano_centavos * 100) / e.limite_centavos)) : 0;
  return (
    <div className="das regime-mei">
      <div className="das-numeros">
        <div className="das-destaque">
          <span className="suave">DAS-MEI do mês · {e.rotulo}</span>
          <strong>{reais(e.das_centavos)}</strong>
          <span className="suave">valor fixo · vence em {data(e.vencimento)}</span>
        </div>
        <dl className="lista-def">
          <div><dt>Receita do ano até agora</dt><dd>{reais(e.receita_ano_centavos)}</dd></div>
          <div><dt>Limite do ano{e.meses_no_limite < 12 && <span className="suave"> · {e.meses_no_limite} meses desde a abertura</span>}</dt><dd>{reais(e.limite_centavos)}</dd></div>
          <div><dt>Situação</dt><dd><Badge tom={s.tom}>{s.texto}</Badge></dd></div>
          {e.das_excesso_centavos !== null && <div><dt>Imposto sobre o excesso, em janeiro</dt><dd>{reais(e.das_excesso_centavos)}</dd></div>}
          <div><dt>Declaração anual (DASN-SIMEI)</dt><dd>até {data(e.dasn.prazo)}</dd></div>
        </dl>
      </div>
      <div className={`regime-limite regime-limite-${e.situacao}`} role="img" aria-label={`Receita em ${usado}% do limite do ano`}>
        <span style={{ width: `${usado}%` }} />
      </div>
      <details className="das-conta">
        <summary>Ver a conta</summary>
        {e.blocos.map((b) => (
          <div key={b.titulo}>
            <h4>{b.titulo}</h4>
            <ol className="das-passos">{b.passos.map((p, i) => <li key={i}>{p}</li>)}</ol>
          </div>
        ))}
        <h4>O que a conta supõe</h4>
        <ul className="das-passos">{e.premissas.map((p, i) => <li key={i}>{p}</li>)}</ul>
      </details>
      {e.avisos.length > 0 && (
        <ul className="das-avisos">
          {e.avisos.map((a, i) => <li key={i}><Icone nome="info" tamanho={13} /> {a}</li>)}
        </ul>
      )}
    </div>
  );
}

function EditarAtividade({ id, painel, aoSalvar, aoCancelar }: { id: number; painel: PainelMei; aoSalvar: () => void; aoCancelar?: () => void }) {
  const [atividade, setAtividade] = useState(painel.atividade ?? "");
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  async function salvar() {
    if (!atividade) return setErro("Escolha a atividade.");
    setOcupado(true);
    setErro(null);
    try {
      await api.salvarAtividadeMei(id, atividade);
      aoSalvar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  return (
    <div className="tributacao">
      <p className="suave">A atividade define o DAS-MEI: INSS sobre o salário mínimo, mais R$ 1,00 de ICMS (comércio e indústria) e R$ 5,00 de ISS (serviços). O limite usa a data de abertura do cadastro.</p>
      <label className="campo">
        <span>Atividade do MEI</span>
        <select value={atividade} onChange={(e) => setAtividade(e.target.value)}>
          <option value="">Escolha</option>
          {painel.opcoes.map((o) => <option key={o.chave} value={o.chave}>{o.rotulo}</option>)}
        </select>
      </label>
      <div className="acoes-linha">
        <button type="button" className="btn btn-pri btn-sm" onClick={salvar} disabled={ocupado}>{ocupado ? <Spinner rotulo="Salvando…" /> : "Salvar"}</button>
        {aoCancelar && <button type="button" className="btn btn-sec btn-sm" onClick={aoCancelar}>Cancelar</button>}
      </div>
      {erro && <CaixaErro mensagem={erro} />}
    </div>
  );
}
