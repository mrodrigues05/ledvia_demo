import { toast } from "sonner";
import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { ErroApi, api, textoErro, type Cliente, type EfeitoCadastro } from "../api";
import { avisoCnpj, cnpj as comPontuacao, documentoFiscal } from "../format";
import { textoEfeito } from "../cadastro";
import { useEstado } from "../estado";
import { CaixaErro, Spinner } from "./ui";

/** Na demonstração nada é gravado, e na versão do navegador o cadastro vem da planilha: sem edição nas duas. */
export const EDITA_CADASTRO = import.meta.env.VITE_DEMO !== "1" && import.meta.env.VITE_LOCAL !== "1";

interface Campos {
  nome: string;
  cnpj: string;
  regime: string;
  segmento: string;
  abertura: string;
}

/** Dia de hoje no fuso do navegador, AAAA-MM-DD. */
function hoje(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** Aviso do campo; vazio quando a data serve (ou não foi informada). */
export function avisoAbertura(data: string, dia = hoje()): string {
  if (!data) return "";
  if (!/^\d{4}-\d{2}-\d{2}$/.test(data)) return "Use o formato dia/mês/ano.";
  return data > dia ? "A data de abertura não pode ser depois de hoje." : "";
}

/** Data de abertura (opcional): o RBT12 do 1º ano de atividade usa a média dos meses desde ela. */
export function CampoAbertura({ valor, aoMudar, dia = hoje() }: { valor: string; aoMudar: (v: string) => void; dia?: string }) {
  const aviso = avisoAbertura(valor, dia);
  return (
    <label className="campo">
      <span>Data de abertura</span>
      <input type="date" value={valor} max={dia} onChange={(e) => aoMudar(e.target.value)} aria-describedby="ajuda-abertura" />
      <small id="ajuda-abertura" className={aviso ? "texto-erro" : "suave"}>{aviso || "No 1º ano de atividade, o RBT12 do Simples é a média dos meses desde a abertura."}</small>
    </label>
  );
}

/** Os campos do cadastro, iguais ao criar e ao editar. `id` = cliente em edição. */
function CamposCliente({ v, id, aoMudar }: { v: Campos; id?: number; aoMudar: (v: Campos) => void }) {
  const { clientes } = useEstado();
  const doc = documentoFiscal(v.cnpj);
  const repetido = doc ? clientes.find((c) => c.id !== id && c.cnpj === doc) : undefined;
  const aviso = avisoCnpj(v.cnpj) || (repetido ? `${repetido.nome} já está com este CNPJ: confira se não é o mesmo cliente.` : "");
  return (
    <div className="grade-form">
      <label className="campo">
        <span>Nome / razão social *</span>
        <input value={v.nome} onChange={(e) => aoMudar({ ...v, nome: e.target.value })} required placeholder="Padaria Pão Quente Ltda" />
      </label>
      <label className="campo">
        <span>CNPJ</span>
        <input
          value={v.cnpj}
          onChange={(e) => aoMudar({ ...v, cnpj: e.target.value })}
          placeholder="00.000.000/0001-00"
          autoCapitalize="characters"
          autoComplete="off"
          aria-describedby={aviso ? "aviso-cnpj" : undefined}
        />
        {aviso && <small id="aviso-cnpj" className={aviso.includes("verificador") || repetido ? "texto-erro" : "suave"}>{aviso}</small>}
      </label>
      <label className="campo">
        <span>Regime tributário</span>
        <select value={v.regime} onChange={(e) => aoMudar({ ...v, regime: e.target.value })}>
          <option value="">{id === undefined ? "Escolha o regime" : "Não informado"}</option>
          <option value="simples_nacional">Simples Nacional</option>
          <option value="lucro_presumido">Lucro Presumido</option>
          <option value="lucro_real">Lucro Real</option>
          <option value="mei">MEI</option>
        </select>
      </label>
      <label className="campo">
        <span>Segmento</span>
        <input value={v.segmento} onChange={(e) => aoMudar({ ...v, segmento: e.target.value })} placeholder="Comércio, serviços…" />
      </label>
      <CampoAbertura valor={v.abertura} aoMudar={(abertura) => aoMudar({ ...v, abertura })} />
    </div>
  );
}

const PARA_QUE = "O CNPJ separa venda de compra nas notas fiscais, e o regime libera a estimativa do DAS e a decisão de março.";

/** Cadastro de um cliente. Ao criar, abre Fontes de dados: o próximo passo é mandar os arquivos dele. */
export function NovoCliente() {
  const { recarregarClientes, selecionar } = useEstado();
  const navegar = useNavigate();
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [v, setV] = useState<Campos>({ nome: "", cnpj: "", regime: "", segmento: "", abertura: "" });

  async function criar(e: FormEvent) {
    e.preventDefault();
    if (!v.nome.trim() || avisoAbertura(v.abertura)) return;
    setSalvando(true);
    setErro(null);
    try {
      const c = await api.criarCliente({
        nome: v.nome.trim(),
        cnpj: v.cnpj.trim() || undefined,
        regime_tributario: v.regime || undefined,
        segmento: v.segmento.trim() || undefined,
        data_abertura: v.abertura || undefined,
      });
      await recarregarClientes();
      selecionar(c.id);
      toast.success(`${c.nome} cadastrado`, { description: "Agora envie os dados do mês." });
      navegar("/fontes");
    } catch (err) {
      setErro(textoErro(err));
      setSalvando(false);
    }
  }

  return (
    <form className="form-coluna" onSubmit={criar}>
      <CamposCliente v={v} aoMudar={setV} />
      <small className="suave">{PARA_QUE} Dá para completar depois em “Editar cadastro”, no topo do cliente.</small>
      {erro && <CaixaErro mensagem={erro} />}
      <div className="acoes-linha">
        <button type="submit" className="btn btn-pri" disabled={salvando || !v.nome.trim()}>
          {salvando ? <Spinner rotulo="Salvando…" /> : "Criar cliente e enviar os dados"}
        </button>
      </div>
    </form>
  );
}

/** Edição do cadastro. Se a troca afeta notas já lidas ou mês aprovado, o servidor diz o quê e só grava no segundo clique. */
export function EditarCliente({ cliente, aoSalvar }: { cliente: Cliente; aoSalvar: () => void }) {
  const { recarregarClientes } = useEstado();
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [efeito, setEfeito] = useState<EfeitoCadastro | null>(null);
  const [v, setV] = useState<Campos>({
    nome: cliente.nome,
    cnpj: comPontuacao(cliente.cnpj ?? ""),
    regime: cliente.regime_tributario ?? "",
    segmento: cliente.segmento ?? "",
    abertura: cliente.data_abertura ?? "",
  });

  function mudar(novo: Campos) {
    setV(novo);
    // o aviso valia para o que estava escrito antes
    setEfeito(null);
  }

  async function salvar(e: FormEvent) {
    e.preventDefault();
    if (!v.nome.trim() || avisoAbertura(v.abertura)) return;
    setSalvando(true);
    setErro(null);
    try {
      await api.editarCliente(cliente.id, { nome: v.nome, cnpj: v.cnpj, regime_tributario: v.regime, segmento: v.segmento, data_abertura: v.abertura, confirmar: efeito !== null });
      await recarregarClientes();
      aoSalvar();
    } catch (err) {
      const novo = err instanceof ErroApi && err.status === 409 ? (err.dados?.efeito as EfeitoCadastro | undefined) : undefined;
      if (novo) setEfeito(novo);
      else setErro(textoErro(err));
      setSalvando(false);
    }
  }

  return (
    <form className="form-coluna" onSubmit={salvar}>
      <CamposCliente v={v} id={cliente.id} aoMudar={mudar} />
      <small className="suave">
        {PARA_QUE}
        {v.regime === "simples_nacional" && " No Simples, o anexo fica em Impostos."}
        {v.nome.trim() !== cliente.nome && " Planilha com várias empresas acha o cliente pelo nome: se ela usar o antigo, confira “Gravar em”."}
      </small>
      {efeito && (
        <div className="efeito-cadastro" role="alert">
          <strong>Antes de salvar, veja o que muda</strong>
          {textoEfeito(efeito).map((t) => <p key={t}>{t}</p>)}
        </div>
      )}
      {erro && <CaixaErro mensagem={erro} />}
      <div className="acoes-linha">
        <button type="submit" className="btn btn-pri" disabled={salvando || !v.nome.trim()}>
          {salvando ? <Spinner rotulo="Salvando…" /> : efeito ? "Salvar assim mesmo" : "Salvar"}
        </button>
      </div>
    </form>
  );
}
