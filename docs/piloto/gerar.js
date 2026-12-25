// Gera docs/Ledvia-proposta-piloto.pdf a partir de docs/piloto/proposta.html.
// Uso: node docs/piloto/gerar.js
// Precisa do Playwright e de pypdf (python3 -m pip install pypdf) e de acesso às fontes do Google.
const path = require("path");
const { execFileSync } = require("child_process");
const { chromium } = require("playwright");
(async () => {
  const html = "file://" + path.join(__dirname, "proposta.html");
  const saida = path.join(__dirname, "..", "Ledvia-proposta-piloto.pdf");
  const tmp = path.join(require("os").tmpdir(), "ledvia-proposta.pdf");
  const navegador = await chromium.launch();
  const pagina = await navegador.newPage();
  await pagina.emulateMedia({ colorScheme: "light" });
  await pagina.goto(html, { waitUntil: "networkidle" });
  await pagina.evaluate(() => document.fonts.ready);
  await pagina.pdf({ path: tmp, format: "A4", printBackground: true, preferCSSPageSize: true });
  await navegador.close();
  execFileSync("python3", ["-c",
    "import sys; from pypdf import PdfReader, PdfWriter; w=PdfWriter(); [w.add_page(p) for p in PdfReader(sys.argv[2]).pages]; w.add_metadata({'/Title':'Ledvia — proposta de piloto'}); w.write(sys.argv[1])",
    saida, tmp]);
  console.log("gerado:", saida);
})();
