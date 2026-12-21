import { useState, type FormEvent } from "react";
import { api, textoErro, type TokenApi } from "../api";
import { dataHora } from "../format";
import { useAssincrono } from "../hooks";
import { Icone } from "./Icone";
import { CaixaErro, Skeleton, Spinner } from "./ui";

/** SQLite grava em UTC sem fuso ("2026-12-21 10:00:00"). */
const utc = (d: string | null) => (d ? `${d.replace(" ", "T")}Z` : null);

/** Chaves pessoais para usar a Ledvia de dentro do Claude Code (ou outro cliente MCP). */
export function ChavesMcp() {
  const lista = useAssincrono(() => api.tokensApi(), []);
  const [nome, setNome] = useState("");
  const [nova, setNova] = useState<(TokenApi & { chave: string }) | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);
  const [copiado, setCopiado] = useState(false);
  const url = `${window.location.origin}/mcp`;

  async function criar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      setNova(await api.criarTokenApi(nome));
      setNome("");
      lista.recarregar();
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }

  async function revogar(t: TokenApi) {
    if (!window.confirm(`Revogar a chave "${t.nome}"? Quem a usa perde o acesso na hora.`)) return;
    try {
      await api.revogarTokenApi(t.id);
      if (nova?.id === t.id) setNova(null);
      lista.recarregar();
    } catch (err) {
      setErro(textoErro(err));
    }
  }

  const comando = nova ? `claude mcp add --transport http ledvia ${url} --header "Authorization: Bearer ${nova.chave}"` : "";

  async function copiar() {
    try {
      await navigator.clipboard.writeText(comando);
      setCopiado(true);
      setTimeout(() => setCopiado(false), 2000);
    } catch {
      /* o comando continua visível para copiar à mão */
    }
  }

  return (
    <div className="mcp">
      <p className="suave">
        Pergunte sobre a carteira de dentro do Claude Code ou de outro assistente compatível com MCP. As respostas usam as mesmas
        ferramentas do assistente da Ledvia: os números saem do motor, com a conta, e a chave só lê (não aprova nem altera nada).
        Cada chave age como você: <strong>quem a tiver vê o que você vê</strong>. Toda chamada fica na auditoria.
      </p>

      {nova && (
        <div className="mcp-nova" role="status">
          <p><Icone nome="ok" /> Chave <strong>{nova.nome}</strong> criada. Copie agora: ela não aparece de novo.</p>
          <label className="campo"><span>Comando para o Claude Code</span>
            <code className="mcp-comando">{comando}</code>
          </label>
          <div className="mcp-acoes">
            <button type="button" className="btn" onClick={copiar}><Icone nome="copiar" /> {copiado ? "Copiado" : "Copiar comando"}</button>
            <button type="button" className="btn btn-sec" onClick={() => setNova(null)}>Já copiei</button>
          </div>
          <p className="suave">
            Em outro cliente MCP: endereço <code>{url}</code> (HTTP) e o cabeçalho <code>Authorization: Bearer</code> seguido da chave.
          </p>
        </div>
      )}

      <form className="mcp-form" onSubmit={criar}>
        <label className="campo"><span>Nome da chave</span>
          <input value={nome} maxLength={60} required placeholder="Ex.: Claude Code do notebook" onChange={(e) => setNome(e.target.value)} />
        </label>
        <button className="btn" type="submit" disabled={enviando || !nome.trim()}>{enviando ? <Spinner rotulo="Criando…" /> : "Criar chave"}</button>
      </form>
      {erro && <p className="erro-acesso" role="alert">{erro}</p>}

      {lista.carregando && !lista.dados && <Skeleton altura={40} />}
      {lista.erro && <CaixaErro mensagem={lista.erro} aoTentar={lista.recarregar} />}
      {lista.dados && lista.dados.length > 0 && (
        <ul className="mcp-lista">
          {lista.dados.map((t) => (
            <li key={t.id}>
              <div>
                <strong>{t.nome}</strong> <code className="suave">{t.prefixo}…</code>
                <span className="suave"> · criada em {dataHora(utc(t.criado_em))} · {t.ultimo_uso ? `último uso ${dataHora(utc(t.ultimo_uso))}` : "nunca usada"}</span>
              </div>
              <button type="button" className="btn btn-sec" onClick={() => revogar(t)}>Revogar</button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
