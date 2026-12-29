"""Lança a empresa de teste de resultado.py num back-end de verdade e compara DRE e balancete ao centavo.

    BACKEND=caminho/do/backend python3 -I scripts/revisao/comparar_resultado.py

Sobe o servidor em banco novo, sem IA e sem agendador, e encerra só esse processo.
Sai com 0 se tudo bate e 1 se há diferença. Variáveis: PORT (4996), FRONTEND_DIST.
"""
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
os.environ.setdefault("PORT", "4996")
import comparar as api_teste  # noqa: E402  (a chamada HTTP)
import resultado as r  # noqa: E402

api, reais, cent = api_teste.api, api_teste.reais, api_teste.cent
RAIZ = Path(__file__).resolve().parents[2]


def planilha(lancs):
    out = ["Data;Pagamento;Descrição;Categoria;Tipo;Valor;Valor pago;Situação;Conta"]
    for l in lancs:
        pago = "" if l["pagamento"] is None else reais(l["pago"] if l["pago"] is not None else l["valor"]).replace(".", ",")
        out.append(";".join([l["data"], l["pagamento"] or "", l["descricao"], l["categoria"], l["tipo"],
                             reais(l["valor"]).replace(".", ","), pago, l["situacao"], l["conta"]]))
    return "\n".join(out).encode()


def conferir(cli, lancs):
    d = []
    plano = api("GET", f"/clientes/{cli}/plano-contas")["contas"]
    for (nome, tipo), g in r.ESTORNOS.items():
        conta = next(c for c in plano if c["nome"] == nome and c["tipo"] == tipo)
        api("PUT", f"/clientes/{cli}/plano-contas/{conta['id']}", {"grupo": g})
    for c in api("GET", f"/clientes/{cli}/plano-contas")["contas"]:
        esperado = r.CATEGORIAS.get((c["nome"] if c["nome"] != "Sem categoria" else "", c["tipo"]), "?")
        veio = c["grupo"] if c["grupo"] != "nao_classificado" else f"nao_classificado_{c['tipo']}"
        if esperado != veio:
            d.append(("plano", f"{c['nome']} ({c['tipo']})", esperado, veio))
    for mes in r.MESES:
        e = r.dre(lancs, mes)
        m = api("POST", f"/clientes/{cli}/fechamentos", {"competencia": mes})["metricas"]
        veio = {x["grupo"]: cent(x["valor"]) for x in m["dre"]}
        for g in set(e["linhas"]) | set(veio):
            if e["linhas"].get(g, 0) != veio.get(g, 0):
                d.append((mes, f"DRE {g}", e["linhas"].get(g, 0), veio.get(g, 0)))
        d += [(mes, f"DRE {k}", e[k], cent(m[k])) for k in ("receita", "despesa", "resultado") if e[k] != cent(m[k])]

        b = api("GET", f"/clientes/{cli}/contabil/balancete?de={mes}&ate={mes}")
        meu = r.balancete(lancs, mes)
        dele = {}
        analiticas = [x for x in b["linhas"] if not x["sintetica"]]
        for x in analiticas:
            chave = (x["codigo"].rsplit(".", 1)[0], x["nome"])
            v = [cent(x[k]) for k in ("saldo_anterior", "debitos", "creditos", "saldo_final")]
            dele[chave] = [a + c for a, c in zip(dele.get(chave, [0] * 4), v)]
        for k in set(meu) | set(dele):
            x, y = meu.get(k, [0] * 4), dele.get(k, [0] * 4)
            if x != y:
                d.append((mes, f"conta {k[0]} {k[1]} [ant, déb, créd, final]", x, y))
        # sintética = soma das filhas; débitos = créditos; ativo = passivo + PL + resultado
        for s in (x for x in b["linhas"] if x["sintetica"]):
            filhas = [a for a in analiticas if a["codigo"].startswith(s["codigo"] + ".")]
            for k in ("debitos", "creditos"):
                if cent(s[k]) != sum(cent(a[k]) for a in filhas):
                    d.append((mes, f"sintética {s['codigo']} {k}", sum(cent(a[k]) for a in filhas), cent(s[k])))
        tot = sum(v[1] for v in meu.values()), sum(v[2] for v in meu.values())
        if tot != (cent(b["total_debitos"]), cent(b["total_creditos"])) or tot[0] != tot[1]:
            d.append((mes, "débitos e créditos", tot, (cent(b["total_debitos"]), cent(b["total_creditos"]))))
        res = sum((1 if k[0].startswith(("3.1", "3.3", "3.9")) else -1) * v[3] for k, v in meu.items() if k[0][0] in "34")
        if res != cent(b["resultado_exercicio"]):
            d.append((mes, "resultado do exercício", res, cent(b["resultado_exercicio"])))
        if cent(b["ativo"]) != cent(b["passivo"]) + cent(b["patrimonio_liquido"]) + cent(b["resultado_exercicio"]):
            d.append((mes, "ativo = passivo + PL + resultado", b["ativo"], [b["passivo"], b["patrimonio_liquido"], b["resultado_exercicio"]]))
        no_mes = sum(v[2] - v[1] for k, v in meu.items() if k[0][0] in "34")
        d.append((mes, "nota", f"DRE {reais(e['resultado'])}; resultado contábil do mês {reais(no_mes)}; juros e descontos da liquidação", no_mes - e["resultado"]))
    return d


def main():
    binario = os.environ.get("BACKEND")
    if not binario or not Path(binario).exists():
        sys.exit("informe BACKEND=caminho do back-end já compilado")
    pasta = tempfile.mkdtemp(prefix="ledvia-r3-")
    inicio = time.time()
    with open(f"{pasta}/servidor.log", "w") as log:
        proc = subprocess.Popen([os.path.abspath(binario)], cwd=pasta, stdout=log, stderr=log, env={
            "PATH": os.environ["PATH"], "HOME": pasta, "AGENDADOR": "desligado", "PORT": os.environ["PORT"], "ANTHROPIC_API_KEY": "",
            "DATABASE_URL": f"sqlite://{pasta}/a.db?mode=rwc", "FRONTEND_DIST": os.environ.get("FRONTEND_DIST", str(RAIZ / "frontend/dist"))})
    try:
        for _ in range(300):
            if proc.poll() is not None:
                sys.exit(f"o back-end não subiu; veja {pasta}/servidor.log")
            try:
                api("GET", "/saude")
                break
            except (OSError, RuntimeError):
                time.sleep(0.1)
        api_teste.token = api("POST", "/configuracao-inicial", {"escritorio": "Escritório de Teste", "nome": "Pessoa de Teste", "email": "teste@teste.example", "senha": "senha-de-teste-1"})["token"]
        lancs = r.lancamentos()
        cli = api("POST", "/clientes", {"nome": "Resultado de Teste", "cnpj": "22000333000100", "regime_tributario": "simples_nacional", "segmento": "Comércio"})["id"]
        api("POST", f"/clientes/{cli}/arquivos", arquivos=[("resultado.csv", planilha(lancs))])
        d = conferir(cli, lancs)
    finally:
        proc.terminate()
        proc.wait(10)
    notas = [x for x in d if x[1] == "nota"]
    d = [x for x in d if x[1] != "nota"]
    for mes, k, x, y in d:
        print(f"{mes} {k}: conta {x} | sistema {y}")
    for mes, _, txt, v in notas:
        print(f"  {mes}: {txt} = {v} centavos")
    print(f"{len(lancs)} lançamentos, {len(r.MESES)} meses, {len(d)} diferenças em {time.time() - inicio:.0f} s. Servidor em {pasta}")
    sys.exit(1 if d else 0)


if __name__ == "__main__":
    main()
