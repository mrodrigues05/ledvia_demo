// Gera docs/Ledvia-regras-para-o-contador.pdf a partir de regras-para-validar.md e das
// perguntas de revisao-das-regras.md. Uso: node docs/piloto/regras-pdf.cjs
const fs = require("fs"), path = require("path");
const { chromium } = require("playwright");
const ler = (n) => fs.readFileSync(path.join(__dirname, n), "utf8");
const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;");
const fmt = (s) => esc(s)
  .replace(/\s*\(`[^`]*\.(rs|js)`(, `[^`]*`)?\)/g, "")           // só o lugar no código
  .replace(/\(`[^`]*\.(rs|js)`[;,] /g, "(").replace(/; `[^`]*\.(rs|js)`\)/g, ")")
  .replace(/\\\|/g, "|").replace(/`([^`]+)`/g, "<code>$1</code>")
  .replace(/\*\*(.+?)\*\*/g, "<b>$1</b>").replace(/\*(.+?)\*/g, "<i>$1</i>").trim();

const md = ler("regras-para-validar.md");
const grupos = [];
for (const l of md.split("\n")) {
  if (l.startsWith("## ")) grupos.push({ t: l.slice(3), r: [] });
  const m = l.match(/^\| (\d+) \| (.*) \|[^|]*\|$/);
  if (m) grupos.at(-1).r.push([+m[1], m[2]]);
}
const com = grupos.filter((g) => g.r.length);
const total = com.reduce((s, g) => s + g.r.length, 0);
const bloco = ler("revisao-das-regras.md").split("## Perguntas para o contador responsável")[1].split("\n## ")[0];
const perguntas = [...bloco.matchAll(/^\d+\. ([\s\S]*?)(?=^\d+\. |(?![\s\S]))/gm)].map((m) => m[1].replace(/\s+/g, " ").trim());
perguntas.push("Quando o cliente lança uma devolução dentro da conta de vendas, ela deve diminuir a receita usada no Simples (DAS)? Hoje a Ledvia só diminui quando a devolução está numa conta própria.");
// regras que mudam imposto ou promessa de valor ao cliente
const primeiro = new Set([7, 19, 20, 22, 23, 27, 32, 33, 40, 41, 42]);
const marcar = `<div class="op"><span><i class="cx"></i>Está certo</span><span><i class="cx"></i>Fazemos diferente:</span><u></u></div>`;
const logo = fs.readFileSync(path.join(__dirname, "../../frontend/public/marca/simbolo.svg"), "utf8").replace(/<\?xml.*?\?>/, "");
const html = `<!doctype html><html lang="pt-BR"><meta charset="utf-8"><title>Ledvia: regras para o contador validar</title><style>
body{font:10pt/1.5 Figtree,"Helvetica Neue",Arial,sans-serif;color:#1c2430;margin:0}
.marca{display:flex;gap:8px;align-items:center;font-weight:600;font-size:12pt}.marca svg{width:24px;height:24px}
h1{font-size:23pt;line-height:1.15;margin:22px 0 10px;max-width:15cm}h2{font-size:14pt;margin:26px 0 4px;break-after:avoid}
p{margin:0 0 8px;max-width:16.5cm}.q,.r{break-inside:avoid;padding:10px 0;border-top:1px solid #d5dae1;display:grid;grid-template-columns:30px 1fr}
.n{font-weight:700}.lin{border-bottom:1px solid #9aa4b1;height:22px}.op{display:flex;gap:18px;align-items:flex-end;margin-top:9px;font-size:9.5pt}
.op u{flex:1;border-bottom:1px solid #9aa4b1;height:16px}.cx{display:inline-block;width:11px;height:11px;border:1.3px solid #1c2430;margin-right:6px;vertical-align:-1px}
.pri{font-size:8.5pt;font-weight:700;color:#9a3412;display:block}code{font:8.5pt monospace;overflow-wrap:anywhere}
ol{margin:4px 0 0;padding-left:18px}.p2{break-before:page}
</style><body><div class="marca">${logo}Ledvia</div>
<h1>Regras de cálculo para o contador validar</h1>
<p>A Ledvia calcula tudo em código, com regras fixas. A inteligência artificial só escreve as explicações. Este documento traz as ${total} regras que o código usa hoje. Nenhuma foi validada por um contador ainda.</p>
<h2 style="margin-top:14px">Como responder</h2>
<ol><li>Comece pelas ${perguntas.length} perguntas da parte 1. São as que mais mudam valores.</li>
<li>Na parte 2, veja antes as ${primeiro.size} regras marcadas com <b style="color:#9a3412">Ver primeiro</b>: mexem com imposto ou com valor prometido ao cliente.</li>
<li>Pode marcar no papel ou responder por mensagem com o número: “regra 5 certa; regra 13 fazemos pela média de 6 meses”.</li></ol>
<h2>Parte 1: perguntas</h2>
${perguntas.map((p, i) => `<div class="q"><span class="n">${i + 1}</span><div>${fmt(p)}<div class="lin"></div><div class="lin"></div></div></div>`).join("")}
<h2 class="p2">Parte 2: as ${total} regras</h2>
${com.map((g) => `<h2>${esc(g.t.split(" (")[0])}</h2>` + g.r.map(([n, t]) => `<div class="r"><span class="n">${n}</span><div>${primeiro.has(n) ? `<span class="pri">Ver primeiro</span>` : ""}${fmt(t)}${marcar}</div></div>`).join("")).join("")}
<div class="q" style="margin-top:24px"><span></span><div>Validado por: <div class="lin"></div>CRC e data: <div class="lin"></div></div></div></body></html>`;
(async () => {
  const b = await chromium.launch(), p = await b.newPage();
  await p.setContent(html);
  await p.pdf({ path: path.join(__dirname, "../Ledvia-regras-para-o-contador.pdf"), format: "A4", margin: { top: "16mm", bottom: "18mm", left: "18mm", right: "18mm" }, displayHeaderFooter: true, headerTemplate: "<i></i>",
    footerTemplate: `<div style="font:8px Arial;color:#667;width:100%;padding:0 18mm;display:flex;justify-content:space-between"><span>Ledvia: regras para o contador validar</span><span><span class="pageNumber"></span> de <span class="totalPages"></span></span></div>` });
  await b.close();
  console.log(total, "regras,", perguntas.length, "perguntas");
})();
