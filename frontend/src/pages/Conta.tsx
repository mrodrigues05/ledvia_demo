import { useState, type FormEvent } from "react";
import { api, textoErro } from "../api";
import { ConfigurarSegundoFator, useAcesso } from "../components/Acesso";
import { ChavesMcp } from "../components/ChavesMcp";
import { Badge, Cartao, Spinner } from "../components/ui";

const SO_NAVEGADOR = import.meta.env.VITE_DEMO === "1" || import.meta.env.VITE_LOCAL === "1";

/** Minha conta: segundo fator e chaves de acesso (todos os papéis). */
export function Conta() {
  const { usuario } = useAcesso();
  const [ativo, setAtivo] = useState(!!usuario.segundo_fator);
  const [desativando, setDesativando] = useState(false);
  const [senha, setSenha] = useState("");
  const [codigo, setCodigo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);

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
        <p className="selo-2fa">{ativo ? <Badge tom="bom">Ativo</Badge> : <Badge tom="atencao">Desativado</Badge>}
          <span className="suave">{ativo ? "Além da senha, o login pede um código do seu celular." : "Recomendado para todos; obrigatório para sócios quando o escritório exigir."}</span>
        </p>
        {!ativo && <div className="largura-form"><ConfigurarSegundoFator aoAtivar={() => setAtivo(true)} /></div>}
        {ativo && !desativando && <button type="button" className="btn btn-sec" onClick={() => setDesativando(true)}>Desativar ou trocar de celular</button>}
        {ativo && desativando && (
          <form className="form-acesso largura-form" onSubmit={desativar}>
            <label className="campo"><span>Senha</span><input type="password" required autoComplete="current-password" value={senha} onChange={(e) => setSenha(e.target.value)} /></label>
            <label className="campo"><span>Código do autenticador</span><input className="codigo-2fa" inputMode="numeric" autoComplete="one-time-code" required value={codigo} onChange={(e) => setCodigo(e.target.value)} /></label>
            {erro && <p className="erro-acesso" role="alert">{erro}</p>}
            <button className="btn btn-perigo" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Desativando…" /> : "Desativar segundo fator"}</button>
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
