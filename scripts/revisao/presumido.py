"""Lucro Presumido, INSS da empresa e comparação de regimes, só pelo texto da regra (demanda R2).

Fontes: itens 40 a 43 e 47 a 50 de docs/piloto/regras-para-validar.md. O DAS vem de das.py (itens 19 e 32).
Centavos inteiros e Fraction; nada de float. Escrito sem abrir o motor. "Leitura" marca escolha nossa
onde o texto não decide. Arredondamento (item 40-B, L4): cada valor em R$ que a conta mostra numa linha
vai ao centavo (meio para cima) antes de entrar na linha seguinte: a receita de cada atividade (a última
leva a sobra), o excedente de cada atividade, a base de cada faixa de presunção, o imposto, o adicional,
o débito e o crédito da CBS. Antes da L4 a conta arredondava só o imposto pronto; a regra não decide.

Um caso: `ultimo` = último mês terminado, `competencia`, `atividades` = [[chave, pontos]], `linhas` = [[mês, natureza, categoria, centavos]].
Naturezas: venda, devolucao, outras, compra (custo ou despesa com crédito), salario, prolabore, encargo,
iss, icms, nada (não entra em conta nenhuma).
"""
from fractions import Fraction as F

import das
from das import arredondar, pct, somar_meses

LIMITE_TRI = 125_000_000
LIMITE_ANO = 500_000_000
LIMITE_CSLL_2026 = 375_000_000  # só abril a dezembro
ISENTO_ADICIONAL = 6_000_000    # R$ 20 mil por mês; o trimestre cortado usa o limite inteiro
FIM_PIS_COFINS = "2027-02"
CBS = pct("10.4")
PRESUNCAO = {  # chave: (IRPJ, CSLL, imposto próprio)
    "comercio_industria": ("8", "12", "icms"),
    "transporte_carga": ("8", "12", "icms"),
    "transporte_passageiros": ("16", "12", "icms"),
    "combustiveis": ("1.6", "12", "icms"),
    "hospitalar": ("8", "12", "iss"),
    "servicos": ("32", "32", "iss"),
    "obra_com_material": ("8", "12", "iss"),
}


def soma(c, mes, *naturezas):
    return sum(l[3] for l in c["linhas"] if l[0] == mes and l[1] in naturezas)


def receita(c, mes):
    return soma(c, mes, "venda") - soma(c, mes, "devolucao")


def tem_lancamento(c, mes):
    return any(l[0] == mes for l in c["linhas"])


def meses_do_tri(mes):
    a, m = map(int, mes.split("-"))
    ini = (m - 1) // 3 * 3 + 1
    return [f"{a}-{k:02d}" for k in range(ini, m + 1)]


def acrescimo(tributo, mes):
    if tributo == "irpj":
        return F(0) if mes < "2026-01" else F(10, 100) if mes < "2027-01" else F(20, 100)
    return F(0) if mes < "2026-04" else F(10, 100) if mes < "2027-03" else F(20, 100)


def repartir(total, atividades):
    """Item 40-B: a parte de cada atividade ao centavo; a última leva a sobra, e a soma fecha."""
    partes, resta = [], total
    for _, p in atividades:
        v = min(arredondar(F(total * p, 10_000)), resta)
        partes.append(v)
        resta -= v
    if partes:
        partes[-1] += resta
    return partes


def excedente(c, meses):
    """Receita que passa de R$ 1,25 milhão no trimestre. Trimestre cortado usa o limite inteiro."""
    return max(0, sum(receita(c, m) for m in meses) - LIMITE_TRI)


def imposto_tri(c, tributo, meses, exc):
    """O tributo do trimestre com o excedente `exc`, em centavos (item 40-B)."""
    rec = max(0, sum(receita(c, m) for m in meses))
    outras = sum(soma(c, m, "outras") for m in meses)
    i = 0 if tributo == "irpj" else 1
    # o excedente se divide pela receita dos meses (só muda algo na CSLL do 1º trimestre de 2027)
    pesos = {m: max(0, receita(c, m)) for m in meses}
    acrescimos = sorted({acrescimo(tributo, m) for m in meses})
    maior, menor = acrescimos[-1], acrescimos[0]
    rec_maior = sum(v for m, v in pesos.items() if acrescimo(tributo, m) == maior)
    base = outras
    for r_ativ, e_ativ, (k, _) in zip(repartir(rec, c["atividades"]), repartir(int(exc), c["atividades"]), c["atividades"]):
        e_ativ = min(e_ativ, r_ativ)
        pr = pct(PRESUNCAO[k][i])
        # a parte do excedente com o acréscimo maior, na proporção da receita dos meses em que ele já vale
        e_maior = arredondar(F(e_ativ * rec_maior, rec)) if rec else 0
        base += arredondar((r_ativ - e_ativ) * pr) + arredondar((e_ativ - e_maior) * pr * (1 + menor)) + arredondar(e_maior * pr * (1 + maior))
    imposto = arredondar(base * pct("15" if tributo == "irpj" else "9"))
    adicional = arredondar(max(0, base - ISENTO_ADICIONAL) * pct("10")) if tributo == "irpj" else 0
    return base, imposto, adicional


def tributo_do_tri(c, tributo, ate):
    """Com dezembro e o ano inteiro na base, o ano acerta: o excedente do ano é o que passa do limite anual.
    Leitura: o 4º trimestre só conta o que falta para chegar ao excedente do ano; se os trimestres
    anteriores já contaram mais que isso, são refeitos na proporção e a diferença sai do 4º."""
    meses = meses_do_tri(ate)
    exc, acerto = F(excedente(c, meses)), F(0)
    ano, m = ate.split("-")
    todos = [f"{ano}-{k:02d}" for k in range(1, 13)]
    # "só entra com dezembro e o ano inteiro na base": com dezembro em curso, o ano ainda não está inteiro.
    # Leitura (L4, item 41-A): o ano está na base quando há lançamento desde o começo do período que conta
    # (janeiro; abril na CSLL de 2026). Mês vazio depois disso é mês sem venda, não falta de dado.
    curto = tributo == "csll" and ano == "2026"
    contam = todos[3:] if curto else todos
    if m == "12" and ano >= "2026" and ate <= c["ultimo"] and any(l[0] <= contam[0] for l in c["linhas"]):
        do_ano = max(0, sum(receita(c, x) for x in contam) - (LIMITE_CSLL_2026 if curto else LIMITE_ANO))
        tris = [contam[i:i + 3] for i in range(0, len(contam) - 3, 3)]
        antes = sum(excedente(c, t) for t in tris)
        exc = F(max(0, do_ano - antes))
        if antes > do_ano:
            for t in tris:
                e = excedente(c, t)
                # o excedente refeito de cada trimestre é um valor em R$ da conta: vai ao centavo
                acerto += sum(imposto_tri(c, tributo, t, e)[1:]) - sum(imposto_tri(c, tributo, t, arredondar(F(e * do_ano, antes)))[1:])
    base, imposto, adicional = imposto_tri(c, tributo, meses, exc)
    # item 41 (c): acerto maior que o imposto está em aberto. Leitura: o trimestre fica em zero, nunca negativo,
    # e o ajuste mostrado é só o que coube no imposto (L4).
    ajuste = min(acerto, imposto + adicional)
    return {"base_centavos": base, "imposto_centavos": imposto, "adicional_centavos": adicional,
            "ajuste_centavos": ajuste, "total_centavos": imposto + adicional - ajuste}


def pis_cofins_ou_cbs(c, mes, forcar_cbs=False):
    """(nome, centavos ou None). Mês com devolução maior que a venda fica em zero (leitura)."""
    combustivel = sum(p for k, p in c["atividades"] if k == "combustiveis")
    ja_recolhida = sum(v for m, t, v in c.get("notas", []) if m == mes and "monofasica" in t)
    rec = max(0, receita(c, mes) - ja_recolhida)
    if mes <= FIM_PIS_COFINS and not forcar_cbs:
        fora = sum(v for v, (k, _) in zip(repartir(rec, c["atividades"]), c["atividades"]) if k == "combustiveis") if combustivel else 0
        return "PIS/Cofins", arredondar((rec - fora) * pct("3.65"))
    if combustivel:
        return "CBS", None
    # item 40-B: débito e crédito são linhas da conta, cada um ao centavo
    return "CBS", max(0, arredondar(max(0, receita(c, mes)) * CBS) - arredondar(soma(c, mes, "compra") * CBS))


def presumido(c):
    ate = c["competencia"]
    meses = meses_do_tri(ate)
    irpj, csll = (tributo_do_tri(c, t, ate) for t in ("irpj", "csll"))
    por_mes = [[m, receita(c, m), *pis_cofins_ou_cbs(c, m)] for m in meses]
    # Leitura (L4): devolução maior que a venda mostra a receita em zero, como a base; o imposto é o mesmo
    for x in por_mes:
        x[1] = max(0, x[1])
    return {"receita_centavos": max(0, sum(receita(c, m) for m in meses)), "outras_receitas_centavos": sum(soma(c, m, "outras") for m in meses),
            "irpj": irpj, "csll": csll, "meses": por_mes,
            "total_centavos": irpj["total_centavos"] + csll["total_centavos"] + sum(x[3] or 0 for x in por_mes)}


FORA_DO_LANCADO = ("reten", "retid", "parcelamento", "multa", "juros")


def lancado(c):
    """Item 43: impostos já lançados no mesmo período, pelo nome da conta."""
    r = {"irpj_csll_centavos": 0, "pis_cofins_cbs_centavos": 0}
    for mes, _, cat, v in c["linhas"]:
        nome = cat.lower()
        if mes not in meses_do_tri(c["competencia"]) or any(x in nome for x in FORA_DO_LANCADO):
            continue
        if "irpj" in nome or "csll" in nome:
            r["irpj_csll_centavos"] += v
        elif any(x in nome for x in ("pis", "cofins", "cbs")):
            r["pis_cofins_cbs_centavos"] += v
    return r


# ---------- comparação de regimes (itens 47 a 49) ----------

def pontos(n):
    return F(n, 10_000)


COMBINA = {"I": ("comercio_industria",), "II": ("comercio_industria",), "III": ("servicos", "hospitalar", "transporte_passageiros"),
           "IV": ("servicos", "obra_com_material"), "V": ("servicos", "hospitalar")}


def comparar(c):
    """`informado` como na API; `no_simples` = regime do cadastro."""
    i = {k: None for k in ("anexo", "iss_pontos", "icms_pontos", "ipi_pontos", "rat_pontos", "terceiros_pontos", "salarios_mes_centavos",
                           "pro_labore_mes_centavos")} | {"fator_r": False, "suposicao": False} | c.get("informado", {})
    ate = min(c["competencia"], c["ultimo"])
    # Leitura (L4): a janela vai do primeiro mês com lançamento (ou 12 meses antes) ao último com lançamento,
    # sem pular mês vazio no meio: mês vazio é mês sem movimento, e o INSS informado se paga nele também
    com_dado = [m for m in (somar_meses(ate, -k) for k in range(11, -1, -1)) if tem_lancamento(c, m)]
    meses = []
    if com_dado:
        m = max(somar_meses(com_dado[-1], -11), min(l[0] for l in c["linhas"]))
        while m <= com_dado[-1]:
            meses.append(m)
            m = somar_meses(m, 1)
    rec = {m: receita(c, m) for m in meses}
    ativ, anexo = c["atividades"], i["anexo"]
    parte = {t: sum(pontos(p) for k, p in ativ if PRESUNCAO[k][2] == t) for t in ("iss", "icms")}

    # folha: o informado prevalece; senão, os lançamentos sem FGTS, INSS e encargos
    def folha(campo, natureza):
        if i[campo] is not None:
            return i[campo] * len(meses)
        v = sum(soma(c, m, natureza) for m in meses)
        return v or None
    salarios, pro_labore = folha("salarios_mes_centavos", "salario"), folha("pro_labore_mes_centavos", "prolabore")

    # ISS e ICMS: alíquota informada ou, para quem está fora do Simples, o lançado em todos os meses com receita
    def proprio(t):
        """valor por mês, ou None se falta informar"""
        if i[f"{t}_pontos"] is not None:
            # item 40-B: a receita da atividade e o imposto de cada mês, ao centavo (a guia é mensal)
            def base(m):
                return sum(v for v, (k, _) in zip(repartir(max(0, rec[m]), ativ), ativ) if PRESUNCAO[k][2] == t)
            return {m: arredondar(base(m) * pontos(i[f"{t}_pontos"])) for m in meses}
        v = {m: soma(c, m, t) for m in meses}
        return v if not c["no_simples"] and all(v[m] for m in meses if rec[m]) else None
    iss, icms = proprio("iss"), proprio("icms")

    falta = set()
    if not ativ:
        falta.add("atividade")
    if anexo is None:
        falta.add("anexo")
    # Leitura (L4): salário zero informado dispensa RAT e terceiros, que incidem só sobre ele
    encargos = (("rat", i["rat_pontos"]), ("terceiros", i["terceiros_pontos"])) if salarios != 0 else ()
    falta |= {k for k, v in (*encargos, ("folha", salarios), ("folha", pro_labore)) if v is None}
    if parte["iss"] and iss is None:
        falta.add("iss")
    if parte["icms"] and icms is None:
        falta.add("icms")
    if anexo == "II" and i["ipi_pontos"] is None:
        falta.add("ipi")
    r = {"meses": meses, "receita_centavos": sum(rec.values()), "faltam": sorted(falta)}

    lancs = [[m, "folha" if n in ("salario", "prolabore", "encargo") else n, cat, v] for m, n, cat, v in c["linhas"]]

    # o ISS retido não sai do DAS nesta comparação (item 47): a nota entra como serviço comum
    notas = [[m, t.replace("servico_iss_retido", "servico"), v] for m, t, v in c.get("notas", [])]

    # Leitura (L4, item 19-A): a folha informada entra também no fator R, no lugar da conta dela (salários ou
    # pró-labore); o resto da folha lançada continua. Vale nos meses da janela do fator R (ou, em início de
    # atividade, nos meses com receita) e no próprio mês.
    trocar = {n for n, k in (("salario", "salarios_mes_centavos"), ("prolabore", "pro_labore_mes_centavos")) if i[k] is not None}

    def caso_das(m):
        ls = lancs
        if i["fator_r"] and trocar:
            ls = [[x, "folha" if n in ("salario", "prolabore", "encargo") else n, cat, v] for x, n, cat, v in c["linhas"] if n not in trocar]
            jan = das.janela(m)
            meses_f = jan if das.ja_vendia(ls, m) else [x for x in jan if das.soma(ls, x, "venda") or das.soma(ls, x, "devolucao")]
            por_mes = sum(i[k] for k in ("salarios_mes_centavos", "pro_labore_mes_centavos") if i[k] is not None)
            ls = ls + [[x, "folha", "Folha informada", por_mes] for x in meses_f + [m]]
        return {"lancamentos": ls, "competencia": m, "anexo": anexo, "fator_r": i["fator_r"], "notas": notas}
    if any(das.rbt12(lancs, m)[0] > das.LIMITES[5] for m in meses):
        return r | {"situacao": "sem_simples"}
    if falta:
        return r | {"situacao": "falta_informar", "diferenca_centavos": None}

    # Presumido: o trimestre que a janela corta entra pela diferença entre duas contas
    def trimestral(t):
        total = 0
        for m in meses:
            ultimo_do_tri = m == meses[-1] or meses_do_tri(m)[0] != meses_do_tri(meses[meses.index(m) + 1])[0]
            if ultimo_do_tri:
                total += tributo_do_tri(c, t, m)["total_centavos"]
        antes = somar_meses(meses[0], -1)
        if meses_do_tri(antes)[0] == meses_do_tri(meses[0])[0]:
            total -= tributo_do_tri(c, t, antes)["total_centavos"]
        return total
    rat, terc = pontos(i["rat_pontos"] or 0), pontos(i["terceiros_pontos"] or 0)
    p = {"IRPJ": trimestral("irpj"), "CSLL": trimestral("csll"),
         "PIS/Cofins": sum(pis_cofins_ou_cbs(c, m)[1] or 0 for m in meses),
         # item 40-B: cada parcela do INSS é uma linha da conta
         "INSS": arredondar(salarios * pct("20")) + arredondar(pro_labore * pct("20")) + arredondar(salarios * rat) + arredondar(salarios * terc),
         "ISS": arredondar(sum(iss.values()) + F(0)) if parte["iss"] else 0,
         "ICMS": arredondar(sum(icms.values()) + F(0)) if parte["icms"] else 0,
         "IPI": arredondar(sum(rec.values()) * parte["icms"] * pontos(i["ipi_pontos"])) if anexo == "II" else 0}
    # Simples: DAS mês a mês, mais o que se paga por fora
    s = {"DAS": 0, "INSS": 0, "ISS": F(0), "ICMS": F(0)}
    for m in meses:
        s["DAS"] += das.das_separado(caso_das(m))["separado_centavos"] if notas else das.das_simples(caso_das(m))["das_centavos"]
        if das.rbt12(lancs, m)[0] > das.LIMITES[4]:
            s["ISS"] += iss[m] if parte["iss"] else 0
            s["ICMS"] += icms[m] if parte["icms"] else 0
    s["ISS"], s["ICMS"] = arredondar(s["ISS"]), arredondar(s["ICMS"])
    if anexo == "IV":
        s["INSS"] = arredondar(salarios * pct("20")) + arredondar(pro_labore * pct("20")) + arredondar(salarios * rat)
    ts, tp = sum(s.values()), sum(p.values())
    cbs = [pis_cofins_ou_cbs(c, m, True)[1] for m in meses]
    com_cbs = None if None in cbs else tp - p["PIS/Cofins"] + sum(cbs)

    perto = lambda a, b: abs(a - b) * 10 < min(a, b)  # menos de 10% do mais barato
    duvida = (perto(ts, tp) or len(meses) < 6 or len(ativ) > 1 or i["suposicao"] or any(k == "combustiveis" for k, _ in ativ)
              or any(k not in COMBINA[anexo] for k, _ in ativ)
              # L4: transporte no Simples é Anexo III sem ISS e com o ICMS do Anexo I (LC 123, art. 18, § 5º-E)
              or any(k.startswith("transporte_") for k, _ in ativ)
              or com_cbs is not None and ((ts < tp) != (ts < com_cbs) or perto(ts, com_cbs)))
    return r | {"situacao": "a_confirmar" if duvida else "simples" if ts < tp else "presumido", "simples": s, "presumido": p,
                "simples_centavos": ts, "presumido_centavos": tp, "diferenca_centavos": tp - ts, "com_cbs": com_cbs}


def opcao(hoje):
    """Item 50: (até quando, ano em que vale) para sair do Simples e para entrar nele."""
    ano = int(hoje[:4])
    fim_entrada = "10-15" if ano == 2026 else "09-30"
    entrar = (f"{ano}-{fim_entrada}", ano + 1) if hoje <= f"{ano}-{fim_entrada}" else (f"{ano + 1}-09-30", ano + 2)
    return {"sair": (f"{ano}-12-31", ano + 1), "entrar": entrar}
