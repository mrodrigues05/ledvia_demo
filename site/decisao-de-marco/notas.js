// Leitura das notas no navegador: XML de NF-e, NFC-e e NFS-e (soltos ou em .zip)
// e o CSV do modelo. Aqui só se lê e se classifica a operação pelo CFOP; a conta
// tributária é toda do motor (decisao.wasm). Nada sai do computador.

const so = (s) => String(s ?? "").replace(/\D/g, "");
const alfa = (s) => String(s ?? "").replace(/[^0-9A-Za-z]/g, "").toUpperCase();
/** CPF ou CNPJ sem pontuação. Desde jul/2026 o CNPJ novo tem letras: apagá-las juntaria empresas
 *  diferentes. Mesma regra de `motor::util::doc_fiscal`. */
export const documento = (s) => {
  const d = alfa(s);
  if (/^\d*$/.test(d) || /^[0-9A-Z]{12}\d{2}$/.test(d)) return d;
  const n = so(d);
  return [0, 11, 14].includes(n.length) ? n : d;
};
/** Chave de acesso sem o prefixo do Id ("NFe…", "NFS…"); leva o CNPJ do emitente, então tem letras. */
const chaveDe = (s) => alfa(s).replace(/^[A-Z]+/, "");

/** Valor digitado ou de planilha: "1.234,56", "1234.56", "R$ 1.500", "(10,00)". */
export function valorBR(t) {
  let s = String(t ?? "").replace(/[R$\s\u00a0]/g, "");
  if (!s) return NaN;
  const neg = /^\(.*\)$/.test(s) || s.startsWith("-");
  s = s.replace(/[()-]/g, "");
  if (s.includes(",")) s = s.replace(/\./g, "").replace(",", ".");
  else if ((s.match(/\./g) || []).length > 1 || /^\d{1,3}\.\d{3}$/.test(s)) s = s.replace(/\./g, "");
  const v = Number(s);
  return Number.isFinite(v) ? (neg ? -v : v) : NaN;
}

/** "2026-11-05T10:00:00-03:00", "2026-11-05" ou "05/11/2026" → "2026-11-05". */
export function dataISO(t) {
  const s = String(t ?? "").trim();
  let m = /^(\d{4})-(\d{2})-(\d{2})/.exec(s);
  if (m) return `${m[1]}-${m[2]}-${m[3]}`;
  m = /^(\d{2})\/(\d{2})\/(\d{4})/.exec(s);
  if (m) return `${m[3]}-${m[2]}-${m[1]}`;
  return null;
}

function decodificar(bytes) {
  const cab = new TextDecoder("latin1").decode(bytes.subarray(0, 200));
  const enc = /encoding=["'](iso-8859-1|latin1|windows-1252)["']/i.test(cab) ? "windows-1252" : "utf-8";
  const t = new TextDecoder(enc).decode(bytes);
  return enc === "utf-8" && t.includes("\uFFFD") ? new TextDecoder("windows-1252").decode(bytes) : t;
}

// ---------- .zip (sem biblioteca: diretório central + DecompressionStream) ----------

async function inflarStream(dados) {
  const s = new Blob([dados]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  return new Uint8Array(await new Response(s).arrayBuffer());
}

// DEFLATE (RFC 1951) em JS puro, no desenho do tinf: para XML de 1 a 2 KB sai bem
// mais barato que montar um DecompressionStream por arquivo. Qualquer erro, ou um
// tamanho diferente do que o zip declara, cai no DecompressionStream.
const BASE_COMP = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const EXTRA_COMP = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const BASE_DIST = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const EXTRA_DIST = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const ORDEM_CL = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

function arvoreHuffman(comps, ini, n) {
  const contagem = new Uint16Array(16), simbolos = new Uint16Array(n), desloc = new Uint16Array(16);
  for (let i = 0; i < n; i++) contagem[comps[ini + i]]++;
  contagem[0] = 0;
  for (let i = 0, soma = 0; i < 16; i++) { desloc[i] = soma; soma += contagem[i]; }
  for (let i = 0; i < n; i++) if (comps[ini + i]) simbolos[desloc[comps[ini + i]]++] = i;
  return { contagem, simbolos };
}
const fixas = (() => {
  const c = new Uint8Array(288 + 30);
  c.fill(8, 0, 144); c.fill(9, 144, 256); c.fill(7, 256, 280); c.fill(8, 280, 288); c.fill(5, 288);
  return [arvoreHuffman(c, 0, 288), arvoreHuffman(c, 288, 30)];
})();

export function inflarJS(src, tamanho) {
  let pos = 0, tag = 0, nb = 0, o = 0;
  let out = new Uint8Array(tamanho > 0 ? tamanho : src.length * 4 + 64);
  const garantir = (n) => {
    if (o + n <= out.length) return;
    const maior = new Uint8Array(Math.max(out.length * 2, o + n));
    maior.set(out);
    out = maior;
  };
  const bits = (n) => {
    while (nb < n) {
      if (pos >= src.length) throw new Error("deflate truncado");
      tag |= src[pos++] << nb;
      nb += 8;
    }
    const v = tag & ((1 << n) - 1);
    tag >>>= n;
    nb -= n;
    return v;
  };
  const simbolo = (t) => {
    let base = 0, desl = 0;
    for (let len = 1; len < 16; len++) {
      desl = 2 * desl + bits(1);
      if (desl < t.contagem[len]) return t.simbolos[base + desl];
      base += t.contagem[len];
      desl -= t.contagem[len];
    }
    throw new Error("código inválido");
  };
  let fim = 0;
  while (!fim) {
    fim = bits(1);
    const tipo = bits(2);
    if (tipo === 0) {
      tag = 0; nb = 0;
      if (pos + 4 > src.length) throw new Error("deflate truncado");
      const len = src[pos] | (src[pos + 1] << 8);
      pos += 4;
      if (pos + len > src.length) throw new Error("deflate truncado");
      garantir(len);
      out.set(src.subarray(pos, pos + len), o);
      o += len; pos += len;
      continue;
    }
    let lt, dt;
    if (tipo === 1) [lt, dt] = fixas;
    else if (tipo === 2) {
      const hlit = bits(5) + 257, hdist = bits(5) + 1, hclen = bits(4) + 4;
      const cl = new Uint8Array(19);
      for (let i = 0; i < hclen; i++) cl[ORDEM_CL[i]] = bits(3);
      const tcl = arvoreHuffman(cl, 0, 19);
      const comps = new Uint8Array(hlit + hdist);
      for (let i = 0; i < hlit + hdist; ) {
        const sym = simbolo(tcl);
        if (sym < 16) comps[i++] = sym;
        else {
          let rep, v = 0;
          if (sym === 16) { if (!i) throw new Error("repetição inválida"); v = comps[i - 1]; rep = 3 + bits(2); }
          else if (sym === 17) rep = 3 + bits(3);
          else rep = 11 + bits(7);
          if (i + rep > hlit + hdist) throw new Error("repetição inválida");
          comps.fill(v, i, i + rep);
          i += rep;
        }
      }
      lt = arvoreHuffman(comps, 0, hlit);
      dt = arvoreHuffman(comps, hlit, hdist);
    } else throw new Error("bloco inválido");
    for (;;) {
      let sym = simbolo(lt);
      if (sym < 256) { garantir(1); out[o++] = sym; continue; }
      if (sym === 256) break;
      sym -= 257;
      if (sym >= 29) throw new Error("comprimento inválido");
      const len = BASE_COMP[sym] + bits(EXTRA_COMP[sym]);
      const ds = simbolo(dt);
      if (ds >= 30) throw new Error("distância inválida");
      const dist = BASE_DIST[ds] + bits(EXTRA_DIST[ds]);
      if (dist > o) throw new Error("distância inválida");
      garantir(len);
      for (let k = 0; k < len; k++, o++) out[o] = out[o - dist];
    }
  }
  return o === out.length ? out : out.subarray(0, o);
}

async function inflar(dados, tamanho = -1) {
  try {
    const r = inflarJS(dados, tamanho);
    if (tamanho < 0 || r.length === tamanho) return r;
  } catch {
    // cai no DecompressionStream
  }
  return inflarStream(dados);
}

/** Entradas de um .zip, ainda compactadas: { nome, metodo, tamanho, dados }. */
function abrirZip(buf) {
  const dv = new DataView(buf);
  const u8 = new Uint8Array(buf);
  let fim = -1;
  for (let i = buf.byteLength - 22; i >= Math.max(0, buf.byteLength - 65557); i--) {
    if (dv.getUint32(i, true) === 0x06054b50) { fim = i; break; }
  }
  if (fim < 0) throw new Error("zip inválido");
  const n = dv.getUint16(fim + 10, true);
  let p = dv.getUint32(fim + 16, true);
  if (p === 0xffffffff) throw new Error("zip64 não suportado: compacte em partes menores");
  const saida = [];
  const nomes = new TextDecoder();
  for (let k = 0; k < n && dv.getUint32(p, true) === 0x02014b50; k++) {
    const metodo = dv.getUint16(p + 10, true);
    const comp = dv.getUint32(p + 20, true);
    const tamanho = dv.getUint32(p + 24, true);
    const tn = dv.getUint16(p + 28, true), te = dv.getUint16(p + 30, true), tc = dv.getUint16(p + 32, true);
    const local = dv.getUint32(p + 42, true);
    const nome = nomes.decode(u8.subarray(p + 46, p + 46 + tn));
    p += 46 + tn + te + tc;
    if (nome.endsWith("/") || !/\.(xml|zip|csv|txt)$/i.test(nome)) continue;
    const ini = local + 30 + dv.getUint16(local + 26, true) + dv.getUint16(local + 28, true);
    saida.push({ nome, metodo, tamanho, dados: u8.subarray(ini, ini + comp) });
  }
  return saida;
}

// ---------- XML ----------
// Leitor próprio, pequeno: monta só elementos (nome local, atributos e texto). É
// bem mais rápido que o DOMParser e roda dentro de Web Workers, onde o DOMParser
// não existe. Prefixos de namespace são ignorados, como no getElementsByTagNameNS("*").

const ENTIDADES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };
const desentidade = (s) =>
  s.indexOf("&") < 0 ? s : s.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (m, e) => (e[0] === "#" ? String.fromCodePoint(e[1] === "x" || e[1] === "X" ? parseInt(e.slice(2), 16) : Number(e.slice(1))) : ENTIDADES[e] ?? m));

export function arvoreXML(xml) {
  const raiz = { n: "#doc", a: "", k: [], t: "" };
  const pilha = [raiz];
  const L = xml.length;
  let i = 0;
  while (i < L) {
    const lt = xml.indexOf("<", i);
    if (lt < 0) break;
    const topo = pilha[pilha.length - 1];
    if (lt > i) topo.t += xml.slice(i, lt);
    const c = xml.charCodeAt(lt + 1);
    if (c === 63) { // <? ... ?>
      const f = xml.indexOf("?>", lt);
      if (f < 0) throw new Error("xml incompleto");
      i = f + 2;
    } else if (c === 33) { // <!-- -->, <![CDATA[ ]]>, <!DOCTYPE>
      if (xml.startsWith("<!--", lt)) {
        const f = xml.indexOf("-->", lt);
        if (f < 0) throw new Error("xml incompleto");
        i = f + 3;
      } else if (xml.startsWith("<![CDATA[", lt)) {
        const f = xml.indexOf("]]>", lt);
        if (f < 0) throw new Error("xml incompleto");
        topo.t += xml.slice(lt + 9, f).replace(/&/g, "&amp;");
        i = f + 3;
      } else {
        const f = xml.indexOf(">", lt);
        if (f < 0) throw new Error("xml incompleto");
        i = f + 1;
      }
    } else if (c === 47) { // </fim>
      const f = xml.indexOf(">", lt);
      if (f < 0 || pilha.length < 2) throw new Error("xml malformado");
      pilha.pop();
      i = f + 1;
    } else {
      let j = lt + 1, q = 0;
      for (; j < L; j++) {
        const ch = xml.charCodeAt(j);
        if (q) { if (ch === q) q = 0; }
        else if (ch === 34 || ch === 39) q = ch;
        else if (ch === 62) break;
      }
      if (j >= L) throw new Error("xml incompleto");
      const auto = xml.charCodeAt(j - 1) === 47;
      const corpo = xml.slice(lt + 1, auto ? j - 1 : j);
      let fn = 0;
      while (fn < corpo.length && corpo.charCodeAt(fn) > 32) fn++;
      let nome = corpo.slice(0, fn);
      const dp = nome.indexOf(":");
      if (dp >= 0) nome = nome.slice(dp + 1);
      if (!nome) throw new Error("xml malformado");
      const no = { n: nome, a: corpo.slice(fn), k: [], t: "" };
      topo.k.push(no);
      if (!auto) pilha.push(no);
      i = j + 1;
    }
  }
  if (pilha.length !== 1 || !raiz.k.length) throw new Error("xml incompleto");
  return raiz;
}

function todos(no, nome, saida = []) {
  if (no) for (const f of no.k) { if (f.n === nome) saida.push(f); todos(f, nome, saida); }
  return saida;
}
function primeiro(no, nome) {
  for (const f of no.k) {
    if (f.n === nome) return f;
    const r = primeiro(f, nome);
    if (r) return r;
  }
  return null;
}
const um = (no, ...ns) => {
  if (!no) return null;
  for (const n of ns) {
    const e = primeiro(no, n);
    if (e) return e;
  }
  return null;
};
const texto = (no) => (no.k.length ? no.t + no.k.map(texto).join("") : no.t);
const txt = (no, ...ns) => {
  const e = um(no, ...ns);
  return e ? desentidade(texto(e)).trim() : "";
};
const atributo = (no, nome) => {
  const m = no && new RegExp(`(?:^|\\s)${nome}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`).exec(no.a);
  return m ? desentidade(m[1] ?? m[2]) : "";
};
const num = (t) => Number(t) || 0;
/** Valor de NFS-e: decimal do XML ("1500.00") ou, em leiaute municipal, "1.500,00". */
const numNFSe = (t) => {
  const s = String(t ?? "").trim();
  const v = /^-?\d+(\.\d+)?$/.test(s) ? Number(s) : valorBR(s);
  return Number.isFinite(v) ? v : 0;
};
/** Filho direto (não neto): campos com o mesmo nome em outro nível não confundem. */
const filho = (no, ...ns) => (no ? no.k.find((f) => ns.includes(f.n)) || null : null);
const txtFilho = (no, ...ns) => {
  const e = filho(no, ...ns);
  return e ? desentidade(texto(e)).trim() : "";
};
/** Número de nota sem zeros à esquerda: "000123" e "123" são a mesma nota. */
const numeroNota = (t) => so(t).replace(/^0+(?=\d)/, "");
/** O primeiro documento preenchido: há leiaute com <Cpf>123</Cpf><Cnpj></Cnpj>. */
const docDe = (el, ...docs) => {
  for (const d of docs) {
    const v = documento(txt(el, d));
    if (v) return v;
  }
  return "";
};
const parte = (el, ...docs) => ({ doc: docDe(el, ...docs), nome: txt(el, "xNome", "RazaoSocial", "NomeRazaoSocial") });

function lerNFe(doc, inf) {
  const ide = um(inf, "ide");
  const dest = um(inf, "dest");
  const chave = chaveDe(atributo(inf, "Id"));
  const prot = todos(doc, "infProt").find((p) => !chave || chaveDe(txt(p, "chNFe")) === chave);
  const itens = todos(inf, "det").map((det) => {
    const p = um(det, "prod");
    const v = (k) => num(txt(p, k));
    return { cfop: so(txt(p, "CFOP")), valor: v("vProd") - v("vDesc") + v("vFrete") + v("vSeg") + v("vOutro"), compoe: txt(p, "indTot") !== "0" };
  });
  // a Sefaz recusa nota cujos itens não somam o total (rejeição 564): diferença aqui é erro de
  // leitura. Item com indTot=0 (serviço da NF-e conjugada, por exemplo) fica fora do total de
  // produtos e fora desta soma, mas continua contando como venda pelo CFOP.
  const tot = um(inf, "ICMSTot");
  const t = (k) => num(txt(tot, k));
  const soma = itens.reduce((s, i) => s + (i.compoe ? i.valor : 0), 0);
  const confere = tot ? Math.abs(soma - (t("vProd") - t("vDesc") + t("vFrete") + t("vSeg") + t("vOutro"))) < 0.015 : null;
  return {
    tipo: txt(ide, "mod") === "65" ? "nfce" : "nfe",
    chave: chave ? "nfe:" + chave : null,
    data: dataISO(txt(ide, "dhEmi", "dEmi")),
    homologacao: txt(ide, "tpAmb") === "2",
    cStat: prot ? txt(prot, "cStat") : "",
    emit: parte(um(inf, "emit"), "CNPJ", "CPF"),
    dest: dest ? parte(dest, "CNPJ", "CPF") : { doc: "", nome: "" },
    itens,
    confere,
  };
}

const DOCS = ["CNPJ", "Cnpj", "CPF", "Cpf"];

/**
 * NFS-e emitida (padrão nacional ou ABRASF 1.0 e 2.x). Pedido sem a nota (DPS ou RPS
 * soltos) não é nota: devolve null. As chaves das notas que esta substitui vão para
 * `canceladas` (a substituída sai da conta, a substituta fica).
 */
function lerNFSe(el, canceladas) {
  const inf = um(el, "infNFSe", "InfNfse");
  if (!inf || !inf.k.length) return null; // vazio: pedido de consulta pela chave, não é a nota
  // o CNPJ do prestador fica em lugares diferentes conforme a versão: o primeiro que tiver
  const cands = ["prest", "PrestadorServico", "Prestador", "IdentificacaoPrestador", "emit"].map((n) => um(el, n)).filter(Boolean);
  const p = { doc: "", nome: "" };
  for (const c of cands) {
    if (!p.doc) p.doc = docDe(c, ...DOCS);
    if (!p.nome) p.nome = txt(c, "xNome", "RazaoSocial", "NomeRazaoSocial");
  }
  const toma = um(el, "toma", "TomadorServico", "Tomador", "IdentificacaoTomador");
  const id = chaveDe(atributo(um(el, "infNFSe"), "Id"));
  const numero = numeroNota(txtFilho(inf, "nNFSe", "Numero"));
  const substitui = chaveDe(txt(el, "chSubstda"));
  if (substitui) canceladas.push("nfse:" + substitui);
  const substituida = numeroNota(txtFilho(inf, "NfseSubstituida"));
  if (p.doc && substituida && substituida !== "0") canceladas.push(`nfse:${p.doc}:${substituida}`);
  return {
    tipo: "nfse",
    leiaute: inf.n === "infNFSe" ? "nacional" : "abrasf",
    chave: id ? "nfse:" + id : p.doc && numero ? `nfse:${p.doc}:${numero}` : null,
    data: dataISO(txtFilho(inf, "DataEmissao") || txt(el, "dhEmi", "DataEmissao", "dCompet", "Competencia")),
    // DescricaoCancelamento preenchida: o jeito do provedor Centi marcar a cancelada
    cancelada: !!um(el, "NfseCancelamento", "CancelamentoNfse") || !!txtFilho(inf, "DescricaoCancelamento"),
    substituida: !!um(el, "NfseSubstituicao"),
    homologacao: txt(el, "tpAmb") === "2",
    emit: p,
    dest: toma ? parte(toma, ...DOCS) : { doc: "", nome: "" },
    // sem o campo do valor do serviço a nota não entra como venda de R$ 0: fica de fora, com aviso
    valor: um(el, "vServ", "ValorServicos") ? numNFSe(txt(el, "vServ", "ValorServicos")) - numNFSe(txt(el, "vDescIncond", "DescontoIncondicionado")) : null,
  };
}

/** Chave nacional (50 dígitos) quando a prefeitura informa: a mesma nota baixada no portal nacional não conta duas vezes. */
const chaveMunicipal = (nacional, doc, numero) => (chaveDe(nacional).length === 50 ? "nfse:" + chaveDe(nacional) : doc && numero ? `nfse:${doc}:${numero}` : null);

/** NFS-e de São Paulo (e leiautes parecidos, como Bauru): NFe com ChaveNFe. */
function lerNFSeSP(nf) {
  const emit = { doc: docDe(um(nf, "CPFCNPJPrestador"), ...DOCS), nome: txt(nf, "RazaoSocialPrestador") };
  const status = txt(nf, "StatusNFe");
  return {
    tipo: "nfse",
    leiaute: "sp",
    chave: chaveMunicipal(txt(nf, "ChaveNotaNacional"), emit.doc, numeroNota(txt(nf, "NumeroNFe"))),
    data: dataISO(txt(nf, "DataEmissaoNFe", "DataEmissao")),
    cancelada: /^c/i.test(status),
    homologacao: false,
    emit,
    dest: { doc: docDe(um(nf, "CPFCNPJTomador"), ...DOCS), nome: txt(nf, "RazaoSocialTomador") },
    valor: um(nf, "ValorServicos") ? numNFSe(txt(nf, "ValorServicos")) : null,
  };
}

/** NFS-e do leiaute IPM (várias cidades do Sul): nfse > nf, prestador, tomador. */
function lerNFSeIPM(r) {
  const nf = filho(r, "nf");
  const prest = filho(r, "prestador"), toma = filho(r, "tomador");
  const emit = { doc: documento(txtFilho(prest, "cpfcnpj")), nome: txtFilho(prest, "nome_razao_social") };
  const situacao = txtFilho(nf, "situacao_descricao_nfse");
  return {
    tipo: "nfse",
    leiaute: "ipm",
    chave: chaveMunicipal(txtFilho(nf, "chave_acesso_nfse_nacional"), emit.doc, numeroNota(txtFilho(nf, "numero_nfse"))),
    data: dataISO(txtFilho(nf, "data_nfse")),
    cancelada: /cancel|substitu/i.test(situacao) || (!situacao && !["", "1"].includes(txtFilho(nf, "situacao_codigo_nfse"))),
    homologacao: false,
    emit,
    dest: { doc: documento(txtFilho(toma, "cpfcnpj")), nome: txtFilho(toma, "nome_razao_social") },
    valor: filho(nf, "valor_total") ? numNFSe(txtFilho(nf, "valor_total")) - numNFSe(txtFilho(nf, "valor_desconto")) : null,
  };
}

/** Texto que é outro XML escapado (resposta SOAP de prefeitura, como a da Nota Carioca). */
function xmlsDentro(no, saida = []) {
  for (const f of no.k) {
    const t = f.k.length ? "" : desentidade(f.t).trim();
    if (t.startsWith("<") && t.length > 40) saida.push(t);
    else xmlsDentro(f, saida);
  }
  return saida;
}

/**
 * A forma de um XML não reconhecido, para o diagnóstico: só nomes de elementos (até o 4º
 * nível) e o namespace da raiz. Não leva texto, atributo nem valor de campo.
 */
export function estruturaXML(doc) {
  const raiz = doc.k[0];
  if (!raiz) return "XML vazio";
  // o namespace que diz qual é o documento: o padrão, senão o primeiro que não é do XML Schema
  const nss = [...raiz.a.matchAll(/\bxmlns(:[\w.-]+)?\s*=\s*["']([^"']{1,120})["']/g)];
  const ns = (nss.find((m) => !m[1]) || nss.find((m) => !/w3\.org\/2001\/XMLSchema/.test(m[2])) || [])[2];
  const niveis = [];
  let nivel = [raiz];
  for (let d = 0; d < 4 && nivel.length; d++) {
    const nomes = [...new Set(nivel.map((n) => n.n))];
    niveis.push(nomes.slice(0, 8).join(", ") + (nomes.length > 8 ? ", …" : ""));
    nivel = nivel.flatMap((n) => n.k).slice(0, 400);
  }
  return (ns ? `{${ns}} ` : "") + niveis.join(" › ");
}

/**
 * Um arquivo XML: notas, chaves canceladas, um documento que não entra na conta
 * (`naoConta`: CT-e, pedido de nota sem a nota, leiaute municipal não lido) ou nada
 * reconhecido.
 */
export function lerXML(xml, dentro = false) {
  let doc;
  try {
    doc = arvoreXML(xml);
  } catch {
    return { erro: true, estrutura: "XML que não abre (incompleto ou malformado)" };
  }
  const notas = [];
  const canceladas = [];
  // só a NF-e com ide: o CT-e também tem infNFe, com a chave das notas que transporta
  for (const inf of todos(doc, "infNFe")) if (filho(inf, "ide")) notas.push(lerNFe(doc, inf));
  if (!notas.length) {
    // cancelamento (110111) e cancelamento por substituição da NFC-e (110112)
    for (const ev of todos(doc, "infEvento")) if (["110111", "110112"].includes(txt(ev, "tpEvento"))) canceladas.push("nfe:" + chaveDe(txt(ev, "chNFe")));
    for (const c of todos(doc, "infCanc")) canceladas.push("nfe:" + chaveDe(txt(c, "chNFe")));
    // NFS-e nacional: cancelamento (101101) e cancelamento por substituição (105102)
    if (um(doc, "e101101", "e105102") && txt(doc, "chNFSe")) canceladas.push("nfse:" + chaveDe(txt(doc, "chNFSe")));
    // outro evento (carta de correção, ciência): reconhecido, sem efeito na conta
    if (!canceladas.length && (todos(doc, "infEvento").length || todos(doc, "infPedReg").length)) return { notas, canceladas };
    if (!canceladas.length) {
      const comps = [...todos(doc, "CompNfse"), ...todos(doc, "ComplNfse")];
      const blocos = comps.length ? comps : [...todos(doc, "Nfse"), ...todos(doc, "NFSe")].filter((e) => um(e, "InfNfse", "infNFSe"));
      for (const el of blocos.length ? blocos : [doc]) {
        const n = lerNFSe(el, canceladas);
        if (n) notas.push(n);
      }
      if (!notas.length) for (const nf of todos(doc, "NFe")) if (filho(nf, "ChaveNFe")) notas.push(lerNFSeSP(nf));
      if (!notas.length) for (const r of todos(doc, "nfse")) if (filho(filho(r, "nf"), "numero_nfse")) notas.push(lerNFSeIPM(r));
    }
  }
  if (notas.length || canceladas.length) return { notas, canceladas };
  if (!dentro) {
    const juntos = { notas: [], canceladas: [] };
    for (const x of xmlsDentro(doc)) {
      const r = lerXML(x, true);
      if (r.notas) { juntos.notas.push(...r.notas); juntos.canceladas.push(...r.canceladas); }
      if (r.naoConta) return r;
    }
    if (juntos.notas.length || juntos.canceladas.length) return juntos;
  }
  if (um(doc, "infCte")) return { naoConta: "cte" };
  if (um(doc, "infMDFe")) return { naoConta: "mdfe" };
  if (um(doc, "infDPS", "InfDeclaracaoPrestacaoServico", "InfRps", "RPS", "Rps")) return { naoConta: "pedido" };
  if (um(doc, "Nota") && um(doc, "NumeroNota")) return { naoConta: "nfse_dsf" };
  return { desconhecido: true, estrutura: estruturaXML(doc) };
}

// ---------- CSV do modelo ----------

export function lerCSV(texto) {
  const linhas = texto.split(/\r?\n/).filter((l) => l.trim());
  if (!linhas.length) return { notas: [] };
  const cab = linhas[0];
  const sep = [";", "\t", ","].map((d) => [d, cab.split(d).length]).sort((a, b) => b[1] - a[1])[0][0];
  const nomes = cab.split(sep).map((c) => c.trim().toLowerCase());
  const col = (n) => nomes.indexOf(n);
  const i = { cnpj: col("cnpj_empresa"), empresa: col("nome_empresa"), tipo: col("tipo"), data: col("data"), doc: col("documento"), nome: col("nome"), valor: col("valor") };
  if (i.tipo < 0 || i.valor < 0 || (i.cnpj < 0 && i.empresa < 0)) throw new Error("o CSV precisa das colunas do modelo (cnpj_empresa ou nome_empresa, tipo e valor)");
  const notas = [];
  for (const l of linhas.slice(1)) {
    const c = l.split(sep).map((x) => x.trim().replace(/^"|"$/g, ""));
    const valor = valorBR(c[i.valor]);
    const tipo = (c[i.tipo] || "").toLowerCase();
    if (!Number.isFinite(valor) || !["venda", "compra"].includes(tipo)) continue;
    const empresa = { doc: documento(c[i.cnpj]), nome: c[i.empresa] || "" };
    const outro = { doc: documento(c[i.doc]), nome: c[i.nome] || "" };
    notas.push({ tipo: "linha", operacao: tipo, data: dataISO(c[i.data]), empresa, outro, valor });
  }
  return { notas };
}

// ---------- arquivos ----------

/** Um arquivo já descompactado: notas e canceladas, ou não reconhecido. */
function lerConteudo(nome, bytes) {
  const ext = nome.split(".").pop().toLowerCase();
  const t = decodificar(bytes);
  if (ext === "xml" || t.trimStart().startsWith("<")) return lerXML(t);
  const cab = t.slice(0, t.indexOf("\n") >>> 0).toLowerCase();
  if (ext === "csv" || (cab.includes("tipo") && cab.includes("valor"))) return lerCSV(t);
  return { desconhecido: true, estrutura: `arquivo .${/^[a-z0-9]{1,8}$/.test(ext) ? ext : "?"}` };
}

/**
 * Lê um lote de entradas ({ nome, arquivo } ou { nome, metodo, dados }), com várias
 * descompactações ao mesmo tempo. Roda no worker (leitor.js) ou, se não houver
 * worker, na própria página.
 */
export async function lerLote(itens, aoAvancar = () => {}) {
  const r = { notas: [], canceladas: [], arquivos: 0, desconhecidos: 0, nao_contam: {}, estruturas: {}, falhas: {}, erros: [] };
  let i = 0, feitos = 0;
  const trabalhar = async () => {
    while (i < itens.length) {
      const it = itens[i++];
      try {
        const bytes = it.arquivo ? new Uint8Array(await it.arquivo.arrayBuffer()) : it.metodo === 0 ? it.dados : it.metodo === 8 ? await inflar(it.dados, it.tamanho) : null;
        if (!bytes) throw new Error("compressão não suportada");
        r.arquivos++;
        const lido = lerConteudo(it.nome, bytes);
        if (lido.erro || lido.desconhecido) {
          r.desconhecidos++;
          const e = lido.estrutura || "não reconhecido";
          r.estruturas[e] = (r.estruturas[e] || 0) + 1;
        } else if (lido.naoConta) r.nao_contam[lido.naoConta] = (r.nao_contam[lido.naoConta] || 0) + 1;
        else {
          for (const n of lido.notas) r.notas.push(n);
          for (const c of lido.canceladas || []) r.canceladas.push(c);
        }
      } catch (e) {
        r.erros.push(`${it.nome}: ${e.message}`);
        r.falhas[e.message] = (r.falhas[e.message] || 0) + 1; // para o diagnóstico: sem o nome do arquivo
      }
      if (++feitos % 250 === 0) aoAvancar(feitos);
    }
  };
  await Promise.all(Array.from({ length: Math.min(24, itens.length) }, trabalhar));
  aoAvancar(feitos);
  return r;
}

/** Abre os .zip (também os de dentro) e devolve a lista plana de entradas a ler. */
async function expandir(arquivos, erros, ignorados = {}, falhas = {}) {
  const saida = [];
  const fila = [...arquivos].map((a) => (a instanceof Blob ? { nome: a.name, arquivo: a } : a));
  while (fila.length) {
    const a = fila.shift();
    if (!/\.zip$/i.test(a.nome)) {
      if (/\.(xml|csv|txt)$/i.test(a.nome)) saida.push(a);
      else if (!a.nome.endsWith("/")) {
        // PDF, imagem, planilha dentro do .zip: não é lido; o diagnóstico conta pela extensão
        const ext = ((/\.([a-z0-9]{1,8})$/i.exec(a.nome) || [])[1] || "sem extensão").toLowerCase();
        ignorados[ext] = (ignorados[ext] || 0) + 1;
      }
      continue;
    }
    try {
      const buf = a.arquivo ? await a.arquivo.arrayBuffer() : a.metodo === 0 ? a.dados.slice().buffer : (await inflar(a.dados, a.tamanho)).slice().buffer;
      for (const e of abrirZip(buf)) {
        const it = { nome: e.nome, metodo: e.metodo, tamanho: e.tamanho, dados: e.dados.slice() };
        (/\.zip$/i.test(e.nome) ? fila : saida).push(it);
      }
    } catch (e) {
      erros.push(`${a.nome}: ${e.message}`);
      falhas[`.zip que não abriu (${e.message})`] = (falhas[`.zip que não abriu (${e.message})`] || 0) + 1;
    }
  }
  return saida;
}

function juntar(r, x) {
  for (const n of x.notas) r.notas.push(n);
  for (const c of x.canceladas) r.canceladas.push(c);
  r.arquivos += x.arquivos;
  r.desconhecidos += x.desconhecidos;
  for (const [k, n] of Object.entries(x.nao_contam || {})) r.nao_contam[k] = (r.nao_contam[k] || 0) + n;
  for (const [k, n] of Object.entries(x.estruturas || {})) r.estruturas[k] = (r.estruturas[k] || 0) + n;
  for (const [k, n] of Object.entries(x.falhas || {})) r.falhas[k] = (r.falhas[k] || 0) + n;
  r.erros.push(...x.erros);
}

/** Vários workers, cada um pega o próximo pedaço da fila. */
function lerEmWorkers(itens, aoAvancar) {
  const n = Math.max(1, Math.min(8, (navigator.hardwareConcurrency || 4) - 1, Math.ceil(itens.length / 1000)));
  const pedacos = [];
  for (let i = 0; i < itens.length; i += 500) pedacos.push(itens.slice(i, i + 500));
  const r = { notas: [], canceladas: [], arquivos: 0, desconhecidos: 0, nao_contam: {}, estruturas: {}, falhas: {}, erros: [] };
  const feitos = new Map();
  let proximo = 0, concluidos = 0;
  return new Promise((ok, falha) => {
    const workers = [];
    const encerrar = () => workers.forEach((w) => w.terminate());
    const dar = (w) => {
      if (proximo >= pedacos.length) return;
      const id = proximo++;
      // cópia, não transferência: se um worker falhar, a página relê tudo com os mesmos bytes
      w.postMessage({ id, itens: pedacos[id] });
    };
    for (let k = 0; k < n; k++) {
      const w = new Worker(new URL("./leitor.js", import.meta.url), { type: "module" });
      workers.push(w);
      w.onerror = (e) => { encerrar(); falha(new Error(e.message || "o leitor parou")); };
      w.onmessage = ({ data }) => {
        feitos.set(data.id, data.feitos ?? pedacos[data.id].length);
        aoAvancar([...feitos.values()].reduce((a, b) => a + b, 0), itens.length);
        if (!data.r) return;
        juntar(r, data.r);
        if (++concluidos === pedacos.length) { encerrar(); ok(r); } else dar(w);
      };
      dar(w);
    }
  });
}

/** Lê arquivos soltos, pastas e .zip; devolve notas, canceladas e contagens. */
export async function lerArquivos(arquivos, aoAvancar = () => {}) {
  const erros = [], ignorados = {}, falhas = {};
  const itens = await expandir(arquivos, erros, ignorados, falhas);
  let r;
  if (itens.length > 300 && typeof Worker !== "undefined") {
    try {
      r = await lerEmWorkers(itens, aoAvancar);
    } catch {
      r = null; // sem worker (ou o worker não abriu): lê na própria página
    }
  }
  if (!r) r = await lerLote(itens, (feitos) => aoAvancar(feitos, itens.length));
  r.erros.unshift(...erros);
  r.ignorados = ignorados;
  for (const [k, n] of Object.entries(falhas)) r.falhas[k] = (r.falhas[k] || 0) + n;
  return r;
}

// ---------- operações: quem vendeu a quem ----------

/**
 * O que o CFOP diz da operação, do ponto de vista de quem emitiu a nota. A mesma regra do
 * motor (motor/src/fiscal.rs). Transferência entre filiais (x.151 a x.156) está no grupo
 * x.1xx, mas não é venda nem compra.
 */
export function operacao(cfop) {
  if (!/^[1-35-7]\d{3}$/.test(cfop)) return "outro";
  const saida = cfop[0] > "4", n = Number(cfop.slice(1));
  const em = (...l) => l.includes(n), de = (a, b) => n >= a && n <= b;
  if (de(151, 156)) return "outro";
  if (de(200, 299) || em(410, 411, 503) || de(660, 662) || (saida ? em(412, 413) : em(504))) return "devolucao";
  if (de(100, 199) || em(401, 403, 501)) return saida ? "venda" : "compra";
  if (saida) return em(402, 405, 502, 667, 933) || de(651, 656) ? "venda" : "outro";
  return em(406, 407) || de(651, 653) ? "compra" : "outro";
}

/** Venda do que a própria empresa produziu (Anexo II). */
const producao = (cfop) => [101, 103, 105, 107, 109, 111, 113, 116, 118, 122, 401, 402, 501, 651, 652, 653].includes(Number(cfop.slice(1)));

/**
 * Monta as empresas (quem emitiu venda) com as notas de venda e de compra de cada
 * uma, juntando as notas do mesmo comprador no mesmo mês. Devolve também as
 * contagens do que ficou de fora.
 */
export function montarEmpresas(notas, canceladas) {
  const canc = new Set(canceladas);
  const vistas = new Set();
  const fora = { canceladas: 0, substituidas: 0, homologacao: 0, nao_autorizadas: 0, sem_valor: 0, repetidas: 0, sem_venda: 0, de_terceiros: 0 };
  const validas = [];
  for (const n of notas) {
    if (n.chave && vistas.has(n.chave)) { fora.repetidas++; continue; }
    if (n.chave) vistas.add(n.chave);
    if (n.substituida) fora.substituidas++;
    else if (n.cancelada || (n.chave && canc.has(n.chave))) fora.canceladas++;
    else if (n.homologacao) fora.homologacao++;
    else if (n.cStat && !["100", "150"].includes(n.cStat)) fora.nao_autorizadas++;
    else if (n.tipo === "nfse" && n.valor === null) fora.sem_valor++;
    else validas.push(n);
  }

  const empresas = new Map();
  const empresa = (p, tipo) => {
    const k = p.doc || "nome:" + p.nome.toLowerCase();
    let e = empresas.get(k);
    if (!e) empresas.set(k, (e = { chave: k, documento: p.doc, nome: p.nome || p.doc, tipos: new Set(), destinos: new Set(), producao: 0, venda_total: 0, notas_venda: 0, notas_compra: 0, vendas: new Map(), compras: new Map() }));
    if (!e.nome && p.nome) e.nome = p.nome;
    e.tipos.add(tipo);
    return e;
  };
  const chaveEmpresa = (p) => (p.doc ? p.doc : "nome:" + p.nome.toLowerCase());
  for (const n of validas) {
    if (n.tipo === "linha") empresa(n.empresa, "csv");
    else if (n.tipo === "nfse") { if (n.emit.doc) empresa(n.emit, "nfse").destinos.add(n.dest.doc || "?"); }
    else if (n.emit.doc && n.itens.some((i) => "567".includes(i.cfop[0]) && operacao(i.cfop) === "venda")) empresa(n.emit, n.tipo).destinos.add(n.dest.doc || "?");
  }
  // A pasta de um cliente traz também as notas que ele recebeu. Quem só vendeu a
  // empresas da lista é fornecedor: sai da lista e a nota conta como compra do
  // cliente. Dois emitentes que só vendem um ao outro ficam (não há como saber).
  const candidatos = new Set(
    [...empresas.values()].filter((e) => !e.tipos.has("csv") && e.destinos.size && [...e.destinos].every((d) => d !== e.chave && empresas.has(d))).map((e) => e.chave),
  );
  let fornecedores = 0;
  for (const k of candidatos) {
    if ([...empresas.get(k).destinos].some((d) => !candidatos.has(d))) {
      empresas.delete(k);
      fornecedores++;
    }
  }

  const somar = (mapa, data, outro, valor) => {
    const mes = data ? data.slice(0, 7) : "";
    const k = `${mes}|${outro.doc}|${outro.doc ? "" : outro.nome}`;
    const x = mapa.get(k);
    if (x) x.valor += valor;
    else mapa.set(k, { data: mes ? mes + "-01" : null, documento: outro.doc || null, nome: outro.nome || null, valor });
  };
  for (const n of validas) {
    // cada operação da nota: [vendedor, comprador, sinal, valor]
    let ops = [];
    if (n.tipo === "linha") {
      const e = empresas.get(chaveEmpresa(n.empresa));
      if (n.operacao === "venda") { e.notas_venda++; somar(e.vendas, n.data, n.outro, n.valor); }
      else { e.notas_compra++; somar(e.compras, n.data, n.outro, n.valor); }
      continue;
    }
    if (n.tipo === "nfse") ops = [[n.emit, n.dest, 1, n.valor]];
    else {
      const dest = n.dest.doc || n.dest.nome ? n.dest : n.tipo === "nfce" ? { doc: "", nome: "Consumidor final (NFC-e)" } : n.dest;
      const grupos = new Map();
      for (const i of n.itens) {
        const op = operacao(i.cfop);
        const saida = "567".includes(i.cfop[0]);
        let par = null;
        if (op === "venda" && saida) par = ["v", n.emit, dest, 1];
        else if (op === "devolucao" && saida) par = ["dc", dest, n.emit, -1];
        else if (op === "compra" && !saida) par = ["c", dest, n.emit, 1];
        else if (op === "devolucao" && !saida) par = ["dv", n.emit, dest, -1];
        if (!par) continue;
        const g = grupos.get(par[0]);
        if (g) g[3] += i.valor;
        else grupos.set(par[0], [par[1], par[2], par[3], i.valor]);
        if (op === "venda" && saida && producao(i.cfop)) {
          const e = empresas.get(chaveEmpresa(n.emit));
          if (e) e.producao += i.valor;
        }
      }
      ops = [...grupos.values()];
      if (!ops.length) { fora.sem_venda++; continue; }
    }
    let usou = false;
    for (const [vend, comp, sinal, valor] of ops) {
      const ev = vend.doc ? empresas.get(vend.doc) : null;
      const ec = comp.doc ? empresas.get(comp.doc) : null;
      if (ev) {
        somar(ev.vendas, n.data, comp, sinal * valor);
        if (sinal > 0) { ev.notas_venda++; ev.venda_total += valor; }
        usou = true;
      }
      if (ec) {
        somar(ec.compras, n.data, vend, sinal * valor);
        if (sinal > 0) ec.notas_compra++;
        usou = true;
      }
    }
    if (!usou) fora.de_terceiros++;
  }

  const lista = [...empresas.values()].map((e) => ({
    chave: e.chave,
    documento: e.documento,
    nome: e.nome,
    anexo_sugerido: e.tipos.has("nfse") && e.tipos.size === 1 ? "III" : e.venda_total > 0 && e.producao / e.venda_total > 0.5 ? "II" : "I",
    tipos: [...e.tipos],
    notas_venda: e.notas_venda,
    notas_compra: e.notas_compra,
    vendas: [...e.vendas.values()].map((x) => ({ ...x, valor: Math.round(x.valor * 100) / 100 })),
    notas_compra_lista: [...e.compras.values()].map((x) => ({ ...x, valor: Math.round(x.valor * 100) / 100 })),
  }));
  return { empresas: lista, fora, fornecedores };
}
