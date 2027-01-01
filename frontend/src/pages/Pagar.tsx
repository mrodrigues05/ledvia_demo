import { useState } from "react";
import { Link } from "react-router-dom";
import { api, textoErro, type Cobranca } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competenciaLonga, data, horaLocal, moeda } from "../format";
import { toast } from "sonner";
import { Copy, FileText, QrCode } from "lucide-react";
import { AvisoPrevia, comoAprovado, useMesAprovado } from "../components/MesAprovado";
import { CaixaErro, Modal, Skeleton } from "../components/ui";
import { SeloRegra } from "../components/AvisoRegra";
import { ContaDoImposto, NOME_REGIME, useImpostoDoRegime } from "../components/ImpostoRegime";

/** O que o cliente tem a pagar: a estimativa do imposto e as contas vencidas. Não emite guia. */
export function Pagar() {
  const { cliente } = useEstado();
  const mes = useMesAprovado();
  const [conta, setConta] = useState(false);
  const id = cliente?.id ?? null;
  const simples = !!cliente && (cliente.regime_tributario == null || cliente.regime_tributario === "simples_nacional");
  const base = useAssincrono(id !== null && mes.pronto ? () => api.resumo(id, mes.ultimo || undefined) : null, [id, mes.pronto, mes.ultimo]);
  // mês aprovado: o número é o que o contador aprovou, igual ao Início
  const { resumo, mudou } = base.dados ? comoAprovado(base.dados, mes.aprovados) : { resumo: null, mudou: false };
  const comp = resumo?.competencia ?? "";
  const [versao, setVersao] = useState(0);
  const guias = useAssincrono(id !== null ? () => api.guiasDoCliente(id) : null, [`${id}-${versao}`]);
  const cobrancas = useAssincrono(id !== null ? () => api.cobrancasDoCliente(id) : null, [id]);
  const [pix, setPix] = useState<Cobranca | null>(null);
  const das = useAssincrono(id !== null && simples && comp ? () => api.simples(id, comp) : null, [id, simples, comp]);
  const outro = useImpostoDoRegime(id, cliente?.regime_tributario, comp);
  const [contaOutro, setContaOutro] = useState(false);
  if (!cliente) return null;
  const d = das.dados;
  return (
    <div className="pagina">
      <div className="meu">
        <header>
          <h1>Pagar</h1>
          <p className="suave">{comp ? `Com os números de ${competenciaLonga(comp)}` : "Carregando…"}</p>
        </header>
        {mes.previa(comp) && <AvisoPrevia comp={comp} />}
        {mudou && <p className="aviso-previa" role="status">Entraram mudanças depois da revisão. As contas vencidas são as que o seu contador aprovou{simples && "; a estimativa do imposto já usa os lançamentos de agora"}.</p>}
        {base.erro && <CaixaErro mensagem={base.erro} aoTentar={base.recarregar} />}
        {!resumo && !base.erro && <Skeleton altura={160} />}
        {resumo && (
          <section className="cartao meu-pagar"><ul className="meu-lista">
            {simples ? (
              das.erro ? (
                <li><div><span>Simples Nacional (DAS)<small>{das.erro.toLowerCase().includes("anexo") ? "O escritório ainda não informou o anexo da empresa." : das.erro}</small></span></div></li>
              ) : d ? (
                <li><button type="button" onClick={() => setConta(true)}><span><strong>Simples Nacional (DAS), estimativa</strong><small>toque para ver a conta</small><SeloRegra formulas={["simples_das"]} cliente competencia={d.competencia} afetadas={d.regras_afetadas} /></span><span className="num">{moeda(d.das_estimado)}</span></button></li>
              ) : <li><Skeleton altura={44} /></li>
            ) : outro.imposto ? (
              outro.imposto.valor === null ? (
                <li><div><span>{outro.imposto.titulo}<small>{outro.imposto.falta}</small></span></div></li>
              ) : (
                <li><button type="button" onClick={() => setContaOutro(true)}><span><strong>{outro.imposto.titulo}, estimativa</strong><small>{outro.imposto.detalhe} · toque para ver a conta</small></span><span className="num">{moeda(outro.imposto.valor)}</span></button></li>
              )
            ) : outro.erro ? (
              <li><div><span>Impostos<small>{outro.erro}</small></span></div></li>
            ) : outro.carregando ? (
              <li><Skeleton altura={44} /></li>
            ) : (
              <li><div><span>Impostos<small>A estimativa do {NOME_REGIME[cliente.regime_tributario ?? ""] ?? "regime da sua empresa"} ainda não está na Ledvia. Peça os valores ao seu escritório.</small></span></div></li>
            )}
            <li><div><span>Contas vencidas<small>o que já venceu e ainda não foi pago</small></span><span className="num">{moeda(resumo.a_pagar_vencido)}</span></div></li>
          </ul></section>
        )}
        {Array.isArray(guias.dados) && guias.dados.length > 0 && (
          <section className="cartao guias-portal">
            <h2>Guias do seu escritório</h2>
            <ul className="meu-lista">
              {guias.dados.map((g) => (
                <li key={g.id}>
                  <button
                    type="button"
                    onClick={async () => {
                      try {
                        await api.abrirGuia(cliente.id, g.id);
                        setVersao((v) => v + 1);
                      } catch (e) {
                        toast.error(textoErro(e));
                      }
                    }}
                  >
                    <span>
                      <strong><FileText size={15} aria-hidden="true" /> {g.nome}</strong>
                      <small>
                        referência {g.competencia} · vence {data(g.vencimento)}
                        {g.paga_em ? " · paga" : g.aberta_em ? ` · aberta em ${horaLocal(g.aberta_em)}` : " · toque para abrir"}
                      </small>
                    </span>
                    <span className="num">{g.valor == null ? "ver guia" : moeda(g.valor)}</span>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}
        {Array.isArray(cobrancas.dados) && cobrancas.dados.length > 0 && (
          <section className="cartao honor-portal">
            <h2>Honorários do escritório</h2>
            <ul className="meu-lista">
              {cobrancas.dados.map((b) => (
                <li key={b.id}>
                  {b.pix && !b.paga_em ? (
                    <button type="button" onClick={() => setPix(b)}>
                      <span>
                        <strong><QrCode size={15} aria-hidden="true" /> {competenciaLonga(b.competencia)}</strong>
                        <small>vence {data(b.vencimento)}{b.situacao === "atrasado" ? " · em atraso" : ""} · toque para pagar com Pix</small>
                      </span>
                      <span className="num">{moeda(b.valor_centavos / 100)}</span>
                    </button>
                  ) : (
                    <div>
                      <span>
                        {competenciaLonga(b.competencia)}
                        <small>{b.paga_em ? "paga" : `vence ${data(b.vencimento)} · peça o Pix ao seu escritório`}</small>
                      </span>
                      <span className="num">{moeda(b.valor_centavos / 100)}</span>
                    </div>
                  )}
                </li>
              ))}
            </ul>
          </section>
        )}
        <p className="suave">A estimativa serve para você se programar. A guia, com o valor final e o vencimento, é a que o seu escritório envia. Dúvida? <Link className="link" to="/assistente">Pergunte</Link>.</p>
      </div>
      {pix && (
        <Modal titulo={`Honorários · ${competenciaLonga(pix.competencia)}`} aoFechar={() => setPix(null)}>
          <div className="honor-pix">
            {pix.qr_svg && <img className="honor-qr" src={`data:image/svg+xml;utf8,${encodeURIComponent(pix.qr_svg)}`} alt="QR code do Pix" />}
            <p><strong>{moeda(pix.valor_centavos / 100)}</strong> · vence {data(pix.vencimento)}</p>
            <p className="suave">{pix.conta}</p>
            <label className="campo">
              <span>Pix copia e cola</span>
              <textarea readOnly rows={4} value={pix.pix ?? ""} onFocus={(e) => e.currentTarget.select()} />
            </label>
            <button
              type="button"
              className="btn btn-pri"
              onClick={async () => {
                try {
                  await navigator.clipboard.writeText(pix.pix ?? "");
                  toast.success("Código Pix copiado. Cole no app do seu banco.");
                } catch {
                  toast.error("Não deu para copiar. Selecione o código e copie à mão.");
                }
              }}
            >
              <Copy size={15} aria-hidden="true" /> Copiar código
            </button>
            <p className="suave">Depois de pagar, o seu escritório confere no extrato e dá baixa.</p>
          </div>
        </Modal>
      )}
      {contaOutro && outro.imposto && (
        <Modal titulo={outro.imposto.titulo} aoFechar={() => setContaOutro(false)}>
          <ContaDoImposto i={outro.imposto} />
        </Modal>
      )}
      {conta && d && (
        <Modal titulo={`Simples Nacional · ${competenciaLonga(d.competencia)}`} aoFechar={() => setConta(false)}>
          <ol className="das-passos">{d.passos.map((p, i) => <li key={i}>{p}</li>)}</ol>
          {d.avisos.length > 0 && <ul className="das-avisos">{d.avisos.map((a, i) => <li key={i}>{a}</li>)}</ul>}
        </Modal>
      )}
    </div>
  );
}
