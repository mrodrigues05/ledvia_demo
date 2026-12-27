// Grava as respostas do back-end real para a demonstração estática.
//
//   1. suba um back-end com banco vazio (AGENDADOR=desligado) servindo frontend/dist
//   2. BANCO=caminho/do/banco.db node scripts/demo/gravar.cjs http://localhost:8091 pasta/demo-dados
//      (CHROME=/caminho/do/chrome se o Playwright não tiver o próprio navegador)
//
// A gravação sai em uma pasta: um arquivo geral, um por empresa e um do portal do
// cliente. O navegador baixa só o que a tela aberta precisa.
//
// Prepara o banco como um escritório usaria (demo, fechamentos de 6 meses,
// revisões, uma edição de texto, pedido ao cliente respondido), varre as
// rotas de leitura como sócia e como cliente final, grava os cenários "e se"
// (um controle por vez) e, por fim, navega pelo app de verdade para pegar
// qualquer chamada que a varredura não previu.
const fs = require("fs");
const { chromium } = require("playwright");

const B = process.argv[2] ?? "http://localhost:8091";
const SAIDA = process.argv[3] ?? "demo-dados";
const MESES = ["2026-06", "2026-07", "2026-08", "2026-09", "2026-10", "2026-11"];
const ULTIMO = MESES[MESES.length - 1];
// os dados fictícios param em 15/12/2026; "em curso" depende da data do servidor na gravação
const EM_CURSO = "2026-12";
const PERIODOS = ["dia", "semana", "quinzena", "mes"];

async function chamar(token, metodo, caminho, corpo) {
  const r = await fetch(B + caminho, {
    method: metodo,
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: corpo === undefined ? undefined : JSON.stringify(corpo),
  });
  const texto = await r.text();
  let b = null;
  try { b = texto ? JSON.parse(texto) : null; } catch { b = texto; }
  return { s: r.status, b };
}

(async () => {
  // ---------- preparar ----------
  let r = await fetch(B + "/api/configuracao-inicial", {
    method: "POST", headers: { "content-type": "application/json" },
    body: JSON.stringify({ escritorio: "Contabilidade Horizonte", nome: "Sofia Martins", email: "sofia@horizonte.com.br", senha: "senha-da-sofia-1" }),
  });
  const socio = (await r.json()).token;
  const demo = (await chamar(socio, "POST", "/api/demo?carteira=ampliada")).b;
  const clientes = demo.clientes;
  const padaria = clientes.find((c) => c.regime_tributario === "simples_nacional") ?? clientes[0];
  // caso fictício para a demonstração do aviso "conta que faltou": o aluguel de dezembro da padaria
  // some, como se o cliente não tivesse mandado. A API não apaga lançamento, por isso vai direto no banco.
  if (process.env.BANCO) {
    const { DatabaseSync } = require("node:sqlite");
    const db = new DatabaseSync(process.env.BANCO);
    const n = db.prepare("DELETE FROM lancamentos WHERE cliente_id = ? AND data_competencia >= ? AND categoria_id IN (SELECT id FROM categorias WHERE nome = 'Aluguel')").run(padaria.id, `${EM_CURSO}-01`).changes;
    db.close();
    if (n !== 1) throw new Error(`aluguel de ${EM_CURSO} da padaria: esperava apagar 1 lançamento, apaguei ${n}`);
  } else console.warn("Sem BANCO=caminho/do/banco.db a demonstração não mostra o aviso de conta que faltou.");
  for (const [i, c] of clientes.entries()) {
    for (const m of MESES) {
      // a fila de novembro mostra as três situações: não gerado, rascunho e revisado
      if (m === ULTIMO && i === clientes.length - 1) continue;
      await chamar(socio, "POST", `/api/clientes/${c.id}/fechamentos`, { competencia: m });
      if (m !== ULTIMO || (i >= 4 && i % 2 === 1)) await chamar(socio, "POST", `/api/clientes/${c.id}/fechamentos/${m}/revisao`, { confirmar_pendencias: true });
    }
  }
  // Simples × Lucro Presumido: a padaria e a empresa de tecnologia já com os dados informados (fictícios)
  const estudio = clientes.find((c) => c.regime_tributario === "lucro_presumido");
  await chamar(socio, "PUT", `/api/clientes/${padaria.id}/tributacao`, { atividades_presumido: [{ atividade: "comercio_industria", parte_pontos: 10_000 }], comparacao_regimes: { icms_pontos: 350, rat_pontos: 200, terceiros_pontos: 580 } });
  await chamar(socio, "PUT", `/api/clientes/${estudio.id}/tributacao`, { comparacao_regimes: { anexo: "V", fator_r: true, rat_pontos: 100, terceiros_pontos: 580 } });
  await chamar(socio, "PUT", "/api/escritorio/configuracao", { dia_fechamento_auto: 5 });
  // logo fictício do escritório fictício (scripts/demo/logo_ficticio.py)
  const logo = fs.readFileSync(`${__dirname}/logo-ficticio.png`);
  const envio = await fetch(B + "/api/escritorio/marca/logo", { method: "PUT", headers: { authorization: `Bearer ${socio}`, "content-type": "image/png" }, body: logo });
  if (!envio.ok) throw new Error(`logo: ${envio.status} ${await envio.text()}`);
  await chamar(socio, "POST", "/api/usuarios", { nome: "Marcos Analista", email: "marcos@horizonte.com.br", senha: "senha-do-marcos-1", papel: "analista" });
  await chamar(socio, "POST", "/api/usuarios", { nome: "Caio Pereira", email: "caio@paodourado.com.br", senha: "senha-do-caio-1", papel: "cliente", cliente_id: padaria.id });
  r = await fetch(B + "/api/login", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ email: "caio@paodourado.com.br", senha: "senha-do-caio-1" }) });
  const cliente = (await r.json()).token;
  // pedido de pendência: montado, enviado e respondido
  const rasc = (await chamar(socio, "GET", `/api/clientes/${padaria.id}/pedidos/rascunho`)).b;
  const ped = (await chamar(socio, "POST", `/api/clientes/${padaria.id}/pedidos`, rasc)).b;
  await chamar(socio, "POST", `/api/clientes/${padaria.id}/pedidos/${ped.id}/enviar`);
  await chamar(cliente, "POST", `/api/clientes/${padaria.id}/pedidos/${ped.id}/resposta`, {
    resposta: "O PIX de R$ 1.250,00 do dia 21/11 foi um aporte meu (sócio). O boleto de R$ 2.290,00 é a manutenção do forno. As tarifas são do pacote do banco.",
  });
  // agente de fechamento no último mês: propõe os ajustes; a Sofia aprova a tarifa da padaria
  // e, com a resposta do cliente, propõe o boleto como manutenção
  for (const c of clientes) await chamar(socio, "POST", `/api/clientes/${c.id}/ajustes/agente`, { competencia: ULTIMO });
  const aj = (await chamar(socio, "GET", `/api/clientes/${padaria.id}/ajustes?competencia=${ULTIMO}`)).b;
  const tar = aj.itens.find((i) => i.especie === "lancar_movimento" && i.descricao.includes("TARIFA") && i.proposta?.estado === "pendente");
  if (tar) await chamar(socio, "POST", `/api/acoes/${tar.proposta.id}/aprovar`);
  const bol = aj.itens.find((i) => i.descricao.includes("BOLETO") && !i.proposta);
  const manut = aj.categorias.find((c) => c.nome.startsWith("Manutenção"));
  if (bol && manut) await chamar(socio, "POST", `/api/clientes/${padaria.id}/ajustes/propor`, { ajuste: { ...bol.ajuste, categoria_id: manut.id } });

  // o ajuste aprovado mudou os números: o rascunho é gerado de novo e só então a Sofia edita o texto
  await chamar(socio, "POST", `/api/clientes/${padaria.id}/fechamentos`, { competencia: ULTIMO });
  const fechs = (await chamar(socio, "GET", `/api/clientes/${padaria.id}/fechamentos`)).b;
  const ult = fechs.find((f) => f.competencia === ULTIMO);
  const ex = { ...ult.explicacao, resumo_executivo: ult.explicacao.resumo_executivo + "\n\nNota da Sofia: a manutenção subiu pela troca do compressor do forno, que não deve se repetir." };
  await chamar(socio, "PUT", `/api/clientes/${padaria.id}/fechamentos/${ULTIMO}/explicacao`, ex);
  // confere antes de gravar: nenhum rascunho com números velhos e um só resultado por mês
  for (const c of clientes) {
    for (const f of (await chamar(socio, "GET", `/api/clientes/${c.id}/fechamentos`)).b) {
      const p = (await chamar(socio, "GET", `/api/clientes/${c.id}/por-que-mudou?competencia=${f.competencia}`)).b;
      if (f.desatualizado || Math.abs(f.metricas.resultado - p.resultado_atual) > 0.005)
        throw new Error(`${c.nome} ${f.competencia}: o fechamento diz ${f.metricas.resultado} e a explicação ${p.resultado_atual}`);
    }
  }

  // ---------- varrer ----------
  const gravado = { socio: {}, cliente: {}, sim: {} };
  async function gravar(papel, token, caminho) {
    if (gravado[papel][caminho]) return gravado[papel][caminho];
    const g = await chamar(token, "GET", caminho);
    gravado[papel][caminho] = g;
    return g;
  }
  async function varrer(papel, token, ids) {
    for (const p of ["/api/saude", "/api/saude-dados", "/api/eu", "/api/clientes", "/api/carteira", "/api/avisos-do-mes", "/api/operacao", "/api/formulas", "/api/fontes/catalogo",
      "/api/usuarios", "/api/auditoria", "/api/escritorio/configuracao", "/api/escritorio/marca", "/api/fechamentos/fila", "/api/fechamentos/lotes", "/api/oportunidades", "/api/reforma/decisao", "/api/diagnosticos",
      "/api/memoria", "/api/preparos", "/api/rotinas", "/api/piloto", "/api/tokens-api", "/api/checklist", "/api/checklist/modelo"]) await gravar(papel, token, p);
    for (const m of MESES) await gravar(papel, token, `/api/checklist?competencia=${m}`);
    for (const m of MESES) await gravar(papel, token, `/api/fechamentos/fila?competencia=${m}`);
    for (const id of ids) {
      const base = `/api/clientes/${id}`;
      for (const p of ["/resumo", "/fpa", "/fontes", "/saude-fontes", "/ingestoes", "/fechamentos", "/plano-contas", "/avisos", "/avisos-do-mes",
        "/sugestoes/categorias", "/sugestoes/conciliacao", "/pedidos", "/pedidos/rascunho", "/oportunidades", "/diagnostico",
        "/caixa-13-semanas", "/benchmark", "/whatsapp", "/contabil/balancete", "/checklist", "/notas",
        "/arquivos", "/duplicidades", "/conferencia", "/exclusoes-origem"]) await gravar(papel, token, base + p);
      for (const m of MESES) await gravar(papel, token, `${base}/checklist?competencia=${m}`);
      // o mês em curso: a tela abre nele quando não se pede a competência
      const dia = await gravar(papel, token, `${base}/resultado-por-dia?periodo=dia`);
      if (dia.b.competencia !== EM_CURSO || dia.b.situacao !== "em_curso")
        console.warn(`ATENÇÃO: empresa ${id} abre o dia a dia em ${dia.b.competencia} (${dia.b.situacao}). Para mostrar o mês em curso, grave com a data do servidor em ${EM_CURSO}.`);
      for (const p of PERIODOS) await gravar(papel, token, `${base}/resultado-por-dia?competencia=${EM_CURSO}&periodo=${p}`);
      await gravar(papel, token, `${base}/papeis`);
      await gravar(papel, token, `${base}/ajustes`);
      for (const m of MESES) await gravar(papel, token, `${base}/ajustes?competencia=${m}`);
      for (const m of MESES) {
        const pp = await gravar(papel, token, `${base}/papeis?competencia=${m}`);
        if (pp.s === 200) for (const x of pp.b.papeis) await gravar(papel, token, `${base}/papeis/${x.conta}?competencia=${m}`);
      }
      // contabilidade: balancete, diário e razão de cada conta, mês a mês e no semestre
      if (papel === "socio") {
        for (const [de, ate] of [...MESES.map((m) => [m, m]), [MESES[0], ULTIMO]]) {
          const bal = await gravar(papel, token, `${base}/contabil/balancete?de=${de}&ate=${ate}`);
          await gravar(papel, token, `${base}/contabil/diario?de=${de}&ate=${ate}`);
          const contas = bal.s === 200 ? bal.b.linhas.filter((l) => !l.sintetica).map((l) => l.codigo) : [];
          for (const c of contas) await gravar(papel, token, `${base}/contabil/razao?conta=${encodeURIComponent(c)}&de=${de}&ate=${ate}`);
        }
      }
      for (const m of MESES) {
        for (const p of [`/resumo?competencia=${m}`, `/fpa?competencia=${m}`, `/ponte?competencia=${m}`, `/simples?competencia=${m}`, `/simples/separado?competencia=${m}`, `/presumido?competencia=${m}`, `/comparar-regimes?competencia=${m}`, `/notas?competencia=${m}`, `/oportunidades?competencia=${m}`,
          `/fechamentos/${m}/edicoes`, `/por-que-mudou?competencia=${m}`]) await gravar(papel, token, base + p);
        // o que falta no mês, que a tela mostra ao aprovar
        if (papel === "socio") await gravar(papel, token, `${base}/fechamentos/${m}/pendencias`);
        // o resumo de revisão, que a tela mostra no topo do rascunho
        if (papel === "socio") await gravar(papel, token, `${base}/fechamentos/${m}/resumo-revisao`);
        // reforma tributária: padrão e o deslizante de vendas a empresas (passo de 10%)
        if (clientes.find((c) => c.id === id)?.regime_tributario === "simples_nacional") {
          await gravar(papel, token, `${base}/reforma?competencia=${m}`);
          for (let b = 0; b <= 100; b += 10) await gravar(papel, token, `${base}/reforma?competencia=${m}&b2b=${b}`);
        }
        for (const p of PERIODOS) await gravar(papel, token, `${base}/resultado-por-dia?competencia=${m}&periodo=${p}`);
        const f = await gravar(papel, token, `${base}/fechamentos`);
        const fm = Array.isArray(f.b) ? f.b.find((x) => x.competencia === m) : null;
        const grupos = ["receita", "despesa", ...(fm ? fm.metricas.dre.map((l) => l.grupo) : [])];
        for (const g of grupos) {
          const rec = await gravar(papel, token, `${base}/recibo?competencia=${m}&grupo=${encodeURIComponent(g)}`);
          if (rec.s === 200 && (m === ULTIMO || m === MESES[MESES.length - 2])) {
            for (const l of rec.b.lancamentos.slice(0, 25)) await gravar(papel, token, `${base}/lancamentos/${l.id}/origem`);
          }
        }
      }
    }
  }
  await varrer("socio", socio, clientes.map((c) => c.id));
  await varrer("cliente", cliente, [padaria.id]);

  // cenários "e se": um controle por vez, de 5 em 5 pontos
  const passos = [];
  for (let v = -50; v <= 50; v += 5) passos.push(v);
  for (const c of clientes) {
    const k = (rp, ac, cu, de) => [c.id, ULTIMO, rp, ac, cu, de].join("|");
    const sim = async (rp, ac, cu, de) => {
      const ajustes = [...(cu ? [{ grupo: "custos", pct: cu / 100 }] : []), ...(de ? [{ grupo: "despesas_operacionais", pct: de / 100, valor: 0 }] : [])];
      const g = await chamar(socio, "POST", `/api/clientes/${c.id}/simulacao`, { competencia: ULTIMO, cenario: { receita_pct: rp / 100, custos_acompanham_receita: ac, ajustes } });
      if (g.s === 200) gravado.sim[k(rp, ac, cu, de)] = g.b;
    };
    for (const v of passos) {
      await sim(v, true, 0, 0);
      await sim(v, false, 0, 0);
      if (v) { await sim(0, true, v, 0); await sim(0, false, v, 0); await sim(0, true, 0, v); await sim(0, false, 0, v); }
    }
  }

  // ---------- navegar pelo app de verdade (pega chamadas não previstas) ----------
  const navegador = await chromium.launch(process.env.CHROME ? { executablePath: process.env.CHROME, args: ["--no-sandbox"] } : {});
  for (const [papel, token] of [["socio", socio], ["cliente", cliente]]) {
    const pagina = await navegador.newPage({ viewport: { width: 1300, height: 900 } });
    pagina.on("response", async (resp) => {
      const u = new URL(resp.url());
      const caminho = u.pathname + u.search;
      if (!caminho.startsWith("/api/") || resp.request().method() !== "GET" || gravado[papel][caminho]) return;
      try {
        const texto = await resp.text();
        gravado[papel][caminho] = { s: resp.status(), b: texto ? JSON.parse(texto) : null };
        console.log("extra:", papel, caminho);
      } catch { /* resposta sem corpo */ }
    });
    await pagina.goto(B);
    await pagina.evaluate((t) => localStorage.setItem("ledvia:sessao", t), token);
    const rotas = papel === "socio"
      ? ["/carteira", "/oportunidades", "/diagnostico", "/resumo", "/dia-a-dia", "/fila", "/fechamento", "/fpa", "/cenarios", "/fontes", "/notas", "/plano-contas", "/pendencias", "/memoria", "/agentes",
         "/formulas", "/piloto", "/equipe", "/marca-relatorio", "/conta"]
      : ["/", "/dia-a-dia", "/pagar", "/fechamento", "/fpa", "/cenarios", "/fontes", "/pendencias", "/formulas", "/conta"];
    const ids = papel === "socio" ? clientes.map((c) => c.id) : [padaria.id];
    for (const id of ids) {
      await pagina.evaluate((i) => localStorage.setItem("contabil-ia:cliente", String(i)), id);
      const novas = papel === "socio" && ids.indexOf(id) >= 4;
      for (const rota of novas ? rotas.filter((r) => ["/resumo", "/fechamento", "/fpa", "/pendencias", "/agentes"].includes(r)) : rotas) {
        await pagina.goto(B + rota);
        await pagina.waitForTimeout(700);
      }
    }
    await pagina.close();
  }
  await navegador.close();

  // o link de resposta e o atalho do WhatsApp apontam para o servidor da gravação: ficam de fora
  for (const papel of ["socio", "cliente"]) {
    for (const [caminho, g] of Object.entries(gravado[papel])) {
      if (/\/pedidos$/.test(caminho) && Array.isArray(g.b)) for (const p of g.b) { delete p.link; delete p.whatsapp_url; }
      if (/\/avisos$/.test(caminho) && Array.isArray(g.b)) {
        for (const a of g.b) if (typeof a.corpo === "string") a.corpo = a.corpo.replace(/https?:\/\/\S+\/r\/[0-9a-f]{64}/g, "(link de resposta)");
      }
    }
  }
  // relatório em Excel de cada mês. Por último, porque o rascunho também é gravado já aprovado
  // (na demonstração dá para aprovar o mês) e isso muda o banco.
  const excel = {};
  async function gravarExcel(id, m, chave) {
    const r = await fetch(`${B}/api/clientes/${id}/fechamentos/${m}/exportar`, { headers: { authorization: `Bearer ${socio}` } });
    if (!r.ok) throw new Error(`Excel de ${id} ${m}: ${r.status} ${await r.text()}`);
    const nome = /filename="([^"]+)"/.exec(r.headers.get("content-disposition"))[1];
    (excel[id] ??= {})[chave] = { nome, previa: nome.includes("-previa"), b64: Buffer.from(await r.arrayBuffer()).toString("base64") };
  }
  for (const c of clientes) {
    for (const f of (await chamar(socio, "GET", `/api/clientes/${c.id}/fechamentos`)).b) {
      await gravarExcel(c.id, f.competencia, f.competencia);
      if (f.status === "revisado") continue;
      await chamar(socio, "POST", `/api/clientes/${c.id}/fechamentos/${f.competencia}/revisao`, { confirmar_pendencias: true });
      await gravarExcel(c.id, f.competencia, `${f.competencia}|aprovado`);
    }
  }
  // um arquivo geral, um por empresa (mais um com as planilhas), um do portal do cliente
  const arquivos = { "geral.json": {}, "cliente.json": gravado.cliente, "logo.json": { tipo: "image/png", b64: logo.toString("base64") } };
  const daEmpresa = (id) => (arquivos[`empresa-${id}.json`] ??= { r: {}, sim: {} });
  for (const [caminho, g] of Object.entries(gravado.socio)) {
    const id = /^\/api\/clientes\/(\d+)\//.exec(caminho)?.[1];
    (id ? daEmpresa(id).r : arquivos["geral.json"])[caminho] = g;
  }
  for (const [chave, g] of Object.entries(gravado.sim)) daEmpresa(chave.split("|")[0]).sim[chave] = g;
  for (const [id, planilhas] of Object.entries(excel)) arquivos[`excel-${id}.json`] = planilhas;
  fs.rmSync(SAIDA, { recursive: true, force: true });
  fs.mkdirSync(SAIDA, { recursive: true });
  let bytes = 0;
  for (const [nome, conteudo] of Object.entries(arquivos)) {
    const texto = JSON.stringify(conteudo);
    bytes += Buffer.byteLength(texto);
    fs.writeFileSync(`${SAIDA}/${nome}`, texto);
  }
  const n = Object.keys(gravado.socio).length + Object.keys(gravado.cliente).length;
  console.log(`gravado: ${SAIDA} (${n} respostas, ${Object.keys(gravado.sim).length} cenários, ${(bytes / 1e6).toFixed(1)} MB em ${Object.keys(arquivos).length} arquivos)`);
})();
