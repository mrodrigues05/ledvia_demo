import { useState, type FormEvent } from "react";
import { Navigate } from "react-router-dom";
import { api, textoErro, type Papel } from "../api";
import { useEstado } from "../estado";
import { useAcesso } from "../components/Acesso";
import { useAssincrono } from "../hooks";
import { dataHora } from "../format";
import { Badge, CaixaErro, Cartao, Modal, Skeleton, Spinner } from "../components/ui";

const PAPEIS: { valor: Papel; rotulo: string; descricao: string }[] = [
  { valor: "analista", rotulo: "Analista", descricao: "Tudo no escritório, menos equipe, auditoria e exclusão de dados" },
  { valor: "socio", rotulo: "Sócio", descricao: "Tudo, inclusive equipe, auditoria e LGPD" },
  { valor: "cliente", rotulo: "Cliente", descricao: "Só a própria empresa: o mês, planejamento, estimativa de imposto, pedidos, perguntas e envio de arquivos" },
];

/** Equipe, acessos dos clientes, auditoria e LGPD (só sócio). */
export function Equipe() {
  const { usuario } = useAcesso();
  if (usuario.papel !== "socio") return <Navigate to="/" replace />;
  return <EquipeSocio />;
}

function EquipeSocio() {
  const { usuario } = useAcesso();
  const { clientes, recarregarClientes } = useEstado();
  const equipe = useAssincrono(() => api.equipe(), []);
  const auditoria = useAssincrono(() => api.auditoria(), []);
  const [novo, setNovo] = useState(false);
  const [excluindo, setExcluindo] = useState<{ id: number; nome: string } | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [aviso, setAviso] = useState<string | null>(null);
  const [zerando, setZerando] = useState<number | null>(null);
  const nomeCliente = new Map(clientes.map((c) => [c.id, c.nome]));

  async function alternar(id: number, ativo: boolean) {
    setErro(null);
    try {
      await api.alterarAtivo(id, ativo);
      equipe.recarregar();
      auditoria.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  async function zerar(id: number, nome: string) {
    setErro(null);
    try {
      await api.zerar2fa(id);
      setZerando(null);
      setAviso(`Segundo fator de ${nome} zerado. No próximo login, a pessoa configura o aplicativo de novo (ela recebeu um e-mail).`);
      equipe.recarregar();
      auditoria.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  async function reenviar(id: number) {
    setErro(null);
    try {
      await api.reenviarConvite(id);
      setAviso("Convite reenviado. O link anterior deixou de valer.");
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  async function exportar(id: number, nome: string) {
    setErro(null);
    try {
      const dados = await api.exportarCliente(id);
      const url = URL.createObjectURL(new Blob([JSON.stringify(dados, null, 2)], { type: "application/json" }));
      const a = document.createElement("a");
      a.href = url;
      a.download = `ledvia-${nome.toLowerCase().replace(/[^a-z0-9]+/g, "-")}.json`;
      a.click();
      URL.revokeObjectURL(url);
      auditoria.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  return (
    <div className="pagina">
      <header className="pagina-cab">
        <div>
          <h1>Equipe e acesso</h1>
          <p className="suave">{usuario.escritorio} · quem acessa, o que cada um pode fazer e o registro de tudo</p>
        </div>
        <div className="acoes-linha">
          <button type="button" className="btn btn-pri" onClick={() => setNovo(true)}>Novo acesso</button>
        </div>
      </header>
      {erro && <CaixaErro mensagem={erro} />}
      {aviso && <p className="aviso-acesso ok" role="status">{aviso}</p>}

      <Cartao titulo="Pessoas com acesso">
        {equipe.erro && <CaixaErro mensagem={equipe.erro} aoTentar={equipe.recarregar} />}
        {equipe.carregando && !equipe.dados && <Skeleton altura={80} />}
        {equipe.dados && (
          <table className="tabela">
            <thead><tr><th>Nome</th><th>E-mail</th><th>Papel</th><th>Empresa</th><th>Situação</th><th /></tr></thead>
            <tbody>
              {equipe.dados.map((m) => (
                <tr key={m.id}>
                  <td>{m.nome}</td>
                  <td>{m.email}</td>
                  <td>{PAPEIS.find((p) => p.valor === m.papel)?.rotulo}</td>
                  <td>{m.cliente_id ? nomeCliente.get(m.cliente_id) ?? `#${m.cliente_id}` : "Escritório"}</td>
                  <td>
                    {!m.ativo ? <Badge tom="neutro">Desativado</Badge> : m.convite_pendente ? <Badge tom="atencao">Convite enviado</Badge> : <Badge tom="bom">Ativo</Badge>}
                    {m.segundo_fator && <> <Badge tom="neutro">2FA</Badge></>}
                  </td>
                  <td className="num">
                    <div className="acoes-linha fim">
                    {m.ativo && m.convite_pendente && (
                      <button type="button" className="btn btn-sec btn-sm" onClick={() => void reenviar(m.id)}>Reenviar convite</button>
                    )}
                    {m.id !== usuario.id && m.segundo_fator && zerando !== m.id && (
                      <button type="button" className="btn btn-sec btn-sm" onClick={() => setZerando(m.id)} title="Para quem perdeu o celular e os códigos de recuperação">Zerar 2FA</button>
                    )}
                    {zerando === m.id && (
                      <>
                        <button type="button" className="btn btn-perigo btn-sm" onClick={() => void zerar(m.id, m.nome)}>Confirmar: zerar 2FA de {m.nome.split(" ")[0]}</button>
                        <button type="button" className="btn btn-sec btn-sm" onClick={() => setZerando(null)}>Cancelar</button>
                      </>
                    )}
                    {m.id !== usuario.id && (
                      <button type="button" className="btn btn-sec btn-sm" onClick={() => alternar(m.id, !m.ativo)}>
                        {m.ativo ? "Desativar" : "Reativar"}
                      </button>
                    )}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Cartao>

      <Cartao titulo="Dados dos clientes (LGPD)">
        <p className="suave">Exporte todos os dados de uma empresa (pedido do titular) ou exclua tudo de forma definitiva. As duas ações ficam na auditoria.</p>
        {clientes.length === 0 && <p className="suave">Nenhum cliente cadastrado ainda.</p>}
        <ul className="lista-lgpd">
          {clientes.map((c) => (
            <li key={c.id}>
              <span>{c.nome}</span>
              <button type="button" className="btn btn-sec btn-sm" onClick={() => exportar(c.id, c.nome)}>Exportar dados</button>
              <button type="button" className="btn btn-perigo-contorno btn-sm" onClick={() => setExcluindo({ id: c.id, nome: c.nome })}>Excluir</button>
            </li>
          ))}
        </ul>
      </Cartao>

      <Cartao titulo="Auditoria (últimos 500 registros)">
        {auditoria.erro && <CaixaErro mensagem={auditoria.erro} aoTentar={auditoria.recarregar} />}
        {auditoria.dados && auditoria.dados.length === 0 && <p className="suave">Nenhum registro ainda.</p>}
        {auditoria.dados && auditoria.dados.length > 0 && (
          <div className="rolagem-tabela">
            <table className="tabela">
              <thead><tr><th>Quando</th><th>Quem</th><th>Ação</th><th>Empresa</th><th>Resultado</th></tr></thead>
              <tbody>
                {auditoria.dados.slice(0, 100).map((r, i) => (
                  <tr key={i}>
                    <td>{dataHora(r.em)}</td>
                    <td>{r.usuario_email ?? "—"}</td>
                    <td><span className="mono">{r.metodo} {r.caminho}</span>{r.detalhe && <small className="bloco">{r.detalhe}</small>}</td>
                    <td>{r.cliente_id ? nomeCliente.get(r.cliente_id) ?? `#${r.cliente_id}` : "—"}</td>
                    <td>{r.status < 400 ? <Badge tom="bom">{r.status}</Badge> : <Badge tom="critico">{r.status}</Badge>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Cartao>

      {novo && <NovoAcesso aoFechar={() => setNovo(false)} aoCriar={(convite) => { setNovo(false); setAviso(convite ? "Convite a caminho: em cerca de um minuto a pessoa recebe por e-mail um link para definir a senha. Se não chegar, peça para olhar o spam ou use Reenviar convite." : null); equipe.recarregar(); auditoria.recarregar(); }} />}
      {excluindo && (
        <ConfirmarExclusao
          cliente={excluindo}
          aoFechar={() => setExcluindo(null)}
          aoExcluir={async () => {
            await api.excluirCliente(excluindo.id);
            setExcluindo(null);
            await recarregarClientes();
            auditoria.recarregar();
          }}
        />
      )}
    </div>
  );
}

function NovoAcesso({ aoFechar, aoCriar }: { aoFechar: () => void; aoCriar: (convite: boolean) => void }) {
  const { clientes } = useEstado();
  const [d, setD] = useState({ nome: "", email: "", senha: "", papel: "analista" as Papel, cliente_id: clientes[0]?.id ?? null });
  const [convite, setConvite] = useState(true);
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);

  async function criar(e: FormEvent) {
    e.preventDefault();
    setEnviando(true);
    setErro(null);
    try {
      await api.criarUsuario({ ...d, senha: convite ? undefined : d.senha, cliente_id: d.papel === "cliente" ? d.cliente_id : null });
      aoCriar(convite);
    } catch (err) {
      setErro(textoErro(err));
    } finally {
      setEnviando(false);
    }
  }

  return (
    <Modal titulo="Novo acesso" aoFechar={aoFechar}>
      <form className="form-acesso" onSubmit={criar}>
        <label className="campo"><span>Nome</span><input required value={d.nome} onChange={(e) => setD({ ...d, nome: e.target.value })} /></label>
        <label className="campo"><span>E-mail</span><input type="email" required value={d.email} onChange={(e) => setD({ ...d, email: e.target.value })} /></label>
        <label className="papel-opcao">
          <input type="checkbox" checked={convite} onChange={(e) => setConvite(e.target.checked)} />
          <span><strong>Enviar convite por e-mail</strong><small className="suave bloco">A pessoa define a própria senha por um link de uso único (vale 72 horas).</small></span>
        </label>
        {!convite && <label className="campo"><span>Senha inicial (mínimo 10 caracteres)</span><input type="password" minLength={10} required autoComplete="new-password" value={d.senha} onChange={(e) => setD({ ...d, senha: e.target.value })} /></label>}
        <fieldset className="papeis">
          <legend>Papel</legend>
          {PAPEIS.map((p) => (
            <label key={p.valor} className="papel-opcao">
              <input type="radio" name="papel" checked={d.papel === p.valor} onChange={() => setD({ ...d, papel: p.valor })} />
              <span><strong>{p.rotulo}</strong><small className="suave bloco">{p.descricao}</small></span>
            </label>
          ))}
        </fieldset>
        {d.papel === "cliente" && (
          clientes.length === 0 ? <p className="suave">Cadastre a empresa antes, em Carteira. Depois volte aqui para dar o acesso a ela.</p> :
          <label className="campo"><span>Empresa</span>
            <select value={d.cliente_id ?? ""} onChange={(e) => setD({ ...d, cliente_id: Number(e.target.value) })}>
              {clientes.map((c) => <option key={c.id} value={c.id}>{c.nome}</option>)}
            </select>
          </label>
        )}
        {erro && <p className="erro-acesso" role="alert">{erro}</p>}
        <button className="btn btn-pri" type="submit" disabled={enviando || (d.papel === "cliente" && clientes.length === 0)}>{enviando ? <Spinner rotulo="Criando…" /> : convite ? "Enviar convite" : "Criar acesso"}</button>
      </form>
    </Modal>
  );
}

function ConfirmarExclusao({ cliente, aoFechar, aoExcluir }: { cliente: { id: number; nome: string }; aoFechar: () => void; aoExcluir: () => Promise<void> }) {
  const [texto, setTexto] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);
  return (
    <Modal titulo={`Excluir ${cliente.nome}`} aoFechar={aoFechar}>
      <p>Isto apaga de forma definitiva todos os dados da empresa: fontes, lançamentos, extratos, notas, fechamentos, conversas e acessos de cliente. Não dá para desfazer.</p>
      <label className="campo"><span>Digite o nome da empresa para confirmar</span><input value={texto} onChange={(e) => setTexto(e.target.value)} /></label>
      {erro && <p className="erro-acesso" role="alert">{erro}</p>}
      <button
        type="button"
        className="btn btn-perigo"
        disabled={texto.trim() !== cliente.nome || enviando}
        onClick={async () => {
          setEnviando(true);
          try {
            await aoExcluir();
          } catch (e) {
            setErro(textoErro(e));
            setEnviando(false);
          }
        }}
      >
        {enviando ? <Spinner rotulo="Excluindo…" /> : "Excluir definitivamente"}
      </button>
    </Modal>
  );
}
