#!/usr/bin/env python3
"""Conta dos dois níveis de preço (hipótese). Só biblioteca padrão.

  python3 -I docs/piloto/precos-dois-niveis.py                          mostra as contas
  python3 -I docs/piloto/precos-dois-niveis.py --carteira 5 --hoje 40   testa outros valores
  python3 -I docs/piloto/precos-dois-niveis.py --gravar                 atualiza o documento
  python3 -I docs/piloto/precos-dois-niveis.py --conferir               falha se o documento estiver diferente

Os valores moram aqui, em VALORES. O documento recebe os blocos prontos: não edite número lá.
"""
import argparse
import re
import sys
from decimal import ROUND_CEILING, ROUND_HALF_UP, Decimal as D
from pathlib import Path

DOC = Path(__file__).with_suffix(".md")
EMPRESAS = (30, 100, 300)
ADESAO = (10, 30, 60)  # % da carteira com fechamento e relatório no mês (hipótese)

# nome: (valor, explicação)
VALORES = {
    # hipóteses nossas
    "hoje": ("30", "R$ por cliente fechado na proposta atual"),
    "carteira": ("3", "R$ por empresa no nível carteira"),
    "relatorio": ("30", "R$ por empresa no nível com relatório (já inclui a carteira)"),
    "hora": ("50", "R$ que custa a hora da equipe do escritório"),
    "cobra": ("100", "R$ por mês que o escritório cobraria do cliente final pelo relatório"),
    # do repositório
    "minutos": ("120", "minutos por fechamento hoje (docs/ESTRATEGIA.md, ~2 h; não medido)"),
    "queda": ("40", "% de queda no tempo: a meta da proposta, não um resultado"),
    "dolar": ("5.5", "R$ por US$ (padrão do sistema, migração 0029; não é a cotação do dia)"),
    "usd_entrada": ("4", "US$ por milhão de tokens lidos (backend/src/ia/mod.rs)"),
    "usd_saida": ("20", "US$ por milhão de tokens escritos (idem)"),
    "tokens_entrada": ("8000", "tokens lidos por fechamento (estimativa, docs/ESTRATEGIA.md)"),
    "tokens_saida": ("2000", "tokens escritos por fechamento (idem)"),
    "usd_pergunta_min": ("0.10", "US$ por pergunta à IA, mínimo (estimativa, idem)"),
    "usd_pergunta_max": ("0.30", "US$ por pergunta à IA, máximo (idem)"),
    # Fathom, https://www.fathomhq.com/pricing (lido em 27/12/2026)
    "fathom_carteira": ("67", "US$ por mês"),
    "fathom_carteira_n": ("100", "empresas incluídas"),
    "fathom_completo": ("450", "US$ por mês"),
    "fathom_completo_n": ("25", "empresas incluídas"),
}


def reais(v, casas=2):
    v = D(v).quantize(D(1).scaleb(-casas), ROUND_HALF_UP)
    return "R$ " + f"{v:,.{casas}f}".replace(",", "_").replace(".", ",").replace("_", ".")


def num(v, casas=1):
    return f"{D(v).quantize(D(1).scaleb(-casas), ROUND_HALF_UP)}".replace(".", ",")


def pct(parte, todo):
    return num(D(parte) / D(todo) * 100, 0) + "%"


def teto(v):
    return int(D(v).to_integral_value(ROUND_CEILING))


def dois_niveis(v, empresas, com_relatorio):
    return (empresas - com_relatorio) * v["carteira"] + com_relatorio * v["relatorio"]


def bloco_precos(v):
    valor = v["minutos"] * v["queda"] / 100 / 60 * v["hora"]
    return "\n".join([
        f"- **Preços (hipótese):** {reais(v['hoje'])} por cliente fechado hoje; {reais(v['carteira'])} por empresa na carteira; {reais(v['relatorio'])} por empresa com relatório, já com a carteira.",
        f"- **Tempo poupado por fechamento (hipótese):** {num(v['minutos'], 0)} min × {num(v['queda'], 0)}% (a meta do piloto) × {reais(v['hora'])} por hora da equipe = {reais(valor)}.",
        f"- **O que o escritório cobraria do cliente final (hipótese, sem base ainda):** {reais(v['cobra'])} por mês.",
    ])


def bloco_escritorios(v):
    linhas = [
        f"| Empresas | Com relatório | Hoje | Dois níveis | Diferença | Clientes a {reais(v['cobra'], 0)} que cobrem a conta |",
        "|---|---|---|---|---|---|",
    ]
    for n in EMPRESAS:
        for a in ADESAO:
            r = int((D(n) * a / 100).to_integral_value(ROUND_HALF_UP))
            hoje, dois = r * v["hoje"], dois_niveis(v, n, r)
            dif = dois - hoje
            sinal = "+" if dif > 0 else "−" if dif < 0 else ""
            linhas.append(f"| {n} | {r} ({a}%) | {reais(hoje, 0)} | {reais(dois, 0)} | {sinal}{reais(abs(dif), 0)} | {teto(dois / v['cobra'])} de {r} |")
    return "\n".join(linhas)


def bloco_fathom(v):
    c, p = v["fathom_carteira"] / v["fathom_carteira_n"], v["fathom_completo"] / v["fathom_completo_n"]
    return (f"Referência: a [Fathom](https://www.fathomhq.com/pricing) cobra US$ {num(v['fathom_carteira'], 0)} por mês até {num(v['fathom_carteira_n'], 0)} empresas para olhar a carteira "
            f"(US$ {num(c, 2)} por empresa, se usar todas) e US$ {num(v['fathom_completo'], 0)} por {num(v['fathom_completo_n'], 0)} empresas no plano completo (US$ {num(p, 2)} cada). "
            f"Com o dólar a {reais(v['dolar'])}, valor fixo do nosso sistema e não a cotação do dia, dá cerca de {reais(c * v['dolar'])} e {reais(p * v['dolar'])}. É outro mercado.")


def bloco_custo(v):
    f = (v["tokens_entrada"] * v["usd_entrada"] + v["tokens_saida"] * v["usd_saida"]) / 1000000 * v["dolar"]
    a, b = v["usd_pergunta_min"] * v["dolar"], v["usd_pergunta_max"] * v["dolar"]
    return "\n".join([
        "| Item | Por empresa no mês | Situação |",
        "|---|---|---|",
        "| Avisos, saúde dos dados e oportunidades | sem chamada à IA | conferido no código |",
        f"| Texto do fechamento | {reais(f)}; {reais(2 * f)} se a IA precisar refazer | **estimativa**, não medido: {pct(f, v['relatorio'])} a {pct(2 * f, v['relatorio'])} do nível com relatório |",
        f"| Cada pergunta ao assistente | {reais(a)} a {reais(b)} | **estimativa**, não medido: {pct(a, v['carteira'])} a {pct(b, v['carteira'])} do nível carteira |",
        "| Leitura de planilha nova pela IA | não medido | acontece na entrada dos dados, nos dois níveis |",
        "| Servidor, cópias, e-mail e WhatsApp; nosso tempo de atendimento | não medido | o atendimento pode ser o maior custo do nível barato |",
        "",
        f"**Atenção:** a geração automática faz o rascunho de **todas** as empresas, sem separar nível. Ligada para uma empresa que só paga a carteira, custaria {reais(f)} de {reais(v['carteira'])} ({pct(f, v['carteira'])}). "
        "A meta do [plano de lançamento](../PLANO-LANCAMENTO.md) é ficar abaixo de 5% do preço.",
    ])


def bloco_nos(v):
    n, antes = 100, 30
    alvo = antes * v["hoje"]
    minimo = next((r for r in range(n + 1) if dois_niveis(v, n, r) >= alvo), None)
    fim = f"é preciso manter pelo menos {minimo} com relatório para não perder" if minimo is not None else "a conta nunca empata"
    return (f"- **O escritório troca relatório por carteira.** Com {n} empresas e {antes} fechadas, hoje entrariam {reais(alvo, 0)}. "
            f"Nos dois níveis, {fim}.")


def bloco_escritorio(v):
    return (f"- **O nível barato não encurta o fechamento.** Só se paga se poupar {num(v['carteira'] / v['hora'] * 60)} minutos por empresa por mês, ou se o que ele mostra virar dinheiro.\n"
            f"- **Quase ninguém paga pelo relatório.** Sobra só o tempo poupado, e a carteira vira despesa fixa: {reais(300 * v['carteira'], 0)} por mês com 300 empresas, antes do primeiro relatório.")


BLOCOS = {"precos": bloco_precos, "fathom": bloco_fathom, "escritorios": bloco_escritorios, "custo": bloco_custo, "nos": bloco_nos, "escritorio": bloco_escritorio}


def main():
    p = argparse.ArgumentParser(description="Conta dos dois níveis de preço (hipótese)")
    for nome, (valor, ajuda) in VALORES.items():
        p.add_argument("--" + nome.replace("_", "-"), type=D, default=D(valor), help=f"{ajuda.replace('%', '%%')} [{valor}]")
    m = p.add_mutually_exclusive_group()
    m.add_argument("--gravar", action="store_true", help="atualiza os blocos do documento")
    m.add_argument("--conferir", action="store_true", help="falha se o documento não bater com a conta")
    v = vars(p.parse_args())
    gravar, conferir = v.pop("gravar"), v.pop("conferir")
    if any(x <= 0 for x in v.values()):
        p.error("todo valor deve ser maior que zero")
    if (gravar or conferir) and any(v[k] != D(x) for k, (x, _) in VALORES.items()):
        p.error("para mudar o documento, mude VALORES neste arquivo")
    if not (gravar or conferir):
        print("\n\n".join(f(v) for f in BLOCOS.values()))
        return
    texto = novo = DOC.read_text(encoding="utf-8")
    for nome, f in BLOCOS.items():
        novo, n = re.subn(rf"(<!-- conta:{nome} -->\n)(?:(?!<!--).)*(<!-- fim -->)", lambda x: x[1] + f(v) + "\n" + x[2], novo, flags=re.S)
        if n != 1:
            sys.exit(f"o documento precisa de um bloco 'conta:{nome}', e tem {n}")
    if conferir:
        sys.exit(0 if novo == texto else "o documento não bate com a conta: rode com --gravar")
    DOC.write_text(novo, encoding="utf-8")


if __name__ == "__main__":
    main()
