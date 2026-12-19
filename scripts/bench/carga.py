"""Gera um cliente sintético com N lançamentos em 24 meses (2025-01..2026-12) num banco Ledvia já migrado."""
import random, sqlite3, sys, time
db, n, nome = sys.argv[1], int(sys.argv[2]), sys.argv[3]
random.seed(42)
c = sqlite3.connect(db)
cur = c.cursor()
esc = cur.execute("SELECT MIN(id) FROM escritorios").fetchone()[0]  # None antes da configuração inicial
cur.execute("INSERT INTO clientes (nome, escritorio_id) VALUES (?, ?)", (nome, esc)); cli = cur.lastrowid
cur.execute("INSERT INTO fontes (cliente_id, tipo, nome) VALUES (?, 'planilha', 'carga sintética')", (cli,)); f = cur.lastrowid
cats = [("Vendas", "receita", "receita_bruta", 0.55), ("Serviços", "receita", "receita_bruta", 0.10), ("Simples Nacional", "despesa", "deducoes", 0.05),
        ("Mercadorias", "despesa", "custos", 0.15), ("Folha", "despesa", "despesas_operacionais", 0.07), ("Aluguel", "despesa", "despesas_operacionais", 0.03),
        ("Marketing", "despesa", "despesas_operacionais", 0.03), ("Tarifas", "despesa", "despesas_financeiras", 0.02)]
ids = []
for i, (nm, tp, g, w) in enumerate(cats):
    cur.execute("INSERT INTO categorias (cliente_id, nome, tipo, grupo_dre, fonte_id, id_externo) VALUES (?,?,?,?,?,?)", (cli, nm, tp, g, f, f"c{i}"))
    ids.append((cur.lastrowid, tp, w))
pesos = [w for *_, w in ids]
t = time.time(); linhas = []
for k in range(n):
    cid, tp, _ = random.choices(ids, pesos)[0]
    a, m, d = 2025 + (k % 24) // 12, (k % 12) + 1, random.randint(1, 28)
    comp = f"{a:04d}-{m:02d}-{d:02d}"
    pago = random.random() < 0.85
    valor = round(random.lognormvariate(5.5, 1.0) * (1.6 if tp == "receita" else 1.0), 2)
    linhas.append((cli, tp, f"t{k}", valor, comp, comp, comp if pago else None, "quitado" if pago else "aberto", cid, f, f"l{k}"))
cur.executemany("INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, data_competencia, data_vencimento, data_pagamento, status, categoria_id, fonte_id, id_externo) VALUES (?,?,?,?,?,?,?,?,?,?,?)", linhas)
c.commit()
print(f"cliente {cli}: {n} lançamentos inseridos em {time.time()-t:.1f}s")
