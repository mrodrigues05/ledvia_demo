import { api } from "../api";
import { useAssincrono } from "../hooks";
import { inteiro, pct, qtd } from "../format";
import { Badge, Cartao } from "./ui";

/** O que a Ledvia entregou ao escritório (só sócio). Números do motor, premissa explícita. */
export function ValorEntregue() {
  const op = useAssincrono(() => api.operacao(), []);
  if (!op.dados) return null;
  const v = op.dados.valor;
  const ia = v.ia_30d;
  const emailsFalhos = op.dados.emails_sistema["falhou"] ?? 0;
  const semReplica = op.dados.backup?.replica_externa === false;
  return (
    <Cartao titulo="Valor entregue">
      <div className="ese-cards">
        <div>
          <span className="suave">Fechamentos revisados</span>
          <strong>{inteiro(v.fechamentos_revisados)}</strong>
          <small className="suave">{v.pct_aprovados_sem_edicao != null ? `${pct(v.pct_aprovados_sem_edicao)} aprovados sem editar o texto` : "nenhum ainda"}</small>
        </div>
        <div>
          <span className="suave">Horas poupadas (estimativa)</span>
          <strong>{v.horas_poupadas_estimadas.toLocaleString("pt-BR")} h</strong>
          <small className="suave" title={v.premissa_horas}>{v.premissa_horas.split(" (")[0]}</small>
        </div>
        <div>
          <span className="suave">Uso da IA em 30 dias</span>
          <strong>{qtd(ia.chamadas, "texto", "textos")}</strong>
          <small className="suave">
            {ia.custo_estimado_usd != null ? `custo aproximado de US$ ${ia.custo_estimado_usd.toFixed(2).replace(".", ",")}` : "custo não disponível para este modelo"}
          </small>
        </div>
        <div>
          <span className="suave">Correções da conferência</span>
          <strong>{inteiro(ia.correcoes_do_verificador)}</strong>
          <small className="suave">textos de fechamento que quebraram uma regra e foram refeitos</small>
        </div>
      </div>
      {(op.dados.fontes.com_erro > 0 || emailsFalhos > 0 || semReplica) && (
        <p className="suave selos">
          {op.dados.fontes.com_erro > 0 && <Badge tom="critico">{qtd(op.dados.fontes.com_erro, "fonte com erro", "fontes com erro")}</Badge>}
          {emailsFalhos > 0 && <Badge tom="atencao">{qtd(emailsFalhos, "e-mail não enviado", "e-mails não enviados")}</Badge>}
          {semReplica && <Badge tom="atencao">Backup sem cópia fora deste servidor</Badge>}
        </p>
      )}
    </Cartao>
  );
}
