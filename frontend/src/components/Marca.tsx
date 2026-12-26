// Marca Ledvia. O símbolo é um "L" sobre dois traços: o traço duplo com que o
// contador fecha o total de uma conta. Desenho-fonte em public/marca/*.svg;
// regras de uso em docs/MARCA.md.

/** Símbolo, na cor do texto em volta. */
export function Simbolo({ tamanho = 30 }: { tamanho?: number }) {
  return (
    <svg className="simbolo" width={tamanho} height={tamanho} viewBox="0 0 34 34" aria-hidden="true">
      <path d="M6 2h7v16h15v5H6z" fill="currentColor" />
      <path d="M6 27.2h22M6 31.4h22" stroke="currentColor" strokeWidth="2" />
    </svg>
  );
}

/** Símbolo + nome. O tamanho do nome acompanha o do símbolo. */
export function Assinatura({ tamanho = 28 }: { tamanho?: number }) {
  return (
    <span className="assinatura" role="img" aria-label="Ledvia">
      <Simbolo tamanho={tamanho} />
      <span className="assinatura-nome" aria-hidden="true" style={{ fontSize: tamanho * 0.78 }}>
        Ledvia
      </span>
    </span>
  );
}
