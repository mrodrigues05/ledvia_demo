// Agentes do escritório: o que a IA fez, o que ela propõe e as rotinas.
import { PropostasPendentes } from "../components/agentes/Propostas";
import { RegistroIa } from "../components/agentes/RegistroIa";

export function Agentes() {
  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Agentes</h1>
          <p className="suave">O que a IA fez por você, quanto custou e o que ela sugere. Toda conta continua sendo do motor.</p>
        </div>
      </header>
      <PropostasPendentes />
      <RegistroIa />
    </div>
  );
}
