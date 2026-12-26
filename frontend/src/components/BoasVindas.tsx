import { useState, type FormEvent } from "react";
import { api, textoErro } from "../api";
import { avisoCnpj } from "../format";
import { useEstado } from "../estado";
import { CaixaErro, Spinner } from "./ui";
import { Simbolo } from "./Marca";
import { ImportarPlanilha } from "./ImportarPlanilha";
import { useNavigate } from "react-router-dom";

/** Estado vazio: nenhum cliente cadastrado. */
export function BoasVindas() {
  const { recarregarClientes, selecionar } = useEstado();
  const navegar = useNavigate();
  const [carregandoDemo, setCarregandoDemo] = useState(false);
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [nome, setNome] = useState("");
  const [cnpj, setCnpj] = useState("");
  const [regime, setRegime] = useState("");
  const [segmento, setSegmento] = useState("");

  async function demo() {
    setCarregandoDemo(true);
    setErro(null);
    try {
      const r = await api.demo();
      await recarregarClientes();
      if (r.clientes[0]) selecionar(r.clientes[0].id);
      // a demo abre no que o código encontrou em reais na carteira
      navegar("/oportunidades");
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setCarregandoDemo(false);
    }
  }

  async function criar(e: FormEvent) {
    e.preventDefault();
    if (!nome.trim()) return;
    setSalvando(true);
    setErro(null);
    try {
      const c = await api.criarCliente({
        nome: nome.trim(),
        cnpj: cnpj.trim() || undefined,
        regime_tributario: regime || undefined,
        segmento: segmento.trim() || undefined,
      });
      await recarregarClientes();
      selecionar(c.id);
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setSalvando(false);
    }
  }

  return (
    <div className="pagina boas-vindas">
      <div className="bv-hero">
        <Simbolo tamanho={56} />
        <h1>Bem-vindo à Ledvia</h1>
        <p>
          Conecte os dados dos seus clientes — ERPs, planilhas, extratos e notas — e deixe a IA organizar, responder perguntas e
          explicar o fechamento de cada mês.
        </p>
        <button type="button" className="btn btn-pri btn-grande" onClick={demo} disabled={carregandoDemo}>
          {carregandoDemo ? <Spinner rotulo="Carregando 12 meses de dados…" /> : "Carregar dados de demonstração"}
        </button>
        <small className="suave">Cria 4 empresas fictícias com planilha, extrato OFX e NF-e passando pelo pipeline real, e abre no que o código encontrou em reais.</small>
      </div>

      {erro && <CaixaErro mensagem={erro} />}

      <ImportarPlanilha
        aoImportar={(r) => {
          if (r?.empresas[0]) selecionar(r.empresas[0].cliente_id);
          navegar("/fontes");
        }}
      />

      <form className="cartao bv-form" onSubmit={criar}>
        <h2>Ou cadastre um cliente</h2>
        <div className="grade-form">
          <label className="campo">
            <span>Nome / razão social *</span>
            <input value={nome} onChange={(e) => setNome(e.target.value)} required placeholder="Padaria Pão Quente Ltda" />
          </label>
          <label className="campo">
            <span>CNPJ</span>
            <input
              value={cnpj}
              onChange={(e) => setCnpj(e.target.value)}
              placeholder="00.000.000/0001-00"
              autoCapitalize="characters"
              autoComplete="off"
              aria-describedby={avisoCnpj(cnpj) ? "bv-cnpj" : undefined}
            />
            {avisoCnpj(cnpj) && <small id="bv-cnpj" className="suave">{avisoCnpj(cnpj)}</small>}
          </label>
          <label className="campo">
            <span>Regime tributário</span>
            <select value={regime} onChange={(e) => setRegime(e.target.value)}>
              <option value="">—</option>
              <option value="simples_nacional">Simples Nacional</option>
              <option value="lucro_presumido">Lucro Presumido</option>
              <option value="lucro_real">Lucro Real</option>
              <option value="mei">MEI</option>
            </select>
          </label>
          <label className="campo">
            <span>Segmento</span>
            <input value={segmento} onChange={(e) => setSegmento(e.target.value)} placeholder="Comércio, serviços…" />
          </label>
        </div>
        <button type="submit" className="btn btn-sec" disabled={salvando || !nome.trim()}>
          {salvando ? <Spinner rotulo="Salvando…" /> : "Criar cliente"}
        </button>
      </form>
    </div>
  );
}
