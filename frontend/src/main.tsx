import { lazy, Suspense, useState, type ComponentType, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter, MemoryRouter, Navigate, Route, Routes } from "react-router-dom";
import { BarraDemo, DEMO, papelDemo } from "./demo/mock";
import { redeOcupada } from "./api";
import { ProvedorEstado } from "./estado";
import { token } from "./sessao";
import { LOCAL, instalarServidorLocal } from "./local/servidor";
import { Layout } from "./components/Layout";
import { Portao, useAcesso } from "./components/Acesso";
import { Falha } from "./components/Falha";
import { instalarRelatorioDeErros } from "./erros";
import "@fontsource-variable/geist";
import "@fontsource/ibm-plex-mono/400.css";
import "./estilos.css";

// Cada página é um pedaço separado, baixado só quando precisa. Para não piscar a tela de
// "carregando", com sessão guardada a página aberta começa a baixar já na partida e as
// outras depois, em segundo plano, uma por vez e só com a rede livre: todas juntas passavam na
// frente dos dados da tela aberta. Quando o pedaço já chegou, a tela abre na hora.
type Carregador = () => Promise<ComponentType>;
const precarregadas: Carregador[] = [];
function pagina(rota: string, carregar: Carregador): ComponentType {
  let Pronta: ComponentType | null = null;
  let pendente: Promise<ComponentType> | null = null;
  const buscar = () => (pendente ??= carregar().then((c) => (Pronta = c)));
  const Preguicosa = lazy(() => buscar().then((c) => ({ default: c })));
  // quem abre o endereço raiz vai para "Meu mês" (cliente) ou para a Carteira (escritório)
  const aberta = typeof location === "undefined" ? null : location.pathname.replace(/\/$/, "");
  if (token() && (aberta === rota.replace(/\/$/, "") || (aberta === "" && rota === "/carteira"))) void buscar();
  else precarregadas.push(buscar);
  return function Pagina() {
    return Pronta ? <Pronta /> : <Preguicosa />;
  };
}
async function precarregar() {
  for (const buscar of precarregadas) {
    while (redeOcupada()) await new Promise((r) => setTimeout(r, 100));
    await buscar().catch(() => undefined);
  }
}
if (typeof window !== "undefined") {
  // na página pública de resposta (/r/…), nada do resto do app é baixado
  if (!location.pathname.startsWith("/r/"))
    window.addEventListener("load", () => setTimeout(() => void precarregar(), 200));
}
// A ordem é a da fila de download: primeiro o caminho do trabalho, por último a mais pesada.
const Carteira = pagina("/carteira", () => import("./pages/Carteira").then((m) => m.Carteira));
const ImportarCarteira = pagina("/importar-carteira", () => import("./pages/ImportarCarteira").then((m) => m.ImportarCarteira));
const Painel = pagina("/resumo", () => import("./pages/Painel").then((m) => m.Painel));
const Fechamento = pagina("/fechamento", () => import("./pages/Fechamento").then((m) => m.Fechamento));
const FilaFechamentos = pagina("/fila", () => import("./pages/FilaFechamentos").then((m) => m.FilaFechamentos));
const Obrigacoes = pagina("/obrigacoes", () => import("./pages/Obrigacoes").then((m) => m.Obrigacoes));
const Pgdas = pagina("/pgdas", () => import("./pages/Pgdas").then((m) => m.Pgdas));
const Honorarios = pagina("/honorarios", () => import("./pages/Honorarios").then((m) => m.Honorarios));
const Importar = pagina("/fontes", () => import("./pages/Importar").then((m) => m.Importar));
const MeuMes = pagina("/", () => import("./pages/MeuMes").then((m) => m.MeuMes));
const DiaADia = pagina("/dia-a-dia", () => import("./pages/DiaADia").then((m) => m.DiaADia));
const Pagar = pagina("/pagar", () => import("./pages/Pagar").then((m) => m.Pagar));
const Fontes = pagina("/fontes", () => import("./pages/Fontes").then((m) => m.Fontes));
const Fpa = pagina("/fpa", () => import("./pages/Fpa").then((m) => m.Fpa));
const Formulas = pagina("/formulas", () => import("./pages/Formulas").then((m) => m.Formulas));
const Equipe = pagina("/equipe", () => import("./pages/Equipe").then((m) => m.Equipe));
const Marca = pagina("/marca-relatorio", () => import("./pages/Marca").then((m) => m.Marca));
const Papeis = pagina("/papeis", () => import("./pages/Papeis").then((m) => m.Papeis));
const Ajustes = pagina("/ajustes", () => import("./pages/Ajustes").then((m) => m.Ajustes));
const Checklist = pagina("/checklist", () => import("./pages/Checklist").then((m) => m.Checklist));
const Contabilidade = pagina("/contabilidade", () => import("./pages/Contabilidade").then((m) => m.Contabilidade));
const PlanoContas = pagina("/plano-contas", () => import("./pages/PlanoContas").then((m) => m.PlanoContas));
const Conta = pagina("/conta", () => import("./pages/Conta").then((m) => m.Conta));
const Pendencias = pagina("/pendencias", () => import("./pages/Pendencias").then((m) => m.Pendencias));
const Agentes = pagina("/agentes", () => import("./pages/Agentes").then((m) => m.Agentes));
const Piloto = pagina("/piloto", () => import("./pages/Piloto").then((m) => m.Piloto));
const Oportunidades = pagina("/oportunidades", () => import("./pages/Oportunidades").then((m) => m.Oportunidades));
const Afetados = pagina("/afetados", () => import("./pages/Afetados").then((m) => m.Afetados));
const Diagnostico = pagina("/diagnostico", () => import("./pages/Diagnostico").then((m) => m.Diagnostico));
const Memoria = pagina("/memoria", () => import("./pages/Memoria").then((m) => m.Memoria));
const Notas = pagina("/notas", () => import("./pages/Notas").then((m) => m.Notas));
const SaudeDados = pagina("/saude-dados", () => import("./pages/SaudeDados").then((m) => m.SaudeDados));
const Cenarios = pagina("/cenarios", () => import("./pages/Cenarios").then((m) => m.Cenarios));
const Assistente = pagina("/assistente", () => import("./pages/Assistente").then((m) => m.Assistente));

/** A entrada de cada um: o cliente vê o próprio mês; o escritório, a carteira. */
function Inicio() {
  const ehCliente = useAcesso().usuario.papel === "cliente";
  return ehCliente ? <MeuMes /> : <Navigate to={LOCAL ? "/resumo" : "/carteira"} replace />;
}
function SoCliente({ children }: { children: ReactNode }) {
  return useAcesso().usuario.papel === "cliente" ? children : <Navigate to="/" replace />;
}
function SoEscritorio({ children }: { children: ReactNode }) {
  return useAcesso().usuario.papel === "cliente" ? <Navigate to="/" replace /> : children;
}

if (LOCAL) instalarServidorLocal();

// Sem StrictMode de propósito: o duplo efeito em dev abortaria o fluxo SSE do assistente.
// Na demonstração publicada (página embutida), as rotas ficam em memória.
// A demonstração do escritório abre em Oportunidades ("encontramos R$ X"); a do cliente, em Meu mês.
function Roteador({ children, papel }: { children: ReactNode; papel: string }) {
  if (DEMO) return <MemoryRouter initialEntries={[papel === "cliente" ? "/" : "/oportunidades"]}>{children}</MemoryRouter>;
  return LOCAL ? <MemoryRouter>{children}</MemoryRouter> : <BrowserRouter>{children}</BrowserRouter>;
}

// Link de resposta de um pedido (WhatsApp/e-mail): página pública, sem login e sem o resto do app.
const ResponderPedido = lazy(() => import("./pages/ResponderPedido").then((m) => ({ default: m.ResponderPedido })));
const LINK_RESPOSTA = !DEMO && !LOCAL && typeof location !== "undefined" ? /^\/r\/([0-9a-f]{64})\/?$/.exec(location.pathname)?.[1] : undefined;

function App() {
  const [papel, setPapel] = useState(papelDemo());
  if (LINK_RESPOSTA)
    return (
      <Suspense fallback={null}>
        <ResponderPedido token={LINK_RESPOSTA} />
      </Suspense>
    );
  return (
    <>
      {DEMO && <BarraDemo papel={papel} aoTrocar={setPapel} />}
      <Roteador key={papel} papel={papel}>
    <Portao>
    <ProvedorEstado>
      <Routes>
        <Route element={<Layout />}>
          <Route index element={<Inicio />} />
          <Route path="resumo" element={<SoEscritorio><Painel /></SoEscritorio>} />
          {!LOCAL && <Route path="dia-a-dia" element={<DiaADia />} />}
          <Route path="pagar" element={<SoCliente><Pagar /></SoCliente>} />
          <Route path="assistente" element={<Assistente />} />
          <Route path="fechamento" element={<Fechamento />} />
          <Route path="fpa" element={<Fpa />} />
          <Route path="fontes" element={LOCAL ? <Importar /> : <Fontes />} />
          <Route path="formulas" element={<Formulas />} />
          <Route path="equipe" element={<Equipe />} />
          <Route path="marca-relatorio" element={LOCAL ? <Navigate to="/" replace /> : <Marca />} />
          <Route path="plano-contas" element={<PlanoContas />} />
          <Route path="contabilidade" element={<Contabilidade />} />
          <Route path="checklist" element={<Checklist />} />
          <Route path="papeis" element={<Papeis />} />
          <Route path="ajustes" element={<Ajustes />} />
          <Route path="carteira" element={<SoEscritorio><Carteira /></SoEscritorio>} />
          {!LOCAL && <Route path="importar-carteira" element={<SoEscritorio><ImportarCarteira /></SoEscritorio>} />}
          <Route path="oportunidades" element={<SoEscritorio><Oportunidades /></SoEscritorio>} />
          <Route path="afetados" element={<SoEscritorio><Afetados /></SoEscritorio>} />
          <Route path="diagnostico" element={<Diagnostico />} />
          <Route path="conta" element={<Conta />} />
          <Route path="fila" element={<SoEscritorio><FilaFechamentos /></SoEscritorio>} />
          <Route path="obrigacoes" element={<SoEscritorio><Obrigacoes /></SoEscritorio>} />
          {!LOCAL && <Route path="pgdas" element={<SoEscritorio><Pgdas /></SoEscritorio>} />}
          {!LOCAL && <Route path="honorarios" element={<SoEscritorio><Honorarios /></SoEscritorio>} />}
          <Route path="pendencias" element={<Pendencias />} />
          <Route path="notas" element={<SoEscritorio><Notas /></SoEscritorio>} />
          <Route path="cenarios" element={<Cenarios />} />
          <Route path="agentes" element={<SoEscritorio><Agentes /></SoEscritorio>} />
          <Route path="piloto" element={<SoEscritorio><Piloto /></SoEscritorio>} />
          <Route path="memoria" element={<SoEscritorio><Memoria /></SoEscritorio>} />
          <Route path="saude-dados" element={<SoEscritorio><SaudeDados /></SoEscritorio>} />
          <Route path="*" element={<Navigate to="/" replace />} />
        </Route>
      </Routes>
    </ProvedorEstado>
    </Portao>
      </Roteador>
    </>
  );
}

instalarRelatorioDeErros();
createRoot(document.getElementById("root")!).render(
  <Falha>
    <App />
  </Falha>,
);
