// Fotografa a demonstração para docs/documento/index.html.
// Uso: sirva frontend/dist-demo (python3 -m http.server 8253) e rode
//   node docs/documento/fotografar.js http://127.0.0.1:8253/
// As fotos deixam de fora a faixa da demonstração, que traz o contato.
const path = require("path");
const { chromium } = require("playwright");
const url = process.argv[2] || "http://127.0.0.1:8253/";
const destino = (n) => path.join(__dirname, "imagens", n);
(async () => {
  const navegador = await chromium.launch({ args: ["--lang=pt-BR"], env: { ...process.env, LANG: "pt_BR.UTF-8", LANGUAGE: "pt_BR" } });
  const abrir = async (width, height) => {
    const ctx = await navegador.newContext({ viewport: { width, height }, deviceScaleFactor: 2, colorScheme: "light", locale: "pt-BR" });
    const p = await ctx.newPage();
    await p.goto(url, { waitUntil: "networkidle" });
    await p.waitForTimeout(1000);
    return p;
  };
  const semFaixa = (p) => p.addStyleTag({ content: ".barra-demo{display:none!important}" });

  // 1. fechamento da Padaria, com a fila "Para revisar" ao lado, até a linha do resultado
  const e = await abrir(1060, 900);
  await e.locator('a[href="/fila"]').first().click();
  await e.locator("tr", { hasText: "Padaria" }).getByRole("button", { name: "Abrir" }).click();
  const total = e.locator("tr", { hasText: /^Resultado/ }).first();
  await total.waitFor();
  await semFaixa(e);
  await e.waitForTimeout(800);
  const c = await total.boundingBox();
  await e.screenshot({ path: destino("fechamento.png"), fullPage: true, clip: { x: 0, y: 0, width: 1060, height: Math.round(c.y + c.height) } });

  // 2. "Ver a conta" aberta
  await e.locator("tr", { hasText: "Despesas não classificadas" }).getByText("Ver a conta").click();
  await e.waitForTimeout(1000);
  await e.locator("dialog[open]").screenshot({ path: destino("ver-a-conta.png") });

  // 3. casa do cliente no celular: mês aprovado e prévia
  const m = await abrir(390, 735);
  await m.getByRole("button", { name: "Cliente", exact: true }).click();
  await m.getByText("Ver a prévia").waitFor();
  await semFaixa(m);
  await m.waitForTimeout(600);
  await m.screenshot({ path: destino("cliente-aprovado.png") });
  await m.getByText("Ver a prévia").click();
  await m.waitForTimeout(800);
  await m.screenshot({ path: destino("cliente-previa.png") });
  await navegador.close();
})();
