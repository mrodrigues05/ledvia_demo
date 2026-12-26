// Gera docs/Ledvia-cinco-empresas.pdf a partir de docs/COMO-FUNCIONAM-AS-5.md, com os links clicáveis.
// Uso: node docs/documento/gerar-estudo.js  (precisa do Playwright e de frontend/node_modules, pela fonte)
const fs = require("fs");
const os = require("os");
const path = require("path");
const { chromium } = require("playwright");

const raiz = path.join(__dirname, "..", "..");
const md = fs.readFileSync(path.join(raiz, "docs", "COMO-FUNCIONAM-AS-5.md"), "utf8");
const saida = path.join(raiz, "docs", "Ledvia-cinco-empresas.pdf");
const fonte = path.join(raiz, "frontend/node_modules/@fontsource-variable/figtree/files/figtree-latin-wght-normal.woff2");
const simbolo = fs.readFileSync(path.join(raiz, "frontend/public/marca/simbolo.svg"), "utf8");

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const linha = (s) => esc(s).replace(/\[([^\]]+)\]\((https:[^)\s]+)\)/g, '<a href="$2">$1</a>').replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>");
const site = (u) => new URL(u).hostname.replace(/^www\./, "");

/** Só o que o estudo usa: títulos, parágrafos, listas, tabela e fio. */
function html(texto) {
  const l = texto.split("\n");
  let s = "";
  let i = 0;
  let links = false;
  while (i < l.length) {
    const t = l[i];
    let m;
    if (!t.trim() || /^---+$/.test(t)) i++;
    else if ((m = /^(#{1,3}) (.*)/.exec(t))) {
      links = m[1].length === 3;
      s += `<h${m[1].length}>${linha(m[2])}</h${m[1].length}>`;
      i++;
    } else if (t.startsWith("|")) {
      const linhas = [];
      while (i < l.length && l[i].startsWith("|")) linhas.push(l[i++].slice(1, -1).split("|").map((c) => linha(c.trim())));
      s += `<table><thead><tr>${linhas[0].map((c) => `<th>${c}</th>`).join("")}</tr></thead><tbody>${linhas.slice(2).map((r) => `<tr>${r.map((c) => `<td>${c}</td>`).join("")}</tr>`).join("")}</tbody></table>`;
    } else if (/^(- |\d+\. )/.test(t)) {
      const tag = t.startsWith("- ") ? "ul" : "ol";
      const re = tag === "ul" ? /^- / : /^\d+\. /;
      const itens = [];
      while (i < l.length && (re.test(l[i]) || /^ {2,}\S/.test(l[i]))) {
        if (re.test(l[i])) itens.push(l[i].replace(re, ""));
        else itens[itens.length - 1] += " " + l[i].trim();
        i++;
      }
      s += links
        ? `<ul class="links">${itens.map((x) => { const p = /^\[([^\]]+)\]\((\S+?)\): (.*)$/.exec(x); if (!p) throw new Error("link fora do formato: " + x); return `<li><a href="${esc(p[2])}">${esc(p[1])}</a><span>${esc(p[3])} · ${site(p[2])}</span></li>`; }).join("")}</ul>`
        : `<${tag}>${itens.map((x) => `<li>${linha(x)}</li>`).join("")}</${tag}>`;
    } else {
      let p = t;
      i++;
      while (i < l.length && l[i].trim() && !/^(#|\||- |\d+\. |---)/.test(l[i])) p += " " + l[i++].trim();
      s += `<p>${linha(p)}</p>`;
    }
  }
  return s;
}

const pagina = `<!doctype html><html lang="pt-BR"><head><meta charset="utf-8"><title>Como funcionam as cinco empresas parecidas com a Ledvia</title><style>
@font-face{font-family:Figtree;src:url("file://${fonte}") format("woff2");font-weight:300 900}
:root{--pri:#0F4D3A;--borda:#DDE1DE;--texto:#17201C;--texto2:#46524C}
*{box-sizing:border-box}
body{margin:0;color:var(--texto);font:400 10.4pt/1.48 Figtree,sans-serif;font-variant-numeric:tabular-nums}
.marca{display:flex;align-items:center;gap:8px;font-weight:600;font-size:13pt;color:var(--pri);margin-bottom:10mm}
.marca svg{width:22px;height:22px}
h1{font-size:24pt;line-height:1.15;font-weight:600;margin:0 0 5mm;max-width:150mm}
h2{font-size:17pt;line-height:1.2;font-weight:600;margin:0 0 4mm;color:var(--pri);break-before:page;break-after:avoid}
h2.junto{break-before:auto;margin-top:7mm}
h3{font-size:12pt;font-weight:600;margin:6mm 0 1mm;break-after:avoid}
p{margin:0 0 2.6mm;orphans:3;widows:3}
ul,ol{margin:0 0 3.6mm;padding-left:5.5mm}
li{margin-bottom:1.1mm;break-inside:avoid}
strong{font-weight:600}
a{color:var(--pri);text-decoration:underline;text-underline-offset:2px}
.antes-de-lista{break-after:avoid;margin-bottom:1.2mm}
table{width:100%;border-collapse:collapse;font-size:9pt;line-height:1.4;margin:0 0 4mm}
th{text-align:left;font-weight:600;border-bottom:1px solid var(--texto);padding:1.6mm 3mm 1.6mm 0}
td{vertical-align:top;border-bottom:1px solid var(--borda);padding:1.8mm 3mm 1.8mm 0}
td:first-child{font-weight:600;white-space:nowrap}
.fontes{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:8mm;break-inside:avoid;margin-top:5mm}
.fontes h3{margin-top:0}
.links{list-style:none;padding:0}
.links li{border-bottom:1px solid var(--borda);padding:1.7mm 0;margin:0}
.links a{display:block;font-weight:500;font-size:9.5pt;line-height:1.35}
.links span{display:block;font-size:8.5pt;line-height:1.35;color:var(--texto2)}
</style></head><body><div class="marca">${simbolo}Ledvia</div>${html(md)}</body></html>`;

(async () => {
  const pasta = fs.mkdtempSync(path.join(os.tmpdir(), "estudo-"));
  const arq = path.join(pasta, "estudo.html");
  fs.writeFileSync(arq, pagina);
  const nav = await chromium.launch();
  const p = await nav.newPage();
  await p.goto("file://" + arq, { waitUntil: "load" });
  const links = await p.evaluate(async () => {
    await document.fonts.load('16px "Figtree"');
    if (!document.fonts.check('16px "Figtree"')) throw new Error("a fonte Figtree não carregou");
    document.querySelector("h2").classList.add("junto");
    // vídeos e matérias lado a lado, para cada empresa caber em uma página
    document.querySelectorAll("h3").forEach((h) => {
      if (h.closest(".fontes")) return;
      const caixa = document.createElement("div");
      caixa.className = "fontes";
      h.before(caixa);
      for (let k = 0; k < 2; k++) {
        const col = document.createElement("div");
        const [titulo, lista] = [caixa.nextElementSibling, caixa.nextElementSibling.nextElementSibling];
        col.append(titulo, lista);
        caixa.append(col);
      }
    });
    document.querySelectorAll("p").forEach((x) => /^(UL|OL)$/.test(x.nextElementSibling?.tagName ?? "") && x.classList.add("antes-de-lista"));
    return document.querySelectorAll("a").length;
  });
  await p.pdf({
    path: saida, format: "A4", printBackground: true, displayHeaderFooter: true, headerTemplate: "<span></span>",
    footerTemplate: '<div style="width:100%;padding:0 17mm;font:8px sans-serif;color:#46524C;display:flex;justify-content:space-between"><span>Pesquisa de 26/12/2026</span><span><span class="pageNumber"></span> de <span class="totalPages"></span></span></div>',
    margin: { top: "12mm", bottom: "14mm", left: "17mm", right: "17mm" },
  });
  await nav.close();
  fs.unlinkSync(arq);
  fs.rmdirSync(pasta);
  console.log("gerado:", saida, "links:", links);
})().catch((e) => { console.error(e.message); process.exit(1); });
