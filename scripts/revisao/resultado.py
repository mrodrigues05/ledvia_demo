"""DRE do mês e balancete refeitos dos lançamentos brutos, sem o motor (demanda R3).

Só o texto dos itens 1 a 7 de docs/piloto/regras-para-validar.md. Centavos inteiros.
"Leitura" marca escolha nossa onde o texto não decide.

- Título cancelado não entra em nada (nem DRE, nem balancete).
- DRE por competência, pelo valor do título. Linha = soma de (receita +, despesa −) da conta, vezes o sinal
  da linha (receita +1, gasto −1): o estorno abate a linha sem mudar de linha (item 7).
- Leitura: a DRE do fechamento não leva juros e descontos da liquidação; o balancete leva (item 2).
- Item 1: receita D Clientes / C conta; recebimento D Banco / C Clientes. Despesa D conta / C Fornecedores;
  pagamento D Fornecedores / C Banco. Pago a mais ou a menos: juros ou desconto (item 2).
- Sem categoria: "a classificar" (item 3). Fora da DRE: transitória do passivo (item 4).
- Sem conta bancária: Disponível sem conta bancária identificada.
- Exercício = ano civil: contas de resultado começam janeiro em zero e o resultado dos anos anteriores
  vira saldo anterior de Lucros ou prejuízos acumulados (item 6).
"""
import random

# grupo -> (conta-mãe no plano, sinal da linha na DRE)
GRUPO = {
    "receita_bruta": ("3.1", 1), "deducoes": ("3.2", -1), "receitas_financeiras": ("3.3", 1),
    "custos": ("4.1", -1), "despesas_operacionais": ("4.2", -1), "despesas_financeiras": ("4.3", -1),
    "nao_classificado_despesa": ("4.9", -1), "nao_classificado_receita": ("3.9", 1),
    "nao_operacional": None,
}
BANCO_SEM = ("1.1.1.01", "Disponível sem conta bancária identificada")
CLIENTES = ("1.1.2", "Clientes (contas a receber)")
FORNECEDORES = ("2.1.1", "Fornecedores e contas a pagar")
TRANSITORIA = ("2.1.9", "Movimentos fora do resultado a classificar")
JUROS_REC, DESC_OBT = ("3.3", "Juros e acréscimos recebidos"), ("3.3", "Descontos obtidos")
JUROS_PAG, DESC_CON = ("4.3", "Juros e multas pagos"), ("4.3", "Descontos concedidos")
RESULTADO = ("3", "4")  # contas que zeram em janeiro
LUCROS = ("2.3.2", "Lucros ou prejuízos acumulados")

# (categoria, tipo) -> grupo que esperamos; o reembolso no Aluguel é reclassificado pela API antes da conta
CATEGORIAS = {
    ("Vendas de mercadorias", "receita"): "receita_bruta",
    ("Prestação de serviços", "receita"): "receita_bruta",
    ("Rendimentos de aplicação", "receita"): "receitas_financeiras",
    ("Transferência entre contas", "receita"): "nao_operacional",
    ("Aporte de sócio", "receita"): "nao_operacional",
    ("", "receita"): "nao_classificado_receita",
    ("Simples Nacional", "despesa"): "deducoes",
    ("Vendas canceladas", "despesa"): "deducoes",
    ("CMV", "despesa"): "custos",
    ("Aluguel", "despesa"): "despesas_operacionais",
    ("Energia elétrica", "despesa"): "despesas_operacionais",
    ("Tarifa bancária", "despesa"): "despesas_financeiras",
    ("Transferência entre contas", "despesa"): "nao_operacional",
    ("", "despesa"): "nao_classificado_despesa",
    # devolução lançada na conta de Vendas: deduções, sozinha (M5)
    ("Vendas de mercadorias", "despesa"): "deducoes",
    # estorno: reembolso de aluguel lançado no Aluguel (receita "Aluguel" também pode ser aluguel recebido)
    ("Aluguel", "receita"): "despesas_operacionais",
}
ESTORNOS = {k: CATEGORIAS[k] for k in [("Aluguel", "receita")]}
MESES = ["2025-11", "2025-12", "2026-01", "2026-02", "2026-03"]


def mes_seguinte(m):
    a, n = map(int, m.split("-"))
    return f"{a + n // 12}-{n % 12 + 1:02d}"


def lancamentos(semente=33):
    """Empresa fictícia: vendas, compras, transferências, estornos, cancelados, sem conta e sem categoria."""
    r = random.Random(semente)
    out = []

    def lin(mes, dia, cat, tipo, valor, sit="Pago", pago=None, conta="Banco Alfa", depois=0):
        pag = None
        if sit == "Pago":
            pm = mes
            for _ in range(depois):
                pm = mes_seguinte(pm)
            pag = f"{pm}-{min(dia + r.randint(0, 5), 28):02d}"
        out.append({"data": f"{mes}-{dia:02d}", "pagamento": pag, "descricao": f"L{len(out) + 1}", "categoria": cat,
                    "tipo": tipo, "valor": valor, "pago": pago if sit == "Pago" else None, "situacao": sit, "conta": conta})

    for mes in MESES:
        for _ in range(r.randint(4, 7)):
            v = r.randint(5_000, 900_000)
            caso = r.random()
            if caso < .15:
                lin(mes, r.randint(1, 25), "Vendas de mercadorias", "receita", v, "Aberto")
            elif caso < .3:
                lin(mes, r.randint(1, 25), "Vendas de mercadorias", "receita", v, depois=1, conta="Banco Beta")
            elif caso < .4:
                lin(mes, r.randint(1, 25), "Vendas de mercadorias", "receita", v, pago=v + r.randint(1, 3_000))
            elif caso < .5:
                lin(mes, r.randint(1, 25), "Vendas de mercadorias", "receita", v, pago=v - r.randint(1, 3_000))
            else:
                lin(mes, r.randint(1, 25), "Prestação de serviços", "receita", v, conta=r.choice(["Banco Alfa", "Banco Beta", ""]))
        lin(mes, 3, "Vendas de mercadorias", "receita", r.randint(10_000, 90_000), "Cancelado")
        lin(mes, 4, "Vendas canceladas", "despesa", r.randint(1_000, 9_000))
        lin(mes, 6, "Vendas de mercadorias", "despesa", r.randint(1_000, 20_000))  # estorno: devolução em Vendas
        lin(mes, 7, "Aluguel", "despesa", 350_000, pago=350_000 + r.choice([0, 1_750]))
        if r.random() < .6:
            lin(mes, 8, "Aluguel", "receita", r.randint(1_000, 30_000))  # estorno: reembolso no Aluguel
        lin(mes, 9, "CMV", "despesa", r.randint(50_000, 600_000), r.choice(["Pago", "Aberto"]), depois=r.randint(0, 2))
        lin(mes, 10, "Energia elétrica", "despesa", r.randint(20_000, 80_000), pago=None, conta=r.choice(["Banco Alfa", ""]))
        lin(mes, 11, "Energia elétrica", "despesa", r.randint(20_000, 80_000), pago=r.randint(15_000, 19_000))
        lin(mes, 12, "Tarifa bancária", "despesa", r.randint(500, 9_000), conta="Banco Beta")
        lin(mes, 13, "Simples Nacional", "despesa", r.randint(10_000, 90_000), depois=1)
        lin(mes, 14, "Rendimentos de aplicação", "receita", r.randint(100, 9_000), conta="Banco Beta")
        lin(mes, 15, "", "despesa", r.randint(1_000, 50_000), conta="")  # despesa sem conta e sem categoria
        lin(mes, 16, "", "receita", r.randint(1_000, 50_000), r.choice(["Pago", "Aberto"]))
        t = r.randint(10_000, 500_000)
        lin(mes, 17, "Transferência entre contas", "despesa", t, conta="Banco Alfa")
        lin(mes, 17, "Transferência entre contas", "receita", t, conta="Banco Beta")
        lin(mes, 18, "CMV", "despesa", r.randint(10_000, 60_000), "Cancelado")
        if mes == "2025-11":
            lin(mes, 1, "Aporte de sócio", "receita", 2_000_000)
    return out


def grupo(l):
    return CATEGORIAS[(l["categoria"], l["tipo"])]


def conta_resultado(l):
    g = grupo(l)
    if g == "nao_operacional":
        return TRANSITORIA
    nome = l["categoria"] or ("Despesas sem categoria" if l["tipo"] == "despesa" else "Receitas sem categoria")
    return GRUPO[g][0], nome


def dre(lancs, mes):
    """Linhas da DRE do mês por grupo, receita e despesa por tipo, e o resultado."""
    linhas, rec, desp = {}, 0, 0
    for l in lancs:
        if l["situacao"] == "Cancelado" or l["data"][:7] != mes:
            continue
        g = grupo(l)
        if g == "nao_operacional":  # fora da DRE e dos totais por tipo
            continue
        rec += l["valor"] if l["tipo"] == "receita" else 0
        desp += l["valor"] if l["tipo"] == "despesa" else 0
        contrib = l["valor"] if l["tipo"] == "receita" else -l["valor"]
        linhas[g] = linhas.get(g, 0) + contrib * GRUPO[g][1]
    resultado = sum(v * GRUPO[g][1] for g, v in linhas.items())
    return {"linhas": linhas, "receita": rec, "despesa": desp, "resultado": resultado}


def partidas(lancs):
    """[(mês, conta, débito, crédito)] com débitos = créditos em cada lançamento."""
    p = []
    for l in lancs:
        if l["situacao"] == "Cancelado":
            continue
        mes, v, conta = l["data"][:7], l["valor"], conta_resultado(l)
        banco = ("1.1.1.01", l["conta"]) if l["conta"] else BANCO_SEM
        if l["tipo"] == "receita":
            p += [(mes, CLIENTES, v, 0), (mes, conta, 0, v)]
        else:
            p += [(mes, conta, v, 0), (mes, FORNECEDORES, 0, v)]
        if l["pagamento"]:
            pm, pago = l["pagamento"][:7], l["pago"] if l["pago"] is not None else v
            dif = pago - v
            if l["tipo"] == "receita":
                p += [(pm, banco, pago, 0), (pm, CLIENTES, 0, v)]
                p += [(pm, JUROS_REC, 0, dif)] if dif > 0 else [(pm, DESC_CON, -dif, 0)] if dif < 0 else []
            else:
                p += [(pm, FORNECEDORES, v, 0), (pm, banco, 0, pago)]
                p += [(pm, JUROS_PAG, dif, 0)] if dif > 0 else [(pm, DESC_OBT, 0, -dif)] if dif < 0 else []
    return p


def balancete(lancs, mes):
    """Contas analíticas: conta -> [saldo anterior, débitos, créditos, saldo final], no sinal da natureza."""
    contas = {}
    inicio_ano = mes[:4] + "-01"
    for m, conta, d, c in partidas(lancs):
        if m > mes:
            continue
        e = contas.setdefault(conta, [0, 0, 0, 0])
        if m == mes:
            e[1] += d
            e[2] += c
        elif not conta[0].startswith(RESULTADO) or m >= inicio_ano:
            e[0] += d - c
        else:  # resultado de anos anteriores: só o saldo em Lucros ou prejuízos acumulados
            lp = contas.setdefault(LUCROS, [0, 0, 0, 0])
            lp[0] += d - c
    for conta, e in contas.items():
        credora = conta[0].startswith(("2", "3.1", "3.3", "3.9"))  # Leitura: natureza de cada grupo
        if credora:
            e[0] = -e[0]
        e[3] = e[0] + (e[2] - e[1] if credora else e[1] - e[2])
    return contas
