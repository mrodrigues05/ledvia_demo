// Um mês inteiro de trabalho, pela tela: do arquivo do cliente ao aviso de mês fechado.
//   BACKEND=caminho FRONTEND_DIST=pasta node scripts/jornada/mes.cjs
// Ver README.md desta pasta.
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { DIST, SOCIA, subir, chamar, abrirNavegador } = require("../telas/servidor.cjs");
const { medidor, relatar } = require("./medidas.cjs");
const { montar, gerarXlsx, gerarOfx, lerXlsx, brl, REPETIDO, SEM_CONTA, DATA_ERRADA, SO_NO_BANCO } = require("./planilha.cjs");

const FOTOS = path.resolve(process.env.FOTOS ?? fs.mkdtempSync(path.join(os.tmpdir(), "ledvia-jornada-")));
const EMPRESA = "Padaria Trigo Dourado Ltda";
const CELIA = { nome: "Célia Prado", email: "celia@trigodourado.example", senha: "senha-da-celia-1" };
const MESES = "janeiro fevereiro março abril maio junho julho agosto setembro outubro novembro dezembro".split(" ");
/** Na planilha há nomes que a leitura sem IA não reconhece; o contador escolhe o grupo. "Zeca diversos" fica para depois. */
const GRUPOS = { "Encomendas festa": "Receita bruta", "bebidas p/ revenda": "Custos (CMV/CSP)", maquininha: "Despesas operacionais", contador: "Despesas operacionais", "gasolina entrega": "Despesas operacionais" };

const real = (c) => `${c < 0 ? "-" : ""}R$ ${brl(Math.abs(c))}`;
const plano = (t) => t.replace(/[\u00a0\u202f]/g, " ").replace(/−/g, "-").replace(/\s+/g, " ").trim();
const conferidos = [];
const defeitos = [];
let passo = "subir o sistema";
let atual = null;
let cliques = 0, campos = 0;
const telas = new Set();
const med = medidor();

/** O número da tela tem de ser o da planilha: senão a jornada para. */
function numero(onde, oQue, esperado, veio) {
  const igual = veio === esperado;
  conferidos.push([onde, oQue, esperado, veio, igual]);
  if (!igual) throw new Error(`${onde}: ${oQue} deveria ser ${esperado} e veio ${veio ?? "nada"}`);
}
/** Conferência de um defeito já corrigido: se voltar, a jornada para. */
function corrigido(nome, voltou) {
  if (voltou) throw new Error(`voltou o defeito: ${nome}`);
}
/** Defeito já relatado: não interrompe a jornada, mas aparece no fim (ESTRITO=1 faz a jornada falhar). */
async function defeito(nome, acontece, pagina) {
  defeitos.push([nome, acontece]);
  if (acontece && pagina) await foto(pagina, `defeito-${defeitos.length}`);
}
async function foto(pagina, nome) {
  await pagina.evaluate(() => scrollTo(0, 0));
  await pagina.screenshot({ path: path.join(FOTOS, `${nome}.png`), fullPage: true });
}

/** As mãos de quem usa: clicar, escrever, escolher e ler, sempre pelo que está escrito na tela. */
function pessoa(p) {
  const anotar = () => { const t = new URL(p.url()).pathname.replace(/^\/r\/.*/, "/r"); telas.add(t); med.tela(t); };
  let abertas = 0, ultima = Date.now();
  const deDados = (r) => new URL(r.url()).pathname.startsWith("/api/");
  const fim = (r) => { if (deDados(r)) { abertas--; ultima = Date.now(); } };
  p.on("request", (r) => { if (deDados(r)) { abertas++; ultima = Date.now(); } }).on("requestfinished", fim).on("requestfailed", fim);
  const m = {
    p,
    clicar: async (alvo) => { await alvo.click(); cliques++; anotar(); },
    botao: (nome, op) => m.clicar(p.getByRole("button", { name: nome, ...op })),
    link: (nome, op) => m.clicar(p.getByRole("link", { name: nome, ...op })),
    /** Menu de cima e, se houver, a aba de baixo. */
    menu: async (...nomes) => { for (const n of nomes) await m.clicar(p.getByRole("navigation").getByRole("link", { name: n, exact: true }).first()); await m.assentar(); },
    escrever: async (rotulo, texto) => { await p.getByLabel(rotulo).first().fill(texto); campos++; },
    escolher: async (rotulo, opcao) => { await p.getByLabel(rotulo, { exact: true }).selectOption({ label: opcao }); campos++; },
    enviar: async (nome, dados) => { await p.locator("input[type=file]").first().setInputFiles({ name: nome, mimeType: "application/octet-stream", buffer: dados }); cliques++; },
    ver: (texto) => p.getByText(texto).first().waitFor(),
    ler: async (onde = "main") => plano(await p.locator(onde).innerText()),
    /** Espera as chamadas terminarem e o "carregando" sumir. */
    assentar: async () => {
      await p.waitForTimeout(150);
      for (const prazo = Date.now() + 15_000; abertas > 0 || Date.now() - ultima < 250; ) {
        if (Date.now() > prazo) throw new Error("a tela não terminou de carregar em 15 segundos");
        await p.waitForTimeout(50);
      }
      await p.waitForFunction(() => !document.querySelector("main .skeleton, main .spinner, main [aria-busy=true]"));
      anotar();
    },
    entrar: async (base, quem) => {
      await p.goto(base);
      await m.escrever("E-mail", quem.email);
      await p.locator("input[type=password]").fill(quem.senha); campos++;
      await p.keyboard.press("Enter");
      await p.locator("header").getByText(quem.nome ?? "Sofia Martins").waitFor();
      await m.assentar();
    },
    /** Valor de uma linha da tabela pelo nome que está escrito nela (a coluna do mês é a segunda). */
    linha: async (nome) => plano(await p.locator("main tr").filter({ has: p.getByRole("cell", { name: nome, exact: true }).or(p.getByRole("rowheader", { name: nome, exact: true })) }).first().locator("td, th").nth(1).innerText()),
  };
  return m;
}

/** Um passo da jornada: se travar, a mensagem diz qual e a imagem mostra a tela. */
async function etapa(nome, acao) {
  passo = nome;
  const inicio = Date.now(), antes = cliques;
  med.inicio(nome, cliques, campos);
  await acao();
  med.fim(cliques, campos);
  console.log(`ok  ${nome} (${((Date.now() - inicio) / 1000).toFixed(1)} s, ${cliques - antes} cliques)`);
}

(async () => {
  const inicio = Date.now();
  fs.mkdirSync(FOTOS, { recursive: true });
  const veio = montar(), certa = montar({ corrigida: true });
  const [, anterior, mes] = certa.competencias;
  const [ano, m] = mes.split("-").map(Number);
  const soma = (t) => {
    const saidas = t.deducao + t.custo + t.despesa + t.financeiro + t["sem grupo"] + t["sem conta"];
    // "Zeca diversos" o contador classifica; o lançamento sem conta fica sem categoria, no pedido ao cliente
    return { receita: t.receita, saidas, resultado: t.receita - saidas, operacional: t.despesa + t["sem grupo"], ...t };
  };
  const V = soma(veio.totais[mes]), C = soma(certa.totais[mes]), A = soma(certa.totais[anterior]);
  const tudo = (l, f) => Object.values(l.totais).reduce((s, t) => s + soma(t)[f], 0);
  const luz = certa.linhas.find((l) => l.conta === "Luz" && l.comp === mes).centavos;

  const servidor = await subir(process.env.FRONTEND_DIST ?? DIST);
  let navegador;
  try {
    await chamar(servidor.base, null, "POST", "/api/configuracao-inicial", { escritorio: "Contabilidade Horizonte", nome: "Sofia Martins", ...SOCIA });
    navegador = await abrirNavegador();
    const abrir = async (largura) => {
      const c = await navegador.newContext({ viewport: { width: largura, height: largura < 600 ? 844 : 768 }, locale: "pt-BR", timezoneId: "America/Sao_Paulo", acceptDownloads: true, permissions: ["clipboard-read", "clipboard-write"] });
      // nada sai para a internet: o WhatsApp só é conferido, nunca aberto
      await c.route((u) => u.origin !== servidor.base, (r) => r.abort());
      const p = await c.newPage();
      p.setDefaultTimeout(10_000);
      p.on("pageerror", (e) => { throw new Error(`erro de script na tela: ${e.message}`); });
      p.on("response", (r) => r.status() >= 500 && console.error(`    resposta ${r.status()} em ${new URL(r.url()).pathname}`));
      return pessoa(p);
    };
    const s = await abrir(1366);
    atual = s.p;

    await etapa("entrar e criar o cliente", async () => {
      await s.entrar(servidor.base, SOCIA);
      await foto(s.p, "01-boas-vindas");
      await s.escrever("Nome / razão social", EMPRESA);
      await s.escrever("CNPJ", "11.222.333/0001-81");
      await s.escolher(/^Regime tributário/, "Simples Nacional");
      await s.escrever("Segmento", "Padaria");
      await s.botao("Criar cliente e enviar os dados");
      await s.p.waitForURL("**/fontes");
      await s.assentar();
    });

    await etapa("enviar a planilha e conferir a leitura", async () => {
      // a mesma planilha com as colunas "Entrou" e "Saiu", como muita gente escreve
      await s.enviar("livro-caixa-entrou-saiu.xlsx", gerarXlsx(veio, ["Entrou", "Saiu"]));
      await s.ver("Empresa encontrada");
      const lida = await s.ler();
      corrigido('colunas "Entrou" e "Saiu": as saídas são lidas como entradas, com o selo "soma confere ao centavo"', /saídas R\$ 0,00/.test(lida) || /entradas (R\$ [\d.,]+)/.exec(lida)?.[1] !== real(tudo(veio, "receita")) || /saídas (R\$ [\d.,]+)/.exec(lida)?.[1] !== real(tudo(veio, "saidas")));
      await s.botao("Descartar");

      await s.enviar("livro-caixa.xlsx", gerarXlsx(veio));
      await s.ver("Empresa encontrada");
      const t = await s.ler();
      numero("prévia da leitura", "lançamentos", `${veio.linhas.length - 1} lançamentos`, /\d+ lançamentos/.exec(t)?.[0]);
      numero("prévia da leitura", "entradas dos 3 meses", real(tudo(veio, "receita")), /entradas (R\$ [\d.,]+)/.exec(t)?.[1]);
      numero("prévia da leitura", "saídas dos 3 meses", real(tudo(veio, "saidas")), /saídas (R\$ [\d.,]+)/.exec(t)?.[1]);
      await s.clicar(s.p.locator("summary", { hasText: "1 linha ignorada" }));
      await s.ver(DATA_ERRADA[2]);
      for (const [conta, grupo] of Object.entries(GRUPOS)) await s.escolher(`Grupo de ${conta}`, grupo);
      await foto(s.p, "02-leitura");
      await s.botao(/^Gravar/);
      await s.p.getByRole("button", { name: "Abrir painel" }).or(s.p.getByRole("link", { name: "Abrir painel" })).waitFor();
      await s.assentar();
      const g = await s.ler();
      // a conferência só aparece depois que a tela termina de carregar a lista de achados
      await s.ver(/linha da planilha ficou de fora|Tudo confere/);
      const g2 = await s.ler();
      await foto(s.p, "02b-conferencia");
      corrigido('conferência diz "Tudo confere" com linha descartada por data que não existe e repetido', g2.includes("Tudo confere") || !g2.includes(DATA_ERRADA[2]) || !/possíve(l|is) duplicados? sem decisão/.test(g2));
    });

    await etapa("painel e fechamento batem com a planilha", async () => {
      await s.menu("Resumo");
      const t = await s.ler();
      numero("painel", "receita", real(V.receita), /Receita (R\$ [\d.,]+)/.exec(t)?.[1]);
      numero("painel", "despesa", real(V.saidas), /Despesa (R\$ [\d.,]+)/.exec(t)?.[1]);
      numero("painel", "resultado", real(V.resultado), /Resultado (-?R\$ [\d.,]+)/.exec(t)?.[1]);
      await foto(s.p, "03-painel");
      await s.menu("Fechamento");
      await s.ver("Olhe aqui");
      const f = await s.ler();
      numero("fechamento, rascunho", "sem grupo da DRE", real(V["sem grupo"] + V["sem conta"]), await s.linha("Despesas não classificadas"));
      await foto(s.p, "04-rascunho");
      corrigido('"Nada foi classificado por regra" com contas classificadas por palavra-chave na leitura', f.includes("Nada foi classificado nem conciliado por regra") || !f.includes("classificados na leitura da planilha"));
      if (!f.includes("Aumento em Luz")) throw new Error("o fechamento não avisou que a luz ficou quatro vezes maior");
    });

    await etapa("classificar as contas sem grupo", async () => {
      await s.link("Sem grupo da DRE");
      await s.assentar();
      await s.escolher("Grupo da DRE de Zeca diversos", "Despesas operacionais");
      const inventada = await s.p.getByLabel(`Grupo da DRE de ${SEM_CONTA[2]}`, { exact: true }).count();
      if (inventada) throw new Error(`o lançamento sem conta virou a conta "${SEM_CONTA[2]}", em vez de ficar sem categoria`);
      await s.ver("Não classificadas (0)");
      await foto(s.p, "05-plano-de-contas");
    });

    await etapa("decidir o repetido", async () => {
      await s.menu("Fechamento");
      await s.link("Possíveis duplicados");
      await s.assentar();
      const naTela = await s.p.getByRole("button", { name: /É duplicado/ }).count();
      await foto(s.p, "05b-duplicados");
      corrigido('"Possíveis duplicados" leva a uma tela onde o repetido não aparece nem pode ser decidido', naTela === 0 || !(await s.ler()).includes(REPETIDO[2]));
      // o caminho que resta: corrigir a planilha (repetido e data) e enviar de novo
      await s.enviar("livro-caixa-corrigido.xlsx", gerarXlsx(certa));
      await s.ver("Empresa encontrada");
      const t = await s.ler();
      numero("prévia da planilha corrigida", "saídas dos 3 meses", real(tudo(certa, "saidas")), /saídas (R\$ [\d.,]+)/.exec(t)?.[1]);
      await s.botao(/^Gravar/);
      await s.p.getByRole("button", { name: "Abrir painel" }).or(s.p.getByRole("link", { name: "Abrir painel" })).waitFor();
      await s.menu("Resumo");
      const r = await s.ler();
      numero("painel, planilha corrigida", "despesa", real(C.saidas), /Despesa (R\$ [\d.,]+)/.exec(r)?.[1]);
      numero("painel, planilha corrigida", "resultado", real(C.resultado), /Resultado (-?R\$ [\d.,]+)/.exec(r)?.[1]);
    });

    let link, zap;
    await etapa("checklist de cliente recém-criado, ainda sem extrato", async () => {
      await s.menu("Fechamento", "Checklist");
      await s.ver("Extrato bancário conciliado");
      const item = plano(await s.p.locator("li.checklist-item").filter({ hasText: "Extrato bancário conciliado" }).first().innerText());
      corrigido('sem extrato, o checklist diz "Extrato bancário conciliado: Feito"', !/Sem extrato/.test(item) || /\bFeito\b/.test(item));
      corrigido("cliente recém-criado já nasce com itens atrasados no checklist", (await s.p.getByText(/Atrasado ·/).count()) > 0);
      await foto(s.p, "checklist-sem-extrato");
    });

    await etapa("enviar o extrato e pedir ao cliente o que falta", async () => {
      await s.menu("Fechamento", "Pendências");
      await s.botao("Montar pedido");
      await s.ver(/Nada para pedir|para o cliente/);
      corrigido("sem extrato bancário, a pergunta que o próprio fechamento sugere (a luz quatro vezes maior) não entra no pedido ao cliente", !/luz|energia/i.test(await s.p.getByLabel("Texto").inputValue()));
      await foto(s.p, "05c-pedido-sem-extrato");
      await s.menu("Documentos");
      await s.enviar("extrato.ofx", gerarOfx(certa));
      await s.botao(/^Usar saldo inicial de R\$/);
      await s.ver("Tudo confere");
      await s.menu("Fechamento", "Pendências");
      await s.botao("Montar pedido");
      await s.ver("2 itens para o cliente");
      const texto = s.p.getByLabel("Texto");
      const pedido = await texto.inputValue();
      numero("pedido ao cliente", SO_NO_BANCO[0], real(SO_NO_BANCO[2]), /M SOUZA · (R\$ [\d.,]+)/.exec(plano(pedido))?.[1]);
      numero("pedido ao cliente", SEM_CONTA[2], real(SEM_CONTA[4]), new RegExp(`${SEM_CONTA[2]} · (R\\$ [\\d.,]+)`).exec(plano(pedido))?.[1]);
      await s.escrever("Texto", `${pedido}\n\nA conta de luz veio ${real(luz)}. Está certo?`);
      await s.botao("Salvar rascunho");
      await s.botao("Aprovar e enviar");
      await s.ver("Aguardando o cliente");
      const t = await s.ler();
      corrigido('o pedido aparece como "enviado" com data e hora sem nada ter saído do sistema', /Aguardando o cliente .*?enviado \d\d\/\d\d/.test(t) || !/pronto para enviar pelo WhatsApp/.test(t));
      zap = new URL(await s.p.getByRole("link", { name: "Enviar pelo WhatsApp" }).getAttribute("href")).searchParams.get("text");
      link = /https?:\S+\/r\/\w+/.exec(zap)?.[0];
      if (!link) throw new Error("a mensagem do WhatsApp não trouxe o link de resposta");
      await foto(s.p, "06-pedido");
    });

    await etapa("ajustes: levar os pagamentos para a conta do extrato", async () => {
      await s.menu("Fechamento", "Ajustes");
      await s.botao("Rodar o agente");
      await s.botao(/^Aprovar os \d+ pendentes/);
      await s.assentar();
      await foto(s.p, "07-ajustes");
    });

    await etapa("dar acesso ao cliente", async () => {
      await s.menu("Escritório");
      await s.botao("Novo acesso");
      await s.escrever(/^Nome/, "Rui Teste");
      await s.escrever("E-mail", "rui@horizonte.example");
      await s.botao("Enviar convite");
      await s.p.getByRole("cell", { name: "Rui Teste", exact: true }).waitFor();
      await s.assentar();
      const eq = await s.ler();
      corrigido('"Convite a caminho" e "Convite enviado" sem nenhum enviador de e-mail ligado', /Convite enviado|a caminho/.test(eq) || !/Convite na fila, sem enviador de e-mail/.test(eq) || !/Fila de envio/.test(eq));
      await s.botao("Novo acesso");
      await s.escrever(/^Nome/, CELIA.nome);
      await s.escrever("E-mail", CELIA.email);
      await s.clicar(s.p.getByLabel(/^Enviar convite/));
      await s.clicar(s.p.getByLabel(/^Cliente/));
      corrigido("o acesso de cliente vem marcado com outra empresa, não a aberta", plano(await s.p.getByRole("dialog").locator("select").evaluate((x) => x.selectedOptions[0]?.text ?? "")) !== EMPRESA);
      await s.escrever(/^Senha inicial/, CELIA.senha);
      await s.botao("Criar acesso");
      await s.p.getByRole("cell", { name: CELIA.nome, exact: true }).waitFor();
    });

    const baixar = async (nome) => {
      const [d] = await Promise.all([s.p.waitForEvent("download"), s.botao("Baixar Excel")]);
      const destino = path.join(FOTOS, nome);
      await d.saveAs(destino);
      return lerXlsx(fs.readFileSync(destino));
    };
    /** O botão da tela abre a impressão do navegador; aqui a mesma página vira PDF. */
    const pdf = async (nome) => {
      const destino = path.join(FOTOS, nome);
      await s.p.pdf({ path: destino, format: "A4" });
      try { return plano(execFileSync("pdftotext", ["-layout", destino, "-"], { encoding: "utf8" })); }
      catch { console.log("    pdftotext não está instalado: o texto do PDF não foi conferido"); return null; }
    };
    const frase = `A conta de luz subiu para ${real(luz)} e está em conferência.`;

    await etapa("gerar, editar e aprovar o fechamento", async () => {
      await s.menu("Carteira");
      await s.clicar(s.p.getByRole("cell", { name: EMPRESA }).getByText(EMPRESA));
      await s.assentar();
      await s.menu("Fechamento");
      // o extrato chegou depois do rascunho: o fechamento tem de pedir para gerar de novo
      const pediuDeNovo = (await s.p.getByRole("button", { name: "Gerar de novo" }).count()) > 0;
      if (pediuDeNovo) await s.botao("Gerar de novo");
      await s.p.getByRole("button", { name: "Gerar de novo" }).waitFor({ state: "detached" });
      await s.assentar();
      await s.botao("Editar texto");
      const resumo = await s.p.getByLabel("Resumo executivo").inputValue();
      await s.escrever("Resumo executivo", `${resumo.trim()} ${frase}`);
      await s.botao("Salvar texto");
      await s.ver(frase);
      const dre = { "Receita bruta": C.receita, "Deduções da receita": C.deducao, "Custos (CMV/CSP)": C.custo, "Despesas operacionais": C.operacional, "Despesas financeiras": C.financeiro, "Despesas não classificadas": C["sem conta"], Resultado: C.resultado };
      for (const [linha, valor] of Object.entries(dre)) numero("fechamento", linha, real(valor), await s.linha(linha));
      await foto(s.p, "08-fechamento");
      corrigido('extrato enviado depois do rascunho: não pede para gerar de novo e o mês sai com "extrato sem conciliar: sem problema", com R$ 890,00 sem lançamento', !pediuDeNovo || /Sem problema:[^.]*extrato sem conciliar/.test(await s.ler()));
      await s.clicar(s.p.locator("summary", { hasText: "Copiar ou baixar a prévia" }));
      if (!JSON.stringify(await baixar("previa.xlsx")).includes("Prévia")) throw new Error("o Excel do mês não aprovado saiu sem a marca de prévia");
      const antes = await pdf("previa.pdf");
      if (antes && !antes.includes("Prévia")) throw new Error("o PDF do mês não aprovado saiu sem a marca de prévia");
      await s.botao("Aprovar o mês");
      await s.ver(/^Falta resolver/);
      await foto(s.p, "09-aprovar");
      await s.clicar(s.p.getByLabel(/^Vi o que falta/));
      corrigido("a nota da revisão não avisa que o cliente vê", (await s.p.getByLabel(/^Nota da revisão/).count()) === 0 || !(await s.p.getByText("Nota da revisão (opcional, o cliente vê)").count()));
      await s.escrever(/^Nota da revisão/, "Nota que o cliente vê");
      await s.botao("Aprovar com pendências");
      await s.ver(/^Revisado por/);
      await s.assentar();
      await foto(s.p, "10-aprovado");
      const t = await s.ler();
      if (!/aviso por e-mail entrou na fila/.test(t)) throw new Error("a aprovação não disse o que ficou para o aviso ao cliente");
      if (/(e-mail|aviso)s? (foi |já foi )?enviado/i.test(t)) throw new Error("a tela diz que o aviso foi enviado, mas não há enviador ligado");
      corrigido("a aprovação põe o aviso na fila e não diz que não há enviador de e-mail ligado", !/Não há enviador de e-mail ligado/.test(t));
    });

    await etapa("baixar o Excel e o PDF oficiais", async () => {
      const linhas = await baixar("fechamento.xlsx");
      const valor = (nome) => { const l = linhas.find((x) => x[0] === nome); const n = l?.slice(1).find((c) => typeof c === "number"); return n === undefined ? undefined : real(Math.round(n * 100)); };
      numero("Excel", "receita", real(C.receita), valor("Receita"));
      numero("Excel", "despesa", real(C.saidas), valor("Despesa"));
      numero("Excel", "resultado", real(C.resultado), valor("Resultado"));
      // a aba Lançamentos: do cabeçalho até o total (o Excel do escritório tem outras abas com "Data")
      const ini = linhas.findIndex((l) => l[0] === "Data" && l[1] === "Descrição") + 1;
      const lanc = linhas.slice(ini, linhas.findIndex((l, i) => i >= ini && l[0] === "Total")).filter((l) => typeof l[0] === "number");
      numero("Excel", "lançamentos do mês", String(certa.linhas.filter((l) => l.comp === mes).length), String(lanc.length));
      const t = await pdf("fechamento.pdf");
      if (!t) return;
      if (t.includes("Prévia")) throw new Error("o PDF do mês aprovado ainda sai como prévia");
      numero("PDF", "receita bruta", real(C.receita), /Receita bruta (R\$ [\d.,]+)/.exec(t)?.[1]);
      numero("PDF", "despesas operacionais", real(C.operacional), /Despesas operacionais (R\$ [\d.,]+)/.exec(t)?.[1]);
      numero("PDF", "lucro", real(C.resultado), /Lucro (R\$ [\d.,]+)/.exec(t)?.[1]);
      numero("PDF", "saídas de caixa", real(C.saidas), /Saídas (R\$ [\d.,]+)/.exec(t)?.[1]);
      if (!t.includes(frase)) throw new Error("o texto editado não saiu no PDF");
      if (/R\$ [\d.,]+ por venda/.test(t)) throw new Error("receita lançada por quinzena virou \"valor médio por venda\" no PDF do cliente");
    });

    const c = await abrir(390);
    await etapa("o cliente vê o mês, no celular", async () => {
      atual = c.p;
      await c.entrar(servidor.base, CELIA);
      await c.ver(/^Lucro de/);
      const t = await c.ler();
      if (!t.includes("revisado pelo seu contador") || !t.includes(MESES[m - 1])) throw new Error(`o cliente não viu ${MESES[m - 1]} de ${ano} como revisado`);
      numero("visão do cliente", "vendas", real(C.receita), /Vendas e outras receitas .*?(R\$ [\d.,]+)/.exec(t)?.[1]);
      numero("visão do cliente", "custos e despesas", real(C.saidas), /Custos e despesas .*?(R\$ [\d.,]+)/.exec(t)?.[1]);
      numero("visão do cliente", "lucro", real(C.resultado), /Lucro de (R\$ [\d.,]+)/.exec(t)?.[1]);
      numero("visão do cliente", "diferença para o mês anterior", real(A.resultado - C.resultado), /(R\$ [\d.,]+) a menos/.exec(t)?.[1]);
      await foto(c.p, "11-cliente-mes-celular");
      await c.menu("Resultado detalhado");
      const d = await c.ler();
      numero("visão do cliente, detalhe", "lucro", real(C.resultado), await c.linha("Lucro"));
      await foto(c.p, "12-cliente-detalhe-celular");
      corrigido('o cliente vê o botão "Copiar explicação para o cliente", a lista "Perguntas para o cliente" ou as pendências internas', /Copiar explicação para o cliente|Perguntas para o cliente|Pendências Nenhuma pendência/.test(d));
    });

    await etapa("o cliente responde o pedido", async () => {
      await c.menu("Pedidos");
      await c.escrever("Sua resposta", "Foi o conserto da vitrine. A luz veio errada, já reclamei.");
      await c.botao("Responder", { exact: true });
      await c.ver("Resposta enviada ao escritório");
      await foto(c.p, "13-cliente-pedido-celular");
      atual = s.p;
      await s.menu("Pendências");
      await s.clicar(s.p.getByRole("button", { name: /Cliente respondeu/ }));
      await s.ver("Foi o conserto da vitrine");
      corrigido('o cliente respondeu e o item continua "sem resposta", com "0 de 1 item respondido"', !/[1-9] de \d+ ite(m|ns) respondidos?/.test(await s.ler()));
      // o mesmo pedido pelo link que iria no WhatsApp, sem senha
      atual = c.p;
      await c.p.goto(link);
      await c.ver(SO_NO_BANCO[0]);
      corrigido("a pergunta que o contador escreveu no texto do pedido não aparece no link do WhatsApp", !(await c.ler("body")).includes(real(luz)) || !zap.includes(real(luz)));
      await foto(c.p, "14-link-celular");
      await c.clicar(c.p.getByRole("listitem").filter({ hasText: SO_NO_BANCO[0] }).getByRole("button", { name: "Responder" }));
      await c.assentar();
      await foto(c.p, "15-link-responder-celular");
      await c.escrever("O que foi?", "Conserto da vitrine");
      await c.botao("Enviar resposta");
      await c.assentar();
      atual = s.p;
      await s.menu("DRE e revisão", "Pendências");
      await s.clicar(s.p.getByRole("button", { name: /Cliente respondeu/ }));
      await s.ver(/[12] de 2 itens respondidos/);
      await foto(s.p, "16-resposta-no-escritorio");
    });
    atual = null;
  } catch (e) {
    process.exitCode = 1;
    console.error(`\nTRAVOU em "${passo}": ${plano(e.message.split("\n").slice(0, 3).join(" "))}`);
    if (atual) {
      await atual.screenshot({ path: path.join(FOTOS, "travou.png"), fullPage: true }).catch(() => {});
      console.error(`tela: ${atual.url()}\nimagem: ${path.join(FOTOS, "travou.png")}`);
    }
  } finally {
    await navegador?.close();
    servidor.parar();
  }

  console.log(`\nNúmeros conferidos: ${conferidos.filter((x) => x[4]).length} de ${conferidos.length}`);
  for (const [onde, oQue, esperado, tela, igual] of conferidos) console.log(`${igual ? "  =" : "  ≠"} ${onde} · ${oQue}: planilha ${esperado}, tela ${tela}`);
  const vivos = defeitos.filter((d) => d[1]);
  console.log(`\nDefeitos já relatados que ainda acontecem: ${vivos.length} de ${defeitos.length}`);
  defeitos.forEach(([nome, vivo], i) => console.log(`  ${vivo ? "ainda" : "SUMIU"}  ${i + 1}. ${nome}`));
  if (process.env.ESTRITO && vivos.length) process.exitCode = 1;
  relatar("mes", med.etapas, !process.exitCode);
  console.log(`\n${process.exitCode ? "FALHOU" : "Jornada completa"} em ${((Date.now() - inicio) / 1000).toFixed(0)} s · ${cliques} cliques, ${campos} campos, ${telas.size} telas (${[...telas].join(" ")}) · imagens em ${FOTOS}`);
})().catch((e) => { console.error(e); process.exit(1); });
