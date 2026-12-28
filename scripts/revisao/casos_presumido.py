"""Casos fictícios da demanda R2, gerados por código com semente fixa.

    python3 scripts/revisao/casos_presumido.py      # conta os casos por grupo

`tipo` "presumido" confere os itens 40 a 43; "comparar", os itens 47 a 49. `obs` diz onde a regra
não decide e qual leitura a nossa conta usou. O esperado sai de presumido.py, na hora de comparar.
"""
import random

from presumido import PRESUNCAO, somar_meses

r = random.Random(9249)
casos = []
ATIV = list(PRESUNCAO)
CUSTOS = ["Compra de mercadorias", "Aluguel", "Energia elétrica", "Honorários contábeis"]


def novo(grupo, nome, competencia, atividades, linhas, tipo="presumido", obs=None, **extra):
    if isinstance(atividades, str):
        atividades = [[atividades, 10_000]]
    casos.append({"id": f"{len(casos) + 1:03d}", "grupo": grupo, "nome": nome, "tipo": tipo, "competencia": competencia,
                  "atividades": atividades, "linhas": linhas, "obs": obs, **extra})


def L(mes, natureza, categoria, v):
    return [mes, natureza, categoria, v]


def V(mes, v):
    return L(mes, "venda", "Vendas", v)


def dividir(total, n):
    pesos = [r.randint(60, 140) for _ in range(n)]
    partes = [total * p // sum(pesos) for p in pesos]
    partes[-1] += total - sum(partes)
    return partes


def tri(ano, t, total):
    return [V(f"{ano}-{t * 3 - 2 + i:02d}", v) for i, v in enumerate(dividir(total, 3))]


def ano(a, *totais):
    return [x for t, v in enumerate(totais, 1) for x in tri(a, t, v)]


def mistura(n):
    escolhidas = r.sample(ATIV, n)
    cortes = sorted(r.sample(range(1, 10_000), n - 1))
    return [[k, b - a] for k, a, b in zip(escolhidas, [0] + cortes, cortes + [10_000])]


# 1. Cada atividade e misturas, abaixo e acima do limite, no 1º (só IRPJ sobe) e no 3º trimestre (os dois sobem)
for k in ATIV:
    for total in (r.randint(5_000_000, 20_000_000), r.randint(130_000_000, 400_000_000)):
        for t in (1, 3):
            novo("atividade", f"{k}, trimestre {t} de 2026", f"2026-{t * 3:02d}", k, tri(2026, t, total))
for n in range(2, 8):
    for _ in range(3):
        novo("mistura", f"{n} atividades", "2026-09", mistura(n), tri(2026, 3, r.randint(20_000_000, 400_000_000)))
novo("mistura", "um terço cada", "2026-06", [["servicos", 3333], ["hospitalar", 3333], ["comercio_industria", 3334]], tri(2026, 2, 200_000_001))
novo("mistura", "0,01% de serviços", "2026-06", [["servicos", 1], ["comercio_industria", 9999]], tri(2026, 2, 180_000_037))

# 2. Adicional do IRPJ em volta de R$ 60 mil de base: 32%, 8% e 16%
for k, rec in (("servicos", 18_750_000), ("comercio_industria", 75_000_000), ("transporte_passageiros", 37_500_000)):
    for nome, d in (("exato", 0), ("um centavo abaixo", -1), ("um centavo acima", 1), ("R$ 1 acima", 100), ("R$ 100 acima", 10_000)):
        novo("adicional do IRPJ", f"{k}, {nome}", "2026-09", k, tri(2026, 3, rec + d))

# 3. R$ 1,25 milhão
for k in ("servicos", "comercio_industria", "combustiveis"):
    for t in (1, 2):
        for nome, d in (("exato", 0), ("um centavo acima", 1), ("um centavo abaixo", -1), ("R$ 1 acima", 100), ("R$ 1.234,56 acima", 123_456)):
            novo("R$ 1,25 milhão", f"{k}, trimestre {t}, {nome}", f"2026-{t * 3:02d}", k, tri(2026, t, 125_000_000 + d))

# 4. IRPJ em janeiro, CSLL só em abril; 2025 sem acréscimo
for comp in ("2025-12", "2026-03", "2026-04", "2026-06"):
    novo("começo do acréscimo", comp, comp, "servicos", [V(somar_meses(comp, -i), 90_000_000 + i * 1_111_111) for i in range(3)] + [V("2026-04", 140_000_000)] * (comp == "2026-04"))

# 5. Trimestre pela metade
for comp in ("2026-07", "2026-08", "2026-10", "2026-11", "2026-01", "2026-05"):
    for v in (19_000_000, 80_000_000, 126_000_000):
        meses = [m for m in (somar_meses(comp, -i) for i in range(3)) if (int(m[5:]) - 1) // 3 == (int(comp[5:]) - 1) // 3]
        novo("trimestre pela metade", f"{comp}, {v} por mês", comp, "servicos", [V(m, v) for m in meses] + [V(somar_meses(comp, 1), 7_777_777)])
novo("trimestre pela metade", "sem venda no último mês", "2026-09", "servicos", [V("2026-07", 9_000_000), L("2026-09", "compra", "Aluguel", 100_000)])

# 6. Acerto do 4º trimestre
M = 100_000_000
ACERTOS = [
    ("ano abaixo de R$ 5 milhões: volta tudo", (2 * M, M // 2, M // 2, M)),
    ("ano exatamente em R$ 5 milhões", (2 * M, M, M, M)),
    ("ano um centavo acima", (2 * M, M, M, M + 1)),
    ("excesso parcial", (3 * M, M // 2, 2 * M, M // 4)),
    ("excesso parcial, dois trimestres", (15 * M // 10, 15 * M // 10, 15 * M // 10, 8 * M // 10)),
    ("quatro trimestres iguais no limite", (125_000_000,) * 4),
    ("todos acima: sem acerto", (2 * M, 2 * M, 2 * M, 2 * M)),
    ("acerto maior que o imposto do trimestre", (16 * M // 10, 16 * M // 10, 16 * M // 10, 100_000)),
    ("acerto maior que o imposto, 4º quase zerado", (4 * M, 1_000, 1_000, 1_000)),
    ("só o 4º passa, ano abaixo de R$ 5 milhões", (M // 2, M // 2, M // 2, 2 * M)),
    ("só o 4º passa, ano em R$ 5 milhões", (M, M, M, 2 * M)),
    ("só o 4º passa, ano acima", (12 * M // 10, 12 * M // 10, 12 * M // 10, 2 * M)),
    ("anteriores contaram menos que o ano passou", (14 * M // 10, 12 * M // 10, 12 * M // 10, 2 * M)),
    ("CSLL: abril a dezembro em R$ 3,75 milhões exatos", (M, 2 * M, M, 75_000_000)),
    ("CSLL: abril a dezembro um centavo acima", (M, 2 * M, M, 75_000_001)),
    ("CSLL passa e IRPJ não", (M // 10, 2 * M, 15 * M // 10, M)),
    ("adicional some ao refazer", (126_000_000, M // 10, M // 10, M // 10)),
]
for nome, t in ACERTOS:
    obs = "Item 41: quando os trimestres anteriores contaram menos que o ano passou, o texto não diz o que fazer com o 4º." if t[3] > 125_000_000 else \
          "Item 41 (c): acerto maior que o imposto está em aberto." if "maior que o imposto" in nome else None
    for k in ("servicos", "comercio_industria"):
        novo("acerto do 4º trimestre", f"{nome}, {k}", "2026-12", k, ano(2026, *t), obs=obs)
novo("acerto do 4º trimestre", "mistura com outras receitas", "2026-12", [["servicos", 4000], ["comercio_industria", 6000]],
     ano(2026, 3 * M, M // 2, 2 * M, M // 4) + [L(m, "outras", "Rendimentos de aplicações", 1_234_567) for m in ("2026-02", "2026-08", "2026-12")])
novo("acerto do 4º trimestre", "8% em que o adicional some ao refazer", "2026-12", "comercio_industria", ano(2026, 74 * M // 100, 74 * M // 100, 150_000_000, M // 10))
novo("acerto do 4º trimestre", "ano sem janeiro: não acerta", "2026-12", "servicos", [x for x in ano(2026, 2 * M, M, M, M // 2) if x[0] != "2026-01"], obs="Item 41 (b): empresa aberta no ano.")
novo("acerto do 4º trimestre", "ano sem janeiro e 4º acima do limite", "2026-12", "servicos", [x for x in ano(2026, M, M, M, 2 * M) if x[0] != "2026-01"], obs="Item 41 (b): empresa aberta no ano.")
novo("acerto do 4º trimestre", "novembro: ainda não acerta", "2026-11", "servicos", ano(2026, 2 * M, M, M // 2, M))
novo("acerto do 4º trimestre", "2025 não tem acerto", "2025-12", "servicos", ano(2025, 2 * M, M, M // 2, M))
for i in range(12):
    novo("acerto do 4º trimestre", f"sorteio {i + 1}", "2026-12", mistura(r.randint(1, 3)), ano(2026, *(r.randint(20_000_000, 260_000_000) for _ in range(3)), r.randint(1_000_000, 124_999_999)))

# 7. Outras receitas
for cat in ("Rendimentos de aplicações", "Receitas financeiras", "Juros recebidos", "Outras receitas", "Descontos obtidos"):
    novo("outras receitas", cat, "2026-09", "servicos", tri(2026, 3, 15_000_000) + [L("2026-08", "outras", cat, 4_321_098)])
novo("outras receitas", "levam a base para cima de R$ 60 mil", "2026-09", "comercio_industria", tri(2026, 3, 60_000_000) + [L("2026-08", "outras", "Receitas financeiras", 1_200_001)])
novo("outras receitas", "não contam no limite de R$ 1,25 milhão", "2026-09", "comercio_industria", tri(2026, 3, 125_000_000) + [L("2026-08", "outras", "Receitas financeiras", 50_000_000)])
novo("outras receitas", "só outras receitas no trimestre", "2026-09", "comercio_industria", [L("2026-08", "outras", "Receitas financeiras", 7_000_000)])
novo("outras receitas", "aporte de sócio e empréstimo não são receita", "2026-09", "servicos",
     tri(2026, 3, 15_000_000) + [L("2026-08", "nada_entra", "Aporte de sócio", 9_000_000), L("2026-08", "nada_entra", "Empréstimo recebido", 9_000_000)])
novo("outras receitas", "venda de imobilizado entra inteira", "2026-09", "servicos", tri(2026, 3, 15_000_000) + [L("2026-08", "outras", "Venda de imobilizado", 9_000_000)],
     obs="Item 40, a confirmar: venda de bem entra só pelo ganho. O texto manda somar outras receitas inteiras.")

# 8. Devoluções
D = "Devolução de vendas"
novo("devolução", "no mesmo mês", "2026-09", "servicos", tri(2026, 3, 40_000_000) + [L("2026-08", "devolucao", D, 1_234_567)])
novo("devolução", "traz para R$ 1,25 milhão exato", "2026-09", "servicos", tri(2026, 3, 125_000_100) + [L("2026-09", "devolucao", D, 100)])
novo("devolução", "deixa um centavo acima", "2026-09", "servicos", tri(2026, 3, 125_000_100) + [L("2026-09", "devolucao", D, 99)])
novo("devolução", "maior que a venda do mês, menor que a do trimestre", "2026-09", "comercio_industria",
     [V("2026-07", 30_000_000), V("2026-08", 1_000_000), V("2026-09", 30_000_000), L("2026-08", "devolucao", D, 5_000_000)], obs="A regra não diz: PIS/Cofins do mês em zero, sem passar a sobra adiante.")
novo("devolução", "maior que a venda do trimestre", "2026-09", "servicos", [V("2026-07", 1_000_000), L("2026-08", "devolucao", D, 5_000_000), L("2026-08", "outras", "Receitas financeiras", 500_000)],
     obs="A regra não diz: base presumida em zero, só as outras receitas.")
novo("devolução", "venda cancelada", "2026-09", "servicos", tri(2026, 3, 40_000_000) + [L("2026-08", "devolucao", "Vendas canceladas", 1_234_567)])
novo("devolução", "de compra não abate", "2026-09", "servicos", tri(2026, 3, 40_000_000) + [L("2026-08", "nada_entra", "Devolução de compras", 1_234_567)])
novo("devolução", "lançada direto em Vendas (item 44: hoje não abate)", "2026-09", "servicos", tri(2026, 3, 40_000_000) + [L("2026-08", "nada", "Vendas", 1_234_567)])
novo("devolução", "no ano, muda o acerto", "2026-12", "servicos", ano(2026, 2 * M, M, M, M) + [L("2026-05", "devolucao", D, 5_000_000), L("2026-12", "devolucao", D, 1_111_111)])

# 9. PIS/Cofins do mês
for v in (1, 13, 14, 41, 100, 137, 1_000_000, 1_234_567, 98_765_432):
    novo("PIS/Cofins", f"receita de {v} centavos", "2026-07", "comercio_industria", [V("2026-07", v)])
novo("PIS/Cofins", "combustível fica fora", "2026-08", [["combustiveis", 7000], ["comercio_industria", 3000]], [V("2026-07", 50_000_000), V("2026-08", 33_333_333)])

# 10. 2027: 20% no IRPJ (janeiro) e na CSLL (março), CBS em março
for comp in ("2027-01", "2027-02", "2027-03", "2027-04", "2027-06", "2027-09"):
    primeiro = [m for m in (somar_meses(comp, -i) for i in range(2, -1, -1)) if m[:4] == "2027" and (int(m[5:]) - 1) // 3 == (int(comp[5:]) - 1) // 3]
    for k in ("servicos", "comercio_industria"):
        for total in (125_000_000, 125_000_001, r.randint(130_000_000, 500_000_000)):
            novo("2027", f"{comp}, {k}, receita {total}", comp, k, [V(m, v) for m, v in zip(primeiro, dividir(total, len(primeiro)))] +
                 [L(m, "compra", r.choice(CUSTOS), r.randint(1_000_000, 20_000_000)) for m in primeiro])
novo("2027", "1º trimestre com tudo em março", "2027-03", "servicos", [V("2027-03", 200_000_000), L("2027-01", "compra", "Aluguel", 100)])
novo("2027", "1º trimestre com tudo em janeiro", "2027-03", "servicos", [V("2027-01", 200_000_000), L("2027-03", "compra", "Aluguel", 100)])
novo("2027", "1º trimestre com março negativo", "2027-03", "servicos", [V("2027-01", 200_000_000), L("2027-03", "devolucao", D, 10_000_000)], obs="Devolução maior que a venda do mês: a regra não diz como dividir o excedente.")
for k in range(6):
    novo("2027", f"mistura {k + 1}, 1º trimestre", "2027-03", mistura(3), tri(2027, 1, r.randint(126_000_000, 400_000_000)))
for nome, t in (("volta tudo", (2 * M, M // 2, M // 2, M)), ("parcial", (3 * M, M // 2, 2 * M, M // 4)), ("todos acima", (2 * M,) * 4)):
    novo("2027", f"acerto do ano, {nome}", "2027-12", "servicos", ano(2027, *t), obs="Item 41 (e): não se sabe se o acerto segue igual em 2027.")

# 11. CBS: que compras dão crédito
B = [V("2027-04", 50_000_000)]
for nome, extra in (
    ("sem compras", []), ("mercadoria e aluguel", [L("2027-04", "compra", "Compra de mercadorias", 12_345_678), L("2027-04", "compra", "Aluguel", 1_000_001)]),
    ("salário, pró-labore e FGTS não dão crédito", [L("2027-04", "salario", "Salários", 9_000_000), L("2027-04", "prolabore", "Pró-labore", 3_000_000), L("2027-04", "encargo", "FGTS", 720_000)]),
    ("imposto e juros não dão crédito", [L("2027-04", "icms", "ICMS", 2_000_000), L("2027-04", "nada", "Juros pagos", 500_000), L("2027-04", "nada", "Tarifas bancárias", 50_000)]),
    ("compras maiores que a venda: zero, sem sobra", [L("2027-04", "compra", "Compra de mercadorias", 60_000_000)]),
    ("a sobra não passa para maio", [L("2027-04", "compra", "Compra de mercadorias", 60_000_000), V("2027-05", 10_000_000)]),
    ("devolução de venda abate a receita", [L("2027-04", "devolucao", D, 5_000_000), L("2027-04", "compra", "Compra de mercadorias", 1_000_000)]),
):
    novo("CBS", nome, "2027-05" if "maio" in nome else "2027-04", "comercio_industria", B + extra)
novo("CBS", "combustível não é estimada", "2027-04", "combustiveis", B)
novo("CBS", "combustível em parte da receita", "2027-04", [["combustiveis", 5000], ["comercio_industria", 5000]], B, obs="O texto diz que a CBS 'de quem os revende' não é estimada: lido como a empresa toda.")
novo("CBS", "fevereiro ainda é PIS/Cofins", "2027-02", "comercio_industria", [V("2027-02", 12_345_678), L("2027-02", "compra", "Aluguel", 1_000_000)])

# 12. Item 43: o que já foi lançado
novo("já lançado", "contas separadas", "2026-09", "servicos", tri(2026, 3, 40_000_000) + [L("2026-07", "nada", "IRPJ", 111_111), L("2026-08", "nada", "CSLL", 22_222),
     L("2026-08", "nada", "PIS", 3_333), L("2026-09", "nada", "Cofins", 4_444), L("2026-06", "nada", "IRPJ", 999_999), L("2026-10", "nada", "CSLL", 888_888)])
novo("já lançado", "retenção, parcelamento, multa e juros ficam fora", "2026-09", "servicos", tri(2026, 3, 40_000_000) + [L("2026-07", "nada", "IRPJ e CSLL", 111_111),
     L("2026-08", "nada", "Parcelamento de IRPJ", 22_222), L("2026-08", "nada", "Multa sobre IRPJ", 3_333), L("2026-09", "nada", "Juros sobre Cofins", 4_444), L("2026-09", "nada", "PIS retido na fonte", 5_555)])

# 13. Sorteados
for i in range(40):
    comp = r.choice([f"{a}-{m:02d}" for a in (2025, 2026) for m in range(1, 13) if (a, m) < (2026, 12)])
    linhas = [V(somar_meses(comp, -j), r.randint(10_000, 90_000_000)) for j in range(3)]
    for _ in range(r.randint(0, 3)):
        m = somar_meses(comp, -r.randint(0, 2))
        linhas.append(r.choice([L(m, "outras", "Receitas financeiras", r.randint(1, 3_000_000)), L(m, "compra", r.choice(CUSTOS), r.randint(1, 9_000_000)), L(m, "devolucao", D, r.randint(1, 10_000))]))
    novo("sorteado", f"sorteio {i + 1}", comp, mistura(r.randint(1, 4)), linhas)

# ---------- comparação de regimes ----------
JANELA = [somar_meses("2026-11", -i) for i in range(11, -1, -1)]
INFO = {"anexo": "III", "fator_r": False, "iss_pontos": 300, "rat_pontos": 200, "terceiros_pontos": 580, "salarios_mes_centavos": 2_000_000, "pro_labore_mes_centavos": 800_000}
COM = {"anexo": "I", "fator_r": False, "icms_pontos": 350, "rat_pontos": 200, "terceiros_pontos": 580, "salarios_mes_centavos": 1_500_000, "pro_labore_mes_centavos": 500_000}


def comp(grupo, nome, atividades, media, info, no_simples=True, meses=None, extra=(), linhas=None, obs=None, competencia="2026-11", antes=True, **k):
    if linhas is None:
        base = meses or JANELA
        anteriores = [somar_meses(base[0], -i) for i in range(12, 0, -1)] if antes and meses is None else []
        linhas = [V(m, media * r.randint(85, 115) // 100) for m in anteriores + base]
    novo(grupo, nome, competencia, atividades, linhas + list(extra), tipo="comparar", informado={a: b for a, b in info.items() if b is not None}, no_simples=no_simples, obs=obs, **k)


def folha(meses=JANELA, sal=2_000_000, pl=800_000):
    return [x for m in meses for x in (L(m, "salario", "Salários", sal), L(m, "prolabore", "Pró-labore", pl), L(m, "encargo", "FGTS", sal * 8 // 100), L(m, "encargo", "INSS", sal // 5))]


FORA = dict(no_simples=False)
for media in (1_200_000, 4_000_000, 9_000_000, 20_000_000):
    comp("comparar: tudo informado", f"comércio, média {media}", "comercio_industria", media, COM)
    comp("comparar: tudo informado", f"indústria, média {media}", "comercio_industria", media, COM | {"anexo": "II", "ipi_pontos": 250})
    comp("comparar: tudo informado", f"serviço Anexo III, média {media}", "servicos", media, INFO)
    comp("comparar: tudo informado", f"serviço Anexo IV, média {media}", "servicos", media, INFO | {"anexo": "IV"})
    comp("comparar: tudo informado", f"obra Anexo IV, média {media}", "obra_com_material", media, INFO | {"anexo": "IV"})
    comp("comparar: tudo informado", f"serviço Anexo V, média {media}", "servicos", media, INFO | {"anexo": "V"})
    comp("comparar: tudo informado", f"hospitalar fora do Simples, média {media}", "hospitalar", media, INFO, **FORA)
comp("comparar: tudo informado", "zero informado não é falta", "servicos", 5_000_000, INFO | {"iss_pontos": 0, "rat_pontos": 0, "terceiros_pontos": 0, "salarios_mes_centavos": 0, "pro_labore_mes_centavos": 0})
comp("comparar: tudo informado", "centavos na folha e RAT com FAP", "servicos", 5_000_033, INFO | {"rat_pontos": 137, "salarios_mes_centavos": 1_234_567, "pro_labore_mes_centavos": 765_433})

# folha dos lançamentos, e fator R
for anexo in ("III", "V", "IV"):
    comp("comparar: folha dos lançamentos", f"Anexo {anexo}", "servicos", 6_000_000, INFO | {"anexo": anexo, "salarios_mes_centavos": None, "pro_labore_mes_centavos": None}, extra=folha())
comp("comparar: folha dos lançamentos", "informado vale mais que o lançado", "servicos", 6_000_000, INFO, extra=folha(sal=1_000_000, pl=100_000))
comp("comparar: folha dos lançamentos", "só salários lançados: falta o pró-labore", "servicos", 6_000_000, INFO | {"salarios_mes_centavos": None, "pro_labore_mes_centavos": None},
     extra=[L(m, "salario", "Salários", 2_000_000) for m in JANELA], obs="O item 49 não diz se folha lançada sem pró-labore é falta ou é zero. Lido como falta.")
todos = [somar_meses("2026-11", -i) for i in range(23, -1, -1)]
for anexo, sal in (("V", 2_000_000), ("V", 300_000), ("III", 300_000)):
    comp("comparar: fator R", f"Anexo {anexo}, salário de {sal} por mês, tudo nos lançamentos", "servicos", 6_000_000, INFO | {"anexo": anexo, "fator_r": True, "salarios_mes_centavos": None, "pro_labore_mes_centavos": None}, extra=folha(todos, sal=sal))
comp("comparar: fator R", "folha só informada, nada nos lançamentos", "servicos", 6_000_000, INFO | {"anexo": "V", "fator_r": True, "salarios_mes_centavos": 1_500_000, "pro_labore_mes_centavos": 800_000},
     obs="Nem o item 19 nem o 47 dizem se a folha informada entra no fator R. A nossa conta usa só a lançada.")

# cada dado faltando: nunca pode apontar vencedor
for campo in ("anexo", "iss_pontos", "rat_pontos", "terceiros_pontos", "salarios_mes_centavos", "pro_labore_mes_centavos"):
    for fora in (False, True):
        comp("comparar: falta um dado", f"serviço sem {campo}, {'fora do' if fora else 'no'} Simples", "servicos", 5_000_000, INFO | {campo: None}, no_simples=not fora)
for campo in ("icms_pontos", "rat_pontos", "terceiros_pontos"):
    comp("comparar: falta um dado", f"comércio sem {campo}", "comercio_industria", 5_000_000, COM | {campo: None})
for k in ("transporte_carga", "transporte_passageiros"):
    comp("comparar: falta um dado", f"{k} sem ICMS", k, 5_000_000, INFO | {"iss_pontos": None})
comp("comparar: falta um dado", "indústria sem IPI", "comercio_industria", 5_000_000, COM | {"anexo": "II"})
comp("comparar: falta um dado", "sem atividade", [], 5_000_000, INFO | {"icms_pontos": 350})
comp("comparar: falta um dado", "nada informado", [], 5_000_000, {}, **FORA)
comp("comparar: falta um dado", "Anexo IV sem RAT", "obra_com_material", 5_000_000, INFO | {"anexo": "IV", "rat_pontos": None})
comp("comparar: falta um dado", "mistura sem ICMS", [["servicos", 5000], ["comercio_industria", 5000]], 5_000_000, INFO)

# ISS e ICMS dos lançamentos
imposto = lambda t, cat, meses=JANELA: [L(m, t, cat, 150_000 + 11 * i) for i, m in enumerate(meses)]
comp("comparar: ISS e ICMS lançados", "fora do Simples, ISS em todos os meses", "servicos", 5_000_000, INFO | {"iss_pontos": None}, extra=imposto("iss", "ISS"), **FORA)
comp("comparar: ISS e ICMS lançados", "fora do Simples, ICMS em todos os meses", "comercio_industria", 5_000_000, COM | {"icms_pontos": None}, extra=imposto("icms", "ICMS"), **FORA)
comp("comparar: ISS e ICMS lançados", "fora do Simples, ISS faltando em um mês", "servicos", 5_000_000, INFO | {"iss_pontos": None}, extra=imposto("iss", "ISS", JANELA[1:]), **FORA)
comp("comparar: ISS e ICMS lançados", "no Simples, o lançado não vale", "servicos", 5_000_000, INFO | {"iss_pontos": None}, extra=imposto("iss", "ISS"))
comp("comparar: ISS e ICMS lançados", "o informado vale mais", "servicos", 5_000_000, INFO, extra=imposto("iss", "ISS"), **FORA)

# acima de R$ 3,6 milhões e de R$ 4,8 milhões
fixo = lambda v, n=24: [V(somar_meses("2026-11", -i), v) for i in range(n - 1, -1, -1)]
for nome, v in (("3,6 milhões exatos", 30_000_000), ("um pouco acima de 3,6 milhões", 30_000_100), ("4,5 milhões", 37_500_000), ("4,8 milhões exatos", 40_000_000), ("acima de 4,8 milhões", 40_000_100), ("9 milhões", 75_000_000)):
    comp("comparar: receita alta", f"serviço, {nome}", "servicos", 0, INFO, linhas=fixo(v))
    comp("comparar: receita alta", f"comércio, {nome}", "comercio_industria", 0, COM, linhas=fixo(v))
cresce = [V(somar_meses("2026-11", -i), 20_000_000 + (23 - i) * 900_000) for i in range(23, -1, -1)]
comp("comparar: receita alta", "passa de 3,6 milhões no meio da janela", "comercio_industria", 0, COM, linhas=cresce, obs="Item 47: 'receita de 12 meses' lida como a RBT12 de cada mês, não a soma da janela.")
comp("comparar: receita alta", "Anexo IV acima de 3,6 milhões", "obra_com_material", 0, INFO | {"anexo": "IV"}, linhas=fixo(33_000_000))
comp("comparar: receita alta", "acréscimo da presunção na janela", "servicos", 0, INFO, linhas=[V(m, 60_000_000 if m in ("2026-07", "2026-08", "2026-09") else 18_000_000) for m in todos])

# janela
for n in (1, 3, 5, 6, 9, 11):
    comp("comparar: poucos meses", f"{n} mês(es) de lançamento", "servicos", 5_000_000, INFO, meses=[somar_meses("2026-11", -i) for i in range(n - 1, -1, -1)])
comp("comparar: poucos meses", "dois meses vazios no meio", "servicos", 5_000_000, INFO, meses=[m for m in JANELA if m not in ("2026-04", "2026-05")])
comp("comparar: poucos meses", "mês sem venda, só com aluguel", "servicos", 5_000_000, INFO, meses=[m for m in JANELA if m != "2026-04"], extra=[L("2026-04", "compra", "Aluguel", 300_000)])
comp("comparar: janela", "competência de dezembro usa até novembro", "servicos", 5_000_000, INFO, competencia="2026-12", extra=[V("2026-12", 9_999_999)])
comp("comparar: janela", "termina em agosto", "servicos", 5_000_000, INFO, competencia="2026-08")
comp("comparar: janela", "trimestre cortado com outubro e novembro cheios", "servicos", 0, INFO, linhas=[V(m, 30_000_000 if m in ("2025-10", "2025-11") else 4_000_000) for m in todos])
comp("comparar: janela", "ano fechado de 2025", "servicos", 5_000_000, INFO, competencia="2025-12", linhas=[V(somar_meses("2025-12", -i), 5_000_000 + i * 7_777) for i in range(24)])

# a confirmar
comp("comparar: a confirmar", "duas atividades", [["servicos", 4000], ["comercio_industria", 6000]], 5_000_000, INFO | {"icms_pontos": 350})
comp("comparar: a confirmar", "valor marcado como suposição", "comercio_industria", 1_500_000, COM | {"suposicao": True})
comp("comparar: a confirmar", "comércio no Anexo III", "comercio_industria", 1_500_000, COM | {"anexo": "III"})
comp("comparar: a confirmar", "serviço no Anexo I", "servicos", 1_500_000, INFO | {"anexo": "I"})
comp("comparar: a confirmar", "transporte de cargas no Anexo III", "transporte_carga", 5_000_000, INFO | {"icms_pontos": 350})
comp("comparar: a confirmar", "transporte de cargas no Anexo I", "transporte_carga", 5_000_000, COM, obs="O item 49 não diz com que anexo cargas combina; a lei põe no III, sem o ISS e com o ICMS.")
comp("comparar: a confirmar", "transporte de passageiros no Anexo III", "transporte_passageiros", 5_000_000, INFO | {"icms_pontos": 350}, obs="O item 49 não lista todas as combinações.")
comp("comparar: a confirmar", "revenda de combustíveis", "combustiveis", 10_000_000, COM)
for t in range(400, 1_001, 100):
    comp("comparar: a confirmar", f"perto dos 10%, terceiros {t}", "servicos", 0, INFO | {"terceiros_pontos": t}, linhas=fixo(9_000_000))

# CBS ao lado
comp("comparar: CBS", "com compras, sem devolução", "comercio_industria", 8_000_000, COM, extra=[L(m, "compra", r.choice(CUSTOS), r.randint(1_000_000, 9_500_000)) for m in JANELA])
comp("comparar: CBS", "compras maiores que a venda em um mês", "comercio_industria", 8_000_000, COM, extra=[L("2026-03", "compra", "Compra de mercadorias", 40_000_000)])
comp("comparar: CBS", "com devolução e outras receitas", "servicos", 8_000_000, INFO, extra=[L("2026-05", "devolucao", D, 1_234_567), L("2026-06", "outras", "Receitas financeiras", 765_432)])
comp("comparar: CBS", "folha e impostos não dão crédito", "servicos", 8_000_000, INFO | {"iss_pontos": None}, extra=folha() + imposto("iss", "ISS"), **FORA)

# notas com PIS e Cofins já recolhidos: saem dos dois lados
fim = [V(m, 8_000_000) for m in JANELA]
comp("comparar: monofásico", "metade da venda de novembro provada pela nota", "comercio_industria", 0, COM, linhas=fim, notas=[["2026-11", "revenda", 4_000_000], ["2026-11", "revenda_monofasica", 4_000_000]])
comp("comparar: monofásico", "ISS retido não sai", "servicos", 0, INFO, linhas=fim, notas=[["2026-11", "servico_iss_retido", 8_000_000]],
     obs="Item 47: o ISS retido não sai, porque é custo nos dois regimes.")
for i in range(12):
    k, info = r.choice([("comercio_industria", COM), ("servicos", INFO), ("servicos", INFO | {"anexo": "IV"}), ("servicos", INFO | {"anexo": "V"}), ("obra_com_material", INFO | {"anexo": "IV"})])
    comp("comparar: sorteado", f"sorteio {i + 1}", k, r.randint(800_000, 28_000_000), info | {"rat_pontos": r.randint(50, 600), "terceiros_pontos": r.randint(0, 580), "salarios_mes_centavos": r.randint(0, 9_000_000)})

# janelas de 2027: com o relógio de hoje a tela só olha até novembro de 2026; com HOJE=2028-01-15, valem inteiras
def ate(fim, v, n=24, **pico):
    return [V(m, pico.get("m" + m[5:], v) if m[:4] == fim[:4] else v) for m in (somar_meses(fim, -i) for i in range(n - 1, -1, -1))]


for fim in ("2026-12", "2027-02", "2027-03", "2027-08", "2027-12"):
    custos = [L(somar_meses(fim, -i), "compra", "Compra de mercadorias", 3_000_000 + i * 12_345) for i in range(12)]
    comp("comparar: 2027", f"comércio até {fim}", "comercio_industria", 0, COM, competencia=fim, linhas=ate(fim, 8_000_000), extra=custos)
    comp("comparar: 2027", f"serviço até {fim}", "servicos", 0, INFO, competencia=fim, linhas=ate(fim, 9_000_000), extra=custos)
    comp("comparar: 2027", f"serviço com acerto do ano, até {fim}", "servicos", 0, INFO, competencia=fim, linhas=ate(fim, 18_000_000, m02=70_000_000, m03=70_000_000))

# acrescentados depois de abrir o motor, para medir o tamanho do que a leitura do código mostrou
comp("depois do motor", "informar só o pró-labore, com o mesmo valor já lançado, não devia mudar o fator R", "servicos", 6_000_000,
     INFO | {"anexo": "V", "fator_r": True, "salarios_mes_centavos": None, "pro_labore_mes_centavos": 200_000}, extra=folha(todos, sal=1_200_000, pl=200_000))
comp("depois do motor", "folha lançada em 1 dos 12 meses", "servicos", 6_000_000, INFO | {"salarios_mes_centavos": None, "pro_labore_mes_centavos": None}, extra=folha(["2026-11"]),
     obs="O item 49 não diz se folha em só um mês é falta. A nossa conta usa o que está lançado, como o sistema.")
comp("depois do motor", "salário zero informado e RAT em branco", "servicos", 6_000_000, INFO | {"salarios_mes_centavos": 0, "rat_pontos": None, "terceiros_pontos": None},
     obs="O item 49 lista RAT e terceiros como falta; com salário zero, eles não mudam a conta.")
novo("depois do motor", "acerto do ano com maio sem nenhum lançamento", "2026-12", "servicos", [x for x in ano(2026, 2 * M, M, M, M) if x[0] != "2026-05"],
     obs="Item 41: 'o ano inteiro na base' lido como os 12 meses com lançamento.")

if __name__ == "__main__":
    grupos = {}
    for c in casos:
        grupos[c["grupo"]] = grupos.get(c["grupo"], 0) + 1
    print(len(casos), "casos", grupos)
