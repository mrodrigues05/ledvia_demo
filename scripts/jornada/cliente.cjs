// O lado do cliente, num celular (iPhone 13, 390 px), em tema claro e escuro: entra pelo link do WhatsApp,
// responde o pedido (texto e anexo), entra com senha, vê o mês, responde em Pedidos, vê "Pagar" e o DAS e pergunta algo.
//   BACKEND=caminho FRONTEND_DIST=pasta node scripts/jornada/cliente.cjs
// Ver README.md desta pasta.
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { devices } = require("playwright");
const { DIST, CLIENTE, subir, preparar, chamar, abrirNavegador } = require("../telas/servidor.cjs");
const { medidor, relatar } = require("./medidas.cjs");

const FOTOS = path.resolve(process.env.FOTOS ?? fs.mkdtempSync(path.join(os.tmpdir(), "ledvia-cliente-")));
const CAIO = { ...CLIENTE, nome: "Caio Pereira" };
const MES = "2026-10"; // o último mês aprovado em preparar()
const { defaultBrowserType: _, ...IPHONE } = devices["iPhone 13"];

const brl = (v) => v.toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const real = (v) => `${v < 0 ? "-" : ""}R$ ${brl(Math.abs(v))}`;
const plano = (t) => t.replace(/[\u00a0\u202f]/g, " ").replace(/−/g, "-").replace(/\s+/g, " ").trim();
const conferidos = [];
/** Defeitos de tela: chave "tipo: elemento" → telas onde aparece e a primeira imagem. */
const achados = new Map();
const defeitos = [];
const med = medidor();
let passo = "subir o sistema";
let atual = null;
let cliques = 0, campos = 0;

/** Número da tela comparado com o do escritório: diferente é defeito (não para a jornada, mas aparece no fim). */
function numero(onde, oQue, esperado, veio) {
  const igual = veio === esperado;
  conferidos.push([onde, oQue, esperado, veio, igual]);
  if (!igual) defeitos.push([`número diferente do escritório: ${onde} · ${oQue} (escritório ${esperado}, cliente ${veio ?? "nada"})`, true]);
}
/** Conferência de um defeito já corrigido: se voltar, a jornada para. */
function corrigido(nome, voltou) {
  if (voltou) throw new Error(`voltou o defeito: ${nome}`);
}
function defeito(nome, acontece) { defeitos.push([nome, acontece]); }
async function foto(pagina, nome) {
  await pagina.evaluate(() => scrollTo(0, 0));
  const arquivo = path.join(FOTOS, `${nome}.png`);
  await pagina.screenshot({ path: arquivo, fullPage: true });
  return arquivo;
}

/** Roda dentro da página: o que trava ou confunde no celular. */
const OLHAR = () => {
  const r = [];
  const vw = document.documentElement.clientWidth;
  const nome = (e) => `<${e.tagName.toLowerCase()}${e.className && typeof e.className === "string" ? ` class="${e.className.split(" ")[0]}"` : ""}> "${(e.innerText || e.getAttribute("aria-label") || e.getAttribute("placeholder") || "").trim().replace(/\s+/g, " ").slice(0, 30)}"`;
  const visivel = (e) => { const s = getComputedStyle(e); const b = e.getBoundingClientRect(); return s.visibility !== "hidden" && s.display !== "none" && b.width > 0 && b.height > 0; };
  const sobra = document.documentElement.scrollWidth - vw;
  if (sobra > 0) r.push(["rolagem lateral", `${sobra} px`]);
  for (const e of document.querySelectorAll("a[href], button, input:not([type=hidden]), select, textarea, summary, [role=button]")) {
    // o que está dentro de um menu fechado (<details>) não aparece
    if (!visivel(e) || e.closest("[aria-hidden=true]") || (e.closest("details:not([open])") && e.tagName !== "SUMMARY")) continue;
    // a área de toque de uma caixa de marcar é o rótulo inteiro
    const alvo = e.matches("input[type=checkbox], input[type=radio]") && e.closest("label") ? e.closest("label") : e;
    const b = alvo.getBoundingClientRect();
    // link no meio do texto não precisa de 44 px (WCAG 2.5.8, exceção "inline")
    const noTexto = e.tagName === "A" && getComputedStyle(e).display === "inline" && (e.parentElement?.innerText.trim().length ?? 0) > e.innerText.trim().length + 5;
    // numa faixa com rolagem própria (as abas de cima), passar da borda é esperado: a pessoa arrasta
    const naFaixa = (() => { for (let x = e.parentElement; x && x !== document.body; x = x.parentElement) if (/auto|scroll/.test(getComputedStyle(x).overflowX)) return true; return false; })();
    // o texto do botão não cabe nele e vaza por cima do vizinho
    if (e.matches("a, button, summary") && e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX === "visible") r.push(["texto cortado", `${nome(e)} vaza ${e.scrollWidth - e.clientWidth} px`]);
    if (!naFaixa && (b.right > vw + 1 || b.left < -1)) r.push(["botão fora da tela", nome(e)]);
    else if (!noTexto && !e.disabled && (b.height < 43.5 || b.width < 43.5)) r.push(["alvo de toque < 44 px", `${nome(e)} ${Math.round(b.width)}×${Math.round(b.height)}`]);
  }
  for (const e of document.querySelectorAll("main *, header *, nav *")) {
    if (!e.firstChild || ![...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim()) || !visivel(e)) continue;
    const s = getComputedStyle(e);
    const corta = s.overflowX !== "visible" || s.textOverflow === "ellipsis" || s.webkitLineClamp !== "none";
    if (corta && (e.scrollWidth > e.clientWidth + 1 || (s.webkitLineClamp !== "none" && e.scrollHeight > e.clientHeight + 1))) r.push(["texto cortado", nome(e)]);
  }
  return r;
};

/** As mãos de quem usa, pelo que está escrito na tela. Igual a mes.cjs, com toque e leitura do celular. */
function pessoa(p) {
  let abertas = 0, ultima = Date.now();
  const deDados = (r) => new URL(r.url()).pathname.startsWith("/api/");
  const fim = (r) => { if (deDados(r)) { abertas--; ultima = Date.now(); } };
  p.on("request", (r) => { if (deDados(r)) { abertas++; ultima = Date.now(); } }).on("requestfinished", fim).on("requestfailed", fim);
  const m = {
    p,
    clicar: async (alvo) => { await alvo.tap(); cliques++; await m.assentar(); },
    botao: (nome, op) => m.clicar(p.getByRole("button", { name: nome, ...op }).first()),
    menu: async (nome) => m.clicar(p.getByRole("navigation").getByRole("link", { name: nome, exact: true }).first()),
    escrever: async (rotulo, texto) => { await p.getByLabel(rotulo).first().fill(texto); campos++; },
    anexar: async (nome, dados, mimeType) => { await p.locator("input[type=file]").first().setInputFiles({ name: nome, mimeType, buffer: dados }); cliques++; },
    ver: (texto) => p.getByText(texto).first().waitFor(),
    ler: async (onde = "main") => plano(await p.locator(onde).innerText()),
    assentar: async () => {
      await p.waitForTimeout(150);
      for (const prazo = Date.now() + 15_000; abertas > 0 || Date.now() - ultima < 250; ) {
        if (Date.now() > prazo) throw new Error("a tela não terminou de carregar em 15 segundos");
        await p.waitForTimeout(50);
      }
      await p.waitForFunction(() => !document.querySelector("main .skeleton, main .spinner, main [aria-busy=true]"));
      med.tela(new URL(p.url()).pathname.replace(/^\/r\/.*/, "/r"));
    },
    entrar: async (base, quem) => {
      await p.goto(base);
      await m.escrever("E-mail", quem.email);
      await p.locator("input[type=password]").fill(quem.senha); campos++;
      await p.keyboard.press("Enter");
      await p.locator("header").getByText(quem.nome).first().waitFor();
      await m.assentar();
    },
    /** Olha a tela como no celular, anota o que confunde e guarda a imagem. */
    olhar: async (tela, tema) => {
      const arquivo = await foto(p, `cliente-${tela}-${tema}`);
      for (const [tipo, oQue] of await p.evaluate(OLHAR)) {
        const chave = `${tipo}: ${oQue}`;
        if (!achados.has(chave)) achados.set(chave, { telas: new Set(), arquivo });
        achados.get(chave).telas.add(`${tela} ${tema}`);
      }
    },
  };
  return m;
}

async function etapa(nome, acao) {
  passo = nome;
  const inicio = Date.now(), antes = cliques, antesC = campos;
  med.inicio(nome, cliques, campos);
  await acao();
  med.fim(cliques, campos);
  console.log(`ok  ${nome} (${((Date.now() - inicio) / 1000).toFixed(1)} s, ${cliques - antes} cliques, ${campos - antesC} campos)`);
}

/** Um PNG de 1×1 fictício: a "foto do comprovante". */
const COMPROVANTE = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==", "base64");

(async () => {
  const inicio = Date.now();
  fs.mkdirSync(FOTOS, { recursive: true });
  const servidor = await subir(process.env.FRONTEND_DIST ?? DIST);
  let navegador;
  try {
    const { socia, empresa, link } = await preparar(servidor.base);
    if (!link) throw new Error("o pedido enviado não trouxe o link de resposta");
    // os números do escritório, para comparar com o que o cliente vê
    const e = `/api/clientes/${empresa.id}`;
    const esc = await chamar(servidor.base, socia, "GET", `${e}/resumo?competencia=${MES}`);
    const das = await chamar(servidor.base, socia, "GET", `${e}/simples?competencia=${MES}`).catch(() => null);
    navegador = await abrirNavegador();

    for (const tema of ["claro", "escuro"]) {
      const ctx = await navegador.newContext({ ...IPHONE, colorScheme: tema === "claro" ? "light" : "dark", locale: "pt-BR", timezoneId: "America/Sao_Paulo" });
      await ctx.route((u) => u.origin !== servidor.base, (r) => r.abort());
      const pg = await ctx.newPage();
      pg.setDefaultTimeout(10_000);
      pg.on("pageerror", (x) => { throw new Error(`erro de script na tela: ${x.message}`); });
      const c = pessoa(pg);
      atual = pg;
      const primeira = tema === "claro";

      await etapa(`${tema}: entrar pelo link do WhatsApp e responder`, async () => {
        await pg.goto(servidor.base + link);
        await c.assentar();
        await c.ver(/Responder|Acrescentar/);
        await c.olhar("link", tema);
        if (!primeira) return;
        const itens = pg.locator("li.resp-item");
        if ((await itens.count()) < 1) throw new Error("o link não mostrou nenhum item para responder");
        await c.clicar(itens.nth(0).getByRole("button", { name: "Responder" }));
        await c.escrever("O que foi?", "Pagamento do fornecedor de farinha.");
        await c.olhar("link-responder", tema);
        await c.botao("Enviar resposta");
        await c.ver("Pagamento do fornecedor de farinha.");
        if ((await itens.count()) > 1) {
          await c.clicar(itens.nth(1).getByRole("button", { name: "Responder" }));
          await c.anexar("comprovante.png", COMPROVANTE, "image/png");
          await c.ver("Anexo: comprovante.png");
          await c.botao("Enviar resposta");
          await c.ver("comprovante.png");
        }
      });

      await etapa(`${tema}: entrar e ver o mês`, async () => {
        await c.entrar(servidor.base, CAIO);
        await c.ver(/^(Lucro|Prejuízo) de/);
        const t = await c.ler();
        if (!t.includes("revisado pelo seu contador")) throw new Error("o cliente não viu o mês como revisado");
        if (primeira) {
          numero("Resumo", "vendas", real(esc.receita), /Vendas e outras receitas .*?(-?R\$ [\d.,]+)/.exec(t)?.[1]);
          numero("Resumo", "custos e despesas", real(esc.despesa), /Custos e despesas .*?(-?R\$ [\d.,]+)/.exec(t)?.[1]);
          numero("Resumo", "lucro", real(Math.abs(esc.resultado)), /(?:Lucro|Prejuízo) de (R\$ [\d.,]+)/.exec(t)?.[1]);
        }
        await c.olhar("resumo", tema);
      });

      await etapa(`${tema}: responder o pedido em Pedidos`, async () => {
        await c.menu("Pedidos");
        const cab = pg.locator("button.pedido-cab").first();
        await cab.waitFor();
        if ((await cab.getAttribute("aria-expanded")) !== "true") await c.clicar(cab);
        await c.olhar("pedidos", tema);
        if (!primeira) return;
        await c.escrever("Sua resposta", "As duas saídas são da farinha; o comprovante foi pelo link.");
        await c.botao(/^(Responder|Atualizar resposta)$/);
        await c.ver("Resposta enviada ao escritório");
      });

      await etapa(`${tema}: ver o que pagar e a conta do DAS`, async () => {
        await c.menu("Pagar");
        await c.ver("Contas vencidas");
        const t = await c.ler();
        await c.olhar("pagar", tema);
        if (das && primeira) numero("Pagar", "DAS estimado", real(das.das_estimado), /Simples Nacional \(DAS\), estimativa .*?(R\$ [\d.,]+)/.exec(t)?.[1]);
        if (primeira) numero("Pagar", "contas vencidas", real(esc.a_pagar_vencido), /Contas vencidas .*?(R\$ [\d.,]+)/.exec(t)?.[1]);
        if (das) {
          await c.botao(/Simples Nacional \(DAS\), estimativa/);
          await pg.getByRole("dialog").waitFor();
          await c.olhar("pagar-das", tema);
          await pg.keyboard.press("Escape");
          await pg.getByRole("dialog").waitFor({ state: "detached" });
        }
      });

      await etapa(`${tema}: perguntar ao escritório`, async () => {
        await c.menu("Perguntar");
        await c.olhar("perguntar", tema);
        if (!primeira) return;
        await c.escrever("Sua pergunta", "Qual foi a receita de outubro?");
        await c.botao(/Enviar/);
        await pg.locator(".chat-lista").getByText(/R\$ [\d.,]+/).first().waitFor({ timeout: 20_000 });
        const t = plano(await pg.locator(".chat-lista").innerText());
        numero("Perguntar", "receita de outubro", real(esc.receita), /R\$ [\d.]+,\d\d/.exec(t.slice(t.indexOf("receita de outubro?") + 19))?.[0]);
        await c.olhar("perguntar-resposta", tema);
      });
      await ctx.close();
    }
    atual = null;
  } catch (x) {
    process.exitCode = 1;
    console.error(`\nTRAVOU em "${passo}": ${plano(x.message.split("\n").slice(0, 3).join(" "))}`);
    if (atual) {
      await atual.screenshot({ path: path.join(FOTOS, "travou.png"), fullPage: true }).catch(() => {});
      console.error(`tela: ${atual.url()}\nimagem: ${path.join(FOTOS, "travou.png")}`);
    }
  } finally {
    await navegador?.close();
    servidor.parar();
  }

  // defeitos de tela já corrigidos no portal do cliente: se voltarem, a jornada falha
  const CORRIGIDOS = [
    ['o nome no topo (menu "Minha conta"/"Sair") com 37 px de altura', /^alvo de toque.*<summary>/],
    ['a aba "E se…" com 32 px de largura', /^alvo de toque.*"E se…"/],
    ['botões com 34 px de altura ("Atualizar resposta", "Nova conversa")', /^alvo de toque.*<button class="btn">/],
    ['o "Fechar" da conta do DAS com 30×30 px', /^alvo de toque.*"Fechar"/],
    ['as abas de cima ("Resumo", "Dia a dia", "Resultado detalhado", "Planejamento") encavaladas, o texto de uma sobre a outra', /^texto cortado: <a( class="active")?> "(Resumo|Dia a dia|Resultado detalhado|Planejamento|E se…)" vaza/],
    ['links soltos com 15 a 18 px ("Ver o resultado detalhado", "Ver a prévia", "Como calculamos")', /^alvo de toque.*class="(link|selo-link)"/],
  ];
  const fora = [];
  if (!process.exitCode) {
    try {
      for (const [nome, padrao] of CORRIGIDOS) corrigido(nome, [...achados.keys()].some((k) => padrao.test(k)));
    } catch (x) { process.exitCode = 1; console.error(`\n${x.message}`); }
  }
  for (const [chave, { telas, arquivo }] of achados) fora.push([`${chave} (${[...telas].join(", ")}) · ${arquivo}`, true]);
  defeitos.push(...fora);
  console.log(`\nNúmeros comparados com o escritório: ${conferidos.filter((x) => x[4]).length} de ${conferidos.length}`);
  for (const [onde, oQue, esperado, tela, igual] of conferidos) console.log(`${igual ? "  =" : "  ≠"} ${onde} · ${oQue}: escritório ${esperado}, cliente ${tela}`);
  const vivos = defeitos.filter((d) => d[1]);
  console.log(`\nDefeitos no celular: ${vivos.length} de ${defeitos.length} acontecem`);
  defeitos.forEach(([nome, vivo], i) => console.log(`  ${vivo ? "ainda" : "SUMIU"}  ${i + 1}. ${nome}`));
  if (process.env.ESTRITO && vivos.length) process.exitCode = 1;
  relatar("cliente", med.etapas, !process.exitCode);
  console.log(`\n${process.exitCode ? "FALHOU" : "Jornada completa"} em ${((Date.now() - inicio) / 1000).toFixed(0)} s · ${cliques} cliques, ${campos} campos · imagens em ${FOTOS}`);
})().catch((x) => { console.error(x); process.exit(1); });
