// Passa cada arquivo do acervo pelo leitor da calculadora (o mesmo caminho da página: lerLote).
// Uso: node ler.mjs <notas.js> <acervo> <saida.json>
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
const [, , modulo, acervo, saida] = process.argv;
const { lerLote, montarEmpresas, operacao } = await import(pathToFileURL(path.resolve(modulo)).href);
const man = JSON.parse(fs.readFileSync(path.join(acervo, "manifesto.json"), "utf8"));
const res = {};
for (const m of man) {
  const dados = new Uint8Array(fs.readFileSync(path.join(acervo, m.arquivo)));
  const r = await lerLote([{ nome: path.basename(m.caminho).replace(/\.[^.]*$/, "") + ".xml", metodo: 0, dados }]);
  res[m.arquivo] = {
    desconhecido: r.desconhecidos > 0, erros: r.erros, canceladas: r.canceladas,
    notas: r.notas.map((n) => ({ ...n, ops: n.itens ? n.itens.map((i) => [i.cfop, operacao(i.cfop), Math.round(i.valor * 100) / 100]) : undefined, itens: undefined })),
  };
}
fs.writeFileSync(saida, JSON.stringify(res, null, 1));
console.log("lidos", Object.keys(res).length);
