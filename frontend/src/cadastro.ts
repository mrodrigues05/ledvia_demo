// O que falta no cadastro do cliente e o que a troca do CNPJ, do regime ou da data de abertura muda, em palavras.
import type { Cliente, EfeitoCadastro } from "./api";
import { competencia, enumerar, moeda, qtd } from "./format";

/** Convite para completar o cadastro; vazio quando não falta nada. */
export function faltaNoCadastro(c: Pick<Cliente, "cnpj" | "regime_tributario">): string {
  const partes = [!c.regime_tributario && "o regime para ver a decisão de março", !c.cnpj && "o CNPJ para separar venda de compra nas notas"].filter((p) => typeof p === "string");
  return partes.length ? `Informe ${enumerar(partes)}` : "";
}

/** O mesmo convite, curto, para a linha da carteira. */
export function faltaCurta(c: Pick<Cliente, "cnpj" | "regime_tributario">): string {
  const partes = [!c.regime_tributario && "regime", !c.cnpj && "CNPJ"].filter((p) => typeof p === "string");
  return partes.length ? `Informar ${enumerar(partes)}` : "";
}

/** Até três meses por extenso; mais que isso, quantos e de quando a quando. */
function meses(lista: string[]): string {
  return lista.length > 3 ? `${lista.length} meses, de ${competencia(lista[0])} a ${competencia(lista[lista.length - 1])}` : enumerar(lista.map(competencia));
}

/** O que dizer antes de salvar, uma frase por item. */
export function textoEfeito(e: EfeitoCadastro): string[] {
  const n = e.notas;
  const frases: string[] = [];
  if (n) {
    frases.push(
      `Este CNPJ muda ${qtd(n.mudam, "nota fiscal já lida", "notas fiscais já lidas")} (${meses(n.meses)}). As vendas pelas notas passam de ${moeda(n.vendas_antes_centavos / 100)} para ${moeda(n.vendas_depois_centavos / 100)}.`,
    );
    if (n.de_outras_depois > n.de_outras_antes) {
      frases.push(`Ele não aparece em ${n.de_outras_depois} de ${qtd(n.lidas, "nota lida", "notas lidas")}, que ficam fora da conta. Confira o número antes de salvar.`);
    }
  }
  if (e.meses_aprovados.length > 0) {
    const itens = [...(e.muda_regime || e.muda_abertura ? ["a estimativa do DAS"] : []), ...(e.muda_regime ? ["o checklist"] : []), ...(e.muda_abertura ? ["a comparação de regimes"] : []), ...(n ? ["a tela de notas"] : [])];
    const na_hora = enumerar(itens);
    const varios = itens.length > 1;
    frases.push(
      `Já aprovado: ${meses(e.meses_aprovados)}. O fechamento aprovado não muda, mas ${na_hora}, que não ${varios ? "ficam guardados" : "fica guardada"} nele, ${varios ? "passam" : "passa"} a usar o cadastro novo. Para refazer o fechamento, reabra o mês e gere de novo.`,
    );
  }
  if (n) frases.push("Mês ainda em rascunho vai pedir para gerar de novo se os números mudarem.");
  return frases;
}
