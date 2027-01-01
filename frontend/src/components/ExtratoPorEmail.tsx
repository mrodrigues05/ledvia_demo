import { useState, type FormEvent } from "react";
import { api, textoErro, type EmailEntrada, type MensagemEmail, type SituacaoAnexoEmail } from "../api";
import { useAssincrono } from "../hooks";
import { Icone } from "./Icone";
import { horaUtc } from "./NotasGoverno";
import { Badge, CaixaErro, Cartao, Skeleton, Spinner, type Tom } from "./ui";

/** O que aconteceu com cada anexo, em palavras da tela. */
export const ROTULO_ANEXO: Record<SituacaoAnexoEmail, { tom: Tom; texto: string }> = {
  importado: { tom: "bom", texto: "Importado" },
  em_revisao: { tom: "info", texto: "Para revisar em Fontes" },
  pendencia: { tom: "atencao", texto: "PDF: pendência no checklist" },
  aguardando: { tom: "atencao", texto: "Aguardando aprovação" },
  repetido: { tom: "neutro", texto: "Já tinha chegado" },
  recusado: { tom: "critico", texto: "Recusado" },
  erro: { tom: "critico", texto: "Com erro" },
  descartado: { tom: "neutro", texto: "Descartado" },
};

export const ROTULO_MENSAGEM: Record<MensagemEmail["situacao"], { tom: Tom; texto: string }> = {
  importada: { tom: "bom", texto: "Recebida" },
  aprovada: { tom: "bom", texto: "Aprovada" },
  quarentena: { tom: "atencao", texto: "Em quarentena" },
  recusada: { tom: "neutro", texto: "Recusada" },
  sem_anexo: { tom: "neutro", texto: "Sem extrato" },
};

/** O endereço que o cliente usa: completo quando o domínio está configurado. */
export function enderecoDoCliente(e: EmailEntrada): string {
  return e.endereco ?? `${e.parte_local}@…`;
}

function Anexos({ m }: { m: MensagemEmail }) {
  if (m.anexos.length === 0) return null;
  return (
    <ul className="email-anexos">
      {m.anexos.map((a, i) => (
        <li key={`${a.nome}-${i}`}>
          <span className="email-anexo-nome">{a.nome}</span>
          <Badge tom={ROTULO_ANEXO[a.situacao].tom} semIcone>{ROTULO_ANEXO[a.situacao].texto}</Badge>
          {a.motivo && <small className="suave bloco">{a.motivo}</small>}
        </li>
      ))}
    </ul>
  );
}

function Quarentena({ m, clienteId, aoDecidir }: { m: MensagemEmail; clienteId: number; aoDecidir: () => void }) {
  const [lembrar, setLembrar] = useState(false);
  const [indo, setIndo] = useState<"aprovar" | "recusar" | null>(null);
  const [erro, setErro] = useState<string | null>(null);

  async function decidir(acao: "aprovar" | "recusar") {
    setIndo(acao);
    setErro(null);
    try {
      if (acao === "aprovar") await api.aprovarMensagemEmail(clienteId, m.id, lembrar);
      else await api.recusarMensagemEmail(clienteId, m.id);
      aoDecidir();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setIndo(null);
    }
  }

  return (
    <li className="email-quarentena">
      <div className="email-msg-cab">
        <strong>{m.remetente ?? "Sem remetente"}</strong>
        <small className="suave">{horaUtc(m.recebida_em)}</small>
      </div>
      {m.assunto && <p className="email-assunto">{m.assunto}</p>}
      {m.motivo && <p className="suave email-motivo">{m.motivo}</p>}
      <Anexos m={m} />
      {erro && <CaixaErro mensagem={erro} />}
      <div className="email-decisao">
        {m.remetente && (
          <label className="email-lembrar">
            <input type="checkbox" checked={lembrar} onChange={(e) => setLembrar(e.target.checked)} /> Sempre aceitar deste remetente
          </label>
        )}
        <div className="acoes-linha">
          <button type="button" className="btn btn-sec btn-sm" onClick={() => void decidir("recusar")} disabled={indo !== null}>
            {indo === "recusar" ? <Spinner rotulo="Recusando…" /> : "Recusar"}
          </button>
          <button type="button" className="btn btn-pri btn-sm" onClick={() => void decidir("aprovar")} disabled={indo !== null}>
            {indo === "aprovar" ? <Spinner rotulo="Importando…" /> : "Aprovar e importar"}
          </button>
        </div>
      </div>
    </li>
  );
}

/** Cartão "Extrato por e-mail" em Fontes do cliente (só a equipe do escritório vê). */
export function ExtratoPorEmail({ clienteId, aoReceber }: { clienteId: number; aoReceber?: () => void }) {
  const estado = useAssincrono(() => api.emailEntrada(clienteId), [clienteId]);
  const [trocando, setTrocando] = useState<"pergunta" | "indo" | null>(null);
  const [copiado, setCopiado] = useState(false);
  const [novo, setNovo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const e = estado.dados;

  async function acao(f: () => Promise<unknown>) {
    setErro(null);
    try {
      await f();
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      estado.recarregar();
    }
  }

  async function copiar() {
    if (!e) return;
    await navigator.clipboard?.writeText(enderecoDoCliente(e));
    setCopiado(true);
  }

  async function trocar() {
    setTrocando("indo");
    setCopiado(false);
    await acao(() => api.trocarEmailEntrada(clienteId));
    setTrocando(null);
  }

  async function aprovarRemetente(ev: FormEvent) {
    ev.preventDefault();
    const email = novo.trim();
    if (!email) return;
    await acao(() => api.aprovarRemetente(clienteId, email));
    setNovo("");
  }

  const quarentena = e?.mensagens.filter((m) => m.situacao === "quarentena") ?? [];
  const recebidas = e?.mensagens.filter((m) => m.situacao !== "quarentena") ?? [];
  return (
    <Cartao titulo="Extrato por e-mail" className="email-extrato">
      <p className="suave email-intro">
        O cliente encaminha o e-mail do banco para o endereço abaixo. OFX entra direto; CSV e XLSX ficam para você revisar aqui em Fontes; PDF vira pendência no checklist, porque ainda não há leitor de PDF. Remetente desconhecido fica em quarentena até você aprovar.
      </p>
      {estado.erro && <CaixaErro mensagem={estado.erro} aoTentar={estado.recarregar} />}
      {erro && <CaixaErro mensagem={erro} />}
      {estado.carregando && !e && <Skeleton altura={64} />}
      {e && (
        <>
          <div className="email-endereco">
            <div>
              <small className="suave bloco">Endereço deste cliente</small>
              <code className="email-endereco-texto">{enderecoDoCliente(e)}</code>
            </div>
            <div className="acoes-linha">
              <button type="button" className="btn btn-sec btn-sm" onClick={() => void copiar()} disabled={!e.endereco}>
                <Icone nome="copiar" tamanho={14} /> {copiado ? "Copiado" : "Copiar"}
              </button>
              {trocando === null ? (
                <button type="button" className="btn btn-sec btn-sm" onClick={() => setTrocando("pergunta")}>
                  Trocar endereço
                </button>
              ) : (
                <button type="button" className="btn btn-perigo btn-sm" onClick={() => void trocar()} disabled={trocando === "indo"}>
                  {trocando === "indo" ? <Spinner rotulo="Trocando…" /> : "Confirmar: o antigo para de receber"}
                </button>
              )}
            </div>
          </div>
          {!e.ligado && (
            <p className="email-aviso" role="status">
              <Icone nome="info" tamanho={14} /> A entrada de e-mail ainda não está ligada neste servidor: falta ligar o provedor de e-mail. O endereço já fica reservado para o cliente.
            </p>
          )}
          {e.ligado && !e.dominio_configurado && (
            <p className="email-aviso" role="status">
              <Icone nome="info" tamanho={14} /> Falta o domínio de entrada no servidor; sem ele, o endereço não está completo.
            </p>
          )}
          <small className="suave bloco email-limites">
            Até {e.limites.anexos} anexos de {e.limites.anexo_mb} MB cada: {e.limites.tipos.join(", ")}. Outros arquivos são recusados, e tudo fica na auditoria.
          </small>

          {quarentena.length > 0 && (
            <section className="email-bloco">
              <h3>Em quarentena ({quarentena.length})</h3>
              <ul className="email-lista">
                {quarentena.map((m) => (
                  <Quarentena key={m.id} m={m} clienteId={clienteId} aoDecidir={() => { estado.recarregar(); aoReceber?.(); }} />
                ))}
              </ul>
            </section>
          )}

          <section className="email-bloco">
            <h3>Quem pode mandar</h3>
            <p className="suave email-remetentes-intro">A equipe do escritório e os usuários deste cliente já podem. Aprove aqui outros e-mails do cliente.</p>
            {e.remetentes.length > 0 && (
              <ul className="email-remetentes">
                {e.remetentes.map((r) => (
                  <li key={r.id}>
                    <span>{r.email}</span>
                    <button type="button" className="btn btn-sec btn-sm" onClick={() => void acao(() => api.removerRemetente(clienteId, r.id))}>
                      Remover
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <form className="email-novo" onSubmit={(ev) => void aprovarRemetente(ev)}>
              <label className="campo">
                <span>E-mail do cliente</span>
                <input type="email" value={novo} onChange={(ev) => setNovo(ev.target.value)} placeholder="financeiro@cliente.com.br" />
              </label>
              <button type="submit" className="btn btn-sec btn-sm" disabled={!novo.trim()}>
                Aprovar remetente
              </button>
            </form>
          </section>

          {recebidas.length > 0 && (
            <section className="email-bloco">
              <h3>Últimos e-mails</h3>
              <ul className="email-lista">
                {recebidas.map((m) => (
                  <li key={m.id} className="email-recebida">
                    <div className="email-msg-cab">
                      <strong>{m.remetente ?? "Sem remetente"}</strong>
                      <Badge tom={ROTULO_MENSAGEM[m.situacao].tom}>{ROTULO_MENSAGEM[m.situacao].texto}</Badge>
                      <small className="suave">{horaUtc(m.recebida_em)}</small>
                    </div>
                    {m.decidida_por && <small className="suave bloco">Decidido por {m.decidida_por} em {horaUtc(m.decidida_em)}</small>}
                    {m.situacao === "sem_anexo" && m.motivo && <p className="suave email-motivo">{m.motivo}</p>}
                    <Anexos m={m} />
                  </li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </Cartao>
  );
}
