"""A conta do DAS refeita só pelo texto da regra, sem ver o motor (demanda R1).

Fontes: itens 19, 32 e 33 de docs/piloto/regras-para-validar.md e os Anexos I a V da
LC 123/2006 na redação da LC 155/2016. Dinheiro em centavos inteiros; percentuais em
Fraction. Nada de float.

Conferência das tabelas (V7, 29/12/2026): alíquotas, parcelas e repartição dos Anexos I a V
conferidas número a número na compilação da LC 123/2006 aberta no Senado
(legis.senado.leg.br/norma/572878). Em 2027 e 2028 a 6ª faixa dos cinco anexos tem a nominal
0,1 ponto menor, com a mesma parcela (Res. CGSN 196/2026, lida no Diário Oficial).

V9 (31/12/2026): as tabelas de hoje relidas célula por célula (iguais) e a partilha de 2027 e 2028
digitada do Diário Oficial (Res. CGSN 196/2026; Anexo V na redação da 199/2026) em PARTILHA_2027,
usada na fatia de CBS + IBS da simulação da reforma (item 22).
"""
from fractions import Fraction as F

LIMITES = [18_000_000, 36_000_000, 72_000_000, 180_000_000, 360_000_000, 480_000_000]


def pct(texto):
    return F(texto) / 100


# anexo -> 6 faixas de (alíquota nominal em %, parcela a deduzir em reais)
ALIQUOTAS = {
    "I": [("4", 0), ("7.3", 5940), ("9.5", 13860), ("10.7", 22500), ("14.3", 87300), ("19", 378000)],
    "II": [("4.5", 0), ("7.8", 5940), ("10", 13860), ("11.2", 22500), ("14.7", 85500), ("30", 720000)],
    "III": [("6", 0), ("11.2", 9360), ("13.5", 17640), ("16", 35640), ("21", 125640), ("33", 648000)],
    "IV": [("4.5", 0), ("9", 8100), ("10.2", 12420), ("14", 39780), ("22", 183780), ("33", 828000)],
    "V": [("15.5", 0), ("18", 4500), ("19.5", 9900), ("20.5", 17100), ("23", 62100), ("30.5", 540000)],
}

_T = {
    "I": ("IRPJ CSLL Cofins PIS CPP ICMS", [
        "5.5 3.5 12.74 2.76 41.5 34", "5.5 3.5 12.74 2.76 41.5 34", "5.5 3.5 12.74 2.76 42 33.5",
        "5.5 3.5 12.74 2.76 42 33.5", "5.5 3.5 12.74 2.76 42 33.5", "13.5 10 28.27 6.13 42.1 0"]),
    "II": ("IRPJ CSLL Cofins PIS CPP IPI ICMS", ["5.5 3.5 11.51 2.49 37.5 7.5 32"] * 5 + ["8.5 7.5 20.96 4.54 23.5 35 0"]),
    "III": ("IRPJ CSLL Cofins PIS CPP ISS", [
        "4 3.5 12.82 2.78 43.4 33.5", "4 3.5 14.05 3.05 43.4 32", "4 3.5 13.64 2.96 43.4 32.5",
        "4 3.5 13.64 2.96 43.4 32.5", "4 3.5 12.82 2.78 43.4 33.5", "35 15 16.03 3.47 30.5 0"]),
    "IV": ("IRPJ CSLL Cofins PIS ISS", [
        "18.8 15.2 17.67 3.83 44.5", "19.8 15.2 20.55 4.45 40", "20.8 15.2 19.73 4.27 40",
        "17.8 19.2 18.9 4.1 40", "18.8 19.2 18.08 3.92 40", "53.5 21.5 20.55 4.45 0"]),
    "V": ("IRPJ CSLL Cofins PIS CPP ISS", [
        "25 15 14.1 3.05 28.85 14", "23 15 14.1 3.05 27.85 17", "24 15 14.92 3.23 23.85 19",
        "21 15 15.74 3.41 23.85 21", "23 12.5 14.1 3.05 23.85 23.5", "35 15.5 16.44 3.56 29.5 0"]),
}
PARTILHA = {a: [dict(zip(nomes.split(), map(pct, linha.split()))) for linha in faixas] for a, (nomes, faixas) in _T.items()}
for _a, _faixas in PARTILHA.items():
    for _f in _faixas:
        assert sum(_f.values()) == 1, (_a, _f)


# Partilha de 2027 e 2028 (item 22): Res. CGSN 140/2018, Anexos I a V, "Para os anos-calendário 2027 e
# 2028", na redação da Res. CGSN 196/2026 (o V na da 199/2026), como está no Diário Oficial. Traço = 0: na
# 6ª faixa o ICMS, o ISS e o IBS não estão na partilha.
_T27 = {
    "I": ("IRPJ CSLL CBS CPP ICMS IBS", [
        "5.5 3.5 15.33 41.5 34 0.17", "5.5 3.5 15.33 41.5 34 0.17", "5.5 3.5 15.33 42 33.5 0.17",
        "5.5 3.5 15.33 42 33.5 0.17", "5.5 3.5 15.33 42 33.5 0.17", "13.58 10.06 34.02 42.34 0 0"]),
    "II": ("IRPJ CSLL CBS CPP IPI ICMS IBS", ["5.5 3.5 13.85 37.5 7.5 32 0.15"] * 5 + ["8.53 7.53 25.22 23.59 35.13 0 0"]),
    "III": ("IRPJ CSLL CBS CPP ISS IBS", [
        "4 3.5 15.43 43.4 33.5 0.17", "4 3.5 16.91 43.4 32 0.19", "4 3.5 16.41 43.4 32.5 0.19",
        "4 3.5 16.41 43.4 32.5 0.19", "4 3.5 15.43 43.4 33.5 0.17", "35.09 15.04 19.29 30.58 0 0"]),
    "IV": ("IRPJ CSLL CBS ISS IBS", [
        "18.8 15.2 21.26 44.5 0.24", "19.8 15.2 24.73 40 0.27", "20.8 15.2 23.74 40 0.26",
        "17.8 19.2 22.75 40 0.25", "18.8 19.2 21.76 40 0.24", "53.71 21.59 24.7 0 0"]),
    "V": ("IRPJ CSLL CBS CPP ISS IBS", [
        "25 15 16.96 28.85 14 0.19", "23 15 16.96 27.85 17 0.19", "24 15 17.95 23.85 19 0.2",
        "21 15 18.94 23.85 21 0.21", "23 12.5 16.96 23.85 23.5 0.19", "35.1 15.54 19.78 29.58 0 0"]),
}
PARTILHA_2027 = {a: [dict(zip(nomes.split(), map(pct, linha.split()))) for linha in faixas] for a, (nomes, faixas) in _T27.items()}
for _a, _faixas in PARTILHA_2027.items():
    for _f in _faixas:
        assert sum(_f.values()) == 1, (_a, _f)


def arredondar(v):
    """Centavo mais próximo, meio para cima. A regra não diz como arredondar: é escolha."""
    return (2 * v.numerator + v.denominator) // (2 * v.denominator)


def somar_meses(mes, n):
    a, m = map(int, mes.split("-"))
    t = a * 12 + m - 1 + n
    return f"{t // 12}-{t % 12 + 1:02d}"


def soma(linhas, mes, natureza):
    return sum(l[3] for l in linhas if l[0] == mes and l[1] == natureza)


def receita(linhas, mes):
    """Vendas menos devoluções de venda do mês. Pode ficar negativa: o que passa abate os meses seguintes
    (saldo_devolucao)."""
    return soma(linhas, mes, "venda") - soma(linhas, mes, "devolucao")


def saldo_devolucao(linhas, pa):
    """Res. CGSN 140/2018, art. 17, II (V8, 30/12/2026): a devolução maior que a venda do mês deixa um
    saldo, que abate a receita dos meses seguintes até acabar. Saldo que entra em `pa`."""
    saldo = 0
    for m in sorted({l[0] for l in linhas if l[0] < pa}):
        saldo = max(0, saldo - receita(linhas, m))
    return saldo


def receita_do_ano(linhas, pa):
    """Receita do ano-calendário de `pa`, de janeiro até `pa`, com as devoluções."""
    return sum(receita(linhas, m) for m in {l[0] for l in linhas} | {pa} if m[:4] == pa[:4] and m <= pa)


def janela(pa):
    """Os 12 meses do RBT12 e da folha. De 01/2027 em diante, os 12 anteriores ao mês anterior
    (Res. CGSN 190/2026, conferida no Diário Oficial)."""
    atraso = 1 if pa >= "2027-01" else 0
    return [somar_meses(pa, -i - atraso) for i in range(1, 13)]


def ja_vendia(linhas, pa):
    """Venda no primeiro mês da janela ou antes: a empresa não está em início de atividade."""
    return any(l[1] == "venda" and l[3] and l[0] <= janela(pa)[-1] for l in linhas)


def rbt12(linhas, pa, leitura="regra", abertura=None):
    """(RBT12, meses usados).

    regra: item 19. Empresa que já vendia no começo da janela: soma dos 12 meses, mesmo com mês vazio.
           Sem essa prova, média dos meses COM receita x 12.
    lei:   soma dos 12 meses; só empresa aberta há menos de 13 meses usa a média, e a média conta todos
           os meses desde a abertura, com ou sem receita (LC 123, art. 18, § 2º; Res. CGSN 140, art. 21).
    Nas duas, de 2027 em diante, o 1º e o 2º mês de atividade ficam na 1ª faixa: RBT12 zero aqui.
    """
    meses = janela(pa)
    if leitura == "regra":
        usados = meses if ja_vendia(linhas, pa) else [m for m in meses if soma(linhas, m, "venda") or soma(linhas, m, "devolucao")]
    else:
        usados = [m for m in meses if not abertura or m >= abertura]
    if not usados and pa >= "2027-01":
        return F(0), 0
    if not usados:
        # Primeiro mês: receita do próprio mês x 12 (LC 123, art. 18, § 2º). O item 19 não fala disso.
        return F(receita(linhas, pa) * 12), 0
    total = sum(receita(linhas, m) for m in usados)
    return (F(total) if len(usados) == 12 else F(total * 12, len(usados))), len(usados)


def fator_r(linhas, pa):
    """Folha ÷ receita da mesma janela de 12 meses, sem projetar nenhum dos dois lados.
    No primeiro mês, folha e receita do próprio mês; de 2027 em diante, 0,28 no 1º e no 2º mês. Zeros: Res. CGSN 140, art. 26, §§ 6º e 7º.
    O manual do PGDAS-D corta em duas casas, sem arredondar (0,2774 vira 0,27): a comparação com
    28% dá o mesmo resultado que a fração exata.
    Corrigido depois de comparar (caso 136): mês só com folha também conta como mês de atividade."""
    meses = janela(pa)
    if not ja_vendia(linhas, pa) and not any(soma(linhas, m, "venda") or soma(linhas, m, "folha") for m in meses):
        if pa >= "2027-01":
            return F(28, 100)
        meses = [pa]
    folha = sum(soma(linhas, m, "folha") for m in meses)
    rec = sum(receita(linhas, m) for m in meses)
    if rec <= 0:
        return F(28, 100) if folha > 0 else F(1, 100)
    return F(folha, rec) if folha > 0 else F(1, 100)


def faixa_de(rbt):
    for i, limite in enumerate(LIMITES):
        if rbt <= limite:
            return i
    return 5


def efetiva(anexo, rbt, pa=""):
    i = faixa_de(rbt)
    nominal, deduzir = ALIQUOTAS[anexo][i]
    # Res. CGSN 196/2026: 6ª faixa 0,1 ponto menor em 2027 e 2028; a Res. CGSN 200/2026 (art. 1º, § 1º, III)
    # suspende janeiro e fevereiro de 2027, que seguem a tabela de 2026 (V9)
    if i == 5 and "2027-03" <= pa <= "2028-12":
        nominal = str(F(nominal) - F(1, 10))
    if rbt <= 0:
        return i, pct(nominal)
    return i, (rbt * pct(nominal) - deduzir * 100) / rbt


def anexo_aplicado(anexo, sujeito, linhas, pa):
    """Atividade sujeita ao fator R: III com 28% ou mais, V abaixo disso."""
    if not sujeito or anexo not in ("III", "V"):
        return anexo, None
    r = fator_r(linhas, pa)
    return ("III" if r >= F(28, 100) else "V"), r


def reparticao(anexo, rbt, pa=""):
    """Fração da RECEITA de cada tributo; o ISS nunca passa de 5% (LC 123, notas dos Anexos III a V)."""
    i, ef = efetiva(anexo, rbt, pa)
    p = PARTILHA[anexo][i]
    r = {t: f * ef for t, f in p.items()}
    if r.get("ISS", 0) > pct("5"):
        resto = {t: f for t, f in p.items() if t != "ISS"}
        r = {t: f / sum(resto.values()) * (ef - pct("5")) for t, f in resto.items()}
        r["ISS"] = pct("5")
    return ef, r


def das_simples(caso, leitura="regra"):
    linhas, pa = caso["lancamentos"], caso["competencia"]
    rbt, meses = rbt12(linhas, pa, leitura, caso.get("abertura"))
    # RBT12 acima de R$ 4,8 milhões: com o ano em curso dentro do limite vale a última faixa (Res. CGSN
    # 140/2018, art. 22, § 5º, lido em 29/12/2026; V8). Com o ano acima, a empresa sai do Simples: recusa.
    if rbt > LIMITES[5] and receita_do_ano(linhas, pa) > LIMITES[5]:
        return {"recusado": True}
    anexo, r = anexo_aplicado(caso["anexo"], caso["fator_r"], linhas, pa)
    i, ef = efetiva(anexo, rbt, pa)  # acima do limite, faixa_de já dá a última
    base = max(0, receita(linhas, pa) - saldo_devolucao(linhas, pa))
    return {"rbt12_centavos": arredondar(rbt), "meses_base": meses, "anexo_aplicado": anexo, "faixa": i + 1,
            "receita_centavos": base, "das_centavos": arredondar(base * ef),
            **({"fator_r": f"{float(r):.6f}"} if r is not None else {})}


# ---------- receitas separadas (item 32) ----------
FIM_PIS_COFINS = "2027-02"
# O que cada tipo de nota tira do DAS e em que anexo entra (None = o anexo da empresa).
TIPOS = {
    "revenda": ("I", ()),
    "revenda_st": ("I", ("ICMS",)),
    "revenda_monofasica": ("I", ("PIS", "Cofins")),
    "revenda_st_monofasica": ("I", ("ICMS", "PIS", "Cofins")),
    "bebida_fria_cst06": ("I", ("PIS", "Cofins")),
    "cesta_basica_cst06": ("I", ()),
    "monofasico_cst_comum": ("I", ()),
    "producao": ("II", ()),
    "exportacao_revenda": ("I", ("PIS", "Cofins", "IPI", "ICMS")),
    "exportacao_producao": ("II", ("PIS", "Cofins", "IPI", "ICMS")),
    "revenda_cst60": ("I", ("ICMS",)),
    "revenda_cst05": ("I", ("PIS", "Cofins")),
    "fim_exportacao": ("I", ("PIS", "Cofins", "IPI", "ICMS")),
    "servico": (None, ()),
    "servico_iss_retido_abrasf": (None, ("ISS",)),
    "servico_iss_retido": (None, ("ISS",)),
}


def das_separado(caso, leitura="regra", por_tributo=False):
    """notas: lista de [mês, tipo, centavos]; tipo 'devolucao:<tipo>' abate a classe."""
    linhas, pa = caso["lancamentos"], caso["competencia"]
    rbt, _ = rbt12(linhas, pa, leitura, caso.get("abertura"))
    empresa, _ = anexo_aplicado(caso["anexo"], caso["fator_r"], linhas, pa)
    classes = {}
    for mes, tipo, valor in caso["notas"]:
        if mes != pa:
            continue
        sinal = -1 if tipo.startswith("devolucao:") else 1
        anexo, fora = TIPOS[tipo.split(":")[-1]]
        if anexo is None:
            anexo = "III" if empresa in ("I", "II") else empresa
        if pa > FIM_PIS_COFINS:
            fora = tuple(t for t in fora if t not in ("PIS", "Cofins"))
        chave = (anexo, fora)
        classes[chave] = classes.get(chave, 0) + sinal * valor
    # Receita lançada além das notas segue no anexo da empresa, sem tirar nada. Notas iguais ou acima do
    # lançado: a base é a das notas, e a devolução sem nota não abate (item 32).
    resto = receita(linhas, pa) - sum(classes.values())
    if resto > 0:
        classes[(empresa, ())] = classes.get((empresa, ()), 0) + resto
    cheio = saiu = 0
    por = {}
    for (anexo, fora), base in classes.items():
        ef, r = reparticao(anexo, rbt)
        if por_tributo:  # cada tributo arredondado, como o PGDAS-D mostra
            cheio += sum(arredondar(base * f) for f in r.values())
        else:
            cheio += arredondar(base * ef)
        for t in fora:
            c = arredondar(base * r.get(t, F(0)))
            saiu += c
            if c:
                por[t] = por.get(t, 0) + c
    return {"cheio_centavos": cheio, "fora_centavos": saiu, "separado_centavos": cheio - saiu, "por_tributo": dict(sorted(por.items()))}


def reforma(caso):
    """Item 22: simulação de 2027 (a tela só simula 2027), com 100% das vendas a empresas. DAS de 12 meses =
    RBT12 × efetiva da tabela de 2027; a parte de CBS + IBS dentro dele = RBT12 × efetiva × (CBS + IBS) da
    partilha de 2027; com o ISS acima de 5% da receita, o ISS fica em 5% e a sobra vai em proporção aos
    outros (nota da 5ª faixa dos Anexos III e IV: "(alíquota efetiva - 5%) x" a fatia de cada um)."""
    linhas, pa = caso["lancamentos"], caso["competencia"]
    rbt, _ = rbt12(linhas, pa, "regra", caso.get("abertura"))
    rbt = F(arredondar(rbt))  # a simulação parte do RBT12 já em centavos
    anexo, _ = anexo_aplicado(caso["anexo"], caso["fator_r"], linhas, pa)
    i, ef = efetiva(anexo, rbt, "2027-03")  # a tabela de março de 2027 (Res. CGSN 200/2026)
    p = PARTILHA_2027[anexo][i]
    fatia, iss = p.get("CBS", F(0)) + p.get("IBS", F(0)), p.get("ISS", F(0))
    if iss * ef > pct("5"):
        parte = rbt * (ef - pct("5")) * fatia / (1 - iss)
    else:
        parte = rbt * ef * fatia
    return {"faixa": i + 1, "das12_centavos": arredondar(rbt * ef), "no_das_centavos": arredondar(parte)}


def calcular(caso, leitura="regra"):
    r = {"simples": das_simples(caso, leitura)}
    if caso.get("reforma") and "recusado" not in r["simples"]:
        r["reforma"] = reforma(caso)
    if caso.get("notas") and "recusado" not in r["simples"]:
        r["separado"] = das_separado(caso, leitura)
    return r
