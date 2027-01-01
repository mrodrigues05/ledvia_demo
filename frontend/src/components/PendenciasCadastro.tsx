import type { PendenciaCadastro } from "../api";
import { csvPendencias, contarFaltas } from "../carteiraImportar";
import { qtd } from "../format";

/** Até quantas linhas a tabela mostra; a lista inteira sai no CSV. */
const NA_TELA = 200;

function baixar(lista: PendenciaCadastro[]) {
  const url = URL.createObjectURL(new Blob([csvPendencias(lista)], { type: "text/csv;charset=utf-8" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = "cadastro-a-completar.csv";
  a.click();
  URL.revokeObjectURL(url);
}

/** Clientes com cadastro a completar e onde completar cada item. */
export function PendenciasCadastro({ lista }: { lista: PendenciaCadastro[] }) {
  if (lista.length === 0) return <p className="suave">Nenhum cadastro a completar.</p>;
  const resumo = contarFaltas(lista);
  return (
    <div className="l9-pend">
      <p className="l9-pend-resumo">
        <strong>{qtd(lista.length, "cliente", "clientes")}</strong> com cadastro a completar:{" "}
        {resumo.map((r) => `${r.item} (${r.clientes})`).join(", ")}.
      </p>
      <div className="tabela-rolagem l9-pend-tabela">
        <table className="tabela tabela-compacta">
          <thead>
            <tr>
              <th>Cliente</th>
              <th>CNPJ/CPF</th>
              <th>O que falta</th>
            </tr>
          </thead>
          <tbody>
            {lista.slice(0, NA_TELA).map((p) => (
              <tr key={p.cliente_id}>
                <td>{p.nome}</td>
                <td className="l9-doc">{p.documento ?? "—"}</td>
                <td>{p.falta.join(", ")}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="acoes-linha">
        <button type="button" className="btn btn-sec btn-sm" onClick={() => baixar(lista)}>Baixar a lista (CSV)</button>
        {lista.length > NA_TELA && <span className="suave">Na tela, os {NA_TELA} primeiros; o arquivo traz todos.</span>}
      </div>
      <p className="suave l9-onde">
        Onde completar: regime, CNPJ e data de abertura em Editar cadastro, na Carteira; anexo do Simples, fator R e atividade do MEI em
        Impostos e cenários; CNAE na comparação com o setor, em Planejamento.
      </p>
    </div>
  );
}
