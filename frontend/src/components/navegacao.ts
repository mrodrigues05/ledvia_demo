// O menu em dois níveis: o escritório (a carteira toda) e, dentro dele, um cliente.
// O cliente final tem o próprio menu, com as palavras dele.

/** `soHonorarios`: o sócio e o analista com a permissão de ver os honorários. */
export type Tela = { para: string; rotulo: string; soSocio?: boolean; soHonorarios?: boolean };
export type Grupo = { rotulo: string; icone?: string; telas: Tela[] };

/** Nível do escritório: vale para a carteira inteira. */
export const ESCRITORIO: Grupo[] = [
  { rotulo: "Carteira", telas: [{ para: "/carteira", rotulo: "Clientes" }, { para: "/saude-dados", rotulo: "Saúde dos dados" }] },
  { rotulo: "Fechamentos", telas: [{ para: "/fila", rotulo: "Fila do mês" }, { para: "/obrigacoes", rotulo: "Obrigações e guias" }, { para: "/agentes", rotulo: "Propostas e rotinas" }] },
  { rotulo: "Oportunidades", telas: [{ para: "/oportunidades", rotulo: "Oportunidades" }, { para: "/afetados", rotulo: "Quem é afetado" }] },
  {
    rotulo: "Escritório",
    telas: [
      { para: "/honorarios", rotulo: "Honorários", soHonorarios: true },
      { para: "/equipe", rotulo: "Equipe e acesso", soSocio: true },
      { para: "/marca-relatorio", rotulo: "Marca do relatório", soSocio: true },
      { para: "/piloto", rotulo: "Resultados", soSocio: true },
      { para: "/memoria", rotulo: "Memória" },
      { para: "/formulas", rotulo: "Como calculamos" },
    ],
  },
];

/** Nível do cliente aberto. No Fechamento, a ordem é a do trabalho. */
export const DO_CLIENTE: Grupo[] = [
  { rotulo: "Resumo", telas: [{ para: "/resumo", rotulo: "Painel" }, { para: "/dia-a-dia", rotulo: "Dia a dia" }, { para: "/diagnostico", rotulo: "Diagnóstico para o cliente" }] },
  {
    rotulo: "Fechamento",
    telas: [
      { para: "/fechamento", rotulo: "DRE e revisão" },
      { para: "/pendencias", rotulo: "Pendências" },
      { para: "/ajustes", rotulo: "Ajustes" },
      { para: "/papeis", rotulo: "Papéis de trabalho" },
      { para: "/checklist", rotulo: "Checklist" },
    ],
  },
  { rotulo: "Impostos", telas: [{ para: "/cenarios", rotulo: "Impostos e cenários" }, { para: "/pgdas", rotulo: "PGDAS-D e DEFIS" }] },
  { rotulo: "Planejamento", telas: [{ para: "/fpa", rotulo: "Planejamento" }] },
  { rotulo: "Contabilidade", telas: [{ para: "/contabilidade", rotulo: "Balancete e razão" }, { para: "/plano-contas", rotulo: "Plano de contas" }] },
  { rotulo: "Documentos", telas: [{ para: "/fontes", rotulo: "Fontes de dados" }, { para: "/notas", rotulo: "Notas fiscais" }] },
];

/** Menu do cliente final. */
export const CLIENTE_FINAL: Grupo[] = [
  {
    rotulo: "Meu mês",
    icone: "casa",
    telas: [
      { para: "/", rotulo: "Resumo" },
      { para: "/dia-a-dia", rotulo: "Dia a dia" },
      { para: "/fechamento", rotulo: "Resultado detalhado" },
      { para: "/fpa", rotulo: "Planejamento" },
      { para: "/cenarios", rotulo: "E se…" },
    ],
  },
  { rotulo: "Pagar", icone: "imposto", telas: [{ para: "/pagar", rotulo: "Pagar" }] },
  { rotulo: "Pedidos", icone: "pedido", telas: [{ para: "/pendencias", rotulo: "Responder" }, { para: "/fontes", rotulo: "Enviar documentos" }] },
  { rotulo: "Perguntar", icone: "assistente", telas: [{ para: "/assistente", rotulo: "Perguntar" }] },
];

const SO_SERVIDOR = new Set(["/dia-a-dia", "/saude-dados", "/fila", "/pendencias", "/equipe", "/marca-relatorio", "/agentes", "/piloto", "/oportunidades", "/afetados", "/diagnostico", "/memoria", "/notas", "/pgdas", "/honorarios"]);

/** Tira o que o papel não vê e o que a versão no navegador não tem. */
export function visiveis(grupos: Grupo[], socio: boolean, local: boolean, honorarios = socio): Grupo[] {
  return grupos
    .map((g) => ({ ...g, telas: g.telas.filter((t) => (socio || !t.soSocio) && (honorarios || !t.soHonorarios) && !(local && SO_SERVIDOR.has(t.para))) }))
    .filter((g) => g.telas.length > 0);
}

export const grupoDe = (grupos: Grupo[], caminho: string): Grupo | undefined => grupos.find((g) => g.telas.some((t) => t.para === caminho));
