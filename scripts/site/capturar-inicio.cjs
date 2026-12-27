// Tira as capturas da página de entrada (site/inicio/img) da demo com dados fictícios.
//   python3 -m http.server 8724 -d frontend/dist-demo      # numa outra janela
//   node scripts/site/capturar-inicio.cjs <pasta temporária> [http://localhost:8724/]
//   python3 scripts/site/comprimir-inicio.py <pasta temporária>
// Só recorta a tela: nenhum número ou texto do produto é alterado. A barra da demo é escondida porque
// cobre a tela; a página diz, junto de cada imagem, que os dados são fictícios.
// Nunca abrir "Conversar 20 minutos": aquela tela traz o contato do fundador.
const path = require("node:path");
const raiz = path.join(__dirname, "../..");
const { chromium } = require(require.resolve("playwright", { paths: [path.join(raiz, "frontend"), raiz] }));

const saida = process.argv[2];
const url = process.argv[3] ?? "http://localhost:8724/";
if (!saida) throw new Error("diga a pasta temporária");

(async () => {
  const navegador = await chromium.launch();
  for (const tema of ["light", "dark"]) {
    for (const [nome, largura] of [["larga", 1000], ["estreita", 390]]) {
      const p = await navegador.newPage({ viewport: { width: largura, height: 1000 }, deviceScaleFactor: 2, colorScheme: tema, locale: "pt-BR" });
      const foto = (n, clip) => p.screenshot({ path: path.join(saida, `${n}-${nome}-${tema}.png`), clip, fullPage: true });
      const caixa = async (l) => {
        const b = await l.boundingBox();
        return { ...b, y: b.y + (await p.evaluate(() => scrollY)) };
      };
      await p.goto(url);
      await p.addStyleTag({ content: ".barra-demo{display:none!important}*{animation:none!important;transition:none!important}" });

      // 1. decisão de março, com a conta aberta
      const item = p.locator("article.oport", { hasText: "Padaria Pão Dourado" }).filter({ hasText: "no semestre, se optar" }).first();
      await item.getByText("Ver a conta").click();
      const f = largura < 600 ? 12 : 18; // folga dos lados
      const b = await caixa(item);
      const fim = await caixa(item.getByText("Esconder a conta"));
      await p.mouse.move(0, 0);
      await foto("decisao", { x: b.x - f, y: b.y + 2, width: b.width + 2 * f, height: fim.y + fim.height + 14 - b.y });

      // 2. fechamento para revisar
      if (largura < 600) await p.getByRole("button", { name: /menu/i }).first().click();
      await p.getByText("Fechamentos", { exact: true }).first().click();
      await p.locator("tr", { hasText: "Padaria" }).getByText("Abrir").click();
      const aprovar = p.getByRole("button", { name: "Aprovar o mês" }).first();
      await aprovar.waitFor();
      await p.waitForTimeout(800);
      const quadro = await caixa(p.locator("div,section").filter({ has: aprovar }).filter({ hasText: "Decidi" }).last());
      const titulo = await caixa(p.getByRole("heading", { name: "Novembro de 2026" }));
      const linha = await caixa(p.locator("tr:visible", { hasText: "Resultado" }).filter({ hasText: "margem" }).first());
      const m = 8;
      const topo = largura < 600 ? titulo.y : quadro.y;
      const base = largura < 600 ? quadro.y + quadro.height : linha.y + linha.height;
      await p.mouse.move(0, 0);
      await foto("fechamento", { x: quadro.x - m, y: topo - m, width: quadro.width + 2 * m, height: base - topo + 2 * m });

      // 3. de onde vem a receita: os lançamentos que somam
      if (largura > 600) await p.setViewportSize({ width: 880, height: 1000 });
      await p.waitForTimeout(300);
      await p.locator("button:visible", { hasText: "91.901,41" }).first().click();
      const janela = p.getByRole("dialog");
      await janela.waitFor();
      await p.waitForTimeout(600);
      await p.mouse.move(0, 0);
      const j = await janela.boundingBox();
      const linhas = janela.locator("tbody tr");
      const ate = await linhas.nth(largura < 600 ? 2 : 4).boundingBox();
      await p.screenshot({ path: path.join(saida, `recibo-${nome}-${tema}.png`), clip: { x: j.x + 6, y: j.y + 6, width: j.width - 12, height: ate.y + ate.height - j.y - 7 } });
      await p.close();
    }
  }
  await navegador.close();
})();
