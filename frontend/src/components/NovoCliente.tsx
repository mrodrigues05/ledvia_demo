import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { api, textoErro } from "../api";
import { avisoCnpj } from "../format";
import { useEstado } from "../estado";
import { CaixaErro, Spinner } from "./ui";

/** Cadastro de um cliente. Ao criar, abre Fontes de dados: o próximo passo é mandar os arquivos dele. */
export function NovoCliente() {
  const { recarregarClientes, selecionar } = useEstado();
  const navegar = useNavigate();
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [nome, setNome] = useState("");
  const [cnpj, setCnpj] = useState("");
  const [regime, setRegime] = useState("");
  const [segmento, setSegmento] = useState("");
  const aviso = avisoCnpj(cnpj);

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
      navegar("/fontes");
    } catch (err) {
      setErro(textoErro(err));
      setSalvando(false);
    }
  }

  return (
    <form className="form-coluna" onSubmit={criar}>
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
            aria-describedby={aviso ? "novo-cnpj" : undefined}
          />
          {aviso && <small id="novo-cnpj" className={aviso.includes("verificador") ? "texto-erro" : "suave"}>{aviso}</small>}
        </label>
        <label className="campo">
          <span>Regime tributário</span>
          <select value={regime} onChange={(e) => setRegime(e.target.value)}>
            <option value="">Escolha o regime</option>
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
      <small className="suave">
        Confira o CNPJ e o regime antes de criar: por enquanto, a tela não deixa corrigir depois. O CNPJ separa venda de compra nas
        notas fiscais, e o regime libera a estimativa do DAS e a decisão de março.
      </small>
      {erro && <CaixaErro mensagem={erro} />}
      <div className="acoes-linha">
        <button type="submit" className="btn btn-pri" disabled={salvando || !nome.trim()}>
          {salvando ? <Spinner rotulo="Salvando…" /> : "Criar cliente e enviar os dados"}
        </button>
      </div>
    </form>
  );
}
