"""Gera scripts/revisao/casos.json: entradas e o DAS esperado pela conta de das.py.

    python3 scripts/revisao/casos.py

Cada caso: `lancamentos` = [mês, natureza, categoria, centavos] e `notas` = [mês, tipo, centavos].
`esperado` segue o texto dos itens 19, 32 e 33. `esperado_lei` só aparece quando a nossa leitura da
lei dá outro valor. Tudo fictício e reproduzível (semente fixa).
"""
import json
import random
from pathlib import Path

from das import LIMITES, calcular, somar_meses

r = random.Random(1232006)
PA = "2026-11"
casos = []


def dividir(total, n):
    """n parcelas desiguais, todas positivas, que somam o total ao centavo."""
    pesos = [r.randint(60, 140) for _ in range(n)]
    partes = [max(1, total * p // sum(pesos)) for p in pesos]
    partes[-1] += total - sum(partes)
    return partes


def historico(total, pa=PA, n=12, pular=()):
    meses = [m for m in (somar_meses(pa, -i) for i in range(n, 0, -1)) if m not in pular]
    return [[m, "venda", "Vendas", v] for m, v in zip(meses, dividir(total, len(meses)))]


def caso(grupo, nome, anexo, lancamentos, pa=PA, fator_r=False, notas=None, obs=None, abertura=None, reforma=False):
    c = {"id": f"{len(casos) + 1:03d}", "grupo": grupo, "nome": nome, "anexo": anexo, "fator_r": fator_r, "competencia": pa}
    if reforma:
        c["reforma"] = True
    if abertura:
        c["abertura"] = abertura
    if obs:
        c["obs"] = obs
    c["lancamentos"] = lancamentos
    if notas:
        c["notas"] = notas
    c["esperado"] = calcular(c)
    # sem a data de abertura não dá para saber se um mês vazio é falta de venda: não arriscamos
    lei = calcular(c, "lei") if abertura else c["esperado"]
    if lei != c["esperado"]:
        c["esperado_lei"] = lei
    casos.append(c)


def venda(v, mes=PA, cat="Vendas"):
    return [mes, "venda", cat, v]


def qualquer(a=100_000, b=40_000_000):
    return r.randint(a, b)


# 1. Todos os anexos e faixas, no limite exato, um centavo acima e no meio
for anexo in "I II III IV V".split():
    ini = 0
    for i, lim in enumerate(LIMITES):
        meio = r.randint(ini + 1_000, lim - 1)
        for nome, rbt in (("no meio", meio), ("no limite", lim), ("um centavo acima", lim + 1)):
            caso("faixas", f"Anexo {anexo}, {nome} da faixa {i + 1}", anexo, historico(rbt) + [venda(qualquer())])
        ini = lim
    for rbt in (550_000_000, 600_000_001):
        caso("acima do teto", f"Anexo {anexo}, RBT12 de {rbt} centavos", anexo, historico(rbt) + [venda(qualquer())],
             obs="Item 19: acima de R$ 4,8 milhões, com o ano em curso também acima, não há estimativa e o sistema recusa dizendo o limite; com o ano dentro do limite, vale a última faixa (Res. CGSN 140, art. 22, § 5º; V8).")

# 2. Fator R em volta de 28%
for anexo in ("V", "III"):
    for rbt in (24_000_000, 48_000_000, 123_456_800, 360_000_000):
        alvo = rbt * 28 // 100
        for nome, folha in (("um centavo abaixo de", alvo - 1), ("exatos", alvo), ("um centavo acima de", alvo + 1)):
            linhas = historico(rbt)
            linhas += [[l[0], "folha", "Salários", v] for l, v in zip(linhas, dividir(folha, 12))]
            caso("fator R", f"Anexo {anexo}, {nome} 28%, RBT12 {rbt}", anexo, linhas + [venda(qualquer())], fator_r=True)
linhas = historico(48_000_000)
caso("fator R", "sem folha nenhuma", "V", linhas + [venda(3_000_000)], fator_r=True)
meses = [l[0] for l in linhas]
nomes = ["Salários", "Pró-labore", "INSS", "FGTS", "Férias", "13º salário", "Encargos sociais", "Encargos"]
for fora in (None, "Multa do FGTS", "Encargos financeiros"):
    folha = [[meses[i], "folha", n, 1_680_000] for i, n in enumerate(nomes)]  # 28% exatos com os oito
    if fora:
        folha[-1] = [meses[-1], "nao_conta", fora, 1_680_000]
    caso("fator R", f"folha em oito categorias{', uma delas ' + fora if fora else ''}", "V", linhas + folha + [venda(3_000_000)], fator_r=True)
for n in (1, 5, 11):
    linhas = historico(4_000_000 * n, n=n)
    base = [[l[0], "folha", "Salários", 1_120_000] for l in linhas]
    caso("fator R", f"empresa nova, {n} mes(es), folha de 28% exatos", "V", linhas + base + [venda(4_321_098)], fator_r=True, abertura=linhas[0][0])
    base = [[l[0], "folha", "Salários", 1_000_000] for l in linhas]
    caso("fator R", f"empresa nova, {n} mes(es), folha de 25%", "V", linhas + base + [venda(4_321_098)], fator_r=True, abertura=linhas[0][0])
caso("fator R", "primeiro mês, folha de 30% do próprio mês", "V", [venda(2_000_000), [PA, "folha", "Salários", 600_000]], fator_r=True, abertura=PA)
caso("fator R", "só folha antes da primeira receita", "V", [["2026-10", "folha", "Salários", 600_000], venda(2_000_000)], fator_r=True, abertura="2026-10",
     obs="Folha sem receita na janela: Res. CGSN 140, art. 26, dá r = 0,28.")

# 3. Empresa nova e meses vazios
for n in range(1, 12):
    linhas = historico(r.randint(1_000_000, 30_000_000) * n + r.randint(0, n), n=n)
    caso("empresa nova", f"{n} mes(es) com receita antes", r.choice(["I", "III", "IV"]), linhas + [venda(qualquer())], abertura=linhas[0][0])
caso("empresa nova", "primeiro mês de atividade", "I", [venda(2_345_678)], abertura=PA, obs="O item 19 não fala do primeiro mês; pela lei, receita do mês x 12.")
caso("empresa nova", "primeiro mês, já na 3ª faixa", "I", [venda(5_000_033)], abertura=PA, obs="O item 19 não fala do primeiro mês; pela lei, receita do mês x 12.")
caso("empresa nova", "aberta há 6 meses, 2 sem receita", "I", historico(20_000_000, n=6, pular=("2026-07", "2026-08")) + [venda(3_000_000)], abertura="2026-05")
for vazios in (("2026-02",), ("2026-01", "2026-02", "2026-03"), tuple(somar_meses(PA, -i) for i in range(2, 13))):
    caso("mês vazio", f"empresa antiga com {len(vazios)} mes(es) sem receita na janela", "I",
         [venda(9_000_000, "2025-06")] + historico(17_000_000 if len(vazios) < 11 else 3_000_000, pular=vazios) + [venda(3_000_000)], abertura="2025-06")

# 4. Mês sem receita
caso("mês sem receita", "sem venda no mês, com histórico", "I", historico(50_000_000) + [[PA, "nao_conta", "Aluguel", 100_000]])

# 5. Devolução
h = historico(36_000_100)
caso("devolução", "devolução no mês", "I", h + [venda(4_000_000), [PA, "devolucao", "Devolução de vendas", 512_345]])
caso("devolução", "venda cancelada no mês", "I", h + [venda(4_000_000), [PA, "devolucao", "Vendas canceladas", 512_345]])
caso("devolução", "devolução passada traz o RBT12 para o limite da 2ª faixa", "I", h + [["2026-05", "devolucao", "Devolução de vendas", 100], venda(4_000_000)])
caso("devolução", "devolução passada deixa o RBT12 um centavo acima do limite", "I", h + [["2026-05", "devolucao", "Devolução de vendas", 99], venda(4_000_000)])
caso("devolução", "devolução de compra não abate", "I", h + [venda(4_000_000), [PA, "nao_conta", "Devolução de compras", 512_345]])
caso("devolução", "devolução maior que a venda do mês", "I", h + [venda(1_000_000), [PA, "devolucao", "Devolução de vendas", 1_500_000]],
     obs="A regra não diz o que fazer com a sobra; aqui o mês fica em zero.")
caso("devolução", "mês seguinte ao da devolução maior que a venda", "I",
     [l for l in h if l[0] != "2026-10"] + [venda(1_000_000, "2026-10"), ["2026-10", "devolucao", "Devolução de vendas", 1_500_000], venda(3_000_000)],
     obs="Pela Res. CGSN 140, art. 17, a sobra de R$ 5.000,00 abateria a base deste mês. O item 19 não fala.")
caso("devolução", "devolução lançada direto em Vendas (item 44: hoje não abate)", "I", h + [venda(4_000_000), [PA, "nao_conta", "Vendas", 512_345]])

# 6. O que não é receita bruta
caso("fora da receita", "venda de imobilizado, rendimento e aporte não entram", "I",
     h + [venda(4_000_000), [PA, "nao_receita", "Venda de imobilizado", 9_000_000], [PA, "nao_receita", "Rendimentos de aplicações", 123_456],
          ["2026-06", "nao_receita", "Venda de imobilizado", 9_000_000], ["2026-06", "nao_receita", "Aporte de sócio", 5_000_000]])

# 7. Competências de 2027 e receita que cresce mês a mês
for pa in ("2026-12", "2027-01", "2027-02", "2027-03"):
    linhas = [venda(1_000_000 + 370_000 * i, somar_meses(pa, i - 13)) for i in range(13)]
    caso("2027", f"receita crescente, competência {pa}", "I", linhas + [venda(6_000_000, pa)], pa=pa, abertura="2020-01")

# 8. Sorteados
for k in range(120):
    anexo = r.choice(["I", "II", "III", "IV", "V"])
    n = r.choice([12] * 6 + list(range(1, 12)))
    linhas = historico(int(10 ** r.uniform(5.5, 8.6)) * n // 12 + 12, n=n)
    sujeito = anexo in ("III", "V") and r.random() < 0.6
    if sujeito:
        total = sum(l[3] for l in linhas)
        linhas += [[l[0], "folha", r.choice(nomes), v] for l, v in zip(list(linhas), dividir(total * r.randint(20, 36) // 100 + 12, n))]
    m = r.choice([l[0] for l in linhas])
    if r.random() < 0.4:
        linhas.append([m, "devolucao", "Devolução de vendas", r.randint(1, sum(l[3] for l in linhas if l[0] == m and l[1] == "venda") // 2 + 1)])
    caso("sorteado", f"sorteio {k + 1}", anexo, linhas + [venda(qualquer())], fator_r=sujeito, abertura=linhas[0][0] if n < 12 else None)

# 9. Receitas separadas por nota (a receita lançada no mês é igual à soma das notas)
MEIOS = [9_000_000, 27_000_000, 54_000_000, 120_000_000, 270_000_000, 420_000_000]


def separado(nome, anexo, notas, rbt, pa=PA, extra=(), fator_r=False, obs=None):
    total = sum(-v if t.startswith("devolucao:") else v for _, t, v in notas)
    caso("receitas separadas", nome, anexo, historico(rbt, pa) + list(extra) + [venda(total, pa)], pa=pa, notas=notas, fator_r=fator_r, obs=obs)


def nota(tipo, pa=PA):
    return [pa, tipo, r.randint(200_000, 5_000_000)]


for i, rbt in enumerate(MEIOS):
    f = f"faixa {i + 1}"
    separado(f"comércio: comum, ST, monofásico e os dois juntos, {f}", "I",
             [nota("revenda"), nota("revenda_st"), nota("revenda_monofasica"), nota("revenda_st_monofasica")], rbt)
    separado(f"indústria: produção, revenda com ST e exportação, {f}", "II",
             [nota("producao"), nota("revenda_st"), nota("exportacao_producao")], rbt)
    separado(f"comércio com serviço e ISS retido, {f}", "I", [nota("revenda"), nota("servico"), nota("servico_iss_retido")], rbt)
    for anexo in ("III", "IV", "V"):
        separado(f"serviço do Anexo {anexo} com ISS retido, {f}", anexo, [nota("servico"), nota("servico_iss_retido")], rbt)
separado("exportação de revenda", "I", [nota("revenda"), nota("exportacao_revenda")], 90_000_000)
separado("bebida fria com CST 06 sai; arroz com CST 06 não sai", "I", [nota("bebida_fria_cst06"), nota("cesta_basica_cst06")], 90_000_000)
separado("produto do monofásico com CST comum fica a conferir", "I", [nota("revenda"), nota("monofasico_cst_comum")], 90_000_000)
separado("só produção própria e revenda comum: nada sai", "II", [nota("producao"), nota("revenda")], 90_000_000)
separado("devolução de venda comum em nota", "I", [[PA, "revenda", 3_000_000], [PA, "revenda_st", 2_000_000], [PA, "devolucao:revenda", 700_001]], 90_000_000)
separado("devolução de venda com ST em nota", "I", [[PA, "revenda", 3_000_000], [PA, "revenda_st", 2_000_000], [PA, "devolucao:revenda_st", 700_001]], 90_000_000)
# ISS em volta do limite de 5%: Anexo III muda acima de 14,92537%; Anexo IV, acima de 12,5%
for anexo, rbts in (("III", (206_811_600, 206_840_000)), ("IV", (193_452_631, 193_452_632))):
    for rbt in rbts:
        separado(f"Anexo {anexo}, ISS perto de 5%, RBT12 {rbt}", anexo, [nota("servico"), nota("servico_iss_retido")], rbt)
linhas = historico(48_000_000)
separado("Anexo V com fator R de 30%, ISS retido", "V", [nota("servico"), nota("servico_iss_retido")], 48_000_000,
         extra=[[somar_meses(PA, -i), "folha", "Salários", 1_200_000] for i in range(1, 13)], fator_r=True)
for pa in ("2026-12", "2027-01", "2027-02", "2027-03"):
    separado(f"monofásico e ST em {pa}", "I", [nota("revenda", pa), nota("revenda_monofasica", pa), nota("revenda_st", pa)], 90_000_000, pa=pa,
             obs="PIS e Cofins só saem até fevereiro de 2027 (item 33).")

# 10. Acrescentados depois da primeira comparação, antes de abrir o código do motor
for anexo, folha in (("V", 27_994_000), ("V", 27_995_000), ("V", 27_999_900)):
    linhas = historico(100_000_000)
    linhas += [[l[0], "folha", "Salários", v] for l, v in zip(list(linhas), dividir(folha, 12))]
    caso("fator R", f"folha de {folha / 1_000_000:.4f}% da receita", anexo, linhas + [venda(3_000_000)], fator_r=True,
         obs="O manual do PGDAS-D corta o fator em duas casas: 0,2799 vira 0,27.")
for cat in ("Venda cancelada", "Cancelamento de vendas", "Devoluções"):
    caso("devolução", f"categoria '{cat}'", "I", h + [venda(4_000_000), [PA, "devolucao", cat, 512_345]],
         obs="O item 19 cita só 'devolução' e 'venda cancelada'." if cat.startswith("Cancel") else None)


def misto(nome, notas, lancado, devolucao=0, obs=None):
    extra = [[PA, "devolucao", "Devolução de vendas", devolucao]] if devolucao else []
    caso("notas e lançamentos diferentes", nome, "I", historico(90_000_000) + [venda(lancado)] + extra, notas=notas, obs=obs)


misto("receita lançada maior que as notas", [[PA, "revenda_st", 3_000_000]], 5_000_000)
misto("notas maiores que a receita lançada", [[PA, "revenda_st", 3_000_000], [PA, "revenda", 2_000_000]], 3_500_000)
misto("lançado maior que as notas, com devolução só no lançamento", [[PA, "revenda_st", 3_000_000]], 5_000_000, 500_000)
misto("notas iguais ao lançado, com devolução só no lançamento", [[PA, "revenda_st", 3_000_000], [PA, "revenda", 2_000_000]], 5_000_000, 500_000,
      obs="O item 32 dá para ler de duas formas: abate (base = lançado) ou não abate (base = notas). Aqui, não abate.")
misto("CST de ICMS 60, CST 05 e fim específico de exportação", [[PA, "revenda_cst60", 1_000_000], [PA, "revenda_cst05", 1_500_000], [PA, "fim_exportacao", 2_000_000]], 4_500_000)
misto("ISS retido em nota no padrão ABRASF", [[PA, "servico_iss_retido_abrasf", 2_500_000], [PA, "revenda", 1_000_000]], 3_500_000)

# 11. Janela de 2027 (Res. CGSN 190/2026) e mês vazio em empresa antiga, acrescentados com a correção do motor (M1)
vendas = [2_000_000, 10_000_000, 3_000_000, 4_111_111, 0, 5_000_000, 6_000_000, 7_000_000, 8_000_000, 9_000_000, 1_234_567, 2_000_000, 3_333_333, 4_000_000]
for anexo, sujeito in (("I", False), ("V", True)):
    for n in (1, 2, 3, 4, 5, 13, 14):
        pa = somar_meses("2026-12", n)
        linhas = [venda(v, somar_meses("2027-01", i)) for i, v in enumerate(vendas[:n]) if v]
        linhas += [[somar_meses("2027-01", i), "folha", "Salários", 1_111_111] for i in range(n)] if sujeito else []
        caso("2027, empresa nova", f"Anexo {anexo}, aberta em janeiro de 2027, {n}º mês", anexo, linhas, pa=pa, fator_r=sujeito, abertura="2027-01")
for pa in ("2026-12", "2027-01", "2027-02"):
    linhas = [venda(4_000_000 if i < 12 else 9_000_000, somar_meses("2025-12", i)) for i in range(13)]
    linhas += [[l[0], "folha", "Salários", 1_120_000] for l in linhas]
    caso("2027", f"dezembro de 2026 maior que os outros meses, fator R, competência {pa}", "V", [l for l in linhas if l[0] != pa] + [venda(5_000_000, pa)], pa=pa, fator_r=True)
for pa in (PA, "2027-03"):
    velha = [venda(1_000_000, "2024-05")]
    caso("mês vazio", f"empresa antiga, 8 meses de R$ 100 mil e 4 vazios, competência {pa}", "I",
         velha + [venda(10_000_000, somar_meses(pa, -i)) for i in range(1, 9)] + [venda(10_000_000, pa)], pa=pa)
    caso("mês vazio", f"empresa antiga, 12 meses vazios, fator R sem folha, competência {pa}", "V", velha + [venda(2_000_000, pa)], pa=pa, fator_r=True)

# V7 (29/12/2026): 6ª faixa de 2027 e 2028 com a nominal 0,1 ponto menor (Res. CGSN 196/2026, lida no DOU)
for pa in ("2026-12", "2027-01", "2028-12", "2029-01"):
    for anexo in ("I", "III"):
        caso("6ª faixa 2027", f"Anexo {anexo}, R$ 350 mil por mês, competência {pa}", anexo,
             [venda(35_000_000, somar_meses(pa, -i)) for i in range(0, 14)], pa=pa, abertura="2020-01")


# V8 (30/12/2026): divergências da V7 corrigidas, a partir do texto lido (Res. CGSN 140/2018)
# RBT12 acima de R$ 4,8 milhões com o ano em curso dentro do limite: última faixa (art. 22, § 5º)
for pa in ("2026-01", "2026-03", "2026-12", "2027-03"):
    for anexo in ("I", "III"):
        caso("acima do teto, ano dentro", f"Anexo {anexo}, RBT12 de R$ 5,4 milhões, competência {pa}", anexo,
             [venda(45_000_000, somar_meses(pa, -i)) for i in range(0, 14)], pa=pa, abertura="2020-01",
             obs="2026-12: o ano passa de R$ 4,8 milhões e o sistema recusa. Nos outros, última faixa.")
# devolução maior que a venda: o saldo abate os meses seguintes (art. 17, II)
for anexo in ("I", "III"):
    base = [venda(8_000_000, somar_meses(PA, -i)) for i in range(1, 13)]
    caso("saldo de devolução", f"Anexo {anexo}, outubro com R$ 30 mil de devolução e R$ 10 mil de venda", anexo,
         [l for l in base if l[0] != "2026-10"] + [venda(1_000_000, "2026-10"), ["2026-10", "devolucao", "Devolução de vendas", 3_000_000], venda(10_000_000)])
    caso("saldo de devolução", f"Anexo {anexo}, saldo de agosto que se arrasta até novembro", anexo,
         [l for l in base if l[0] not in ("2026-08", "2026-09", "2026-10")] + [["2026-08", "devolucao", "Devolução de vendas", 5_000_000],
          venda(2_000_000, "2026-09"), venda(1_000_000, "2026-10"), venda(10_000_000)])
    caso("saldo de devolução", f"Anexo {anexo}, saldo maior que a venda do mês", anexo,
         [l for l in base if l[0] != "2026-10"] + [venda(1_000_000, "2026-10"), ["2026-10", "devolucao", "Devolução de vendas", 9_000_000], venda(3_000_000)])
# devolução em 2027 com venda em 2026 (art. 144-C, § 2º): a conta não muda e o sistema pede a decisão
for anexo in ("I", "III"):
    linhas = [venda(8_000_000, somar_meses("2027-03", -i)) for i in range(1, 14)] + [venda(10_000_000, "2027-03"), ["2027-03", "devolucao", "Devolução de vendas", 500_000]]
    caso("devolução 2027 de venda 2026", f"Anexo {anexo}, devolução de R$ 5 mil em 03/2027", anexo, linhas, pa="2027-03", abertura="2020-01")
    casos[-1]["aviso"] = "Olhe aqui"


# V9 (31/12/2026): fatia de CBS + IBS no DAS de 2027 (item 22), pela partilha da Res. CGSN 196/2026 lida
# célula por célula. 6ª faixa sem IBS e com CBS menor; ISS no teto de 5% na 5ª faixa dos Anexos III e IV.
for anexo, rbts in (("I", (600_000, 4_200_000)), ("II", (1_000_000, 4_200_000)), ("III", (300_000, 1_000_000, 3_000_000, 4_200_000)),
                    ("IV", (200_000, 1_900_000, 2_000_000, 4_200_000)), ("V", (500_000, 1_200_000, 4_200_000))):
    for rbt in rbts:
        pa = "2026-12" if rbt == 1_000_000 else "2027-03"
        mes = rbt * 100 // 12
        rotulo = f"{mes * 12 // 100:,}".replace(",", ".") + f",{mes * 12 % 100:02d}"
        caso("partilha 2027", f"Anexo {anexo}, RBT12 de R$ {rotulo}, competência {pa}", anexo,
             [venda(mes, somar_meses(pa, -i)) for i in range(0, 14)], pa=pa, abertura="2020-01", reforma=True,
             obs="Simulação de 2027 com 100% das vendas a empresas: o DAS de 12 meses e a parte de CBS + IBS dentro dele.")


def escrever(caminho):
    def linha(c):
        partes = [f'  {json.dumps(k)}: {json.dumps(v, ensure_ascii=False)}' for k, v in c.items()]
        return " {\n" + ",\n".join(partes) + "\n }"
    Path(caminho).write_text("[\n" + ",\n".join(map(linha, casos)) + "\n]\n", encoding="utf-8")


if __name__ == "__main__":
    escrever(Path(__file__).with_name("casos.json"))
    grupos = {}
    for c in casos:
        grupos[c["grupo"]] = grupos.get(c["grupo"], 0) + 1
    print(len(casos), "casos", grupos)
