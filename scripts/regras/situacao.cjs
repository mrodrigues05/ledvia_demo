// Mostra quais regras venceram, quais vencem logo e quais estão sem fonte.
// Uso: node scripts/regras/situacao.cjs [--hoje=AAAA-MM-DD]
const fs = require("node:fs");
const path = require("node:path");

const OFICIAL = /\.(gov|jus|leg)\.br$/;
const dias = (de, ate) => Math.round((Date.parse(ate) - Date.parse(de)) / 86_400_000);
const dataValida = (s) => /^\d{4}-\d{2}-\d{2}$/.test(s) && !Number.isNaN(Date.parse(s)) && new Date(s).toISOString().slice(0, 10) === s;

/** `vale_ate` é o último dia em que a regra serve sem revisão. */
function situacao(regras, hoje) {
  const prazo = regras.filter((r) => r.vale_ate).map((r) => ({ ...r, dias: dias(hoje, r.vale_ate) }));
  prazo.sort((a, b) => a.dias - b.dias || a.numero - b.numero);
  const externas = regras.filter((r) => r.situacao !== "nao_se_aplica");
  const semOficial = externas.filter((r) => r.fontes.length > 0 && !r.fontes.some((f) => f.tipo === "oficial"));
  return {
    vencidas: prazo.filter((r) => r.dias < 0),
    em30: prazo.filter((r) => r.dias >= 0 && r.dias <= 30),
    em90: prazo.filter((r) => r.dias > 30 && r.dias <= 90),
    semOficial,
    semFonte: externas.filter((r) => r.fontes.length === 0),
    // já sabemos o endereço oficial: é só alguém abrir
    faltaAbrir: semOficial.filter((r) => r.fontes.some((f) => OFICIAL.test(new URL(f.url).hostname))),
  };
}

function principal() {
  const arg = process.argv.slice(2);
  const hoje = arg.find((a) => a.startsWith("--hoje="))?.slice(7) ?? new Date().toLocaleDateString("sv-SE", { timeZone: "America/Sao_Paulo" });
  if (arg.some((a) => !a.startsWith("--hoje=")) || !dataValida(hoje)) {
    console.error("Uso: node scripts/regras/situacao.cjs [--hoje=AAAA-MM-DD]");
    process.exit(2);
  }
  const { regras } = JSON.parse(fs.readFileSync(path.join(__dirname, "../../docs/regras/regras.json"), "utf8"));
  const s = situacao(regras, hoje);
  const br = (d) => d.split("-").reverse().join("/");
  const lista = (titulo, itens) => {
    console.log(`\n${titulo}: ${itens.length}`);
    for (const r of itens) console.log(`  ${String(r.numero).padStart(2)}  ${r.titulo} (até ${br(r.vale_ate)}, ${r.dias < 0 ? `venceu há ${-r.dias}` : `faltam ${r.dias}`} dia(s))`);
  };
  const numeros = (titulo, itens) => console.log(`\n${titulo}: ${itens.length}\n  ${itens.map((r) => r.numero).join(", ") || "nenhuma"}`);
  const conta = (v) => regras.filter((r) => r.situacao === v).length;

  console.log(`Regras em ${br(hoje)}: ${regras.length}. Conferidas: ${conta("conferida")}. A confirmar: ${conta("a_confirmar")}. Escolha nossa: ${conta("nao_se_aplica")}.`);
  lista("Vencidas", s.vencidas);
  lista("Vencem em até 30 dias", s.em30);
  lista("Vencem de 31 a 90 dias", s.em90);
  numeros("Sem fonte oficial lida (têm só fonte mais fraca)", s.semOficial);
  numeros("  destas, com link oficial já achado, falta abrir", s.faltaAbrir);
  numeros("Sem fonte nenhuma", s.semFonte);
}

module.exports = { situacao, dataValida };
if (require.main === module) principal();
