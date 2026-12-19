"""Conjunto de avaliação da LEITURA de planilhas: arquivos bagunçados + gabarito.

    python3 scripts/avaliacao/gerar_planilhas.py avaliacao/planilhas

Tudo é SINTÉTICO (empresas e valores inventados, semente fixa), escrito para
imitar o que chega de verdade aos escritórios: título e linhas soltas antes do
cabeçalho, subtotais, saldo, colunas fora de ordem, "R$" no texto, negativo
entre parênteses, débito/crédito, matriz mês a mês, várias empresas no mesmo
arquivo. O GABARITO sai do próprio gerador (os lançamentos que ele escreveu),
nunca do leitor que está sendo avaliado.

Gabarito de cada arquivo (`<arquivo>.gabarito.json`):
  empresas: [{nome, lancamentos, receita, despesa (centavos), meses: {AAAA-MM: {receita, despesa}},
              grupos: {rótulo da conta: grupo da DRE esperado}}]
Só entram em `grupos` contas sem ambiguidade (aluguel, vendas, tarifa, juros...).
"""
import csv
import json
import os
import random
import sys
from datetime import date

from openpyxl import Workbook

SAIDA = sys.argv[1] if len(sys.argv) > 1 else "avaliacao/planilhas"
MESES = [(2026, 9), (2026, 10), (2026, 11)]
NOME_MES = {9: "SETEMBRO", 10: "OUTUBRO", 11: "NOVEMBRO"}
ABREV = {9: "set/26", 10: "out/26", 11: "nov/26"}

# rótulo → (tipo, grupo esperado ou None se ambíguo, faixa de valor em reais)
CONTAS = {
    "Vendas cartão": ("receita", "receita_bruta", (900, 4200)),
    "Vendas PIX": ("receita", "receita_bruta", (400, 2600)),
    "Prestação de serviços": ("receita", "receita_bruta", (1500, 7000)),
    "Rendimento aplicação": ("receita", "receitas_financeiras", (20, 180)),
    "Aluguel": ("despesa", "despesas_operacionais", (2500, 5200)),
    "Energia elétrica": ("despesa", "despesas_operacionais", (300, 1400)),
    "Salários": ("despesa", "despesas_operacionais", (3000, 9000)),
    "Fornecedor de mercadorias": ("despesa", "custos", (1500, 8000)),
    "Tarifa bancária": ("despesa", "despesas_financeiras", (15, 90)),
    "Juros cheque especial": ("despesa", "despesas_financeiras", (40, 400)),
    "DAS Simples Nacional": ("despesa", "deducoes", (300, 2200)),
    "Material de escritório": ("despesa", "despesas_operacionais", (50, 600)),
}


def br(c, rs=False, sinal=False):
    """centavos → '1.234,56' (opcional 'R$ ', opcional sinal)."""
    neg = c < 0
    c = abs(c)
    inteiro, cent = divmod(c, 100)
    s = f"{inteiro:,}".replace(",", ".") + f",{cent:02d}"
    if rs:
        s = "R$ " + s
    if neg:
        s = "-" + s
    elif sinal:
        s = s
    return s


def movimentos(r, contas, por_mes=(1, 3)):
    """Lista de (data, rótulo, tipo, centavos) para os 3 meses."""
    out = []
    for (a, m) in MESES:
        for rot in contas:
            tipo, _, (lo, hi) = CONTAS[rot]
            for _ in range(r.randint(*por_mes)):
                out.append((date(a, m, r.randint(1, 28)), rot, tipo, r.randint(lo * 100, hi * 100)))
    out.sort(key=lambda x: (x[0], x[1]))
    return out


def gabarito_empresa(nome, movs, rotulo=lambda m: m[1]):
    g = {"nome": nome, "lancamentos": len(movs), "receita": 0, "despesa": 0, "meses": {}, "grupos": {}}
    for mv in movs:
        d, rot, tipo, c = mv[:4]
        g[tipo] += c
        k = f"{d.year}-{d.month:02d}"
        g["meses"].setdefault(k, {"receita": 0, "despesa": 0})[tipo] += c
        grupo = CONTAS[rot][1]
        if grupo:
            g["grupos"][rotulo(mv)] = grupo
    return g


def salvar(nome, descricao, empresas, dificuldade):
    with open(os.path.join(SAIDA, nome + ".gabarito.json"), "w", encoding="utf-8") as f:
        json.dump({"arquivo": nome, "descricao": descricao, "dificuldade": dificuldade, "empresas": empresas}, f, ensure_ascii=False, indent=1)


def main():
    os.makedirs(SAIDA, exist_ok=True)
    r = random.Random(2026)

    # 01: extrato com título, valor com sinal, saldo e linha de saldo final
    nome = "Padaria Trigo Dourado"
    movs = movimentos(r, ["Vendas cartão", "Vendas PIX", "Aluguel", "Fornecedor de mercadorias", "Tarifa bancária"])
    arq = "e01_extrato_sinal_saldo.csv"
    with open(os.path.join(SAIDA, arq), "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f, delimiter=";")
        w.writerow([f"Extrato de conta corrente - {nome} LTDA"])
        w.writerow(["Agência 0001 / Conta 12345-6"])
        w.writerow([])
        w.writerow(["Data", "Histórico", "Documento", "Valor (R$)", "Saldo (R$)"])
        saldo = 500000
        for i, (d, rot, tipo, c) in enumerate(movs):
            v = c if tipo == "receita" else -c
            saldo += v
            w.writerow([d.strftime("%d/%m/%Y"), rot.upper(), f"{1000 + i}", br(v), br(saldo)])
        w.writerow(["", "SALDO FINAL", "", "", br(saldo)])
    salvar(arq, "extrato com título, valor com sinal, coluna de saldo e linha de saldo final", [gabarito_empresa(nome + " LTDA", movs, lambda m: m[1].upper())], "fácil")

    # 02: débito e crédito em colunas separadas, vírgula como separador de campo
    nome = "Oficina Roda Viva"
    movs = movimentos(r, ["Prestação de serviços", "Fornecedor de mercadorias", "Energia elétrica", "Juros cheque especial", "Tarifa bancária"])
    arq = "e02_debito_credito.csv"
    with open(os.path.join(SAIDA, arq), "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f, delimiter=",")
        w.writerow([f"{nome} - movimentação"])
        w.writerow(["Data", "Descrição", "Débito", "Crédito"])
        for d, rot, tipo, c in movs:
            w.writerow([d.strftime("%d/%m/%Y"), rot, br(c) if tipo == "despesa" else "", br(c) if tipo == "receita" else ""])
    salvar(arq, "débito e crédito em duas colunas, separador vírgula com valores entre aspas", [gabarito_empresa(nome, movs)], "fácil")

    # 03: livro caixa xlsx, entrada/saída, datas do Excel, subtotal por mês, linhas em branco
    nome = "Clínica Sorriso Leve"
    movs = movimentos(r, ["Prestação de serviços", "Aluguel", "Salários", "Material de escritório", "DAS Simples Nacional"])
    arq = "e03_livro_caixa_subtotais.xlsx"
    wb = Workbook()
    ws = wb.active
    ws.title = "Caixa"
    ws.append([f"{nome.upper()} — LIVRO CAIXA"])
    ws.append(["atualizado pela recepção"])
    ws.append([])
    ws.append(["Data", "Histórico", "Categoria", "Entrada", "Saída"])
    for (a, m) in MESES:
        ent = sai = 0
        for d, rot, tipo, c in [x for x in movs if (x[0].year, x[0].month) == (a, m)]:
            ws.append([d, f"{rot} {d.day:02d}/{m:02d}", rot, c / 100 if tipo == "receita" else None, c / 100 if tipo == "despesa" else None])
            ent += c if tipo == "receita" else 0
            sai += c if tipo == "despesa" else 0
        ws.append([None, f"Total de {NOME_MES[m].lower()}", None, ent / 100, sai / 100])
        ws.append([])
    for row in ws.iter_rows(min_row=5, max_col=1):
        for cel in row:
            cel.number_format = "DD/MM/YYYY"
    wb.save(os.path.join(SAIDA, arq))
    salvar(arq, "livro caixa com entrada/saída, categoria, datas do Excel, subtotal por mês e linhas em branco", [gabarito_empresa(nome, movs)], "média")

    # 04: contas a receber e a pagar em abas separadas, com situação e vencimento
    nome = "Studio Pilates Equilíbrio"
    rec = movimentos(r, ["Prestação de serviços"], (4, 7))
    pag = movimentos(r, ["Aluguel", "Energia elétrica", "Salários", "DAS Simples Nacional"])
    arq = "e04_receber_pagar_abas.xlsx"
    wb = Workbook()
    for titulo, lista, quem in (("A receber", rec, "Cliente"), ("A pagar", pag, "Fornecedor")):
        ws = wb.active if titulo == "A receber" else wb.create_sheet(titulo)
        ws.title = titulo
        ws.append([f"{nome} — contas {titulo.lower()}"])
        ws.append(["Vencimento", quem, "Categoria", "Valor", "Situação"])
        for d, rot, tipo, c in lista:
            ws.append([d.strftime("%d/%m/%Y"), r.choice(["Ana P.", "Bruno S.", "Carla M.", "Diego R."]) if quem == "Cliente" else r.choice(["Imobiliária Centro", "Companhia de Luz", "Equipe", "Receita Federal"]), rot, br(c, rs=True), r.choice(["Pago", "Pago", "Em aberto"])])
    wb.save(os.path.join(SAIDA, arq))
    salvar(arq, "contas a receber e a pagar em abas separadas (o tipo vem da aba), valor com R$, situação e vencimento", [gabarito_empresa(nome, sorted(rec + pag))], "média")

    # 05: DRE mês a mês (matriz), com linhas de grupo e de total
    nome = "Mercadinho Bom Preço"
    contas = ["Vendas cartão", "Vendas PIX", "Fornecedor de mercadorias", "Aluguel", "Salários", "Energia elétrica", "Tarifa bancária"]
    arq = "e05_dre_matriz_mensal.xlsx"
    wb = Workbook()
    ws = wb.active
    ws.title = "DRE"
    ws.append([f"{nome} — DRE gerencial"])
    ws.append([])
    ws.append(["Conta"] + [ABREV[m] for _, m in MESES] + ["Total"])
    movs = []
    for bloco, tipo in (("RECEITAS", "receita"), ("DESPESAS", "despesa")):
        ws.append([bloco])
        tot = [0, 0, 0]
        for rot in [c for c in contas if CONTAS[c][0] == tipo]:
            vals = []
            for i, (a, m) in enumerate(MESES):
                lo, hi = CONTAS[rot][2]
                c = r.randint(lo * 300, hi * 300)
                vals.append(c)
                tot[i] += c
                movs.append((date(a, m, 1), rot, tipo, c))
            ws.append([rot] + [v / 100 for v in vals] + [sum(vals) / 100])
        ws.append([f"Total {bloco.lower()}"] + [t / 100 for t in tot] + [sum(tot) / 100])
        ws.append([])
    wb.save(os.path.join(SAIDA, arq))
    salvar(arq, "matriz mês a mês (contas nas linhas, meses nas colunas), linhas de grupo e de total", [gabarito_empresa(nome, sorted(movs))], "média")

    # 06: várias empresas, uma aba cada
    arq = "e06_varias_empresas.xlsx"
    wb = Workbook()
    gabs = []
    for i, (nome, contas) in enumerate((
        ("Agência Pixel Norte", ["Prestação de serviços", "Aluguel", "Salários", "Tarifa bancária"]),
        ("Restaurante Sabor da Serra", ["Vendas cartão", "Vendas PIX", "Fornecedor de mercadorias", "Aluguel", "Energia elétrica"]),
        ("Loja Fio de Ouro Tecidos", ["Vendas cartão", "Fornecedor de mercadorias", "DAS Simples Nacional", "Juros cheque especial"]),
    )):
        movs = movimentos(r, contas)
        ws = wb.active if i == 0 else wb.create_sheet()
        ws.title = nome[:31]
        ws.append([nome])
        ws.append(["Data", "Descrição", "Tipo", "Valor"])
        for d, rot, tipo, c in movs:
            ws.append([d.strftime("%d/%m/%Y"), rot, "Receita" if tipo == "receita" else "Despesa", c / 100])
        gabs.append(gabarito_empresa(nome, movs))
    wb.save(os.path.join(SAIDA, arq))
    salvar(arq, "três empresas no mesmo arquivo, uma aba para cada, coluna Receita/Despesa", gabs, "média")

    # 07: colunas fora de ordem, valor como texto com R$, tipo em coluna
    nome = "Transportadora Via Rápida"
    movs = movimentos(r, ["Prestação de serviços", "Fornecedor de mercadorias", "Salários", "Juros cheque especial", "Rendimento aplicação"])
    arq = "e07_colunas_fora_de_ordem.xlsx"
    wb = Workbook()
    ws = wb.active
    ws.title = "Lançamentos"
    ws.append([f"Empresa: {nome}"])
    ws.append(["Valor (R$)", "Categoria", "Natureza", "Data do lançamento", "Obs"])
    for d, rot, tipo, c in movs:
        ws.append([br(c, rs=True), rot, "Entrada" if tipo == "receita" else "Saída", d.strftime("%d/%m/%Y"), ""])
    wb.save(os.path.join(SAIDA, arq))
    salvar(arq, "colunas fora da ordem habitual, valor como texto 'R$ 1.234,56', natureza Entrada/Saída", [gabarito_empresa(nome, movs)], "média")

    # 08: negativo entre parênteses e data com ano de dois dígitos
    nome = "Escola de Idiomas Ponte"
    movs = movimentos(r, ["Prestação de serviços", "Aluguel", "Salários", "Material de escritório", "Tarifa bancária"])
    arq = "e08_parenteses_ano_curto.csv"
    with open(os.path.join(SAIDA, arq), "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f, delimiter=";")
        w.writerow([nome])
        w.writerow(["Dt", "Lançamento", "Valor"])
        for d, rot, tipo, c in movs:
            w.writerow([d.strftime("%d/%m/%y"), rot, br(c) if tipo == "receita" else f"({br(c)})"])
    salvar(arq, "despesa como negativo entre parênteses e data com ano de dois dígitos (dd/mm/aa)", [gabarito_empresa(nome, movs)], "difícil")

    # 09: meses em linhas separadoras e só o dia na coluna de data
    nome = "Floricultura Jardim Claro"
    movs = movimentos(r, ["Vendas cartão", "Vendas PIX", "Fornecedor de mercadorias", "Aluguel"])
    arq = "e09_meses_como_separador.xlsx"
    wb = Workbook()
    ws = wb.active
    ws.title = "Movimento"
    ws.append([f"{nome} - movimento 2026"])
    ws.append(["Dia", "Descrição", "Valor"])
    for (a, m) in MESES:
        ws.append([f"{NOME_MES[m]}/{a}"])
        for d, rot, tipo, c in [x for x in movs if (x[0].year, x[0].month) == (a, m)]:
            ws.append([d.day, rot, c / 100 if tipo == "receita" else -c / 100])
    wb.save(os.path.join(SAIDA, arq))
    salvar(arq, "mês numa linha separadora ('OUTUBRO/2026') e só o dia na coluna de data", [gabarito_empresa(nome, movs)], "difícil")

    # 10: cabeçalho em duas linhas (grupo 'Movimento' sobre Entrada/Saída)
    nome = "Pet Shop Amigo Fiel"
    movs = movimentos(r, ["Vendas cartão", "Prestação de serviços", "Fornecedor de mercadorias", "Aluguel", "DAS Simples Nacional"])
    arq = "e10_cabecalho_duas_linhas.xlsx"
    wb = Workbook()
    ws = wb.active
    ws.title = "Fluxo"
    ws.append([f"{nome} — fluxo de caixa realizado"])
    ws.append(["", "", "Movimento", ""])
    ws.merge_cells("C2:D2")
    ws.append(["Data", "Descrição", "Entrada", "Saída"])
    for d, rot, tipo, c in movs:
        ws.append([d, rot, c / 100 if tipo == "receita" else None, c / 100 if tipo == "despesa" else None])
    for row in ws.iter_rows(min_row=4, max_col=1):
        for cel in row:
            cel.number_format = "DD/MM/YYYY"
    wb.save(os.path.join(SAIDA, arq))
    salvar(arq, "cabeçalho em duas linhas com célula mesclada", [gabarito_empresa(nome, movs)], "média")

    # 11: separado por tabulação, com observações no rodapé
    nome = "Academia Corpo em Forma"
    movs = movimentos(r, ["Prestação de serviços", "Aluguel", "Energia elétrica", "Salários", "Tarifa bancária"])
    arq = "e11_tabulacao_rodape.txt"
    with open(os.path.join(SAIDA, arq), "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f, delimiter="\t")
        w.writerow([f"Relatório financeiro - {nome}"])
        w.writerow(["Data", "Descrição", "Tipo", "Valor"])
        for d, rot, tipo, c in movs:
            w.writerow([d.strftime("%d/%m/%Y"), rot, "C" if tipo == "receita" else "D", br(c)])
        w.writerow([])
        w.writerow(["Obs.: valores conferidos com o extrato do banco."])
        w.writerow(["Gerado em 05/12/2026"])
    salvar(arq, "texto separado por tabulação, tipo C/D e observações no rodapé", [gabarito_empresa(nome, movs)], "média")

    # 12: aba de resumo que repete os totais (não pode somar duas vezes)
    nome = "Papelaria Ponto Final"
    movs = movimentos(r, ["Vendas cartão", "Vendas PIX", "Fornecedor de mercadorias", "Aluguel", "Material de escritório"])
    arq = "e12_aba_resumo_duplicada.xlsx"
    wb = Workbook()
    ws = wb.active
    ws.title = "Resumo"
    ws.append([f"{nome} — resumo do trimestre"])
    ws.append(["Mês", "Receitas", "Despesas", "Resultado"])
    g = gabarito_empresa(nome, movs)
    for k, v in sorted(g["meses"].items()):
        ws.append([k, v["receita"] / 100, v["despesa"] / 100, (v["receita"] - v["despesa"]) / 100])
    ws = wb.create_sheet("Lançamentos")
    ws.append(["Data", "Histórico", "Entrada", "Saída"])
    for d, rot, tipo, c in movs:
        ws.append([d.strftime("%d/%m/%Y"), rot, c / 100 if tipo == "receita" else None, c / 100 if tipo == "despesa" else None])
    wb.save(os.path.join(SAIDA, arq))
    salvar(arq, "aba de resumo com os totais por mês antes da aba de lançamentos (não pode contar duas vezes)", [g], "difícil")

    print(f"12 planilhas e gabaritos em {SAIDA}")


main()
