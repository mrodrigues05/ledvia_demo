import { useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter, MemoryRouter, Navigate, Route, Routes } from "react-router-dom";
import { BarraDemo, DEMO, papelDemo } from "./demo/mock";
import { ProvedorEstado } from "./estado";
import { LOCAL, instalarServidorLocal } from "./local/servidor";
import { Importar } from "./pages/Importar";
import { Layout } from "./components/Layout";
import { Painel } from "./pages/Painel";
import { Assistente } from "./pages/Assistente";
import { Fechamento } from "./pages/Fechamento";
import { Fontes } from "./pages/Fontes";
import { Fpa } from "./pages/Fpa";
import { Formulas } from "./pages/Formulas";
import { Equipe } from "./pages/Equipe";
import { PlanoContas } from "./pages/PlanoContas";
import { Carteira } from "./pages/Carteira";
import { Conta } from "./pages/Conta";
import { FilaFechamentos } from "./pages/FilaFechamentos";
import { Pendencias } from "./pages/Pendencias";
import { Agentes } from "./pages/Agentes";
import { Piloto } from "./pages/Piloto";
import { Cenarios } from "./pages/Cenarios";
import { Portao } from "./components/Acesso";
import "@fontsource-variable/plus-jakarta-sans";
import "@fontsource/ibm-plex-mono/400.css";
import "./estilos.css";

if (LOCAL) instalarServidorLocal();

// Sem StrictMode de propósito: o duplo efeito em dev abortaria o fluxo SSE do assistente.
// Na demonstração publicada (página embutida), as rotas ficam em memória.
function Roteador({ children }: { children: ReactNode }) {
  return DEMO || LOCAL ? <MemoryRouter>{children}</MemoryRouter> : <BrowserRouter>{children}</BrowserRouter>;
}

function App() {
  const [papel, setPapel] = useState(papelDemo());
  return (
    <>
      {DEMO && <BarraDemo papel={papel} aoTrocar={setPapel} />}
      <Roteador key={papel}>
    <Portao>
    <ProvedorEstado>
      <Routes>
        <Route element={<Layout />}>
          <Route index element={<Painel />} />
          <Route path="assistente" element={<Assistente />} />
          <Route path="fechamento" element={<Fechamento />} />
          <Route path="fpa" element={<Fpa />} />
          <Route path="fontes" element={LOCAL ? <Importar /> : <Fontes />} />
          <Route path="formulas" element={<Formulas />} />
          <Route path="equipe" element={<Equipe />} />
          <Route path="plano-contas" element={<PlanoContas />} />
          <Route path="carteira" element={<Carteira />} />
          <Route path="conta" element={<Conta />} />
          <Route path="fila" element={<FilaFechamentos />} />
          <Route path="pendencias" element={<Pendencias />} />
          <Route path="cenarios" element={<Cenarios />} />
          <Route path="agentes" element={<Agentes />} />
          <Route path="piloto" element={<Piloto />} />
          <Route path="*" element={<Navigate to="/" replace />} />
        </Route>
      </Routes>
    </ProvedorEstado>
    </Portao>
      </Roteador>
    </>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
