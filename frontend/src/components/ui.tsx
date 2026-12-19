import { useEffect, useRef, type ReactNode } from "react";
import { Icone } from "./Icone";
import { celula, competencia as fmtComp } from "../format";

export function Spinner({ rotulo }: { rotulo?: string }) {
  return (
    <span className="spinner-wrap" role="status">
      <span className="spinner" aria-hidden="true" />
      {rotulo && <span>{rotulo}</span>}
    </span>
  );
}

export function Skeleton({ altura = 16, largura = "100%" }: { altura?: number; largura?: number | string }) {
  return <span className="skeleton" style={{ height: altura, width: largura }} aria-hidden="true" />;
}

export function CaixaErro({ mensagem, aoTentar }: { mensagem: string; aoTentar?: () => void }) {
  return (
    <div className="caixa-erro" role="alert">
      <Icone nome="erro" />
      <div>
        <strong>Algo não deu certo.</strong> <span>{mensagem}</span>
      </div>
      {aoTentar && (
        <button type="button" className="btn btn-sec btn-sm" onClick={aoTentar}>
          Tentar de novo
        </button>
      )}
    </div>
  );
}

export function Vazio({ titulo, children, icone = "info" }: { titulo: string; children?: ReactNode; icone?: string }) {
  return (
    <div className="vazio">
      <span className="vazio-icone">
        <Icone nome={icone} tamanho={28} />
      </span>
      <h3>{titulo}</h3>
      {children}
    </div>
  );
}

export type Tom = "bom" | "atencao" | "critico" | "neutro" | "info" | "ia";

const ICONE_TOM: Record<Tom, string> = {
  bom: "ok",
  atencao: "alerta",
  critico: "erro",
  neutro: "info",
  info: "info",
  ia: "info",
};

/** Badge de status: sempre ícone + texto (nunca só cor). */
export function Badge({ tom, children, semIcone }: { tom: Tom; children: ReactNode; semIcone?: boolean }) {
  return (
    <span className={`badge badge-${tom}`}>
      {!semIcone && <Icone nome={ICONE_TOM[tom]} tamanho={13} />}
      {children}
    </span>
  );
}

export function Cartao({ titulo, acao, children, className = "" }: { titulo?: ReactNode; acao?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section className={`cartao ${className}`}>
      {(titulo || acao) && (
        <header className="cartao-cab">
          {titulo && <h2>{titulo}</h2>}
          {acao}
        </header>
      )}
      {children}
    </section>
  );
}

/** Seletor de competência (AAAA-MM) com input month nativo. */
export function SeletorCompetencia({
  valor,
  aoMudar,
  rotulo = "Competência",
}: {
  valor: string;
  aoMudar: (v: string) => void;
  rotulo?: string;
}) {
  return (
    <label className="seletor-comp">
      <span>{rotulo}</span>
      <input type="month" value={valor} onChange={(e) => e.target.value && aoMudar(e.target.value)} />
      {valor && <span className="seletor-comp-legivel" aria-hidden="true">{fmtComp(valor)}</span>}
    </label>
  );
}

/** Tabela de resultado de consulta (colunas/linhas genéricas). */
export function TabelaDados({ colunas, linhas }: { colunas: string[]; linhas: unknown[][] }) {
  const numericas = colunas.map((_, i) => linhas.length > 0 && linhas.every((l) => l[i] === null || typeof l[i] === "number"));
  return (
    <div className="tabela-rolagem">
      <table className="tabela tabela-compacta">
        <thead>
          <tr>
            {colunas.map((c, i) => (
              <th key={i} className={numericas[i] ? "num" : undefined}>
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {linhas.map((l, r) => (
            <tr key={r}>
              {colunas.map((_, i) => (
                <td key={i} className={numericas[i] ? "num" : undefined}>
                  {celula(l[i])}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function Modal({ titulo, aoFechar, children }: { titulo: string; aoFechar: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current;
    if (d && !d.open) d.showModal();
    return () => d?.close();
  }, []);
  return (
    <dialog
      ref={ref}
      className="modal"
      onCancel={(e) => {
        e.preventDefault();
        aoFechar();
      }}
      onClick={(e) => {
        if (e.target === ref.current) aoFechar();
      }}
    >
      <div className="modal-corpo">
        <header className="modal-cab">
          <h2>{titulo}</h2>
          <button type="button" className="btn-icone" onClick={aoFechar} aria-label="Fechar">
            <Icone nome="fechar" />
          </button>
        </header>
        {children}
      </div>
    </dialog>
  );
}
