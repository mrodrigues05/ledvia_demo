// A planilha fictícia da jornada: três meses do livro caixa de uma padaria, bagunçada como as de verdade.
// Tudo em centavos inteiros. A soma daqui é a "conta por fora" que a jornada compara com as telas.
const zlib = require("node:zlib");

/** conta como o cliente escreve | grupo certo | histórico | dia | centavos nos três meses (o último é o mês a fechar) */
const CONTAS = [
  ["Vendas balcão", "receita", "Vendas da 1a quinzena", 15, [2184530, 2231275, 2298740]],
  ["Vendas balcão", "receita", "Vendas da 2a quinzena", 28, [2310980, 2275415, 2407365]],
  ["Vendas ifood", "receita", "Repasse iFood semana 2", 12, [412390, 438815, 467250]],
  ["Vendas ifood", "receita", "Repasse iFood semana 4", 26, [398745, 421060, 455980]],
  ["Encomendas festa", "receita", "Bolos e salgados por encomenda", 20, [325000, 298000, 361000]],
  ["DAS simples", "deducao", "DAS do mes anterior", 20, [318422, 321907, 330518]],
  ["farinha e insumos", "custo", "Moinho Sao Bento", 5, [689050, 702315, 718890]],
  ["farinha e insumos", "custo", "Laticinios Serra Azul", 17, [354120, 361745, 372930]],
  ["Farinha e Insumos ", "custo", "Ovos Granja Bela", 23, [128900, 131250, 134875]],
  ["embalagens", "custo", "Papelaria Central sacos e caixas", 9, [84560, 79835, 88120]],
  ["bebidas p/ revenda", "custo", "Distribuidora Polar", 11, [176540, 181220, 190415]],
  ["salários", "despesa", "Folha dos funcionarios", 6, [812000, 812000, 812000]],
  ["FGTS", "despesa", "Guia FGTS", 20, [64960, 64960, 64960]],
  ["vale transporte", "despesa", "Recarga VT", 2, [48400, 48400, 50600]],
  ["pró-labore D. Célia", "despesa", "Retirada mensal da socia", 6, [350000, 350000, 350000]],
  ["aluguel loja", "despesa", "Imobiliaria Praca Velha", 10, [420000, 420000, 420000]],
  ["Luz", "despesa", "Conta de energia", 14, [186430, 191265, 764090]],
  ["água", "despesa", "Conta de agua", 16, [41275, 39880, 42510]],
  ["internet / telefone", "despesa", "Fibra e celular da loja", 18, [23990, 23990, 23990]],
  ["contador", "despesa", "Honorarios contabeis", 10, [65000, 65000, 65000]],
  ["maquininha", "despesa", "Taxas do cartao", 30, [97315, 98840, 103265]],
  ["tarifa banco", "financeiro", "Cesta de servicos", 4, [8990, 8990, 8990]],
  ["juros cheque especial", "financeiro", "Juros do limite", 3, [15420, 12185, 21760]],
  ["gasolina entrega", "despesa", "Posto Avenida", 13, [38000, 41500, 39700]],
  ["propaganda insta", "despesa", "Impulsionamento", 21, [30000, 30000, 45000]],
  ["Zeca diversos", "sem grupo", "Pagto Zeca", 24, [27500, 31000, 48000]],
];
/** Só no mês a fechar: o conserto lançado duas vezes e a compra com data que não existe. */
const REPETIDO = ["manutenção forno", "despesa", "Conserto do forno NF 482", 19, 118000];
const DATA_ERRADA = ["embalagens", "custo", "Caixas para panetone", 27385];

const brl = (c) => (c / 100).toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const dois = (n) => String(n).padStart(2, "0");

/** Os três meses que terminam no mês anterior a hoje, como "AAAA-MM". */
function meses(hoje = new Date()) {
  return [3, 2, 1].map((n) => { const d = new Date(hoje.getFullYear(), hoje.getMonth() - n, 1); return `${d.getFullYear()}-${dois(d.getMonth() + 1)}`; });
}

/** Linhas da planilha e, por mês, o total de cada grupo (sem a data errada e com o repetido contado duas vezes). */
function montar(competencias = meses()) {
  const linhas = [];
  const totais = {};
  competencias.forEach((comp, m) => {
    const [ano, mes] = comp.split("-").map(Number);
    const ultimo = new Date(ano, mes, 0).getDate();
    const doMes = CONTAS.map(([conta, grupo, historico, dia, v]) => ({ conta, grupo, historico, dia: Math.min(dia, ultimo), centavos: v[m] }));
    if (m === 2) {
      const [conta, grupo, historico, dia, centavos] = REPETIDO;
      doMes.push({ conta, grupo, historico, dia, centavos }, { conta, grupo, historico, dia, centavos });
    }
    doMes.sort((a, b) => a.dia - b.dia);
    const t = (totais[comp] = { receita: 0, deducao: 0, custo: 0, despesa: 0, financeiro: 0, "sem grupo": 0 });
    for (const l of doMes) { t[l.grupo] += l.centavos; linhas.push({ ...l, comp, data: `${dois(l.dia)}/${dois(mes)}/${ano}`, serie: Date.UTC(ano, mes - 1, l.dia) / 864e5 + 25569 }); }
    if (m === 2) {
      const [conta, grupo, historico, centavos] = DATA_ERRADA;
      linhas.push({ conta, grupo, historico, centavos, comp, data: `${ultimo + 1}/${dois(mes)}/${ano}`, serie: null });
    }
  });
  return { competencias, linhas, totais };
}

// ---------- xlsx mínimo, sem biblioteca ----------
const xml = (t) => String(t).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

function zip(arquivos) {
  const locais = [], centrais = [];
  let pos = 0;
  for (const [nome, texto] of Object.entries(arquivos)) {
    const n = Buffer.from(nome), d = Buffer.from(texto), crc = zlib.crc32(d);
    const cab = Buffer.alloc(30); cab.writeUInt32LE(0x04034b50, 0); cab.writeUInt16LE(20, 4); cab.writeUInt16LE(0x21, 12); cab.writeUInt32LE(crc, 14); cab.writeUInt32LE(d.length, 18); cab.writeUInt32LE(d.length, 22); cab.writeUInt16LE(n.length, 26);
    const cen = Buffer.alloc(46); cen.writeUInt32LE(0x02014b50, 0); cen.writeUInt16LE(20, 4); cen.writeUInt16LE(20, 6); cen.writeUInt16LE(0x21, 14); cen.writeUInt32LE(crc, 16); cen.writeUInt32LE(d.length, 20); cen.writeUInt32LE(d.length, 24); cen.writeUInt16LE(n.length, 28); cen.writeUInt32LE(pos, 42);
    locais.push(cab, n, d); centrais.push(cen, n);
    pos += 30 + n.length + d.length;
  }
  const c = Buffer.concat(centrais), qtd = centrais.length / 2;
  const fim = Buffer.alloc(22); fim.writeUInt32LE(0x06054b50, 0); fim.writeUInt16LE(qtd, 8); fim.writeUInt16LE(qtd, 10); fim.writeUInt32LE(c.length, 12); fim.writeUInt32LE(pos, 16);
  return Buffer.concat([...locais, c, fim]);
}

/** Lê os textos e números de todas as folhas de um xlsx: [{ texto, numero }]. */
function lerXlsx(buf) {
  const partes = {};
  let fim = buf.length - 22; while (buf.readUInt32LE(fim) !== 0x06054b50) fim--;
  for (let i = 0, p = buf.readUInt32LE(fim + 16); i < buf.readUInt16LE(fim + 10); i++) {
    const met = buf.readUInt16LE(p + 10), tam = buf.readUInt32LE(p + 20), ln = buf.readUInt16LE(p + 28), local = buf.readUInt32LE(p + 42);
    const ini = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28), d = buf.subarray(ini, ini + tam);
    partes[buf.toString("utf8", p + 46, p + 46 + ln)] = (met ? zlib.inflateRawSync(d) : d).toString("utf8");
    p += 46 + ln + buf.readUInt16LE(p + 30) + buf.readUInt16LE(p + 32);
  }
  const limpo = (t) => [...t.matchAll(/<t[^>]*>([^<]*)<\/t>/g)].map((m) => m[1]).join("").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");
  const textos = [...(partes["xl/sharedStrings.xml"] ?? "").matchAll(/<si>([\s\S]*?)<\/si>/g)].map((m) => limpo(m[1]));
  return Object.keys(partes).filter((n) => /worksheets\/sheet\d+\.xml$/.test(n)).sort().flatMap((folha) =>
    [...partes[folha].matchAll(/<row[^>]*>([\s\S]*?)<\/row>/g)].map((r) => [...r[1].matchAll(/<c ([^>]*?)(?:\/>|>([\s\S]*?)<\/c>)/g)].map(([, atrib, dentro = ""]) => {
      const v = /<v>([^<]*)<\/v>/.exec(dentro)?.[1];
      if (/t="s"/.test(atrib)) return textos[Number(v)];
      return v === undefined ? limpo(dentro) : /t="str"/.test(atrib) ? v : Number(v);
    })));
}

/** O arquivo: título em cima, linha em branco entre os meses, valores ora número, ora texto "R$ 1.234,56", datas ora data, ora texto. */
function gerarXlsx({ linhas }) {
  let n = 0;
  const saida = [];
  const linha = (...cel) => { n++; saida.push(`<row r="${n}">${cel.map((c, i) => { const r = `${"ABCDE"[i]}${n}`; return c == null ? "" : typeof c === "object" ? `<c r="${r}" s="1"><v>${c.data}</v></c>` : typeof c === "number" ? `<c r="${r}"><v>${c}</v></c>` : `<c r="${r}" t="inlineStr"><is><t xml:space="preserve">${xml(c)}</t></is></c>`; }).join("")}</row>`); };
  linha("PADARIA TRIGO DOURADO - livro caixa");
  linha("quem preenche: Celia");
  linha();
  linha("Data", "Histórico", "Conta", "Entrou", "Saiu");
  let anterior = linhas[0].comp;
  linhas.forEach((l, i) => {
    if (l.comp !== anterior) { linha(); anterior = l.comp; }
    const valor = i % 7 === 3 ? `R$ ${brl(l.centavos)}` : l.centavos / 100;
    const data = l.serie === null || i % 9 === 4 ? l.data : { data: l.serie };
    linha(data, l.historico, l.conta, l.grupo === "receita" ? valor : null, l.grupo === "receita" ? null : valor);
  });
  const c = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>', m = "http://schemas.openxmlformats.org/spreadsheetml/2006/main", o = "http://schemas.openxmlformats.org", t = `${o}/officeDocument/2006/relationships`, ct = "application/vnd.openxmlformats-officedocument.spreadsheetml";
  return zip({
    "[Content_Types].xml": `${c}<Types xmlns="${o}/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="${ct}.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="${ct}.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="${ct}.styles+xml"/></Types>`,
    "_rels/.rels": `${c}<Relationships xmlns="${o}/package/2006/relationships"><Relationship Id="rId1" Type="${t}/officeDocument" Target="xl/workbook.xml"/></Relationships>`,
    "xl/workbook.xml": `${c}<workbook xmlns="${m}" xmlns:r="${t}"><sheets><sheet name="Caixa" sheetId="1" r:id="rId1"/></sheets></workbook>`,
    "xl/_rels/workbook.xml.rels": `${c}<Relationships xmlns="${o}/package/2006/relationships"><Relationship Id="rId1" Type="${t}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="${t}/styles" Target="styles.xml"/></Relationships>`,
    "xl/styles.xml": `${c}<styleSheet xmlns="${m}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf xfId="0"/><xf xfId="0" numFmtId="14" applyNumberFormat="1"/></cellXfs></styleSheet>`,
    "xl/worksheets/sheet1.xml": `${c}<worksheet xmlns="${m}"><sheetData>${saida.join("")}</sheetData></worksheet>`,
  });
}

module.exports = { montar, gerarXlsx, lerXlsx, brl, REPETIDO, DATA_ERRADA };
