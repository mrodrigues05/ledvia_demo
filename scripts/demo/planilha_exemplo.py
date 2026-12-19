"""Gera uma planilha de exemplo "do mundo real" (bagunçada) com três empresas fictícias.

    python3 scripts/demo/planilha_exemplo.py frontend/public/exemplo-planilha-baguncada.xlsx

- Aba "Padaria Bom Grão": livro caixa com título, linhas em branco, colunas
  Entrada/Saída, subtotais por mês, datas ora como data ora como texto, valores
  com "R$".
- Aba "Studio Lume (serviços)": lista de lançamentos com coluna C/D, situação
  (pago, em aberto, cancelado), vencimento e cliente/fornecedor.
- Aba "Mercearia Sol - DRE": matriz mensal (contas nas linhas, meses nas colunas) com total.
Tudo fictício e reproduzível (semente fixa).
"""
import random
import sys
from datetime import date, timedelta

from openpyxl import Workbook
from openpyxl.styles import Font

r = random.Random(42)
wb = Workbook()

# ---------- 1. padaria: livro caixa ----------
ws = wb.active
ws.title = "Padaria Bom Grão"
ws["A1"] = "PADARIA BOM GRÃO LTDA — CONTROLE DE CAIXA 2026"
ws["A1"].font = Font(bold=True, size=13)
ws["A2"] = "planilha da dona Marta (atualizar toda sexta)"
ws.append([])
ws.append(["Data", "Histórico", "Categoria", "Entrada", "Saída", "Saldo"])
saldo = 8000.0
linha = 5
for mes in range(6, 12):
    ent_mes = sai_mes = 0.0
    dias = sorted(r.sample(range(1, 28), 18))
    itens = []
    for d in dias:
        itens.append((date(2026, mes, d), f"Vendas balcão dia {d}", "Vendas", round(r.uniform(2200, 3600), 2), None))
    itens += [
        (date(2026, mes, 5), "Aluguel loja", "Aluguel", None, 4500.00),
        (date(2026, mes, 7), "Farinha e insumos - Moinho Estrela", "Insumos", None, round(r.uniform(9000, 12500), 2)),
        (date(2026, mes, 12), "Folha funcionários", "Salários", None, 14200.00),
        (date(2026, mes, 15), "Conta de luz", "Energia", None, round(r.uniform(1800, 2600), 2)),
        (date(2026, mes, 20), "DAS simples", "Impostos", None, round(r.uniform(3300, 4200), 2)),
        (date(2026, mes, 22), "Encomenda festa - Buffet Aurora", "Vendas", round(r.uniform(1500, 4800), 2), None),
        (date(2026, mes, 25), "Tarifa banco", "", None, 89.90),
        (date(2026, mes, 26), "Transferência p/ poupança", "", None, 2000.00),
    ]
    if mes == 10:
        itens.append((date(2026, mes, 18), "Conserto forno", "Manutenção", None, 6800.00))
    itens.sort(key=lambda x: x[0])
    for dt, hist, cat, ent, sai in itens:
        saldo += (ent or 0) - (sai or 0)
        ent_mes += ent or 0
        sai_mes += sai or 0
        # metade das datas como texto, valores às vezes com R$
        data = dt if r.random() < 0.5 else dt.strftime("%d/%m/%y")
        e = ent if (ent is None or r.random() < 0.7) else f"R$ {ent:,.2f}".replace(",", "X").replace(".", ",").replace("X", ".")
        s = sai if (sai is None or r.random() < 0.7) else f"R$ {sai:,.2f}".replace(",", "X").replace(".", ",").replace("X", ".")
        ws.append([data, hist, cat, e, s, round(saldo, 2)])
        linha += 1
    ws.append(["", f"TOTAL {dt.strftime('%m/%Y')}", "", round(ent_mes, 2), round(sai_mes, 2), ""])
    ws.append([])
    linha += 2
for c in "ABCDEF":
    ws.column_dimensions[c].width = 18
ws.column_dimensions["B"].width = 36

# ---------- 2. studio: lançamentos com C/D e situação ----------
ws = wb.create_sheet("Studio Lume (serviços)")
ws.append(["Exportado do sistema em 03/12/2026", "", "", "", "", "", ""])
ws.append(["Dt. Lanç.", "Descrição", "Cliente / Fornecedor", "Valor (R$)", "C/D", "Situação", "Vencimento"])
clientes = ["Construtora Vale Alto", "Clínica Bem Viver", "Escola Pequeno Saber", "Hotel Mirante", "Loja Ponto Certo"]
for mes in range(6, 12):
    for k, cli in enumerate(clientes):
        dt = date(2026, mes, 3 + k * 4)
        val = round(r.uniform(4000, 16000), 2)
        venc = dt + timedelta(days=30)
        sit = "Pago" if (mes < 10 or r.random() < 0.6) else "Em aberto"
        ws.append([dt, f"Projeto de identidade visual - parcela {mes - 5}", cli, val, "C", sit, venc])
    for desc, forn, v in [
        ("Pró-labore sócios", "Sócios", 12000.0),
        ("Assinaturas de software (Figma, Adobe)", "Diversos", 1450.0),
        ("Aluguel sala coworking", "Cowork Centro", 2800.0),
        ("Freelancer ilustração", "Ana Ribeiro ME", round(r.uniform(2000, 5000), 2)),
        ("ISS", "Prefeitura", round(r.uniform(1500, 2600), 2)),
        ("Contabilidade", "Escritório Contábil", 950.0),
    ]:
        dt = date(2026, mes, r.randint(5, 25))
        ws.append([dt, desc, forn, -v if r.random() < 0.3 else v, "D", "Pago", dt])
    if mes == 9:
        ws.append([date(2026, 9, 14), "Projeto cancelado pelo cliente", "Hotel Mirante", 7000.0, "C", "Cancelado", date(2026, 10, 14)])
ws.column_dimensions["B"].width = 44
ws.column_dimensions["C"].width = 26

# ---------- 3. mercearia: matriz mensal ----------
ws = wb.create_sheet("Mercearia Sol - DRE")
ws.append(["Mercearia Sol — resultado gerencial (valores em R$)"])
ws.append([])
meses = ["jun/26", "jul/26", "ago/26", "set/26", "out/26", "nov/26"]
ws.append(["Conta"] + meses)
base = {
    "Vendas de mercadorias": 95000,
    "(-) Simples Nacional": 6100,
    "(-) Compras de mercadorias": 58000,
    "Salários e encargos": 16500,
    "Aluguel": 5200,
    "Energia elétrica": 2900,
    "Marketing / panfletos": 900,
    "Tarifas e juros bancários": 640,
}
for conta, v in base.items():
    vals = [round(v * r.uniform(0.9, 1.12), 2) for _ in meses]
    ws.append([conta] + vals)
ws.append(["RESULTADO"] + ["=B4-SUM(B5:B11)".replace("B", c) for c in "BCDEFG"])
ws.column_dimensions["A"].width = 30

wb.save(sys.argv[1] if len(sys.argv) > 1 else "exemplo-planilha-baguncada.xlsx")
