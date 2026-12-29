import { Suspense, useEffect, useRef, useState } from "react";
import { Link, Navigate, NavLink, Outlet, useLocation, useNavigate } from "react-router-dom";
import { Falha } from "./Falha";
import { useEstado } from "../estado";
import { Icone } from "./Icone";
import { BoasVindas } from "./BoasVindas";
import { CaixaErro, Modal, Spinner } from "./ui";
import { EDITA_CADASTRO, EditarCliente } from "./NovoCliente";
import { faltaNoCadastro } from "../cadastro";
import { Assinatura } from "./Marca";
import { useAcesso } from "./Acesso";
import { CLIENTE_FINAL, DO_CLIENTE, ESCRITORIO, grupoDe, visiveis, type Grupo } from "./navegacao";
import { BookOpen, Building2, Calculator, ChartLine, FileCheck2, FolderOpen, Home, LayoutDashboard, MessageCircleQuestion, Receipt, Send, Sparkles, Users, type LucideIcon } from "lucide-react";

/** Ícone de cada grupo do menu, pelo rótulo (o texto continua o mesmo). */
const ICONE_GRUPO: Record<string, LucideIcon> = {
  Carteira: Users, Fechamentos: FileCheck2, Oportunidades: Sparkles, "Escritório": Building2,
  Resumo: LayoutDashboard, Fechamento: FileCheck2, Impostos: Receipt, Planejamento: ChartLine, Contabilidade: BookOpen, Documentos: FolderOpen,
  "Meu mês": Home, Pagar: Calculator, Pedidos: Send, Perguntar: MessageCircleQuestion,
};
function IconeGrupo({ rotulo, tamanho = 16 }: { rotulo: string; tamanho?: number }) {
  const C = ICONE_GRUPO[rotulo];
  return C ? <C size={tamanho} strokeWidth={1.75} aria-hidden className="icone" /> : null;
}

const DEMO = import.meta.env.VITE_DEMO === "1";
/** Versão no navegador: planilha → motor (WebAssembly) + IA do Claude de quem abre. */
const LOCAL = import.meta.env.VITE_LOCAL === "1";

const PAPEL: Record<string, string> = { socio: "Sócio", analista: "Analista", cliente: "Cliente" };
const semAcento = (t: string) => t.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();

/** Abre um cliente pelo nome, de qualquer tela. */
function BuscaCliente({ aoAbrir }: { aoAbrir: (id: number) => void }) {
  const { clientes } = useEstado();
  const [q, setQ] = useState("");
  const [aberta, setAberta] = useState(false);
  const caixa = useRef<HTMLDivElement>(null);
  const achados = clientes.filter((c) => semAcento(c.nome).includes(semAcento(q.trim())));
  function abrir(id: number) {
    setQ("");
    setAberta(false);
    (document.activeElement as HTMLElement | null)?.blur();
    aoAbrir(id);
  }
  return (
    <div
      className="busca"
      ref={caixa}
      onBlur={(e) => !caixa.current?.contains(e.relatedTarget as Node | null) && setAberta(false)}
      onKeyDown={(e) => e.key === "Escape" && setAberta(false)}
    >
      <input
        type="search"
        placeholder="Abrir cliente"
        aria-label="Abrir cliente pelo nome"
        value={q}
        onFocus={() => setAberta(true)}
        onChange={(e) => {
          setQ(e.target.value);
          setAberta(true);
        }}
        onKeyDown={(e) => e.key === "Enter" && achados[0] && abrir(achados[0].id)}
      />
      {aberta && (
        <ul className="busca-lista">
          {achados.length === 0 && <li className="suave">Nenhum cliente com esse nome</li>}
          {achados.map((c) => (
            <li key={c.id}>
              <button type="button" onClick={() => abrir(c.id)}>{c.nome}</button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function MenuUsuario({ ehCliente }: { ehCliente: boolean }) {
  const { usuario, sair } = useAcesso();
  const { saude, erroSaude } = useEstado();
  const estado = saude
    ? saude.ia_configurada ? "IA ligada" : DEMO ? "Demonstração: textos por regras" : LOCAL ? "IA indisponível: textos por regras" : "IA não configurada"
    : erroSaude ? "Servidor indisponível" : null;
  return (
    <details className="menu-usuario">
      <summary>{usuario.nome}</summary>
      <div className="menu-usuario-corpo">
        <p><strong>{usuario.escritorio}</strong><small className="suave bloco">{PAPEL[usuario.papel]}{estado && ` · ${estado}`}</small></p>
        {!LOCAL && <Link to="/conta">Minha conta</Link>}
        {ehCliente && <Link to="/formulas">Como calculamos</Link>}
        {!LOCAL && <button type="button" onClick={sair}>Sair</button>}
      </div>
    </details>
  );
}

/** Telas do mesmo grupo, em abas de segundo nível. Uma só não precisa de aba. */
function Telas({ grupo }: { grupo: Grupo | undefined }) {
  if (!grupo || grupo.telas.length < 2) return null;
  return (
    <nav className="telas" aria-label={grupo.rotulo}>
      {grupo.telas.map((t) => (
        <NavLink key={t.para} to={t.para} end>{t.rotulo}</NavLink>
      ))}
    </nav>
  );
}

/** Telas do escritório que já servem antes do primeiro cliente (convidar a equipe, ligar o segundo fator…). */
const SEM_CLIENTE = new Set(["/equipe", "/marca-relatorio", "/conta", "/piloto", "/memoria", "/formulas"]);

export function Layout() {
  const { clientes, carregandoClientes, erroClientes, recarregarClientes, cliente, selecionar, saude } = useEstado();
  const { usuario } = useAcesso();
  const ehCliente = usuario.papel === "cliente";
  const socio = usuario.papel === "socio";
  const { pathname } = useLocation();
  const navegar = useNavigate();
  // no celular o menu do escritório fica recolhido; fecha ao trocar de página
  const [editando, setEditando] = useState(false);
  // cadastro salvo: a página aberta busca os números de novo
  const [edicoes, setEdicoes] = useState(0);
  const [menuAberto, setMenuAberto] = useState(false);
  useEffect(() => setMenuAberto(false), [pathname]);
  // no celular as abas rolam de lado: a aberta precisa estar à vista, senão a pessoa não sabe onde está
  useEffect(() => {
    document.querySelectorAll(".sub .abas .ativo, .sub .telas .active").forEach((a) => {
      const faixa = a.parentElement;
      if (faixa && faixa.scrollWidth > faixa.clientWidth) faixa.scrollLeft = (a as HTMLElement).offsetLeft - faixa.offsetLeft - 16;
    });
  }, [pathname, cliente?.id, clientes.length]);

  const principal = visiveis(ehCliente ? CLIENTE_FINAL : ESCRITORIO, socio, LOCAL);
  const abas = ehCliente ? [] : visiveis(DO_CLIENTE, socio, LOCAL);
  const grupo = grupoDe(principal, pathname);
  const aba = grupoDe(abas, pathname);

  function abrirCliente(id: number) {
    selecionar(id);
    navegar(aba ? pathname : "/resumo");
  }

  // a Carteira busca os próprios números: não espera a lista de clientes para começar
  const naoEspera = !LOCAL && !ehCliente && (pathname === "/" || pathname === "/carteira");
  let conteudo;
  if (carregandoClientes && clientes.length === 0 && !naoEspera) {
    conteudo = (
      <div className="centro">
        <Spinner rotulo="Carregando clientes…" />
      </div>
    );
  } else if (erroClientes && clientes.length === 0) {
    conteudo = (
      <div className="pagina">
        <h1>Ledvia</h1>
        <CaixaErro mensagem={erroClientes} aoTentar={() => void recarregarClientes()} />
      </div>
    );
  } else if (!carregandoClientes && clientes.length === 0 && !(LOCAL ? pathname === "/fontes" : !ehCliente && SEM_CLIENTE.has(pathname))) {
    conteudo = LOCAL ? (
      <Navigate to="/fontes" replace />
    ) : ehCliente ? (
      <div className="pagina"><h1>Ledvia</h1><p className="suave">Sua empresa ainda não está disponível. Fale com o seu escritório.</p></div>
    ) : pathname === "/" ? (
      // sai do início antes: ao chegar o primeiro cliente, o redirecionamento de "/" para a carteira atropelaria o próximo passo
      <Navigate to="/carteira" replace />
    ) : (
      <BoasVindas />
    );
  } else {
    conteudo = (
      // trocar de página limpa uma falha da anterior
      <Falha key={`${pathname}|${edicoes}`}>
        <Suspense fallback={<div className="carregando-pagina" aria-busy="true" />}>
          <Outlet />
        </Suspense>
      </Falha>
    );
  }

  return (
    <div className={`app${ehCliente ? " app-cliente" : ""}`}>
      <header className="topo">
        <Link to={ehCliente ? "/" : "/carteira"} className="topo-marca"><Assinatura /></Link>
        {!ehCliente && (
          <button type="button" className="btn-menu" aria-expanded={menuAberto} aria-controls="menu-principal" onClick={() => setMenuAberto((a) => !a)}>
            <Icone nome={menuAberto ? "fechar" : "menu"} tamanho={18} />
            <span>{menuAberto ? "Fechar" : "Menu"}</span>
          </button>
        )}
        <div className={`topo-corpo${menuAberto ? " aberto" : ""}`} id="menu-principal">
          <nav className="topo-nav" aria-label="Principal">
            {principal.map((g) => (
              <Link key={g.rotulo} to={g.telas[0].para} className={g === grupo ? "ativo" : ""} aria-current={g === grupo ? "page" : undefined}>
                <IconeGrupo rotulo={g.rotulo} tamanho={ehCliente ? 20 : 16} />
                <span>{g.rotulo}</span>
              </Link>
            ))}
          </nav>
          <div className="topo-direita">
            {!ehCliente && <BuscaCliente aoAbrir={abrirCliente} />}
            {!ehCliente && <NavLink to="/assistente" className="topo-perguntar"><MessageCircleQuestion size={16} strokeWidth={1.75} aria-hidden className="icone" /> Perguntar</NavLink>}
            {ehCliente && cliente && <span className="topo-empresa">{cliente.nome}</span>}
            <MenuUsuario key={pathname} ehCliente={ehCliente} />
          </div>
        </div>
      </header>

      {aba && cliente ? (
        <div className="sub nao-imprimir">
          <div className="sub-topo">
            <span className="sub-cliente">{cliente.nome}</span>
            {EDITA_CADASTRO && <button type="button" className="link" onClick={() => setEditando(true)}>Editar cadastro</button>}
            {EDITA_CADASTRO && faltaNoCadastro(cliente) && (
              <button type="button" className="sub-falta" onClick={() => setEditando(true)}><Icone nome="info" tamanho={16} /> {faltaNoCadastro(cliente)}</button>
            )}
          </div>
          <nav className="abas" aria-label={`Telas de ${cliente.nome}`}>
            {abas.map((g) => (
              <Link key={g.rotulo} to={g.telas[0].para} className={g === aba ? "ativo" : ""} aria-current={g === aba ? "page" : undefined}><IconeGrupo rotulo={g.rotulo} />{g.rotulo}</Link>
            ))}
          </nav>
          <Telas grupo={aba} />
        </div>
      ) : (
        grupo && grupo.telas.length > 1 && <div className="sub sub-leve nao-imprimir"><Telas grupo={grupo} /></div>
      )}

      {editando && cliente && (
        <Modal titulo="Editar cadastro" aoFechar={() => setEditando(false)}>
          <EditarCliente cliente={cliente} aoSalvar={() => { setEditando(false); setEdicoes((n) => n + 1); }} />
        </Modal>
      )}

      <main className="principal">
        {saude && !saude.ia_configurada && !DEMO && !LOCAL && !ehCliente && (
          <p className="banner" role="status">
            <Icone nome="info" tamanho={16} />
            <span><strong>A IA está desligada neste servidor.</strong> Os cálculos funcionam normalmente; os textos saem por regras.</span>
          </p>
        )}
        {conteudo}
      </main>
    </div>
  );
}
