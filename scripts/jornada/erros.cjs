// O mês quando dá errado, pela tela: arquivo trocado, reenvio corrigido, nota cancelada, mês reaberto,
// extrato com o que a planilha não tem e cliente que responde errado.
//   BACKEND=caminho FRONTEND_DIST=pasta node scripts/jornada/erros.cjs
// Ver README.md desta pasta.
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { medidor, relatar } = require("./medidas.cjs");
const { DIST, SOCIA, subir, chamar, abrirNavegador } = require("../telas/servidor.cjs");
const { montar, gerarXlsx, gerarOfx, brl, SO_NO_BANCO } = require("./planilha.cjs");
const { outroCliente, soDoMes, trocarValor, trocarHistorico, tirar } = require("./arquivos-errados.cjs");
const { nfeVenda, cancelamento } = require("./notas.cjs");

const FOTOS = path.resolve(process.env.FOTOS ?? fs.mkdtempSync(path.join(os.tmpdir(), "ledvia-erros-")));
const OLHAR = !!process.env.OLHAR;
const EMPRESA = "Padaria Trigo Dourado Ltda";
const CNPJ = "11222333000181";
const CELIA = { nome: "Célia Prado", email: "celia@trigodourado.example", senha: "senha-da-celia-1" };
const GRUPOS = { "Encomendas festa": "Receita bruta", "bebidas p/ revenda": "Custos (CMV/CSP)", maquininha: "Despesas operacionais", contador: "Despesas operacionais", "gasolina entrega": "Despesas operacionais" };
const VENDA_NF = "Bolos e salgados por encomenda";
const NUMERO_NF = 1207;

const real = (c) => `${c < 0 ? "-" : ""}R$ ${brl(Math.abs(c))}`;
const plano = (t) => t.replace(/[\u00a0\u202f]/g, " ").replace(/−/g, "-").replace(/\s+/g, " ").trim();
const conferidos = [];
const defeitos = [];
const situacoes = [];
let passo = "subir o sistema";
let atual = null;
let cliques = 0, campos = 0;
const med = medidor();

function numero(onde, oQue, esperado, veio) {
  const igual = veio === esperado;
  conferidos.push([onde, oQue, esperado, veio, igual]);
  if (!igual) throw new Error(`${onde}: ${oQue} deveria ser ${esperado} e veio ${veio ?? "nada"}`);
}
/** Conferência de um defeito já corrigido: se voltar, a jornada para. */
function corrigido(nome, voltou) {
  if (voltou) throw new Error(`voltou o defeito: ${nome}`);
}
/** Defeito achado nesta jornada: não interrompe, aparece no fim com a imagem (ESTRITO=1 faz falhar). */
async function defeito(nome, acontece, pagina) {
  const foto_ = acontece && pagina ? `defeito-${defeitos.length + 1}` : null;
  defeitos.push([nome, acontece, foto_]);
  if (foto_) await foto(pagina, foto_);
}
async function foto(pagina, nome) {
  await pagina.evaluate(() => scrollTo(0, 0));
  await pagina.screenshot({ path: path.join(FOTOS, `${nome}.png`), fullPage: true });
}

function pessoa(p) {
  let abertas = 0, ultima = Date.now();
  const deDados = (r) => new URL(r.url()).pathname.startsWith("/api/");
  const fim = (r) => { if (deDados(r)) { abertas--; ultima = Date.now(); } };
  p.on("request", (r) => { if (deDados(r)) { abertas++; ultima = Date.now(); } }).on("requestfinished", fim).on("requestfailed", fim);
  const m = {
    p,
    clicar: async (alvo) => { await alvo.click(); cliques++; await m.assentar(); },
    botao: (nome, op) => m.clicar(p.getByRole("button", { name: nome, ...op }).first()),
    link: (nome, op) => m.clicar(p.getByRole("link", { name: nome, ...op }).first()),
    menu: async (...nomes) => { for (const n of nomes) await m.clicar(p.getByRole("navigation").getByRole("link", { name: n, exact: true }).first()); },
    escrever: async (rotulo, texto) => { await p.getByLabel(rotulo).first().fill(texto); campos++; },
    escolher: async (rotulo, opcao) => { await p.getByLabel(rotulo, { exact: true }).selectOption({ label: opcao }); campos++; },
    enviar: async (nome, dados) => { await p.locator("input[type=file]").first().setInputFiles({ name: nome, mimeType: "application/octet-stream", buffer: dados }); cliques++; await m.assentar(); },
    /** F5 (telas que não se atualizam sozinhas). */
    recarregar: async () => { await p.reload(); cliques++; await m.assentar(); },
    /** Abre o pedido (o cabeçalho abre e fecha: só clica se estiver fechado). */
    abrirPedido: async (nome) => { const cab = p.getByRole("button", { name: nome }).first(); await cab.waitFor({ timeout: 10_000 }); if ((await cab.getAttribute("aria-expanded")) !== "true") await m.clicar(cab); },
    /** Volta para a aba (a tela de Pendências consulta de novo ao ganhar o foco); não conta clique. */
    voltarFoco: async () => { await p.bringToFront(); await p.evaluate(() => { window.dispatchEvent(new Event("focus")); document.dispatchEvent(new Event("visibilitychange")); }); await m.assentar(); },
    ver: (texto) => p.getByText(texto).first().waitFor(),
    tem: async (texto) => (await p.getByText(texto).count()) > 0,
    ler: async (onde = "main") => plano(await p.locator(onde).innerText()),
    olhar: async (nome) => { if (!OLHAR) return; console.log(`\n----- ${nome} (${p.url()})\n${(await p.locator("main").innerText()).replace(/\n{2,}/g, "\n")}\n-----`); await foto(p, `olhar-${nome}`); },
    assentar: async () => {
      await p.waitForTimeout(150);
      for (const prazo = Date.now() + 20_000; abertas > 0 || Date.now() - ultima < 250; ) {
        if (Date.now() > prazo) throw new Error("a tela não terminou de carregar em 20 segundos");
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
      await p.locator("header").getByText(quem.nome ?? "Sofia Martins").waitFor();
      await m.assentar();
    },
    linha: async (nome) => plano(await p.locator("main tr").filter({ has: p.getByRole("cell", { name: nome, exact: true }).or(p.getByRole("rowheader", { name: nome, exact: true })) }).first().locator("td, th").nth(1).innerText()),
  };
  return m;
}

/** Um passo: se travar, diz qual e guarda a tela. Conta os cliques de cada situação. */
async function etapa(nome, acao) {
  passo = nome;
  const inicio = Date.now(), antes = cliques, antesC = campos;
  med.inicio(nome, cliques, campos);
  const r = await acao();
  med.fim(cliques, campos);
  const s = ((Date.now() - inicio) / 1000).toFixed(1);
  console.log(`ok  ${nome} (${s} s, ${cliques - antes} cliques, ${campos - antesC} campos)`);
  return r;
}
/** Uma situação do que dá errado: resolveu só pela tela? Com quantos cliques? Os números ficaram certos? */
function situacao(nome, resolveu, cliquesGastos, numerosCertos, nota) {
  situacoes.push({ nome, resolveu, cliques: cliquesGastos, numerosCertos, nota });
}

(async () => {
  const inicio = Date.now();
  fs.mkdirSync(FOTOS, { recursive: true });
  const base0 = montar({ corrigida: true });
  const [, , mes] = base0.competencias;
  // a venda por encomenda cita a nota, como o cliente costuma escrever
  const certa = trocarHistorico(base0, mes, VENDA_NF, `${VENDA_NF} NF ${NUMERO_NF}`);
  const VENDA = `${VENDA_NF} NF ${NUMERO_NF}`;
  const soma = (linhas) => {
    const t = { receita: 0, saidas: 0 };
    for (const l of linhas) t[l.grupo === "receita" ? "receita" : "saidas"] += l.centavos;
    return { ...t, resultado: t.receita - t.saidas };
  };
  const doMes = (d) => soma(d.linhas.filter((l) => l.comp === mes));

  const servidor = await subir(process.env.FRONTEND_DIST ?? DIST);
  let navegador;
  try {
    await chamar(servidor.base, null, "POST", "/api/configuracao-inicial", { escritorio: "Contabilidade Horizonte", nome: "Sofia Martins", ...SOCIA });
    navegador = await abrirNavegador();
    const abrir = async (largura) => {
      const c = await navegador.newContext({ viewport: { width: largura, height: largura < 600 ? 844 : 768 }, colorScheme: largura < 600 ? "dark" : "light", locale: "pt-BR", timezoneId: "America/Sao_Paulo", acceptDownloads: true });
      await c.route((u) => u.origin !== servidor.base, (r) => r.abort());
      const p = await c.newPage();
      p.setDefaultTimeout(10_000);
      p.on("pageerror", (e) => { throw new Error(`erro de script na tela: ${e.message}`); });
      p.on("response", (r) => r.status() >= 500 && console.error(`    resposta ${r.status()} em ${new URL(r.url()).pathname}`));
      return pessoa(p);
    };
    const s = await abrir(1366);
    atual = s.p;
    const painel = async () => {
      await s.menu("Resumo");
      const t = await s.ler();
      return { receita: /Receita (R\$ [\d.,]+)/.exec(t)?.[1], despesa: /Despesa (R\$ [\d.,]+)/.exec(t)?.[1], resultado: /Resultado (-?R\$ [\d.,]+)/.exec(t)?.[1], texto: t };
    };
    /** `doDefeito`: a diferença é a consequência de um defeito anotado logo antes (não derruba a jornada). */
    const conferePainel = async (onde, d, doDefeito) => {
      const v = doMes(d), t = await painel();
      const certo = t.receita === real(v.receita) && t.despesa === real(v.saidas) && t.resultado === real(v.resultado);
      conferidos.push([onde, "receita", real(v.receita), t.receita, t.receita === real(v.receita), doDefeito]);
      conferidos.push([onde, "despesa", real(v.saidas), t.despesa, t.despesa === real(v.saidas), doDefeito]);
      conferidos.push([onde, "resultado", real(v.resultado), t.resultado, t.resultado === real(v.resultado), doDefeito]);
      return certo;
    };

    await etapa("entrar, criar o cliente e gravar a planilha do trimestre", async () => {
      await s.entrar(servidor.base, SOCIA);
      await s.escrever("Nome / razão social", EMPRESA);
      await s.escrever("CNPJ", "11.222.333/0001-81");
      await s.escolher(/^Regime tributário/, "Simples Nacional");
      await s.botao("Criar cliente e enviar os dados");
      await s.p.waitForURL("**/fontes");
      await s.enviar("livro-caixa.xlsx", gerarXlsx(certa));
      await s.ver("Empresa encontrada");
      for (const [conta, grupo] of Object.entries(GRUPOS)) await s.escolher(`Grupo de ${conta}`, grupo);
      await s.botao(/^Gravar/);
      await s.p.getByRole("button", { name: "Abrir painel" }).or(s.p.getByRole("link", { name: "Abrir painel" })).waitFor();
      if (!(await conferePainel("painel, planilha certa", certa))) throw new Error("o painel não bate com a planilha certa já no começo");
    });

    const irPara = async (empresa) => {
      await s.menu("Carteira");
      await s.clicar(s.p.getByRole("main").getByText(empresa, { exact: true }).first());
    };
    const noMes = async (comp) => { await s.p.locator("main input[type=month]").first().fill(comp); campos++; await s.assentar(); };
    const gravarEm = async () => s.p.locator("main select").filter({ has: s.p.locator("option", { hasText: "Não gravar esta empresa" }) }).first().evaluate((e) => e.selectedOptions[0]?.textContent);
    const gravar = async () => {
      await s.botao(/^Gravar/);
      await s.p.getByRole("button", { name: "Abrir painel" }).or(s.p.getByRole("link", { name: "Abrir painel" })).first().waitFor();
      await s.assentar();
      // o que a gravação diz: novas, já estavam e mudaram de valor
      const comp = s.p.locator("main .imp-resultado .imp-comparacao");
      if (await comp.count()) return plano(await comp.first().innerText());
      return plano(await s.p.getByText(/linhas? nova/).first().innerText().catch(() => ""));
    };
    const cartaoEmpresa = async () => plano(await s.p.locator("main").getByText("Gravar em").first().locator("xpath=ancestor::*[contains(., 'lançamentos')][1]").innerText());
    /** Receita, despesa e resultado do painel no mês escolhido, contra a conta por fora. */
    const confereMes = async (onde, comp, esperado) => {
      await s.menu("Resumo"); await noMes(comp);
      const t = await s.ler();
      const veio = { receita: /Receita (R\$ [\d.,]+)/.exec(t)?.[1], despesa: /Despesa (R\$ [\d.,]+)/.exec(t)?.[1] };
      conferidos.push([onde, `receita ${comp}`, real(esperado.receita), veio.receita, veio.receita === real(esperado.receita)]);
      conferidos.push([onde, `despesa ${comp}`, real(esperado.saidas), veio.despesa, veio.despesa === real(esperado.saidas)]);
      return veio.receita === real(esperado.receita) && veio.despesa === real(esperado.saidas);
    };

    // ---------- a segunda empresa: a mercearia, com outubro já gravado ----------
    const MERC = "Mercearia Boa Vista Ltda";
    const outubro = base0.competencias[1];
    await etapa("criar a segunda empresa e gravar o mês anterior dela", async () => {
      await s.menu("Carteira");
      await s.botao("Novo cliente");
      await s.escrever("Nome / razão social", MERC);
      await s.escolher(/^Regime tributário/, "Simples Nacional");
      await s.botao("Criar cliente e enviar os dados");
      await s.p.waitForURL("**/fontes");
      await s.enviar(`caixa-${outubro}.csv`, outroCliente(outubro).buffer);
      await s.ver("Empresa encontrada");
      await gravar();
    });

    // ---------- 2. a planilha de outro mês ----------
    await etapa("2. planilha de outro mês: o cliente manda outubro de novo no lugar de novembro", async () => {
      await irPara(MERC);
      await s.menu("Documentos", "Fontes de dados");
      const antes = cliques;
      await s.enviar(`caixa-${mes}.csv`, outroCliente(outubro).buffer);
      await s.ver("Empresa encontrada");
      const cartao = await cartaoEmpresa();
      await s.olhar("2a-previa-mes-trocado");
      await foto(s.p, "2a-previa-mes-trocado");
      const tudoJaEstava = /\b0 linhas novas, 6 já estavam na base, 0 mudaram de valor/;
      const avisouAntes = tudoJaEstava.test(cartao);
      const r = await gravar();
      await s.olhar("2b-gravado-mes-trocado");
      const disse = tudoJaEstava.test(r);
      corrigido(`outubro mandado de novo como "caixa-${mes}.csv": a prévia ou a gravação não dizem que as 6 linhas já estavam na base (prévia: "${cartao}"; gravação: "${r}")`, !avisouAntes || !disse);
      const outubroCerto = await confereMes("painel, mês trocado gravado", outubro, outroCliente(outubro).total);
      // o arquivo certo chega com o mesmo nome
      await s.menu("Documentos", "Fontes de dados");
      await s.enviar(`caixa-${mes}.csv`, outroCliente(mes).buffer);
      await s.ver("Empresa encontrada");
      await gravar();
      await s.olhar("2c-arquivo-certo");
      const tirar_ = s.p.getByRole("button", { name: /Foram excluídos/ });
      const pediuDecisao = await tirar_.count();
      if (pediuDecisao) { await foto(s.p, "2c-exclusao-suspensa"); await s.clicar(tirar_.first()); await s.olhar("2d-excluidos"); }
      const certoOut = await confereMes("painel, depois do arquivo certo", outubro, outroCliente(outubro).total);
      const certoNov = await confereMes("painel, depois do arquivo certo", mes, outroCliente(mes).total);
      situacao("planilha de outro mês", outubroCerto && certoOut && certoNov, cliques - antes, outubroCerto && certoOut && certoNov,
        `${disse ? "a gravação disse que nada era novo" : "a gravação não disse que nada era novo"}${pediuDecisao ? "; pediu para decidir o que saiu" : ""}`);
    });
    // ---------- 3. a mesma planilha de novo, com uma correção ----------
    const LUZ = "Conta de energia";
    const corrigida = trocarValor(certa, mes, LUZ, 194090);
    let dados = corrigida.dados;
    await etapa("3. reenvio da mesma planilha com a luz corrigida", async () => {
      await irPara(EMPRESA);
      await s.menu("Documentos", "Fontes de dados");
      const antes = cliques;
      await s.enviar("livro-caixa.xlsx", gerarXlsx(dados));
      await s.ver("Empresa encontrada");
      const cartao = await cartaoEmpresa();
      await s.olhar("3a-previa-reenvio");
      const r = await gravar();
      await s.olhar("3b-reenvio-gravado");
      const suspensa = s.p.getByRole("button", { name: /Foram excluídos/ });
      const pediu = await suspensa.count();
      if (pediu) await s.clicar(suspensa.first());
      const t = await s.ler();
      await foto(s.p, "3b-reenvio-gravado");
      const disseOQueMudou = /saiu das contas|saíram das contas|substitu|alterad|mudou/i.test(t) && t.includes(brl(764090));
      // só a luz mudou: 0 novas, 80 já estavam, 1 mudou de valor, com antes → depois, na prévia e na gravação
      const contou = (x) => /\b0 linhas novas, 80 já estavam na base, 1 mudou de valor/.test(x) && x.includes(`${real(764090)} → ${real(194090)}`);
      corrigido(`reenvio com a luz de ${real(764090)} corrigida para ${real(194090)}: a prévia ou a gravação não dizem que só um valor mudou (prévia: "${cartao}"; gravação: "${r}")`, !contou(cartao) || !contou(r) || !disseOQueMudou);
      const ok = await conferePainel("painel, depois do reenvio corrigido", dados);
      await s.menu("Fechamento");
      const f = await s.ler();
      const resultado = await s.linha("Resultado");
      conferidos.push(["fechamento, depois do reenvio", "resultado", real(doMes(dados).resultado), resultado, resultado === real(doMes(dados).resultado)]);
      await s.olhar("3c-fechamento-reenvio");
      situacao("reenvio da mesma planilha com correção", ok, cliques - antes, ok && resultado === real(doMes(dados).resultado), disseOQueMudou ? "a tela disse o que mudou" : "a tela não disse o que mudou");
      if (f.includes(brl(764090)) && !OLHAR) console.log("    o fechamento ainda cita a luz antiga");
    });

    // ---------- 4. o extrato tem um PIX que a planilha não tem; 5. o cliente responde errado ----------
    let link;
    const despesaExtra = SO_NO_BANCO[2];
    await etapa("4. extrato com um PIX que não está na planilha: perguntar ao cliente", async () => {
      await s.menu("Documentos", "Fontes de dados");
      await s.enviar("extrato.ofx", gerarOfx(dados));
      const saldo = s.p.getByRole("button", { name: /^Usar saldo inicial de R\$/ });
      if (await saldo.count()) await s.clicar(saldo.first());
      await s.menu("Fechamento", "Pendências");
      await s.botao("Montar pedido");
      await s.ver(/ite(m|ns) para o cliente|Nada para pedir/);
      await s.olhar("4a-pedido");
      await s.botao("Salvar rascunho");
      await s.botao("Aprovar e enviar");
      await s.ver("Aguardando o cliente");
      const zap = new URL(await s.p.getByRole("link", { name: "Enviar pelo WhatsApp" }).first().getAttribute("href")).searchParams.get("text");
      link = /https?:\S+\/r\/\w+/.exec(zap)?.[0];
      if (!link) throw new Error("a mensagem do WhatsApp não trouxe o link de resposta");
    });

    const c = await abrir(390);
    let perguntouDeNovo = false;
    await etapa("5. o cliente responde errado e o escritório pede de novo", async () => {
      atual = c.p;
      await c.p.goto(link);
      await c.ver(SO_NO_BANCO[0]);
      await c.clicar(c.p.getByRole("listitem").filter({ hasText: SO_NO_BANCO[0] }).getByRole("button", { name: "Responder" }));
      await c.escrever("O que foi?", "Foi venda no cartão");
      await c.botao("Enviar resposta");
      await foto(c.p, "5a-cliente-responde-errado-celular");
      atual = s.p;
      const antes = cliques;
      // sem F5: a tela de Pendências se atualiza sozinha (a cada 30 s com a aba visível, ou ao voltar o foco)
      await s.voltarFoco();
      await s.abrirPedido(/Cliente respondeu/);
      await s.ver("Foi venda no cartão");
      await s.olhar("5b-resposta-errada");
      const botoes = (await s.p.locator("main button, main a").allInnerTexts()).map(plano);
      const devolver = botoes.find((b) => /devolver|pedir de novo|perguntar de novo|reabrir|não (é|serve)|recusar/i.test(b));
      corrigido('o cliente respondeu errado ("Foi venda no cartão" para um PIX enviado) e não há como devolver a pergunta', !devolver);
      await s.botao(devolver);
      await s.escrever("O que o cliente precisa corrigir", "Esse PIX foi enviado pela padaria, não recebido: o que foi pago?");
      await s.botao("Devolver", { exact: true });
      await s.ver(/Devolvido ao cliente/);
      await foto(s.p, "5c-devolvido-ao-cliente");
      perguntouDeNovo = true;
      // o cliente, avisado pelo WhatsApp, volta ao mesmo link: o item reaberto mostra a nota do escritório
      atual = c.p;
      await c.p.goto(link);
      await c.ver(SO_NO_BANCO[0]);
      await c.ver(/O escritório pediu de novo/);
      await foto(c.p, "5c2-cliente-ve-o-pedido-de-novo-celular");
      await c.clicar(c.p.getByRole("listitem").filter({ hasText: SO_NO_BANCO[0] }).getByRole("button", { name: /^Responder$/ }));
      await c.escrever("O que foi?", "Errei: foi o conserto da vitrine, pago ao M Souza");
      await c.botao("Enviar resposta");
      await foto(c.p, "5d-cliente-corrige-celular");
      atual = s.p;
      await s.voltarFoco();
      await s.abrirPedido(/Cliente respondeu/);
      await s.ver(/conserto da vitrine/);
      situacao("cliente responde errado", true, cliques - antes, true, perguntouDeNovo ? "o escritório pediu de novo pela tela" : "só deu certo porque o cliente voltou ao link por conta própria");
    });

    await etapa("4. lançar o PIX do extrato com a resposta do cliente", async () => {
      const antes = cliques;
      // a resposta do cliente traz o atalho para Ajustes, onde o agente lança o PIX
      await s.link(/Lançar em Ajustes/);
      await s.botao("Rodar o agente");
      const cartao = s.p.locator("main li, main article, main .cartao, main section").filter({ hasText: SO_NO_BANCO[0] }).filter({ has: s.p.getByRole("button", { name: "Propor" }) }).last();
      const texto = plano(await cartao.innerText());
      await s.olhar("4b-ajustes");
      await foto(s.p, "4b-ajustes-com-resposta-do-cliente");
      corrigido("no ajuste do PIX do extrato, a resposta do cliente não aparece: o contador escolhe a categoria sem ver o que o cliente disse", !/conserto/i.test(texto));
      await cartao.getByRole("combobox").first().selectOption({ label: "manutenção forno" }); campos++;
      await s.clicar(cartao.getByRole("button", { name: "Propor" }));
      await s.botao(/^Aprovar/);
      await s.olhar("4c-ajuste-aprovado");
      const extra = { linhas: [...dados.linhas, { comp: mes, grupo: "despesa", centavos: despesaExtra }] };
      const ok = await conferePainel("painel, com o PIX do extrato lançado", extra);
      dados = extra.linhas === dados.linhas ? dados : { ...dados, linhas: extra.linhas };
      situacao("extrato com lançamento fora da planilha", ok, cliques - antes, ok);
    });

    // ---------- aprovar o mês e o cliente ver ----------
    const lucroCliente = async () => {
      atual = c.p;
      // a cliente abre o sistema de novo (a tela não se atualiza sozinha)
      await c.p.goto(servidor.base);
      await c.assentar();
      const t = await c.ler();
      atual = s.p;
      return { lucro: /Lucro de (R\$ [\d.,]+)/.exec(t)?.[1], vendas: /Vendas e outras receitas .*?(R\$ [\d.,]+)/.exec(t)?.[1], texto: t };
    };
    const aprovar = async () => {
      await s.menu("Fechamento", "DRE e revisão");
      if (await s.p.getByRole("button", { name: "Gerar de novo" }).count()) await s.botao("Gerar de novo");
      await s.botao("Aprovar o mês");
      if (await s.p.getByLabel(/^Vi o que falta/).count()) {
        await s.clicar(s.p.getByLabel(/^Vi o que falta/));
        await s.botao("Aprovar com pendências");
      }
      await s.ver(/^Revisado por/);
    };
    await etapa("aprovar novembro e o cliente ver no celular", async () => {
      await s.menu("Escritório");
      await s.botao("Novo acesso");
      await s.escrever(/^Nome/, CELIA.nome);
      await s.escrever("E-mail", CELIA.email);
      await s.clicar(s.p.getByLabel(/^Enviar convite/));
      await s.clicar(s.p.getByLabel(/^Cliente/));
      await s.escrever(/^Senha inicial/, CELIA.senha);
      const empresa = s.p.locator("label.campo").filter({ has: s.p.locator("span", { hasText: /^Empresa$/ }) }).locator("select");
      const proposta = await empresa.evaluate((e) => e.selectedOptions[0]?.textContent);
      corrigido(`"Novo acesso" de cliente aberto com ${EMPRESA} na tela já vem com a empresa "${proposta}": sem trocar, a dona da padaria veria o mês da outra empresa`, proposta !== EMPRESA && proposta !== "");
      if (proposta !== EMPRESA) { await empresa.selectOption({ label: EMPRESA }); campos++; }
      await s.botao("Criar acesso");
      await s.p.getByRole("cell", { name: CELIA.nome, exact: true }).waitFor();
      await irPara(EMPRESA);
      await aprovar();
      await s.olhar("6a-aprovado");
      await foto(s.p, "6a-aprovado");
      atual = c.p;
      await c.entrar(servidor.base, CELIA);
      const v = await lucroCliente();
      await c.olhar("6b-cliente");
      numero("cliente, mês aprovado", "lucro", real(doMes(dados).resultado), v.lucro);
      await foto(c.p, "6b-cliente-aprovado-celular");
    });

    // ---------- 6. a nota fiscal cancelada depois de lançada ----------
    await etapa("6. NF-e lançada e cancelada depois, com o mês já aprovado", async () => {
      const antes = cliques;
      const venda = dados.linhas.find((l) => l.comp === mes && l.historico === VENDA);
      const nf = nfeVenda({ cnpj: CNPJ, nome: EMPRESA.toUpperCase(), destCnpj: "45997418000153", destNome: "BUFFET ALEGRIA LTDA", competencia: mes, dia: venda.dia, numero: NUMERO_NF, centavos: venda.centavos, produto: "Bolos e salgados para festa" });
      await s.menu("Documentos", "Fontes de dados");
      await s.enviar(`nfe-${NUMERO_NF}.xml`, nf.xml);
      await s.enviar(`cancelamento-nfe-${NUMERO_NF}.xml`, cancelamento({ chave: nf.chave, cnpj: CNPJ, competencia: mes, dia: venda.dia + 3 }));
      const fontes = await s.ler();
      await s.olhar("7a-fontes-cancelamento");
      await s.menu("Notas fiscais");
      const n = await s.ler();
      await s.olhar("7b-notas");
      await foto(s.p, "7b-notas");
      const apontou = new RegExp(`Receita de nota cancelada R\\$ ${brl(venda.centavos).replace(/\./g, "\\.")}`).test(n);
      corrigido(`NF-e ${NUMERO_NF} cancelada com a venda "${VENDA}" na receita: a tela de notas não mostra "Receita de nota cancelada"`, !apontou);
      await s.menu("Fechamento", "DRE e revisão");
      const f = await s.ler();
      await s.olhar("7c-fechamento-aprovado-com-cancelada");
      corrigido("mês aprovado recebe o cancelamento de uma nota com a venda na receita e o fechamento aprovado não avisa nada", !new RegExp(`Receita de nota cancelada: R\\$ ${brl(venda.centavos).replace(/\./g, "\\.")}.*A nota ${NUMERO_NF} foi cancelada`).test(f));
      const cl = await lucroCliente();
      if (cl.lucro !== real(doMes(dados).resultado)) throw new Error(`o XML mudou o lucro do mês aprovado que o cliente vê: ${cl.lucro}`);
      situacao.notaAntes = cliques - antes;
      situacao.apontou = apontou || /canceladas? continuam? na receita|receita de nota cancelada/i.test(fontes);
    });

    // ---------- 7. reabrir o mês, tirar a venda cancelada e aprovar de novo ----------
    await etapa("7. reabrir novembro, tirar a venda cancelada e aprovar de novo", async () => {
      const antes = cliques;
      const semVenda = tirar(dados, mes, VENDA);
      // primeiro, sem reabrir: a planilha sem a venda
      await s.menu("Documentos", "Fontes de dados");
      await s.enviar("livro-caixa.xlsx", gerarXlsx({ linhas: semVenda.dados.linhas.filter((l) => l.historico) }));
      await s.ver("Empresa encontrada");
      const cartao = await cartaoEmpresa();
      await s.olhar("8a-previa-mes-aprovado");
      const avisouAprovado = /já está aprovado em Padaria Trigo Dourado Ltda/.test(cartao) && /reabra o mês em Fechamento/.test(cartao);
      await foto(s.p, "8a-previa-mes-aprovado");
      await gravar();
      const depois = await lucroCliente();
      const mudouSemReabrir = depois.lucro !== real(doMes(dados).resultado);
      // o mês aprovado não pode mudar para o cliente antes de o contador aprovar de novo
      if (mudouSemReabrir) throw new Error(`a planilha nova mudou o lucro do mês aprovado que o cliente vê: ${depois.lucro}`);
      corrigido("a prévia de uma planilha para um mês já aprovado não avisa que o mês está aprovado nem que vai precisar reabrir", !avisouAprovado);
      await s.menu("Fechamento", "DRE e revisão");
      await s.olhar("8b-fechamento-depois-da-planilha");
      const aprovadoAntigo = await s.ler();
      const novo = real(doMes(semVenda.dados).resultado);
      if (!/mudaram depois da aprovação/.test(aprovadoAntigo)) throw new Error("o fechamento aprovado não avisou que os lançamentos mudaram");
      const aprovadoDre = await s.linha("Resultado");
      // o bloco vai até o próximo título ("O que aconteceu")
      const porQue = /Por que o resultado mudou (.*?) O que aconteceu/.exec(aprovadoAntigo)?.[1] ?? "";
      corrigido(`fechamento aprovado, depois da planilha nova: a DRE mostra o resultado aprovado (${aprovadoDre}) e "Por que o resultado mudou", logo abaixo, não mostra o mesmo número com o aviso de dados novos ("${porQue}")`,
        aprovadoDre === novo || !porQue.startsWith(`Resultado aprovado: ${aprovadoDre}`) || porQue.includes(novo) || !/dados novos.*reabra o mês/.test(porQue));
      // a versão para imprimir diz o mesmo que a tela
      await s.p.emulateMedia({ media: "print" });
      const folha = (await s.p.locator(".folha").innerText()).replace(/\s+/g, " ");
      await foto(s.p, "8b-folha-impressa-depois-da-planilha");
      await s.p.emulateMedia({ media: "screen" });
      corrigido(`versão para imprimir do fechamento aprovado, depois da planilha nova: não mostra o resultado aprovado (${aprovadoDre}) com o aviso de reabrir`,
        !folha.includes(`Resultado aprovado: ${aprovadoDre}`) || !/dados novos.*reabra o mês/.test(folha));
      await s.botao("Reabrir");
      await s.olhar("8c-reaberto");
      const reaberto = await s.ler();
      await aprovar();
      await foto(s.p, "8d-aprovado-de-novo");
      const t = await s.ler();
      const antesDeCorrigir = real(doMes(dados).resultado);
      dados = semVenda.dados;
      const esperado = doMes(dados);
      const resultado = await s.linha("Resultado");
      conferidos.push(["fechamento, aprovado de novo", "resultado", real(esperado.resultado), resultado, resultado === real(esperado.resultado)]);
      const corrigidoEm = (texto) => new RegExp(`Corrigido em \\d\\d/\\d\\d: de ${antesDeCorrigir.replace(/[$.]/g, "\\$&")} para ${real(esperado.resultado).replace(/[$.]/g, "\\$&")}\\.`).test(texto);
      corrigido("o fechamento aprovado de novo não mostra \"Corrigido em dd/mm: de R$ X para R$ Y\"", !corrigidoEm(t));
      const cl = await lucroCliente();
      atual = c.p;
      await foto(c.p, "8e-cliente-depois-de-reaprovar-celular");
      atual = s.p;
      numero("cliente, mês aprovado de novo", "lucro", real(esperado.resultado), cl.lucro);
      numero("cliente, mês aprovado de novo", "vendas", real(esperado.receita), cl.vendas);
      corrigido("o cliente vê o lucro novo sem \"Corrigido em dd/mm: de R$ X para R$ Y\"", !corrigidoEm(cl.texto));
      const ok = (await conferePainel("painel, aprovado de novo", dados)) && resultado === real(esperado.resultado);
      situacao("nota fiscal cancelada depois de lançada", true, (situacao.notaAntes ?? 0), ok, situacao.apontou ? "o sistema apontou a nota cancelada" : "o sistema não ligou o cancelamento à venda lançada; tirar a venda foi pela planilha");
      situacao("mês aprovado reaberto e aprovado de novo", true, cliques - antes, ok, mudouSemReabrir ? "a planilha mudou o mês aprovado antes de reabrir" : reaberto.includes("Aprovar") ? "" : "");
    });

    // ---------- 1. a planilha de outro cliente, no fim: gravada por engano e desfeita ----------
    await etapa("1. planilha de outro cliente: com o nome da empresa e sem ele", async () => {
      await s.menu("Documentos", "Fontes de dados");
      const antes = cliques;
      // com o nome da mercearia no título: a prévia tem de propor a mercearia, não a empresa aberta
      await s.enviar(`caixa-${mes}.csv`, outroCliente(mes).buffer);
      await s.ver("Empresa encontrada");
      const comNome = await gravarEm();
      const avisoNome = await cartaoEmpresa();
      await s.olhar("1a-previa-com-nome");
      await foto(s.p, "1a-previa-com-nome");
      corrigido(`planilha com "MERCEARIA BOA VISTA LTDA" no título, enviada com ${EMPRESA} aberta: a prévia propõe gravar em "${comNome}" sem aviso em destaque ("${avisoNome}")`,
        comNome !== MERC || !avisoNome.includes(`Esta planilha parece ser de ${MERC}, não de ${EMPRESA}`) || !(await s.p.getByRole("alert").filter({ hasText: "parece ser de" }).count()));
      await s.botao("Descartar");
      // sem nome no arquivo: nada diz de quem é, e o contador grava na empresa aberta
      const outra = outroCliente(mes, { semNome: true });
      await s.enviar(`caixa-${mes}-mercearia.csv`, outra.buffer);
      await s.ver("Empresa encontrada");
      const destino = await gravarEm();
      const cartao = await cartaoEmpresa();
      await s.olhar("1b-previa-sem-nome");
      const entradas = /entradas (R\$ [\d.,]+)/.exec(cartao)?.[1];
      await s.clicar(s.p.locator("summary", { hasText: "Como a planilha foi lida" }).first());
      const etapas = plano(await s.p.locator("details", { has: s.p.locator("summary", { hasText: "Como a planilha foi lida" }) }).first().innerText());
      if (OLHAR) console.log("ETAPAS", etapas);
      const lembrada = /lembrad|mesma leitura|já conhecida|estrutura conhecida/i.test(etapas);
      corrigido(`CSV sem título, com as mesmas colunas de uma planilha já lida${lembrada ? " (a leitura lembrada foi aplicada)" : ""}: a primeira linha de dados, a venda de ${real(outra.total.receita)}, some`, !lembrada || entradas !== real(outra.total.receita) || !/\b6 lançamentos/.test(cartao));
      numero("prévia, CSV sem título", "entradas", real(outra.total.receita), entradas);
      // o selo verde só com todas as linhas lidas: aqui, todas
      corrigido("selo \"soma confere\" com linha de dado pulada pela leitura lembrada", /ficaram de fora/.test(cartao) || !/soma confere ao centavo/.test(cartao));
      await gravar();
      await s.olhar("1c-gravada-outro-cliente");
      // gravada por engano: o painel do mês soma a mercearia, como foi pedido
      const comOutra = { linhas: [...dados.linhas, { comp: mes, grupo: "receita", centavos: outra.total.receita }, { comp: mes, grupo: "despesa", centavos: outra.total.saidas }] };
      const somou = await conferePainel("painel, com a planilha de outro cliente gravada", comOutra);
      // desfazer pela tela: Fontes, o arquivo, "Desfazer esta importação", conferir o que sai, confirmar
      await s.menu("Documentos", "Fontes de dados");
      await s.recarregar();
      const item = s.p.locator("main li").filter({ hasText: `caixa-${mes}-mercearia.csv` }).first();
      await s.clicar(item.getByRole("button", { name: "Desfazer esta importação" }));
      const quadro = s.p.getByRole("region", { name: /^Desfazer a importação/ });
      await quadro.waitFor();
      const sai = plano(await quadro.innerText());
      await s.olhar("1d-desfazer");
      await foto(s.p, "1d-desfazer");
      corrigido(`desfazer a planilha de outro cliente não mostra antes quantos lançamentos e quanto sai, nem avisa o mês aprovado ("${sai}")`,
        !sai.includes(`Saem 6 lançamentos que vieram de caixa-${mes}-mercearia.csv: entradas ${real(outra.total.receita)}, saídas ${real(outra.total.saidas)}`) || !/já está aprovado/.test(sai) || !/reabra o mês/.test(sai));
      const botao = quadro.getByRole("button", { name: /^Desfazer: tirar 6 lançamentos/ });
      corrigido("desfazer com mês aprovado não pede para confirmar que viu", !(await botao.isDisabled()));
      await s.clicar(quadro.getByLabel("Vi que o mês aprovado precisa ser reaberto"));
      await s.clicar(botao);
      await s.ver(`Importação de caixa-${mes}-mercearia.csv desfeita: 6 lançamentos saíram`);
      await foto(s.p, "1e-desfeita");
      await s.recarregar();
      corrigido("o arquivo desfeito continua em Arquivos originais ou em Fontes conectadas da padaria", (await s.p.locator("main li").filter({ hasText: `caixa-${mes}-mercearia.csv` }).count()) > 0);
      const ok = await conferePainel("painel, depois de desfazer a planilha de outro cliente", dados);
      // o mês aprovado que a cliente vê não pode mudar
      const cl = await lucroCliente();
      numero("cliente, depois da planilha de outro cliente", "lucro aprovado", real(doMes(dados).resultado), cl.lucro);
      situacao("planilha de outro cliente", somou && ok, cliques - antes, somou && ok,
        `com o nome no arquivo, a prévia propôs "${comNome}" com aviso; sem o nome, "${destino}"; gravada por engano, foi desfeita pela tela`);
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

  console.log("\nSituações:");
  for (const x of situacoes) console.log(`  ${x.resolveu ? "resolveu" : "NÃO resolveu"} · ${x.nome} · ${x.cliques} cliques · números ${x.numerosCertos ? "certos" : "ERRADOS"}${x.nota ? ` · ${x.nota}` : ""}`);
  console.log(`\nNúmeros conferidos: ${conferidos.filter((x) => x[4]).length} de ${conferidos.length}`);
  for (const [onde, oQue, esperado, tela, igual, d] of conferidos) console.log(`${igual ? "  =" : "  ≠"} ${onde} · ${oQue}: conta por fora ${esperado}, tela ${tela}${!igual && d ? ` (defeito ${d})` : ""}`);
  // número diferente que não vem de um defeito anotado: a jornada falha
  if (conferidos.some((x) => !x[4] && !x[5])) process.exitCode = 1;
  const vivos = defeitos.filter((d) => d[1]);
  console.log(`\nDefeitos: ${vivos.length} de ${defeitos.length} acontecem`);
  defeitos.forEach(([nome, vivo, f], i) => console.log(`  ${vivo ? "ainda" : "SUMIU"}  ${i + 1}. ${nome}${f ? ` (${path.join(FOTOS, f + ".png")})` : ""}`));
  if (process.env.ESTRITO && vivos.length) process.exitCode = 1;
  relatar("erros", med.etapas, !process.exitCode);
  console.log(`\n${process.exitCode ? "FALHOU" : "Jornada completa"} em ${((Date.now() - inicio) / 1000).toFixed(0)} s · ${cliques} cliques, ${campos} campos · imagens em ${FOTOS}`);
})().catch((e) => { console.error(e); process.exit(1); });
