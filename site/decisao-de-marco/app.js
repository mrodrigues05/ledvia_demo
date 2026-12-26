// Calculadora da decisão de março: lê as notas (notas.js), manda ao motor
// (decisao.wasm, compilado do crate `motor` em Rust) e mostra o resultado.
// Toda conta vem do motor; aqui só se formata para a tela. Nada é guardado:
// os dados da carteira não saem desta aba nem ficam no navegador.
import { lerArquivos, montarEmpresas, valorBR } from "./notas.js";

// Endereço do botão "Falar com a Ledvia" (vazio: o botão não aparece).
const CONTATO = "";

const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const brl = (v) => v.toLocaleString("pt-BR", { style: "currency", currency: "BRL" });
const num = (v) => v.toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const pct = (v) => (v * 100).toLocaleString("pt-BR", { maximumFractionDigits: 1 }) + "%";
const mesAno = (c) => (c ? `${c.slice(5, 7)}/${c.slice(0, 4)}` : "");
const dataBR = (d) => `${d.slice(8, 10)}/${d.slice(5, 7)}/${d.slice(0, 4)}`;
const doc = (d) =>
  d?.length === 14 ? d.replace(/^(.{2})(.{3})(.{3})(.{4})(.{2})$/, "$1.$2.$3/$4-$5") : d?.length === 11 ? d.replace(/^(\d{3})(\d{3})(\d{3})(\d{2})$/, "$1.$2.$3-$4") : d || "";
const idDe = (k) => k.replace(/[^A-Za-z0-9]/g, "_");
const plural = (n, um, varios) => `${n.toLocaleString("pt-BR")} ${n === 1 ? um : varios}`;
function hoje() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

// ---------- motor ----------

let motor = null;
const enc = new TextEncoder();
const dec = new TextDecoder();

async function carregarMotor() {
  const r = await fetch(new URL("decisao.wasm", import.meta.url));
  if (!r.ok) throw new Error(`não consegui carregar o motor de cálculo (${r.status})`);
  motor = (await WebAssembly.instantiate(await r.arrayBuffer(), {})).instance.exports;
}

function chamar(op, args = {}) {
  const b = enc.encode(JSON.stringify({ op, hoje: hoje(), ...args }));
  const p = motor.alocar(b.length);
  new Uint8Array(motor.memory.buffer, p, b.length).set(b);
  const r = motor.chamar(p, b.length);
  const n = new DataView(motor.memory.buffer).getUint32(r, true);
  const t = dec.decode(new Uint8Array(motor.memory.buffer, r + 4, n));
  motor.liberar(r, 4 + n);
  const v = JSON.parse(t);
  if (!v.ok) throw new Error(v.erro);
  return v.valor;
}

// ---------- estado ----------

// Empresas fictícias (as mesmas da demonstração da Ledvia), para a página abrir em uso.
// O regime da maioria dos compradores não está nas notas: essas vendas ficam a confirmar.
const EXEMPLO = [
  { chave: "ex1", nome: "Padaria Pão Dourado", anexo: "I", rbt12: 1068359.59, compras: 512701.5, vendas_por_comprador: { empresas: 0, sem_credito: 496531.18, desconhecidas: 393768.48 } },
  { chave: "ex2", nome: "Traço Fino Projetos", anexo: "V", rbt12: 923609.35, compras: 165452.56, vendas_por_comprador: { empresas: 0, sem_credito: 124307.68, desconhecidas: 645366.78 } },
  { chave: "ex3", nome: "Distribuidora Vale Norte", anexo: "I", rbt12: 2400000, compras: 2200000, vendas_por_comprador: { empresas: 2150000, sem_credito: 250000, desconhecidas: 0 } },
  { chave: "ex4", nome: "Oficina Ponto Certo", anexo: "III", rbt12: 540000, compras: 90000, vendas_por_comprador: { empresas: 120000, sem_credito: 60000, desconhecidas: 360000 } },
];

const estado = {
  modo: "exemplo", // exemplo | carteira
  lidas: { notas: [], canceladas: [] },
  leitura: { arquivos: 0, desconhecidos: 0, nao_contam: {}, estruturas: {}, falhas: {}, ignorados: {}, erros: [], fora: null, fornecedores: 0 },
  base: [], // empresas montadas das notas
  digitadas: [],
  ajustes: new Map(), // chave → { anexo, rbt12, compras, parte (0 a 100) } ("" = apagado)
  abertos: new Set(),
  resultado: null,
};
let seq = 0;

function infoDe(chave) {
  return estado.base.find((e) => e.chave === chave) || estado.digitadas.find((e) => e.chave === chave) || EXEMPLO.find((e) => e.chave === chave);
}

function paraMotor() {
  const lista =
    estado.modo === "exemplo"
      ? EXEMPLO.map((e) => ({ ...e }))
      : [
          ...estado.base.map((e) => ({ chave: e.chave, nome: e.nome, anexo: e.anexo_sugerido, vendas: e.vendas, notas_compra: e.notas_compra_lista })),
          ...estado.digitadas.map((e) => ({ ...e })),
        ];
  for (const e of lista) {
    const a = estado.ajustes.get(e.chave) || {};
    if (a.anexo) e.anexo = a.anexo;
    for (const k of ["rbt12", "compras"]) {
      if (a[k] === "") delete e[k];
      else if (a[k] != null) e[k] = a[k];
    }
    if (typeof a.parte === "number") e.parte_com_credito = a.parte / 100;
  }
  return lista;
}

function calcular() {
  estado.resultado = chamar("carteira", { empresas: paraMotor() });
  desenhar();
}

// ---------- tela ----------

const ROTULO = { optar_por_fora: "Optar por fora", avaliar_com_clientes: "Conversar sobre o preço", ficar_no_das: "Ficar no DAS", confirmar_vendas: "Confirmar os compradores" };
const ORIGEM = { informado: "informado", notas: "das notas", notas_anualizado: "notas × 12 meses", digitado: "soma das vendas" };

function destaque(d) {
  // com comprador a confirmar, o crédito é uma faixa: só o mínimo é certo
  const [min, max] = [d.credito_minimo_semestre, d.credito_maximo_semestre].map(brl);
  const fixo = d.b2b_minima === d.b2b_maxima;
  switch (d.indicacao) {
    case "optar_por_fora":
      return [brl(d.economia_semestre), `a menos de imposto no semestre, e ${fixo ? min : `de ${min} a ${max}`} a mais de crédito aos clientes empresa`];
    case "avaliar_com_clientes":
      return [min, `de crédito a mais${fixo ? "" : ", no mínimo,"} aos clientes empresa, contra ${brl(-d.economia_semestre)} a mais de imposto no semestre`];
    case "ficar_no_das":
      return [brl(-d.economia_semestre), `a mais de imposto no semestre se recolher por fora; o crédito extra aos compradores (${fixo ? "" : "no máximo "}${max}) não compensa`];
    default:
      return [brl(-d.economia_semestre), `a mais de imposto no semestre por fora, e um crédito aos compradores que vai de ${min} a ${max}: a indicação depende de quantos deles estão no Simples, que não toma crédito cheio. Confirme antes de recomendar`];
  }
}

/** Quanto das vendas a confirmar vai a quem toma crédito: só aparece quando há o que confirmar. */
function campoParte(l) {
  if (!(l.a_confirmar > 0)) return "";
  const a = estado.ajustes.get(l.chave)?.parte;
  const tem = typeof a === "number";
  return `<label class="parte">% das vendas a confirmar que vai a quem toma crédito<input id="parte-${idDe(l.chave)}" data-k="${esc(l.chave)}" data-campo="parte" inputmode="decimal" autocomplete="off" value="${tem ? esc(a.toLocaleString("pt-BR")) : ""}" placeholder="de 0 a 100"><small${tem ? "" : ' class="confirme"'}>${tem ? "digitado aqui: parte" : "parte"} de ${brl(l.a_confirmar)}; comprador do Simples não toma crédito cheio</small></label>`;
}

function campo(l, k, rotulo) {
  const a = estado.ajustes.get(l.chave) || {};
  const valor = typeof a[k] === "number" ? num(a[k]) : "";
  const origem = k === "rbt12" ? l.rbt12_origem : l.compras_origem;
  const atual = k === "rbt12" ? l.rbt12 : l.compras;
  const dica = origem === "sem_compras" ? "nenhuma informada" : brl(atual);
  const fonte = valor ? "digitado aqui" : origem === "sem_compras" ? "digite o total, se houver" : ORIGEM[origem] || origem;
  return `<label>${rotulo}<input id="${k}-${idDe(l.chave)}" data-k="${esc(l.chave)}" data-campo="${k}" inputmode="decimal" autocomplete="off" value="${esc(valor)}" placeholder="${esc(dica)}"><small>${esc(fonte)}</small></label>`;
}

function cartao(l) {
  const info = infoDe(l.chave) || {};
  const d = l.decisao;
  const a = estado.ajustes.get(l.chave) || {};
  const sugerido = info.anexo_sugerido && !a.anexo;
  const meta = [];
  if (info.vendas_por_comprador) {
    if (estado.modo !== "exemplo") meta.push("totais digitados");
    meta.push(`receita de 12 meses ${brl(l.rbt12)}`);
  } else {
    if (info.documento) meta.push(doc(info.documento));
    meta.push(plural(info.notas_venda || 0, "nota de venda", "notas de venda"));
    if (info.notas_compra) meta.push(plural(info.notas_compra, "de compra", "de compra"));
    if (l.de && l.ate) meta.push(`${mesAno(l.de)} a ${mesAno(l.ate)}`);
  }
  const v = l.vendas;
  const total = v.empresas + v.sem_credito + v.desconhecidas;
  const w = (x) => (total > 0 ? Math.max(0, (x / total) * 100) : 0);
  const mix = total > 0
    ? `<div class="mix" aria-label="Vendas por tipo de comprador"><i><b class="e" style="width:${w(v.empresas)}%"></b><b class="s" style="width:${w(v.sem_credito)}%"></b><b class="d" style="width:${w(v.desconhecidas)}%"></b></i>
       <small><em style="--c:var(--bt)">Tomam crédito ${brl(v.empresas)}</em><em style="--c:var(--ac)">Não tomam ${brl(v.sem_credito)}</em>${v.desconhecidas ? `<em style="--c:var(--line)">A confirmar ${brl(v.desconhecidas)}</em>` : ""}</small></div>`
    : "";
  const [grande, frase] = d ? destaque(d) : ["", ""];
  const s = l.simulacao;
  return `<article class="emp" id="emp-${idDe(l.chave)}">
    <div class="cab"><div><h3>${esc(l.nome)}</h3><p class="meta">${esc(meta.join(" · "))}</p></div>
      <span class="ind ${d ? d.indicacao : "sem"}">${d ? ROTULO[d.indicacao] : "Sem decisão"}</span></div>
    ${d ? `<div class="res"><b>${grande}</b><span>${frase}</span></div>` : `<p class="motivo">${esc(l.motivo)}</p>`}
    ${mix}
    <div class="campos">
      <label>Anexo<select id="anexo-${idDe(l.chave)}" data-k="${esc(l.chave)}" data-campo="anexo">${["", "I", "II", "III", "IV", "V"]
        .map((x) => `<option value="${x}"${x === l.anexo ? " selected" : ""}>${x || "escolha"}</option>`)
        .join("")}</select>${sugerido ? '<small class="confirme">sugerido pelas notas: confirme</small>' : ""}</label>
      ${campo(l, "rbt12", "RBT12 do PGDAS-D")}
      ${campo(l, "compras", "Compras com crédito, 12 meses")}
      ${campoParte(l)}
    </div>
    ${l.avisos.length ? `<ul class="avisos">${l.avisos.map((x) => `<li>${esc(x)}</li>`).join("")}</ul>` : ""}
    ${d && s ? `<details data-k="${esc(l.chave)}"${estado.abertos.has(l.chave) ? " open" : ""}><summary>Ver a conta</summary><div class="conta">
      <h4>A decisão do semestre</h4><ol>${d.passos.map((p) => `<li>${esc(p)}</li>`).join("")}</ol>
      <h4>A conta do ano, com ${pct(s.fracao_b2b)} das vendas a empresas que tomam crédito</h4><ol>${s.passos.map((p) => `<li>${esc(p)}</li>`).join("")}</ol>
    </div></details>` : ""}
    ${info.vendas_por_comprador && estado.modo !== "exemplo" ? `<button class="remover" type="button" data-remover="${esc(l.chave)}">Remover da lista</button>` : ""}
  </article>`;
}

function resumoLeitura() {
  if (estado.modo === "exemplo") return "Solte os XML da sua carteira, use uma planilha ou digite uma empresa para ver a sua.";
  const r = estado.leitura;
  const partes = [];
  if (r.perdidos && !r.arquivos) partes.push("A página recarregou e os arquivos lidos não ficam guardados: solte-os de novo para ver as empresas das notas.");
  if (r.arquivos) {
    const notas = estado.base.reduce((s, e) => s + e.notas_venda, 0);
    partes.push(`${plural(r.arquivos, "arquivo lido", "arquivos lidos")}, ${plural(notas, "nota de venda", "notas de venda")} de ${plural(estado.base.length, "empresa", "empresas")}.`);
  }
  if (estado.digitadas.length) partes.push(`${plural(estado.digitadas.length, "empresa digitada", "empresas digitadas")}.`);
  const f = r.fora || {};
  const fora = [
    [f.canceladas, "cancelada", "canceladas"],
    [f.substituidas, "substituída por outra nota", "substituídas por outra nota"],
    [f.repetidas, "repetida", "repetidas"],
    [f.homologacao, "de homologação", "de homologação"],
    [f.nao_autorizadas, "não autorizada", "não autorizadas"],
    [f.sem_valor, "NFS-e sem o valor do serviço no XML", "NFS-e sem o valor do serviço no XML"],
    [f.sem_venda, "sem venda nem compra (remessa, transferência)", "sem venda nem compra (remessa, transferência)"],
    [f.de_terceiros, "de terceiros", "de terceiros"],
  ]
    .filter(([n]) => n)
    .map(([n, a, b]) => plural(n, a, b));
  if (fora.length) partes.push(`Ficaram de fora: ${fora.join(", ")}.`);
  if (r.fornecedores === 1) partes.push("1 emitente tratado como fornecedor (só vendeu a empresas da lista): as notas dele contam como compra do cliente.");
  else if (r.fornecedores) partes.push(`${r.fornecedores.toLocaleString("pt-BR")} emitentes tratados como fornecedores (só venderam a empresas da lista): as notas deles contam como compra dos clientes.`);
  const nc = r.nao_contam || {};
  const naoContam = [
    [nc.pedido, "pedido de nota (DPS ou RPS) sem a NFS-e emitida", "pedidos de nota (DPS ou RPS) sem a NFS-e emitida"],
    [nc.cte, "CT-e (frete; se a empresa é transportadora, informe as vendas dela pela planilha)", "CT-e (frete; se a empresa é transportadora, informe as vendas dela pela planilha)"],
    [nc.mdfe, "MDF-e", "MDF-e"],
    [nc.nfse_dsf, "NFS-e no leiaute antigo da DSF, que a página não lê", "NFS-e no leiaute antigo da DSF, que a página não lê"],
  ]
    .filter(([n]) => n)
    .map(([n, a, b]) => plural(n, a, b));
  if (naoContam.length) partes.push(`Não entram na conta: ${naoContam.join(", ")}.`);
  if (r.desconhecidos) partes.push(`${plural(r.desconhecidos, "arquivo não reconhecido", "arquivos não reconhecidos")}.`);
  if (r.erros.length) partes.push(`Com erro: ${r.erros.slice(0, 3).join("; ")}${r.erros.length > 3 ? "…" : ""}`);
  const sem = estado.resultado?.totais.sem_dados;
  if (sem) partes.push(`${plural(sem, "empresa ainda sem decisão", "empresas ainda sem decisão")}: veja o motivo no cartão.`);
  return partes.join(" ");
}

// ---------- diagnóstico da leitura: o que o contador pode enviar sem expor os clientes ----------

const LEITOR = "2026-12-26";
const somar = (o, k, n) => (o[k] = (o[k] || 0) + n);
const TIPO_DIAG = { nfe: "NF-e", nfce: "NFC-e", nacional: "NFS-e nacional", abrasf: "NFS-e ABRASF", sp: "NFS-e São Paulo", ipm: "NFS-e IPM", linha: "linhas de planilha" };
const FORA_DIAG = { canceladas: "canceladas", substituidas: "substituídas", repetidas: "repetidas", homologacao: "homologação", nao_autorizadas: "não autorizadas", sem_valor: "NFS-e sem valor", sem_venda: "sem venda nem compra", de_terceiros: "de terceiros" };
const NC_DIAG = { pedido: "DPS/RPS sem a nota", cte: "CT-e", mdfe: "MDF-e", nfse_dsf: "NFS-e DSF antiga" };
const meses = (de, ate) => (de && ate ? (+ate.slice(0, 4) - +de.slice(0, 4)) * 12 + (+ate.slice(5, 7) - +de.slice(5, 7)) + 1 : 0);

/**
 * Só contagens, percentuais e nomes de campos: nenhum nome, documento, valor em reais ou
 * nome de arquivo. É o que volta do teste com um escritório para corrigir a leitura.
 */
function diagnostico() {
  const l = estado.leitura;
  const notas = estado.lidas.notas;
  const n = (x) => x.toLocaleString("pt-BR");
  const lista = (o, rot = (k) => k) =>
    Object.entries(o || {})
      .filter(([, q]) => q)
      .sort((a, b) => b[1] - a[1])
      .map(([k, q]) => `${rot(k)} ${n(q)}`)
      .join(", ") || "nenhum";
  const t = [
    `Diagnóstico da leitura: calculadora da decisão de março (Ledvia), leitor de ${LEITOR}`,
    "Sem nome, CNPJ, CPF, valor em reais nem nome de arquivo: só contagens, percentuais e a estrutura dos arquivos que a página não leu.",
    "",
    `Arquivos lidos: ${n(l.arquivos)} (não reconhecidos ${n(l.desconhecidos)}, com erro ${n(l.erros.length)})`,
  ];
  if (Object.keys(l.ignorados).length) t.push(`Deixados de lado pela extensão: ${lista(l.ignorados, (k) => (k === "sem extensão" ? k : "." + k))}`);
  const tipos = {};
  for (const x of notas) somar(tipos, TIPO_DIAG[x.leiaute || x.tipo] || x.tipo, 1);
  t.push(`Notas: ${lista(tipos)}`);
  t.push(`Ficaram de fora: ${lista(l.fora, (k) => FORA_DIAG[k] || k)}`);
  t.push(`Não entram na conta: ${lista(l.nao_contam, (k) => NC_DIAG[k] || k)}`);

  const nfe = notas.filter((x) => x.tipo === "nfe" || x.tipo === "nfce");
  if (nfe.length) {
    const conferidas = nfe.filter((x) => x.confere != null);
    const ruins = conferidas.filter((x) => x.confere === false).length;
    t.push(`NF-e e NFC-e, soma dos itens contra o total da nota: ${ruins ? `${n(ruins)} de ${n(conferidas.length)} NÃO batem` : `as ${n(conferidas.length)} batem`}${conferidas.length < nfe.length ? `; ${n(nfe.length - conferidas.length)} sem o bloco de totais` : ""}`);
    t.push(`NF-e e NFC-e sem o protocolo da Sefaz no XML (contadas assim mesmo): ${n(nfe.filter((x) => !x.cStat).length)} de ${n(nfe.length)}`);
  }
  const nfse = notas.filter((x) => x.tipo === "nfse");
  if (nfse.length) t.push(`NFS-e sem CNPJ do prestador: ${n(nfse.filter((x) => !x.emit.doc).length)}; sem data: ${n(nfse.filter((x) => !x.data).length)}; sem valor: ${n(nfse.filter((x) => x.valor === null).length)} (de ${n(nfse.length)})`);

  const itens = estado.resultado?.itens || [];
  const ind = {};
  for (const i of itens) somar(ind, i.decisao ? ROTULO[i.decisao.indicacao] : "sem decisão", 1);
  t.push("", `Empresas: ${n(estado.base.length)} das notas, ${plural(estado.digitadas.length, "digitada", "digitadas")}. Indicações: ${lista(ind)}`);
  let confirmados = 0, semEscolha = 0;
  const trocas = {};
  for (const e of estado.base) {
    const a = estado.ajustes.get(e.chave)?.anexo;
    if (!a) semEscolha++;
    else if (a === e.anexo_sugerido) confirmados++;
    else somar(trocas, `${e.anexo_sugerido || "nenhum"} → ${a}`, 1);
  }
  t.push(`Anexo sugerido pelas notas: confirmado ${n(confirmados)}, trocado ${n(Object.values(trocas).reduce((s, q) => s + q, 0))}${Object.keys(trocas).length ? ` (${lista(trocas)})` : ""}, ainda sem escolha ${n(semEscolha)}`);

  // RBT12 que as notas dariam, contra o do PGDAS-D que o contador digitou
  const digitado = estado.base.filter((e) => typeof estado.ajustes.get(e.chave)?.rbt12 === "number");
  if (digitado.length) {
    const chaves = new Set(digitado.map((e) => e.chave));
    const semRbt = paraMotor()
      .filter((e) => chaves.has(e.chave))
      .map((e) => {
        const x = { ...e };
        delete x.rbt12;
        return x;
      });
    const comp = chamar("carteira", { empresas: semRbt }).itens.map((i) => {
      const r = i.rbt12 / estado.ajustes.get(i.chave).rbt12;
      const m = meses(i.de, i.ate);
      return `${Number.isFinite(r) ? pct(r) : "sem notas"}${m ? ` (${m} ${m === 1 ? "mês" : "meses"} de notas${i.rbt12_origem === "notas_anualizado" ? ", anualizado" : ""})` : ""}`;
    });
    t.push(`RBT12 das notas ÷ RBT12 do PGDAS-D digitado, por empresa: ${comp.join("; ")}`);
  } else t.push("RBT12 do PGDAS-D: nenhum digitado (digitar em algumas empresas mostra quanto as notas acertam).");

  const est = Object.entries(l.estruturas).sort((a, b) => b[1] - a[1]);
  if (est.length) {
    t.push("", "Arquivos não reconhecidos, pela estrutura (só nomes de campos):");
    for (const [k, q] of est.slice(0, 15)) t.push(`  ${n(q)}× ${k}`);
    if (est.length > 15) t.push(`  e mais ${n(est.length - 15)} estruturas diferentes`);
  }
  if (Object.keys(l.falhas).length) t.push("", `Erros: ${lista(l.falhas)}`);
  return t.join("\n");
}

function desenhar() {
  const c = estado.resultado;
  const n = c.itens.length;
  $("titulo-lista").textContent = estado.modo === "exemplo" ? "Exemplo com quatro empresas fictícias" : n ? `${plural(n, "empresa do Simples", "empresas do Simples")}` : "Nenhuma empresa ainda";
  $("resumo-leitura").textContent = resumoLeitura();
  $("bt-limpar").hidden = estado.modo === "exemplo";
  $("bt-copiar").hidden = !n;
  $("diag").hidden = estado.modo === "exemplo" || !estado.leitura.arquivos;
  if (!$("diag").hidden && $("diag").open) $("diag-texto").textContent = diagnostico();
  const t = c.totais;
  const caixas = [
    ["optar", t.optar_por_fora, "optar por fora", t.economia_semestre > 0 ? `${brl(t.economia_semestre)} a menos no semestre` : "paga menos por fora"],
    ["avaliar", t.avaliar_com_clientes, "conversar sobre o preço", "o crédito dos clientes supera o custo"],
    ["ficar", t.ficar_no_das, "ficar no DAS", "por fora custaria mais"],
    ["confirmar", t.confirmar_vendas, "confirmar os compradores", "depende de quantos são do Simples"],
  ];
  $("totais").innerHTML = n ? caixas.map(([cl, q, r, s]) => `<div class="tot${q ? " " + cl : ""}"><b>${q}</b><span>${r}</span><small>${s}</small></div>`).join("") : "";
  $("lista").innerHTML = c.itens.map(cartao).join("");
  $("premissas").innerHTML = c.premissas.map((p) => `<li>${esc(p)}</li>`).join("");
  const leis = c.itens.find((l) => l.simulacao)?.simulacao.legislacao;
  if (leis) $("leis").innerHTML = leis.map((r) => `<div><a href="${esc(r.link)}" target="_blank" rel="noopener">${esc(r.norma)}, ${esc(r.dispositivo)}</a><span>${esc(r.resumo)}</span></div>`).join("");
}

function erro(msg) {
  $("lista").innerHTML = `<p class="motivo">${esc(msg)}</p>`;
}

// ---------- ações ----------

async function processar(arquivos) {
  const fora = [...arquivos].filter((a) => !/\.(xml|zip|csv|txt)$/i.test(a.name));
  arquivos = [...arquivos].filter((a) => /\.(xml|zip|csv|txt)$/i.test(a.name));
  if (!arquivos.length) return;
  for (const a of fora) somar(estado.leitura.ignorados, ((/\.([a-z0-9]{1,8})$/i.exec(a.name) || [])[1] || "sem extensão").toLowerCase(), 1);
  $("progresso").hidden = false;
  const r = await lerArquivos(arquivos, (feitos, total) => {
    $("progresso-texto").textContent = `Lendo ${feitos.toLocaleString("pt-BR")} de ${total.toLocaleString("pt-BR")} arquivos…`;
    $("progresso-barra").style.width = `${total ? (feitos / total) * 100 : 0}%`;
  });
  if (estado.modo === "exemplo") {
    estado.modo = "carteira";
    estado.ajustes.clear();
  }
  estado.lidas.notas.push(...r.notas);
  estado.lidas.canceladas.push(...r.canceladas);
  const l = estado.leitura;
  l.arquivos += r.arquivos;
  l.desconhecidos += r.desconhecidos;
  for (const campo of ["nao_contam", "estruturas", "falhas", "ignorados"]) for (const [k, n] of Object.entries(r[campo] || {})) somar(l[campo], k, n);
  l.erros.push(...r.erros);
  const m = montarEmpresas(estado.lidas.notas, estado.lidas.canceladas);
  estado.base = m.empresas;
  l.fora = m.fora;
  l.fornecedores = m.fornecedores;
  $("progresso").hidden = true;
  calcular();
  $("resultado").scrollIntoView({ behavior: "smooth", block: "start" });
}

async function arquivosDoDrop(dt) {
  const entradas = [...(dt.items || [])].map((i) => i.webkitGetAsEntry?.()).filter(Boolean);
  if (!entradas.length) return [...dt.files];
  const saida = [];
  const andar = async (e) => {
    if (e.isFile) saida.push(await new Promise((ok, falha) => e.file(ok, falha)));
    else if (e.isDirectory) {
      const leitor = e.createReader();
      for (;;) {
        const lote = await new Promise((ok, falha) => leitor.readEntries(ok, falha));
        if (!lote.length) break;
        for (const x of lote) await andar(x);
      }
    }
  };
  for (const e of entradas) await andar(e);
  return saida;
}

function textoDaLista() {
  const n2 = (v) => (v == null ? "" : v.toFixed(2).replace(".", ","));
  const n4 = (v) => (v == null ? "" : v.toFixed(4).replace(".", ","));
  const cab = "empresa;documento;anexo;indicacao;economia_no_semestre;credito_extra_no_semestre_min;credito_extra_no_semestre_max;vendas_a_confirmar;vendas_a_empresas_min;vendas_a_empresas_est;vendas_a_empresas_max;rbt12;origem_rbt12;compras;origem_compras;motivo";
  const linhas = estado.resultado.itens.map((l) => {
    const d = l.decisao;
    const info = infoDe(l.chave) || {};
    return [l.nome, info.documento || "", l.anexo, d ? ROTULO[d.indicacao] : "", n2(d?.economia_semestre), n2(d?.credito_minimo_semestre), n2(d?.credito_maximo_semestre), n2(l.vendas.desconhecidas), n4(d?.b2b_minima), n4(d?.b2b_estimada), n4(d?.b2b_maxima), n2(l.rbt12), l.rbt12_origem, n2(l.compras), l.compras_origem, l.motivo || ""]
      .map((x) => String(x).replace(/;/g, ","))
      .join(";");
  });
  return [cab, ...linhas].join("\n");
}

async function copiar(texto, botao) {
  const area = $("copia");
  try {
    await navigator.clipboard.writeText(texto);
    const antes = botao.textContent;
    botao.textContent = "Copiado";
    setTimeout(() => (botao.textContent = antes), 1800);
    area.hidden = true;
  } catch {
    // sem permissão de área de transferência: mostra o texto selecionado para copiar à mão
    area.value = texto;
    area.hidden = false;
    area.focus();
    area.select();
  }
}

let pendente = 0;
function recalcularDepois() {
  clearTimeout(pendente);
  pendente = setTimeout(() => {
    const ativo = document.activeElement?.id;
    calcular();
    if (ativo) $(ativo)?.focus();
  }, 0);
}

function ligar() {
  $("bt-arquivos").addEventListener("click", () => $("arquivos").click());
  $("bt-pasta").addEventListener("click", () => $("pasta").click());
  $("bt-csv-escolher").addEventListener("click", () => $("arquivos").click());
  for (const id of ["arquivos", "pasta"]) {
    $(id).addEventListener("change", (e) => {
      processar(e.target.files).catch((x) => erro(x.message));
      e.target.value = "";
    });
  }
  const zona = $("zona");
  for (const t of ["dragenter", "dragover"]) zona.addEventListener(t, () => zona.classList.add("sobre"));
  for (const t of ["dragleave", "drop"]) zona.addEventListener(t, () => zona.classList.remove("sobre"));
  document.addEventListener("dragover", (e) => e.preventDefault());
  document.addEventListener("drop", (e) => {
    e.preventDefault();
    arquivosDoDrop(e.dataTransfer)
      .then(processar)
      .catch((x) => erro(x.message));
  });

  $("bt-exemplo").addEventListener("click", () => {
    estado.modo = "exemplo";
    estado.ajustes.clear();
    calcular();
    $("resultado").scrollIntoView({ behavior: "smooth", block: "start" });
  });
  $("bt-limpar").addEventListener("click", () => {
    Object.assign(estado, { modo: "exemplo", lidas: { notas: [], canceladas: [] }, leitura: { arquivos: 0, desconhecidos: 0, nao_contam: {}, estruturas: {}, falhas: {}, ignorados: {}, erros: [], fora: null, fornecedores: 0 }, base: [], digitadas: [] });
    estado.ajustes.clear();
    estado.abertos.clear();
    $("copia").hidden = true;
    calcular();
  });
  $("bt-copiar").addEventListener("click", (e) => copiar(textoDaLista(), e.currentTarget));
  $("bt-copiar-modelo").addEventListener("click", (e) => copiar($("modelo").textContent, e.currentTarget));
  $("diag").addEventListener("toggle", () => {
    if ($("diag").open) $("diag-texto").textContent = diagnostico();
  });
  $("bt-copiar-diag").addEventListener("click", (e) => {
    const texto = diagnostico();
    $("diag-texto").textContent = texto;
    copiar(texto, e.currentTarget);
  });

  const abrir = (id, foco) => {
    $(id).hidden = false;
    $(id).scrollIntoView({ behavior: "smooth", block: "start" });
    if (foco) $(foco).focus({ preventScroll: true });
  };
  $("bt-digitar").addEventListener("click", () => abrir("digitar", "d-nome"));
  $("bt-csv").addEventListener("click", () => abrir("csv"));
  $("d-fechar").addEventListener("click", () => ($("digitar").hidden = true));

  $("form-digitar").addEventListener("submit", (e) => {
    e.preventDefault();
    const v = (id) => {
      const x = valorBR($(id).value);
      return Number.isFinite(x) ? x : null;
    };
    const emp = { chave: `dig${++seq}`, nome: $("d-nome").value.trim() || `Empresa ${seq}`, anexo: $("d-anexo").value, vendas_por_comprador: { empresas: v("d-empresas") ?? 0, sem_credito: v("d-pf") ?? 0, desconhecidas: v("d-desconhecidas") ?? 0 } };
    if (v("d-rbt12") != null) emp.rbt12 = v("d-rbt12");
    if (v("d-compras") != null) emp.compras = v("d-compras");
    if (estado.modo === "exemplo") {
      estado.modo = "carteira";
      estado.ajustes.clear();
    }
    estado.digitadas.push(emp);
    e.target.reset();
    calcular();
    $(`emp-${idDe(emp.chave)}`)?.scrollIntoView({ behavior: "smooth", block: "center" });
  });

  const lista = $("lista");
  lista.addEventListener("change", (e) => {
    const el = e.target;
    const k = el.dataset.k;
    if (!k) return;
    const a = estado.ajustes.get(k) || {};
    if (el.dataset.campo === "anexo") a.anexo = el.value;
    else {
      const x = valorBR(el.value.replace("%", ""));
      const maximo = el.dataset.campo === "parte" ? 100 : Infinity;
      a[el.dataset.campo] = el.value.trim() === "" ? "" : Number.isFinite(x) && x >= 0 && x <= maximo ? x : a[el.dataset.campo];
    }
    estado.ajustes.set(k, a);
    recalcularDepois();
  });
  lista.addEventListener("toggle", (e) => {
    const k = e.target.dataset?.k;
    if (k) e.target.open ? estado.abertos.add(k) : estado.abertos.delete(k);
  }, true);
  lista.addEventListener("click", (e) => {
    const k = e.target.dataset?.remover;
    if (!k) return;
    estado.digitadas = estado.digitadas.filter((x) => x.chave !== k);
    calcular();
  });

  if (CONTATO) {
    $("contato").href = CONTATO;
    $("contato").hidden = false;
  }
}

function prazo() {
  const j = chamar("janela");
  const dias = j.dias;
  $("prazo-dias").textContent = dias.toLocaleString("pt-BR");
  $("prazo-texto").textContent =
    j.situacao === "aberta"
      ? `${dias === 1 ? "dia" : "dias"} para a janela fechar (até ${dataBR(j.fecha)}). A opção vale de ${j.descricao}.`
      : `${dias === 1 ? "dia" : "dias"} para a janela abrir: de ${dataBR(j.abre)} a ${dataBR(j.fecha)}, para recolher IBS/CBS por fora de ${j.descricao}.`;
}

// Uma versão nova da página recarrega a aba: o que foi digitado volta. As notas
// lidas não entram nesta cópia (ficam só na memória da aba).
const CAMPOS = ["d-nome", "d-anexo", "d-empresas", "d-pf", "d-desconhecidas", "d-rbt12", "d-compras"];
function foto() {
  return {
    modo: estado.modo,
    digitadas: estado.digitadas,
    ajustes: [...estado.ajustes],
    abertos: [...estado.abertos],
    seq,
    arquivos: estado.leitura.arquivos > 0 || !!estado.leitura.perdidos,
    form: Object.fromEntries(CAMPOS.map((id) => [id, $(id).value])),
    digitar: !$("digitar").hidden,
  };
}
function restaurar(d) {
  if (!d || !d.modo) return;
  estado.modo = d.modo;
  estado.digitadas = Array.isArray(d.digitadas) ? d.digitadas : [];
  estado.ajustes = new Map(d.ajustes || []);
  estado.abertos = new Set(d.abertos || []);
  seq = d.seq | 0;
  estado.leitura.perdidos = !!d.arquivos;
  for (const [id, v] of Object.entries(d.form || {})) if ($(id) && typeof v === "string") $(id).value = v;
  $("digitar").hidden = !d.digitar;
}

async function iniciar(d) {
  ligar();
  restaurar(d);
  try {
    await carregarMotor();
    prazo();
    calcular();
  } catch (x) {
    $("prazo-texto").textContent = "";
    erro(`A calculadora não abriu: ${x.message}`);
  }
}

{
  const hot = window.claude?.hot;
  hot?.snapshot?.(foto);
  if (hot?.ready) hot.ready(iniciar);
  else iniciar(hot?.data ?? {});
}
