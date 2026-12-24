import { useEffect, useState, type FormEvent } from "react";
import { api, textoErro } from "../api";
import { CodigosRecuperacao, ConfigurarSegundoFator, useAcesso } from "../components/Acesso";
import { ChavesMcp } from "../components/ChavesMcp";
import { Badge, Cartao, Spinner } from "../components/ui";

const SO_NAVEGADOR = import.meta.env.VITE_DEMO === "1" || import.meta.env.VITE_LOCAL === "1";

/** Minha conta: segundo fator e chaves de acesso (todos os papéis). */
export function Conta() {
  const { usuario } = useAcesso();
  const [ativo, setAtivo] = useState(!!usuario.segundo_fator);
  // ativado agora, ainda mostrando os códigos de recuperação
  const [conferido, setConferido] = useState(false);
  const [desativando, setDesativando] = useState(false);
  const [senha, setSenha] = useState("");
  const [codigo, setCodigo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);
  const [restantes, setRestantes] = useState<number | null>(null);
  const [gerando, setGerando] = useState(false);
  const [novos, setNovos] = useState<string[] | null>(null);

  useEffect(() => {
    if (ativo && !SO_NAVEGADOR) void api.codigosRecuperacao().then((r) => setRestantes(r.restantes)).catch(() => setRestantes(null));
  }, [ativo, novos]);

  function limparForm() {
    setSenha("");
    setCodigo("");
    setErro(null);
  }

  async function gerar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      const r = await api.gerarCodigosRecuperacao(codigo, senha);
      setNovos(r.codigos);
      setGerando(false);
      limparForm();
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }

  async function desativar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      await api.desativar2fa(codigo, senha);
      setAtivo(false);
      setDesativando(false);
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Minha conta</h1>
          <p className="suave">{usuario.nome} · {usuario.email}</p>
        </div>
      </header>
      <Cartao titulo="Segundo fator (aplicativo autenticador)">
        <p className="selo-2fa">{ativo || conferido ? <Badge tom="bom">Ativo</Badge> : <Badge tom="atencao">Desativado</Badge>}
          <span className="suave">{ativo || conferido ? "Além da senha, o login pede um código do seu celular." : "Recomendado para todos; obrigatório para sócios quando o escritório exigir."}</span>
        </p>
        {!ativo && <div className="largura-form"><ConfigurarSegundoFator aoConferir={() => setConferido(true)} aoAtivar={() => setAtivo(true)} /></div>}
        {ativo && novos && <div className="largura-form"><CodigosRecuperacao codigos={novos} aoConcluir={() => setNovos(null)} /></div>}
        {ativo && !novos && restantes !== null && (
          <p className="selo-2fa">
            <span>Códigos de recuperação: <strong>{restantes} de 10</strong> valendo</span>
            {restantes <= 3 && <Badge tom="atencao">Gere códigos novos</Badge>}
          </p>
        )}
        {ativo && !novos && !desativando && !gerando && (
          <div className="acoes-linha">
            <button type="button" className="btn btn-sec" onClick={() => { limparForm(); setGerando(true); }}>Gerar códigos de recuperação novos</button>
            <button type="button" className="btn btn-sec" onClick={() => { limparForm(); setDesativando(true); }}>Desativar ou trocar de celular</button>
          </div>
        )}
        {ativo && (desativando || gerando) && (
          <form className="form-acesso largura-form" onSubmit={desativando ? desativar : gerar}>
            {gerando && <p className="suave">Os códigos atuais deixam de valer.</p>}
            <label className="campo"><span>Senha</span><input type="password" required autoComplete="current-password" value={senha} onChange={(e) => setSenha(e.target.value)} /></label>
            <label className="campo"><span>Código do aplicativo ou de recuperação</span><input className="codigo-2fa" autoComplete="one-time-code" autoCapitalize="off" spellCheck={false} required value={codigo} onChange={(e) => setCodigo(e.target.value)} /></label>
            <small className="suave">Sem o celular antigo? Use um código de recuperação.</small>
            {erro && <p className="erro-acesso" role="alert">{erro}</p>}
            <div className="acoes-linha">
              {desativando
                ? <button className="btn btn-perigo" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Desativando…" /> : "Desativar segundo fator"}</button>
                : <button className="btn btn-pri" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Gerando…" /> : "Gerar códigos novos"}</button>}
              <button type="button" className="btn btn-sec" onClick={() => { setDesativando(false); setGerando(false); limparForm(); }}>Cancelar</button>
            </div>
          </form>
        )}
      </Cartao>
      {!SO_NAVEGADOR && (
        <Cartao titulo="Usar a Ledvia no Claude (servidor MCP)">
          <ChavesMcp />
        </Cartao>
      )}
    </div>
  );
}
