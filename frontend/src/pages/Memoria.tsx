import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { api, textoErro } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { competencia, dataHora, qtd } from "../format";
import { Icone } from "../components/Icone";
import { Badge, CaixaErro, Skeleton, Vazio } from "../components/ui";

/** Memória do escritório: tudo o que a equipe anotou sobre os meses dos clientes. */
export function Memoria() {
  const [busca, setBusca] = useState("");
  const [termo, setTermo] = useState("");
  // espera a pessoa parar de digitar
  useEffect(() => {
    const t = setTimeout(() => setTermo(busca.trim()), 250);
    return () => clearTimeout(t);
  }, [busca]);
  const r = useAssincrono(() => api.memoria(termo || undefined), [termo]);
  const { selecionar } = useEstado();
  const ir = useNavigate();
  const [erro, setErro] = useState<string | null>(null);
  const lista = r.dados ?? [];

  async function apagar(cliente: number, id: number) {
    setErro(null);
    try {
      await api.apagarAnotacao(cliente, id);
      r.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  return (
    <div className="pagina acab">
      <header className="pagina-cab">
        <div>
          <h1>Memória do escritório</h1>
          <p className="suave">
            O que a equipe anotou sobre os meses dos clientes. Volta junto da mesma conta nos meses seguintes, entra no contexto
            da IA e, quando marcado como “não se repete”, o motor mostra o resultado sem o evento. O cliente não vê.
          </p>
        </div>
      </header>
      <label className="campo memoria-busca">
        Buscar
        <input type="search" value={busca} onChange={(e) => setBusca(e.target.value)} placeholder="Cliente, conta ou texto" />
      </label>
      {erro && <CaixaErro mensagem={erro} />}
      {r.erro ? (
        <CaixaErro mensagem={r.erro} aoTentar={r.recarregar} />
      ) : r.carregando && !r.dados ? (
        <Skeleton altura={160} />
      ) : lista.length === 0 ? (
        <Vazio titulo={termo ? "Nada encontrado" : "Nenhuma anotação ainda"} icone="memoria">
          <p className="suave">
            {termo ? "Tente outro termo." : "Em Fechamento → Por que mudou, use “Anotar o motivo” numa causa. A anotação aparece aqui."}
          </p>
        </Vazio>
      ) : (
        <>
          <p className="suave">{qtd(lista.length, "anotação", "anotações")}</p>
          <ul className="memoria-lista">
            {lista.map((a) => (
              <li key={a.id} className="memoria-item">
                <div className="memoria-item-cab">
                  <strong>
                    {a.cliente} · {competencia(a.competencia)} · {a.conta || "o mês todo"}
                  </strong>
                  {a.nao_recorrente && <Badge tom="info" semIcone>não se repete</Badge>}
                </div>
                <span>{a.texto}</span>
                <span className="suave">
                  {a.autor}, {dataHora(a.criada_em)}
                </span>
                <div className="porque-acoes">
                  <button
                    type="button"
                    className="link"
                    onClick={() => {
                      selecionar(a.cliente_id);
                      ir("/fechamento");
                    }}
                  >
                    <Icone nome="fechamento" tamanho={12} /> Abrir o fechamento
                  </button>
                  <button type="button" className="link" onClick={() => void apagar(a.cliente_id, a.id)}>
                    Apagar
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
