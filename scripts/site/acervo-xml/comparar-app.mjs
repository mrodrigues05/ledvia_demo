// Compara nota a nota a leitura da calculadora (calc.json, de ler.mjs) com a do app
// (app.json, de `cargo run --release -p dados --example ler_acervo`).
// Uso: node comparar-app.mjs <calc.json> <app.json>
import fs from "node:fs";
const [calc, app] = process.argv.slice(2).map((f) => JSON.parse(fs.readFileSync(f, "utf8")));
const cent = (v) => (v === null || v === undefined ? null : Math.round(v * 100));
const id = (k) => (k || "").replace(/^nfe:/, "");
let notas = 0, iguais = 0;
const dif = {};
const anotar = (tipo, arquivo, a, b) => (dif[tipo] ||= []).push(`${arquivo}: calculadora ${JSON.stringify(a)} | app ${JSON.stringify(b)}`);
for (const [arq, c] of Object.entries(calc)) {
  const p = app[arq];
  if (c.notas.length !== p.notas.length) anotar("quantidade de notas", arq, c.notas.length, p.notas.length);
  // evento de exemplo sem a chave da nota: o app descarta, a página ignora depois
  c.canceladas = c.canceladas.filter((k) => !/^nf(e|se):$/.test(k));
  if (JSON.stringify([...c.canceladas].map(id).sort()) !== JSON.stringify([...p.canceladas].sort())) anotar("canceladas", arq, c.canceladas, p.canceladas);
  c.notas.forEach((x, i) => {
    const y = p.notas[i];
    if (!y) return;
    notas++;
    let ok = true;
    const cmp = (campo, a, b) => { if (JSON.stringify(a) !== JSON.stringify(b)) { ok = false; anotar(campo, arq, a, b); } };
    cmp("modelo", x.tipo, y.tipo);
    if (x.chave) cmp("id", id(x.chave), y.chave);
    cmp("data", x.data, y.data);
    // acento trocado no próprio arquivo: cada decodificador mostra de um jeito
    const parte = (p) => [p?.doc ?? "", (p?.nome ?? "").replace(/[^\x20-\x7e]+/g, "?")];
    cmp("emitente", parte(x.emit), parte(y.emit));
    cmp("destinatário", parte(x.dest), parte(y.dest));
    cmp("homologação", !!x.homologacao, y.homologacao);
    cmp("cancelada", [!!x.cancelada, !!x.substituida], [y.cancelada, y.substituida]);
    if (x.tipo === "nfse") cmp("valor", cent(x.valor), y.valor);
    else {
      cmp("protocolo", x.cStat, y.cStat);
      if (x.ops.length) cmp("itens × total", x.confere, y.confere); // modelo sem item não tem o que somar
      const op = { venda: "venda", compra: "compra", devolucao: "devolucao", outro: "outra" };
      cmp("itens", x.ops.map(([f, o, v]) => [f, op[o], cent(v)]), y.itens.map((i) => i.slice(0, 3)));
    }
    if (ok) iguais++;
  });
}
console.log(`${iguais} de ${notas} notas iguais nas duas leituras`);
for (const [t, l] of Object.entries(dif)) console.log(`  ${t}: ${l.length}\n    ${l.slice(0, 4).map((x) => x.slice(0, 260)).join("\n    ")}`);
const itens = Object.values(app).flatMap((a) => a.notas).filter((n) => n.tipo !== "nfse").flatMap((n) => n.itens);
const com = (i) => itens.filter((x) => x[i]).length;
console.log(`classificação dos ${itens.length} itens: NCM ${com(3)}, ICMS ${com(4)}, PIS ${com(5)}`);
if (Object.keys(dif).length) process.exitCode = 1;
