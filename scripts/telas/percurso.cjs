// Percurso das telas: abre tudo o que o escritório e o cliente final veem, no computador (1366 px) e no
// celular (390 px), e falha se achar erro no console, resposta 4xx/5xx, tela vazia, tela que não termina de
// carregar, caixa de erro, rolagem lateral ou texto "undefined"/"NaN".
//
//   cargo build -p backend && (cd frontend && npm run build)
//   node scripts/telas/percurso.cjs            (BACKEND=caminho se o binário não estiver em target/debug)
//
// As telas saem das rotas de main.tsx e do menu (navegacao.ts): tela nova entra sozinha.
// FOTOS=pasta guarda uma imagem de cada tela; SO=/resumo,/fila limita as telas.
// ESCURO=1 abre tudo no modo escuro; RECIBOS=1 abre o primeiro "Ver a conta" de cada tela e confere que nada sai da tela.
const fs = require("node:fs");
const path = require("node:path");
const { RAIZ, SOCIA, CLIENTE, subir, preparar, abrirNavegador } = require("./servidor.cjs");

const LARGURAS = [1366, 390];
const FOTOS = process.env.FOTOS;
const SO = process.env.SO?.split(",");
/** Rotas que só o cliente final abre; as outras são percorridas como escritório. */
const SO_DO_CLIENTE = new Set(["/pagar"]);

/** Roda dentro da página, numa leitura só: ainda carrega? E o texto da tela, sem o aviso fixo de "IA desligada",
 * que esconderia uma tela vazia. */
const ESTADO = () => {
  const m = document.querySelector("main") ?? document.querySelector("#root");
  if (!m) return { carregando: true, texto: "" };
  const texto = [...m.children].filter((e) => !e.matches(".banner")).map((e) => e.innerText).join("\n").trim();
  return { carregando: !!m.querySelector(".skeleton, .spinner, [aria-busy=true]"), texto };
};

/** Roda dentro da página: o que está errado no que a pessoa vê. */
const OLHAR = () => {
  const achados = [];
  document.querySelectorAll(".caixa-erro, .erro-acesso").forEach((e) => achados.push(`caixa de erro: ${e.innerText.trim().replace(/\s+/g, " ")}`));

  const texto = [document.body.innerText, ...[...document.querySelectorAll("input, textarea")].map((e) => `${e.value} ${e.placeholder}`),
    ...[...document.querySelectorAll("[title], [aria-label]")].map((e) => `${e.getAttribute("title") ?? ""} ${e.getAttribute("aria-label") ?? ""}`)].join("\n");
  const ruim = /.{0,40}(\bundefined\b|\bNaN\b|\[object Object\]|\bInvalid Date\b|\bInfinity\b).{0,40}/.exec(texto);
  if (ruim) achados.push(`texto estranho: "${ruim[0].trim()}"`);

  const largura = document.documentElement.clientWidth;
  const sobra = Math.max(document.documentElement.scrollWidth, document.body.scrollWidth) - largura;
  if (sobra > 0) {
    // o culpado: quem passa da borda sem estar dentro de uma área com rolagem própria
    const rolaSozinho = (e) => { for (let p = e.parentElement; p && p !== document.body; p = p.parentElement) if (getComputedStyle(p).overflowX !== "visible") return true; return false; };
    const e = [...document.body.querySelectorAll("*")].filter((x) => x.getBoundingClientRect().right > largura + 0.5 && !rolaSozinho(x)).pop();
    achados.push(`rolagem lateral de ${sobra} px${e ? ` por <${e.tagName.toLowerCase()} class="${e.getAttribute("class") ?? ""}"> "${(e.textContent ?? "").trim().slice(0, 40)}"` : ""}`);
  }
  return achados;
};

/** Uma aba que anota sozinha o que dá errado e sabe esperar a tela assentar. */
async function abrirAba(contexto) {
  const pagina = await contexto.newPage();
  let erros = [];
  let abertas = 0;
  let ultima = Date.now();
  const fim = () => { abertas = Math.max(0, abertas - 1); ultima = Date.now(); };
  const deDados = (r) => new URL(r.url()).pathname.startsWith("/api/");
  pagina.on("console", (m) => m.type() === "error" && erros.push(`console: ${m.text().split("\n")[0].slice(0, 300)}`));
  pagina.on("pageerror", (e) => erros.push(`erro de script: ${e.message.slice(0, 300)}`));
  pagina.on("response", (r) => {
    const onde = `${r.request().method()} ${new URL(r.url()).pathname}${new URL(r.url()).search}`;
    if (r.status() >= 400) erros.push(`${r.status()} em ${onde}`);
    // rota que não existe na API cai no index.html com 200
    else if (deDados(r) && (r.headers()["content-type"] ?? "").includes("text/html")) erros.push(`a API não conhece ${onde}`);
  });
  pagina.on("request", (r) => { if (deDados(r)) { abertas++; ultima = Date.now(); } });
  pagina.on("requestfinished", (r) => deDados(r) && fim());
  pagina.on("requestfailed", (r) => {
    if (deDados(r)) fim();
    // trocar de tela cancela o que a anterior ainda baixava: não é defeito
    if (!/ABORTED|cancell?ed/i.test(r.failure()?.errorText ?? "")) erros.push(`falha de rede em ${new URL(r.url()).pathname}: ${r.failure()?.errorText}`);
  });
  return {
    pagina,
    zerar() { erros = []; abertas = 0; ultima = Date.now(); },
    /** Sem chamada em andamento e sem "carregando" na tela por um instante. */
    async assentar() {
      const prazo = Date.now() + 20_000;
      while (Date.now() < prazo) {
        const quieta = abertas === 0 ? Date.now() - ultima : 0;
        // sem texto nenhum, espera mais: pode ser só o programa ainda chegando; depois disso, é tela vazia
        const tela = quieta > 200 ? await pagina.evaluate(ESTADO).catch(() => null) : null;
        if (tela && !tela.carregando && (tela.texto || quieta > 5000)) return;
        await pagina.waitForTimeout(40);
      }
      erros.push(`não terminou de carregar em 20 segundos (${abertas} chamadas em aberto)`);
    },
    async olhar() {
      const { texto } = await pagina.evaluate(ESTADO);
      return [...new Set([...erros, ...(texto.length < 40 ? [`tela vazia ("${texto}")`] : []), ...(await pagina.evaluate(OLHAR))])];
    },
  };
}

async function telas() {
  const { CLIENTE_FINAL } = await import(path.join(RAIZ, "frontend/src/components/navegacao.ts"));
  const rotas = [...fs.readFileSync(path.join(RAIZ, "frontend/src/main.tsx"), "utf8").matchAll(/<Route path="([a-z-]+)"/g)].map((m) => `/${m[1]}`);
  if (rotas.length < 20) throw new Error(`só achei ${rotas.length} rotas em main.tsx: o formato mudou?`);
  const doCliente = new Set([...CLIENTE_FINAL.flatMap((g) => g.telas.map((t) => t.para)), "/formulas", "/conta"]);
  return { escritorio: rotas.filter((r) => !SO_DO_CLIENTE.has(r)), cliente: [...doCliente] };
}

(async () => {
  const inicio = Date.now();
  const segundos = () => `${((Date.now() - inicio) / 1000).toFixed(0)} s`;
  const lista = await telas();
  const servidor = await subir();
  let navegador;
  const defeitos = [];
  let vistas = 0;
  try {
    const dados = await preparar(servidor.base);
    console.log(`escritório de demonstração pronto em ${segundos()}`);
    const jaDito = servidor.log().length;
    if (!dados.link) throw new Error("o pedido enviado não trouxe o link de resposta");
    navegador = await abrirNavegador();
    if (FOTOS) fs.mkdirSync(FOTOS, { recursive: true });

    const conferir = async (aba, quem, largura, nome, acao, destino = nome) => {
      aba.zerar();
      let achados;
      try {
        await acao();
        await aba.assentar();
        achados = await aba.olhar();
        const parou = new URL(aba.pagina.url()).pathname;
        if (destino && parou !== destino) achados.push(`foi parar em ${parou}`);
      } catch (e) { achados = [e.message.split("\n")[0]]; }
      vistas++;
      if (FOTOS) await aba.pagina.screenshot({ path: path.join(FOTOS, `${quem}-${largura}${nome.replace(/\W+/g, "-")}.png`), fullPage: true });
      // RECIBOS=1: abre o primeiro "Ver a conta" da tela e confere a janela (cabe na tela, sem rolagem de lado)
      if (process.env.RECIBOS && !achados.length) {
        const p = aba.pagina;
        const botao = p.getByRole("button", { name: /Ver a conta/ }).first();
        if (await botao.count() && await botao.isVisible()) {
          try {
            await botao.click();
            const janela = p.locator("dialog[open], [role=dialog]").first();
            // há "Ver a conta" que abre janela e há o que abre a conta na própria página
            const emJanela = await janela.waitFor({ timeout: 1500 }).then(() => true, () => false);
            if (emJanela) {
              const r = await janela.evaluate((e) => { const b = e.getBoundingClientRect(); return { sai: b.right > innerWidth + 1 || b.left < -1, larga: e.scrollWidth > e.clientWidth + 1 }; });
              if (r.sai) achados.push("Ver a conta: a janela sai da tela");
              if (r.larga) achados.push("Ver a conta: a janela rola para o lado");
            } else if (await p.evaluate(() => document.documentElement.scrollWidth > innerWidth + 1)) achados.push("Ver a conta: a página passa a rolar para o lado");
            if (FOTOS) await p.screenshot({ path: path.join(FOTOS, `${quem}-${largura}${nome.replace(/\W+/g, "-")}-recibo.png`) });
            await p.keyboard.press("Escape");
          } catch (e) { achados.push(`Ver a conta: ${e.message.split("\n")[0]}`); }
        }
      }
      for (const a of achados) defeitos.push(`${quem}, ${largura} px, ${nome}: ${a}`);
    };
    const abrir = (largura, token) => navegador.newContext({ viewport: { width: largura, height: largura < 600 ? 844 : 768 }, locale: "pt-BR", timezoneId: "America/Sao_Paulo", ...(process.env.ESCURO && { colorScheme: "dark" }),
      ...(token && { storageState: { cookies: [], origins: [{ origin: servidor.base, localStorage: [{ name: "ledvia:sessao", value: token }, { name: "contabil-ia:cliente", value: String(dados.empresa.id) }] }] } }) });

    const percorrer = async (quem, largura) => {
      const contexto = await abrir(largura, quem === "cliente" ? dados.cliente : dados.socia);
      const aba = await abrirAba(contexto);
      for (const rota of lista[quem].filter((r) => !SO || SO.includes(r))) await conferir(aba, quem, largura, rota, () => aba.pagina.goto(servidor.base + rota, { waitUntil: "commit" }));
      await contexto.close();
    };
    /** Sem sessão: a entrada de verdade (login, Carteira, Sair) e o link público de resposta. */
    const entrar = async (largura) => {
      const contexto = await abrir(largura);
      const aba = await abrirAba(contexto);
      const p = aba.pagina;
      await conferir(aba, "visitante", largura, "/ (login)", () => p.goto(servidor.base, { waitUntil: "commit" }), "/");
      await conferir(aba, "escritorio", largura, "/carteira (pelo login)", async () => {
        await p.fill("input[type=email]", SOCIA.email);
        await p.fill("input[type=password]", SOCIA.senha);
        await p.press("input[type=password]", "Enter");
        await p.waitForSelector(".tabela-carteira tbody tr");
      }, "/carteira");
      // outra pessoa entra no mesmo navegador: o cliente cai no mês dele, não na tela que a sócia deixou aberta
      await conferir(aba, "cliente", largura, "/ (depois de a sócia sair)", async () => {
        await p.evaluate(() => { document.querySelector(".menu-usuario").open = true; [...document.querySelectorAll(".menu-usuario button")].find((b) => b.textContent === "Sair").click(); });
        await p.fill("input[type=email]", CLIENTE.email);
        await p.fill("input[type=password]", CLIENTE.senha);
        await p.press("input[type=password]", "Enter");
        await p.waitForSelector(".app-cliente main h1, .app-cliente .caixa-erro");
      }, "/");
      await conferir(aba, "visitante", largura, "/r (link de resposta)", () => p.goto(servidor.base + dados.link, { waitUntil: "commit" }), dados.link);
      await contexto.close();
    };
    const trabalhos = LARGURAS.flatMap((l) => [() => percorrer("escritorio", l), () => percorrer("cliente", l), ...(SO ? [] : [() => entrar(l)])]);
    // duas abas por vez: mais que isso não acelera num computador de dois núcleos, como o do GitHub
    await Promise.all([0, 1].map(async () => { for (let t; (t = trabalhos.shift()); ) await t(); }));
    const avisos = servidor.log().slice(jaDito).split("\n").filter((l) => /WARN|ERROR|panick/.test(l));
    if (defeitos.length && avisos.length) console.error(`avisos do servidor:\n${avisos.slice(-15).join("\n")}\n`);
  } finally {
    await navegador?.close();
    servidor.parar();
  }
  if (vistas === 0) defeitos.push("nenhuma tela foi aberta");
  for (const d of defeitos) console.error(`FALHOU  ${d}`);
  console.log(`${vistas} telas abertas, ${defeitos.length} defeitos, ${segundos()}`);
  process.exitCode = defeitos.length ? 1 : 0;
})().catch((e) => { console.error(e); process.exit(1); });
