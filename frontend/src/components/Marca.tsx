// Marca Ledvia. O símbolo é um "L" cuja base é o traço de total do
// livro-razão (ledger), com um ponto: a IA que acompanha os números.
// Desenho-fonte em public/marca/*.svg; regras de uso em docs/MARCA.md.

type Tom = "marca" | "branco";

/** Símbolo no ladrilho. `marca`: ladrilho ultramarino; `branco`: ladrilho branco (sobre fundos ultramarinos). */
export function Simbolo({ tamanho = 32, tom = "marca" }: { tamanho?: number; tom?: Tom }) {
  const ladrilho = tom === "marca" ? "#3B2BF5" : "#FFFFFF";
  const traco = tom === "marca" ? "#FFFFFF" : "#3B2BF5";
  return (
    <svg className="simbolo" width={tamanho} height={tamanho} viewBox="0 0 34 34" aria-hidden="true">
      <rect width="34" height="34" rx="10" fill={ladrilho} />
      <path d="M11.5 8.5V22.5H24" fill="none" stroke={traco} strokeWidth="4.2" strokeLinecap="round" strokeLinejoin="round" />
      <path d="M11.5 27H24" stroke={traco} strokeWidth="1.8" strokeLinecap="round" />
      <circle cx="23" cy="10.5" r="2.7" fill={traco} />
    </svg>
  );
}

/** Símbolo + nome "ledvia" em caixa baixa. O tamanho do nome acompanha o do símbolo. */
export function Assinatura({ tamanho = 34, tom = "marca" }: { tamanho?: number; tom?: Tom }) {
  return (
    <span className="assinatura" role="img" aria-label="Ledvia">
      <Simbolo tamanho={tamanho} tom={tom} />
      <span className="assinatura-nome" aria-hidden="true" style={{ fontSize: tamanho * 0.66 }}>
        ledvia
      </span>
    </span>
  );
}
