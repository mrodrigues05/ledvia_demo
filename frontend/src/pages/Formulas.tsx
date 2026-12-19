import { api, type Formula } from "../api";
import { useAssincrono } from "../hooks";
import { CaixaErro, Cartao, Skeleton } from "../components/ui";

/** Catálogo público das fórmulas: o que o motor calcula e onde está no código. */
export function Formulas() {
  const res = useAssincrono(() => api.formulas(), []);
  const grupos = new Map<string, Formula[]>();
  for (const f of res.dados ?? []) grupos.set(f.grupo, [...(grupos.get(f.grupo) ?? []), f]);

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Como calculamos</h1>
          <p className="suave">Todas as contas da Ledvia, com a fórmula e o lugar exato no código</p>
        </div>
      </header>

      <section className="fpa-leitura formulas-principio" aria-label="Princípio">
        <h3>A IA não faz contas</h3>
        <div className="formulas-regras">
          <p><strong>O código calcula.</strong> Todo número vem de SQL e Rust, com as fórmulas abaixo. Mesma base, mesmo número, sempre.</p>
          <p><strong>A IA explica e sugere.</strong> Ela escolhe o que consultar, lê os resultados e diz o que significam e o que fazer.</p>
          <p><strong>Conta nova vai para o motor.</strong> Se a IA precisa de uma soma ou variação que não veio pronta, pede à calculadora do motor.</p>
          <p><strong>Tudo é conferido.</strong> Cada número do texto da IA é comparado com os resultados do motor. Número sem origem volta para correção.</p>
        </div>
      </section>

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {res.carregando && <Cartao><Skeleton altura={120} /></Cartao>}

      {[...grupos.entries()].map(([grupo, lista]) => (
        <Cartao key={grupo} titulo={grupo}>
          <dl className="formulas-lista">
            {lista.map((f) => (
              <div key={f.id} className="formula-item">
                <dt>{f.nome}</dt>
                <dd>
                  <code className="formula-conta">{f.formula}</code>
                  <p>{f.detalhes}</p>
                  <small className="suave mono">{f.codigo}</small>
                </dd>
              </div>
            ))}
          </dl>
        </Cartao>
      ))}
    </div>
  );
}
