// Sobe o back-end de verdade num banco novo, com a demonstração fictícia, para testar ou medir as telas.
// O processo recebe um ambiente limpo: sem chave de IA, sem credencial, sem agendador.
const { spawn } = require("node:child_process");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");

const RAIZ = path.resolve(__dirname, "../..");
const DIST = path.join(RAIZ, "frontend/dist");

/** O binário já compilado: BACKEND, ou o de debug da pasta de compilação. Nunca compila aqui. */
function binario() {
  const alvo = process.env.BACKEND ?? path.join(process.env.CARGO_TARGET_DIR ?? path.join(RAIZ, "target"), "debug/backend");
  if (!fs.existsSync(alvo)) throw new Error(`não achei o back-end em ${alvo}. Compile com "cargo build -p backend" ou informe BACKEND=caminho.`);
  return path.resolve(alvo);
}

function portaLivre() {
  return new Promise((ok, erro) => {
    const s = net.createServer().once("error", erro);
    s.listen(0, "127.0.0.1", () => { const { port } = s.address(); s.close(() => ok(port)); });
  });
}

async function subir(dist = DIST) {
  if (!fs.existsSync(path.join(dist, "index.html"))) throw new Error(`não achei ${dist}/index.html. Rode "npm run build" em frontend/.`);
  const pasta = fs.mkdtempSync(path.join(process.env.TMPDIR ?? os.tmpdir(), "ledvia-telas-"));
  const porta = await portaLivre();
  const base = `http://127.0.0.1:${porta}`;
  const saida = fs.openSync(path.join(pasta, "servidor.log"), "w");
  const proc = spawn(binario(), {
    cwd: pasta,
    stdio: ["ignore", saida, saida],
    env: { PATH: process.env.PATH, HOME: pasta, AGENDADOR: "desligado", PORT: String(porta), DATABASE_URL: `sqlite://${pasta}/telas.db?mode=rwc`, FRONTEND_DIST: path.resolve(dist), APP_URL: base },
  });
  let caiu = null;
  proc.once("error", (e) => { caiu = e.message; });
  proc.once("exit", (c, s) => { caiu ??= `saiu com ${c ?? s}`; });
  const log = () => fs.readFileSync(path.join(pasta, "servidor.log"), "utf8").replace(/\x1b\[\d*m/g, "");
  const parar = () => { proc.kill("SIGKILL"); fs.rmSync(pasta, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }); };
  try {
    for (let i = 0; ; i++) {
      if (caiu) throw new Error(`o back-end não subiu (${caiu})\n${log()}`);
      if (await fetch(`${base}/api/saude`).then((r) => r.ok, () => false)) break;
      if (i > 300) throw new Error(`o back-end não respondeu em 30 segundos\n${log()}`);
      await new Promise((r) => setTimeout(r, 100));
    }
  } catch (e) { parar(); throw e; }
  return { base, parar, log };
}

/** Chama a API; qualquer resposta de erro interrompe, para o teste não seguir com dado pela metade. */
async function chamar(base, token, metodo, caminho, corpo) {
  const r = await fetch(base + caminho, {
    method: metodo,
    headers: { ...(token && { authorization: `Bearer ${token}` }), "content-type": "application/json" },
    body: corpo === undefined ? undefined : JSON.stringify(corpo),
  });
  const texto = await r.text();
  if (!r.ok) throw new Error(`${metodo} ${caminho}: ${r.status} ${texto.slice(0, 300)}`);
  return texto ? JSON.parse(texto) : null;
}

const SOCIA = { email: "sofia@horizonte.example", senha: "senha-da-sofia-1" };
const CLIENTE = { email: "caio@paodourado.example", senha: "senha-do-caio-1" };

/** Escritório, carteira e cliente final fictícios, com um mês aprovado, um em rascunho e um pedido enviado. */
async function preparar(base) {
  const api = (t, m, c, corpo) => chamar(base, t, m, c, corpo);
  const socia = (await api(null, "POST", "/api/configuracao-inicial", { escritorio: "Contabilidade Horizonte", nome: "Sofia Martins", ...SOCIA })).token;
  const { clientes } = await api(socia, "POST", "/api/demo?carteira=ampliada");
  const empresa = clientes.find((c) => c.regime_tributario === "simples_nacional") ?? clientes[0];
  const e = `/api/clientes/${empresa.id}`;
  await api(socia, "POST", `${e}/fechamentos`, { competencia: "2026-10" });
  await api(socia, "POST", `${e}/fechamentos/2026-10/revisao`, { confirmar_pendencias: true });
  await api(socia, "POST", `${e}/fechamentos`, { competencia: "2026-11" });
  await api(socia, "POST", `${e}/ajustes/agente`, { competencia: "2026-11" });
  await api(socia, "POST", "/api/usuarios", { nome: "Caio Pereira", ...CLIENTE, papel: "cliente", cliente_id: empresa.id });
  const pedido = await api(socia, "POST", `${e}/pedidos`, await api(socia, "GET", `${e}/pedidos/rascunho`));
  await api(socia, "POST", `${e}/pedidos/${pedido.id}/enviar`);
  const cliente = (await api(null, "POST", "/api/login", CLIENTE)).token;
  const link = (await api(socia, "GET", `${e}/pedidos`)).find((p) => p.id === pedido.id)?.link;
  return { socia, cliente, empresa, link: link ? new URL(link).pathname : null };
}

/** O Chromium do Playwright, ou o de CHROME. NAVEGADOR=firefox|webkit troca o navegador, se estiver instalado. */
function abrirNavegador() {
  const nome = process.env.NAVEGADOR ?? "chromium";
  const opcoes = process.env.CHROME && nome === "chromium" ? { executablePath: process.env.CHROME } : {};
  return require("playwright")[nome].launch({ ...opcoes, ...(nome === "chromium" && { args: ["--no-sandbox"] }) });
}

module.exports = { RAIZ, DIST, SOCIA, CLIENTE, subir, preparar, chamar, abrirNavegador };
