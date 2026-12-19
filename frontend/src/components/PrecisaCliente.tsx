import { useEstado } from "../estado";
import { Vazio } from "./ui";

/** Mostrado quando a seleção é "Todos os clientes" numa tela que exige um cliente. */
export function PrecisaCliente({ titulo }: { titulo: string }) {
  const { clientes, selecionar } = useEstado();
  return (
    <div className="pagina">
      <h1>{titulo}</h1>
      <Vazio titulo="Escolha um cliente" icone="pessoa">
        <p>A visão “Todos os clientes” é usada pelo Assistente. Esta tela mostra um cliente por vez.</p>
        <div className="chips">
          {clientes.map((c) => (
            <button key={c.id} type="button" className="chip" onClick={() => selecionar(c.id)}>
              {c.nome}
            </button>
          ))}
        </div>
      </Vazio>
    </div>
  );
}
