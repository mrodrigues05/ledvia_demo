// Simples Nacional ou Lucro Presumido: quanto cada um teria custado nos últimos 12 meses fechados.
// Mostra a conclusão; a conta abre sob demanda. Toda conta é do motor; só o escritório vê.
import { useState } from "react";
import { api, textoErro, type ComparacaoRegimes, type InformadoRegimes, type PainelRegimes } from "../api";
import { competencia, moeda, paraCentavos, qtd } from "../format";
import { useAssincrono } from "../hooks";
import { ANEXOS } from "./anexos";
import { AvisosDaConta, SeloRegra } from "./AvisoRegra";
import { Icone } from "./Icone";
import { LinhasAtividade, lerAtividades, linhasDe } from "./Presumido";
import { Badge, CaixaErro, Cartao, Skeleton, Spinner, type Tom } from "./ui";

const reais = (c: number | null) => (c === null ? "falta informar" : moeda(c / 100));

const SITUACAO: Record<ComparacaoRegimes["situacao"], { rotulo: string; tom: Tom }> = {
  simples: { rotulo: "Simples custa menos", tom: "bom" },
  presumido: { rotulo: "Lucro Presumido custa menos", tom: "bom" },
  a_confirmar: { rotulo: "A confirmar", tom: "atencao" },
  falta_informar: { rotulo: "Falta informar", tom: "atencao" },
  sem_simples: { rotulo: "Sem comparação", tom: "neutro" },
};

/** `previa` diz os meses que o contador ainda não aprovou; `versao` muda quando os dados tributários mudam. */
export function CompararRegimes({ id, comp, previa, versao, aoSalvar }: { id: number; comp: string; previa: (c: string) => boolean; versao: number; aoSalvar: () => void }) {
  const r = useAssincrono(() => api.compararRegimes(id, comp), [id, comp, versao]);
  const [editando, setEditando] = useState(false);
  const d = r.dados;
  const abertos = (d?.comparacao.meses ?? []).filter(previa);
  return (
    <Cartao
      titulo={<>Simples ou Lucro Presumido <Badge tom="info" semIcone>estimativa</Badge> <Badge tom="neutro">a confirmar pelo contador</Badge></>}
      acao={d && !editando ? <button type="button" className="btn btn-sec btn-sm" onClick={() => setEditando(true)}>Dados da comparação</button> : undefined}
    >
      {r.erro && <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />}
      {r.carregando && !d && !r.erro && <Skeleton altura={120} />}
      {d && editando && <EditarComparacao id={id} d={d} aoSalvar={() => { setEditando(false); aoSalvar(); }} aoCancelar={() => setEditando(false)} />}
      {d && !r.erro && !editando && <Comparados d={d} abertos={abertos} />}
    </Cartao>
  );
}

/** Regras de docs/regras que a comparação usa (motor/src/formulas.rs). */
const REGRAS = ["comparar_regimes", "inss_da_empresa"];

export function Comparados({ d, abertos = [] }: { d: PainelRegimes; abertos?: string[] }) {
  const c = d.comparacao;
  const s = SITUACAO[c.situacao];
  const mostraTotais = c.situacao !== "sem_simples" && (c.simples_centavos !== null || c.presumido_centavos !== null);
  return (
    <div className="das">
      <p className="reforma-indicacao"><Badge tom={s.tom}>{s.rotulo}</Badge> <SeloRegra formulas={REGRAS} competencia={c.ate} afetadas={c.regras_afetadas} /> <strong>{c.conclusao}</strong></p>
      {mostraTotais && (
        <div className="ese-cards">
          <div><span className="suave">Simples Nacional</span><strong>{reais(c.simples_centavos)}</strong><small className="suave">{c.janela}</small></div>
          <div><span className="suave">Lucro Presumido</span><strong>{reais(c.presumido_centavos)}</strong><small className="suave">{c.janela}</small></div>
          {c.diferenca_centavos !== null && (
            <div><span className="suave">Diferença</span><strong>{reais(Math.abs(c.diferenca_centavos))}</strong><small className="suave">{c.meses.length === 12 ? "em um ano" : `em ${qtd(c.meses.length, "mês", "meses")}`}</small></div>
          )}
        </div>
      )}
      {[c.motivos, c.com_cbs ? [c.com_cbs.frase] : [], c.virada].flat().length > 0 && (
        <ul className="das-passos">
          {[...c.motivos, ...(c.com_cbs ? [c.com_cbs.frase] : []), ...c.virada].map((t) => <li key={t}>{t}</li>)}
        </ul>
      )}
      <p className="suave">{d.opcao.texto} Confira a data no Portal do Simples Nacional.</p>
      {abertos.length > 0 && (
        <p className="aviso-previa" role="status">
          <Icone nome="info" tamanho={16} />
          <span><strong>Prévia.</strong> {abertos.length <= 3 ? `A conta soma ${abertos.map((m) => competencia(m)).join(", ")}, que o contador ainda não aprovou.` : `A conta soma ${abertos.length} meses que o contador ainda não aprovou.`}</span>
        </p>
      )}
      <details className="das-conta">
        <summary>Ver a conta, tributo por tributo</summary>
        <div className="tabela-rolagem">
          <table className="tabela">
            <thead><tr><th>Tributo</th><th className="num">Simples</th><th className="num">Presumido</th></tr></thead>
            <tbody>
              {c.linhas.map((l) => (
                <tr key={l.tributo}><td>{l.tributo}</td><td className="num">{reais(l.simples_centavos)}</td><td className="num">{reais(l.presumido_centavos)}</td></tr>
              ))}
              <tr><td><strong>Total</strong></td><td className="num"><strong>{reais(c.simples_centavos)}</strong></td><td className="num"><strong>{reais(c.presumido_centavos)}</strong></td></tr>
              {c.com_cbs && <tr><td>Total com a CBS</td><td className="num">{reais(c.com_cbs.simples_centavos)}</td><td className="num">{reais(c.com_cbs.presumido_centavos)}</td></tr>}
            </tbody>
          </table>
        </div>
        {c.blocos.map((b) => (
          <div key={b.titulo}>
            <h4>{b.titulo}</h4>
            <ol className="das-passos">{b.passos.map((p, i) => <li key={i}>{p}</li>)}</ol>
          </div>
        ))}
        <h4>O que a conta supõe</h4>
        <ul className="das-passos">{c.premissas.map((p) => <li key={p}>{p}</li>)}</ul>
        <h4>O que não entra</h4>
        <ul className="das-passos">{c.nao_entra.map((p) => <li key={p}>{p}</li>)}</ul>
        {c.avisos.length > 0 && (
          <ul className="das-avisos">{c.avisos.map((a) => <li key={a}><Icone nome="info" tamanho={13} /> {a}</li>)}</ul>
        )}
        <AvisosDaConta formulas={REGRAS} competencia={c.ate} afetadas={c.regras_afetadas} />
      </details>
    </div>
  );
}

/** "3,5" ou "3,5%" → 350; vazio → null (não informado); outra coisa → undefined. */
export function lerPontos(t: string): number | null | undefined {
  const s = t.replace("%", "").replace(",", ".").trim();
  if (!s) return null;
  const n = Number(s);
  return Number.isFinite(n) && n >= 0 ? Math.round(n * 100) : undefined;
}

/** Alíquotas antigas da CPRB (Lei 12.546/2011), em centésimos de ponto. */
const CPRB = [100, 150, 200, 250, 300, 450];

type CampoPct = "iss_pontos" | "icms_pontos" | "ipi_pontos" | "rat_pontos" | "terceiros_pontos";
type CampoReais = "salarios_mes_centavos" | "pro_labore_mes_centavos";
/** O valor salvo, como a pessoa digitaria: em R$ com os centavos, em % sem zeros à direita. */
const texto = (v: number | null, casas = 0) => (v === null ? "" : (v / 100).toLocaleString("pt-BR", { minimumFractionDigits: casas, maximumFractionDigits: 2 }));

/** "12.000", "12000" ou "12.000,50" em centavos; vazio → null; outra coisa → undefined. */
export function lerReais(t: string): number | null | undefined {
  if (!t.trim()) return null;
  const s = t.replace(/\s|R\$/g, "");
  const v = paraCentavos(/^\d{1,3}(\.\d{3})+$/.test(s) ? s.replace(/\./g, "") : s);
  return v !== null && v >= 0 ? v : undefined;
}

function EditarComparacao({ id, d, aoSalvar, aoCancelar }: { id: number; d: PainelRegimes; aoSalvar: () => void; aoCancelar: () => void }) {
  const [linhas, setLinhas] = useState(() => linhasDe(d.atividades));
  const [base, setBase] = useState<InformadoRegimes>(d.informado);
  const i = d.informado;
  const [t, setT] = useState<Record<CampoPct | CampoReais, string>>({
    iss_pontos: texto(i.iss_pontos), icms_pontos: texto(i.icms_pontos), ipi_pontos: texto(i.ipi_pontos), rat_pontos: texto(i.rat_pontos),
    terceiros_pontos: texto(i.terceiros_pontos), salarios_mes_centavos: texto(i.salarios_mes_centavos, 2), pro_labore_mes_centavos: texto(i.pro_labore_mes_centavos, 2),
  });
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  // sem atividade salva, o motor ainda não sabe quais impostos pedir: a escolha da tela decide
  const servico = linhas.some((l) => ["servicos", "hospitalar", "obra_com_material"].includes(l.atividade));
  const mercadoria = linhas.some((l) => l.atividade && !["servicos", "hospitalar", "obra_com_material"].includes(l.atividade));
  const a = d.achados;
  const lancados = (v: number | null) => (v === null ? undefined : `Vazio = ${moeda(v / 100)} dos lançamentos.`);
  const campos: { nome: CampoPct | CampoReais; rotulo: string; dica?: string }[] = [
    ...(servico ? [{ nome: "iss_pontos" as const, rotulo: "ISS sobre serviços (%)", dica: lancados(a.iss_centavos) ?? "A alíquota do município, de 2% a 5%." }] : []),
    ...(mercadoria ? [{ nome: "icms_pontos" as const, rotulo: "ICMS efetivo sobre vendas (%)", dica: lancados(a.icms_centavos) ?? "O que sobraria a pagar depois dos créditos, dividido pelas vendas." }] : []),
    ...(d.campos.includes("ipi") || base.anexo === "II" ? [{ nome: "ipi_pontos" as const, rotulo: "IPI efetivo sobre vendas (%)", dica: "Depois dos créditos. Produto sem IPI: 0." }] : []),
    { nome: "rat_pontos", rotulo: "RAT, já com o FAP (%)", dica: "Pelo risco da atividade: 1%, 2% ou 3%, vezes o FAP." },
    { nome: "terceiros_pontos", rotulo: "Terceiros (%)", dica: "Comum no comércio e em serviços: 5,8%. Confira o código da empresa." },
    { nome: "salarios_mes_centavos", rotulo: "Salários brutos por mês (R$)", dica: lancados(a.salarios_mes_centavos) ?? "Não achamos nos lançamentos." },
    { nome: "pro_labore_mes_centavos", rotulo: "Pró-labore por mês (R$)", dica: lancados(a.pro_labore_mes_centavos) ?? "Não achamos nos lançamentos." },
  ];
  async function salvar() {
    const atividades = lerAtividades(linhas);
    if (typeof atividades === "string") return setErro(atividades);
    const novo = { ...base };
    for (const c of campos) {
      const v = c.nome.endsWith("_centavos") ? lerReais(t[c.nome]) : lerPontos(t[c.nome]);
      if (v === undefined) return setErro(`Confira o valor de "${c.rotulo}".`);
      novo[c.nome] = v;
    }
    setOcupado(true);
    setErro(null);
    try {
      await api.salvarComparacaoRegimes(id, novo, atividades);
      aoSalvar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  return (
    <div className="tributacao">
      <p className="suave">O DAS já inclui INSS da empresa, ISS e ICMS; o Lucro Presumido não. Informe os valores desta empresa. O que ficar vazio aparece como falta, e a comparação não aponta vencedor.</p>
      <LinhasAtividade opcoes={d.opcoes} linhas={linhas} aoMudar={setLinhas} />
      {linhas.length < d.opcoes.length && <p><button type="button" className="link" onClick={() => setLinhas([...linhas, { atividade: "", parte: "" }])}>Mais uma atividade</button></p>}
      <div className="regimes-campos">
        {!d.no_simples && (
          <label className="campo">
            <span>Anexo em que cairia no Simples</span>
            <select value={base.anexo ?? ""} onChange={(e) => setBase({ ...base, anexo: e.target.value || null })}>
              <option value="">Não informado</option>
              {ANEXOS.map(([v, r]) => <option key={v} value={v}>{r}</option>)}
            </select>
          </label>
        )}
        {(d.campos.includes("desoneracao") || (base.cprb_pontos ?? null) !== null) && (
          <label className="campo">
            <span>Está na desoneração da folha (CPRB)?</span>
            <select value={(base.cprb_pontos ?? null) === null ? "" : String(base.cprb_pontos)} onChange={(e) => setBase({ ...base, cprb_pontos: e.target.value === "" ? null : Number(e.target.value) })}>
              <option value="">Não informado (a conta usa 20%)</option>
              <option value="0">Não está</option>
              {CPRB.map((v) => <option key={v} value={v}>Sim, com CPRB de {texto(v)}%</option>)}
            </select>
            <small className="suave">A alíquota antiga da CPRB. Só vale até 2027; nunca é deduzida da atividade.</small>
          </label>
        )}
        {campos.map((c) => (
          <label className="campo" key={c.nome}>
            <span>{c.rotulo}</span>
            <input inputMode="decimal" value={t[c.nome]} onChange={(e) => setT({ ...t, [c.nome]: e.target.value })} />
            {c.dica && <small className="suave">{c.dica}</small>}
          </label>
        ))}
      </div>
      <div className="regimes-marcas">
        {!d.no_simples && (
          <label className="papel-opcao"><input type="checkbox" checked={base.fator_r} onChange={(e) => setBase({ ...base, fator_r: e.target.checked })} /> No Simples, estaria sujeita ao fator R</label>
        )}
        <label className="papel-opcao"><input type="checkbox" checked={base.suposicao} onChange={(e) => setBase({ ...base, suposicao: e.target.checked })} /> Algum destes valores é suposição, a conferir</label>
      </div>
      <div className="acoes-linha">
        <button type="button" className="btn btn-pri btn-sm" onClick={salvar} disabled={ocupado}>{ocupado ? <Spinner rotulo="Salvando…" /> : "Salvar e comparar"}</button>
        <button type="button" className="btn btn-sec btn-sm" onClick={aoCancelar}>Cancelar</button>
      </div>
      {erro && <CaixaErro mensagem={erro} />}
    </div>
  );
}
