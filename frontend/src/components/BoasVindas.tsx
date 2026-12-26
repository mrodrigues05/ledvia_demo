import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { api, textoErro } from "../api";
import { useEstado } from "../estado";
import { useAcesso } from "./Acesso";
import { CaixaErro, Cartao, Spinner } from "./ui";
import { Simbolo } from "./Marca";
import { ImportarPlanilha } from "./ImportarPlanilha";
import { NovoCliente } from "./NovoCliente";

/** Estado vazio: nenhum cliente cadastrado. O trabalho de verdade vem antes da demonstração. */
export function BoasVindas() {
  const { recarregarClientes, selecionar } = useEstado();
  const socio = useAcesso().usuario.papel === "socio";
  const navegar = useNavigate();
  const [carregandoDemo, setCarregandoDemo] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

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

  return (
    <div className="pagina boas-vindas">
      <div className="bv-hero">
        <Simbolo tamanho={56} />
        <h1>Bem-vindo à Ledvia</h1>
        <p>
          Para chegar ao primeiro mês fechado: cadastre um cliente, envie a planilha e o extrato dele, confira a leitura e aprove o mês.
        </p>
        {socio && (
          <p>
            Quer trabalhar em equipe? <Link className="link" to="/equipe">Convide quem prepara e quem revisa</Link>.
          </p>
        )}
      </div>

      <Cartao titulo="Cadastre o primeiro cliente">
        <NovoCliente />
      </Cartao>

      <ImportarPlanilha
        titulo="Ou comece por uma planilha com várias empresas"
        aoImportar={(r) => {
          if (r?.empresas[0]) selecionar(r.empresas[0].cliente_id);
          navegar("/fontes");
        }}
      />

      <Cartao titulo="Só quer conhecer?">
        <p className="suave">
          Cria 4 empresas fictícias com 12 meses de dados na carteira deste escritório. Para tirar depois, o sócio exclui uma por uma em
          Equipe e acesso.
        </p>
        {erro && <CaixaErro mensagem={erro} />}
        <button type="button" className="btn btn-sec" onClick={demo} disabled={carregandoDemo}>
          {carregandoDemo ? <Spinner rotulo="Carregando 12 meses de dados…" /> : "Carregar dados de demonstração"}
        </button>
      </Cartao>
    </div>
  );
}
