"""Gera um cliente sintético com N lançamentos em 24 meses (2025-01..2026-12) num banco Ledvia já migrado.

Uso: python3 carga.py <banco> <lançamentos> <nome> [notas]
Com [notas], a empresa vira do Simples (Anexo I) e recebe notas de venda com 3 itens cada, ligadas às
primeiras receitas: serve para medir Notas fiscais e o DAS com as receitas separadas."""
import random, sqlite3, sys, time
db, n, nome = sys.argv[1], int(sys.argv[2]), sys.argv[3]
notas = int(sys.argv[4]) if len(sys.argv) > 4 else 0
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
# com notas, a receita precisa caber no limite do Simples (R$ 4,8 milhões por ano)
escala = min(1.0, 5_000 / n * 2) if notas else 1.0
for k in range(n):
    cid, tp, _ = random.choices(ids, pesos)[0]
    a, m, d = 2025 + (k % 24) // 12, (k % 12) + 1, random.randint(1, 28)
    comp = f"{a:04d}-{m:02d}-{d:02d}"
    pago = random.random() < 0.85
    valor = round(random.lognormvariate(5.5, 1.0) * (1.6 if tp == "receita" else 1.0) * escala, 2)
    linhas.append((cli, tp, f"t{k}", valor, comp, comp, comp if pago else None, "quitado" if pago else "aberto", cid, f, f"l{k}"))
cur.executemany("INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, data_competencia, data_vencimento, data_pagamento, status, categoria_id, fonte_id, id_externo) VALUES (?,?,?,?,?,?,?,?,?,?,?)", linhas)
c.commit()
print(f"cliente {cli}: {n} lançamentos inseridos em {time.time()-t:.1f}s")
if notas:
    cur.execute("UPDATE clientes SET regime_tributario = 'simples_nacional', anexo_simples = 'I' WHERE id = ?", (cli,))
    classes = [("5102", "19052090", "102", "49"), ("5405", "22021000", "500", "04"), ("5405", "33051000", "500", "04"), ("5102", "22021000", "102", "49")]
    t = time.time(); nf = []; itens = []
    prox = cur.execute("SELECT COALESCE(MAX(id), 0) FROM notas_fiscais").fetchone()[0]
    vendas = cur.execute("SELECT id, data_competencia, valor FROM lancamentos WHERE cliente_id = ? AND tipo = 'receita' ORDER BY id LIMIT ?", (cli, notas)).fetchall()
    for k, (lanc, dia, valor) in enumerate(vendas):
        prox += 1; cent = round(valor * 100)
        nf.append((prox, cli, f"{k:044d}", str(k + 1), "1", "nfe", "saida", dia, valor, "autorizada", f, f"n{k}", cent, 0))
        partes = [cent // 3, cent // 3, cent - 2 * (cent // 3)]
        itens += [(prox, cli, *random.choice(classes), 0, p) for p in partes]
        if k % 2:  # metade das receitas traz o número da nota; a outra metade casa por data e valor
            cur.execute("UPDATE lancamentos SET documento = ? WHERE id = ?", (str(k + 1), lanc))
    cur.executemany("INSERT INTO notas_fiscais (id, cliente_id, chave, numero, serie, modelo, tipo, data_emissao, valor_total, situacao, fonte_id, id_externo, venda_centavos, compra_centavos) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)", nf)
    cur.executemany("INSERT INTO notas_itens (nota_id, cliente_id, cfop, ncm, icms, pis, iss_retido, centavos) VALUES (?,?,?,?,?,?,?,?)", itens)
    c.commit()
    print(f"{len(nf)} notas com {len(itens)} itens em {time.time()-t:.1f}s")
