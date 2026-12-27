// Mede quanto a Ledvia leva para abrir, em computador e rede fracos (processador 4x mais lento, 1,6 Mbps, 150 ms).
//
//   cd frontend && npm run build && cd ..
//   node scripts/bench/abertura.cjs [rodadas=7] [pasta-dist ...]
//
// Com duas pastas (a versão de antes e a de agora) as rodadas se alternam: a comparação continua justa
// mesmo com a máquina ocupada. O número é a mediana, em milissegundos.
const fs = require("node:fs");
const http = require("node:http");
const path = require("node:path");
const zlib = require("node:zlib");
const { DIST, SOCIA, subir, preparar, abrirNavegador } = require("../telas/servidor.cjs");

const RODADAS = Number(process.argv[2] ?? 7);
const PASTAS = process.argv.length > 3 ? process.argv.slice(3) : [DIST];
const TIPOS = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2" };
const mediana = (v) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)];

/** Entrega uma pasta já compactada e repassa /api ao back-end: o tempo de compactar no modo debug não entra na conta. */
function servir(dist, base) {
  const pronto = new Map();
  const s = http.createServer((req, res) => {
    const caminho = new URL(req.url, "http://x").pathname;
    if (caminho.startsWith("/api/")) {
      const ida = http.request(base + req.url, { method: req.method, headers: req.headers }, (r) => { res.writeHead(r.statusCode, r.headers); r.pipe(res); });
      ida.on("error", () => res.destroy());
      return void req.pipe(ida);
    }
    const nome = path.extname(caminho) ? caminho : "/index.html";
    if (!pronto.has(nome)) {
      const arq = path.join(dist, nome);
      pronto.set(nome, fs.existsSync(arq) ? zlib.gzipSync(fs.readFileSync(arq)) : null);
    }
    const corpo = pronto.get(nome);
    if (!corpo) return void res.writeHead(404).end();
    res.writeHead(200, { "content-type": TIPOS[path.extname(nome)] ?? "application/octet-stream", "content-encoding": "gzip", "cache-control": nome.startsWith("/assets/") ? "public, max-age=31536000, immutable" : "no-cache" });
    res.end(corpo);
  });
  return new Promise((ok) => s.listen(0, "127.0.0.1", () => ok({ url: `http://127.0.0.1:${s.address().port}`, fechar: () => s.close() })));
}

async function lenta(contexto) {
  const pagina = await contexto.newPage();
  const cdp = await contexto.newCDPSession(pagina);
  await cdp.send("Network.enable");
  await cdp.send("Network.emulateNetworkConditions", { offline: false, latency: 150, downloadThroughput: 1_600_000 / 8, uploadThroughput: 750_000 / 8 });
  await cdp.send("Emulation.setCPUThrottlingRate", { rate: 4 });
  return pagina;
}
/** Tempo desde o começo da navegação até o elemento aparecer, medido dentro da página. */
async function ate(pagina, seletor) {
  const alca = await pagina.waitForFunction((s) => (document.querySelector(s) ? performance.now() : 0), seletor, { polling: "raf", timeout: 60_000 });
  return alca.jsonValue();
}

(async () => {
  const servidor = await subir(path.resolve(PASTAS[0]));
  const navegador = await abrirNavegador();
  const versoes = [];
  try {
    const { socia } = await preparar(servidor.base);
    for (const p of PASTAS) versoes.push({ nome: p, ...(await servir(path.resolve(p), servidor.base)), t: {} });
    for (let i = -1; i < RODADAS; i++) {
      for (const v of i % 2 ? [...versoes].reverse() : versoes) {
        // a rodada -1 só aquece
        const anotar = (k, ms) => i >= 0 && (v.t[k] ??= []).push(ms);
        const linha = "table tbody tr";

        let ctx = await navegador.newContext({ viewport: { width: 1366, height: 768 } });
        let pg = await lenta(ctx);
        await pg.goto(v.url, { waitUntil: "commit" });
        anotar("login, primeira visita", await ate(pg, "input[type=password]"));
        await pg.fill("input[type=email]", SOCIA.email);
        await pg.fill("input[type=password]", SOCIA.senha);
        await pg.waitForTimeout(2500); // quem digita a senha leva mais que isso
        const t0 = await pg.evaluate(() => { const t = performance.now(); document.querySelector("form button[type=submit], form button:not([type])").click(); return t; });
        anotar("do Entrar à Carteira", (await ate(pg, linha)) - t0);
        await ctx.close();

        for (const [rota, nome] of [["/", "Carteira pelo endereço raiz"], ["/carteira", "Carteira pelo endereço dela"]]) {
          ctx = await navegador.newContext({ viewport: { width: 1366, height: 768 } });
          await ctx.addInitScript((t) => localStorage.setItem("ledvia:sessao", t), socia);
          pg = await lenta(ctx);
          await pg.goto(v.url + rota, { waitUntil: "commit" });
          anotar(`${nome}, primeira visita`, await ate(pg, linha));
          await pg.waitForLoadState("networkidle");
          await pg.waitForTimeout(500);
          await pg.goto(v.url + rota, { waitUntil: "commit" });
          anotar(`${nome}, de volta`, await ate(pg, linha));
          await ctx.close();
        }
      }
    }
    for (const k of Object.keys(versoes[0].t)) {
      console.log(k.padEnd(46), versoes.map((v) => `${Math.round(mediana(v.t[k]))} (${Math.round(Math.min(...v.t[k]))} a ${Math.round(Math.max(...v.t[k]))})`.padStart(22)).join(" "));
    }
  } finally {
    await navegador.close();
    versoes.forEach((v) => v.fechar());
    servidor.parar();
  }
})().catch((e) => { console.error(e); process.exit(1); });
