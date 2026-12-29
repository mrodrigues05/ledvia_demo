"""Caixa das próximas 13 semanas refeito à mão (demanda R4), em centavos inteiros.

A regra é a do comentário de `motor/src/caixa.rs` e das `hipoteses` que a tela mostra; a conta é daqui.
Leituras nossas (o texto não decide) estão marcadas com "Leitura".

- Semana k (1 a 13): do dia seguinte à data base (último dia do extrato) + 7(k−1) até + 6.
- Saldo de partida: saldo inicial das contas + créditos − débitos do extrato até a data base.
- Transferência entre contas próprias não muda o caixa total: fica fora do fluxo (no extrato, sai de uma e entra
  na outra no mesmo dia).
- A pagar em aberto: no vencimento; vencido, na 1ª semana.
- A receber em aberto: vencimento + atraso típico do cliente (mediana dos dias de atraso do histórico). Se essa data
  já passou: vencido há até 30 dias entra na 1ª semana; há mais de 30, fica fora (duvidoso). Depois da 13ª semana, fora.
- Histórico: pagos nos últimos 90 dias, em 3 períodos de 30 (o mais recente termina na data base), por tipo e categoria.
  Conta que falta em algum período fica fora (irregular).
  * Receita lançada somada (1 ou 2 por período sem cliente em nenhum, ou 2 em todos): mediana dos 3 períodos ÷ 30
    por dia, todo dia. Leitura: arredondado no acumulado (a soma até o dia d é valor × d ÷ 30).
  * Mensal (até 2 por período): mediana dos 3 períodos, no dia mediano do mês (limitado ao último dia), em cada mês
    do horizonte, menos quando há título em aberto da mesma conta a até 10 dias dessa data.
  * Frequente (mais de 2 em algum período): (soma dos 90 dias) × 7 ÷ 90 por semana, a partir da data base + 1 + prazo
    típico (mediana de pagamento − competência); semana incompleta leva a fração dos dias.
- Pior momento: menor saldo final (a 1ª semana em que acontece) e a falta = quanto ele fica abaixo de zero.
"""
from datetime import date, timedelta

TRANSFERENCIA = "Transferência entre contas"


def arred(num, den):
    """num/den arredondado, meio centavo para longe do zero."""
    s = -1 if (num < 0) != (den < 0) else 1
    return s * ((2 * abs(num) + abs(den)) // (2 * abs(den)))


def mediana(v):
    v = sorted(v)
    n = len(v)
    return v[n // 2] if n % 2 else (v[n // 2 - 1] + v[n // 2]) // 2


def d(s):
    return date.fromisoformat(s)


def no_dia(ano, mes, dia):
    while True:
        try:
            return date(ano, mes, dia)
        except ValueError:
            dia -= 1


# ---------------- a empresa fictícia ----------------
BASE = "2026-12-28"
CONTAS = {  # nome: (BANKID, ACCTID, saldo inicial em centavos)
    "Alfa": ("341", "1001", 1_200_000),
    "Beta": ("237", "2002", 300_000),
}


def extrato(minima=False, transf=True):
    """(data, conta, centavos com sinal, memo). A transferência sai de Alfa e entra em Beta no mesmo dia."""
    m = [(f"2026-{mes}-17", c, v, "TRANSF ENTRE CONTAS") for mes in ("10", "11", "12") for c, v in (("Alfa", -500_000), ("Beta", 500_000)) if transf]
    m.append((BASE, "Alfa", -23_045, "TARIFA"))
    if not minima:
        m += [("2026-12-01", "Alfa", 1_030_000, "DEPOSITO"), ("2026-12-05", "Alfa", -450_000, "ALUGUEL"),
              ("2026-12-20", "Beta", -121_033, "ENERGIA")]
    return m


def lancamentos(minima=False, transf=True):
    """Planilha: competência, vencimento, pagamento (None = em aberto), descrição, categoria, tipo, centavos, cliente."""
    L = []

    def lin(comp, venc, pag, desc, cat, tipo, v, quem=None):
        L.append(dict(competencia=comp, vencimento=venc, pagamento=pag, descricao=desc, categoria=cat, tipo=tipo, centavos=v, quem=quem))

    for mes in ("10", "11", "12") if transf else ():  # transferência Alfa -> Beta, os dois lados
        lin(f"2026-{mes}-17", None, f"2026-{mes}-17", "Transf. Alfa para Beta", TRANSFERENCIA, "despesa", 500_000)
        lin(f"2026-{mes}-17", None, f"2026-{mes}-17", "Transf. Alfa para Beta", TRANSFERENCIA, "receita", 500_000)
    if minima:
        return L
    # receita somada: vendas de balcão por quinzena, sem cliente
    for dia, v in zip(("10-01", "10-16", "11-01", "11-16", "12-01", "12-16"), (987_010, 1_012_055, 1_100_237, 945_520, 1_030_000, 1_045_091)):
        lin(f"2026-{dia}", None, f"2026-{dia}", "Vendas balcão quinzena", "Vendas balcão", "receita", v)
    # mensais
    for mes, v in (("10", 450_000), ("11", 450_000), ("12", 450_000)):
        lin(f"2026-{mes}-05", f"2026-{mes}-05", f"2026-{mes}-05", "Aluguel", "Aluguel", "despesa", v, "Imobiliária Sol")
    for mes, v in (("10", 118_040), ("11", 130_215), ("12", 121_033)):
        lin(f"2026-{mes}-20", f"2026-{mes}-20", f"2026-{mes}-20", "Energia", "Energia", "despesa", v, "Companhia de Luz")
    for pag, v in (("2026-10-05", 780_000), ("2026-11-05", 780_000), ("2026-12-04", 810_000)):
        lin(pag, pag, pag, "Folha", "Salários", "despesa", v)
    lin("2026-11-08", "2026-11-08", "2026-11-08", "Conserto", "Manutenção", "despesa", 95_000, "Oficina")  # irregular
    # frequentes: compra de insumo toda semana (paga 14 dias depois) e serviços (A paga 3 dias atrasado, B em dia)
    p = d("2026-10-02")
    i = 0
    while p <= d(BASE):
        lin(str(p - timedelta(14)), str(p), str(p), "Insumos", "Insumos", "despesa", 180_000 + (i * 13_731) % 50_000, "Distribuidora Norte")
        p += timedelta(7)
        i += 1
    v = d("2026-10-03")
    i = 0
    while v <= d("2026-12-24"):
        quem, atraso = ("Cliente A", 3) if i % 2 == 0 else ("Cliente B", 0)
        lin(str(v - timedelta(15)), str(v), str(v + timedelta(atraso)), "Serviço", "Serviços", "receita", 250_000 + (i * 7_919) % 90_000, quem)
        v += timedelta(9)
        i += 1
    # em aberto
    lin("2026-12-24", "2027-01-08", None, "Serviço", "Serviços", "receita", 620_000, "Cliente A")
    lin("2026-12-30", "2027-01-15", None, "Serviço", "Serviços", "receita", 480_050, "Cliente B")
    lin("2026-12-03", "2026-12-18", None, "Serviço", "Serviços", "receita", 150_000, "Cliente B")  # vencido há 10 dias
    lin("2026-10-26", "2026-11-10", None, "Serviço", "Serviços", "receita", 320_000, "Cliente A")  # vencido há 48: duvidoso
    lin("2026-12-12", "2026-12-27", None, "Serviço", "Serviços", "receita", 200_000, "Cliente A")  # com o atraso, cai em 30/12
    lin("2027-04-05", "2027-04-20", None, "Serviço", "Serviços", "receita", 900_000, "Cliente B")  # depois do horizonte
    lin("2027-01-05", "2027-01-05", None, "Aluguel", "Aluguel", "despesa", 465_000, "Imobiliária Sol")  # cobre o de janeiro
    lin("2026-12-31", "2027-01-20", None, "DAS", "Simples Nacional", "despesa", 387_012)
    lin("2027-01-31", "2027-02-20", None, "DAS", "Simples Nacional", "despesa", 401_000)
    lin("2026-12-06", "2026-12-20", None, "Insumos", "Insumos", "despesa", 230_000, "Distribuidora Norte")  # vencido
    lin("2027-01-10", "2027-02-10", None, "Forno novo", "Equipamentos", "despesa", 3_800_000, "Fornos Brasil")
    return L


# ---------------- a conta ----------------
def caixa(minima=False, transf=True):
    base = d(BASE)
    ini = base + timedelta(1)
    fim = base + timedelta(7 * 13)
    sem = lambda x: (x - ini).days // 7 if 0 <= (x - ini).days < 91 else None  # noqa: E731
    fluxo = [0] * 13
    ent, sai = [0] * 13, [0] * 13

    def soma(s, v):
        fluxo[s] += v
        (ent if v > 0 else sai)[s] += abs(v)

    saldo0 = sum(c[2] for c in CONTAS.values()) + sum(m[2] for m in extrato(minima, transf) if m[0] <= BASE)
    L = [x for x in lancamentos(minima, transf) if x["categoria"] != TRANSFERENCIA]
    pagos = [x for x in L if x["pagamento"] and 0 <= (base - d(x["pagamento"])).days < 90]
    atrasos = {}
    for x in pagos:
        if x["tipo"] == "receita" and x["vencimento"] and x["quem"]:
            atrasos.setdefault(x["quem"], []).append(max(0, (d(x["pagamento"]) - d(x["vencimento"])).days))
    atraso = {k: mediana(v) for k, v in atrasos.items()}
    duvidoso = [0, 0]
    esperados = {}
    for x in L:
        if x["pagamento"]:
            continue
        venc = d(x["vencimento"])
        quando = venc + timedelta(atraso.get(x["quem"], 0)) if x["tipo"] == "receita" else venc
        esperados.setdefault((x["tipo"], x["categoria"]), []).append(quando)
        if quando <= base:
            if x["tipo"] == "receita" and (base - venc).days > 30:
                duvidoso[0] += 1
                duvidoso[1] += x["centavos"]
                continue
            quando = ini
        s = sem(quando)
        if s is not None:
            soma(s, x["centavos"] if x["tipo"] == "receita" else -x["centavos"])
    contas = {}
    for x in pagos:
        c = contas.setdefault((x["tipo"], x["categoria"]), {"per": [0, 0, 0], "n": [0, 0, 0], "dias": [], "prazos": [], "quem": False})
        k = 2 - (base - d(x["pagamento"])).days // 30
        c["per"][k] += x["centavos"]
        c["n"][k] += 1
        c["dias"].append(d(x["pagamento"]).day)
        c["prazos"].append(max(0, (d(x["pagamento"]) - d(x["competencia"])).days))
        c["quem"] |= bool(x["quem"])
    for (tipo, cat), c in contas.items():
        if 0 in c["n"]:
            continue
        sinal = 1 if tipo == "receita" else -1
        if max(c["n"]) <= 2:
            valor = mediana(c["per"])
            if tipo == "receita" and (not c["quem"] or c["n"] == [2, 2, 2]):
                for s in range(13):
                    soma(s, sinal * (arred(valor * 7 * (s + 1), 30) - arred(valor * 7 * s, 30)))
                continue
            dia = mediana(c["dias"])
            a, m = base.year, base.month
            while date(a, m, 1) <= fim:
                x = no_dia(a, m, dia)
                perto = any(abs((e - x).days) <= 10 for e in esperados.get((tipo, cat), []))
                if base < x <= fim and not perto:
                    soma(sem(x), sinal * valor)
                a, m = (a + 1, 1) if m == 12 else (a, m + 1)
        else:
            semanal = arred(sum(c["per"]) * 7, 90)
            comeca = ini + timedelta(mediana(c["prazos"]))
            for s in range(13):
                w = ini + timedelta(7 * s)
                dias = max(0, min(7, (w + timedelta(7) - max(comeca, w)).days))
                if dias:
                    soma(s, sinal * arred(semanal * dias, 7))
    semanas, saldo = [], saldo0
    for s in range(13):
        w = ini + timedelta(7 * s)
        semanas.append({"semana": s + 1, "inicio": str(w), "fim": str(w + timedelta(6)), "saldo_inicial": saldo,
                        "entradas": ent[s], "saidas": sai[s], "saldo_final": saldo + fluxo[s]})
        saldo += fluxo[s]
    menor = min(semanas, key=lambda w: w["saldo_final"])  # min devolve a primeira
    neg = next((w["semana"] for w in semanas if w["saldo_final"] < 0), None)
    return {"data_base": BASE, "saldo_atual": saldo0, "semanas": semanas, "menor_saldo": menor["saldo_final"],
            "semana_menor": menor["semana"], "primeira_negativa": neg, "falta": max(0, -menor["saldo_final"]),
            "duvidosos_qtd": duvidoso[0], "total_duvidoso": duvidoso[1]}


if __name__ == "__main__":
    for minima in (False, True):
        r = caixa(minima)
        print("mínima" if minima else "completa", r["saldo_atual"], r["menor_saldo"], r["semana_menor"], r["falta"])
        for w in r["semanas"]:
            print(" ", w)
