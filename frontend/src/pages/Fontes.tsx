import { useState, type FormEvent } from "react";
import { api, textoErro, type Fonte, type Ingestao, type Plugin, type SaudeFonte } from "../api";
import { useEstado } from "../estado";
import { useAssincrono } from "../hooks";
import { useAcesso } from "../components/Acesso";
import { dataHora, inteiro, nomeTipoTabela } from "../format";
import { Icone } from "../components/Icone";
import { ImportarPlanilha } from "../components/ImportarPlanilha";
import { Duplicidades } from "../components/Duplicidades";
import { ConferenciaDados } from "../components/ConferenciaDados";
import { ArquivosDoCliente, LeiturasLembradas } from "../components/MemoriaLeitura";
import { NotasGoverno } from "../components/NotasGoverno";
import { ExtratoPorEmail } from "../components/ExtratoPorEmail";
import { ResumoFolha } from "../components/ResumoFolha";
import { Badge, CaixaErro, Cartao, Modal, Skeleton, Spinner, Vazio } from "../components/ui";

const ICONE_TIPO: Record<string, string> = {
  planilha: "planilha",
  ofx: "banco",
  nfe_xml: "xml",
  omie: "nuvem",
  conta_azul: "nuvem",
  bling: "nuvem",
};

function StatusIngestao({ s }: { s: Ingestao["status"] }) {
  if (s === "sucesso") return <Badge tom="bom">Sucesso</Badge>;
  if (s === "erro") return <Badge tom="critico">Erro</Badge>;
  return (
    <span className="badge badge-info">
      <span className="spinner spinner-mini" aria-hidden="true" /> Executando
    </span>
  );
}

function StatusFonte({ s }: { s: string }) {
  const n = s.toLowerCase();
  if (["ativa", "ativo", "ok", "sucesso", "conectada"].includes(n)) return <Badge tom="bom">{s}</Badge>;
  if (["erro", "falha"].includes(n)) return <Badge tom="critico">{s}</Badge>;
  return <Badge tom="neutro">{s}</Badge>;
}

function CardPlugin({ p, aoConectar }: { p: Plugin; aoConectar?: () => void }) {
  return (
    <div className="plugin">
      <span className="plugin-icone" aria-hidden="true"><Icone nome={ICONE_TIPO[p.tipo] ?? (p.modo === "api" ? "nuvem" : "fechamento")} /></span>
      <div className="plugin-texto">
        <strong>{p.nome}</strong>
        <p>{p.descricao}</p>
        {p.extensoes.length > 0 && <small className="suave">{p.extensoes.join(" · ")}</small>}
      </div>
      {aoConectar && (
        <button type="button" className="btn btn-sec btn-sm" onClick={aoConectar}>
          Conectar
        </button>
      )}
    </div>
  );
}

function ModalConectar({ p, clienteId, aoFechar, aoConectado }: { p: Plugin; clienteId: number; aoFechar: () => void; aoConectado: () => void }) {
  const [nome, setNome] = useState(p.nome);
  const [config, setConfig] = useState<Record<string, string>>({});
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

  async function enviar(e: FormEvent) {
    e.preventDefault();
    setSalvando(true);
    setErro(null);
    try {
      await api.criarFonte(clienteId, { tipo: p.tipo, nome: nome.trim() || p.nome, config });
      aoConectado();
    } catch (err) {
      setErro(textoErro(err));
      setSalvando(false);
    }
  }

  return (
    <Modal titulo={`Conectar ${p.nome}`} aoFechar={aoFechar}>
      <form onSubmit={enviar} className="form-coluna">
        <p className="suave">{p.descricao}</p>
        <label className="campo">
          <span>Nome da fonte</span>
          <input value={nome} onChange={(e) => setNome(e.target.value)} />
        </label>
        {p.campos_config.map((c) => (
          <label key={c.nome} className="campo">
            <span>{c.rotulo}</span>
            <input
              type={c.segredo ? "password" : "text"}
              autoComplete={c.segredo ? "new-password" : "off"}
              value={config[c.nome] ?? ""}
              onChange={(e) => setConfig((x) => ({ ...x, [c.nome]: e.target.value }))}
              required
            />
          </label>
        ))}
        <small className="suave">
          <Icone nome="info" tamanho={13} /> As credenciais são cifradas no servidor e nunca são exibidas de novo.
        </small>
        {erro && <CaixaErro mensagem={erro} />}
        <div className="acoes-linha fim">
          <button type="button" className="btn btn-sec" onClick={aoFechar}>
            Cancelar
          </button>
          <button type="submit" className="btn btn-pri" disabled={salvando}>
            {salvando ? <Spinner rotulo="Conectando…" /> : "Conectar"}
          </button>
        </div>
      </form>
    </Modal>
  );
}

function LinhaIngestao({ i }: { i: Ingestao }) {
  const pads = Object.entries(i.padronizados ?? {});
  return (
    <tr>
      <td>
        <strong>{i.fonte_nome}</strong>
        <small className="suave bloco">{i.fonte_tipo} · {dataHora(i.iniciada_em)}</small>
      </td>
      <td><StatusIngestao s={i.status} /></td>
      <td>
        {i.descricao ?? "—"}
        {i.erro && <p className="texto-erro">{i.erro}</p>}
        {i.avisos.length > 0 && (
          <details className="avisos">
            <summary>
              <Icone nome="alerta" tamanho={13} /> {i.avisos.length} {i.avisos.length === 1 ? "aviso" : "avisos"}
            </summary>
            <ul>
              {i.avisos.map((a, k) => <li key={k}>{a}</li>)}
            </ul>
          </details>
        )}
      </td>
      <td className="num">{inteiro(i.brutos_novos)}</td>
      <td className="num">{inteiro(i.brutos_iguais)}</td>
      <td>
        {pads.length === 0 ? (
          <span className="suave">—</span>
        ) : (
          <ul className="pads">
            {pads.map(([t, n]) => (
              <li key={t}>
                <span>{nomeTipoTabela(t)}</span> <span className="num">{inteiro(n)}</span>
              </li>
            ))}
          </ul>
        )}
      </td>
    </tr>
  );
}

const TOM_SAUDE: Record<SaudeFonte["estado"], string> = {
  em_dia: "bom",
  desatualizada: "atencao",
  com_erro: "critico",
  sem_dados: "neutro",
};

/** Saúde da fonte: em dia, desatualizada ou com erro, com o que fazer. */
function SaudeLinha({ s }: { s: SaudeFonte }) {
  return <small className={`saude-fonte tom-${TOM_SAUDE[s.estado]}`}>{s.mensagem}</small>;
}

/** Começo da mensagem de quebra de contrato do conector (`dados::contrato::mensagem`). */
const AVISO_CONTRATO = "A API do ERP parece ter mudado";

export function Fontes() {
  const { cliente, selecao, clientes, selecionar } = useEstado();
  const ehCliente = useAcesso().usuario.papel === "cliente";
  const id = cliente?.id ?? null;
  const catalogo = useAssincrono(() => api.catalogo(), []);
  const fontes = useAssincrono(id !== null ? () => api.fontes(id) : null, [id]);
  const ingestoes = useAssincrono(id !== null ? () => api.ingestoes(id) : null, [id]);
  const saude = useAssincrono(id !== null ? () => api.saudeFontes(id) : null, [id]);
  const [conectando, setConectando] = useState<Plugin | null>(null);
  const [sincronizando, setSincronizando] = useState<number | null>(null);
  const [erroSync, setErroSync] = useState<string | null>(null);

  if (selecao === "todos")
    return (
      <div className="pagina acab">
        <header className="pagina-cab">
          <div>
            <h1>Fontes de dados</h1>
            <p className="suave">Escritório: envie a planilha de qualquer cliente</p>
          </div>
        </header>
        <ImportarPlanilha />
        <LeiturasLembradas />
        <Cartao titulo="Conectores, extratos OFX, notas fiscais e histórico">
          <p className="suave">São por cliente. Escolha um:</p>
          <div className="chips">
            {clientes.map((c) => (
              <button key={c.id} type="button" className="chip" onClick={() => selecionar(c.id)}>
                {c.nome}
              </button>
            ))}
          </div>
        </Cartao>
      </div>
    );
  if (!cliente || id === null) return null;

  const plugins = catalogo.dados ?? [];
  const arquivos = plugins.filter((p) => p.modo === "arquivo");
  const apis = plugins.filter((p) => p.modo === "api");
  const modoPorTipo = new Map(plugins.map((p) => [p.tipo, p.modo]));

  function atualizar() {
    fontes.recarregar();
    ingestoes.recarregar();
    saude.recarregar();
  }

  async function agendar(fonteId: number, a: Fonte["agendamento"]) {
    setErroSync(null);
    try {
      await api.agendar(fonteId, a);
    } catch (e) {
      setErroSync(textoErro(e));
    } finally {
      atualizar();
    }
  }
  const saudePorFonte = new Map((saude.dados ?? []).map((x) => [x.fonte_id, x]));

  async function aceitarContrato(fonteId: number) {
    setSincronizando(fonteId);
    setErroSync(null);
    try {
      const ing = await api.aceitarContrato(fonteId);
      if (ing.status === "erro") setErroSync(ing.erro ?? "Não foi possível aplicar o envio.");
    } catch (e) {
      setErroSync(textoErro(e));
    } finally {
      setSincronizando(null);
      atualizar();
    }
  }

  async function sincronizar(fonteId: number) {
    setSincronizando(fonteId);
    setErroSync(null);
    try {
      const ing = await api.sincronizar(fonteId);
      if (ing.status === "erro") setErroSync(ing.erro ?? "A sincronização falhou.");
    } catch (e) {
      setErroSync(textoErro(e));
    } finally {
      setSincronizando(null);
      atualizar();
    }
  }

  return (
    <div className="pagina acab">
      <header className="pagina-cab">
        <div>
          <h1>{ehCliente ? "Enviar documentos" : "Fontes de dados"}</h1>
          <p className="suave">{ehCliente ? "Planilhas, extratos e notas que o seu escritório usa para fechar o mês" : cliente.nome}</p>
        </div>
      </header>

      {!ehCliente && (
        <div className="camadas" aria-label="Camadas de dados">
          <span className="camada"><strong>Bruto</strong> original intacto</span>
          <Icone nome="chevron" tamanho={14} />
          <span className="camada"><strong>Padronizado</strong> mesmo formato para qualquer fonte</span>
          <Icone nome="chevron" tamanho={14} />
          <span className="camada"><strong>Analítico</strong> DRE, caixa e indicadores que a IA consulta</span>
        </div>
      )}

      <ImportarPlanilha key={`imp-${id}`} clienteId={id} aoImportar={atualizar} />
      {!ehCliente && <NotasGoverno key={`gov-${id}`} clienteId={id} aoBuscar={atualizar} />}
      {!ehCliente && <ExtratoPorEmail key={`email-${id}`} clienteId={id} aoReceber={atualizar} />}
      {!ehCliente && <ResumoFolha key={`folha-${id}`} clienteId={id} aoLancar={atualizar} />}
      {!ehCliente && <ConferenciaDados key={`conf-${id}-${ingestoes.dados?.[0]?.id ?? 0}`} clienteId={id} semDados={ingestoes.dados?.length === 0} />}
      {!ehCliente && <Duplicidades key={`dup-${id}-${ingestoes.dados?.[0]?.id ?? 0}`} clienteId={id} />}
      {!ehCliente && <div className="grade-2">
        <ArquivosDoCliente key={`arq-${id}-${ingestoes.dados?.[0]?.id ?? 0}`} clienteId={id} aoReler={atualizar} />
        <LeiturasLembradas key={`lei-${ingestoes.dados?.[0]?.id ?? 0}`} />
      </div>}

      {/* o cliente só vê a fonte que ele pode sincronizar; arquivo já aparece em "O que já chegou" */}
      {(!ehCliente || (fontes.dados ?? []).some((f) => modoPorTipo.get(f.tipo) === "api")) && <div>
        <Cartao titulo="Fontes conectadas" acao={<button type="button" className="btn-icone" onClick={atualizar} aria-label="Atualizar"><Icone nome="sync" tamanho={16} /></button>}>
          {fontes.erro && <CaixaErro mensagem={fontes.erro} aoTentar={fontes.recarregar} />}
          {erroSync && <CaixaErro mensagem={erroSync} />}
          {fontes.carregando && !fontes.dados && <Skeleton altura={60} />}
          {fontes.dados && fontes.dados.length === 0 && <Vazio titulo="Nenhuma fonte ainda" icone="fontes"><p>{ehCliente ? "Envie o primeiro arquivo acima." : "Envie um arquivo ou conecte um ERP."}</p></Vazio>}
          {fontes.dados && fontes.dados.length > 0 && (
            <ul className="fontes-lista">
              {fontes.dados.map((f) => (
                <li key={f.id}>
                  <span className="plugin-icone pequeno" aria-hidden="true"><Icone nome={ICONE_TIPO[f.tipo] ?? "fontes"} tamanho={16} /></span>
                  <div>
                    <strong>{f.nome}</strong>
                    <small className="suave bloco">
                      {f.ultima_ingestao ? `Lida em ${dataHora(f.ultima_ingestao)}` : "Ainda não lida"}
                    </small>
                    {saudePorFonte.get(f.id) && <SaudeLinha s={saudePorFonte.get(f.id)!} />}
                    {f.status === "erro" && f.ultimo_erro?.startsWith(AVISO_CONTRATO) && (
                      // a mensagem já aparece na linha de saúde; aqui só a saída
                      !ehCliente && (
                        <button type="button" className="btn btn-sec btn-sm contrato-aceitar" onClick={() => aceitarContrato(f.id)} disabled={sincronizando !== null}>
                          {sincronizando === f.id ? <Spinner rotulo="Aplicando…" /> : "A mudança é esperada: aplicar"}
                        </button>
                      )
                    )}
                  </div>
                  <StatusFonte s={f.status} />
                  {modoPorTipo.get(f.tipo) === "api" && (
                    <label className="agenda-sel">
                      <span className="sr-only">Sincronização automática de {f.nome}</span>
                      <select value={f.agendamento} onChange={(e) => agendar(f.id, e.target.value as Fonte["agendamento"])}>
                        <option value="manual">Manual</option>
                        <option value="horaria">De hora em hora</option>
                        <option value="diaria">Uma vez por dia</option>
                      </select>
                    </label>
                  )}
                  {modoPorTipo.get(f.tipo) === "api" && (
                    <button type="button" className="btn btn-sec btn-sm" onClick={() => sincronizar(f.id)} disabled={sincronizando !== null}>
                      {sincronizando === f.id ? <Spinner rotulo="Sincronizando…" /> : <><Icone nome="sync" tamanho={14} /> Sincronizar</>}
                    </button>
                  )}
                </li>
              ))}
            </ul>
          )}
        </Cartao>
      </div>}

      {ehCliente && ingestoes.dados && ingestoes.dados.length > 0 && (
        <Cartao titulo="O que já chegou">
          <ul className="recebidos">
            {ingestoes.dados.map((i) => (
              <li key={i.id}>
                <span>
                  {i.descricao ?? i.fonte_nome}
                  <small className="suave bloco">{dataHora(i.iniciada_em)}</small>
                  {i.erro && <small className="texto-erro bloco">{i.erro}</small>}
                </span>
                <StatusIngestao s={i.status} />
              </li>
            ))}
          </ul>
        </Cartao>
      )}

      {!ehCliente && <Cartao titulo="Catálogo de conectores">
        {catalogo.erro && <CaixaErro mensagem={catalogo.erro} aoTentar={catalogo.recarregar} />}
        {catalogo.carregando && !catalogo.dados && <Skeleton altura={80} />}
        {catalogo.dados && (
          <div className="catalogo">
            <div>
              <h3>Arquivos</h3>
              <div className="plugins">
                {arquivos.map((p) => <CardPlugin key={p.tipo} p={p} />)}
              </div>
            </div>
            <div>
              <h3>ERPs (API)</h3>
              <div className="plugins">
                {apis.map((p) => <CardPlugin key={p.tipo} p={p} aoConectar={() => setConectando(p)} />)}
              </div>
            </div>
          </div>
        )}
      </Cartao>}

      {!ehCliente && <Cartao titulo="Histórico de leituras">
        {ingestoes.erro && <CaixaErro mensagem={ingestoes.erro} aoTentar={ingestoes.recarregar} />}
        {ingestoes.carregando && !ingestoes.dados && <Skeleton altura={80} />}
        {ingestoes.dados && ingestoes.dados.length === 0 && (
          <Vazio titulo="Nenhuma leitura ainda" icone="relogio">
            <p>Cada envio de arquivo ou sincronização aparece aqui com o que entrou em cada camada.</p>
          </Vazio>
        )}
        {ingestoes.dados && ingestoes.dados.length > 0 && (
          <div className="tabela-rolagem">
            <table className="tabela">
              <thead>
                <tr>
                  <th>Fonte</th>
                  <th>Status</th>
                  <th>Descrição</th>
                  <th className="num">Brutos novos</th>
                  <th className="num">Brutos iguais</th>
                  <th>Padronizados</th>
                </tr>
              </thead>
              <tbody>
                {ingestoes.dados.map((i) => <LinhaIngestao key={i.id} i={i} />)}
              </tbody>
            </table>
          </div>
        )}
      </Cartao>}

      {conectando && (
        <ModalConectar
          p={conectando}
          clienteId={id}
          aoFechar={() => setConectando(null)}
          aoConectado={() => {
            setConectando(null);
            fontes.recarregar();
          }}
        />
      )}
    </div>
  );
}
