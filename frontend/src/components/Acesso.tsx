import { createContext, useCallback, useContext, useEffect, useState, type FormEvent, type ReactNode } from "react";
import { api, ErroApi, textoErro, type Usuario } from "../api";
import { adiantarClientes } from "../estado";
import { EVENTO_SAIR, guardarToken, limparToken, token } from "../sessao";
import { CircleAlert } from "lucide-react";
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

type Etapa =
  | { tipo: "carregando" }
  | { tipo: "primeiro" }
  | { tipo: "login"; aviso?: string; cadastroAberto?: boolean }
  | { tipo: "esqueci" }
  | { tipo: "cadastro" }
  | { tipo: "redefinir"; token: string }
  | { tipo: "exige2fa"; usuario: Usuario }
  | { tipo: "dentro"; usuario: Usuario }
  | { tipo: "erro"; msg: string };

/** Token de convite ou redefinição na URL (/redefinir?token=...). */
function tokenDaUrl(): string | null {
  if (window.location.pathname !== "/redefinir") return null;
  return new URLSearchParams(window.location.search).get("token");
}

/** Só mostra a aplicação para quem está logado. Sem nenhum usuário, abre a configuração inicial. */
export function Portao({ children }: { children: ReactNode }) {
  const [etapa, setEtapa] = useState<Etapa>({ tipo: "carregando" });
  const [exige2fa, setExige2fa] = useState(false);
  const [cadastroAberto, setCadastroAberto] = useState(false);

  const entrar = useCallback((u: Usuario, exige = exige2fa) => {
    if (u.papel === "socio" && exige && !u.segundo_fator) setEtapa({ tipo: "exige2fa", usuario: u });
    else setEtapa({ tipo: "dentro", usuario: u });
  }, [exige2fa]);

  const verificar = useCallback(async () => {
    const t = tokenDaUrl();
    if (t) return setEtapa({ tipo: "redefinir", token: t });
    try {
      // com sessão guardada, saúde, usuário e clientes vão juntos (menos idas à rede na partida)
      const sessao = token();
      const eu = sessao ? api.eu() : null;
      if (sessao) adiantarClientes(sessao);
      eu?.catch(() => undefined);
      const saude = await api.saude();
      setExige2fa(!!saude.exige_2fa_socio);
      setCadastroAberto(!!saude.cadastro_aberto);
      if (!saude.acesso_configurado) return setEtapa({ tipo: "primeiro" });
      if (!eu) return setEtapa({ tipo: "login" });
      entrar(await eu, !!saude.exige_2fa_socio);
    } catch (e) {
      if (!token()) setEtapa({ tipo: "login" });
      else setEtapa({ tipo: "erro", msg: textoErro(e) });
    }
  }, [entrar]);

  useEffect(() => {
    void verificar();
    const sair = () => setEtapa({ tipo: "login", aviso: "Sua sessão expirou. Entre de novo." });
    window.addEventListener(EVENTO_SAIR, sair);
    return () => window.removeEventListener(EVENTO_SAIR, sair);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const sair = useCallback(() => {
    void api.logout().catch(() => undefined);
    limparToken();
    setEtapa({ tipo: "login" });
  }, []);

  const irLogin = (aviso?: string) => {
    if (window.location.pathname === "/redefinir") window.history.replaceState(null, "", "/");
    setEtapa({ tipo: "login", aviso });
  };

  if (etapa.tipo === "carregando") return <div className="centro tela-cheia"><Spinner rotulo="Carregando…" /></div>;
  if (etapa.tipo === "erro") return <TelaAcesso titulo="Não foi possível conectar"><ErroAcesso>{etapa.msg}</ErroAcesso><button className="btn btn-pri" onClick={() => void verificar()}>Tentar de novo</button></TelaAcesso>;
  if (etapa.tipo === "primeiro") return <CriarEscritorio modo="primeiro" aoEntrar={(u) => entrar(u)} />;
  if (etapa.tipo === "cadastro") return <CriarEscritorio modo="cadastro" aoEntrar={(u) => entrar(u)} aoVoltar={() => irLogin()} />;
  if (etapa.tipo === "esqueci") return <EsqueciSenha aoVoltar={() => irLogin()} />;
  if (etapa.tipo === "redefinir") return <DefinirSenha token={etapa.token} aoConcluir={(aviso) => irLogin(aviso)} />;
  if (etapa.tipo === "exige2fa") return (
    <TelaAcesso titulo="Proteja a sua conta" subtitulo="Este escritório exige o segundo fator para sócios. Leva um minuto.">
      <ConfigurarSegundoFator aoAtivar={() => setEtapa({ tipo: "dentro", usuario: { ...etapa.usuario, segundo_fator: true } })} />
      <button type="button" className="link-acesso" onClick={sair}>Sair</button>
    </TelaAcesso>
  );
  if (etapa.tipo === "login")
    return <Login aviso={etapa.aviso} cadastroAberto={cadastroAberto} aoEntrar={(u) => entrar(u)} aoEsqueci={() => setEtapa({ tipo: "esqueci" })} aoCadastro={() => setEtapa({ tipo: "cadastro" })} />;
  // a key reinicia o estado da aplicação quando outra pessoa entra no mesmo navegador
  return <Ctx.Provider key={etapa.usuario.id} value={{ usuario: etapa.usuario, sair }}>{children}</Ctx.Provider>;
}

/** Erro de formulário: ícone e texto, nunca só cor. */
export function ErroAcesso({ children }: { children: ReactNode }) {
  return (
    <p className="erro-acesso" role="alert">
      <CircleAlert size={16} strokeWidth={2} aria-hidden className="icone" />
      <span>{children}</span>
    </p>
  );
}

function TelaAcesso({ titulo, subtitulo, children }: { titulo: string; subtitulo?: string; children: ReactNode }) {
  return (
    <div className="acesso">
      <aside className="acesso-marca">
        <Assinatura tamanho={30} />
        <p className="acesso-marca-frase">Os números são calculados pelo motor. A IA explica.</p>
      </aside>
      <div className="acesso-lado">
        <div className="acesso-cartao">
          <span className="acesso-cartao-marca"><Assinatura /></span>
          <h1>{titulo}</h1>
          {subtitulo && <p className="suave">{subtitulo}</p>}
          {children}
        </div>
        <p className="acesso-rodape suave">Os números são calculados pelo motor. A IA explica.</p>
      </div>
    </div>
  );
}

function Login({ aviso, cadastroAberto, aoEntrar, aoEsqueci, aoCadastro }: { aviso?: string; cadastroAberto: boolean; aoEntrar: (u: Usuario) => void; aoEsqueci: () => void; aoCadastro: () => void }) {
  const [email, setEmail] = useState("");
  const [senha, setSenha] = useState("");
  const [recuperacao, setRecuperacao] = useState(false);
  const [codigo, setCodigo] = useState("");
  const [pedeCodigo, setPedeCodigo] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);

  async function entrar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      const s = await api.login(email, senha, pedeCodigo ? codigo : undefined);
      guardarToken(s.token);
      aoEntrar(s.usuario);
    } catch (err) {
      if (err instanceof ErroApi && err.dados?.segundo_fator === true) {
        setPedeCodigo(true);
        setCodigo("");
      } else setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }

  return (
    <TelaAcesso titulo="Entrar" subtitulo={!pedeCodigo ? "Acesse o escritório ou a sua empresa." : recuperacao ? "Digite um dos códigos de recuperação que você guardou. Cada um vale uma vez." : "Digite o código de 6 dígitos do seu aplicativo autenticador."}>
      {aviso && <p className="aviso-acesso">{aviso}</p>}
      <form className="form-acesso" onSubmit={entrar}>
        {!pedeCodigo && (
          <>
            <label className="campo"><span>E-mail</span><input type="email" autoComplete="username" required value={email} onChange={(e) => setEmail(e.target.value)} /></label>
            <label className="campo"><span>Senha</span><input type="password" autoComplete="current-password" required value={senha} onChange={(e) => setSenha(e.target.value)} /></label>
          </>
        )}
        {pedeCodigo && !recuperacao && (
          <label className="campo"><span>Código do autenticador</span>
            <input className="codigo-2fa" inputMode="numeric" autoComplete="one-time-code" pattern="[0-9 ]{6,7}" required autoFocus value={codigo} onChange={(e) => setCodigo(e.target.value)} />
          </label>
        )}
        {pedeCodigo && recuperacao && (
          <label className="campo"><span>Código de recuperação</span>
            <input className="codigo-2fa recuperacao" autoComplete="off" autoCapitalize="off" spellCheck={false} placeholder="xxxxx-xxxxx" required autoFocus value={codigo} onChange={(e) => setCodigo(e.target.value)} />
          </label>
        )}
        {erro && <ErroAcesso>{erro}</ErroAcesso>}
        <button className="btn btn-pri" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Entrando…" /> : pedeCodigo ? "Confirmar" : "Entrar"}</button>
      </form>
      <div className="links-acesso">
        {pedeCodigo ? (
          <>
            <button type="button" className="link-acesso" onClick={() => { setRecuperacao(!recuperacao); setCodigo(""); setErro(null); }}>
              {recuperacao ? "Usar o código do aplicativo" : "Perdi o celular: usar um código de recuperação"}
            </button>
            <button type="button" className="link-acesso" onClick={() => { setPedeCodigo(false); setRecuperacao(false); setErro(null); }}>Voltar</button>
          </>
        ) : (
          <button type="button" className="link-acesso" onClick={aoEsqueci}>Esqueci minha senha</button>
        )}
        {cadastroAberto && !pedeCodigo && <button type="button" className="link-acesso" onClick={aoCadastro}>Criar conta do escritório</button>}
      </div>
    </TelaAcesso>
  );
}

function EsqueciSenha({ aoVoltar }: { aoVoltar: () => void }) {
  const [email, setEmail] = useState("");
  const [feito, setFeito] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);
  async function pedir(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      setFeito((await api.esqueciSenha(email)).mensagem);
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }
  return (
    <TelaAcesso titulo="Esqueci minha senha" subtitulo="Enviamos um link para você criar uma senha nova.">
      {feito ? <p className="aviso-acesso ok">{feito}</p> : (
        <form className="form-acesso" onSubmit={pedir}>
          <label className="campo"><span>E-mail</span><input type="email" autoComplete="username" required value={email} onChange={(e) => setEmail(e.target.value)} /></label>
          {erro && <ErroAcesso>{erro}</ErroAcesso>}
          <button className="btn btn-pri" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Enviando…" /> : "Enviar link"}</button>
        </form>
      )}
      <div className="links-acesso"><button type="button" className="link-acesso" onClick={aoVoltar}>Voltar para o login</button></div>
    </TelaAcesso>
  );
}

function DefinirSenha({ token: t, aoConcluir }: { token: string; aoConcluir: (aviso: string) => void }) {
  const [info, setInfo] = useState<{ finalidade: string; nome: string; email: string } | null>(null);
  const [invalido, setInvalido] = useState<string | null>(null);
  const [senha, setSenha] = useState("");
  const [confirma, setConfirma] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);
  useEffect(() => {
    api.consultarToken(t).then(setInfo, (e) => setInvalido(textoErro(e)));
  }, [t]);
  async function salvar(e: FormEvent) {
    e.preventDefault();
    if (senha !== confirma) return setErro("As duas senhas não são iguais.");
    setEnviando(true);
    setErro(null);
    try {
      aoConcluir((await api.redefinirSenha(t, senha)).mensagem);
    } catch (err) {
      setErro(textoErro(err));
      setEnviando(false);
    }
  }
  if (invalido) return (
    <TelaAcesso titulo="Link inválido">
      <ErroAcesso>{invalido}</ErroAcesso>
      <button type="button" className="btn btn-pri" onClick={() => aoConcluir("Peça um novo link em \"Esqueci minha senha\".")}>Ir para o login</button>
    </TelaAcesso>
  );
  if (!info) return <div className="centro tela-cheia"><Spinner rotulo="Conferindo o link…" /></div>;
  return (
    <TelaAcesso titulo={info.finalidade === "convite" ? `Bem-vindo, ${info.nome}` : "Criar senha nova"} subtitulo={`Defina a senha de ${info.email}.`}>
      <form className="form-acesso" onSubmit={salvar}>
        <input type="email" hidden readOnly autoComplete="username" value={info.email} />
        <label className="campo"><span>Senha (mínimo 10 caracteres)</span><input type="password" required minLength={10} autoComplete="new-password" value={senha} onChange={(e) => setSenha(e.target.value)} /></label>
        <label className="campo"><span>Repita a senha</span><input type="password" required minLength={10} autoComplete="new-password" value={confirma} onChange={(e) => setConfirma(e.target.value)} /></label>
        {erro && <ErroAcesso>{erro}</ErroAcesso>}
        <button className="btn btn-pri" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Salvando…" /> : "Salvar senha"}</button>
      </form>
    </TelaAcesso>
  );
}

/** Mostra o QR code e confere o primeiro código. Usado no login obrigatório e em Minha conta. */
/** `aoConferir`: o código valeu e o segundo fator já está ativo (os códigos de recuperação
 *  aparecem em seguida); `aoAtivar`: a pessoa guardou os códigos e segue. */
export function ConfigurarSegundoFator({ aoAtivar, aoConferir }: { aoAtivar: () => void; aoConferir?: () => void }) {
  const [inicio, setInicio] = useState<{ segredo: string; uri: string } | null>(null);
  const [qr, setQr] = useState<string | null>(null);
  const [codigo, setCodigo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);
  const [codigos, setCodigos] = useState<string[] | null>(null);

  async function comecar() {
    setErro(null);
    try {
      const i = await api.iniciar2fa();
      setInicio(i);
      const { default: QRCode } = await import("qrcode");
      setQr(await QRCode.toDataURL(i.uri, { margin: 1, width: 200 }));
    } catch (e) {
      setErro(textoErro(e));
    }
  }
  async function ativar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      const r = await api.ativar2fa(codigo);
      setCodigos(r.codigos);
      aoConferir?.();
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }
  if (codigos) return <CodigosRecuperacao codigos={codigos} aoConcluir={aoAtivar} />;
  if (!inicio) return (
    <div className="form-acesso">
      <p className="suave">Você vai precisar de um aplicativo autenticador no celular (Google Authenticator, Microsoft Authenticator, 1Password…).</p>
      {erro && <ErroAcesso>{erro}</ErroAcesso>}
      <button type="button" className="btn btn-pri" onClick={() => void comecar()}>Configurar o segundo fator</button>
    </div>
  );
  return (
    <form className="form-acesso" onSubmit={ativar}>
      <ol className="passos-2fa">
        <li>No aplicativo, adicione uma conta lendo o QR code{qr && <img src={qr} alt="QR code para o aplicativo autenticador" className="qr-2fa" />}
          <small className="suave bloco">Sem câmera? Digite a chave: <code className="mono">{inicio.segredo.replace(/(.{4})/g, "$1 ").trim()}</code></small>
        </li>
        <li>Digite o código de 6 dígitos que aparece no aplicativo.</li>
      </ol>
      <label className="campo"><span>Código</span><input className="codigo-2fa" inputMode="numeric" autoComplete="one-time-code" required value={codigo} onChange={(e) => setCodigo(e.target.value)} /></label>
      {erro && <ErroAcesso>{erro}</ErroAcesso>}
      <button className="btn btn-pri" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Conferindo…" /> : "Ativar"}</button>
    </form>
  );
}

/** Os códigos de recuperação, mostrados uma vez: só segue depois de guardar. */
export function CodigosRecuperacao({ codigos, aoConcluir }: { codigos: string[]; aoConcluir: () => void }) {
  const [guardou, setGuardou] = useState(false);
  const [copiado, setCopiado] = useState(false);
  const texto = `Ledvia: códigos de recuperação do segundo fator\nCada código vale uma vez. Guarde em lugar seguro (gerenciador de senhas ou papel).\n\n${codigos.join("\n")}\n`;
  function baixar() {
    const url = URL.createObjectURL(new Blob([texto], { type: "text/plain" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = "ledvia-codigos-de-recuperacao.txt";
    a.click();
    URL.revokeObjectURL(url);
  }
  return (
    <div className="form-acesso">
      <p><strong>Guarde estes códigos de recuperação.</strong> Se perder o celular, cada um entra uma vez no lugar do código do aplicativo. Eles não aparecem de novo.</p>
      <ul className="codigos-recuperacao" aria-label="Códigos de recuperação">
        {codigos.map((c) => <li key={c} className="mono">{c}</li>)}
      </ul>
      <div className="acoes-linha">
        <button type="button" className="btn btn-sec btn-sm" onClick={() => void navigator.clipboard?.writeText(texto).then(() => setCopiado(true))}>{copiado ? "Copiados" : "Copiar"}</button>
        <button type="button" className="btn btn-sec btn-sm" onClick={baixar}>Baixar .txt</button>
      </div>
      <label className="check"><input type="checkbox" checked={guardou} onChange={(e) => setGuardou(e.target.checked)} /> Guardei os códigos em lugar seguro</label>
      <button type="button" className="btn btn-pri" disabled={!guardou} onClick={aoConcluir}>Continuar</button>
    </div>
  );
}

function CriarEscritorio({ modo, aoEntrar, aoVoltar }: { modo: "primeiro" | "cadastro"; aoEntrar: (u: Usuario) => void; aoVoltar?: () => void }) {
  const [d, setD] = useState({ escritorio: "", nome: "", email: "", senha: "" });
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);
  const campo = (k: keyof typeof d) => (e: { target: { value: string } }) => setD({ ...d, [k]: e.target.value });

  async function criar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      const s = modo === "primeiro" ? await api.configuracaoInicial(d) : await api.cadastro(d);
      guardarToken(s.token);
      aoEntrar(s.usuario);
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }

  return (
    <TelaAcesso titulo={modo === "primeiro" ? "Configurar o escritório" : "Criar conta do escritório"} subtitulo={modo === "primeiro" ? "Primeiro acesso: crie o escritório e o seu usuário de sócio." : "Crie o escritório e o seu usuário de sócio. Os dados de cada escritório ficam isolados."}>
      <form className="form-acesso" onSubmit={criar}>
        <label className="campo"><span>Nome do escritório</span><input required value={d.escritorio} onChange={campo("escritorio")} /></label>
        <label className="campo"><span>Seu nome</span><input required autoComplete="name" value={d.nome} onChange={campo("nome")} /></label>
        <label className="campo"><span>E-mail</span><input type="email" required autoComplete="username" value={d.email} onChange={campo("email")} /></label>
        <label className="campo"><span>Senha (mínimo 10 caracteres)</span><input type="password" required minLength={10} autoComplete="new-password" value={d.senha} onChange={campo("senha")} /></label>
        {erro && <ErroAcesso>{erro}</ErroAcesso>}
        <button className="btn btn-pri" type="submit" disabled={enviando}>{enviando ? <Spinner rotulo="Criando…" /> : "Criar escritório"}</button>
      </form>
      {aoVoltar && <div className="links-acesso"><button type="button" className="link-acesso" onClick={aoVoltar}>Já tenho conta</button></div>}
    </TelaAcesso>
  );
}
