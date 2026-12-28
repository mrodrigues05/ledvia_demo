// O que o sistema pode afirmar sobre uma mensagem: "enviado" só quando saiu de fato.
// Sem enviador ligado, o que foi aprovado fica na fila ou pronto para o escritório mandar.

import { dataHora, qtd } from "./format";

export interface Entrega {
  enviadas: number;
  pendentes: number;
  falhas: number;
  primeira_em: string | null;
}

/** Texto curto ao lado do pedido, para o escritório. */
export function situacaoPedido(p: { status: string; criado_em: string; enviado_em: string | null; entrega?: Entrega }): string {
  if (p.status === "rascunho" || !p.enviado_em) return `criado ${dataHora(p.criado_em)}`;
  const e = p.entrega;
  if (e && e.enviadas > 0) return `enviado ${dataHora(e.primeira_em)}`;
  const aprovado = `aprovado ${dataHora(p.enviado_em)}`;
  if (e && e.pendentes > 0) return `${aprovado} · ${qtd(e.pendentes, "mensagem", "mensagens")} na fila, ainda não saiu`;
  if (e && e.falhas > 0) return `${aprovado} · o envio falhou: mande o link pelo WhatsApp`;
  return `${aprovado} · pronto para enviar pelo WhatsApp (nada saiu pelo sistema)`;
}

/** Situação do convite de acesso na lista da equipe. */
export function situacaoConvite(envio: string | null | undefined, emailLigado: boolean | undefined): { rotulo: string; tom: "bom" | "atencao" | "critico" } {
  if (envio === "enviado") return { rotulo: "Convite enviado", tom: "atencao" };
  if (envio === "falhou") return { rotulo: "Convite não saiu", tom: "critico" };
  if (emailLigado === false) return { rotulo: "Convite na fila, sem enviador de e-mail", tom: "atencao" };
  return { rotulo: "Convite na fila", tom: "atencao" };
}

/** Aviso depois de criar um acesso com convite. */
export function avisoConvite(emailLigado: boolean | undefined): string {
  return emailLigado
    ? "Convite na fila de envio: em cerca de um minuto sai o e-mail com o link para definir a senha. A situação aparece na lista abaixo."
    : "Convite pronto, mas não há enviador de e-mail ligado: ele fica na fila (veja abaixo) e só sai quando um enviador for configurado. Se precisar já, crie o acesso com senha inicial.";
}
