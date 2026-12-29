import { useState, type FormEvent } from "react";
import { api, textoErro, type BuscaNotasGoverno, type CertificadoCliente, type ServicoNotasGoverno } from "../api";
import { useAssincrono } from "../hooks";
import { cnpj, data, dataHora, inteiro, qtd } from "../format";
import { Icone } from "./Icone";
import { Badge, CaixaErro, Cartao, Modal, Skeleton, Spinner } from "./ui";

const UFS = ["AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ", "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO"];

/** O servidor grava em UTC ("AAAA-MM-DD HH:MM:SS"); a tela mostra na hora local. */
export function horaUtc(d: string | null): string {
  return d ? dataHora(`${d.replace(" ", "T")}Z`) : "—";
}

/** A mensagem do servidor vira frase: primeira letra maiúscula. */
const frase = (t: string) => t.charAt(0).toUpperCase() + t.slice(1);

/** Situação do certificado: vencido, vence em até 30 dias ou válido. */
export function situacaoCertificado(c: CertificadoCliente): { tom: "critico" | "atencao" | "bom"; texto: string } {
  if (c.vencido) return { tom: "critico", texto: `Venceu em ${data(c.valido_ate)}` };
  if (c.vence_logo) return { tom: "atencao", texto: c.dias_para_vencer === 0 ? "Vence hoje" : `Vence em ${qtd(c.dias_para_vencer, "dia", "dias")}` };
  return { tom: "bom", texto: `Válido até ${data(c.valido_ate)}` };
}

function ModalCertificado({ clienteId, aoFechar, aoSalvar }: { clienteId: number; aoFechar: () => void; aoSalvar: () => void }) {
  const [arquivo, setArquivo] = useState<File | null>(null);
  const [senha, setSenha] = useState("");
  const [uf, setUf] = useState("SP");
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

  async function enviar(e: FormEvent) {
    e.preventDefault();
    if (!arquivo) return setErro("Escolha o arquivo .pfx do certificado.");
    setSalvando(true);
    setErro(null);
    try {
      await api.enviarCertificado(clienteId, arquivo, senha, uf);
      aoSalvar();
    } catch (err) {
      setErro(textoErro(err));
      setSalvando(false);
    }
  }

  return (
    <Modal titulo="Certificado digital A1 do cliente" aoFechar={aoFechar}>
      <form onSubmit={enviar} className="form-coluna">
        <p className="suave">É o e-CNPJ A1 (arquivo .pfx ou .p12) que o cliente usa para emitir nota. Basta enviar uma vez; troque quando vencer.</p>
        <label className="campo">
          <span>Arquivo do certificado</span>
          <input type="file" accept=".pfx,.p12" onChange={(e) => setArquivo(e.target.files?.[0] ?? null)} required />
        </label>
        <label className="campo">
          <span>Senha do certificado</span>
          <input type="password" autoComplete="new-password" value={senha} onChange={(e) => setSenha(e.target.value)} required />
        </label>
        <label className="campo">
          <span>UF do cliente</span>
          <select value={uf} onChange={(e) => setUf(e.target.value)}>
            {UFS.map((u) => <option key={u} value={u}>{u}</option>)}
          </select>
        </label>
        <small className="suave gov-seguranca">
          <Icone nome="info" tamanho={13} /> O certificado fica cifrado no servidor e nunca volta para a tela. A senha não é guardada. Cada uso fica na auditoria.
        </small>
        {erro && <CaixaErro mensagem={erro} />}
        <div className="acoes-linha fim">
          <button type="button" className="btn btn-sec" onClick={aoFechar}>
            Cancelar
          </button>
          <button type="submit" className="btn btn-pri" disabled={salvando}>
            {salvando ? <Spinner rotulo="Conferindo…" /> : "Guardar certificado"}
          </button>
        </div>
      </form>
    </Modal>
  );
}

function LinhaServico({ s }: { s: ServicoNotasGoverno }) {
  return (
    <li className="gov-servico">
      <div className="gov-servico-cab">
        <strong>{s.nome}</strong>
        {s.ultimo_erro ? <Badge tom="critico">Com erro</Badge> : s.ultima_busca ? <Badge tom="bom">Em dia</Badge> : <Badge tom="neutro">Ainda não buscou</Badge>}
      </div>
      <dl className="gov-numeros">
        <div>
          <dt>Notas que entraram</dt>
          <dd className="num">{inteiro(s.notas_total)}</dd>
        </div>
        <div>
          <dt>Na última busca</dt>
          <dd className="num">{inteiro(s.notas_ultima)}</dd>
        </div>
        <div>
          <dt>Última busca</dt>
          <dd>{horaUtc(s.ultima_busca)}</dd>
        </div>
        <div>
          <dt>Último NSU</dt>
          <dd className="num">{s.ultimo_nsu.replace(/^0+(?=\d)/, "")}</dd>
        </div>
      </dl>
      {s.ultimo_erro && <p className="texto-erro">{frase(s.ultimo_erro)}</p>}
      {!s.ultimo_erro && s.proxima_busca && <small className="suave">Próxima busca sozinha: {horaUtc(s.proxima_busca)}</small>}
    </li>
  );
}

/** Cartão "Notas direto do governo" em Fontes do cliente (só a equipe do escritório vê). */
export function NotasGoverno({ clienteId, aoBuscar }: { clienteId: number; aoBuscar?: () => void }) {
  const estado = useAssincrono(() => api.notasGoverno(clienteId), [clienteId]);
  const [enviando, setEnviando] = useState(false);
  const [buscando, setBuscando] = useState(false);
  const [removendo, setRemovendo] = useState<"pergunta" | "indo" | null>(null);
  const [resultado, setResultado] = useState<BuscaNotasGoverno[] | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const cert = estado.dados?.certificado ?? null;

  async function buscar() {
    setBuscando(true);
    setErro(null);
    setResultado(null);
    try {
      setResultado(await api.buscarNotasGoverno(clienteId));
      aoBuscar?.();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setBuscando(false);
      estado.recarregar();
    }
  }

  async function remover() {
    setRemovendo("indo");
    setErro(null);
    try {
      await api.removerCertificado(clienteId);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setRemovendo(null);
      estado.recarregar();
    }
  }

  const situacao = cert ? situacaoCertificado(cert) : null;
  return (
    <Cartao
      titulo="Notas direto do governo"
      className="gov-notas"
      acao={
        cert && (
          <button type="button" className="btn btn-pri btn-sm" onClick={buscar} disabled={buscando || cert.vencido}>
            {buscando ? <Spinner rotulo="Buscando…" /> : <><Icone nome="sync" tamanho={14} /> Buscar agora</>}
          </button>
        )
      }
    >
      <p className="suave gov-intro">
        Com o certificado A1 do cliente, a Ledvia busca todo dia as NF-e na SEFAZ e as NFS-e no Ambiente Nacional. As notas entram como o XML enviado, sem duplicar, e o escritório para de pedir arquivo.
      </p>
      {estado.erro && <CaixaErro mensagem={estado.erro} aoTentar={estado.recarregar} />}
      {erro && <CaixaErro mensagem={erro} />}
      {estado.carregando && !estado.dados && <Skeleton altura={80} />}
      {estado.dados && !cert && (
        <div className="gov-vazio">
          <span className="plugin-icone" aria-hidden="true"><Icone nome="xml" /></span>
          <div>
            <strong>Sem certificado ainda</strong>
            <p className="suave">Envie o e-CNPJ A1 do cliente (.pfx e senha). É uma vez só.</p>
          </div>
          <button type="button" className="btn btn-pri btn-sm" onClick={() => setEnviando(true)}>
            <Icone nome="upload" tamanho={14} /> Enviar certificado
          </button>
        </div>
      )}
      {cert && situacao && (
        <div className="gov-certificado">
          <div>
            <strong>{cert.titular}</strong>
            <small className="suave bloco">CNPJ {cnpj(cert.documento)} · UF {cert.uf} · enviado em {horaUtc(cert.enviado_em)}</small>
          </div>
          <Badge tom={situacao.tom}>{situacao.texto}</Badge>
          <div className="gov-acoes">
            <button type="button" className="btn btn-sec btn-sm" onClick={() => setEnviando(true)}>
              Trocar
            </button>
            {removendo === null && (
              <button type="button" className="btn btn-sec btn-sm" onClick={() => setRemovendo("pergunta")}>
                Remover
              </button>
            )}
            {removendo !== null && (
              <button type="button" className="btn btn-perigo btn-sm" onClick={remover} disabled={removendo === "indo"}>
                {removendo === "indo" ? <Spinner rotulo="Removendo…" /> : "Confirmar: remover"}
              </button>
            )}
          </div>
        </div>
      )}
      {cert && (cert.vencido || cert.vence_logo) && (
        <p className="gov-aviso" role="status">
          <Icone nome="alerta" tamanho={14} /> {cert.vencido ? "Com o certificado vencido a busca parou." : "Peça ao cliente o certificado novo antes de vencer, para a busca não parar."}
        </p>
      )}
      {resultado && (
        <ul className="gov-resultado" aria-live="polite">
          {resultado.map((r) => (
            <li key={r.servico} className={r.erro ? "texto-erro" : ""}>
              {frase(r.mensagem)}
            </li>
          ))}
        </ul>
      )}
      {cert && estado.dados && (
        <ul className="gov-servicos">
          {estado.dados.servicos.map((s) => <LinhaServico key={s.servico} s={s} />)}
        </ul>
      )}
      {cert && (estado.dados?.resumos_pendentes ?? 0) > 0 && (
        <p className="suave gov-resumos">
          {qtd(estado.dados!.resumos_pendentes, "nota de compra chegou", "notas de compra chegaram")} só em resumo: a SEFAZ entrega o XML completo depois que o cliente
          confirma a operação (manifestação do destinatário). Enquanto isso, peça o XML ao fornecedor.
        </p>
      )}
      {cert && <small className="suave">A NFS-e só aparece quando o município manda a nota ao Ambiente Nacional.</small>}
      {enviando && (
        <ModalCertificado
          clienteId={clienteId}
          aoFechar={() => setEnviando(false)}
          aoSalvar={() => {
            setEnviando(false);
            estado.recarregar();
          }}
        />
      )}
    </Cartao>
  );
}
