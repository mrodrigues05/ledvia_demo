// Versão com servidor: uma área de envio só. Planilha de qualquer formato
// passa por LEITURA → REVISÃO → GRAVAÇÃO: a IA do servidor entende a
// estrutura e sugere as contas; o motor aplica a leitura a todas as linhas e
// confere a soma ao centavo; o contador revisa empresas, destino e contas e
// só então o pipeline grava (bruto → padronizado → SQL) e gera o fechamento.
// Extrato OFX e notas fiscais (XML ou .zip) têm layout fixo e vão direto para o cliente.
// Leitura e gravação rodam em segundo plano no servidor: a tela acompanha as
// etapas e pode ser fechada; ao voltar, retoma a importação em andamento.

import { useEffect, useMemo, useRef, useState, type DragEvent } from "react";
import { useNavigate } from "react-router-dom";
import { api, textoErro, type ComparacaoImportacao, type DecisaoImportacao, type EtapaImportacao, type Importacao, type PreviaImportacao, type RegistroImportacao } from "../api";
import { useEstado, useIaLigada } from "../estado";
import { competencia, data, moeda, numero, qtd, inteiro } from "../format";
import { ROTULO_GRUPO } from "../grupos";
import { useAcesso } from "./Acesso";
import { Icone } from "./Icone";
import { Badge, CaixaErro, Cartao, Spinner } from "./ui";

const PLANILHAS = [".xlsx", ".xlsm", ".xls", ".xlsb", ".ods", ".csv", ".txt"];
const LAYOUT_FIXO = [".ofx", ".xml", ".zip"];
/** Tamanho de cada pedido ao enviar muitos XML de uma vez (o servidor aceita 60 MB). */
const LOTE_XML = { bytes: 30 * 1024 * 1024, arquivos: 3000 };

/** XML soltos vão juntos, em lotes; os outros arquivos, um por pedido. */
function lotes(arquivos: File[]): File[][] {
  const saida: File[][] = arquivos.filter((a) => extensao(a.name) !== ".xml").map((a) => [a]);
  let atual: File[] = [];
  let bytes = 0;
  for (const a of arquivos.filter((a) => extensao(a.name) === ".xml")) {
    if (atual.length && (bytes + a.size > LOTE_XML.bytes || atual.length >= LOTE_XML.arquivos)) {
      saida.push(atual);
      atual = [];
      bytes = 0;
    }
    atual.push(a);
    bytes += a.size;
  }
  if (atual.length) saida.push(atual);
  return saida;
}

function extensao(nome: string) {
  return nome.includes(".") ? nome.slice(nome.lastIndexOf(".")).toLowerCase() : "";
}

function rotuloPor(por: string) {
  if (por === "ia") return "IA";
  if (por === "regras") return "regras";
  if (por === "aviso") return "aviso";
  if (por === "memoria") return "memória do escritório";
  if (por === "contador") return "contador";
  return "código (motor)";
}

const ORIGEM_CONTA: Record<string, { rotulo: string; tom: "ia" | "info" | "neutro" | "bom" }> = {
  contador: { rotulo: "decisão do contador", tom: "bom" },
  memoria: { rotulo: "já conhecida", tom: "info" },
  ia: { rotulo: "IA", tom: "ia" },
  regras: { rotulo: "palavras-chave", tom: "neutro" },
};

function Etapas({ etapas }: { etapas: EtapaImportacao[] }) {
  return (
    <ol className="imp-etapas">
      {etapas.map((e, i) => (
        <li key={i} className={`imp-etapa ${e.por === "aviso" ? "imp-aviso" : "imp-feito"}`}>
          <span className="imp-icone" aria-hidden="true">{e.por === "aviso" ? "!" : "✓"}</span>
          <div>
            <div className="imp-etapa-cab">
              <strong>{e.etapa}</strong>
              <Badge tom={e.por === "ia" ? "ia" : e.por === "aviso" ? "atencao" : e.por === "memoria" ? "info" : "neutro"} semIcone>
                {rotuloPor(e.por)}
              </Badge>
            </div>
            <p className="suave">{e.detalhe}</p>
          </div>
        </li>
      ))}
    </ol>
  );
}

function Descartes({ descartes }: { descartes: PreviaImportacao["descartes"] }) {
  if (!descartes.length) return null;
  return (
    <details className="avisos">
      <summary>
        <Icone nome="info" tamanho={13} /> {descartes.length} {descartes.length === 1 ? "linha ignorada" : "linhas ignoradas"} (com o motivo)
      </summary>
      <ul>
        {descartes.slice(0, 50).map((d, i) => (
          <li key={i}>
            <strong>{d.local}</strong>: {d.motivo} <span className="suave">({d.conteudo})</span>
          </li>
        ))}
      </ul>
    </details>
  );
}

/** Etapas ao vivo de uma fase em segundo plano. `depois` = mostrar só as etapas depois desta. */
function Andamento({ registro, depois }: { registro: RegistroImportacao; depois?: string }) {
  const i = depois ? registro.etapas.findIndex((e) => e.etapa === depois) : -1;
  const etapas = registro.etapas.slice(i + 1);
  const fase = registro.estado === "lendo" ? `Lendo ${registro.nome}` : "Gravando na base";
  return (
    <div className="imp-andamento" aria-live="polite">
      {etapas.length > 0 && <Etapas etapas={etapas} />}
      <Spinner rotulo={`${fase}… pode sair desta tela, a importação continua no servidor.`} />
      <span className="zona-progresso" aria-hidden="true"><span /></span>
    </div>
  );
}

/** Novas, já estavam e mudaram de valor (com a lista curta, antes → depois). `depois`: já gravado. */
export function Comparacao({ c, depois }: { c: ComparacaoImportacao; depois?: boolean }) {
  return (
    <div className="imp-comparacao">
      <p>
        <strong>{qtd(c.novas, "linha nova", "linhas novas")}</strong>, {numero(c.iguais)} já {c.iguais === 1 ? "estava" : "estavam"} na base
        {", "}
        {c.mudaram === 1 ? "1 mudou de valor" : `${numero(c.mudaram)} mudaram de valor`}
        {c.saem > 0 && `, ${qtd(c.saem, depois ? "saiu" : "sai", depois ? "saíram" : "saem")} (não ${c.saem === 1 ? "está" : "estão"} mais no arquivo)`}
        {c.novas === 0 && c.mudaram === 0 && c.saem === 0 && (depois ? ": nada mudou na base." : ": gravar não muda nada.")}
      </p>
      {c.lista.length > 0 && (
        <ul className="imp-mudancas">
          {c.lista.map((m, i) => (
            <li key={i}>
              {m.descricao} · {data(m.data)}: {moeda(m.antes)} → <strong>{moeda(m.depois)}</strong>
            </li>
          ))}
          {c.mudaram > c.lista.length && <li className="suave">e mais {numero(c.mudaram - c.lista.length)}</li>}
        </ul>
      )}
    </div>
  );
}

// ---------- revisão ----------

type Escolha = { modo: "novo"; nome: string } | { modo: "existente"; id: number } | { modo: "ignorar" };

function Duvidas({ registro, aoResponder }: { registro: RegistroImportacao; aoResponder: (r: RegistroImportacao) => void }) {
  const duvidas = registro.previa?.duvidas ?? [];
  const [escolhas, setEscolhas] = useState<Record<number, number>>({});
  const [enviando, setEnviando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  if (!duvidas.length) return null;
  // só manda o que muda a leitura (a 1ª opção é a que a IA já usou)
  const mudancas = Object.entries(escolhas)
    .filter(([, o]) => o !== 0)
    .map(([d, o]) => ({ duvida: Number(d), opcao: o }));
  async function responder() {
    setEnviando(true);
    setErro(null);
    try {
      aoResponder(await api.responderImportacao(registro.id, mudancas));
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setEnviando(false);
    }
  }
  return (
    <div className="imp-duvidas">
      <h3>
        <Icone nome="info" tamanho={15} /> A IA ficou em dúvida
      </h3>
      <p className="suave">Ela usou a primeira opção. Se for outra, escolha e a planilha é relida; a sua resposta vale para os próximos envios com esta estrutura.</p>
      {duvidas.map((d, i) => (
        <fieldset key={i} className="imp-duvida">
          <legend>
            {d.pergunta}
            {d.aba && <small className="suave"> · aba {d.aba}</small>}
          </legend>
          {d.opcoes.map((o, j) => (
            <label key={j}>
              <input type="radio" name={`duvida-${i}`} checked={(escolhas[i] ?? 0) === j} onChange={() => setEscolhas({ ...escolhas, [i]: j })} />
              {o.rotulo}
              {j === 0 && <small className="suave"> (usada)</small>}
            </label>
          ))}
        </fieldset>
      ))}
      {erro && <CaixaErro mensagem={erro} />}
      {mudancas.length > 0 && (
        <button type="button" className="btn btn-sec btn-sm" disabled={enviando} onClick={() => void responder()}>
          {enviando ? "Relendo…" : "Responder e reler a planilha"}
        </button>
      )}
    </div>
  );
}

function Suspeitas({ suspeitas }: { suspeitas: NonNullable<PreviaImportacao["suspeitas"]> }) {
  if (!suspeitas.length) return null;
  return (
    <div className="imp-suspeitas" role="status">
      <h3>Pontos para conferir</h3>
      <p className="suave">O motor ainda vê sinais de que parte da planilha pode ter sido lida errado. Confira as linhas ignoradas abaixo.</p>
      <ul>
        {suspeitas.map((s, i) => (
          <li key={i}>
            <strong>{s.aba}:</strong> {s.mensagem}
            {s.exemplos.length > 0 && <small className="suave bloco">{s.exemplos[0]}</small>}
          </li>
        ))}
      </ul>
    </div>
  );
}

function Revisao({
  registro,
  restrito,
  aoGravar,
  aoDescartar,
}: {
  registro: RegistroImportacao;
  restrito: boolean;
  aoGravar: (r: RegistroImportacao) => void;
  aoDescartar: () => void;
}) {
  const { clientes } = useEstado();
  const p = registro.previa!;
  const [escolhas, setEscolhas] = useState<Record<string, Escolha>>(() =>
    Object.fromEntries(p.empresas.map((e): [string, Escolha] => [e.nome, e.destino ? { modo: "existente", id: e.destino.cliente_id } : { modo: "novo", nome: e.nome }])),
  );
  const [grupos, setGrupos] = useState<Record<string, string>>({});
  const [fechamento, setFechamento] = useState(true);
  const [soNovas, setSoNovas] = useState(false);
  const [enviandoDecisao, setEnviandoDecisao] = useState(false);
  const [erroLocal, setErroLocal] = useState<string | null>(null);
  const gravando = enviandoDecisao || registro.estado === "gravando";
  const erro = erroLocal ?? (registro.estado === "revisao" ? registro.erro : null);

  const contas = useMemo(() => {
    // as sem grupo primeiro: são as que mudam a DRE e o imposto se passarem
    const semGrupoAntes = (c: (typeof p.contas)[number]) => (c.grupo === "nao_classificado" ? 0 : 1);
    const ordem = [...p.contas].sort((a, b) => semGrupoAntes(a) - semGrupoAntes(b) || Math.abs(b.total) - Math.abs(a.total));
    // "só as novas": o que não veio de decisão anterior do contador nem da memória
    return soNovas ? ordem.filter((c) => c.origem === "ia" || c.origem === "regras" || c.grupo === "nao_classificado") : ordem;
  }, [p.contas, soNovas]);
  const alteradas = Object.entries(grupos).filter(([k, g]) => p.contas.find((c) => c.chave === k)?.grupo !== g);
  const semGrupo = p.contas.filter((c) => (grupos[c.chave] ?? c.grupo) === "nao_classificado").length;
  const gruposDisponiveis = Object.entries(ROTULO_GRUPO).filter(([g]) => g !== "nao_classificado");

  async function gravar() {
    setEnviandoDecisao(true);
    setErroLocal(null);
    const d: DecisaoImportacao = {
      empresas: p.empresas.map((e) => {
        const x = escolhas[e.nome];
        if (x.modo === "ignorar") return { nome: e.nome, ignorar: true };
        if (x.modo === "existente") return { nome: e.nome, cliente_id: x.id };
        return { nome: e.nome, novo_nome: x.nome.trim() || e.nome };
      }),
      contas: alteradas.map(([chave, grupo]) => ({ chave, grupo })),
      fechamento,
    };
    try {
      aoGravar(await api.confirmarImportacao(registro.id, d));
    } catch (e) {
      setErroLocal(textoErro(e));
    } finally {
      setEnviandoDecisao(false);
    }
  }

  async function descartar() {
    try {
      await api.descartarImportacao(registro.id);
    } finally {
      aoDescartar();
    }
  }

  return (
    <div className="imp-resultado">
      <div className="imp-etapa-cab">
        <Badge tom="atencao">Prévia: nada foi gravado ainda</Badge>
        <span className="suave">Confira onde cada empresa entra e o grupo de cada conta. O que você mudar vale também para os próximos envios.</span>
      </div>

      <details className="imp-detalhe">
        <summary>Como a planilha foi lida ({registro.etapas.length} etapas)</summary>
        <Etapas etapas={registro.etapas} />
      </details>

      <Duvidas registro={registro} aoResponder={aoGravar} />
      <Suspeitas suspeitas={p.suspeitas ?? []} />

      {p.observacoes.length > 0 && (
        <div>
          <h3>O que a IA percebeu</h3>
          <ul>
            {p.observacoes.map((o, i) => <li key={i}>{o}</li>)}
          </ul>
        </div>
      )}

      <div>
        <h3>{p.empresas.length === 1 ? "Empresa encontrada" : `${p.empresas.length} empresas encontradas`}</h3>
        <div className="imp-resultados">
          {p.empresas.map((e) => {
            const x = escolhas[e.nome];
            const valor = x.modo === "existente" ? `c:${x.id}` : x.modo;
            return (
              <div key={e.nome} className={`imp-empresa${x.modo === "ignorar" ? " imp-ignorada" : ""}`}>
                <div className="imp-etapa-cab">
                  <strong>{e.nome}</strong>
                  {!e.confere ? <Badge tom="critico">soma não confere</Badge> : (p.suspeitas ?? []).length > 0 ? <Badge tom="atencao">soma confere só no que foi lido: veja o que ficou de fora</Badge> : <Badge tom="bom">soma confere ao centavo</Badge>}
                </div>
                {e.outro_cliente && (
                  <div className="imp-aviso imp-aviso-forte" role="alert">
                    <p>
                      <strong>Esta planilha parece ser de {e.outro_cliente.nome}, não de {e.outro_cliente.aberto}.</strong>
                    </p>
                    <p>
                      O {e.outro_cliente.onde} traz o {e.outro_cliente.pelo} de {e.outro_cliente.nome}. Por isso o destino já vem com {e.outro_cliente.nome}; troque só
                      se tiver certeza.
                    </p>
                  </div>
                )}
                <p className="suave">
                  {qtd(e.lancamentos, "lançamento", "lançamentos")}{e.de && ` · ${e.de === e.ate ? e.de : `${e.de} a ${e.ate}`}`} · entradas {moeda(e.entradas)} · saídas {moeda(e.saidas)}
                  {e.sugestao?.atividade && ` · ${e.sugestao.atividade}`}
                </p>
                {e.destino && x.modo === "existente" && x.id === e.destino.cliente_id && (
                  <>
                    {e.comparacao && <Comparacao c={e.comparacao} />}
                    {(e.meses_aprovados ?? []).length > 0 && (
                      <div className="imp-aviso" role="status">
                        <p>
                          <strong>
                            {e.meses_aprovados!.map(competencia).join(", ")} já {e.meses_aprovados!.length === 1 ? "está aprovado" : "estão aprovados"} em {e.destino.nome}.
                          </strong>
                        </p>
                        <p>
                          Gravar muda os lançamentos, mas o número aprovado (o que o cliente vê) continua o mesmo. Para valer, reabra o mês em Fechamento, gere de novo e
                          aprove outra vez.
                        </p>
                      </div>
                    )}
                  </>
                )}
                {!restrito && (
                  <div className="imp-destino">
                    <label className="campo">
                      <span>Gravar em</span>
                      <select
                        value={valor}
                        onChange={(ev) => {
                          const v = ev.target.value;
                          const nova: Escolha = v === "novo" ? { modo: "novo", nome: e.nome } : v === "ignorar" ? { modo: "ignorar" } : { modo: "existente", id: Number(v.slice(2)) };
                          setEscolhas((s) => ({ ...s, [e.nome]: nova }));
                        }}
                      >
                        <option value="novo">Cliente novo</option>
                        {clientes.length > 0 && (
                          <optgroup label="Cliente existente">
                            {clientes.map((c) => (
                              <option key={c.id} value={`c:${c.id}`}>{c.nome}</option>
                            ))}
                          </optgroup>
                        )}
                        <option value="ignorar">Não gravar esta empresa</option>
                      </select>
                    </label>
                    {x.modo === "novo" && (
                      <label className="campo">
                        <span>Nome do cliente</span>
                        <input value={x.nome} onChange={(ev) => setEscolhas((s) => ({ ...s, [e.nome]: { modo: "novo", nome: ev.target.value } }))} />
                      </label>
                    )}
                    {x.modo === "novo" && (
                      <small className="suave">
                        O cliente criado por aqui entra sem CNPJ e pode entrar sem regime. Depois de gravar, complete em “Editar cadastro”, no
                        topo do cliente.
                      </small>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>

      <div>
        <div className="imp-etapa-cab">
          <h3>Contas ({p.contas.length})</h3>
          <label className="imp-filtro">
            <input type="checkbox" checked={soNovas} onChange={(e) => setSoNovas(e.target.checked)} /> só as novas (IA e palavras-chave)
          </label>
          {semGrupo > 0 && <Badge tom="atencao">{semGrupo} sem grupo</Badge>}
        </div>
        {semGrupo > 0 && (
          <p className="suave">
            Escolha o grupo das contas sem grupo antes de gravar. Sem ele, uma venda fica fora da receita bruta e do imposto estimado.
          </p>
        )}
        <div className="tabela-rolagem imp-contas">
          <table className="tabela tabela-compacta">
            <thead>
              <tr>
                <th>Conta</th>
                <th className="num">Lanç.</th>
                <th className="num">Total</th>
                <th>Grupo da DRE</th>
                <th>Por</th>
              </tr>
            </thead>
            <tbody>
              {contas.map((c) => {
                const g = grupos[c.chave] ?? c.grupo;
                const o = g !== c.grupo ? ORIGEM_CONTA.contador : ORIGEM_CONTA[c.origem];
                return (
                  <tr key={c.chave}>
                    <td>
                      <strong>{c.categoria}</strong>
                      {c.categoria !== c.rotulo && <small className="suave bloco">na planilha: {c.rotulo}</small>}
                      {c.exemplos[0] && c.exemplos[0] !== c.rotulo && <small className="suave bloco">ex.: {c.exemplos.slice(0, 2).join("; ")}</small>}
                    </td>
                    <td className="num">{numero(c.qtd)}</td>
                    <td className="num">{moeda(c.total)}</td>
                    <td>
                      <select aria-label={`Grupo de ${c.categoria}`} value={g} onChange={(e) => setGrupos((s) => ({ ...s, [c.chave]: e.target.value }))}>
                        {g === "nao_classificado" && <option value="nao_classificado">{ROTULO_GRUPO.nao_classificado}</option>}
                        {gruposDisponiveis.map(([id, r]) => (
                          <option key={id} value={id}>{r}</option>
                        ))}
                      </select>
                    </td>
                    <td><Badge tom={o.tom} semIcone>{o.rotulo}</Badge></td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>

      <Descartes descartes={p.descartes} />
      {erro && <CaixaErro mensagem={erro} />}
      {registro.estado === "gravando" && <Andamento registro={registro} depois="prévia pronta" />}

      <div className="acoes-linha">
        <label className="imp-filtro">
          <input type="checkbox" checked={fechamento} onChange={(e) => setFechamento(e.target.checked)} /> gerar o fechamento do último mês
        </label>
        <span className="imp-acoes-dir">
          <button type="button" className="btn btn-sec" onClick={descartar} disabled={gravando}>Descartar</button>
          <button type="button" className="btn btn-pri" onClick={gravar} disabled={gravando}>
            {gravando ? <Spinner rotulo="Gravando em segundo plano…" /> : alteradas.length ? `Gravar com ${qtd(alteradas.length, "ajuste", "ajustes")}` : "Gravar na base"}
          </button>
        </span>
      </div>
    </div>
  );
}

// ---------- resultado ----------

function Resultado({ r }: { r: Importacao }) {
  const { selecionar } = useEstado();
  const navegar = useNavigate();
  function abrir(id: number, para: string) {
    selecionar(id);
    navegar(para);
  }
  return (
    <div className="imp-resultado">
      {r.empresas.map((e) => (
        <div key={e.cliente_id} className="imp-empresa">
          <div className="imp-etapa-cab">
            <strong>{e.nome}</strong>
            {e.cliente_novo ? <Badge tom="info" semIcone>cliente novo</Badge> : <Badge tom="neutro" semIcone>cliente existente</Badge>}
            {e.conferencia.confere ? <Badge tom="bom">soma confere ao centavo</Badge> : <Badge tom="critico">soma não confere</Badge>}
            {e.duplicidades > 0 && <Badge tom="atencao">{e.duplicidades === 1 ? "1 possível duplicidade" : `${inteiro(e.duplicidades)} possíveis duplicidades`}: decida abaixo</Badge>}
          </div>
          <p className="suave">
            {qtd(e.conferencia.linhas, "lançamento", "lançamentos")} · entradas {moeda(e.conferencia.entradas)} · saídas {moeda(e.conferencia.saidas)}
            {!e.comparacao && <> · {qtd(e.ingestao.brutos_novos, "linha nova", "linhas novas")} na base, {numero(e.ingestao.brutos_iguais)} já {e.ingestao.brutos_iguais === 1 ? "existia" : "existiam"}</>}
            {e.fechamento && (e.fechamento.erro ? ` · fechamento de ${e.fechamento.competencia}: ${e.fechamento.erro}` : ` · fechamento de ${e.fechamento.competencia} gerado (${e.fechamento.gerado_por === "regras" ? "texto por regras" : "texto da IA conferido"})`)}
          </p>
          {e.comparacao && <Comparacao c={e.comparacao} depois />}
          <div className="acoes-linha">
            <button type="button" className="btn btn-pri btn-sm" onClick={() => abrir(e.cliente_id, "/resumo")}>Abrir painel</button>
            <button type="button" className="btn btn-sec btn-sm" onClick={() => abrir(e.cliente_id, "/fechamento")}>Fechamento</button>
            <button type="button" className="btn btn-sec btn-sm" onClick={() => abrir(e.cliente_id, "/plano-contas")}>Plano de contas</button>
          </div>
        </div>
      ))}
      {r.ignoradas && r.ignoradas.length > 0 && <p className="suave">Não gravadas, por decisão sua: {r.ignoradas.join(", ")}.</p>}
      <details className="imp-detalhe">
        <summary>Como a planilha foi gravada ({r.etapas.length} etapas)</summary>
        <Etapas etapas={r.etapas} />
      </details>
    </div>
  );
}

// ---------- área de envio ----------

type Envio = { arquivo: string; ok: boolean; msg: string };

// o último estado sobrevive à troca de tela (ex.: boas-vindas → fontes)
let ultimo: RegistroImportacao | null = null;

/** A importação desta tela: a de um cliente não aparece na de outro. A que veio sem cliente (boas-vindas) segue para onde foi gravada. */
function daTela(r: RegistroImportacao | null, clienteId?: number): RegistroImportacao | null {
  if (!r || clienteId === undefined || r.cliente_id === clienteId) return r;
  return r.cliente_id === null && (!r.resultado || r.resultado.empresas.some((e) => e.cliente_id === clienteId)) ? r : null;
}

/** `aoImportar` recebe o resultado da planilha gravada, ou `null` depois de OFX/XML. */
export function ImportarPlanilha({ clienteId, titulo = "Enviar arquivos", aoImportar }: { clienteId?: number; titulo?: string; aoImportar?: (r: Importacao | null) => void }) {
  const { recarregarClientes } = useEstado();
  const { usuario } = useAcesso();
  const restrito = usuario.papel === "cliente";
  const iaLigada = useIaLigada();
  const input = useRef<HTMLInputElement>(null);
  const [arrastando, setArrastando] = useState(false);
  const [enviando, setEnviando] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [registro, setRegistro] = useState<RegistroImportacao | null>(() => daTela(ultimo, clienteId));
  const [envios, setEnvios] = useState<Envio[]>([]);

  function guardar(r: RegistroImportacao | null) {
    ultimo = r;
    setRegistro(r);
  }

  // ao abrir sem nada na memória da tela: retoma a importação em andamento (ex.: depois de recarregar a página)
  useEffect(() => {
    if (daTela(ultimo, clienteId)) return;
    let vivo = true;
    api
      .importacoes()
      .then(async (lista) => {
        const ativa = lista.find((x) => ["lendo", "revisao", "gravando"].includes(x.estado) && (clienteId === undefined || x.cliente_id === clienteId));
        if (ativa && vivo) {
          const r = await api.importacao(ativa.id);
          if (vivo && !daTela(ultimo, clienteId)) guardar(r);
        }
      })
      .catch(() => undefined);
    return () => {
      vivo = false;
    };
  }, [clienteId]);

  // acompanha a fase em segundo plano até terminar
  const andando = registro?.estado === "lendo" || registro?.estado === "gravando";
  useEffect(() => {
    if (!registro || !andando) return;
    const id = registro.id;
    const fase = registro.estado;
    let vivo = true;
    const t = setInterval(async () => {
      try {
        const r = await api.importacao(id);
        if (!vivo) return;
        guardar(r);
        if (fase === "gravando" && r.estado === "concluida") {
          await recarregarClientes();
          if (r.resultado) aoImportar?.(r.resultado);
        }
      } catch {
        /* falha de rede momentânea: tenta no próximo ciclo */
      }
    }, 800);
    return () => {
      vivo = false;
      clearInterval(t);
    };
  }, [registro?.id, registro?.estado, andando]);

  async function enviar(arquivos: FileList | File[]) {
    const lista = Array.from(arquivos);
    if (!lista.length) return;
    setErro(null);
    const planilhas = lista.filter((a) => PLANILHAS.includes(extensao(a.name)));
    const fixos = lista.filter((a) => LAYOUT_FIXO.includes(extensao(a.name)));
    const novos: Envio[] = lista
      .filter((a) => !planilhas.includes(a) && !fixos.includes(a))
      .map((a) => ({ arquivo: a.name, ok: false, msg: `Formato ${extensao(a.name) || "desconhecido"} não suportado.` }));

    // OFX e notas fiscais: layout fixo, vão direto para o cliente
    if (fixos.length && clienteId === undefined) {
      novos.push(...fixos.map((a) => ({ arquivo: a.name, ok: false, msg: "Extrato OFX e notas fiscais entram num cliente: escolha o cliente e envie de novo." })));
    } else if (clienteId !== undefined && fixos.length) {
      for (const lote of lotes(fixos)) {
        const nome = lote.length === 1 ? lote[0].name : `${inteiro(lote.length)} arquivos XML`;
        setEnviando(nome);
        try {
          const ing = await api.enviarArquivo(clienteId, lote);
          const notas = ing.padronizados?.notas_fiscais;
          const total = Object.values(ing.padronizados ?? {}).reduce((s, n) => s + n, 0);
          const lido = notas !== undefined ? qtd(notas, "nota lida", "notas lidas") : `${numero(ing.brutos_novos)} registros novos, ${numero(total)} padronizados${!restrito && extensao(nome) === ".ofx" ? ". O extrato confere os lançamentos; a DRE do mês sai da planilha ou do ERP" : ""}`;
          novos.push({ arquivo: nome, ok: ing.status !== "erro", msg: ing.status === "erro" ? (ing.erro ?? "Falha na leitura.") : [lido, ...ing.avisos.slice(0, 5)].join(". ") + "." });
        } catch (e) {
          novos.push({ arquivo: nome, ok: false, msg: textoErro(e) });
        }
      }
      aoImportar?.(null);
    }

    // planilha: uma por vez, cada uma com a sua revisão
    const [planilha, ...demais] = planilhas;
    novos.push(...demais.map((a) => ({ arquivo: a.name, ok: false, msg: "Envie uma planilha por vez: cada uma tem a sua revisão." })));
    setEnvios(novos);
    if (planilha) {
      setEnviando(planilha.name);
      guardar(null);
      try {
        guardar(await api.previaImportacao(planilha, clienteId));
      } catch (e) {
        setErro(textoErro(e));
      }
    }
    setEnviando(null);
  }

  function soltar(e: DragEvent) {
    e.preventDefault();
    setArrastando(false);
    void enviar(e.dataTransfer.files);
  }

  function gravando(r: RegistroImportacao) {
    guardar(r); // estado "gravando": o acompanhamento acima avisa quando terminar
  }

  const aceitos = [...PLANILHAS, ...(clienteId !== undefined ? LAYOUT_FIXO : [])].join(",");

  return (
    <Cartao titulo={titulo}>
      {restrito ? <p className="suave">Mande do jeito que está: planilha, extrato do banco (OFX) ou notas (XML ou .zip). O seu escritório confere antes de usar.</p> : <p className="suave">
        Planilha de qualquer formato: livro caixa, extrato, contas a pagar e receber, DRE mês a mês, várias empresas no mesmo arquivo. {iaLigada ? "A IA entende onde está cada informação e sugere as contas" : "A leitura por regras acha onde está cada informação pelo nome das colunas e sugere as contas"}; o motor aplica a leitura a todas as linhas, confere a soma ao centavo e faz todas as contas. Você revisa
        antes de gravar.{clienteId !== undefined && " Extrato OFX e notas fiscais (XML soltos ou .zip) também entram por aqui, direto no cliente."}
      </p>}
      <div
        className={`zona-drop${arrastando ? " arrastando" : ""}${enviando ? " ocupada" : ""}`}
        role="button"
        tabIndex={0}
        onClick={() => !enviando && input.current?.click()}
        onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && !enviando && input.current?.click()}
        onDragOver={(e) => {
          e.preventDefault();
          setArrastando(true);
        }}
        onDragLeave={() => setArrastando(false)}
        onDrop={soltar}
        aria-label="Enviar arquivos"
      >
        {enviando ? (
          <>
            <Spinner rotulo={(enviando.endsWith("arquivos XML") || LAYOUT_FIXO.includes(extensao(enviando))) ? `Processando ${enviando}…` : `Enviando ${enviando}…`} />
            <span className="zona-progresso" aria-hidden="true"><span /></span>
          </>
        ) : (
          <>
            <span className="zona-icone"><Icone nome="upload" tamanho={24} /></span>
            <strong>{arrastando ? "Solte para enviar" : "Arraste o arquivo aqui ou clique para escolher"}</strong>
            <small className="suave">xlsx, xls, ods, csv{clienteId !== undefined && ", ofx, xml"}</small>
          </>
        )}
        <input
          ref={input}
          type="file"
          hidden
          multiple={clienteId !== undefined}
          accept={aceitos}
          onChange={(e) => {
            if (e.target.files) void enviar(e.target.files);
            e.target.value = "";
          }}
        />
      </div>
      {erro && <CaixaErro mensagem={erro} />}
      {envios.length > 0 && (
        <ul className="resultados-envio">
          {envios.map((r, i) => (
            <li key={i}>
              {r.ok ? <Badge tom="bom">Enviado</Badge> : <Badge tom="critico">Falhou</Badge>} <strong>{r.arquivo}</strong> — {r.msg}
            </li>
          ))}
        </ul>
      )}
      {registro?.estado === "erro" && (
        <div className="imp-resultado">
          <Etapas etapas={registro.etapas} />
          <CaixaErro mensagem={registro.erro ?? "Não foi possível ler a planilha."} />
        </div>
      )}
      {registro?.estado === "lendo" && <Andamento registro={registro} />}
      {(registro?.estado === "revisao" || registro?.estado === "gravando") && registro.previa && (
        <Revisao key={registro.id} registro={registro} restrito={restrito} aoGravar={gravando} aoDescartar={() => guardar(null)} />
      )}
      {registro?.estado === "concluida" && registro.resultado && <Resultado r={registro.resultado} />}
    </Cartao>
  );
}
