import { useState, type FormEvent } from "react";
import { api, textoErro, type CampoFolha, type MapeamentoFolha, type PreviaFolha, type TotaisFolha } from "../api";
import { useAssincrono } from "../hooks";
import { competencia as mesAno, competenciaAnterior, data, inteiro, moeda, qtd } from "../format";
import { Icone } from "./Icone";
import { horaUtc } from "./NotasGoverno";
import { Badge, CaixaErro, Cartao, Spinner } from "./ui";

/** Os campos na ordem da tela (os rótulos são os do motor). */
export const CAMPOS_FOLHA: [CampoFolha, string][] = [
  ["funcionario", "Funcionário"],
  ["proventos", "Proventos (salário bruto)"],
  ["descontos", "Total de descontos"],
  ["inss_empregado", "INSS descontado do funcionário"],
  ["irrf", "IRRF descontado"],
  ["liquido", "Líquido a pagar"],
  ["inss_empresa", "INSS da empresa (patronal)"],
  ["fgts", "FGTS"],
  ["provisao_ferias", "Provisão de férias"],
  ["provisao13", "Provisão de 13º"],
];

/** O motor devolve centavos; a tela mostra em reais. */
export const reais = (centavos: number) => moeda(centavos / 100);

const ESTRUTURA: Record<PreviaFolha["estrutura"], string> = {
  memoria: "Colunas lembradas deste formato de arquivo",
  regras: "Colunas achadas pelas regras: confira antes de lançar",
  escolhida: "Colunas escolhidas por você",
};

/** A folha do fator R com a conta à vista (os números vêm do motor). */
export function contaFatorR(t: TotaisFolha): string {
  return `proventos ${reais(t.proventos)} + INSS da empresa ${reais(t.inss_empresa)} + FGTS ${reais(t.fgts)} = ${reais(t.folha_fator_r)}`;
}

function Mapeamento({ p, aoTrocar, ocupado }: { p: PreviaFolha; aoTrocar: (m: MapeamentoFolha) => void; ocupado: boolean }) {
  if (p.mapeamento.formato !== "colunas" || p.cabecalho.length === 0) return null;
  function trocar(campo: CampoFolha, valor: string) {
    const colunas = { ...p.mapeamento.colunas };
    if (valor === "") delete colunas[campo];
    else colunas[campo] = Number(valor);
    aoTrocar({ ...p.mapeamento, colunas });
  }
  return (
    <details className="rfolha-mapa">
      <summary>Trocar coluna de um campo ({ESTRUTURA[p.estrutura].toLowerCase()})</summary>
      <div className="rfolha-mapa-grade">
        {CAMPOS_FOLHA.map(([campo, rotulo]) => (
          <label key={campo} className="campo">
            <span>{rotulo}</span>
            <select value={p.mapeamento.colunas[campo] ?? ""} onChange={(e) => trocar(campo, e.target.value)} disabled={ocupado}>
              <option value="">Não usar</option>
              {p.cabecalho.map((c, i) => (
                <option key={i} value={i}>{c.trim() || `Coluna ${i + 1}`}</option>
              ))}
            </select>
          </label>
        ))}
      </div>
    </details>
  );
}

/** A prévia: conferências, títulos com as contas e o lançamento. Nada entra antes do botão. */
export function PreviaDaFolha({ p, ocupado, aoTrocar, aoLancar }: { p: PreviaFolha; ocupado: boolean; aoTrocar: (m: MapeamentoFolha) => void; aoLancar: () => void }) {
  return (
    <div className="rfolha-previa">
      <div className="rfolha-previa-cab">
        <Badge tom="atencao">Prévia</Badge>
        <strong>{p.nome}</strong>
        <small className="suave">
          {mesAno(p.competencia)} · {qtd(p.funcionarios.length, "funcionário", "funcionários")} · {ESTRUTURA[p.estrutura]}
        </small>
      </div>
      {p.avisos.map((a) => (
        <p key={a} className="rfolha-aviso" role="status">
          <Icone nome="alerta" tamanho={14} /> {a}
        </p>
      ))}
      {p.ja_lancada && (
        <p className="rfolha-aviso" role="status">
          <Icone nome="info" tamanho={14} /> {mesAno(p.competencia)} já tem folha lançada ({p.ja_lancada.nome}, {horaUtc(p.ja_lancada.gravada_em)}): lançar de novo substitui os títulos dela.
        </p>
      )}
      <ul className="rfolha-conferencias">
        {p.conferencias.map((c) => (
          <li key={c.texto} className={c.ok ? "" : "texto-erro"}>
            <Icone nome={c.ok ? "ok" : "erro"} tamanho={13} /> {c.texto}
          </li>
        ))}
      </ul>
      <Mapeamento p={p} aoTrocar={aoTrocar} ocupado={ocupado} />
      {p.titulos.length > 0 && (
        <div className="tabela-rolagem">
          <table className="tabela rfolha-titulos">
            <thead>
              <tr>
                <th>Título</th>
                <th>Débito</th>
                <th>Crédito</th>
                <th>Vencimento</th>
                <th className="num">Valor</th>
              </tr>
            </thead>
            <tbody>
              {p.titulos.map((t) => (
                <tr key={t.chave}>
                  <td>
                    {t.descricao}
                    <small className="suave bloco">{t.conta}</small>
                  </td>
                  <td data-rotulo="Débito">{t.debito}</td>
                  <td data-rotulo="Crédito">{t.credito}</td>
                  <td data-rotulo="Vencimento">
                    {t.vencimento ? data(t.vencimento) : "—"}
                    <small className="suave bloco">{t.regra}</small>
                  </td>
                  <td className="num" data-rotulo="Valor">{reais(t.centavos)}</td>
                </tr>
              ))}
            </tbody>
            <tfoot>
              <tr>
                <th colSpan={4}>Total dos títulos</th>
                <td className="num">{reais(p.total_titulos)}</td>
              </tr>
            </tfoot>
          </table>
        </div>
      )}
      {p.totais && (
        <p className="suave rfolha-fator-r">
          Folha do mês para o fator R: {contaFatorR(p.totais)}. Provisão não entra.
        </p>
      )}
      <div className="acoes-linha fim">
        <button type="button" className="btn btn-pri" onClick={aoLancar} disabled={!p.pode_lancar || ocupado}>
          {ocupado ? <Spinner rotulo="Lançando…" /> : `Lançar folha de ${mesAno(p.competencia)}`}
        </button>
      </div>
    </div>
  );
}

/** Cartão "Resumo da folha" em Fontes do cliente (só a equipe do escritório vê). */
export function ResumoFolha({ clienteId, aoLancar }: { clienteId: number; aoLancar?: () => void }) {
  const historico = useAssincrono(() => api.folhas(clienteId), [clienteId]);
  const [comp, setComp] = useState(competenciaAnterior());
  const [arquivo, setArquivo] = useState<File | null>(null);
  const [previa, setPrevia] = useState<PreviaFolha | null>(null);
  const [mapa, setMapa] = useState<MapeamentoFolha | undefined>(undefined);
  const [ocupado, setOcupado] = useState(false);
  const [feito, setFeito] = useState<string | null>(null);
  const [erro, setErro] = useState<string | null>(null);

  async function rodar(f: () => Promise<void>) {
    setOcupado(true);
    setErro(null);
    setFeito(null);
    try {
      await f();
    } catch (e) {
      setErro(textoErro(e));
    } finally {
      setOcupado(false);
    }
  }

  function ler(ev: FormEvent) {
    ev.preventDefault();
    if (!arquivo) return setErro("Escolha o arquivo do resumo da folha.");
    void rodar(async () => {
      setMapa(undefined);
      setPrevia(await api.previaFolha(clienteId, arquivo, comp));
    });
  }

  function trocarColunas(m: MapeamentoFolha) {
    if (!previa) return;
    void rodar(async () => {
      setMapa(m);
      setPrevia(await api.relerFolha(clienteId, { arquivo_id: previa.arquivo_id, competencia: previa.competencia, mapeamento: m }));
    });
  }

  function lancar() {
    if (!previa) return;
    void rodar(async () => {
      const l = await api.lancarFolha(clienteId, { arquivo_id: previa.arquivo_id, competencia: previa.competencia, mapeamento: mapa });
      setPrevia(null);
      setFeito(`Folha de ${mesAno(l.folha.competencia)} lançada: ${qtd(l.folha.titulos.length, "título", "títulos")}, proventos de ${reais(l.folha.totais.proventos)}. O mês continua prévia até você aprovar o fechamento.`);
      historico.recarregar();
      aoLancar?.();
    });
  }

  const folhas = historico.dados ?? [];
  return (
    <Cartao titulo="Resumo da folha" className="rfolha-importar">
      <p className="suave rfolha-intro">
        Envie o resumo mensal do sistema de folha (CSV ou XLSX, por funcionário ou só os totais). A Ledvia confere as somas, mostra os lançamentos com as contas e alimenta a folha do fator R. Nada entra antes de você lançar.
      </p>
      <form className="rfolha-form" onSubmit={ler}>
        <label className="campo">
          <span>Competência</span>
          <input type="month" value={comp} onChange={(e) => setComp(e.target.value)} required />
        </label>
        <label className="campo">
          <span>Arquivo</span>
          <input type="file" accept=".csv,.xlsx,.xls" onChange={(e) => setArquivo(e.target.files?.[0] ?? null)} required />
        </label>
        <button type="submit" className="btn btn-sec" disabled={ocupado || !arquivo}>
          {ocupado && !previa ? <Spinner rotulo="Lendo…" /> : "Ler prévia"}
        </button>
      </form>
      {erro && <CaixaErro mensagem={erro} />}
      {feito && (
        <p className="rfolha-feito" role="status">
          <Icone nome="ok" tamanho={14} /> {feito}
        </p>
      )}
      {previa && <PreviaDaFolha p={previa} ocupado={ocupado} aoTrocar={trocarColunas} aoLancar={lancar} />}
      {historico.erro && <CaixaErro mensagem={historico.erro} aoTentar={historico.recarregar} />}
      {folhas.length > 0 && (
        <div className="tabela-rolagem">
          <table className="tabela rfolha-historico">
            <thead>
              <tr>
                <th>Competência</th>
                <th>Arquivo</th>
                <th className="num">Funcionários</th>
                <th className="num">Proventos</th>
                <th className="num">Folha do fator R</th>
              </tr>
            </thead>
            <tbody>
              {folhas.map((f) => (
                <tr key={f.id}>
                  <td>{mesAno(f.competencia)}</td>
                  <td>
                    {f.nome}
                    <small className="suave bloco">{f.gravada_por ?? "—"} · {horaUtc(f.gravada_em)}</small>
                  </td>
                  <td className="num">{inteiro(f.funcionarios)}</td>
                  <td className="num">{reais(f.totais.proventos)}</td>
                  <td className="num">{reais(f.totais.folha_fator_r)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Cartao>
  );
}
