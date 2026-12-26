// Gera docs/Ledvia-como-funciona.pdf a partir de docs/documento/index.html.
// Uso: node docs/documento/gerar.js
// Precisa do Playwright e de frontend/node_modules (a fonte Figtree). As imagens vêm de fotografar.js.
const path = require("path");
const { chromium } = require("playwright");
(async () => {
  const saida = path.join(__dirname, "..", "Ledvia-como-funciona.pdf");
  const navegador = await chromium.launch();
  const pagina = await navegador.newPage();
  await pagina.emulateMedia({ media: "print", colorScheme: "light" });
  await pagina.goto("file://" + path.join(__dirname, "index.html"), { waitUntil: "networkidle" });
  await pagina.evaluate(() => document.fonts.ready);
  // cada folha tem altura fixa: o que passar do rodapé seria cortado, então o gerador para
  const folhas = await pagina.evaluate(() => {
    if (!document.fonts.check('16px "Figtree"')) throw new Error("a fonte Figtree não carregou");
    return [...document.querySelectorAll(".folha")].map((f) => {
      const fim = f.querySelector(".corpo").getBoundingClientRect().bottom;
      return Math.round(((f.querySelector(".pe").getBoundingClientRect().top - fim) * 25.4) / 96);
    });
  });
  console.log("espaço livre por página (mm):", folhas.join(", "));
  if (folhas.some((mm) => mm < 0)) throw new Error("há página com conteúdo além do rodapé");
  await pagina.pdf({ path: saida, printBackground: true, preferCSSPageSize: true });
  await navegador.close();
  console.log("gerado:", saida);
})().catch((e) => { console.error(e.message); process.exit(1); });
