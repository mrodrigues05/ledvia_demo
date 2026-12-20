// "Preparar o mês": o servidor confere cada cliente em código (dados do mês,
// fontes, duplicidades, contas sem grupo, pendências, fechamento) e deixa
// propostas para aprovação. Aqui se dispara, se vê o resultado e se agenda.

import { useEffect, useState } from "react";
import { api, textoErro, type Preparo, type SituacaoPreparo } from "../../api";
import { useAssincrono } from "../../hooks";
import { competenciaAnterior, competenciaLonga, dataHora, qtd } from "../../format";
import { Badge, CaixaErro, Cartao, type Tom } from "../ui";

const SITUACAO: Record<SituacaoPreparo, { rotulo: string; tom: Tom }> = {
  travado: { rotulo: "travado", tom: "critico" },
  aguardando_aprovacao: { rotulo: "propostas para aprovar", tom: "atencao" },
  revisar_fechamento: { rotulo: "revisar o fechamento", tom: "info" },
  pronto: { rotulo: "pronto", tom: "bom" },
};

const ITEM: Record<string, string> = { bloqueio: "⛔", aviso: "•", proposta: "→", ok: "✓" };

export function PrepararMes({ aoPreparar }: { aoPreparar?: () => void }) {
  const [competencia, setCompetencia] = useState(competenciaAnterior());
  const [preparo, setPreparo] = useState<Preparo | null>(null);
  const [rodando, setRodando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const historico = useAssincrono(() => api.preparos(), []);
  const conf = useAssincrono(() => api.configuracaoEscritorio(), []);
  const [dia, setDia] = useState("");
  const [salvo, setSalvo] = useState<string | null>(null);

  useEffect(() => {
    if (conf.dados) setDia(conf.dados.dia_preparo_auto ? String(conf.dados.dia_preparo_auto) : "");
  }, [conf.dados]);
  // abre o último preparo, se houver
  useEffect(() => {
    const ultimo = historico.dados?.[0];
    if (ultimo && !preparo) void api.preparo(ultimo.id).then(setPreparo).catch(() => {});
  }, [historico.dados, preparo]);

  async function preparar() {
    setRodando(true);
    setErro(null);
    try {
      setPreparo(await api.preparar(competencia));
      historico.recarregar();
      aoPreparar?.();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setRodando(false);
    }
  }

  async function salvarDia() {
    setSalvo(null);
    try {
      const c = await api.salvarConfiguracaoEscritorio({ dia_preparo_auto: dia ? Number(dia) : null });
      setSalvo(c.dia_preparo_auto ? `Roda sozinho todo dia ${c.dia_preparo_auto}, para o mês anterior.` : "Preparo automático desligado.");
    } catch (e) {
      setSalvo(textoErro(e));
    }
  }

  const contagem = (s: SituacaoPreparo) => preparo?.clientes.filter((c) => c.situacao === s).length ?? 0;

  return (
    <Cartao titulo="Preparar o mês">
      <p className="suave">
        Confere cada cliente em código: dados do mês, fontes, duplicidades, contas sem grupo, pendências e fechamento. O que der para resolver vira
        proposta acima; nada é feito sem a sua aprovação.
      </p>
      <div className="preparo-acoes">
        <label className="campo">
          <span>Mês</span>
          <input type="month" value={competencia} onChange={(e) => setCompetencia(e.target.value)} />
        </label>
        <button type="button" className="btn btn-pri" disabled={rodando || !competencia} onClick={() => void preparar()}>
          {rodando ? "Conferindo a carteira…" : "Preparar a carteira"}
        </button>
        <label className="campo">
          <span>Rodar sozinho no dia</span>
          <select value={dia} onChange={(e) => setDia(e.target.value)}>
            <option value="">desligado</option>
            {Array.from({ length: 28 }, (_, i) => i + 1).map((d) => (
              <option key={d} value={d}>{d}</option>
            ))}
          </select>
        </label>
        <button type="button" className="btn btn-sec" onClick={() => void salvarDia()}>Salvar</button>
      </div>
      {salvo && <small className="suave bloco">{salvo}</small>}
      {erro && <CaixaErro mensagem={erro} />}

      {preparo && (
        <div className="preparo">
          <div className="preparo-cab">
            <strong>{competenciaLonga(preparo.competencia)}</strong>
            <small className="suave">
              {preparo.origem === "automatico" ? "automático" : `por ${preparo.iniciado_por ?? "—"}`} em {dataHora(preparo.criado_em)}
            </small>
            {(Object.keys(SITUACAO) as SituacaoPreparo[]).map((s) =>
              contagem(s) > 0 ? (
                <Badge key={s} tom={SITUACAO[s].tom} semIcone>
                  {contagem(s)} {SITUACAO[s].rotulo}
                </Badge>
              ) : null,
            )}
          </div>
          <ul className="preparo-lista">
            {preparo.clientes.map((c) => (
              <li key={c.cliente_id}>
                <details open={c.situacao === "travado"}>
                  <summary>
                    <strong>{c.cliente}</strong> <Badge tom={SITUACAO[c.situacao].tom}>{SITUACAO[c.situacao].rotulo}</Badge>
                  </summary>
                  <ul className="preparo-itens">
                    {c.itens.map((i, k) => (
                      <li key={k} className={`preparo-${i.tipo}`}>
                        <span aria-hidden="true">{ITEM[i.tipo]}</span> {i.texto}
                      </li>
                    ))}
                  </ul>
                </details>
              </li>
            ))}
          </ul>
        </div>
      )}
      {(historico.dados?.length ?? 0) > 1 && (
        <details className="imp-detalhe">
          <summary>Preparos anteriores</summary>
          <ul className="preparo-itens">
            {historico.dados!.slice(1).map((h) => (
              <li key={h.id}>
                <button type="button" className="btn-link" onClick={() => void api.preparo(h.id).then(setPreparo)}>
                  {competenciaLonga(h.competencia)} · {dataHora(h.criado_em)}
                </button>{" "}
                <small className="suave">
                  {qtd(h.travados, "travado", "travados")}, {h.aguardando_aprovacao} com propostas, {qtd(h.prontos, "pronto", "prontos")}
                </small>
              </li>
            ))}
          </ul>
        </details>
      )}
    </Cartao>
  );
}
