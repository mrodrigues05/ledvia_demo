import { useRef, useState, type DragEvent } from "react";
import { Link } from "react-router-dom";
import { toast } from "sonner";
import {
  ErroApi,
  api,
  textoErro,
  type CampoCarteira,
  type CarteiraDesfeita,
  type CarteiraImportada,
  type ExistentesCarteira,
  type LinhaCarteiraImportada,
  type MapeamentoCarteira,
  type PedidoCarteira,
  type PreviaCarteira,
  type RegimeChave,
} from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { dataHora, qtd } from "../format";
import { Badge, CaixaErro, Cartao, Spinner } from "../components/ui";
import { Icone } from "../components/Icone";
import { PendenciasCadastro } from "../components/PendenciasCadastro";
import { GRUPOS, ROTULO_REGIME, doGrupo, trocarColuna, trocarRegime, type Grupo } from "../carteiraImportar";

const ACEITOS = ".csv,.txt,.xlsx,.xls,.ods";
/** Arquivos fictícios em `public/exemplos`, que imitam exportações comuns (não são o layout oficial de nenhum sistema). */
const EXEMPLOS = [
  { arquivo: "carteira-estilo-dominio.csv", rotulo: "No estilo do Domínio", nota: "CSV com ponto e vírgula, título e total" },
  { arquivo: "carteira-generica.csv", rotulo: "Genérico", nota: "como Questor, Alterdata ou Contmatic costumam exportar" },
  { arquivo: "carteira-escritorio.xlsx", rotulo: "Planilha do escritório", nota: "Excel com anexo, fator R e folha" },
];
/** Linhas que a tabela da prévia mostra antes de pedir "mostrar todas". */
const NA_TELA = 150;

function Passos({ atual }: { atual: 1 | 2 | 3 }) {
  return (
    <ol className="l9-passos" aria-label="Passos">
      {["Enviar", "Conferir", "Importar"].map((nome, i) => (
        <li key={nome} className={i + 1 === atual ? "atual" : i + 1 < atual ? "feito" : ""} aria-current={i + 1 === atual ? "step" : undefined}>
          <span className="l9-passo-num">{i + 1 < atual ? <Icone nome="ok" tamanho={13} /> : i + 1}</span>
          {nome}
        </li>
      ))}
    </ol>
  );
}

/** Passo 1: o arquivo, os exemplos e as importações anteriores (com desfazer). */
function Enviar({ lendo, aoEscolher, aoDesfeito }: { lendo: string | null; aoEscolher: (f: File) => void; aoDesfeito: () => void }) {
  const input = useRef<HTMLInputElement>(null);
  const [arrastando, setArrastando] = useState(false);
  const anteriores = useAssincrono(() => api.importacoesCarteira(), []);

  async function exemplo(arquivo: string) {
    try {
      const r = await fetch(`${import.meta.env.BASE_URL}exemplos/${arquivo}`);
      if (!r.ok) throw new Error(String(r.status));
      aoEscolher(new File([await r.blob()], arquivo));
    } catch {
      toast.error("Não consegui baixar o exemplo agora; tente de novo.");
    }
  }

  function soltar(e: DragEvent) {
    e.preventDefault();
    setArrastando(false);
    const f = e.dataTransfer.files[0];
    if (f) aoEscolher(f);
  }

  return (
    <>
      <Cartao titulo="Envie a lista de clientes">
        <p className="suave">
          A lista que o sistema anterior exporta (Domínio, Questor, Alterdata, Contmatic) ou a planilha do escritório, em Excel ou CSV. Cada coluna é
          lida pelo título (Razão Social, CNPJ/CPF, Regime, CNAE, Município/UF, Data de abertura…) e você confere antes de gravar. Nada entra antes do
          passo 3.
        </p>
        <div
          className={`zona-drop${arrastando ? " arrastando" : ""}${lendo ? " ocupada" : ""}`}
          role="button"
          tabIndex={0}
          onClick={() => !lendo && input.current?.click()}
          onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && !lendo && input.current?.click()}
          onDragOver={(e) => {
            e.preventDefault();
            setArrastando(true);
          }}
          onDragLeave={() => setArrastando(false)}
          onDrop={soltar}
          aria-label="Enviar a lista de clientes"
        >
          {lendo ? (
            <Spinner rotulo={`Lendo ${lendo}…`} />
          ) : (
            <>
              <span className="zona-icone"><Icone nome="upload" tamanho={24} /></span>
              <strong>{arrastando ? "Solte para ler" : "Arraste o arquivo aqui ou clique para escolher"}</strong>
              <small className="suave">xlsx, xls, ods ou csv</small>
            </>
          )}
          <input
            ref={input}
            type="file"
            hidden
            accept={ACEITOS}
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) aoEscolher(f);
              e.target.value = "";
            }}
          />
        </div>
        <div className="l9-exemplos">
          <span className="suave">Sem o arquivo à mão? Experimente um exemplo fictício:</span>
          <ul>
            {EXEMPLOS.map((x) => (
              <li key={x.arquivo}>
                <button type="button" className="link" disabled={!!lendo} onClick={() => void exemplo(x.arquivo)}>{x.rotulo}</button>
                <small className="suave"> · {x.nota} · <a className="link" href={`${import.meta.env.BASE_URL}exemplos/${x.arquivo}`} download>baixar</a></small>
              </li>
            ))}
          </ul>
        </div>
      </Cartao>
      {anteriores.dados && anteriores.dados.length > 0 && (
        <Cartao titulo="Importações anteriores">
          <ul className="l9-anteriores">
            {anteriores.dados.map((i) => (
              <li key={i.id}>
                <div>
                  <strong>{i.arquivo}</strong>
                  <small className="suave bloco">
                    {dataHora(i.criada_em)}{i.por && ` · ${i.por}`} · {qtd(i.criados, "novo", "novos")}, {qtd(i.atualizados, "atualizado", "atualizados")}
                  </small>
                </div>
                {i.desfeita_em ? <Badge tom="neutro">Desfeita</Badge> : <Desfazer id={i.id} aoDesfazer={() => { anteriores.recarregar(); aoDesfeito(); }} />}
              </li>
            ))}
          </ul>
        </Cartao>
      )}
    </>
  );
}

/** Desfazer em dois cliques, com o que aconteceu. */
function Desfazer({ id, aoDesfazer }: { id: number; aoDesfazer: (d: CarteiraDesfeita) => void }) {
  const [confirmar, setConfirmar] = useState(false);
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  async function desfazer() {
    setOcupado(true);
    setErro(null);
    try {
      const d = await api.desfazerCarteira(id);
      const ficou = d.mantidos.length ? ` ${qtd(d.mantidos.length, "cliente ficou", "clientes ficaram")}: ${d.mantidos.map((m) => `${m.nome} (${m.motivo})`).join("; ")}.` : "";
      toast.success(`Importação desfeita: ${qtd(d.apagados, "cliente apagado", "clientes apagados")}, ${qtd(d.restaurados, "voltou ao que era", "voltaram ao que eram")}.${ficou}`, { duration: 9000 });
      aoDesfazer(d);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
      setConfirmar(false);
    }
  }
  return (
    <div className="l9-desfazer">
      {confirmar ? (
        <>
          <span className="suave">Apaga os clientes criados (menos os que já têm trabalho) e volta o que foi atualizado.</span>
          <button type="button" className="btn btn-sec btn-sm" onClick={() => setConfirmar(false)} disabled={ocupado}>Cancelar</button>
          <button type="button" className="btn btn-pri btn-sm" onClick={() => void desfazer()} disabled={ocupado}>{ocupado ? <Spinner rotulo="Desfazendo…" /> : "Confirmar"}</button>
        </>
      ) : (
        <button type="button" className="btn btn-sec btn-sm" onClick={() => setConfirmar(true)}>Desfazer</button>
      )}
      {erro && <CaixaErro mensagem={erro} />}
    </div>
  );
}

function Detalhe({ l }: { l: LinhaCarteiraImportada }) {
  const itens = [
    ...l.erros.map((t) => ({ t, c: "texto-erro" })),
    // "fica como está": o que mudaria com "Atualizar com o arquivo"
    ...l.mudancas.map((t) => (l.acao === "pular" ? { t: `Diferente no arquivo: ${t}`, c: "suave" } : { t, c: "" })),
    ...l.avisos.map((t) => ({ t, c: "suave" })),
    ...(l.falta.length && l.acao !== "erro" ? [{ t: `Falta: ${l.falta.join(", ")}`, c: "suave" }] : []),
  ];
  if (itens.length === 0) return <span className="suave">—</span>;
  return (
    <ul className="l9-detalhe">
      {itens.map((x, i) => <li key={i} className={x.c}>{x.t}</li>)}
    </ul>
  );
}

const ACAO: Record<LinhaCarteiraImportada["acao"], { rotulo: string; tom: "bom" | "info" | "neutro" | "critico" }> = {
  novo: { rotulo: "Entra", tom: "bom" },
  atualizar: { rotulo: "Atualiza", tom: "info" },
  igual: { rotulo: "Igual", tom: "neutro" },
  pular: { rotulo: "Fica como está", tom: "neutro" },
  erro: { rotulo: "Erro", tom: "critico" },
  ignorar: { rotulo: "Ignorada", tom: "neutro" },
};

/** Passo 2: as colunas, os nomes de regime, quem já existe e cada linha. */
function Conferir({ p, ocupado, aoMudar, aoImportar, aoVoltar }: {
  p: PreviaCarteira;
  ocupado: boolean;
  aoMudar: (pedido: PedidoCarteira) => void;
  aoImportar: () => void;
  aoVoltar: () => void;
}) {
  const [grupo, setGrupo] = useState<Grupo>(p.totais.erros > 0 ? "erro" : "novo");
  const [todas, setTodas] = useState(false);
  const t = p.totais;
  const existem = t.atualizar + t.iguais + t.pular;
  const contagem: Record<Grupo, number> = { novo: t.novos, existe: existem, erro: t.erros, ignorar: t.ignoradas };
  const linhas = doGrupo(p.linhas, grupo);
  const mudar = (m: MapeamentoCarteira, existentes: ExistentesCarteira = p.existentes) => aoMudar({ mapeamento: m, existentes });
  const usadas = new Set(Object.keys(p.mapeamento.colunas));
  const gravar = t.novos + t.atualizar;
  const kpis = [
    { rotulo: "Entram", v: t.novos, nota: "clientes novos", tom: "bom" },
    { rotulo: "Já existem", v: existem, nota: t.atualizar ? `${t.atualizar} para atualizar` : "mesmo CNPJ ou nome", tom: "info" },
    { rotulo: "Com erro", v: t.erros, nota: "não entram", tom: "critico" },
    { rotulo: "Ignoradas", v: t.ignoradas, nota: "baixadas, títulos e totais", tom: "neutro" },
  ];

  return (
    <div className="l9-conferir" aria-busy={ocupado}>
      <div className="l9-totais">
        {kpis.map((k) => (
          <div key={k.rotulo} className={`kpi tom-${k.tom}`}>
            <span className="kpi-rotulo">{k.rotulo}</span>
            <strong className="kpi-valor">{k.v}</strong>
            <span className="kpi-nota">{k.nota}</span>
          </div>
        ))}
      </div>
      <p className="suave l9-origem">
        {p.arquivo} · aba {p.aba} · títulos na linha {p.linha_cabecalho} · {qtd(t.linhas, "linha", "linhas")}.{" "}
        {p.lembrada ? `Estrutura já conferida antes (em ${p.lembrada.exemplo ?? "outro arquivo"}): as colunas vieram como ficaram da última vez.` : "As colunas foram lidas pelo título; confira abaixo."}
      </p>
      {p.avisos.map((a) => <p key={a} className="l9-aviso">{a}</p>)}

      <Cartao titulo="Colunas do arquivo">
        <div className="tabela-rolagem">
          <table className="tabela tabela-compacta l9-colunas">
            <thead>
              <tr>
                <th>Coluna no arquivo</th>
                <th>Exemplos</th>
                <th>Vai para</th>
              </tr>
            </thead>
            <tbody>
              {p.colunas.map((c) => (
                <tr key={c.indice}>
                  <td>{c.titulo || <span className="suave">(sem título)</span>}</td>
                  <td className="suave l9-exemplos-col">{c.exemplos.join(" · ") || "—"}</td>
                  <td>
                    <select
                      className="l9-select"
                      aria-label={`Campo da coluna ${c.titulo || c.indice + 1}`}
                      value={c.campo ?? ""}
                      disabled={ocupado}
                      onChange={(e) => mudar(trocarColuna(p.mapeamento, c.indice, e.target.value as CampoCarteira | ""))}
                    >
                      <option value="">Não usar</option>
                      {p.campos.map((x) => (
                        <option key={x.campo} value={x.campo}>{x.rotulo}{usadas.has(x.campo) && x.campo !== c.campo ? " (em outra coluna)" : ""}</option>
                      ))}
                    </select>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Cartao>

      {p.regimes.length > 0 && (
        <Cartao titulo="Nomes de regime">
          <p className="suave">Como o arquivo chama cada regime. O que não deu para saber pelo nome, você escolhe; a escolha fica lembrada para o próximo arquivo igual.</p>
          <div className="tabela-rolagem">
            <table className="tabela tabela-compacta">
              <thead>
                <tr>
                  <th>No arquivo</th>
                  <th className="num">Linhas</th>
                  <th>Na Ledvia</th>
                </tr>
              </thead>
              <tbody>
                {p.regimes.map((r) => (
                  <tr key={r.chave}>
                    <td>{r.valor}{r.origem === "desconhecido" && <> <Badge tom="critico">Escolha</Badge></>}</td>
                    <td className="num">{r.linhas}</td>
                    <td>
                      <select
                        className="l9-select"
                        aria-label={`Regime de "${r.valor}"`}
                        disabled={ocupado}
                        value={r.origem === "desconhecido" ? "?" : r.origem === "escolhido" ? (r.regime ?? "") : `lido:${r.regime}`}
                        onChange={(e) => {
                          const v = e.target.value;
                          mudar(trocarRegime(p.mapeamento, r.chave, v.startsWith("lido:") ? null : (v as RegimeChave | "")));
                        }}
                      >
                        {r.origem === "desconhecido" && <option value="?" disabled>Escolha o regime</option>}
                        {r.origem === "lido" && <option value={`lido:${r.regime}`}>{ROTULO_REGIME[r.regime as RegimeChave]} (lido pelo nome)</option>}
                        {(Object.keys(ROTULO_REGIME) as RegimeChave[]).map((k) => <option key={k} value={k}>{ROTULO_REGIME[k]}</option>)}
                        <option value="">Deixar sem regime (vira pendência)</option>
                      </select>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Cartao>
      )}

      {existem > 0 && (
        <Cartao titulo="Quem já está na carteira">
          <p className="suave">Mesmo CNPJ (ou, sem CNPJ, o mesmo nome). Atualizar grava o que vem no arquivo; campo em branco no arquivo não apaga nada.</p>
          <div className="segmentado" role="group" aria-label="Quem já existe">
            {(["pular", "atualizar"] as const).map((x) => (
              <button key={x} type="button" className={p.existentes === x ? "ativo" : ""} aria-pressed={p.existentes === x} disabled={ocupado} onClick={() => mudar(p.mapeamento, x)}>
                {x === "pular" ? "Deixar como está" : "Atualizar com o arquivo"}
              </button>
            ))}
          </div>
        </Cartao>
      )}

      <Cartao titulo="Linha a linha">
        <div className="segmentado l9-grupos" role="tablist" aria-label="Linhas">
          {GRUPOS.map((g) => (
            <button key={g.grupo} type="button" role="tab" aria-selected={grupo === g.grupo} className={grupo === g.grupo ? "ativo" : ""} onClick={() => { setGrupo(g.grupo); setTodas(false); }}>
              {g.rotulo} ({contagem[g.grupo]})
            </button>
          ))}
        </div>
        {linhas.length === 0 ? (
          <p className="suave">Nenhuma linha aqui.</p>
        ) : (
          <div className="tabela-rolagem">
            <table className="tabela tabela-compacta l9-linhas">
              <thead>
                <tr>
                  <th className="num">Linha</th>
                  <th>Cliente</th>
                  <th>CNPJ/CPF</th>
                  <th>Regime</th>
                  <th>O que acontece</th>
                </tr>
              </thead>
              <tbody>
                {(todas ? linhas : linhas.slice(0, NA_TELA)).map((l) => (
                  <tr key={l.linha}>
                    <td className="num">{l.linha}</td>
                    <td>{l.nome || <span className="suave">(sem nome)</span>}<span className="bloco"><Badge tom={ACAO[l.acao].tom} semIcone>{ACAO[l.acao].rotulo}</Badge></span></td>
                    <td className="l9-doc">{l.documento ?? "—"}</td>
                    <td>{l.regime ? ROTULO_REGIME[l.regime] : "—"}</td>
                    <td><Detalhe l={l} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        {!todas && linhas.length > NA_TELA && (
          <button type="button" className="btn btn-sec btn-sm" onClick={() => setTodas(true)}>Mostrar todas ({linhas.length})</button>
        )}
      </Cartao>

      {p.pendencias.length > 0 && (
        <p className="l9-aviso">
          Depois de importar, fica faltando no cadastro: {p.pendencias.map((x) => `${x.item} (${qtd(x.clientes, "cliente", "clientes")})`).join(", ")}. A lista sai no passo 3.
        </p>
      )}

      <div className="acoes-linha l9-rodape">
        <button type="button" className="btn btn-sec" onClick={aoVoltar} disabled={ocupado}>Outro arquivo</button>
        <button type="button" className="btn btn-pri" onClick={aoImportar} disabled={ocupado || gravar === 0}>
          {ocupado ? <Spinner rotulo="Um momento…" /> : gravar === 0 ? "Nada para importar" : `Importar ${qtd(t.novos, "cliente novo", "clientes novos")}${t.atualizar ? ` e atualizar ${t.atualizar}` : ""}`}
        </button>
      </div>
    </div>
  );
}

/** Passo 3: o que entrou, o cadastro a completar e o desfazer. */
function Resultado({ r, aoDesfeito, aoRecomecar }: { r: CarteiraImportada; aoDesfeito: () => void; aoRecomecar: () => void }) {
  const [desfeita, setDesfeita] = useState<CarteiraDesfeita | null>(null);
  return (
    <>
      <Cartao titulo={desfeita ? "Importação desfeita" : "Carteira importada"}>
        {desfeita ? (
          <p>
            {qtd(desfeita.apagados, "cliente apagado", "clientes apagados")}; {qtd(desfeita.restaurados, "cliente voltou", "clientes voltaram")} ao que era.
            {desfeita.mantidos.length > 0 && ` Ficaram: ${desfeita.mantidos.map((m) => `${m.nome} (${m.motivo})`).join("; ")}.`}
          </p>
        ) : (
          <>
            <p className="l9-feito">
              <Icone nome="conferido" tamanho={18} />
              {qtd(r.criados, "cliente novo", "clientes novos")}
              {r.atualizados > 0 && `, ${qtd(r.atualizados, "atualizado", "atualizados")}`}
              {r.mantidos > 0 && `; ${qtd(r.mantidos, "já existia e ficou", "já existiam e ficaram")} como estava`}.
              {r.erros > 0 && ` ${qtd(r.erros, "linha com erro ficou", "linhas com erro ficaram")} de fora: corrija no arquivo e envie de novo (quem já entrou aparece como "já existe").`}
            </p>
            <p className="suave">Tudo numa transação só. Errou de arquivo? Desfaça aqui ou, depois, em Importar carteira.</p>
          </>
        )}
        <div className="acoes-linha">
          <Link to="/carteira" className="btn btn-pri">Ir para a Carteira</Link>
          <button type="button" className="btn btn-sec" onClick={aoRecomecar}>Importar outro arquivo</button>
          {!desfeita && <Desfazer id={r.importacao_id} aoDesfazer={(d) => { setDesfeita(d); aoDesfeito(); }} />}
        </div>
      </Cartao>
      {!desfeita && (
        <Cartao titulo="Cadastro a completar">
          <PendenciasCadastro lista={r.pendencias} />
        </Cartao>
      )}
    </>
  );
}

/** Migração da carteira: enviar, conferir e importar a lista de clientes do sistema anterior. */
export function ImportarCarteira() {
  const { recarregarClientes } = useEstado();
  const [arquivo, setArquivo] = useState<File | null>(null);
  const [previa, setPrevia] = useState<PreviaCarteira | null>(null);
  const [resultado, setResultado] = useState<CarteiraImportada | null>(null);
  const [lendo, setLendo] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const passo = resultado ? 3 : previa ? 2 : 1;

  async function ler(f: File, pedido: PedidoCarteira) {
    setLendo(f.name);
    setErro(null);
    try {
      setPrevia(await api.previaCarteira(f, pedido));
      setArquivo(f);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setLendo(null);
    }
  }

  async function importar() {
    if (!arquivo || !previa) return;
    setLendo(arquivo.name);
    setErro(null);
    const pedido = { mapeamento: previa.mapeamento, existentes: previa.existentes };
    try {
      const r = await api.importarCarteira(arquivo, pedido, { novos: previa.totais.novos, atualizar: previa.totais.atualizar });
      setResultado(r);
      toast.success(`${qtd(r.criados, "cliente importado", "clientes importados")}`);
      void recarregarClientes();
    } catch (e) {
      // a carteira mudou desde a prévia: mostra a prévia de agora
      if (e instanceof ErroApi && e.status === 409) {
        toast.warning(textoErro(e));
        await ler(arquivo, pedido);
      } else {
        setErro(textoErro(e));
      }
    } finally {
      setLendo(null);
    }
  }

  function recomecar() {
    setArquivo(null);
    setPrevia(null);
    setResultado(null);
    setErro(null);
  }

  return (
    <div className="pagina l9-pagina">
      <header className="pagina-cab">
        <div>
          <p className="carteira-sobre"><Link to="/carteira" className="link">Carteira</Link> · Migração</p>
          <h1>Importar carteira</h1>
        </div>
      </header>
      <Passos atual={passo} />
      {erro && <CaixaErro mensagem={erro} />}
      {passo === 1 && <Enviar lendo={lendo} aoEscolher={(f) => void ler(f, { existentes: "pular" })} aoDesfeito={() => void recarregarClientes()} />}
      {passo === 2 && previa && arquivo && (
        <Conferir key={previa.impressao} p={previa} ocupado={lendo !== null} aoMudar={(pedido) => void ler(arquivo, pedido)} aoImportar={() => void importar()} aoVoltar={recomecar} />
      )}
      {passo === 3 && resultado && <Resultado r={resultado} aoDesfeito={() => void recarregarClientes()} aoRecomecar={recomecar} />}
    </div>
  );
}
