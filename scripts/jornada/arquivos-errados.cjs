// Arquivos que chegam errados no mês, para a jornada "quando dá errado". Tudo fictício e em centavos.
// Usa os dados de planilha.cjs sem mudar nada lá: só filtra, troca valores e escreve em outro formato.

const dois = (n) => String(n).padStart(2, "0");
const brl = (c) => (c / 100).toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });

/** O livro caixa de outra empresa (uma mercearia), exportado em CSV com ponto e vírgula, de um mês só. */
const MERCEARIA = [
  ["Vendas do mes", "receita", "Vendas balcao mercearia", 30, 4876520],
  ["Fornecedor hortifruti", "custo", "Ceasa compras", 8, 1265040],
  ["Fornecedor laticinios", "custo", "Laticinios Vale Verde", 12, 734110],
  ["aluguel", "despesa", "Aluguel ponto Rua das Flores", 10, 380000],
  ["folha", "despesa", "Salarios mercearia", 5, 954000],
  ["energia", "despesa", "Conta de luz mercearia", 15, 211390],
];

/** `semNome`: sem a linha do título, como muita exportação sai; aí nada no arquivo diz de quem ele é. */
function outroCliente(competencia, { semNome = false } = {}) {
  const [ano, mes] = competencia.split("-").map(Number);
  const total = { receita: 0, saidas: 0 };
  // cada mês com valores um pouco diferentes, para o mês trocado aparecer na conta
  const linhas = MERCEARIA.map(([conta, grupo, historico, dia, base]) => {
    const c = base + (mes - 10) * 15050;
    total[grupo === "receita" ? "receita" : "saidas"] += c;
    return `${dois(dia)}/${dois(mes)}/${ano};${historico};${conta};${grupo === "receita" ? brl(c) : ""};${grupo === "receita" ? "" : brl(c)}`;
  });
  const csv = [...(semNome ? [] : ["MERCEARIA BOA VISTA LTDA - caixa", ""]), "Data;Histórico;Conta;Entrada;Saída", ...linhas].join("\r\n") + "\r\n";
  return { buffer: Buffer.from(csv, "utf8"), total, lancamentos: linhas.length };
}

/** Só as linhas de uma competência (a planilha "do mês"), com outra competência no lugar, se pedida. */
function soDoMes(dados, competencia, comoSeFosse) {
  const linhas = dados.linhas.filter((l) => l.comp === competencia).map((l) => {
    if (!comoSeFosse) return l;
    const [ano, mes] = comoSeFosse.split("-").map(Number);
    const dia = Math.min(l.dia ?? 1, new Date(ano, mes, 0).getDate());
    return { ...l, comp: comoSeFosse, dia, data: `${dois(dia)}/${dois(mes)}/${ano}`, serie: l.serie === null ? null : Date.UTC(ano, mes - 1, dia) / 864e5 + 25569 };
  });
  return { linhas };
}

/** Troca o valor de uma linha (achada pelo histórico, no mês) e devolve os dados novos e a diferença em centavos. */
function trocarValor(dados, competencia, historico, centavos) {
  let antes = null;
  const linhas = dados.linhas.map((l) => {
    if (l.comp !== competencia || l.historico !== historico) return l;
    antes = l.centavos;
    return { ...l, centavos };
  });
  if (antes === null) throw new Error(`não achei "${historico}" em ${competencia}`);
  return { dados: { ...dados, linhas }, diferenca: centavos - antes };
}

/** Troca o histórico de uma linha (por exemplo, para citar o número da nota). */
function trocarHistorico(dados, competencia, historico, novo) {
  return { ...dados, linhas: dados.linhas.map((l) => (l.comp === competencia && l.historico === historico ? { ...l, historico: novo } : l)) };
}

/** Tira uma linha (a venda da nota cancelada) e devolve os dados e o valor que saiu. */
function tirar(dados, competencia, historico) {
  const fora = dados.linhas.find((l) => l.comp === competencia && l.historico === historico);
  if (!fora) throw new Error(`não achei "${historico}" em ${competencia}`);
  return { dados: { ...dados, linhas: dados.linhas.filter((l) => l !== fora) }, centavos: fora.centavos, grupo: fora.grupo };
}

module.exports = { outroCliente, soDoMes, trocarValor, trocarHistorico, tirar, MERCEARIA };
