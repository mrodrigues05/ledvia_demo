// Fontes de dados na versão do navegador: arraste a planilha do cliente, do
// jeito que ela estiver, e a Ledvia monta tudo (painel, fechamento, FP&A,
// impostos, cenários). Cada etapa diz quem fez: o código (motor) ou a IA.

import { useEffect, useRef, useState, type DragEvent } from "react";
import { useNavigate } from "react-router-dom";
import { useEstado, useIaLigada } from "../estado";
import { Badge, Cartao, CaixaErro, Spinner } from "../components/ui";
import { Icone } from "../components/Icone";
import { moeda, inteiro, qtd } from "../format";
import { apagarTudo, aoMudar, avisoDeArmazenamento, empresas, remover, type EmpresaLocal } from "../local/base";
import { estadoIa, obterIa } from "../local/ia";
import { descreverMapeamento, importar, type Etapa, type ResultadoImportacao } from "../local/importar";

const ACEITOS = ".xlsx,.xlsm,.xls,.xlsb,.ods,.csv,.txt";
const ROTULO: Record<string, string> = {
  receita_bruta: "Receita bruta",
  deducoes: "Deduções",
  custos: "Custos",
  despesas_operacionais: "Despesas operacionais",
  receitas_financeiras: "Receitas financeiras",
  despesas_financeiras: "Despesas financeiras",
  impostos_sobre_lucro: "IRPJ e CSLL",
  outras_receitas: "Outras receitas",
  outras_despesas: "Outras despesas",
  nao_operacional: "Não operacional",
  nao_classificado: "Não classificado",
};

function useBase(): EmpresaLocal[] {
  const [, setV] = useState(0);
  useEffect(() => aoMudar(() => setV((v) => v + 1)), []);
  return empresas();
}

function EstadoIa() {
  const [e, setE] = useState(estadoIa());
  useEffect(() => {
    void obterIa().then(() => setE(estadoIa()));
  }, []);
  if (e === "carregando") return <span className="suave">Conectando à IA…</span>;
  if (e === "pronta")
    return (
      <span className="imp-ia">
        <span className="ponto ponto-ok" aria-hidden="true" /> IA: o Claude da sua conta lê a planilha e escreve os textos. As contas são do motor.
      </span>
    );
  return (
    <span className="imp-ia">
      <span className="ponto ponto-aviso" aria-hidden="true" />
      {e === "recusada" ? "Você não autorizou o Claude nesta página" : "IA indisponível nesta visualização"}: a leitura e os textos usam regras. Os números são os mesmos.
    </span>
  );
}

function ListaEtapas({ etapas }: { etapas: Etapa[] }) {
  return (
    <ol className="imp-etapas">
      {etapas.map((e) => (
        <li key={e.id} className={`imp-etapa imp-${e.estado}`}>
          <span className="imp-icone" aria-hidden="true">
            {e.estado === "fazendo" ? <span className="spinner spinner-mini" /> : e.estado === "feito" ? "✓" : e.estado === "aviso" ? "!" : "✗"}
          </span>
          <div>
            <div className="imp-etapa-cab">
              <strong>{e.titulo}</strong>
              <Badge tom={e.quem === "código" ? "neutro" : "ia"} semIcone>
                {e.quem === "código" ? "código (motor)" : e.quem}
              </Badge>
            </div>
            {e.detalhe && <p className="suave">{e.detalhe}</p>}
          </div>
        </li>
      ))}
    </ol>
  );
}

function Resultado({ r, aoAbrir }: { r: ResultadoImportacao; aoAbrir: (id: number, para: string) => void }) {
  return (
    <Cartao titulo={`Pronto: ${r.empresas.length === 1 ? "1 empresa" : `${r.empresas.length} empresas`} a partir de ${r.arquivo}`}>
      <div className="imp-resultados">
        {r.empresas.map((e) => (
          <div key={e.id} className="imp-empresa">
            <div className="imp-empresa-cab">
              <strong>{e.nome}</strong>
              {!e.nova && <Badge tom="info" semIcone>atualizada</Badge>}
            </div>
            <ul className="imp-fatos">
              <li>
                {qtd(e.conferencia.linhas, "lançamento", "lançamentos")} · entradas {moeda(e.conferencia.entradas)} · saídas {moeda(e.conferencia.saidas)}
              </li>
              <li>
                {e.conferencia.confere ? (
                  <Badge tom="bom">soma lida = soma no livro</Badge>
                ) : (
                  <Badge tom="critico">soma não confere</Badge>
                )}
              </li>
              <li>
                Fechamento {e.competencia ?? "—"}:{" "}
                {e.fechamento === "ia" ? "texto da IA, números conferidos pelo motor" : e.fechamento === "regras" ? "texto por regras" : "não gerado"}
              </li>
              {e.aviso && <li className="suave">{e.aviso}</li>}
            </ul>
            <div className="imp-acoes">
              <button type="button" className="btn btn-pri btn-sm" onClick={() => aoAbrir(e.id, "/resumo")}>Abrir painel</button>
              <button type="button" className="btn btn-sec btn-sm" onClick={() => aoAbrir(e.id, "/fechamento")}>Fechamento</button>
              <button type="button" className="btn btn-sec btn-sm" onClick={() => aoAbrir(e.id, "/fpa")}>Planejamento</button>
              <button type="button" className="btn btn-sec btn-sm" onClick={() => aoAbrir(e.id, "/cenarios")}>Impostos e cenários</button>
              <button type="button" className="btn btn-sec btn-sm" onClick={() => aoAbrir(e.id, "/assistente")}>Perguntar</button>
            </div>
          </div>
        ))}
      </div>
      {r.observacoes.length > 0 && (
        <div className="imp-obs">
          <strong>O que a IA percebeu na planilha</strong>
          <ul>
            {r.observacoes.map((o, i) => <li key={i}>{o}</li>)}
          </ul>
        </div>
      )}
      {r.descartes.length > 0 && (
        <details className="imp-descartes">
          <summary>{r.descartes.length === 1 ? "1 linha deixada" : `${inteiro(r.descartes.length)} linhas deixadas`} de fora: totais, saldos e linhas sem valor. Conferir</summary>
          <table className="tabela">
            <thead><tr><th>onde</th><th>motivo</th><th>conteúdo</th></tr></thead>
            <tbody>
              {r.descartes.slice(0, 200).map((d, i) => (
                <tr key={i}><td>{d.local}</td><td>{d.motivo}</td><td className="suave">{d.conteudo}</td></tr>
              ))}
            </tbody>
          </table>
        </details>
      )}
    </Cartao>
  );
}

function Leituras({ e, aoAbrir }: { e: EmpresaLocal; aoAbrir: (id: number, para: string) => void }) {
  const [confirmar, setConfirmar] = useState(false);
  return (
    <div className="imp-leitura">
      <div className="imp-empresa-cab">
        <strong>{e.nome}</strong>
        <span className="suave">{qtd(e.livro.lancamentos.length, "lançamento", "lançamentos")}{e.atividade ? ` · ${e.atividade}` : ""}</span>
        <span className="imp-acoes-dir">
          <button type="button" className="btn btn-sec btn-sm" onClick={() => aoAbrir(e.id, "/resumo")}>Abrir</button>
          <button type="button" className="btn btn-sec btn-sm" onClick={() => aoAbrir(e.id, "/plano-contas")}>Corrigir classificação</button>
          {confirmar ? (
            <>
              <button type="button" className="btn btn-perigo btn-sm" onClick={() => void remover(e.id)}>Confirmar remoção</button>
              <button type="button" className="btn btn-sec btn-sm" onClick={() => setConfirmar(false)}>Cancelar</button>
            </>
          ) : (
            <button type="button" className="btn btn-sec btn-sm" onClick={() => setConfirmar(true)}>Remover</button>
          )}
        </span>
      </div>
      {e.leituras.map((l) => (
        <details key={l.arquivo} className="imp-detalhe">
          <summary>
            {l.arquivo} · {l.em} · leitura {l.por === "ia" ? "pela IA" : "por regras"} · {qtd(l.lidas, "lançamento", "lançamentos")}
          </summary>
          <p className="suave">{descreverMapeamento(l.mapeamento)}</p>
          <table className="tabela">
            <thead><tr><th>conta na planilha</th><th>virou</th><th>grupo da DRE</th><th>tipo</th><th className="num">lanç.</th><th>quem classificou</th></tr></thead>
            <tbody>
              {l.classes.map((c) => (
                <tr key={c.chave}>
                  <td>{c.rotulo}</td>
                  <td>{c.categoria}</td>
                  <td>{ROTULO[c.grupo] ?? c.grupo}</td>
                  <td>{c.tipo}</td>
                  <td className="num">{c.qtd}</td>
                  <td>{c.por === "ia" ? "IA" : c.por === "contador" ? "contador" : "regras"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </details>
      ))}
    </div>
  );
}

export function Importar() {
  const { selecionar } = useEstado();
  const iaLigada = useIaLigada();
  const navegar = useNavigate();
  const lista = useBase();
  const [etapas, setEtapas] = useState<Etapa[]>([]);
  const [rodando, setRodando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [resultado, setResultado] = useState<ResultadoImportacao | null>(null);
  const [arrastando, setArrastando] = useState(false);
  const [apagar, setApagar] = useState(false);
  const entrada = useRef<HTMLInputElement>(null);

  async function processar(nome: string, bytes: Uint8Array) {
    setRodando(true);
    setErro(null);
    setResultado(null);
    setEtapas([]);
    try {
      const r = await importar(nome, bytes, setEtapas);
      setResultado(r);
    } catch (e) {
      setErro(e instanceof Error ? e.message : String(e));
    } finally {
      setRodando(false);
    }
  }

  async function arquivo(f: File | undefined) {
    if (!f) return;
    if (f.size > 25 * 1024 * 1024) {
      setErro("Arquivo grande demais para o navegador (máximo 25 MB).");
      return;
    }
    await processar(f.name, new Uint8Array(await f.arrayBuffer()));
  }

  async function exemplo() {
    try {
      // o exemplo vai em base64 (.txt): o artefato não serve .xlsx
      const r = await fetch(new URL("exemplo-planilha-baguncada.xlsx.b64.txt", document.baseURI));
      if (!r.ok) throw new Error(`não consegui abrir a planilha de exemplo (${r.status})`);
      const b = atob((await r.text()).trim());
      await processar("exemplo-planilha-baguncada.xlsx", Uint8Array.from(b, (c) => c.charCodeAt(0)));
    } catch (e) {
      setErro(e instanceof Error ? e.message : String(e));
    }
  }

  function soltar(ev: DragEvent) {
    ev.preventDefault();
    setArrastando(false);
    if (!rodando) void arquivo(ev.dataTransfer.files[0]);
  }

  function abrir(id: number, para: string) {
    selecionar(id);
    navegar(para);
  }

  const aviso = avisoDeArmazenamento();

  return (
    <div className="pagina acab">
      <header className="pagina-cab">
        <div>
          <h1>{lista.length ? "Fontes de dados" : "Comece pela planilha do cliente"}</h1>
          <p className="suave">
            Mande a planilha do jeito que ela estiver: livro caixa, contas a pagar e receber, extrato, DRE mês a mês, várias empresas no mesmo arquivo.
            {iaLigada ? "A IA entende a estrutura e classifica as contas" : "A leitura por regras acha as colunas e classifica as contas pelo nome"}; o motor lê todas as linhas, faz todas as contas e confere as somas.
          </p>
        </div>
      </header>

      <div
        className={`imp-zona${arrastando ? " imp-zona-ativa" : ""}${rodando ? " imp-zona-ocupada" : ""}`}
        onDragOver={(ev) => {
          ev.preventDefault();
          setArrastando(true);
        }}
        onDragLeave={() => setArrastando(false)}
        onDrop={soltar}
      >
        <span className="zona-icone"><Icone nome="upload" tamanho={26} /></span>
        <strong>{arrastando ? "Solte para ler a planilha" : "Arraste a planilha aqui"}</strong>
        {rodando && <span className="zona-progresso" aria-hidden="true"><span /></span>}
        <span className="suave">Excel (.xlsx, .xls), LibreOffice (.ods) ou CSV · o arquivo é lido aqui no navegador</span>
        <div className="imp-botoes">
          <button type="button" className="btn btn-pri" disabled={rodando} onClick={() => entrada.current?.click()}>
            Escolher arquivo
          </button>
          <button type="button" className="btn btn-sec" disabled={rodando} onClick={() => void exemplo()}>
            Usar planilha de exemplo (3 empresas, bagunçada)
          </button>
        </div>
        <input
          ref={entrada}
          type="file"
          accept={ACEITOS}
          hidden
          onChange={(ev) => {
            void arquivo(ev.target.files?.[0]);
            ev.target.value = "";
          }}
        />
        <EstadoIa />
      </div>

      {erro && <CaixaErro mensagem={erro} />}
      {aviso && <p className="suave">{aviso}</p>}

      {etapas.length > 0 && (
        <Cartao titulo={rodando ? <Spinner rotulo="Montando…" /> : "Como a planilha foi lida"}>
          <ListaEtapas etapas={etapas} />
        </Cartao>
      )}

      {resultado && <Resultado r={resultado} aoAbrir={abrir} />}

      {lista.length > 0 && (
        <Cartao
          titulo="Empresas e planilhas"
          acao={
            apagar ? (
              <span className="imp-acoes-dir">
                <button type="button" className="btn btn-perigo btn-sm" onClick={() => void apagarTudo().then(() => { setApagar(false); setResultado(null); setEtapas([]); })}>
                  Apagar tudo
                </button>
                <button type="button" className="btn btn-sec btn-sm" onClick={() => setApagar(false)}>Cancelar</button>
              </span>
            ) : (
              <button type="button" className="btn btn-sec btn-sm" onClick={() => setApagar(true)}>Apagar tudo</button>
            )
          }
        >
          {lista.map((e) => <Leituras key={e.id} e={e} aoAbrir={abrir} />)}
          <p className="suave">Os dados ficam só neste navegador. Enviar de novo o mesmo arquivo substitui os lançamentos dele; outro arquivo da mesma empresa soma.</p>
        </Cartao>
      )}
    </div>
  );
}
