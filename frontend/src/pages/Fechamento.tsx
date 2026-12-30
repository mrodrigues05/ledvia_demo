import { useEffect, useRef, useState, type ReactNode } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { toast } from "sonner";
import { Lock } from "lucide-react";

const LOCAL = import.meta.env.VITE_LOCAL === "1";
/** Telas que a versão no navegador não tem. */
const SEM_NO_NAVEGADOR = new Set(["/notas", "/pendencias"]);
const maiuscula = (t: string) => t.charAt(0).toUpperCase() + t.slice(1);
import { api, ErroApi, textoErro, type Cliente, type Fechamento as TFechamento, type PendenciasMes, type PorQueMudou as TPorQue } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaAnterior, competenciaLonga, dataHora, inteiro, moeda, pct, rotuloModelo, variacao, qtd } from "../format";
import { Icone } from "../components/Icone";
import { FolhaFechamento } from "../components/FolhaFechamento";
import { useMarca } from "../marca";
import { FilaRevisao } from "../components/FilaRevisao";
import { ResumoRevisao } from "../components/ResumoRevisao";
import { PendenciasAprovacao } from "../components/PendenciasAprovacao";
import { Situacao } from "../components/Situacao";
import { PREVIA_COPIADA, PonteResultado, PorQueMudou, ValorComRecibo } from "../components/Recibo";
import { useAcesso } from "../components/Acesso";
import { AvisoCorrecao } from "../components/MesAprovado";
import { DEMO } from "../demo/mock";
import { PrecisaCliente } from "../components/PrecisaCliente";
import { ValorAnimado } from "../components/Valor";
import { Moeda } from "../components/MoedaTabela";
import { ImpostoNoFechamento } from "../components/ImpostoRegime";
import { Badge, CaixaErro, SeletorCompetencia, Skeleton, Spinner, Vazio, type Tom } from "../components/ui";

const SEVERIDADE: Record<string, { tom: Tom; rotulo: string }> = {
  alta: { tom: "critico", rotulo: "Alta" },
  media: { tom: "atencao", rotulo: "Média" },
  baixa: { tom: "info", rotulo: "Baixa" },
};

/** Variação com seta + sinal. `bomQuandoSobe` define a cor (sempre acompanhada de seta e texto). */
/** Seta e sinal, sem julgar pela cor: custo que só acompanhou a venda não é problema. Problema aparece em Alertas. */
function Variacao({ v }: { v: number | null | undefined }) {
  if (v === null || v === undefined || !Number.isFinite(v)) return <span className="suave">—</span>;
  if (Math.abs(v) < 0.0005) return <span className="var">{variacao(0)}</span>;
  return (
    <span className="var">
      <Icone nome={v > 0 ? "seta_cima" : "seta_baixo"} tamanho={13} titulo={v > 0 ? "aumento" : "queda"} />
      {variacao(v)}
    </span>
  );
}

/** Versão em texto simples, pronta para e-mail/WhatsApp. */
export function textoResumo(f: TFechamento, cliente: Cliente): string {
  const m = f.metricas;
  const e = f.explicacao;
  const linhas: string[] = [];
  linhas.push(`Fechamento de ${competenciaLonga(f.competencia)} — ${cliente.nome}`);
  if (f.status !== "revisado") linhas.push(PREVIA_COPIADA);
  linhas.push("");
  if (e.resumo_executivo) {
    linhas.push(e.resumo_executivo.trim());
    linhas.push("");
  }
  linhas.push("Números do mês:");
  for (const l of m.dre) {
    const v = l.variacao_pct !== null && l.variacao_pct !== undefined ? ` (${variacao(l.variacao_pct)} vs mês anterior)` : "";
    linhas.push(`• ${l.rotulo}: ${moeda(l.valor)}${v}`);
  }
  linhas.push(`• Resultado: ${moeda(m.resultado)}${m.margem !== null && m.margem !== undefined ? ` — margem ${pct(m.margem)}` : ""}`);
  linhas.push(`• Caixa: entradas ${moeda(m.caixa.entradas)}, saídas ${moeda(m.caixa.saidas)}, saldo ${moeda(m.caixa.saldo)}`);
  if (m.a_receber_vencido.qtd > 0) linhas.push(`• A receber vencido: ${moeda(m.a_receber_vencido.valor)} (${qtd(m.a_receber_vencido.qtd, "título", "títulos")})`);
  if (m.a_pagar_vencido.qtd > 0) linhas.push(`• A pagar vencido: ${moeda(m.a_pagar_vencido.valor)} (${qtd(m.a_pagar_vencido.qtd, "título", "títulos")})`);
  if (e.destaques.length) {
    linhas.push("", "Destaques:");
    for (const d of e.destaques) linhas.push(`• ${d.titulo}: ${d.explicacao}`);
  }
  if (e.alertas.length) {
    linhas.push("", "Pontos de atenção:");
    for (const a of e.alertas) {
      linhas.push(`• [${SEVERIDADE[a.severidade]?.rotulo ?? a.severidade}] ${a.titulo} — ${a.detalhe}${a.acao_sugerida ? ` Sugestão: ${a.acao_sugerida}` : ""}`);
    }
  }
  if (e.perguntas_para_o_cliente.length) {
    linhas.push("", "Precisamos que você nos confirme:");
    e.perguntas_para_o_cliente.forEach((p, i) => linhas.push(`${i + 1}. ${p}`));
  }
  if (e.pendencias.length) {
    linhas.push("", "Pendências:");
    for (const p of e.pendencias) linhas.push(`• ${p}`);
  }
  return linhas.join("\n");
}

async function copiar(texto: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(texto);
    return;
  }
  const ta = document.createElement("textarea");
  ta.value = texto;
  ta.style.position = "fixed";
  ta.style.opacity = "0";
  document.body.appendChild(ta);
  ta.select();
  document.execCommand("copy");
  ta.remove();
}

/** "Este alerta gerou ação?": um clique, conta no painel do piloto. */
function RetornoAlerta({ clienteId, referencia }: { clienteId: number; referencia: string }) {
  const [marcado, setMarcado] = useState<"" | "sim" | "nao" | "erro">("");
  async function marcar(gerou: boolean) {
    try {
      await api.eventoPiloto(gerou ? "alerta_gerou_acao" : "alerta_sem_acao", clienteId, referencia);
      setMarcado(gerou ? "sim" : "nao");
    } catch {
      setMarcado("erro");
    }
  }
  if (marcado === "sim" || marcado === "nao") return <p className="suave alerta-retorno">Obrigado: registrado como {marcado === "sim" ? "gerou ação" : "sem ação"}.</p>;
  return (
    <p className="alerta-retorno nao-imprimir">
      <span className="suave">Gerou ação?</span>
      <button type="button" className="link" aria-label="Sim, este alerta gerou ação" onClick={() => marcar(true)}>Sim</button>
      <button type="button" className="link" aria-label="Não, este alerta não gerou ação" onClick={() => marcar(false)}>Não</button>
      {marcado === "erro" && <span className="suave">não foi possível registrar</span>}
    </p>
  );
}

/** Faixa de revisão: o rascunho vira o número oficial quando o contador revisa. */
function Revisao({ f, cliente, mudou, proximo, gerando, aoGerar, aoAtualizar }: { f: TFechamento; cliente: Cliente; /** Aprovado, e a base mudou depois. */ mudou: boolean; proximo: ReactNode; gerando: boolean; aoGerar: () => void; aoAtualizar: (f: TFechamento) => void }) {
  const { papel } = useAcesso().usuario;
  const ehCliente = papel === "cliente";
  const [abrindo, setAbrindo] = useState(false);
  const [faltando, setFaltando] = useState<PendenciasMes | null>(null);
  const [confirmado, setConfirmado] = useState(false);
  const [nota, setNota] = useState("");
  const [minutos, setMinutos] = useState("");
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [avisos, setAvisos] = useState<number | null>(null);
  const [emailLigado, setEmailLigado] = useState<boolean | null>(null);

  async function executar(acao: () => Promise<TFechamento & { avisos_enfileirados?: number; email_ligado?: boolean }>, sucesso: string) {
    setOcupado(true);
    setErro(null);
    try {
      const f = await acao();
      setAvisos(f.avisos_enfileirados ?? null);
      setEmailLigado(f.email_ligado ?? null);
      aoAtualizar(f);
      setAbrindo(false);
      setNota("");
      toast.success(sucesso);
    } catch (e) {
      // algo novo apareceu depois de abrir: mostra a lista de agora e pede a confirmação de novo
      const lista = e instanceof ErroApi ? (e.dados?.pendencias as PendenciasMes | undefined) : undefined;
      if (lista) {
        setFaltando(lista);
        setConfirmado(false);
      }
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  async function abrir() {
    setOcupado(true);
    setErro(null);
    setConfirmado(false);
    try {
      setFaltando(await api.pendenciasMes(cliente.id, f.competencia));
      setAbrindo(true);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  // a lista fecha ao aprovar e a página encolhe: traz o resultado de volta para a vista
  const caixa = useRef<HTMLDivElement>(null);
  const statusAntes = useRef(f.status);
  useEffect(() => {
    if (statusAntes.current !== f.status) caixa.current?.scrollIntoView({ block: "center" });
    statusAntes.current = f.status;
  }, [f.status]);
  // o resumo é do rascunho, para o escritório; a versão no navegador não tem o que ele mostra
  const comResumo = !ehCliente && !LOCAL && f.status === "rascunho" && !f.desatualizado;
  const resumo = useAssincrono(comResumo ? () => api.resumoRevisao(cliente.id, f.competencia) : null, [comResumo, cliente.id, f.competencia, f.gerado_em]);
  const comPendencia = (faltando?.itens.length ?? 0) > 0;

  if (f.status === "revisado") {
    return (
      <div className="revisao revisado" ref={caixa}>
        <Icone nome="conferido" tamanho={16} />
        <div>
          <strong>Revisado por {f.revisado_por}</strong> em {dataHora(f.revisado_em)}. Número oficial do mês{ehCliente ? "" : ": já vale no planejamento e o cliente já vê"}.
          {f.correcao ? <AvisoCorrecao f={f} /> : f.nota_revisao && <p className="nota-revisao">“{f.nota_revisao}”</p>}
          {mudou && !ehCliente && (
            <p className="revisao-mudou" role="alert">
              <Icone nome="alerta" tamanho={14} /> <strong>Os lançamentos mudaram depois da aprovação.</strong> Esta tela mostra os números aprovados. Para usar os de agora, reabra o mês e gere de novo.
            </p>
          )}
          {avisos !== null && !ehCliente && (
            <p className="nota-revisao">
              {avisos > 0
                ? `${avisos} ${avisos === 1 ? "aviso por e-mail entrou" : "avisos por e-mail entraram"} na fila para o cliente.${emailLigado === false ? " Não há enviador de e-mail ligado: o aviso fica na fila (veja Equipe e acesso) até um ser configurado. Se quiser avisar já, mande pelo WhatsApp." : emailLigado ? " Sai em cerca de um minuto." : ""}`
                : papel === "socio" && !LOCAL
                  ? <>Nenhum acesso de cliente cadastrado para esta empresa: crie um em <Link to="/equipe">Equipe e acesso</Link> para avisá-la.</>
                  : "Nenhum acesso de cliente cadastrado para esta empresa: o sócio cria um em Equipe e acesso para avisá-la."}
            </p>
          )}
        </div>
        {!ehCliente && (
          <button type="button" className="btn btn-sec btn-sm nao-imprimir" disabled={ocupado} onClick={() => executar(() => api.reabrirFechamento(cliente.id, f.competencia), "Mês reaberto")}>
            Reabrir
          </button>
        )}
        {proximo}
        {erro && <CaixaErro mensagem={erro} />}
      </div>
    );
  }
  if (ehCliente) return null;
  if (f.desatualizado) {
    return (
      <div className="revisao rascunho desatualizado nao-imprimir" role="alert">
        <Icone nome="alerta" tamanho={16} />
        <div>
          <strong>Os lançamentos ou as notas mudaram depois deste rascunho.</strong> Os números abaixo são de {dataHora(f.gerado_em)}.
          Gere de novo para poder aprovar.
        </div>
        <button type="button" className="btn btn-pri btn-sm" disabled={gerando} onClick={aoGerar}>
          {gerando ? <Spinner rotulo="Gerando…" /> : "Gerar de novo"}
        </button>
        {erro && <CaixaErro mensagem={erro} />}
      </div>
    );
  }
  return (
    <div className={`revisao rascunho nao-imprimir${abrindo ? " aprovando" : ""}`} ref={caixa}>
      {(abrindo || !resumo.dados) && <Icone nome="info" tamanho={16} />}
      <div>
        {!abrindo && resumo.dados ? <ResumoRevisao r={resumo.dados} />
          : !abrindo && comResumo && resumo.carregando ? <Skeleton altura={72} />
          : <><strong>Rascunho.</strong> Ao aprovar, o fechamento fica congelado, passa a alimentar o planejamento e aparece para o cliente.</>}
        {!abrindo && resumo.erro && <CaixaErro mensagem={resumo.erro} aoTentar={resumo.recarregar} />}
        {abrindo && faltando && <PendenciasAprovacao p={faltando} confirmado={confirmado} aoConfirmar={setConfirmado} />}
        {abrindo && <div className="nota-campos">
          <label className="campo nota-campo">
            <span>Nota da revisão (opcional, o cliente vê)</span>
            <input value={nota} onChange={(e) => setNota(e.target.value)} placeholder="Ex.: conferido com o extrato e as NF-e" maxLength={500} aria-describedby="nota-publica" />
            <small id="nota-publica" className="suave">Aparece para o cliente no portal. Não escreva nada interno aqui.</small>
          </label>
          <label className="campo nota-campo">
            <span>Minutos da revisão (opcional, mede o piloto)</span>
            <input type="number" min={1} max={600} value={minutos} onChange={(e) => setMinutos(e.target.value)} placeholder="Ex.: 25" />
          </label>
        </div>}
        {abrindo && <div className="acoes-linha">
          <button type="button" className="btn btn-sec btn-sm" onClick={() => setAbrindo(false)} disabled={ocupado}>Cancelar</button>
          <button type="button" className="btn btn-pri btn-sm" disabled={ocupado || (comPendencia && !confirmado)} onClick={() => executar(() => api.revisarFechamento(cliente.id, f.competencia, nota, minutos ? Number(minutos) : null, comPendencia && confirmado, f.versao), "Mês aprovado: número oficial")}>
            {ocupado ? <Spinner rotulo="Salvando…" /> : comPendencia ? "Aprovar com pendências" : "Confirmar revisão"}
          </button>
        </div>}
      </div>
      {!abrindo && (
        <button type="button" className="btn btn-pri btn-sm" disabled={ocupado} onClick={abrir}>
          {ocupado ? <Spinner rotulo="Conferindo…" /> : <><Lock size={15} strokeWidth={2} aria-hidden className="icone" />Aprovar o mês</>}
        </button>
      )}
      {erro && <CaixaErro mensagem={erro} />}
    </div>
  );
}

/** O que o motor conferiu neste mês. Só pede atenção o que não fecha. */
/** Nota cancelada cuja venda continua na receita do mês: vale também para o mês já aprovado. */
function AvisoNotaCancelada({ cliente, f }: { cliente: number; f: TFechamento }) {
  const r = useAssincrono(() => api.notasDoMes(cliente, f.competencia), [cliente, f.competencia, f.status, f.gerado_em]);
  const c = r.dados?.resumo;
  if (!r.dados || !c || c.canceladas_lancadas_centavos <= 0) return null;
  const numeros = c.canceladas_lancadas.map((l) => r.dados!.notas[l.notas[0]]?.numero).filter(Boolean);
  const nf = numeros.length ? `${numeros.length === 1 ? "A nota" : "As notas"} ${numeros.join(", ")} ${numeros.length === 1 ? "foi cancelada" : "foram canceladas"}` : `${qtd(c.canceladas_lancadas.length, "nota foi cancelada", "notas foram canceladas")}`;
  return (
    <p className="aviso-previa" role="alert">
      <Icone nome="alerta" tamanho={16} />
      <span>
        <strong>Receita de nota cancelada: {moeda(c.canceladas_lancadas_centavos / 100)}.</strong> {nf}, mas a venda continua na receita{f.status === "revisado" ? " do mês aprovado" : ""}.{" "}
        {f.status === "revisado" ? "Para tirar, reabra o mês, corrija a receita e aprove de novo." : "Tire a venda da receita antes de aprovar."} <Link to="/notas">Ver em Notas fiscais</Link>
      </span>
    </p>
  );
}

function Conferencias({ f }: { f: TFechamento }) {
  const { notas_vs_receita: n, qualidade: q } = f.metricas;
  const v = f.verificacao;
  const divergente = Math.abs(n.diferenca) >= 0.01;
  const semGrupo = f.metricas.dre.filter((l) => l.grupo.startsWith("nao_classificado")).reduce((s, l) => s + Math.abs(l.valor), 0);
  const itens: { ok: boolean; texto: string; valor: string; para?: string }[] = [
    ...(v && v.total > 0 ? [{ ok: v.nao_verificados.length === 0, texto: "Números do texto com origem", valor: `${v.total - v.nao_verificados.length} de ${v.total}`, para: "/formulas" }] : []),
    ...(n.notas_saida > 0 ? [{ ok: !divergente, texto: "Notas × receita", valor: divergente ? moeda(n.diferenca) : "confere", para: "/notas" }] : []),
    { ok: semGrupo < 0.005, texto: "Sem grupo da DRE", valor: moeda(semGrupo), para: "/plano-contas" },
    { ok: q.sem_categoria === 0, texto: "Lançamentos sem categoria", valor: inteiro(q.sem_categoria), para: "/pendencias" },
    { ok: q.movimentos_nao_conciliados === 0, texto: "Extrato sem conciliar", valor: inteiro(q.movimentos_nao_conciliados), para: "/pendencias" },
    { ok: q.duplicidades_suspeitas === 0, texto: "Possíveis duplicados", valor: inteiro(q.duplicidades_suspeitas), para: "/fontes" },
  ];
  const certas = itens.filter((i) => i.ok);
  return (
    <section className="rel-secao">
      <h3>Conferências</h3>
      {f.desatualizado && <p className="suave">Os dados mudaram depois deste rascunho (extrato novo, pendência resolvida): gere de novo para conferir.</p>}
      {certas.length > 0 && !f.desatualizado && <p className="suave conf-certas"><Icone nome="ok" tamanho={14} titulo="confere" /> Sem problema: {certas.map((i) => i.texto.toLowerCase()).join(", ")}.</p>}
      <ul className="confs">
        {itens.filter((i) => !i.ok).map((i) => (
          <li key={i.texto} className="ver">
            <Icone nome="alerta" tamanho={14} titulo="ver" />
            {i.para && !(LOCAL && SEM_NO_NAVEGADOR.has(i.para)) ? <Link to={i.para}>{i.texto}</Link> : <span>{i.texto}</span>}
            <span className="num">{i.valor}</span>
          </li>
        ))}
      </ul>
      {v && v.nao_verificados.length > 0 && <p className="suave">Sem origem no motor: {v.nao_verificados.join(", ")}. Corrija o texto antes de aprovar.</p>}
    </section>
  );
}

/** O pacote que o contador revisa por cima: o Excel com tudo ligado por fórmula e o guia de leitura em PDF. */
function PacoteRevisao({ f, cliente }: { f: TFechamento; cliente: Cliente }) {
  const [baixando, setBaixando] = useState<"" | "zip" | "pdf">("");
  const [erro, setErro] = useState<string | null>(null);
  const previa = f.status !== "revisado";
  async function baixar(formato: "zip" | "pdf") {
    setBaixando(formato);
    setErro(null);
    try {
      await api.exportarPacote(cliente.id, f.competencia, formato);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setBaixando("");
    }
  }
  return (
    <section className="pacote nao-imprimir" aria-labelledby="pacote-titulo">
      <div className="pacote-texto">
        <h3 id="pacote-titulo">Pacote de revisão</h3>
        <p className="suave">
          Excel com impostos, conciliação, ajustes, pendências e checklist, tudo ligado por fórmula, e um guia em PDF do que olhar em cada aba.{" "}
          {f.desatualizado ? "Gere o fechamento de novo para baixar." : previa ? "Sai marcado como prévia até você aprovar o mês." : "Mês aprovado: sai como número oficial."}
        </p>
      </div>
      <div className="pacote-acoes">
        <button type="button" className="btn btn-sec btn-sm" disabled={baixando !== "" || f.desatualizado} onClick={() => baixar("zip")}>
          <Icone nome="planilha" tamanho={15} /> {baixando === "zip" ? "Baixando…" : "Baixar pacote de revisão"}
        </button>
        <button type="button" className="btn btn-link btn-sm" disabled={baixando !== "" || f.desatualizado} onClick={() => baixar("pdf")}>
          {baixando === "pdf" ? "Baixando…" : "Só o guia em PDF"}
        </button>
      </div>
      {erro && <CaixaErro mensagem={erro} />}
    </section>
  );
}

function Relatorio({ f, cliente, seletor, proximo, gerando, aoGerar, aoAtualizar }: { f: TFechamento; cliente: Cliente; seletor: ReactNode; proximo: ReactNode; gerando: boolean; aoGerar: () => void; aoAtualizar: (f: TFechamento) => void }) {
  const [copiado, setCopiado] = useState<"" | "ok" | "erro">("");
  const [editando, setEditando] = useState(false);
  const [versaoHist, setVersaoHist] = useState(0);
  const { usuario } = useAcesso();
  const ehCliente = usuario.papel === "cliente";
  const marca = useMarca(usuario.escritorio);
  const [causas, setCausas] = useState<TPorQue | null>(null);
  const [baixando, setBaixando] = useState(false);
  const [erroBaixar, setErroBaixar] = useState<string | null>(null);
  useEffect(() => {
    setEditando(false);
    setErroBaixar(null);
  }, [f.id]);
  // as causas chegam por cliente e mês; as de outro mês não valem para esta folha
  const porQue = causas?.competencia === f.competencia ? causas : null;
  const m = f.metricas;
  const e = f.explicacao;
  const mudou = f.status === "revisado" && (f.mudou_depois?.dre === true || f.mudou_depois?.caixa === true || (porQue !== null && Math.abs(porQue.resultado_atual - m.resultado) >= 0.005));
  const ia = rotuloModelo(f.gerado_por) === "IA";

  async function aoCopiar() {
    try {
      await copiar(textoResumo(f, cliente));
      setCopiado("ok");
    } catch {
      setCopiado("erro");
    }
    setTimeout(() => setCopiado(""), 2500);
  }

  async function baixarExcel() {
    setBaixando(true);
    setErroBaixar(null);
    try {
      await api.exportarFechamento(cliente.id, f.competencia);
    } catch (e) {
      setErroBaixar(textoErro(e));
    } finally {
      setBaixando(false);
    }
  }

  const previa = f.status !== "revisado";
  const saidas = (
    <>
      <button type="button" className="btn btn-sec btn-sm" onClick={aoCopiar}>
        {copiado === "ok" ? "Copiado" : copiado === "erro" ? "Não foi possível copiar" : "Copiar resumo"}
      </button>
      <button type="button" className="btn btn-sec btn-sm" onClick={baixarExcel} disabled={LOCAL || baixando || f.desatualizado}>
        <Icone nome="planilha" tamanho={15} /> {baixando ? "Baixando…" : "Baixar Excel"}
      </button>
      <button type="button" className="btn btn-sec btn-sm" onClick={() => window.print()} disabled={!porQue || marca.carregando || f.desatualizado}>
        <Icone nome="imprimir" tamanho={15} /> Imprimir ou salvar em PDF
      </button>
    </>
  );

  return (
    <article className={`relatorio${!ehCliente && f.status === "rascunho" ? " para-revisar" : ""}`}>
      <FolhaFechamento f={f} cliente={cliente} marca={marca} porQue={porQue} />
      <header className="pagina-cab">
        <div>
          <p className="fech-sobre">Fechamento · {cliente.nome}</p>
          <h1>{maiuscula(competenciaLonga(f.competencia))}</h1>
          <p className="suave fech-sub">
            <Situacao s={f.status} selo /> <span>gerado em {dataHora(f.gerado_em)}</span>
          </p>
        </div>
        <div className="rel-acoes nao-imprimir">
          {seletor}
          {!previa && saidas}
          {!ehCliente && f.status === "rascunho" && !editando && (
            <button type="button" className="btn btn-sec btn-sm" onClick={() => setEditando(true)}>Editar texto</button>
          )}
          {previa && (
            <details className="recolhe-acoes">
              <summary>Copiar ou baixar a prévia</summary>
              <div className="rel-acoes">{saidas}</div>
              {!LOCAL && <span className="baixar-nota">{f.desatualizado ? "Gere de novo para baixar o Excel ou o PDF." : "O Excel e o PDF saem marcados como prévia até você aprovar o mês."}</span>}
            </details>
          )}
          {LOCAL && <span className="baixar-nota">O Excel sai na versão instalada; aqui, use o PDF.</span>}
          {marca.falhou && <span className="baixar-nota">O logo do escritório não carregou: o PDF sai só com o nome. Para tentar de novo, recarregue a página.</span>}
        </div>
      </header>
      {erroBaixar && <CaixaErro mensagem={erroBaixar} />}
      {!ehCliente && !LOCAL && !DEMO && <PacoteRevisao f={f} cliente={cliente} />}
      {!ehCliente && !LOCAL && !DEMO && <AvisoNotaCancelada cliente={cliente.id} f={f} />}
      <Revisao f={f} cliente={cliente} mudou={mudou} proximo={proximo} gerando={gerando} aoGerar={aoGerar} aoAtualizar={aoAtualizar} />
      {editando && (
        <EditorExplicacao
          f={f}
          cliente={cliente}
          aoCancelar={() => setEditando(false)}
          aoSalvar={(n) => { aoAtualizar(n); setEditando(false); setVersaoHist((v) => v + 1); }}
        />
      )}

      <div className="fech-duas">
        <div className="relatorio">
          <section className="rel-secao fech-dre">
            <div className="tabela-rolagem">
              <table className="tabela">
                <thead>
                  <tr>
                    <th>{ehCliente ? "Resultado detalhado" : "Conta"}</th>
                    <th className="num">{competencia(f.competencia)}</th>
                    <th className="num so-largo">Mês anterior</th>
                    <th className="num">Variação</th>
                    <th className="nao-imprimir so-largo"><span className="sr-only">A conta</span></th>
                  </tr>
                </thead>
                <tbody>
                  {m.dre.map((l) => (
                    <tr key={l.grupo}>
                      <td>{l.rotulo}</td>
                      <td className="num"><ValorComRecibo cliente={cliente.id} comp={f.competencia} grupo={l.grupo} rotulo={l.rotulo} valor={l.valor} /></td>
                      <td className="num suave so-largo"><Moeda v={l.anterior} /></td>
                      <td className="num"><Variacao v={l.variacao_pct} /></td>
                      <td className="num nao-imprimir so-largo"><ValorComRecibo cliente={cliente.id} comp={f.competencia} grupo={l.grupo} rotulo={l.rotulo} valor={l.valor} texto="Ver a conta" /></td>
                    </tr>
                  ))}
                </tbody>
                <tfoot>
                  <tr>
                    <th scope="row">{ehCliente ? (m.resultado < 0 ? "Prejuízo" : "Lucro") : "Resultado"}</th>
                    <td className={`num total-final${m.resultado < 0 ? " negativo" : ""}`}><span><ValorAnimado v={m.resultado} /></span></td>
                    <td className="so-largo" />
                    <td className="num menor suave">margem {pct(m.margem)}</td>
                    <td className="nao-imprimir so-largo" />
                  </tr>
                </tfoot>
              </table>
            </div>
          </section>

          {!editando && e.alertas.length > 0 && (
            <section className="rel-secao">
              <h3>Alertas</h3>
              <ul className="alertas">
                {e.alertas.map((a, i) => {
                  const s = SEVERIDADE[a.severidade] ?? { tom: "neutro" as Tom, rotulo: a.severidade };
                  return (
                    <li key={i} className={`alerta alerta-${s.tom}`}>
                      <Badge tom={s.tom}>{s.rotulo}</Badge>
                      <div>
                        <strong>{a.titulo}</strong>
                        {a.detalhe && <p>{a.detalhe}</p>}
                        {a.acao_sugerida && (
                          <p className="acao">
                            <span>Ação sugerida:</span> {a.acao_sugerida}
                          </p>
                        )}
                        {!ehCliente && !LOCAL && !DEMO && <RetornoAlerta clienteId={cliente.id} referencia={`fechamento:${f.id}:alerta:${i}`} />}
                      </div>
                    </li>
                  );
                })}
              </ul>
            </section>
          )}

          {!editando && !ehCliente && e.pendencias.length > 0 && (
            <section className="rel-secao">
              <h3>Pendências</h3>
              <ul className="lista">
                {e.pendencias.map((p, i) => <li key={i}>{p}</li>)}
              </ul>
            </section>
          )}

          <section className="rel-secao">
            <h3>Por que o resultado mudou</h3>
            <PorQueMudou cliente={cliente.id} comp={f.competencia} aprovado={f.status === "revisado" ? f.metricas.resultado : null} linhasMudaram={f.mudou_depois?.dre} aberto={ehCliente} paraCliente={ehCliente} aoCarregar={setCausas} />
          </section>
        </div>
        <div className="fech-lado">
          {!editando && e.resumo_executivo && (
            <section className="rel-secao texto-ia">
              <h3>O que aconteceu</h3>
              {e.resumo_executivo.split(/\n{2,}/).map((p, i) => <p key={i}>{p}</p>)}
              <small title={ia ? f.gerado_por : undefined}>{ia ? "Texto da IA. Números calculados e conferidos pelo sistema." : "Texto montado por regras. Números calculados pelo sistema."}</small>
            </section>
          )}
          {!ehCliente && <Conferencias f={f} />}
          <section className="rel-secao">
              <h3>Caixa e vencidos</h3>
              <dl className="lista-def">
                <div><dt>Entradas</dt><dd><Moeda v={m.caixa.entradas} /></dd></div>
                <div><dt>Saídas</dt><dd><Moeda v={m.caixa.saidas} /></dd></div>
                <div className="forte"><dt>Saldo do mês</dt><dd className={m.caixa.saldo < 0 ? "negativo" : undefined}><Moeda v={m.caixa.saldo} /></dd></div>
                <div><dt>A receber vencido <small className="suave">({qtd(m.a_receber_vencido.qtd, "título", "títulos")})</small></dt><dd><Moeda v={m.a_receber_vencido.valor} /></dd></div>
                <div><dt>A pagar vencido <small className="suave">({qtd(m.a_pagar_vencido.qtd, "título", "títulos")})</small></dt><dd><Moeda v={m.a_pagar_vencido.valor} /></dd></div>
              </dl>
            </section>
        </div>
      </div>

      <div className="fech-apoio">
        <PonteResultado cliente={cliente.id} comp={f.competencia} aberta={ehCliente} />
        <ImpostoNoFechamento id={cliente.id} regime={cliente.regime_tributario} comp={f.competencia} />
        <details className="recolhe" open={ehCliente}>
          <summary><h3>Maiores despesas</h3></summary>
          {m.maiores_despesas.length === 0 ? (
            <p className="suave">Nenhuma despesa no mês.</p>
          ) : (
            <div className="tabela-rolagem"><table className="tabela">
              <thead>
                <tr>
                  <th>Categoria</th>
                  <th className="num">Valor</th>
                  <th className="num">Variação</th>
                </tr>
              </thead>
              <tbody>
                {m.maiores_despesas.map((d, i) => (
                  <tr key={i}>
                    <td>{d.categoria}</td>
                    <td className="num"><Moeda v={d.valor} /></td>
                    <td className="num"><Variacao v={d.variacao_pct} /></td>
                  </tr>
                ))}
              </tbody>
            </table></div>
          )}
        </details>
        <details className="recolhe" open={ehCliente}>
          <summary><h3>Concentração de receita</h3></summary>
          {m.concentracao_receita.length === 0 ? (
            <p className="suave">Sem receita identificada por cliente.</p>
          ) : (
            <div className="tabela-rolagem"><table className="tabela">
              <thead>
                <tr>
                  <th>Cliente</th>
                  <th className="num">Valor</th>
                  <th className="num">Participação</th>
                </tr>
              </thead>
              <tbody>
                {m.concentracao_receita.map((c, i) => (
                  <tr key={i}>
                    <td>{c.contraparte}</td>
                    <td className="num"><Moeda v={c.valor} /></td>
                    <td className="num">
                      <span className="barra-part" aria-hidden="true">
                        <span style={{ width: `${Math.min(100, Math.max(0, c.participacao * 100))}%` }} />
                      </span>
                      {pct(c.participacao)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table></div>
          )}
        </details>
        {!editando && e.destaques.length > 0 && (
          <details className="recolhe" open={ehCliente}>
            <summary><h3>Destaques</h3> <span className="suave">{e.destaques.length}</span></summary>
            <ul className="destaques">
              {e.destaques.map((d, i) => (
                <li key={i}>
                  <strong>{d.titulo}</strong>
                  <p>{d.explicacao}</p>
                </li>
              ))}
            </ul>
          </details>
        )}
        {!editando && !ehCliente && e.perguntas_para_o_cliente.length > 0 && (
          <details className="recolhe" open={ehCliente}>
            <summary><h3>Perguntas para o cliente</h3> <span className="suave">{e.perguntas_para_o_cliente.length}</span></summary>
            <ol className="lista">
              {e.perguntas_para_o_cliente.map((p, i) => <li key={i}>{p}</li>)}
            </ol>
          </details>
        )}
        {!ehCliente && <HistoricoEdicoes key={`${f.id}-${versaoHist}`} cliente={cliente.id} competencia={f.competencia} />}
      </div>
    </article>
  );
}

type Exp = TFechamento["explicacao"];

/** Edita o texto do rascunho. Os números continuam os do motor; os citados no texto são conferidos de novo ao salvar. */
function EditorExplicacao({ f, cliente, aoCancelar, aoSalvar }: { f: TFechamento; cliente: Cliente; aoCancelar: () => void; aoSalvar: (f: TFechamento) => void }) {
  const [e, setE] = useState<Exp>(() => structuredClone(f.explicacao));
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);

  async function salvar() {
    setSalvando(true);
    setErro(null);
    try {
      aoSalvar(await api.editarExplicacao(cliente.id, f.competencia, e));
      toast.success("Texto salvo");
    } catch (err) {
      setErro(textoErro(err));
      setSalvando(false);
    }
  }
  const lista = (k: "perguntas_para_o_cliente" | "pendencias", rotulo: string) => (
    <fieldset className="editor-explicacao">
      <legend><strong>{rotulo}</strong></legend>
      {e[k].map((t, i) => (
        <div key={i} className="editor-item"><div className="linha">
          <input value={t} onChange={(ev) => setE({ ...e, [k]: e[k].map((x, j) => (j === i ? ev.target.value : x)) })} />
          <button type="button" className="btn btn-sec btn-sm" onClick={() => setE({ ...e, [k]: e[k].filter((_, j) => j !== i) })}>Remover</button>
        </div></div>
      ))}
      <button type="button" className="btn btn-sec btn-sm" onClick={() => setE({ ...e, [k]: [...e[k], ""] })}>Adicionar</button>
    </fieldset>
  );

  return (
    <section className="rel-secao editor-explicacao nao-imprimir">
      <h3>Editar texto do fechamento</h3>
      <p className="suave">Ajuste a redação antes de revisar. Os números da DRE, do caixa e dos vencidos não mudam; os valores citados no texto passam pela mesma conferência contra o motor. Cada edição fica no histórico.</p>
      <label className="campo"><span>Resumo executivo</span>
        <textarea rows={6} value={e.resumo_executivo} onChange={(ev) => setE({ ...e, resumo_executivo: ev.target.value })} />
      </label>
      <fieldset className="editor-explicacao">
        <legend><strong>Alertas</strong></legend>
        {e.alertas.map((a, i) => (
          <div key={i} className="editor-item">
            <div className="linha">
              <input value={a.titulo} placeholder="Título" onChange={(ev) => setE({ ...e, alertas: e.alertas.map((x, j) => (j === i ? { ...x, titulo: ev.target.value } : x)) })} />
              <select value={a.severidade} onChange={(ev) => setE({ ...e, alertas: e.alertas.map((x, j) => (j === i ? { ...x, severidade: ev.target.value as typeof a.severidade } : x)) })}>
                <option value="alta">Alta</option><option value="media">Média</option><option value="baixa">Baixa</option>
              </select>
              <button type="button" className="btn btn-sec btn-sm" onClick={() => setE({ ...e, alertas: e.alertas.filter((_, j) => j !== i) })}>Remover</button>
            </div>
            <textarea rows={2} value={a.detalhe} placeholder="Detalhe" onChange={(ev) => setE({ ...e, alertas: e.alertas.map((x, j) => (j === i ? { ...x, detalhe: ev.target.value } : x)) })} />
            <input value={a.acao_sugerida} placeholder="Ação sugerida" onChange={(ev) => setE({ ...e, alertas: e.alertas.map((x, j) => (j === i ? { ...x, acao_sugerida: ev.target.value } : x)) })} />
          </div>
        ))}
      </fieldset>
      <fieldset className="editor-explicacao">
        <legend><strong>Destaques</strong></legend>
        {e.destaques.map((d, i) => (
          <div key={i} className="editor-item">
            <div className="linha">
              <input value={d.titulo} onChange={(ev) => setE({ ...e, destaques: e.destaques.map((x, j) => (j === i ? { ...x, titulo: ev.target.value } : x)) })} />
              <button type="button" className="btn btn-sec btn-sm" onClick={() => setE({ ...e, destaques: e.destaques.filter((_, j) => j !== i) })}>Remover</button>
            </div>
            <textarea rows={2} value={d.explicacao} onChange={(ev) => setE({ ...e, destaques: e.destaques.map((x, j) => (j === i ? { ...x, explicacao: ev.target.value } : x)) })} />
          </div>
        ))}
      </fieldset>
      {lista("perguntas_para_o_cliente", "Perguntas para o cliente")}
      {lista("pendencias", "Pendências")}
      {erro && <CaixaErro mensagem={erro} />}
      <div className="acoes-linha">
        <button type="button" className="btn btn-sec" onClick={aoCancelar} disabled={salvando}>Cancelar</button>
        <button type="button" className="btn btn-pri" onClick={salvar} disabled={salvando}>{salvando ? <Spinner rotulo="Salvando…" /> : "Salvar texto"}</button>
      </div>
    </section>
  );
}

function HistoricoEdicoes({ cliente, competencia: comp }: { cliente: number; competencia: string }) {
  const h = useAssincrono(() => api.edicoes(cliente, comp), [cliente, comp]);
  if (!h.dados || h.dados.length === 0) return null;
  // número sem origem é risco: não fica recolhido
  const semOrigem = h.dados.some((ed) => (ed.verificacao?.nao_verificados.length ?? 0) > 0);
  return (
    <details className="recolhe" open={semOrigem}>
      <summary><h3>Histórico de edições do texto</h3> <span className="suave">{h.dados.length}</span></summary>
      <ol className="historico-edicoes">
        {h.dados.map((ed) => (
          <li key={ed.id}>
            <strong>{ed.usuario_nome}</strong> em {dataHora(ed.editado_em)}
            {ed.verificacao && ed.verificacao.nao_verificados.length > 0 && <> · <Badge tom="critico">{qtd(ed.verificacao.nao_verificados.length, "número sem origem", "números sem origem")}</Badge></>}
            {ed.explicacao_antes.resumo_executivo !== ed.explicacao_depois.resumo_executivo && (
              <details><summary className="suave">Resumo executivo alterado</summary>
                <p><del>{ed.explicacao_antes.resumo_executivo}</del></p>
                <p><ins>{ed.explicacao_depois.resumo_executivo}</ins></p>
              </details>
            )}
          </li>
        ))}
      </ol>
    </details>
  );
}

export function Fechamento() {
  const { cliente, selecao, selecionar } = useEstado();
  const id = cliente?.id ?? null;
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const comFila = !ehCliente && !LOCAL;
  const lista = useAssincrono(id !== null ? () => api.fechamentos(id).then((l) => ({ id, l })) : null, [id]);
  const [params, setParams] = useSearchParams();
  const [gerando, setGerando] = useState(false);
  const [erroGerar, setErroGerar] = useState<string | null>(null);
  /** O mês não tem lançamento: a mensagem do servidor, com a opção de confirmar que não houve movimento. */
  const [semDados, setSemDados] = useState<string | null>(null);
  // um só mês na tela: o do endereço; sem ele, o último fechado (o cliente, o último aprovado)
  const fechamentos = lista.dados?.id === id ? lista.dados.l : null;
  const comp = params.get("competencia") ?? (comFila ? competenciaAnterior() : fechamentos?.[0]?.competencia ?? competenciaAnterior());
  const fila = useAssincrono(comFila ? () => api.filaFechamentos(comp) : null, [comFila, comp]);

  useEffect(() => {
    setErroGerar(null);
    setSemDados(null);
  }, [id, comp]);

  if (selecao === "todos") return <PrecisaCliente titulo="Fechamento" />;
  if (!cliente || id === null) return null;

  const atual = fechamentos?.find((f) => f.competencia === comp) ?? null;
  const irPara = (c: string) => setParams({ competencia: c }, { replace: true });

  async function gerar(semMovimento = false) {
    if (id === null) return;
    setGerando(true);
    setErroGerar(null);
    setSemDados(null);
    try {
      const f = await api.gerarFechamento(id, comp, semMovimento);
      lista.definir((d) => (d && d.id === id ? { id, l: [f, ...d.l.filter((x) => x.competencia !== f.competencia)] } : d));
      fila.recarregar();
      toast.success(`Fechamento de ${competencia(f.competencia)} gerado`);
    } catch (e) {
      if (e instanceof ErroApi && e.dados?.sem_lancamento) setSemDados(e.message);
      else setErroGerar(textoErro(e));
    } finally {
      setGerando(false);
    }
  }

  const seletor = ehCliente ? (
    (fechamentos?.length ?? 0) > 1 && (
      <label className="seletor-comp">
        <span>Mês</span>
        <select value={comp} onChange={(e) => irPara(e.target.value)}>
          {fechamentos?.map((f) => <option key={f.id} value={f.competencia}>{competencia(f.competencia)}</option>)}
        </select>
      </label>
    )
  ) : (
    <SeletorCompetencia valor={comp} aoMudar={irPara} />
  );

  const proximo = atual?.status === "revisado" ? fila.dados?.itens.find((i) => i.status !== "revisado" && i.cliente_id !== id) : undefined;
  const conteudo = (
    <div className="fech-conteudo">
      {lista.erro && <CaixaErro mensagem={lista.erro} aoTentar={lista.recarregar} />}
      {erroGerar && <CaixaErro mensagem={erroGerar} />}
      {semDados && (
        <div className="revisao rascunho nao-imprimir" role="alert">
          <Icone nome="alerta" tamanho={16} />
          <div>
            <strong>Mês sem dados.</strong> {semDados}
          </div>
          <div className="acoes-linha">
            <Link to="/fontes" className="btn btn-sec btn-sm">Fontes de dados</Link>
            <button type="button" className="btn btn-sec btn-sm" onClick={() => gerar(true)}>Sem movimento: gerar zerado</button>
          </div>
        </div>
      )}
      {gerando && (
        <div className="aviso-gerando nao-imprimir" role="status">
          <Spinner /> Calculando o mês de {competencia(comp)} e escrevendo a explicação. Leva alguns segundos.
        </div>
      )}
      {!fechamentos && !lista.erro && <Skeleton altura={420} />}
      {atual && (
        <Relatorio
          key={atual.id}
          f={atual}
          cliente={cliente}
          seletor={seletor}
          proximo={proximo && <button type="button" className="btn btn-pri btn-sm nao-imprimir" onClick={() => selecionar(proximo.cliente_id)}>Próximo: {proximo.cliente}</button>}
          gerando={gerando}
          aoGerar={() => gerar()}
          aoAtualizar={(n) => {
            lista.definir((d) => (d && d.id === id ? { id, l: d.l.map((x) => (x.id === n.id || x.competencia === n.competencia ? n : x)) } : d));
            fila.recarregar();
          }}
        />
      )}
      {fechamentos && !atual && (
        <>
          <header className="pagina-cab">
            <div>
              <p className="fech-sobre">Fechamento · {cliente.nome}</p>
              <h1>{maiuscula(competenciaLonga(comp))}</h1>
              {!ehCliente && <p className="suave fech-sub"><Situacao s="sem_fechamento" selo /></p>}
            </div>
            <div className="rel-acoes">{seletor}</div>
          </header>
          {ehCliente ? (
            <Vazio titulo="Este mês ainda não foi revisado" icone="fechamento">
              <p>O seu contador publica aqui cada mês depois de conferir os números.</p>
              {fechamentos[0] && <button type="button" className="btn btn-sec" onClick={() => irPara(fechamentos[0].competencia)}>Ver {competencia(fechamentos[0].competencia)}</button>}
            </Vazio>
          ) : (
            <Vazio titulo="Este mês ainda não foi gerado" icone="fechamento">
              <p>A Ledvia calcula o mês e escreve a explicação. Depois é só conferir e aprovar.</p>
              <button type="button" className="btn btn-pri" onClick={() => gerar()} disabled={gerando}>{gerando ? <Spinner rotulo="Gerando…" /> : "Gerar fechamento"}</button>
            </Vazio>
          )}
        </>
      )}
    </div>
  );
  return (
    <div className="pagina">
      {comFila ? (
        <div className="fech-com-fila">
          <FilaRevisao fila={fila} comp={comp} atual={id} aoAbrir={selecionar} />
          {conteudo}
        </div>
      ) : conteudo}
    </div>
  );
}
