// Ícones SVG inline (traço), sem dependências.
const PATHS: Record<string, string> = {
  painel: "M3 3h7v9H3zM14 3h7v5h-7zM14 12h7v9h-7zM3 16h7v5H3z",
  assistente: "M12 3l1.9 4.6L18.5 9.5l-4.6 1.9L12 16l-1.9-4.6L5.5 9.5l4.6-1.9zM19 15l.9 2.1L22 18l-2.1.9L19 21l-.9-2.1L16 18l2.1-.9z",
  fechamento: "M7 3h7l5 5v13H7zM14 3v5h5M10 13h6M10 17h6",
  fontes: "M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3zM4 6v6c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6",
  seta_cima: "M12 19V5M6 11l6-6 6 6",
  seta_baixo: "M12 5v14M6 13l6 6 6-6",
  alerta: "M12 3l10 18H2zM12 10v5M12 18h.01",
  info: "M12 22a10 10 0 100-20 10 10 0 000 20zM12 11v6M12 7h.01",
  ok: "M20 6L9 17l-5-5",
  erro: "M12 22a10 10 0 100-20 10 10 0 000 20zM15 9l-6 6M9 9l6 6",
  enviar: "M4 12l16-8-6 16-2-6z",
  parar: "M7 7h10v10H7z",
  memoria: "M6 3h12v18l-6-4-6 4zM9 8h6M9 11h4",
  copiar: "M9 9h11v11H9zM5 15H4V4h11v1",
  imprimir: "M6 9V3h12v6M6 18H4v-7h16v7h-2M8 14h8v7H8z",
  upload: "M12 16V4M7 9l5-5 5 5M4 16v4h16v-4",
  sync: "M20 11a8 8 0 00-14.9-3M4 4v4h4M4 13a8 8 0 0014.9 3M20 20v-4h-4",
  mais: "M12 5v14M5 12h14",
  fechar: "M6 6l12 12M18 6L6 18",
  menu: "M4 7h16M4 12h16M4 17h16",
  // recibo com porcentagem
  imposto: "M6 3h12v18l-3-2-3 2-3-2-3 2zM9 15l6-6M9.5 9.5h.01M14.5 14.5h.01",
  // robô: cabeça, olhos e antena
  agente: "M12 3v3M6 7h12a2 2 0 012 2v8a2 2 0 01-2 2H6a2 2 0 01-2-2V9a2 2 0 012-2zM9 12h.01M15 12h.01M9 16h6",
  // velocímetro: arco e ponteiro
  piloto: "M4 17a8 8 0 1116 0M12 17l4-5M12 17h.01",
  chevron: "M9 6l6 6-6 6",
  banco: "M3 10l9-6 9 6M5 10v8M9 10v8M15 10v8M19 10v8M3 21h18",
  planilha: "M4 3h16v18H4zM4 9h16M4 15h16M10 3v18",
  xml: "M8 8l-4 4 4 4M16 8l4 4-4 4M14 5l-4 14",
  nuvem: "M7 18a5 5 0 01-.6-10A6 6 0 0118 9a4.5 4.5 0 01-1 9z",
  relogio: "M12 22a10 10 0 100-20 10 10 0 000 20zM12 7v5l3 2",
  fpa: "M3 17l6-6 4 4 8-8M15 7h6v6",
  formula: "M17 5H7l6 7-6 7h10",
  carteira: "M3 7h18v13H3zM8 7V4h8v3M3 12h18",
  oportunidade: "M12 3v18M16.5 7.5c0-1.7-2-3-4.5-3s-4.5 1.2-4.5 3 2 2.6 4.5 3.2 4.5 1.5 4.5 3.3-2 3-4.5 3-4.5-1.3-4.5-3",
  // lápis sobre linha (ajustes de fechamento)
  ajuste: "M4 20h16M14.5 5.5l4 4L9 19H5v-4z",
  // pasta de arquivo (papéis de trabalho)
  pasta: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM8 13h8M8 16h5",
  // lista com marcas de feito
  checklist: "M4 6l1.5 1.5L8 5M4 12l1.5 1.5L8 11M4 18l1.5 1.5L8 17M11 6h9M11 12h9M11 18h9",
  // livro aberto (diário)
  livro: "M12 6c-2-1.5-5-2-8-1.5v14c3-.5 6 0 8 1.5 2-1.5 5-2 8-1.5v-14c-3-.5-6 0-8 1.5zM12 6v14",
  plano: "M4 6h16M4 12h10M4 18h7M17 15l2 2 3-4",
  equipe: "M9 11a4 4 0 100-8 4 4 0 000 8zM2 21v-1a6 6 0 0112 0v1M16 3.5a4 4 0 010 7.5M22 21v-1a6 6 0 00-4-5.6",
  conferido: "M12 3l7 3v5c0 4.5-3 8.3-7 10-4-1.7-7-5.5-7-10V6l7-3zM9 12l2 2 4-4",
  pessoa: "M12 12a4 4 0 100-8 4 4 0 000 8zM4 21a8 8 0 0116 0",
};

export function Icone({ nome, tamanho = 18, titulo }: { nome: keyof typeof PATHS | string; tamanho?: number; titulo?: string }) {
  return (
    <svg
      width={tamanho}
      height={tamanho}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden={titulo ? undefined : true}
      role={titulo ? "img" : undefined}
      className="icone"
    >
      {titulo && <title>{titulo}</title>}
      <path d={PATHS[nome] ?? PATHS.info} />
    </svg>
  );
}
