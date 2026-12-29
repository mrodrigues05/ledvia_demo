// Quanto custa cada etapa para quem usa: cliques, campos preenchidos e telas por onde passou.
// Os robôs (mes.cjs, erros.cjs, cliente.cjs) contam; aqui sai a tabela do fim e a comparação com a entrega anterior,
// gravada em medidas.json (uma chave por robô). Uma etapa piorou quando o peso (cliques + campos + telas) passa de 20%.
const fs = require("node:fs");
const path = require("node:path");

const ARQUIVO = path.join(__dirname, "medidas.json");
const peso = (e) => e.cliques + e.campos + e.telas;

/** Contador de um robô: `inicio(nome)` abre a etapa, `tela(caminho)` anota a tela, `fim()` fecha. */
function medidor() {
  const etapas = [];
  let aberta = null;
  return {
    etapas,
    inicio(nome, cliques, campos) { aberta = { nome, c0: cliques, f0: campos, telas: new Set() }; },
    tela(caminho) { aberta?.telas.add(caminho); },
    fim(cliques, campos) {
      if (!aberta) return;
      etapas.push({ nome: aberta.nome, cliques: cliques - aberta.c0, campos: campos - aberta.f0, telas: aberta.telas.size });
      aberta = null;
    },
  };
}

/** Imprime a tabela, a etapa que mais pesa e o que piorou; grava em medidas.json se a jornada foi até o fim. */
function relatar(robo, etapas, completa) {
  if (!etapas.length) return;
  const largura = Math.min(70, Math.max(...etapas.map((e) => e.nome.length)));
  const corta = (t) => (t.length > largura ? `${t.slice(0, largura - 1)}…` : t.padEnd(largura));
  console.log(`\n${"etapa".padEnd(largura)} | cliques | campos | telas`);
  for (const e of etapas) console.log(`${corta(e.nome)} | ${String(e.cliques).padStart(7)} | ${String(e.campos).padStart(6)} | ${String(e.telas).padStart(5)}`);
  const total = etapas.reduce((t, e) => ({ cliques: t.cliques + e.cliques, campos: t.campos + e.campos, telas: t.telas + e.telas }), { cliques: 0, campos: 0, telas: 0 });
  console.log(`${"total".padEnd(largura)} | ${String(total.cliques).padStart(7)} | ${String(total.campos).padStart(6)} | ${String(total.telas).padStart(5)}`);
  const pesada = etapas.reduce((a, b) => (peso(b) > peso(a) ? b : a));
  console.log(`Etapa que mais pesa: ${pesada.nome} (${pesada.cliques} cliques, ${pesada.campos} campos, ${pesada.telas} telas)`);

  let todas = {};
  try { todas = JSON.parse(fs.readFileSync(ARQUIVO, "utf8")); } catch { /* primeira medida */ }
  const antes = todas[robo]?.etapas ?? {};
  const piores = etapas.filter((e) => antes[e.nome] && peso(antes[e.nome]) > 0 && peso(e) > peso(antes[e.nome]) * 1.2);
  for (const e of piores) {
    const a = antes[e.nome];
    console.log(`PIOROU mais de 20%: ${e.nome}: era ${a.cliques} cliques, ${a.campos} campos, ${a.telas} telas; agora ${e.cliques}, ${e.campos}, ${e.telas}`);
  }
  if (Object.keys(antes).length && !piores.length) console.log("Nenhuma etapa piorou mais de 20% desde a última medida.");
  if (!completa) { console.log("A jornada não foi até o fim: medidas.json não foi atualizado."); return; }
  todas[robo] = { data: new Date().toISOString().slice(0, 10), etapas: Object.fromEntries(etapas.map(({ nome, ...r }) => [nome, r])) };
  fs.writeFileSync(ARQUIVO, `${JSON.stringify(todas, null, 2)}\n`);
  console.log(`Medidas gravadas em ${path.relative(process.cwd(), ARQUIVO) || ARQUIVO}`);
}

module.exports = { medidor, relatar };
