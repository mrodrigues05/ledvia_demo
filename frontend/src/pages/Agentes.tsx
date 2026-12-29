// Agentes do escritório: o que a IA fez, o que ela propõe e as rotinas.
import { useState } from "react";
import { PrepararMes } from "../components/agentes/PrepararMes";
import { PropostasPendentes } from "../components/agentes/Propostas";
import { RegistroIa } from "../components/agentes/RegistroIa";
import { Rotinas } from "../components/agentes/Rotinas";

export function Agentes() {
  // depois de um preparo, a lista de propostas recarrega
  const [versao, setVersao] = useState(0);
  return (
    <div className="pagina acab">
      <header className="pagina-cab">
        <div>
          <h1>Propostas e rotinas</h1>
          <p className="suave">O que a IA fez por você, quanto custou e o que ela sugere. Toda conta continua sendo do motor.</p>
        </div>
      </header>
      <PropostasPendentes key={versao} />
      <PrepararMes aoPreparar={() => setVersao((v) => v + 1)} />
      <Rotinas />
      <RegistroIa />
    </div>
  );
}
