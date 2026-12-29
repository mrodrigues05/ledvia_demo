// Uma oportunidade: o valor calculado pelo motor, a conta passo a passo, o texto
// para o cliente e a decisão do escritório. Nada aqui é calculado no navegador.
import { useState, type ComponentType } from "react";
import { toast } from "sonner";
import { CalendarClock, PiggyBank, Receipt, SearchCheck, ShieldAlert, TrendingDown, type LucideProps } from "lucide-react";
import { api, textoErro, type NaturezaOportunidade, type Oportunidade } from "../api";
import { competencia, data } from "../format";
import { Badge, type Tom } from "./ui";
import { Icone } from "./Icone";
import { ValorAnimado } from "./Valor";
import { AvisosDaConta, SeloRegra } from "./AvisoRegra";

/** Fórmula de cada tipo de oportunidade que depende de regra fiscal (motor/src/formulas.rs). */
const FORMULA: Partial<Record<Oportunidade["tipo"], string>> = { fator_r: "oportunidade_fator_r", das_a_mais: "das_separado" };

export const NATUREZA: Record<NaturezaOportunidade, { rotulo: string; tom: Tom; legenda: string }> = {
  economia_anual: { rotulo: "Economia", tom: "bom", legenda: "por ano" },
  economia_potencial: { rotulo: "Economia potencial", tom: "bom", legenda: "por ano, se voltar ao padrão" },
  gasto_pontual: { rotulo: "A conferir", tom: "atencao", legenda: "fora do padrão no mês" },
  imposto_a_recuperar: { rotulo: "Imposto a recuperar", tom: "bom", legenda: "a confirmar no PGDAS-D" },
  caixa_a_recuperar: { rotulo: "Caixa a recuperar", tom: "info", legenda: "vencido a receber" },
  risco: { rotulo: "Risco", tom: "critico", legenda: "por ano, se acontecer" },
};

/** O ícone acompanha o rótulo do tipo: a cor não é o único sinal. */
const ICONE: Record<NaturezaOportunidade, ComponentType<LucideProps>> = {
  economia_anual: PiggyBank,
  economia_potencial: TrendingDown,
  gasto_pontual: SearchCheck,
  imposto_a_recuperar: Receipt,
  caixa_a_recuperar: CalendarClock,
  risco: ShieldAlert,
};

const FEITO = { aceita: "Oportunidade levada ao cliente", descartada: "Oportunidade descartada", reabrir: "Oportunidade reaberta" } as const;

export function OportunidadeItem({ o, aoMudar, compacto }: { o: Oportunidade; aoMudar?: (nova: Oportunidade) => void; compacto?: boolean }) {
  const [aberto, setAberto] = useState<"conta" | "mensagem" | null>(null);
  const [enviando, setEnviando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [copiado, setCopiado] = useState(false);
  const n = NATUREZA[o.natureza];
  const I = ICONE[o.natureza];
  const decisao = o.decisao?.decisao;
  const regras = FORMULA[o.tipo] ? [FORMULA[o.tipo] as string] : [];

  async function decidir(d: "aceita" | "descartada" | "reabrir") {
    setEnviando(true);
    setErro(null);
    try {
      aoMudar?.(await api.decidirOportunidade(o.cliente_id, o.chave, d, o.competencia));
      toast.success(FEITO[d]);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setEnviando(false);
    }
  }

  async function copiar() {
    try {
      await navigator.clipboard.writeText(o.mensagem_cliente);
      setCopiado(true);
      toast.success("Mensagem copiada");
      setTimeout(() => setCopiado(false), 2000);
    } catch {
      setAberto("mensagem");
    }
  }

  return (
    <article className={`oport${decisao ? ` oport-${decisao}` : ""}`}>
      <div className="oport-valor">
        <span className={`oport-icone tom-${n.tom}`} aria-hidden="true"><I size={18} strokeWidth={2} /></span>
        <strong><ValorAnimado v={o.valor_centavos / 100} /></strong>
        <span className="suave">{o.tipo === "falta_de_caixa" ? "a faltar nas próximas semanas" : n.legenda}{o.ressalva && `, ${o.ressalva}`}</span>
        <SeloRegra formulas={regras} competencia={o.competencia} />
      </div>
      <div className="oport-corpo">
        <div className="oport-cab">
          <Badge tom={n.tom}>{n.rotulo}</Badge>
          {!compacto && <span className="oport-cliente">{o.cliente}</span>}
          <span className="suave">· {competencia(o.competencia)}</span>
          {decisao && (
            <span className="suave">
              · {decisao === "aceita" ? "Aceita" : "Descartada"}
              {o.decisao?.decidida_por ? ` por ${o.decisao.decidida_por}` : ""} em {data(o.decisao?.decidida_em)}
            </span>
          )}
        </div>
        <h3>{o.titulo}</h3>
        <p>{o.resumo}</p>
        {!compacto && (
          <p className="oport-acao">
            <strong>O que fazer:</strong> {o.acao}
          </p>
        )}
        {aberto === "conta" && (
          <div className="oport-conta">
            <ol>
              {o.passos.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ol>
            <ul className="suave">
              {o.premissas.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ul>
            <AvisosDaConta formulas={regras} competencia={o.competencia} />
          </div>
        )}
        {aberto === "mensagem" && (
          <div className="campo oport-mensagem">
            <label htmlFor={`msg-${o.cliente_id}-${o.chave}`}>Mensagem para o cliente</label>
            <textarea id={`msg-${o.cliente_id}-${o.chave}`} readOnly rows={4} value={o.mensagem_cliente} />
          </div>
        )}
        {erro && <p className="texto-erro">{erro}</p>}
        <div className="acoes-linha">
          <button type="button" className="oport-ver" aria-expanded={aberto === "conta"} onClick={() => setAberto(aberto === "conta" ? null : "conta")}>
            <Icone nome="formula" tamanho={15} /> {aberto === "conta" ? "Esconder a conta" : "Ver a conta"}
          </button>
          <button type="button" className="oport-ver" aria-expanded={aberto === "mensagem"} onClick={() => setAberto(aberto === "mensagem" ? null : "mensagem")}>
            Mensagem para o cliente
          </button>
          {aberto === "mensagem" && (
            <button type="button" className="btn btn-sec" onClick={copiar}>
              {copiado ? "Copiada" : "Copiar"}
            </button>
          )}
          {aoMudar && (
            <span className="acoes-linha fim">
              {decisao ? (
                <button type="button" className="btn btn-sec" disabled={enviando} onClick={() => decidir("reabrir")}>
                  Reabrir
                </button>
              ) : (
                <>
                  <button type="button" className="btn btn-sec" disabled={enviando} onClick={() => decidir("descartada")}>
                    Descartar
                  </button>
                  <button type="button" className="btn btn-pri" disabled={enviando} onClick={() => decidir("aceita")}>
                    Levar ao cliente
                  </button>
                </>
              )}
            </span>
          )}
        </div>
      </div>
    </article>
  );
}
