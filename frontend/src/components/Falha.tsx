import { Component, type ErrorInfo, type ReactNode } from "react";
import { reportarErro } from "../erros";
import { Icone } from "./Icone";

/** Uma tela que quebra mostra o aviso no lugar dela (o resto do app continua) e reporta o erro. */
export class Falha extends Component<{ children: ReactNode }, { quebrou: boolean }> {
  state = { quebrou: false };

  static getDerivedStateFromError() {
    return { quebrou: true };
  }

  componentDidCatch(erro: Error, info: ErrorInfo) {
    const e = new Error(erro.message);
    e.stack = `${erro.stack ?? ""}\n${info.componentStack ?? ""}`;
    reportarErro(e, "tela");
  }

  render() {
    if (!this.state.quebrou) return this.props.children;
    return (
      <div className="pagina">
        <div className="caixa-erro" role="alert">
          <Icone nome="erro" />
          <div>
            <strong>Esta tela teve um problema.</strong> <span>O erro foi registrado para correção. Seus dados não foram alterados.</span>
          </div>
          <button type="button" className="btn btn-sec btn-sm" onClick={() => location.reload()}>
            Recarregar a página
          </button>
        </div>
      </div>
    );
  }
}
