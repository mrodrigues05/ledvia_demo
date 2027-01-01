import { useState, type FormEvent } from "react";
import { Navigate } from "react-router-dom";
import { api, textoErro, type AntesDeExcluir, type Envios, type Papel } from "../api";
import { useEstado } from "../estado";
import { ErroAcesso, useAcesso } from "../components/Acesso";
import { useAssincrono } from "../hooks";
import { dataHora } from "../format";
import { Badge, CaixaErro, Cartao, Modal, Skeleton, Spinner, Vazio } from "../components/ui";
import { toast } from "sonner";
import { avisoConvite, situacaoConvite } from "../envio";

const PAPEIS: { valor: Papel; rotulo: string; descricao: string }[] = [
  { valor: "analista", rotulo: "Analista", descricao: "Tudo no escritório, menos equipe, auditoria e exclusão de dados" },
  { valor: "socio", rotulo: "Sócio", descricao: "Tudo, inclusive equipe, auditoria e LGPD" },
  { valor: "cliente", rotulo: "Cliente", descricao: "Só a própria empresa: o mês, planejamento, estimativa de imposto, pedidos, perguntas e envio de arquivos" },
];

const TIPO_FILA: Record<string, string> = { convite: "Convite", redefinir_senha: "Nova senha", alerta_operacao: "Alerta", aviso: "Aviso ao cliente" };

/** O que está na caixa de saída sem ter saído. Sem enviador ligado, nada sai sozinho. */
function FilaDeEnvio({ envios }: { envios: Envios | null }) {
  if (!envios) return null;
  const desligados = [!envios.email_ligado && "e-mail", !envios.whatsapp_ligado && "WhatsApp"].filter(Boolean).join(" e ");
  return (
    <Cartao titulo={`Fila de envio${envios.fila.length ? ` (${envios.fila.length})` : ""}`}>
      <p className="suave">
        {envios.email_ligado ? "Enviador de e-mail ligado: a fila sai a cada minuto." : "Não há enviador de e-mail ligado: convites e avisos ficam aqui até um ser configurado."}
        {desligados && envios.email_ligado ? ` Sem envio automático por ${desligados}: mande o link pelo atalho do WhatsApp.` : ""}
      </p>
      {envios.fila.length === 0 ? (
        <p className="suave">Nada parado na fila.</p>
      ) : (
        <ul className="lista">
          {envios.fila.map((m, i) => (
            <li key={i}>
              <Badge tom={m.status === "falhou" ? "critico" : "atencao"}>{m.status === "falhou" ? "Não saiu" : "Na fila"}</Badge>{" "}
              <strong>{TIPO_FILA[m.tipo] ?? m.tipo}</strong> · {m.assunto} · {m.destino} <small className="suave">· {m.canal === "whatsapp" ? "WhatsApp" : "e-mail"} · desde {dataHora(m.criado_em.replace(" ", "T") + "Z")}{m.erro ? ` · ${m.erro}` : ""}</small>
            </li>
          ))}
        </ul>
      )}
    </Cartao>
  );
}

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
  const envios = useAssincrono(() => api.envios(), []);
  const [novo, setNovo] = useState(false);
  const [excluindo, setExcluindo] = useState<{ id: number; nome: string } | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [aviso, setAviso] = useState<string | null>(null);
  const [exportando, setExportando] = useState<number | null>(null);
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

  async function permitirHonorarios(id: number, pode: boolean) {
    setErro(null);
    try {
      await api.permissaoHonorarios(id, pode);
      equipe.recarregar();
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
      toast.success("Segundo fator zerado");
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
      setAviso(`Convite novo na fila${envios.dados?.email_ligado === false ? ", mas não há enviador de e-mail ligado" : ""}. O link anterior deixou de valer.`);
      toast.success("Convite novo na fila");
      equipe.recarregar();
      envios.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    }
  }

  async function exportar(id: number) {
    setErro(null);
    setExportando(id);
    try {
      await api.exportarCliente(id);
      auditoria.recarregar();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setExportando(null);
    }
  }

  return (
    <div className="pagina acab">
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
                    {!m.ativo ? <Badge tom="neutro">Desativado</Badge> : m.convite_pendente ? <Badge tom={situacaoConvite(m.convite_envio, envios.dados?.email_ligado).tom}>{situacaoConvite(m.convite_envio, envios.dados?.email_ligado).rotulo}</Badge> : <Badge tom="bom">Ativo</Badge>}
                    {m.segundo_fator && <> <Badge tom="neutro">2FA</Badge></>}
                    {m.papel === "analista" && m.ativo && (
                      <label className="honor-permissao" title="Vê a carteira de honorários e marca envio e pagamento. Cadastrar valores continua só com o sócio.">
                        <input type="checkbox" checked={!!m.ve_honorarios} onChange={(e) => void permitirHonorarios(m.id, e.target.checked)} /> Vê honorários
                      </label>
                    )}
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

      <FilaDeEnvio envios={envios.dados} />

      <Cartao titulo="Dados dos clientes (LGPD)">
        <p className="suave">Exporte os dados e os arquivos de uma empresa (pedido do titular) num .zip, sem senhas nem chaves, ou exclua tudo de forma definitiva. As duas ações ficam na auditoria.</p>
        {clientes.length === 0 && <Vazio titulo="Nenhum cliente cadastrado ainda." icone="carteira" />}
        <ul className="lista-lgpd">
          {clientes.map((c) => (
            <li key={c.id}>
              <span>{c.nome}</span>
              <button type="button" className="btn btn-sec btn-sm" disabled={exportando !== null} onClick={() => void exportar(c.id)}>{exportando === c.id ? <Spinner rotulo="Preparando…" /> : "Exportar dados"}</button>
              <button type="button" className="btn btn-perigo-contorno btn-sm" onClick={() => setExcluindo({ id: c.id, nome: c.nome })}>Excluir</button>
            </li>
          ))}
        </ul>
      </Cartao>

      <Cartao titulo="Auditoria (últimos 500 registros)">
        {auditoria.erro && <CaixaErro mensagem={auditoria.erro} aoTentar={auditoria.recarregar} />}
        {auditoria.dados && auditoria.dados.length === 0 && <Vazio titulo="Nenhum registro ainda." icone="relogio" />}
        {auditoria.dados && auditoria.dados.length > 0 && (
          <div className="rolagem-tabela auditoria">
            <table className="tabela">
              <thead><tr><th>Quando</th><th>Quem</th><th>Ação</th><th className="so-largo">Empresa</th><th className="so-largo">Resultado</th></tr></thead>
              <tbody>
                {auditoria.dados.slice(0, 100).map((r, i) => (
                  <tr key={i}>
                    <td>{dataHora(r.em)}</td>
                    <td>{r.usuario_email ?? "—"}</td>
                    <td><span className="mono">{r.metodo} {r.caminho}</span>{r.detalhe && <small className="bloco">{r.detalhe}</small>}
                      <small className="bloco so-estreito">{r.cliente_id ? nomeCliente.get(r.cliente_id) ?? `#${r.cliente_id}` : ""}{r.status >= 400 && ` · não passou (${r.status})`}</small></td>
                    <td className="so-largo">{r.cliente_id ? nomeCliente.get(r.cliente_id) ?? `#${r.cliente_id}` : "—"}</td>
                    <td className="so-largo">{r.status < 400 ? <Badge tom="bom">{r.status}</Badge> : <Badge tom="critico">{r.status}</Badge>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Cartao>

      {novo && <NovoAcesso aoFechar={() => setNovo(false)} aoCriar={(convite) => { setNovo(false); setAviso(convite ? avisoConvite(envios.dados?.email_ligado) : null); toast.success("Acesso criado"); equipe.recarregar(); auditoria.recarregar(); envios.recarregar(); }} />}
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

/** Empresa que já vem escolhida no acesso de cliente: a aberta, se for da lista; senão nenhuma. */
export function empresaInicial(clientes: { id: number }[], aberta: number | undefined | null): number | null {
  return aberta != null && clientes.some((c) => c.id === aberta) ? aberta : null;
}

function NovoAcesso({ aoFechar, aoCriar }: { aoFechar: () => void; aoCriar: (convite: boolean) => void }) {
  const { clientes, cliente } = useEstado();
  // a empresa aberta, ou nenhuma: nunca a primeira da lista (a dona de uma veria o mês da outra)
  const [d, setD] = useState({ nome: "", email: "", senha: "", papel: "analista" as Papel, cliente_id: empresaInicial(clientes, cliente?.id) });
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
            <select required value={d.cliente_id ?? ""} onChange={(e) => setD({ ...d, cliente_id: e.target.value ? Number(e.target.value) : null })}>
              <option value="" disabled>Escolha a empresa</option>
              {clientes.map((c) => <option key={c.id} value={c.id}>{c.nome}</option>)}
            </select>
          </label>
        )}
        {erro && <ErroAcesso>{erro}</ErroAcesso>}
        <button className="btn btn-pri" type="submit" disabled={enviando || (d.papel === "cliente" && (clientes.length === 0 || d.cliente_id === null))}>{enviando ? <Spinner rotulo="Criando…" /> : convite ? "Enviar convite" : "Criar acesso"}</button>
      </form>
    </Modal>
  );
}

function ConfirmarExclusao({ cliente, aoFechar, aoExcluir }: { cliente: { id: number; nome: string }; aoFechar: () => void; aoExcluir: () => Promise<void> }) {
  const [texto, setTexto] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [enviando, setEnviando] = useState(false);
  const antes = useAssincrono(() => api.antesDeExcluir(cliente.id), [cliente.id]);
  return (
    <Modal titulo={`Excluir ${cliente.nome}`} aoFechar={aoFechar}>
      <OQueSai comuns={antes.dados?.arquivos_com_outras_empresas ?? []} />
      {antes.erro && <CaixaErro mensagem={antes.erro} aoTentar={antes.recarregar} />}
      <label className="campo"><span>Digite o nome da empresa para confirmar</span><input value={texto} onChange={(e) => setTexto(e.target.value)} /></label>
      {erro && <ErroAcesso>{erro}</ErroAcesso>}
      <button
        type="button"
        className="btn btn-perigo"
        disabled={!antes.dados || texto.trim() !== cliente.nome.trim() || enviando}
        onClick={async () => {
          setEnviando(true);
          setErro(null);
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

/** O que a exclusão apaga e o que fica. Igual ao que o código faz (`dados/src/lgpd/inventario.rs`). */
export function OQueSai({ comuns }: { comuns: AntesDeExcluir["arquivos_com_outras_empresas"] }) {
  return (
    <div className="exclusao-texto">
      <p><strong>Não dá para desfazer.</strong> Saem fontes, lançamentos, extratos, notas, fechamentos, papéis de trabalho, pedidos, arquivos enviados e os acessos das pessoas da empresa.</p>
      <p>Saem também as conversas do assistente feitas sobre o escritório todo, porque podem citar esta empresa.</p>
      {comuns.length > 0 && (
        <div className="aviso-acesso">
          <p>{comuns.length === 1 ? "Este arquivo também traz dados de outra empresa e será apagado." : "Estes arquivos também trazem dados de outras empresas e serão apagados."} Os lançamentos das outras ficam. Guarde a sua cópia antes:</p>
          <ul>{comuns.map((a) => <li key={a.id}>{a.nome} ({a.outras.join(", ")})</li>)}</ul>
        </div>
      )}
      <p className="suave">Fica na auditoria só quem fez cada ação, quando, e o número interno da empresa. As cópias de segurança perdem os dados quando a mais antiga sai do rodízio (14 dias no padrão).</p>
    </div>
  );
}
