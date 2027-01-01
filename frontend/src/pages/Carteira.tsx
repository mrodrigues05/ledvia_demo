import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { toast } from "sonner";
import { ArrowRight, ChevronRight, CircleCheck, CircleDashed, CircleDot, Sparkles, TriangleAlert } from "lucide-react";
import { api, type Cliente, type LinhaCarteira, type ListaOportunidades } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, competenciaLonga, moeda, pct, qtd } from "../format";
import { NumeroAnimado, ValorAnimado } from "../components/Valor";
import { textoAviso } from "../components/AvisosDoMes";
import { Situacao } from "../components/Situacao";
import { useAcesso } from "../components/Acesso";
import { EDITA_CADASTRO, EditarCliente, NovoCliente } from "../components/NovoCliente";
import { faltaCurta, faltaNoCadastro } from "../cadastro";
import { LOCAL } from "../local/servidor";
import { Cartao, CaixaErro, Modal, Skeleton, Vazio } from "../components/ui";
import { PendenciasCadastro } from "../components/PendenciasCadastro";

/** Mês sem nenhum número: gerar daria um fechamento zerado. */
const semNumeros = (l: LinhaCarteira) => l.receita === 0 && l.resultado === 0 && l.a_receber_vencido === 0 && l.a_pagar_vencido === 0;

/** Regra fixa: primeiro o dado, depois o fechamento, depois o que os sinais do motor apontam. */
function passo(l: LinhaCarteira): { texto: string; para: string } | null {
  if (l.fontes_com_problema > 0) return { texto: "Resolver fonte de dados", para: "/fontes" };
  if (l.fechamento === null && semNumeros(l)) return { texto: "Enviar os dados do mês", para: "/fontes" };
  if (l.fechamento === null) return { texto: "Gerar fechamento", para: `/fechamento?competencia=${l.competencia}` };
  if (l.fechamento === "rascunho") return { texto: "Revisar fechamento", para: `/fechamento?competencia=${l.competencia}` };
  if (l.sinais.length > 0) return { texto: "Ver pontos de atenção", para: "/resumo" };
  return null;
}

/** Saudação pela hora de quem abre a tela. */
function saudacao(hora = new Date().getHours()): string {
  return hora < 12 ? "Bom dia" : hora < 18 ? "Boa tarde" : "Boa noite";
}

/** As maiores oportunidades abertas, como o servidor calculou (a tela de Oportunidades mostra a conta). */
function PainelOportunidades({ dados }: { dados: ListaOportunidades }) {
  const t = dados.totais;
  const abertas = dados.itens.filter((o) => !o.decisao).sort((a, b) => b.valor_centavos - a.valor_centavos).slice(0, 4);
  return (
    <Cartao titulo="Oportunidades" acao={<Link to="/oportunidades" className="link">Ver todas</Link>} className="carteira-oport">
      <div className="carteira-oport-total">
        <strong><ValorAnimado v={t.encontrado_centavos / 100} /></strong>
        <span className="suave">encontrados em {qtd(t.clientes, "cliente", "clientes")}; o código fez cada conta</span>
      </div>
      {abertas.length > 0 && (
        <ul className="carteira-oport-lista">
          {abertas.map((o) => (
            <li key={`${o.cliente_id}-${o.chave}`}>
              <div className="carteira-oport-linha">
                <span>{o.titulo}</span>
                <strong className="num">{moeda(o.valor_centavos / 100)}</strong>
              </div>
              <small className="suave">{o.cliente} · {competencia(o.competencia)}{o.ressalva && ` · ${o.ressalva}`}</small>
            </li>
          ))}
        </ul>
      )}
    </Cartao>
  );
}

/** Carteira do escritório: quem precisa de trabalho primeiro, e qual é o próximo passo. */
export function Carteira() {
  const res = useAssincrono(() => api.carteira(), []);
  // à parte, para a lista não esperar
  const avisos = useAssincrono(LOCAL ? null : () => api.avisosDaCarteira(), []);
  // o mesmo dado da tela de Oportunidades, sem conta nova
  const oport = useAssincrono(LOCAL ? null : () => api.oportunidades(), []);
  const { selecionar, clientes, carregandoClientes } = useEstado();
  const { usuario } = useAcesso();
  const podeEditar = usuario.papel !== "cliente" && EDITA_CADASTRO;
  const navegar = useNavigate();
  const linhas = res.dados ?? [];
  // sem nenhum cliente, quem responde é a tela de boas-vindas, assim que a lista chegar
  const pronta = res.dados !== null && (linhas.length > 0 || !carregandoClientes);
  const n = (f: LinhaCarteira["fechamento"]) => linhas.filter((l) => l.fechamento === f).length;
  const proximo = linhas.find((l) => l.fechamento === "rascunho") ?? linhas.find((l) => l.fechamento === null && !semNumeros(l));
  const [novo, setNovo] = useState(false);
  const [editando, setEditando] = useState<Cliente | null>(null);
  // cadastro a completar (anexo, fator R, CNAE…): a lista que a migração da carteira deixa
  const pendentes = useAssincrono(podeEditar && !LOCAL ? () => api.cadastroPendente() : null, [clientes.length]);
  const [verPendentes, setVerPendentes] = useState(false);
  const meses = new Set(linhas.map((l) => l.competencia));

  function abrir(id: number, para: string) {
    selecionar(id);
    navegar(para);
  }

  const mes = meses.size === 1 ? [...meses][0] : null;
  const temOport = !!oport.dados && oport.dados.totais.encontrado_centavos > 0;
  const kpis = [
    { rotulo: "Para revisar", v: n("rascunho"), I: CircleDot, tom: "atencao", nota: "fechamentos esperando o seu aceite" },
    { rotulo: "Para gerar", v: n(null), I: CircleDashed, tom: "critico", nota: "falta gerar ou enviar os dados" },
    { rotulo: "Revisados", v: n("revisado"), I: CircleCheck, tom: "bom", nota: `de ${qtd(linhas.length, "cliente", "clientes")}` },
  ];

  return (
    <div className="pagina pagina-carteira">
      <header className="pagina-cab">
        <div>
          <p className="carteira-sobre">{usuario.escritorio} · Carteira{mes && ` · fechamento de ${competenciaLonga(mes)}`}</p>
          <h1 className="carteira-saudacao">{saudacao()}, {usuario.nome.split(" ")[0]}.</h1>
          {!pronta && <p className="suave">Carregando a carteira…</p>}
          {pronta && !!pendentes.dados?.length && (
            <button type="button" className="link l9-pendentes" onClick={() => setVerPendentes(true)}>
              {qtd(pendentes.dados.length, "cliente com cadastro a completar", "clientes com cadastro a completar")}
            </button>
          )}
        </div>
        <div className="acoes-linha">
          {podeEditar && <Link to="/importar-carteira" className="btn btn-sec">Importar carteira</Link>}
          <button type="button" className="btn btn-sec" onClick={() => setNovo(true)}>Novo cliente</button>
          {proximo && (
            <button type="button" className="btn btn-pri" onClick={() => abrir(proximo.cliente_id, `/fechamento?competencia=${proximo.competencia}`)}>
              {proximo.fechamento === "rascunho" ? "Revisar o próximo" : "Gerar o próximo"}
              <ArrowRight size={16} strokeWidth={2} aria-hidden className="icone" />
            </button>
          )}
        </div>
      </header>

      {pronta && linhas.length > 0 && (
        <div className={`carteira-kpis${temOport ? " com-oport" : ""}`}>
          {kpis.map((k) => (
            <div key={k.rotulo} className={`kpi tom-${k.tom}`}>
              <span className="kpi-rotulo"><k.I size={15} strokeWidth={2} aria-hidden className="icone" />{k.rotulo}</span>
              <strong className="kpi-valor"><NumeroAnimado v={k.v} /></strong>
              <span className="kpi-nota">{k.nota}</span>
            </div>
          ))}
          {temOport && oport.dados && (
            <Link to="/oportunidades" className="kpi kpi-oport">
              <span className="kpi-rotulo"><Sparkles size={15} strokeWidth={2} aria-hidden className="icone" />Oportunidades</span>
              <strong className="kpi-valor"><ValorAnimado v={oport.dados.totais.encontrado_centavos / 100} /></strong>
              <span className="kpi-nota">em {qtd(oport.dados.totais.clientes, "cliente", "clientes")}</span>
            </Link>
          )}
        </div>
      )}

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {!pronta && !res.erro && <Skeleton altura={320} />}
      {pronta && linhas.length === 0 && <Vazio titulo="Nenhum cliente ainda" icone="pessoa" />}
      {linhas.length > 0 && (
        <div className={`carteira-grade${temOport ? " com-lado" : ""}`}>
          <section className="cartao carteira-cartao" aria-label="Clientes">
            <div className="carteira-cartao-cab">
              <h2>Clientes</h2>
              <span className="suave">{qtd(linhas.length, "cliente", "clientes")}, em ordem de prioridade</span>
            </div>
            <div className="tabela-rolagem">
              <table className="tabela tabela-carteira">
                <thead>
                  <tr>
                    <th>Cliente</th>
                    <th>Fechamento</th>
                    <th className="num">Receita</th>
                    <th className="num">Resultado</th>
                    <th className="num">Vencido a receber</th>
                    <th>Próximo passo</th>
                  </tr>
                </thead>
                <tbody>
                  {linhas.map((l) => {
                    const p = passo(l);
                    const cadastro = podeEditar ? clientes.find((c) => c.id === l.cliente_id) : undefined;
                    const falta = cadastro && faltaCurta(cadastro);
                    // o que já está na coluna do fechamento não se repete aqui
                    const sinais = l.sinais.filter((s) => !/fechamento/i.test(s.texto));
                    const doMes = avisos.dados?.find((a) => a.cliente_id === l.cliente_id);
                    const aviso = doMes && textoAviso(doMes);
                    return (
                      <tr key={l.cliente_id}>
                        <td className="c-nome">
                          <button type="button" className="carteira-nome" onClick={() => abrir(l.cliente_id, "/resumo")}>{l.nome}</button>
                          {sinais.length > 0 && (
                            <small className={`carteira-alerta tom-${sinais[0].tom}`} title={sinais.map((s) => s.texto).join("\n")}>
                              <TriangleAlert size={13} strokeWidth={2} aria-hidden className="icone" />
                              <span>{sinais[0].texto}{sinais.length > 1 && ` (+${sinais.length - 1})`}</span>
                            </small>
                          )}
                          {aviso && <button type="button" className="link bloco aviso-mes" onClick={() => abrir(l.cliente_id, "/dia-a-dia")}>{aviso}</button>}
                          {falta && <button type="button" className="link bloco" title={faltaNoCadastro(cadastro)} onClick={() => setEditando(cadastro)}>{falta}</button>}
                        </td>
                        <td className="c-sit"><Situacao s={l.fechamento ?? "sem_fechamento"} selo />{meses.size > 1 && <small className="suave bloco">{competencia(l.competencia)}</small>}</td>
                        <td className="num c-receita">{moeda(l.receita)}</td>
                        <td className="num c-res">
                          <span className={l.resultado < 0 ? "negativo" : ""}>{moeda(l.resultado)}</span>
                          <small className="bloco suave">margem {pct(l.margem)}</small>
                        </td>
                        <td className={`num c-venc${l.a_receber_vencido === 0 ? " zero suave" : ""}`}>{moeda(l.a_receber_vencido)}</td>
                        <td className="c-passo">
                          {p ? (
                            <button type="button" className="btn-passo" onClick={() => abrir(l.cliente_id, p.para)}>
                              {p.texto}
                              <ChevronRight size={15} strokeWidth={2} aria-hidden className="icone" />
                            </button>
                          ) : (
                            <span className="suave">Nada pendente</span>
                          )}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </section>
          {temOport && oport.dados && <PainelOportunidades dados={oport.dados} />}
        </div>
      )}
      <p className="nota-pagina">
        A ordem vem de regras fixas sobre os números do motor: prejuízo; margem abaixo de 5%; vencidos a receber acima de 10% da
        receita (crítico acima de 30%); fonte com erro ou desatualizada; fechamento não gerado ou não revisado; pendências de dados. {!LOCAL && "Os avisos do mês em curso não mudam a ordem: abra o aviso para ver a conta."}
        {avisos.erro && " Os avisos do mês em curso não carregaram agora."}
      </p>
      {novo && <Modal titulo="Novo cliente" aoFechar={() => setNovo(false)}><NovoCliente /></Modal>}
      {verPendentes && pendentes.dados && <Modal titulo="Cadastro a completar" aoFechar={() => setVerPendentes(false)}><PendenciasCadastro lista={pendentes.dados} /></Modal>}
      {editando && <Modal titulo="Editar cadastro" aoFechar={() => setEditando(null)}><EditarCliente cliente={editando} aoSalvar={() => { setEditando(null); res.recarregar(); pendentes.recarregar(); toast.success("Cadastro salvo"); }} /></Modal>}
    </div>
  );
}
