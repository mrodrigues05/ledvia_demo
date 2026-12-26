// Teste de ponta a ponta da calculadora (site/decisao-de-marco) no Chromium.
//   python3 scripts/site/gerar-notas-teste.py /tmp/notas
//   node scripts/site/testar-decisao.cjs /tmp/notas [pasta-das-capturas]
// Precisa do decisao.wasm montado (scripts/site/montar-decisao.sh) e do Playwright.
const http = require("http");
const fs = require("fs");
const path = require("path");
const { chromium } = require("playwright");

const raiz = path.join(__dirname, "../../site/decisao-de-marco");
const notas = process.argv[2];
const capturas = process.argv[3];
if (!notas) throw new Error("uso: testar-decisao.cjs <pasta das notas> [pasta das capturas]");
const esperado = JSON.parse(fs.readFileSync(path.join(notas, "esperado.json"), "utf8"));
const tipos = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm" };

const brl = (v) => v.toLocaleString("pt-BR", { style: "currency", currency: "BRL" }).replace(/\u00a0/g, " ");
const limpo = (t) => t.replace(/\u00a0/g, " ").replace(/\s+/g, " ");
let falhas = 0;
function conferir(ok, msg) {
  console.log(`${ok ? "ok  " : "FALHA"} ${msg}`);
  if (!ok) falhas++;
}

(async () => {
  const servidor = http.createServer((req, res) => {
    const f = path.join(raiz, decodeURIComponent(req.url.split("?")[0]).replace(/^\/$/, "/index.html"));
    if (!f.startsWith(raiz) || !fs.existsSync(f)) return res.writeHead(404).end();
    res.writeHead(200, { "content-type": tipos[path.extname(f)] || "application/octet-stream" }).end(fs.readFileSync(f));
  });
  await new Promise((ok) => servidor.listen(0, "127.0.0.1", ok));
  const url = `http://127.0.0.1:${servidor.address().port}/`;
  const navegador = await chromium.launch();
  const erros = [];
  const abrir = async (opcoes) => {
    const ctx = await navegador.newContext(opcoes);
    const page = await ctx.newPage();
    page.on("pageerror", (e) => erros.push(e.message));
    page.on("console", (m) => m.type() === "error" && erros.push(m.text()));
    await page.goto(url);
    await page.waitForSelector(".emp");
    return { ctx, page };
  };
  const transborda = (page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

  // 1. abre com o exemplo, já calculado
  const { ctx, page } = await abrir({ viewport: { width: 1280, height: 900 } });
  await ctx.grantPermissions(["clipboard-read", "clipboard-write"], { origin: url });
  const exemplo = limpo(await page.textContent("#lista"));
  conferir((await page.locator(".emp").count()) === 4, "exemplo com 4 empresas");
  conferir(exemplo.includes("R$ 22.056,40"), "padaria: R$ 22.056,40 a mais por fora");
  conferir(exemplo.includes("de R$ 0,00 a R$ 26.829,90"), "traço fino: crédito de R$ 0,00 a R$ 26.829,90, a confirmar");
  // 1b. o contador diz quanto das vendas a confirmar vai a quem toma crédito
  const traco = page.locator(".emp", { has: page.locator("h3", { hasText: "Traço Fino" }) });
  const indicacao = async () => limpo(await traco.locator(".ind").textContent());
  conferir((await indicacao()) === "Confirmar os compradores", "traço fino: pede para confirmar os compradores");
  for (const [parte, ind] of [["100", "Conversar sobre o preço"], ["30%", "Ficar no DAS"], ["", "Confirmar os compradores"]]) {
    await traco.locator("input[data-campo=parte]").fill(parte);
    await traco.locator("input[data-campo=parte]").press("Tab");
    await page.waitForTimeout(50);
    conferir((await indicacao()) === ind, `traço fino com "${parte}" dos compradores a confirmar: ${ind}`);
    if (parte === "100") conferir(limpo(await traco.locator(".res").textContent()).startsWith("R$ 26.829,90de crédito a mais aos"), "com 100%, R$ 26.829,90 de crédito");
  }
  conferir(/\d/.test(await page.textContent("#prazo-dias")), "contagem da janela: " + limpo(await page.textContent("#prazo")));
  if (capturas) await page.screenshot({ path: path.join(capturas, "1-exemplo.png"), fullPage: true });

  // 2. solta o zip, as avulsas e o CSV
  const arquivos = [path.join(notas, "carteira.zip"), path.join(notas, "modelo.csv"), ...fs.readdirSync(path.join(notas, "avulsas")).map((f) => path.join(notas, "avulsas", f))];
  await page.setInputFiles("#arquivos", arquivos);
  await page.waitForFunction(() => /empresas? do Simples/.test(document.getElementById("titulo-lista").textContent));
  const resumo = limpo(await page.textContent("#resumo-leitura"));
  console.log("resumo:", resumo);
  conferir((await page.locator(".emp").count()) === 3, "3 empresas (o fornecedor fica de fora)");
  const f = esperado.fora;
  for (const [n, t] of [[f.canceladas, "canceladas"], [f.substituidas, "substituída por outra nota"], [f.repetidas, "repetida"], [f.homologacao, "de homologação"], [f.sem_venda, "sem venda nem compra"]]) {
    conferir(resumo.includes(`${n} ${t}`), `resumo: ${n} ${t}`);
  }
  conferir(resumo.includes("1 emitente tratado como fornecedor"), "resumo: fornecedor reconhecido");
  conferir(resumo.includes("1 arquivo não reconhecido"), "resumo: o .txt não reconhecido");
  const nc = esperado.nao_contam;
  conferir(resumo.includes(`Não entram na conta: ${nc.pedido} pedido de nota (DPS ou RPS) sem a NFS-e emitida, ${nc.cte} CT-e (frete; se a empresa é transportadora`), "resumo: DPS e CT-e fora da conta, com o motivo");

  for (const [nome, e] of Object.entries(esperado)) {
    if (nome === "fora" || nome === "volume" || nome === "nao_contam") continue;
    const card = page.locator(".emp", { has: page.locator("h3", { hasText: nome }) });
    conferir((await card.count()) === 1, `${nome}: cartão`);
    if (!(await card.count())) continue;
    await card.locator("summary").click();
    const texto = limpo(await card.textContent());
    const v = e.vendas;
    const linha = `Vendas de 12 meses: ${brl(v.empresas)} a empresas que tomam crédito, ${brl(v.sem_credito)} sem crédito e ${brl(v.desconhecidas)} a confirmar`;
    conferir(texto.includes(linha), `${nome}: ${linha}`);
    const rb = await card.locator("input[data-campo=rbt12]").getAttribute("placeholder");
    conferir(limpo(rb) === brl(e.rbt12), `${nome}: RBT12 ${brl(e.rbt12)} (${limpo(rb)})`);
    const co = limpo(await card.locator("input[data-campo=compras]").getAttribute("placeholder"));
    conferir(e.compras == null ? co === "nenhuma informada" : co === brl(e.compras), `${nome}: compras ${e.compras == null ? "nenhuma" : brl(e.compras)} (${co})`);
    if (e.de) conferir(texto.includes(`${e.de.slice(5)}/${e.de.slice(0, 4)} a ${e.ate.slice(5)}/${e.ate.slice(0, 4)}`), `${nome}: janela ${e.de} a ${e.ate}`);
  }

  // 3. ajustar o anexo e o RBT12 recalcula, sem perder o foco
  const delta = page.locator(".emp", { has: page.locator("h3", { hasText: "Studio Delta" }) });
  const antes = limpo(await delta.locator(".res, .motivo").first().textContent());
  await delta.locator("select").selectOption("V");
  await page.waitForTimeout(50);
  const depois = page.locator(".emp", { has: page.locator("h3", { hasText: "Studio Delta" }) });
  conferir((await depois.locator("select").inputValue()) === "V", "anexo V fica escolhido");
  conferir(!(await depois.textContent()).includes("confirme"), "o aviso 'confirme' some depois de escolher");
  conferir(limpo(await depois.locator(".res, .motivo").first().textContent()) !== antes, "o resultado muda com o anexo");
  const alfa = page.locator(".emp", { has: page.locator("h3", { hasText: "Comércio Alfa" }) });
  await alfa.locator("input[data-campo=rbt12]").fill("250.000,00");
  await alfa.locator("input[data-campo=rbt12]").press("Tab");
  await page.waitForTimeout(50);
  const passos = limpo(await page.locator(".emp", { has: page.locator("h3", { hasText: "Comércio Alfa" }) }).textContent());
  conferir(passos.includes("R$ 250.000,00"), "RBT12 digitado entra na conta");
  conferir((await page.evaluate(() => document.activeElement?.dataset?.campo)) === "compras", "o foco segue para o próximo campo");

  // 4. digitar uma empresa
  await page.click("#bt-digitar");
  await page.fill("#d-nome", "Empresa Digitada Teste");
  await page.selectOption("#d-anexo", "I");
  await page.fill("#d-empresas", "300.000");
  await page.fill("#d-pf", "100.000");
  await page.fill("#d-compras", "250.000");
  await page.click("#form-digitar button[type=submit]");
  await page.waitForSelector("h3:has-text('Empresa Digitada Teste')");
  conferir((await page.locator(".emp").count()) === 4, "empresa digitada entra na lista");

  // 4b. diagnóstico para enviar: o que a página leu, sem nenhum dado de cliente
  await page.click("#diag summary");
  await page.waitForFunction(() => document.getElementById("diag-texto").textContent.length > 200);
  const diag = await page.textContent("#diag-texto");
  if (capturas) fs.writeFileSync(path.join(capturas, "diagnostico.txt"), diag);
  const lidos = /^(\d+) arquivos lidos/.exec(resumo)[1];
  conferir(diag.includes(`Arquivos lidos: ${lidos} (não reconhecidos 1, com erro 0)`), "diagnóstico: arquivos lidos");
  conferir(/soma dos itens contra o total da nota: 1 de \d+ NÃO batem/.test(diag), "diagnóstico: acusa a NF-e cujo total não fecha");
  conferir(diag.includes("NFS-e nacional") && diag.includes("NFS-e ABRASF") && diag.includes("linhas de planilha"), "diagnóstico: notas por leiaute");
  conferir(diag.includes("DPS/RPS sem a nota 1") && diag.includes("CT-e 1") && diag.includes("substituídas 1"), "diagnóstico: o que não entra e o que ficou de fora");
  conferir(diag.includes("1× arquivo .txt"), "diagnóstico: estrutura do arquivo não reconhecido");
  conferir(diag.includes("trocado 1 (III → V 1)"), "diagnóstico: anexo sugerido trocado pelo contador");
  const r12 = esperado[Object.keys(esperado).find((k) => k.startsWith("Comércio Alfa"))].rbt12;
  const pctAlfa = ((r12 / 250000) * 100).toLocaleString("pt-BR", { maximumFractionDigits: 1 }) + "%";
  conferir(diag.includes(`por empresa: ${pctAlfa} (12 meses de notas)`), `diagnóstico: RBT12 das notas ÷ PGDAS-D = ${pctAlfa}`);
  const nomes = Object.keys(esperado).filter((k) => !["fora", "volume", "nao_contam"].includes(k));
  const docs = nomes.map((k) => esperado[k].documento).filter(Boolean);
  const vazou = [...nomes, ...docs, "Empresa Digitada Teste", "R$", "leia-me", "alfa/", ".xml", "Mercado Beta", "Atacado Gama", "Ana Pereira", "Bruno Lima"].filter((x) => diag.includes(x));
  conferir(diag.length > 200 && !vazou.length && !/\d{9,}/.test(diag.replace(/\{[^}]*\}/g, "")), "diagnóstico: sem nome, documento, valor nem nome de arquivo" + (vazou.length ? ": " + vazou.join(", ") : ""));
  await page.click("#bt-copiar-diag");
  conferir((await page.evaluate(() => navigator.clipboard.readText())) === diag, "Copiar o diagnóstico: o mesmo texto que a tela mostra");

  // 5. copiar a lista
  await page.click("#bt-copiar");
  const copiado = await page.evaluate(() => navigator.clipboard.readText());
  conferir(copiado.split("\n").length === 5 && copiado.startsWith("empresa;documento;anexo;indicacao"), "Copiar a lista: cabeçalho + 4 linhas");
  if (capturas) await page.screenshot({ path: path.join(capturas, "2-carteira.png"), fullPage: true });
  conferir((await transborda(page)) <= 0, "sem rolagem lateral em 1280px");
  await ctx.close();

  // 6. volume: 20 mil NF-e, lidas em paralelo pelos workers
  if (esperado.volume) {
    const { ctx: c, page: p } = await abrir({ viewport: { width: 1280, height: 900 } });
    const t0 = Date.now();
    await p.setInputFiles("#arquivos", [path.join(notas, esperado.volume.arquivo)]);
    await p.waitForFunction(() => /empresas? do Simples/.test(document.getElementById("titulo-lista").textContent), null, { timeout: 120000 });
    const ms = Date.now() - t0;
    const r = limpo(await p.textContent("#resumo-leitura"));
    conferir(r.includes(`${esperado.volume.notas.toLocaleString("pt-BR")} notas de venda de ${esperado.volume.empresas} empresas`), `volume: ${r.split(". ")[0]} em ${ms} ms`);
    for (const [nome, v] of Object.entries(esperado.volume.amostra)) {
      const card = p.locator(".emp", { has: p.locator("h3", { hasText: new RegExp(`^${nome}$`) }) });
      await card.locator("summary").click();
      const linha = `Vendas de 12 meses: ${brl(v.empresas)} a empresas que tomam crédito, ${brl(v.sem_credito)} sem crédito e ${brl(v.desconhecidas)} a confirmar`;
      conferir(limpo(await card.textContent()).includes(linha), `volume, ${nome}: ${linha}`);
    }
    await c.close();
  }

  // 7. celular e tema escuro
  for (const [nome, opcoes, tema] of [
    ["3-celular", { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2 }, null],
    ["4-escuro", { viewport: { width: 720, height: 900 } }, "dark"],
    ["5-claro-720", { viewport: { width: 720, height: 900 } }, "light"],
  ]) {
    const { ctx: c, page: p } = await abrir(opcoes);
    if (tema) await p.evaluate((t) => document.documentElement.setAttribute("data-theme", t), tema);
    await p.setInputFiles("#arquivos", arquivos);
    await p.waitForFunction(() => /empresas? do Simples/.test(document.getElementById("titulo-lista").textContent));
    await p.locator(".emp summary").first().click();
    await p.click("#diag summary");
    conferir((await transborda(p)) <= 0, `${nome}: sem rolagem lateral`);
    if (capturas) await p.screenshot({ path: path.join(capturas, `${nome}.png`), fullPage: true });
    await c.close();
  }

  conferir(erros.length === 0, "sem erros no console" + (erros.length ? ": " + erros.join(" | ") : ""));
  await navegador.close();
  servidor.close();
  console.log(falhas ? `${falhas} falha(s)` : "tudo certo");
  process.exit(falhas ? 1 : 0);
})();
