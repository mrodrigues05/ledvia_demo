import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { api, type Cliente, type LinhaCarteira } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, moeda, pct, qtd } from "../format";
import { textoAviso } from "../components/AvisosDoMes";
import { Situacao } from "../components/Situacao";
import { useAcesso } from "../components/Acesso";
import { EDITA_CADASTRO, EditarCliente, NovoCliente } from "../components/NovoCliente";
import { faltaCurta, faltaNoCadastro } from "../cadastro";
import { LOCAL } from "../local/servidor";
import { CaixaErro, Modal, Skeleton, Vazio } from "../components/ui";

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

/** Carteira do escritório: quem precisa de trabalho primeiro, e qual é o próximo passo. */
export function Carteira() {
  const res = useAssincrono(() => api.carteira(), []);
  // à parte, para a lista não esperar
  const avisos = useAssincrono(LOCAL ? null : () => api.avisosDaCarteira(), []);
  const { selecionar, clientes, carregandoClientes } = useEstado();
  const podeEditar = useAcesso().usuario.papel !== "cliente" && EDITA_CADASTRO;
  const navegar = useNavigate();
  const linhas = res.dados ?? [];
  // sem nenhum cliente, quem responde é a tela de boas-vindas, assim que a lista chegar
  const pronta = res.dados !== null && (linhas.length > 0 || !carregandoClientes);
  const n = (f: LinhaCarteira["fechamento"]) => linhas.filter((l) => l.fechamento === f).length;
  const proximo = linhas.find((l) => l.fechamento === "rascunho") ?? linhas.find((l) => l.fechamento === null && !semNumeros(l));
  const [novo, setNovo] = useState(false);
  const [editando, setEditando] = useState<Cliente | null>(null);
  const meses = new Set(linhas.map((l) => l.competencia));

  function abrir(id: number, para: string) {
    selecionar(id);
    navegar(para);
  }

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Carteira{meses.size === 1 && ` · ${competencia([...meses][0])}`}</h1>
          <p className="suave">
            {pronta ? `${qtd(linhas.length, "cliente", "clientes")}: ${n(null)} para gerar, ${n("rascunho")} para revisar, ${qtd(n("revisado"), "revisado", "revisados")}` : "Carregando a carteira…"}
          </p>
        </div>
        <div className="acoes-linha">
          <button type="button" className="btn btn-sec" onClick={() => setNovo(true)}>Novo cliente</button>
          {proximo && (
            <button type="button" className="btn btn-pri" onClick={() => abrir(proximo.cliente_id, `/fechamento?competencia=${proximo.competencia}`)}>
              {proximo.fechamento === "rascunho" ? "Revisar o próximo" : "Gerar o próximo"}
            </button>
          )}
        </div>
      </header>

      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {!pronta && !res.erro && <Skeleton altura={320} />}
      {pronta && linhas.length === 0 && <Vazio titulo="Nenhum cliente ainda" icone="pessoa" />}
      {linhas.length > 0 && (
        <div className="tabela-rolagem">
          <table className="tabela tabela-carteira">
            <thead>
              <tr>
                <th>Cliente</th>
                <th className="so-largo">Fechamento</th>
                <th className="num so-largo">Receita</th>
                <th className="num">Resultado</th>
                <th className="num so-largo">Margem</th>
                <th className="num so-largo">Vencido a receber</th>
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
                    <td>
                      <button type="button" className="carteira-nome" onClick={() => abrir(l.cliente_id, "/resumo")}>{l.nome}</button>
                      {sinais.length > 0 && <small className={`bloco ${sinais[0].tom === "critico" ? "negativo" : "suave"}`} title={sinais.map((s) => s.texto).join("\n")}>{sinais[0].texto}{sinais.length > 1 && ` (+${sinais.length - 1})`}</small>}
                      {aviso && <button type="button" className="link bloco aviso-mes" onClick={() => abrir(l.cliente_id, "/dia-a-dia")}>{aviso}</button>}
                      {falta && <button type="button" className="link bloco" title={faltaNoCadastro(cadastro)} onClick={() => setEditando(cadastro)}>{falta}</button>}
                    </td>
                    <td className="so-largo"><Situacao s={l.fechamento ?? "sem_fechamento"} />{meses.size > 1 && <small className="suave bloco">{competencia(l.competencia)}</small>}</td>
                    <td className="num so-largo">{moeda(l.receita)}</td>
                    <td className={`num${l.resultado < 0 ? " negativo" : ""}`}>{moeda(l.resultado)}</td>
                    <td className="num so-largo">{pct(l.margem)}</td>
                    <td className={`num so-largo${l.a_receber_vencido === 0 ? " zero" : ""}`}>{moeda(l.a_receber_vencido)}</td>
                    <td>{p ? <button type="button" className="link" onClick={() => abrir(l.cliente_id, p.para)}>{p.texto}</button> : <span className="suave">Nada pendente</span>}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      <p className="nota-pagina">
        A ordem vem de regras fixas sobre os números do motor: prejuízo; margem abaixo de 5%; vencidos a receber acima de 10% da
        receita (crítico acima de 30%); fonte com erro ou desatualizada; fechamento não gerado ou não revisado; pendências de dados. {!LOCAL && "Os avisos do mês em curso não mudam a ordem: abra o aviso para ver a conta."}
        {avisos.erro && " Os avisos do mês em curso não carregaram agora."}
      </p>
      {novo && <Modal titulo="Novo cliente" aoFechar={() => setNovo(false)}><NovoCliente /></Modal>}
      {editando && <Modal titulo="Editar cadastro" aoFechar={() => setEditando(null)}><EditarCliente cliente={editando} aoSalvar={() => { setEditando(null); res.recarregar(); }} /></Modal>}
    </div>
  );
}
