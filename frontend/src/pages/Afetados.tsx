// Quem é afetado: para cada regra que muda um valor em 2027, os clientes alcançados e a diferença
// em R$. O servidor (motor::afetados) faz as duas contas, com e sem a mudança; aqui só se mostra.
import { api, type Afetado, type RegraAfetados } from "../api";
import { useAssincrono } from "../hooks";
import { competencia, moeda, moedaComSinal, qtd } from "../format";
import { CaixaErro, Cartao, Skeleton } from "../components/ui";
import { Icone } from "../components/Icone";

function Item({ a }: { a: Afetado }) {
  const e = a.efeito;
  return (
    <div className="oport afet-item">
      <div className="oport-valor">
        {e.calculada && e.diferenca_centavos !== null ? (
          <>
            <strong>{moedaComSinal(e.diferenca_centavos / 100)}</strong>
            <span className="suave">{e.diferenca_centavos > 0 ? "a mais com a mudança" : e.diferenca_centavos < 0 ? "a menos com a mudança" : "sem diferença"}</span>
          </>
        ) : (
          <>
            <strong className="afet-sem-valor">Afetado</strong>
            <span className="suave">diferença não calculada</span>
          </>
        )}
      </div>
      <div className="oport-corpo">
        <span className="afet-nome">{a.nome}</span>
        {e.calculada && e.com_centavos !== null && e.sem_centavos !== null && (
          <span className="suave">
            Sem a mudança {moeda(e.sem_centavos / 100)} · com a mudança {moeda(e.com_centavos / 100)}
          </span>
        )}
        {e.motivo && <p className="afet-motivo"><Icone nome="info" tamanho={14} /> <span><strong>Por que não calculada:</strong> {e.motivo}</span></p>}
        <details className="das-conta">
          <summary>Ver a conta</summary>
          <ol className="das-passos">{e.conta.map((p) => <li key={p}>{p}</li>)}</ol>
          {e.passos_com.length > 0 && (
            <details className="das-conta">
              <summary>Conta completa, com e sem a mudança</summary>
              <p className="suave">Com a mudança:</p>
              <ol className="das-passos">{e.passos_com.map((p) => <li key={p}>{p}</li>)}</ol>
              <p className="suave">Sem a mudança:</p>
              <ol className="das-passos">{e.passos_sem.map((p) => <li key={p}>{p}</li>)}</ol>
            </details>
          )}
        </details>
      </div>
    </div>
  );
}

export function Regra({ r }: { r: RegraAfetados }) {
  const calculados = r.afetados.length - r.nao_calculados;
  return (
    <Cartao
      titulo={`Regra ${r.regra} · ${r.titulo}`}
      acao={
        <span className="suave">
          {qtd(r.afetados.length, "cliente afetado", "clientes afetados")}
          {calculados > 0 && ` · soma ${moedaComSinal(r.soma_centavos / 100)}`}
        </span>
      }
    >
      <p className="suave afet-mudanca">{r.mudanca}</p>
      {r.afetados.length === 0 ? (
        <p className="afet-nenhum">Nenhum cliente da carteira é afetado.</p>
      ) : (
        <div className="oport-lista">
          {r.afetados.map((a) => <Item key={a.cliente_id} a={a} />)}
        </div>
      )}
    </Cartao>
  );
}

export function Afetados() {
  const res = useAssincrono(() => api.afetados(), []);
  const d = res.dados;
  return (
    <div className="pagina pagina-analise">
      <header className="pagina-cab">
        <div>
          <p className="analise-sobre">Carteira · Reforma tributária</p>
          <h1>Quem é afetado pelas regras de 2027</h1>
          <p className="suave">
            Para cada regra que muda um valor, os clientes da carteira que ela alcança e a diferença no DAS
            {d ? ` de ${competencia(d.competencia)}` : ""}. O motor faz a conta com e sem a mudança, e a conta fica à mostra.
          </p>
        </div>
      </header>
      {res.erro && <CaixaErro mensagem={res.erro} aoTentar={res.recarregar} />}
      {d && (
        <p className="aviso-previa" role="status">
          <Icone nome="alerta" tamanho={16} />
          <span>
            <strong>Prévia.</strong> Estimativa sobre {qtd(d.clientes_olhados, "cliente", "clientes")}: os meses ainda não lançados repetem o último mês lançado, e as regras de 2027 ainda estão a confirmar. Confira no PGDAS-D.
          </span>
        </p>
      )}
      {res.carregando && !d ? <Skeleton altura={240} /> : d?.regras.map((r) => <Regra key={r.caso} r={r} />)}
    </div>
  );
}
