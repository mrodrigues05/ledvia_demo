// Oportunidades da carteira: dinheiro que o escritório pode levar a cada cliente.
// O servidor encontra e calcula (motor::oportunidades); aqui só se mostra e decide.
import { useState, type ComponentType } from "react";
import { ArrowRight, CalendarClock, PiggyBank, Receipt, SearchCheck, ShieldAlert, type LucideProps } from "lucide-react";
import { Link } from "react-router-dom";
import { api, type Oportunidade, type TotaisOportunidades } from "../api";
import { useAssincrono } from "../hooks";
import { enumerar, moeda, qtd } from "../format";
import { CaixaErro, Cartao, Skeleton, Vazio } from "../components/ui";
import { ValorAnimado } from "../components/Valor";
import { OportunidadeItem } from "../components/OportunidadeItem";
import { DecisaoReforma } from "../components/DecisaoReforma";

type Filtro = "abertas" | "aceitas" | "descartadas";

function situacao(o: Oportunidade): Filtro {
  return o.decisao?.decisao === "aceita" ? "aceitas" : o.decisao?.decisao === "descartada" ? "descartadas" : "abertas";
}

/** O que a economia por ano ainda não desconta: "R$ X antes do imposto de renda do sócio". */
function antesDoIrpf(t: TotaisOportunidades): string {
  const v = t.antes_do_irpf_centavos ?? 0;
  return v > 0 ? `${moeda(v / 100)} antes do imposto de renda do sócio` : "";
}

function Totais({ t }: { t: TotaisOportunidades }) {
  const blocos = [
    { I: PiggyBank, rotulo: "Economia por ano", centavos: t.economia_anual_centavos + t.economia_potencial_centavos, nota: ["impostos e despesas acima do padrão", antesDoIrpf(t)].filter(Boolean).join(", ") },
    { I: Receipt, rotulo: "Imposto a recuperar", centavos: t.imposto_centavos, nota: "DAS possivelmente pago a mais" },
    { I: CalendarClock, rotulo: "Caixa a recuperar", centavos: t.caixa_centavos, nota: "títulos vencidos a receber" },
    { I: SearchCheck, rotulo: "Gastos a conferir", centavos: t.pontual_centavos, nota: "meses fora do padrão" },
    { I: ShieldAlert, rotulo: "Risco a evitar", centavos: t.risco_centavos, nota: "se nada for feito" },
  ].filter((b) => b.centavos > 0) as { I: ComponentType<LucideProps>; rotulo: string; centavos: number; nota: string }[];
  if (blocos.length === 0) return null;
  return (
    <div className="analise-kpis">
      {blocos.map((b) => (
        <div className={`kpi${b.I === ShieldAlert ? " tom-critico" : b.I === SearchCheck ? " tom-atencao" : " tom-bom"}`} key={b.rotulo}>
          <span className="kpi-rotulo"><b.I size={15} strokeWidth={2} aria-hidden className="icone" />{b.rotulo}</span>
          <strong className="kpi-valor"><ValorAnimado v={b.centavos / 100} /></strong>
          <span className="kpi-nota">{b.nota}</span>
        </div>
      ))}
    </div>
  );
}

export function Oportunidades() {
  const res = useAssincrono(() => api.oportunidades(), []);
  const [filtro, setFiltro] = useState<Filtro>("abertas");
  const itens = res.dados?.itens ?? [];
  const t = res.dados?.totais;

  function trocar(nova: Oportunidade) {
    // a decisão muda os totais: recarrega a lista inteira (o servidor soma)
    res.definir((atual) => (atual ? { ...atual, itens: atual.itens.map((o) => (o.cliente_id === nova.cliente_id && o.chave === nova.chave ? nova : o)) } : atual));
    res.recarregar();
  }

  const contagem = (f: Filtro) => itens.filter((o) => situacao(o) === f).length;
  const visiveis = itens.filter((o) => situacao(o) === filtro);

  return (
    <div className="pagina pagina-analise">
      <header className="pagina-cab">
        <div>
          {t && t.encontrado_centavos > 0 ? (
            <>
              <span className="oport-sobretitulo">Oportunidades</span>
              <h1 className="oport-manchete">
                Encontramos <strong><ValorAnimado v={t.encontrado_centavos / 100} /></strong> na sua carteira
              </h1>
              <p className="suave">
                {enumerar(
                  [
                    [t.economia_anual_centavos + t.economia_potencial_centavos, `de economia por ano${antesDoIrpf(t) && ` (${antesDoIrpf(t)})`}`] as const,
                    [t.imposto_centavos, "de imposto a recuperar"] as const,
                    [t.caixa_centavos, "de caixa a recuperar"] as const,
                  ].flatMap(([c, nome]) => (c > 0 ? [`${moeda(c / 100)} ${nome}`] : [])),
                )}
                , em {qtd(t.clientes, "cliente", "clientes")}. O código encontrou e fez cada conta, que está à mostra; você decide o que levar ao cliente.
              </p>
            </>
          ) : (
            <>
              <h1>Oportunidades</h1>
              <p className="suave">Dinheiro que a carteira pode ganhar ou recuperar. O código encontra e faz cada conta; você decide o que levar ao cliente.</p>
            </>
          )}
        </div>
        <Link to="/diagnostico" className="btn btn-pri">
          Diagnóstico por cliente
          <ArrowRight size={16} strokeWidth={2} aria-hidden className="icone" />
        </Link>
      </header>

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}

      {res.carregando && !res.dados ? (
        <div className="analise-kpis">
          {Array.from({ length: 4 }, (_, i) => (
            <div className="kpi" key={i}>
              <Skeleton altura={12} largura="50%" />
              <Skeleton altura={28} largura="80%" />
            </div>
          ))}
        </div>
      ) : (
        t && <Totais t={t} />
      )}

      <DecisaoReforma />

      <Cartao
        titulo={t ? `Por valor · ${qtd(t.clientes, "cliente", "clientes")}` : "Por valor"}
        acao={
          <div className="segmentado" role="group" aria-label="Situação">
            {(["abertas", "aceitas", "descartadas"] as const).map((f) => (
              <button key={f} type="button" className={filtro === f ? "ativo" : ""} aria-pressed={filtro === f} onClick={() => setFiltro(f)}>
                {f === "abertas" ? "Abertas" : f === "aceitas" ? "Levadas ao cliente" : "Descartadas"} ({contagem(f)})
              </button>
            ))}
          </div>
        }
      >
        {res.carregando && !res.dados ? (
          <Skeleton altura={180} />
        ) : visiveis.length === 0 ? (
          <Vazio titulo={filtro === "abertas" ? "Nenhuma oportunidade aberta" : "Nada por aqui"} icone="conferido">
            {filtro === "abertas" && <p>O motor procura fator R, despesas acima do padrão, gastos fora do comum e recebíveis vencidos em todos os clientes.</p>}
          </Vazio>
        ) : (
          <div className="oport-lista oport-cartoes">
            {visiveis.map((o) => (
              <OportunidadeItem key={`${o.cliente_id}-${o.chave}`} o={o} aoMudar={trocar} />
            ))}
          </div>
        )}
      </Cartao>
    </div>
  );
}
