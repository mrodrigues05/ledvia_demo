import { useEffect, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import { Navigate } from "react-router-dom";
import { api, textoErro, type MarcaEscritorio } from "../api";
import { useAcesso } from "../components/Acesso";
import { CabecalhoFolha } from "../components/FolhaFechamento";
import { CaixaErro, Cartao, Skeleton, Spinner } from "../components/ui";
import { toast } from "sonner";
import { useAssincrono } from "../hooks";
import { LOGO_MAX_KB, recusaDoLogo } from "../marca";

/** Nome e logo do escritório no relatório do cliente (só sócio). */
export function Marca() {
  const { usuario } = useAcesso();
  if (usuario.papel !== "socio") return <Navigate to="/" replace />;
  return <MarcaSocio />;
}

function MarcaSocio() {
  const marca = useAssincrono(() => api.marca(), []);
  const versao = marca.dados?.logo?.versao ?? null;
  const logo = useAssincrono(versao ? () => api.logoMarca() : null, [versao]);
  const [nome, setNome] = useState("");
  const [ocupado, setOcupado] = useState<"" | "nome" | "logo">("");
  const [erro, setErro] = useState<string | null>(null);
  const [aviso, setAviso] = useState<string | null>(null);
  const arquivo = useRef<HTMLInputElement>(null);
  const salvo = marca.dados?.nome;
  useEffect(() => {
    if (salvo !== undefined) setNome(salvo);
  }, [salvo]);

  async function executar(o: "nome" | "logo", acao: () => Promise<MarcaEscritorio>, feito: string) {
    setOcupado(o);
    setErro(null);
    setAviso(null);
    try {
      const nova = await acao();
      marca.definir(() => nova);
      if (o === "nome") setNome(nova.nome);
      setAviso(feito);
      toast.success(o === "nome" ? "Nome salvo" : "Logo salvo");
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado("");
    }
  }

  function salvarNome(e: FormEvent) {
    e.preventDefault();
    void executar("nome", () => api.salvarNomeMarca(nome), "Nome salvo. Ele sai nos próximos arquivos que você baixar ou imprimir.");
  }

  function escolher(e: ChangeEvent<HTMLInputElement>) {
    const a = e.target.files?.[0];
    e.target.value = ""; // escolher o mesmo arquivo de novo também conta
    if (!a) return;
    const recusa = recusaDoLogo(a);
    setAviso(null);
    setErro(recusa);
    if (!recusa) void executar("logo", () => api.enviarLogoMarca(a), "Logo salvo. Confira em Como sai no relatório.");
  }

  const m = marca.dados;
  const imagem = versao ? logo.dados : null;
  return (
    <div className="pagina acab">
      <header className="pagina-cab">
        <div>
          <h1>Marca do relatório</h1>
          <p className="suave">O nome e o logo do escritório no PDF e no Excel do fechamento que o cliente recebe</p>
        </div>
      </header>
      {erro && <CaixaErro mensagem={erro} />}
      {aviso && <p className="aviso-acesso ok" role="status">{aviso}</p>}
      {marca.erro && <CaixaErro mensagem={marca.erro} aoTentar={marca.recarregar} />}
      {!m && marca.carregando && <Skeleton altura={180} />}
      {m && (
        <div className="marca-duas">
          <div>
            <Cartao titulo="Nome">
              <form className="marca-form" onSubmit={salvarNome}>
                <label className="campo">
                  <span>Nome do escritório no relatório</span>
                  <input value={nome} maxLength={80} placeholder={m.nome_padrao} onChange={(e) => setNome(e.target.value)} />
                </label>
                <p className="suave">Em branco, sai o nome do cadastro: {m.nome_padrao}.</p>
                <div className="acoes-linha">
                  <button type="submit" className="btn btn-pri" disabled={ocupado !== "" || nome.trim() === m.nome}>
                    {ocupado === "nome" ? <Spinner rotulo="Salvando…" /> : "Salvar nome"}
                  </button>
                </div>
              </form>
            </Cartao>
            <Cartao titulo="Logo">
              <p className="suave">PNG ou JPEG, até {LOGO_MAX_KB} KB e 2.000 pixels de lado. O relatório é branco: prefira a versão do logo para fundo claro.</p>
              <div className="acoes-linha">
                <input ref={arquivo} type="file" accept="image/png,image/jpeg" className="sr-only" tabIndex={-1} aria-hidden="true" onChange={escolher} />
                <button type="button" className="btn btn-sec" disabled={ocupado !== ""} onClick={() => arquivo.current?.click()}>
                  {ocupado === "logo" ? <Spinner rotulo="Salvando…" /> : m.logo ? "Trocar logo" : "Escolher logo"}
                </button>
                {m.logo && (
                  <button type="button" className="btn btn-perigo-contorno" disabled={ocupado !== ""} onClick={() => void executar("logo", api.removerLogoMarca, "Logo removido. O relatório sai com o nome.")}>
                    Remover logo
                  </button>
                )}
              </div>
            </Cartao>
          </div>
          <Cartao titulo="Como sai no relatório">
            {logo.erro && versao && <CaixaErro mensagem={logo.erro} aoTentar={logo.recarregar} />}
            <div className="marca-previa">
              <CabecalhoFolha nome={nome.trim() || m.nome_padrao} logo={imagem} direita="Empresa Exemplo · nov/2026" previa />
              <p className="marca-previa-titulo">Fechamento de novembro de 2026</p>
            </div>
            <p className="suave">O aviso de prévia continua no arquivo até você aprovar o mês.</p>
          </Cartao>
        </div>
      )}
    </div>
  );
}
