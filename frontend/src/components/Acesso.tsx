import { createContext, useCallback, useContext, useEffect, useState, type FormEvent, type ReactNode } from "react";
import { api, textoErro, type Usuario } from "../api";
import { EVENTO_SAIR, guardarToken, limparToken, token } from "../sessao";
import { Assinatura } from "./Marca";
import { Spinner } from "./ui";

interface Acesso {
  usuario: Usuario;
  sair: () => void;
}

const Ctx = createContext<Acesso | null>(null);

export function useAcesso(): Acesso {
  const a = useContext(Ctx);
  if (!a) throw new Error("useAcesso fora do Portao");
  return a;
}

type Etapa = { tipo: "carregando" } | { tipo: "primeiro" } | { tipo: "login"; aviso?: string } | { tipo: "dentro"; usuario: Usuario } | { tipo: "erro"; msg: string };

/** Só mostra a aplicação para quem está logado. Sem nenhum usuário, abre a configuração inicial. */
export function Portao({ children }: { children: ReactNode }) {
  const [etapa, setEtapa] = useState<Etapa>({ tipo: "carregando" });

  const verificar = useCallback(async () => {
    try {
      const saude = await api.saude();
      if (!saude.acesso_configurado) return setEtapa({ tipo: "primeiro" });
      if (!token()) return setEtapa({ tipo: "login" });
      setEtapa({ tipo: "dentro", usuario: await api.eu() });
    } catch (e) {
      if (!token()) setEtapa({ tipo: "login" });
      else setEtapa({ tipo: "erro", msg: textoErro(e) });
    }
  }, []);

  useEffect(() => {
    void verificar();
    const sair = () => setEtapa({ tipo: "login", aviso: "Sua sessão expirou. Entre de novo." });
    window.addEventListener(EVENTO_SAIR, sair);
    return () => window.removeEventListener(EVENTO_SAIR, sair);
  }, [verificar]);

  const sair = useCallback(() => {
    void api.logout().catch(() => undefined);
    limparToken();
    setEtapa({ tipo: "login" });
  }, []);

  if (etapa.tipo === "carregando") return <div className="centro tela-cheia"><Spinner rotulo="Carregando…" /></div>;
  if (etapa.tipo === "erro") return <TelaAcesso titulo="Não foi possível conectar"><p className="erro-acesso">{etapa.msg}</p><button className="btn btn-pri" onClick={() => void verificar()}>Tentar de novo</button></TelaAcesso>;
  if (etapa.tipo === "primeiro") return <PrimeiroAcesso aoEntrar={(u) => setEtapa({ tipo: "dentro", usuario: u })} />;
  if (etapa.tipo === "login") return <Login aviso={etapa.aviso} aoEntrar={(u) => setEtapa({ tipo: "dentro", usuario: u })} />;
  // a key reinicia o estado da aplicação quando outra pessoa entra no mesmo navegador
  return <Ctx.Provider key={etapa.usuario.id} value={{ usuario: etapa.usuario, sair }}>{children}</Ctx.Provider>;
}

function TelaAcesso({ titulo, subtitulo, children }: { titulo: string; subtitulo?: string; children: ReactNode }) {
  return (
    <div className="acesso">
      <div className="acesso-cartao">
        <Assinatura />
        <h1>{titulo}</h1>
        {subtitulo && <p className="suave">{subtitulo}</p>}
        {children}
      </div>
      <p className="acesso-rodape suave">Os números são calculados pelo motor. A IA explica.</p>
    </div>
  );
}

function Login({ aviso, aoEntrar }: { aviso?: string; aoEntrar: (u: Usuario) => void }) {
  const [email, setEmail] = useState("");
  const [senha, setSenha] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);

  async function entrar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      const s = await api.login(email, senha);
      guardarToken(s.token);
      aoEntrar(s.usuario);
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }

  return (
    <TelaAcesso titulo="Entrar" subtitulo="Acesse o escritório ou a sua empresa.">
      {aviso && <p className="aviso-acesso">{aviso}</p>}
      <form className="form-acesso" onSubmit={entrar}>
        <label className="campo"><span>E-mail</span><input type="email" autoComplete="username" required value={email} onChange={(e) => setEmail(e.target.value)} /></label>
        <label className="campo"><span>Senha</span><input type="password" autoComplete="current-password" required value={senha} onChange={(e) => setSenha(e.target.value)} /></label>
        {erro && <p className="erro-acesso" role="alert">{erro}</p>}
        <button className="btn btn-pri" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Entrando…" /> : "Entrar"}</button>
      </form>
    </TelaAcesso>
  );
}

function PrimeiroAcesso({ aoEntrar }: { aoEntrar: (u: Usuario) => void }) {
  const [d, setD] = useState({ escritorio: "", nome: "", email: "", senha: "" });
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);
  const campo = (k: keyof typeof d) => (e: { target: { value: string } }) => setD({ ...d, [k]: e.target.value });

  async function criar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      const s = await api.configuracaoInicial(d);
      guardarToken(s.token);
      aoEntrar(s.usuario);
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }

  return (
    <TelaAcesso titulo="Configurar o escritório" subtitulo="Primeiro acesso: crie o escritório e o seu usuário de sócio.">
      <form className="form-acesso" onSubmit={criar}>
        <label className="campo"><span>Nome do escritório</span><input required value={d.escritorio} onChange={campo("escritorio")} /></label>
        <label className="campo"><span>Seu nome</span><input required autoComplete="name" value={d.nome} onChange={campo("nome")} /></label>
        <label className="campo"><span>E-mail</span><input type="email" required autoComplete="username" value={d.email} onChange={campo("email")} /></label>
        <label className="campo"><span>Senha (mínimo 10 caracteres)</span><input type="password" required minLength={10} autoComplete="new-password" value={d.senha} onChange={campo("senha")} /></label>
        {erro && <p className="erro-acesso" role="alert">{erro}</p>}
        <button className="btn btn-pri" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Criando…" /> : "Criar escritório"}</button>
      </form>
    </TelaAcesso>
  );
}
