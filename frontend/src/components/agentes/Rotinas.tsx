// Rotinas em português: a IA traduz o texto num plano feito só de blocos do
// catálogo; o servidor descreve o plano (em código); o contador salva; o
// agendador executa. Nenhum bloco altera a base: preparo, rascunhos e propostas.

import { useState } from "react";
import { api, textoErro, type PlanoRotina, type Rotina } from "../../api";
import { useAssincrono } from "../../hooks";
import { useEstado } from "../../estado";
import { dataHora } from "../../format";
import { Badge, CaixaErro, Cartao, Skeleton } from "../ui";
import { Icone } from "../Icone";

const EXEMPLOS = [
  "Todo dia 3, prepara o mês anterior e gera os rascunhos de fechamento.",
  "Toda segunda, propõe pedido de pendência a quem tiver pelo menos 5 itens sem explicação.",
];

/** Sem IA (ou para quem prefere): o mesmo plano, montado por campos. */
function FormularioRotina({
  aoMontar,
}: {
  aoMontar: (p: PlanoRotina) => void;
}) {
  const [nome, setNome] = useState("Preparo do mês");
  const [agenda, setAgenda] = useState<"mensal" | "semanal" | "manual">(
    "mensal",
  );
  const [dia, setDia] = useState(3);
  const [preparar, setPreparar] = useState(true);
  const [rascunhos, setRascunhos] = useState(false);
  const [pedidos, setPedidos] = useState(false);
  const [minimo, setMinimo] = useState(5);
  function montar() {
    const passos: PlanoRotina["passos"] = [];
    if (preparar) passos.push({ bloco: "preparar_mes", mes: "anterior" });
    if (rascunhos) passos.push({ bloco: "gerar_rascunhos", mes: "anterior" });
    if (pedidos)
      passos.push({ bloco: "propor_pedidos_pendencia", minimo_itens: minimo });
    const a: PlanoRotina["agenda"] =
      agenda === "mensal"
        ? { tipo: "mensal", dia }
        : agenda === "semanal"
          ? { tipo: "semanal", dia_semana: Math.min(dia, 7) }
          : { tipo: "manual" };
    aoMontar({ nome, agenda: a, passos, clientes: null });
  }
  return (
    <div className="rotina-form">
      <label className="campo">
        <span>Nome</span>
        <input
          value={nome}
          maxLength={80}
          onChange={(e) => setNome(e.target.value)}
        />
      </label>
      <label className="campo">
        <span>Quando</span>
        <select
          value={agenda}
          onChange={(e) => setAgenda(e.target.value as typeof agenda)}
        >
          <option value="mensal">todo mês, no dia</option>
          <option value="semanal">toda semana (1 = segunda)</option>
          <option value="manual">só quando eu mandar</option>
        </select>
      </label>
      {agenda !== "manual" && (
        <label className="campo">
          <span>Dia</span>
          <input
            type="number"
            min={1}
            max={agenda === "mensal" ? 28 : 7}
            value={dia}
            onChange={(e) => setDia(Number(e.target.value))}
          />
        </label>
      )}
      <fieldset className="imp-duvida">
        <legend>O que fazer (mês anterior)</legend>
        <label>
          <input
            type="checkbox"
            checked={preparar}
            onChange={(e) => setPreparar(e.target.checked)}
          />{" "}
          preparar o mês (conferências e propostas)
        </label>
        <label>
          <input
            type="checkbox"
            checked={rascunhos}
            onChange={(e) => setRascunhos(e.target.checked)}
          />{" "}
          gerar os rascunhos de fechamento
        </label>
        <label>
          <input
            type="checkbox"
            checked={pedidos}
            onChange={(e) => setPedidos(e.target.checked)}
          />{" "}
          propor pedido de pendência a quem tiver pelo menos
          <input
            type="number"
            min={1}
            max={500}
            value={minimo}
            onChange={(e) => setMinimo(Number(e.target.value))}
            style={{ width: 64 }}
          />{" "}
          {minimo === 1 ? "item" : "itens"}
        </label>
      </fieldset>
      <button
        type="button"
        className="btn btn-sec btn-sm"
        disabled={!preparar && !rascunhos && !pedidos}
        onClick={montar}
      >
        Ver o plano
      </button>
    </div>
  );
}

function NovaRotina({ aoSalvar }: { aoSalvar: () => void }) {
  const [escolheuFormulario, setPorFormulario] = useState(false);
  // sem IA no servidor, só o formulário funciona: não oferecemos o texto
  const { saude } = useEstado();
  const semIa = saude !== null && !saude.ia_configurada;
  const porFormulario = escolheuFormulario || semIa;
  const [texto, setTexto] = useState("");
  const [rascunho, setRascunho] = useState<{
    plano: PlanoRotina;
    descricao: string[];
    duvidas: string[];
  } | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

  async function montar() {
    setOcupado(true);
    setErro(null);
    setRascunho(null);
    try {
      setRascunho(await api.rascunhoRotina(texto));
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  async function salvar() {
    if (!rascunho) return;
    setOcupado(true);
    setErro(null);
    try {
      await api.criarRotina(rascunho.plano, texto || undefined);
      setTexto("");
      setRascunho(null);
      aoSalvar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  function montarPorFormulario(plano: PlanoRotina) {
    // a descrição definitiva vem do servidor ao salvar; aqui, uma prévia simples
    const linhas = plano.passos.map((x) =>
      x.bloco === "preparar_mes"
        ? "preparar o mês anterior"
        : x.bloco === "gerar_rascunhos"
          ? "gerar os rascunhos do mês anterior"
          : `propor pedidos a quem tiver ${x.minimo_itens}+ itens`,
    );
    setTexto("");
    setRascunho({ plano, descricao: linhas, duvidas: [] });
  }

  return (
    <div className="rotina-nova">
      {semIa ? (
        <p className="suave">A IA não está configurada neste servidor: monte a rotina pelo formulário.</p>
      ) : (
      <div className="acoes-linha">
        <button
          type="button"
          className="btn-link"
          onClick={() => {
            setPorFormulario(!porFormulario);
            setRascunho(null);
            setErro(null);
          }}
        >
          {porFormulario
            ? "Descrever em português (com a IA)"
            : "Montar pelo formulário (sem IA)"}
        </button>
      </div>
      )}
      {porFormulario ? (
        <FormularioRotina aoMontar={montarPorFormulario} />
      ) : (
        <>
          <label className="campo">
            <span>Descreva a rotina</span>
            <textarea
              rows={3}
              maxLength={1000}
              value={texto}
              placeholder={EXEMPLOS[0]}
              onChange={(e) => setTexto(e.target.value)}
            />
          </label>
          <div className="chips">
            <span className="suave">Exemplos:</span>
            {EXEMPLOS.map((x) => (
              <button
                key={x}
                type="button"
                className="chip"
                onClick={() => setTexto(x)}
              >
                {x}
              </button>
            ))}
          </div>
          <button
            type="button"
            className="btn btn-sec"
            disabled={ocupado || !texto.trim()}
            onClick={() => void montar()}
          >
            {ocupado && !rascunho
              ? "A IA está montando o plano…"
              : "Montar o plano"}
          </button>
        </>
      )}
      {erro && <CaixaErro mensagem={erro} />}
      {rascunho && (
        <div className="rotina-plano">
          <strong>{rascunho.plano.nome}</strong>
          <ul>
            {rascunho.descricao.map((l, i) => (
              <li key={i}>{l}</li>
            ))}
          </ul>
          {rascunho.duvidas.length > 0 && (
            <div className="imp-duvidas">
              <strong>O que ficou de fora</strong>
              <ul>
                {rascunho.duvidas.map((d, i) => (
                  <li key={i}>{d}</li>
                ))}
              </ul>
            </div>
          )}
          {!porFormulario && (
            <small className="suave">
              A descrição acima é montada pelo sistema a partir do plano, não
              pelo texto da IA.
            </small>
          )}
          <div className="acoes-linha">
            <button
              type="button"
              className="btn btn-sec btn-sm"
              onClick={() => setRascunho(null)}
            >
              Descartar
            </button>
            <button
              type="button"
              className="btn btn-pri btn-sm"
              disabled={ocupado}
              onClick={() => void salvar()}
            >
              Salvar rotina
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

function CartaoRotina({
  inicial,
  aoApagar,
}: {
  inicial: Rotina;
  aoApagar: () => void;
}) {
  const [r, setR] = useState(inicial);
  const [ocupado, setOcupado] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  async function fazer(f: () => Promise<Rotina | void>) {
    setOcupado(true);
    setErro(null);
    try {
      const novo = await f();
      if (novo) setR(novo);
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }
  const ultima = r.execucoes[0];
  return (
    <li className="rotina">
      <div className="rotina-cab">
        <strong>{r.nome}</strong>
        <Badge tom={r.ativa ? "bom" : "neutro"}>
          {r.ativa ? "ativa" : "desligada"}
        </Badge>
      </div>
      <ul className="preparo-itens">
        {r.descricao.map((l, i) => (
          <li key={i}>{l}</li>
        ))}
      </ul>
      {ultima && (
        <small className="suave bloco">
          Última execução ({ultima.origem}) em {dataHora(ultima.iniciada_em)}:{" "}
          {ultima.erro ?? ultima.resultado.join("; ")}
        </small>
      )}
      {erro && <CaixaErro mensagem={erro} />}
      <div className="acoes-linha">
        <button
          type="button"
          className="btn btn-sec btn-sm"
          disabled={ocupado}
          onClick={() => void fazer(() => api.executarRotina(r.id))}
        >
          {ocupado ? "Executando…" : "Executar agora"}
        </button>
        <button
          type="button"
          className="btn btn-sec btn-sm"
          disabled={ocupado}
          onClick={() => void fazer(() => api.alterarRotina(r.id, !r.ativa))}
        >
          {r.ativa ? "Desligar" : "Ligar"}
        </button>
        <button
          type="button"
          className="btn-icone"
          aria-label="Apagar rotina"
          disabled={ocupado}
          onClick={() => {
            if (confirm(`Apagar a rotina "${r.nome}"?`))
              void fazer(async () => {
                await api.apagarRotina(r.id);
                aoApagar();
              });
          }}
        >
          <Icone nome="fechar" tamanho={15} />
        </button>
      </div>
    </li>
  );
}

export function Rotinas() {
  const lista = useAssincrono(() => api.rotinas(), []);
  return (
    <Cartao titulo="Rotinas do escritório">
      <p className="suave">
        Escreva o que quer que aconteça e quando. A IA traduz para um plano com
        os blocos que o sistema sabe fazer (preparar o mês, gerar rascunhos,
        propor pedidos de pendência); você revisa e salva; o sistema executa no
        dia. Tudo o que mexe na base continua passando pela sua aprovação.
      </p>
      <NovaRotina aoSalvar={lista.recarregar} />
      {lista.erro && (
        <CaixaErro mensagem={lista.erro} aoTentar={lista.recarregar} />
      )}
      {lista.carregando && !lista.dados && <Skeleton altura={60} />}
      {lista.dados && lista.dados.length > 0 && (
        <ul className="rotinas">
          {lista.dados.map((r) => (
            <CartaoRotina key={r.id} inicial={r} aoApagar={lista.recarregar} />
          ))}
        </ul>
      )}
    </Cartao>
  );
}
