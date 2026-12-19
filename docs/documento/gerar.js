// Gera docs/Ledvia-como-funciona.pdf a partir de docs/documento/index.html.
// Uso: node docs/documento/gerar.js
// Precisa do Playwright, de frontend/node_modules (fontes) e de pypdf (python3 -m pip install pypdf).
const path = require("path");
const { execFileSync } = require("child_process");
const { chromium } = require("playwright");
(async () => {
  const html = "file://" + path.join(__dirname, "index.html");
  const saida = path.join(__dirname, "..", "Ledvia-como-funciona.pdf");
  const tmp = require("os").tmpdir();
  const capa = path.join(tmp, "ledvia-capa.pdf"), miolo = path.join(tmp, "ledvia-miolo.pdf");
  const navegador = await chromium.launch();
  const pagina = await navegador.newPage();
  await pagina.goto(html, { waitUntil: "networkidle" });
  await pagina.evaluate(() => document.fonts.ready);
  const base = { format: "A4", printBackground: true, preferCSSPageSize: true };
  // capa sem rodapé; miolo com rodapé e número de página
  await pagina.pdf({ ...base, path: capa, pageRanges: "1" });
  await pagina.pdf({
    ...base, path: miolo, pageRanges: "2-",
    displayHeaderFooter: true, headerTemplate: "<span></span>",
    footerTemplate: '<div style="width:100%;font-size:7pt;color:#8A8899;padding:0 17mm;display:flex;justify-content:space-between;font-family:sans-serif"><span>Ledvia · como funciona</span><span class="pageNumber"></span></div>',
  });
  await navegador.close();
  execFileSync("python3", ["-c",
    "import sys; from pypdf import PdfWriter; w=PdfWriter(); [w.append(f) for f in sys.argv[2:]]; w.add_metadata({'/Title':'Ledvia — como funciona'}); w.write(sys.argv[1])",
    saida, capa, miolo]);
  console.log("gerado:", saida);
})();
