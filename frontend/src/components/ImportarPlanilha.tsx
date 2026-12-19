// Versão com servidor: envie a planilha de qualquer empresa, do jeito que ela
// estiver. A IA do servidor entende a estrutura e classifica as contas; o
// motor aplica a leitura a todas as linhas, confere a soma ao centavo, grava
// pelo pipeline (bruto → padronizado → SQL) e gera o fechamento.

import { useRef, useState, type DragEvent } from "react";
import { useNavigate } from "react-router-dom";
import { api, textoErro, type EtapaImportacao, type Importacao } from "../api";
import { useEstado } from "../estado";
import { moeda, numero } from "../format";
import { Icone } from "./Icone";
import { Badge, CaixaErro, Cartao, Spinner } from "./ui";

const ACEITOS = ".xlsx,.xlsm,.xls,.xlsb,.ods,.csv,.txt";

function rotuloPor(por: string) {
  if (por === "ia") return "IA";
  if (por === "regras") return "regras";
  if (por === "aviso") return "aviso";
  if (por === "memoria") return "memória do escritório";
  return "código (motor)";
}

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

// o último resultado sobrevive à troca de tela (ex.: boas-vindas → fontes)
let ultimo: Importacao | null = null;

export function ImportarPlanilha({ clienteId, aoImportar }: { clienteId?: number; aoImportar?: (r: Importacao) => void }) {
  const { recarregarClientes, selecionar } = useEstado();
  const navegar = useNavigate();
  const input = useRef<HTMLInputElement>(null);
  const [arrastando, setArrastando] = useState(false);
  const [enviando, setEnviando] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [r, setR] = useState<Importacao | null>(() => ultimo);

  async function enviar(arquivos: FileList | File[]) {
    const a = Array.from(arquivos)[0];
    if (!a) return;
    setEnviando(a.name);
    setErro(null);
    setR(null);
    try {
      const res = await api.importar(a, clienteId);
      ultimo = res;
      setR(res);
      await recarregarClientes();
      aoImportar?.(res);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setEnviando(null);
    }
  }

  function soltar(e: DragEvent) {
    e.preventDefault();
    setArrastando(false);
    void enviar(e.dataTransfer.files);
  }

  function abrir(id: number, para: string) {
    selecionar(id);
    navegar(para);
  }

  return (
    <Cartao titulo="Planilha de qualquer formato">
      <p className="suave">
        Livro caixa, extrato, contas a pagar e receber, DRE mês a mês, várias empresas no mesmo arquivo. A IA entende onde está cada informação e
        classifica as contas; o motor aplica a leitura a todas as linhas, confere a soma ao centavo e faz todas as contas.
        {clienteId === undefined && " Cada empresa encontrada vira um cliente (ou atualiza o que já existe com o mesmo nome)."}
      </p>
      <div
        className={`zona-drop${arrastando ? " arrastando" : ""}`}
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
        aria-label="Enviar planilha de qualquer formato"
      >
        {enviando ? (
          <Spinner rotulo={`Lendo ${enviando}: a IA olha a estrutura e o motor aplica a todas as linhas…`} />
        ) : (
          <>
            <Icone nome="upload" tamanho={26} />
            <strong>Arraste a planilha aqui ou clique para escolher</strong>
            <small className="suave">xlsx, xls, ods, csv · do jeito que o cliente mandou</small>
          </>
        )}
        <input
          ref={input}
          type="file"
          hidden
          accept={ACEITOS}
          onChange={(e) => {
            if (e.target.files) void enviar(e.target.files);
            e.target.value = "";
          }}
        />
      </div>
      {erro && <CaixaErro mensagem={erro} />}
      {r && (
        <div className="imp-resultado">
          <Etapas etapas={r.etapas} />
          {r.observacoes.length > 0 && (
            <div>
              <h3>O que a IA percebeu</h3>
              <ul>
                {r.observacoes.map((o, i) => <li key={i}>{o}</li>)}
              </ul>
            </div>
          )}
          {r.empresas.map((e) => (
            <div key={e.cliente_id} className="imp-empresa">
              <div className="imp-etapa-cab">
                <strong>{e.nome}</strong>
                {e.cliente_novo ? <Badge tom="info" semIcone>cliente novo</Badge> : <Badge tom="neutro" semIcone>cliente existente</Badge>}
                {e.conferencia.confere ? <Badge tom="bom">soma confere ao centavo</Badge> : <Badge tom="critico">soma não confere</Badge>}
                {e.duplicidades > 0 && <Badge tom="atencao">{e.duplicidades} possível(is) duplicidade(s) com outras fontes</Badge>}
              </div>
              <p className="suave">
                {numero(e.conferencia.linhas)} lançamentos · entradas {moeda(e.conferencia.entradas)} · saídas {moeda(e.conferencia.saidas)} ·{" "}
                {numero(e.ingestao.brutos_novos)} linhas novas na base, {numero(e.ingestao.brutos_iguais)} já existiam
                {e.fechamento && (e.fechamento.erro ? ` · fechamento de ${e.fechamento.competencia}: ${e.fechamento.erro}` : ` · fechamento de ${e.fechamento.competencia} gerado (${e.fechamento.gerado_por === "regras" ? "texto por regras" : "texto da IA conferido"})`)}
              </p>
              <div className="acoes-linha">
                <button type="button" className="btn btn-pri btn-sm" onClick={() => abrir(e.cliente_id, "/")}>Abrir painel</button>
                <button type="button" className="btn btn-sec btn-sm" onClick={() => abrir(e.cliente_id, "/fechamento")}>Fechamento</button>
                <button type="button" className="btn btn-sec btn-sm" onClick={() => abrir(e.cliente_id, "/plano-contas")}>Plano de contas</button>
              </div>
            </div>
          ))}
          {r.descartes.length > 0 && (
            <details className="avisos">
              <summary>
                <Icone nome="info" tamanho={13} /> {r.descartes.length} {r.descartes.length === 1 ? "linha ignorada" : "linhas ignoradas"} (com o motivo)
              </summary>
              <ul>
                {r.descartes.slice(0, 50).map((d, i) => (
                  <li key={i}>
                    <strong>{d.local}</strong>: {d.motivo} <span className="suave">({d.conteudo})</span>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </div>
      )}
    </Cartao>
  );
}
