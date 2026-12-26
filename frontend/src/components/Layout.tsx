import { Suspense, useEffect, useState } from "react";
import { Navigate, NavLink, Outlet, useLocation } from "react-router-dom";
import { Falha } from "./Falha";
import { useEstado } from "../estado";
import { Icone } from "./Icone";
import { BoasVindas } from "./BoasVindas";
import { CaixaErro, Spinner } from "./ui";
import { Assinatura } from "./Marca";
import { useAcesso } from "./Acesso";

const DEMO = import.meta.env.VITE_DEMO === "1";
/** Versão no navegador: planilha → motor (WebAssembly) + IA do Claude de quem abre. */
const LOCAL = import.meta.env.VITE_LOCAL === "1";
const SO_SERVIDOR = new Set(["/saude-dados", "/fila", "/pendencias", "/equipe", "/agentes", "/piloto", "/oportunidades", "/diagnostico", "/memoria", "/notas"]);

type ItemMenu = { para: string; rotulo: string; icone: string; soSocio?: boolean; soEscritorio?: boolean };

/** O menu segue a ordem do trabalho: a carteira, o cliente escolhido, o fechamento, os dados e o escritório. */
const SECOES: { titulo: string; itens: ItemMenu[] }[] = [
  {
    titulo: "Carteira",
    itens: [
      { para: "/carteira", rotulo: "Carteira", icone: "carteira", soEscritorio: true },
      { para: "/oportunidades", rotulo: "Oportunidades", icone: "oportunidade", soEscritorio: true },
      { para: "/fila", rotulo: "Fila de fechamentos", icone: "conferido", soEscritorio: true },
    ],
  },
  {
    titulo: "Análise do cliente",
    itens: [
      { para: "/", rotulo: "Painel", icone: "painel" },
      { para: "/assistente", rotulo: "Assistente", icone: "assistente" },
      { para: "/diagnostico", rotulo: "Diagnóstico do cliente", icone: "imprimir", soEscritorio: true },
      { para: "/fpa", rotulo: "FP&A", icone: "fpa" },
      { para: "/cenarios", rotulo: "Impostos e cenários", icone: "imposto" },
    ],
  },
  {
    titulo: "Fechamento do mês",
    itens: [
      { para: "/pendencias", rotulo: "Pendências", icone: "alerta" },
      { para: "/checklist", rotulo: "Checklist", icone: "checklist", soEscritorio: true },
      { para: "/ajustes", rotulo: "Ajustes", icone: "ajuste", soEscritorio: true },
      { para: "/papeis", rotulo: "Papéis de trabalho", icone: "pasta", soEscritorio: true },
      { para: "/fechamento", rotulo: "Fechamento", icone: "fechamento" },
    ],
  },
  {
    titulo: "Dados e contabilidade",
    itens: [
      { para: "/fontes", rotulo: "Fontes de dados", icone: "fontes" },
      { para: "/saude-dados", rotulo: "Saúde dos dados", icone: "conferido", soEscritorio: true },
      { para: "/notas", rotulo: "Notas fiscais", icone: "xml", soEscritorio: true },
      { para: "/contabilidade", rotulo: "Contabilidade", icone: "livro", soEscritorio: true },
      { para: "/plano-contas", rotulo: "Plano de contas", icone: "plano", soEscritorio: true },
    ],
  },
  {
    titulo: "Escritório",
    itens: [
      { para: "/agentes", rotulo: "Agentes", icone: "agente", soEscritorio: true },
      { para: "/memoria", rotulo: "Memória", icone: "memoria", soEscritorio: true },
      { para: "/formulas", rotulo: "Como calculamos", icone: "formula" },
      { para: "/piloto", rotulo: "Piloto", icone: "piloto", soSocio: true },
      { para: "/equipe", rotulo: "Equipe e acesso", icone: "equipe", soSocio: true },
    ],
  },
];

/** Na demonstração, quem visita vê primeiro as telas que contam a história; o resto fica a um toque. */
const VISITA: Record<"escritorio" | "cliente", string[]> = {
  escritorio: ["/oportunidades", "/fechamento", "/fpa", "/fila", "/agentes"],
  cliente: ["/", "/fechamento", "/fpa", "/pendencias"],
};

const PAPEL: Record<string, string> = { socio: "Sócio", analista: "Analista", cliente: "Cliente" };

export function Layout() {
  const { clientes, carregandoClientes, erroClientes, recarregarClientes, selecao, selecionar, saude, erroSaude } = useEstado();
  const { usuario, sair } = useAcesso();
  const ehCliente = usuario.papel === "cliente";
  const local = useLocation();
  const noAssistente = local.pathname.startsWith("/assistente");
  // no celular o menu fica recolhido; abre pelo botão e fecha ao trocar de página
  const [menuAberto, setMenuAberto] = useState(false);
  useEffect(() => setMenuAberto(false), [local.pathname]);
  const [todasAsTelas, setTodasAsTelas] = useState(!DEMO);

  const secoes = SECOES.map((sec) => ({
    ...sec,
    itens: sec.itens.filter((n) => (!LOCAL || !SO_SERVIDOR.has(n.para)) && (!n.soSocio || usuario.papel === "socio") && (!n.soEscritorio || !ehCliente)),
  })).filter((sec) => sec.itens.length > 0);
  const doPapel = secoes.flatMap((sec) => sec.itens);
  const visita = VISITA[ehCliente ? "cliente" : "escritorio"];
  // a tela aberta continua no menu mesmo fora da lista curta
  const curta = [...visita.flatMap((p) => doPapel.filter((n) => n.para === p)), ...doPapel.filter((n) => n.para === local.pathname && !visita.includes(n.para))];
  // o cliente final e a lista curta da demonstração têm poucas telas: vão sem os títulos das seções
  const comTitulo = todasAsTelas && !ehCliente;
  const menu = todasAsTelas ? secoes : [{ titulo: "", itens: curta }];

  let conteudo;
  if (carregandoClientes && clientes.length === 0) {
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
  } else if (clientes.length === 0 && !(LOCAL && local.pathname === "/fontes")) {
    conteudo = LOCAL ? (
      <Navigate to="/fontes" replace />
    ) : ehCliente ? (
      <div className="pagina"><h1>Ledvia</h1><p className="suave">Sua empresa ainda não está disponível. Fale com o seu escritório.</p></div>
    ) : (
      <BoasVindas />
    );
  } else {
    conteudo = (
      // trocar de página limpa uma falha da anterior
      <Falha key={local.pathname}>
        <Suspense fallback={<div className="carregando-pagina" aria-busy="true" />}>
          <Outlet />
        </Suspense>
      </Falha>
    );
  }

  return (
    <div className="app">
      <aside className={`lateral${menuAberto ? " aberta" : ""}`}>
        <div className="lateral-topo">
          <div className="marca">
            <Assinatura tom="branco" />
            <small>IA para escritórios contábeis</small>
          </div>
          <button type="button" className="btn-menu" aria-expanded={menuAberto} aria-controls="menu-lateral" onClick={() => setMenuAberto((a) => !a)}>
            <Icone nome={menuAberto ? "fechar" : "menu"} tamanho={18} />
            <span>{menuAberto ? "Fechar" : "Menu"}</span>
          </button>
        </div>
        <div className="lateral-corpo" id="menu-lateral">

        <label className="seletor-cliente">
          <span>Cliente</span>
          <select
            value={selecao === null ? "" : String(selecao)}
            onChange={(e) => selecionar(e.target.value === "todos" ? "todos" : Number(e.target.value))}
            disabled={clientes.length === 0}
          >
            {clientes.length === 0 && <option value="">Nenhum cliente</option>}
            {clientes.length > 0 && !ehCliente && <option value="todos">Todos os clientes (escritório)</option>}
            {clientes.map((c) => (
              <option key={c.id} value={c.id}>
                {c.nome}
              </option>
            ))}
          </select>
          {selecao === "todos" && !noAssistente && (
            <small className="dica">A visão do escritório vale para o Painel (carteira) e o Assistente. Escolha um cliente para as demais telas.</small>
          )}
        </label>

        <nav className="nav" aria-label="Principal">
          {menu.map((sec) => (
            <div key={sec.titulo} className="nav-secao" {...(!comTitulo ? {} : { role: "group", "aria-label": sec.titulo })}>
              {comTitulo && <span className="nav-titulo" aria-hidden="true">{sec.titulo}</span>}
              {sec.itens.map((n) => (
                <NavLink key={n.para} to={n.para} end={n.para === "/"} onClick={() => setMenuAberto(false)} className={({ isActive }) => `nav-item${isActive ? " ativo" : ""}`}>
                  <Icone nome={n.icone} />
                  <span>{LOCAL && n.para === "/fontes" ? "Enviar planilha" : n.rotulo}</span>
                </NavLink>
              ))}
            </div>
          ))}
          {DEMO && (
            <button type="button" className="nav-item nav-mais" aria-expanded={todasAsTelas} onClick={() => setTodasAsTelas((v) => !v)}>
              {todasAsTelas ? "Mostrar só o principal" : `Ver as ${doPapel.length} telas`}
            </button>
          )}
        </nav>

        <div className="lateral-rodape">
          <div className="usuario-atual">
            <span className="usuario-nome">{usuario.nome}</span>
            <small>{PAPEL[usuario.papel]} · {usuario.escritorio}</small>
            {!LOCAL && <span className="usuario-acoes">
              <NavLink to="/conta" className="btn-sair">Minha conta</NavLink>
              <button type="button" className="btn-sair" onClick={sair}>Sair</button>
            </span>}
          </div>
          {saude ? (
            <span className="status-servidor">
              <span className={`ponto ${saude.ia_configurada ? "ponto-ok" : "ponto-aviso"}`} aria-hidden="true" />
              {saude.ia_configurada ? `IA ativa · ${saude.modelo}` : LOCAL ? "IA indisponível · textos por regras" : DEMO ? "Demonstração · textos em modo regras" : "IA não configurada"}
            </span>
          ) : erroSaude ? (
            <span className="status-servidor">
              <span className="ponto ponto-erro" aria-hidden="true" />
              Servidor indisponível
            </span>
          ) : null}
        </div>
        </div>
      </aside>

      <main className="principal">
        {saude && !saude.ia_configurada && !DEMO && !LOCAL && (
          <div className="banner" role="status">
            <Icone nome="alerta" />
            <span>
              <strong>IA não configurada</strong> — defina <code>ANTHROPIC_API_KEY</code> ou rode <code>ant auth login</code> no servidor.
              Fechamento funciona em modo regras.
            </span>
          </div>
        )}
        {conteudo}
      </main>
    </div>
  );
}
