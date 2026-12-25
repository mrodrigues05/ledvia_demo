// Confere o DEFLATE em JS da calculadora (site/decisao-de-marco/notas.js) contra o
// zlib do Node: dados aleatórios, repetitivos e de texto, em todos os níveis e
// estratégias. Uso: node scripts/site/testar-inflar.mjs [arquivo.zip ...]
import zlib from "node:zlib";
import fs from "node:fs";
import { inflarJS } from "../../site/decisao-de-marco/notas.js";

let falhas = 0, casos = 0;
function conferir(nome, comprimido, original) {
  casos++;
  let r;
  try {
    r = inflarJS(comprimido, original.length);
  } catch (e) {
    r = e;
  }
  if (!(r instanceof Uint8Array) || Buffer.compare(Buffer.from(r), original) !== 0) {
    falhas++;
    console.log("FALHA", nome, r instanceof Error ? r.message : `tamanho ${r.length} de ${original.length}`);
  }
}

let semente = 7;
const aleatorio = () => ((semente = (semente * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);
const amostras = [
  ["vazio", Buffer.alloc(0)],
  ["um byte", Buffer.from("a")],
  ["aleatório 70 KB", Buffer.from(Array.from({ length: 70000 }, () => Math.floor(aleatorio() * 256)))],
  ["repetitivo 200 KB", Buffer.alloc(200000, "abcabcabd")],
  ["xml", Buffer.from("<det><prod><CFOP>5102</CFOP><vProd>10.00</vProd></prod></det>".repeat(3000))],
  ["texto com acento", Buffer.from("Comércio Épsilon São João ção ".repeat(5000), "latin1")],
  ["distância longa", Buffer.concat([Buffer.from(Array.from({ length: 30000 }, () => Math.floor(aleatorio() * 256))), Buffer.alloc(100, 0)]).fill(0, 0, 0)],
];
const z = zlib.constants;
for (const [nome, dados] of amostras) {
  for (const level of [0, 1, 6, 9]) {
    for (const strategy of [z.Z_DEFAULT_STRATEGY, z.Z_FIXED, z.Z_HUFFMAN_ONLY, z.Z_RLE, z.Z_FILTERED]) {
      conferir(`${nome} nível ${level} estratégia ${strategy}`, zlib.deflateRawSync(dados, { level, strategy }), dados);
    }
  }
}
const rep = Buffer.concat([amostras[2][1].subarray(0, 32000), amostras[2][1].subarray(0, 32000)]);
conferir("cópia a 32 KB de distância", zlib.deflateRawSync(rep, { level: 9 }), rep);

// entradas de zips de verdade (central directory → dados compactados)
function entradas(buf) {
  const saida = [];
  let fim = buf.length - 22;
  while (fim >= 0 && buf.readUInt32LE(fim) !== 0x06054b50) fim--;
  let p = buf.readUInt32LE(fim + 16);
  for (let k = 0, n = buf.readUInt16LE(fim + 10); k < n; k++) {
    const metodo = buf.readUInt16LE(p + 10), comp = buf.readUInt32LE(p + 20), tn = buf.readUInt16LE(p + 28);
    const local = buf.readUInt32LE(p + 42), nome = buf.toString("utf8", p + 46, p + 46 + tn);
    p += 46 + tn + buf.readUInt16LE(p + 30) + buf.readUInt16LE(p + 32);
    const ini = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28);
    if (metodo === 8) saida.push([nome, buf.subarray(ini, ini + comp)]);
  }
  return saida;
}
for (const arq of process.argv.slice(2)) {
  const fila = [fs.readFileSync(arq)];
  while (fila.length) {
    for (const [nome, dados] of entradas(fila.shift())) {
      const original = zlib.inflateRawSync(dados);
      conferir(`${arq}:${nome}`, dados, original);
      if (nome.endsWith(".zip")) fila.push(original);
    }
  }
}
console.log(falhas ? `${falhas} falha(s) em ${casos} casos` : `${casos} casos, tudo certo`);
process.exit(falhas ? 1 : 0);
