"""Lança as empresas de caixa.py num back-end de verdade e compara o caixa de 13 semanas ao centavo.

    BACKEND=caminho/do/backend python3 -I scripts/revisao/comparar_caixa.py

Três empresas: a completa, a mesma sem transferência e a mínima (só extrato e transferências entre as próprias contas).
Sobe o servidor em banco novo, sem IA e sem agendador, e encerra só esse processo.
Sai com 0 se tudo bate e 1 se há diferença. Variáveis: PORT (4992), FRONTEND_DIST.
A data base é o último dia do extrato (28/12/2026), não o relógio: HOJE não é preciso.
"""
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
os.environ.setdefault("PORT", "4992")
import caixa as cx  # noqa: E402
import comparar as api_teste  # noqa: E402  (a chamada HTTP)

api, reais, cent = api_teste.api, api_teste.reais, api_teste.cent
# a completa, a mesma sem as transferências entre contas próprias, e a mínima (só o extrato e as transferências)
EMPRESAS = (("completa", False, True), ("completa sem transferência", False, False), ("mínima", True, True))
RAIZ = Path(__file__).resolve().parents[2]


def brl(c):
    return reais(c).replace(".", ",") if c >= 0 else "-" + reais(-c).replace(".", ",")


def planilha(lancs):
    out = ["Data;Vencimento;Pagamento;Descrição;Categoria;Tipo;Valor;Situação;Cliente"]
    for x in lancs:
        out.append(";".join([x["competencia"], x["vencimento"] or "", x["pagamento"] or "", x["descricao"], x["categoria"], x["tipo"],
                             brl(x["centavos"]), "Pago" if x["pagamento"] else "Aberto", x["quem"] or ""]))
    return "\n".join(out).encode()


def ofx(nome, movs):
    banco, conta, inicial = cx.CONTAS[nome]
    t = "".join(f"<STMTTRN><TRNTYPE>{'CREDIT' if v > 0 else 'DEBIT'}<DTPOSTED>{dt.replace('-', '')}120000<TRNAMT>{brl(v).replace(',', '.')}"
                f"<FITID>{nome}{i}<MEMO>{memo}</STMTTRN>\n" for i, (dt, c, v, memo) in enumerate(movs) if c == nome)
    fim = inicial + sum(v for _, c, v, _ in movs if c == nome)
    return (f"OFXHEADER:100\nDATA:OFXSGML\nVERSION:102\n\n<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS><CURDEF>BRL\n"
            f"<BANKACCTFROM><BANKID>{banco}<BRANCHID>0001<ACCTID>{conta}</BANKACCTFROM>\n<BANKTRANLIST>\n{t}</BANKTRANLIST>\n"
            f"<LEDGERBAL><BALAMT>{brl(fim).replace(',', '.')}<DTASOF>{cx.BASE.replace('-', '')}</LEDGERBAL></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>\n").encode()


def lancar(minima, transf, n):
    cli = api("POST", "/clientes", {"nome": f"Caixa de Teste {n}", "cnpj": f"2200033300{n:02d}00", "regime_tributario": "simples_nacional", "segmento": "Comércio"})["id"]
    api("POST", f"/clientes/{cli}/arquivos", arquivos=[("caixa.csv", planilha(cx.lancamentos(minima, transf)))])
    vistas = set()
    for nome, (_, _, inicial) in cx.CONTAS.items():
        api("POST", f"/clientes/{cli}/arquivos", arquivos=[(f"{nome}.ofx", ofx(nome, cx.extrato(minima, transf)))])
        conf = api("POST", f"/clientes/{cli}/conferencia")
        ids = {a["acao"]["conta_bancaria_id"] for a in conf["achados"] if (a.get("acao") or {}).get("tipo") == "saldo_inicial"} - vistas
        if len(ids) != 1:
            raise RuntimeError(f"não achei a conta {nome} na conferência: {ids}")
        vistas |= ids
        api("PUT", f"/clientes/{cli}/contas-bancarias/{ids.pop()}/saldo-inicial", {"valor": inicial / 100})
    return api("GET", f"/clientes/{cli}/caixa-13-semanas")


def conferir(e, s):
    d = []
    for k in ("data_base", "saldo_atual", "menor_saldo", "semana_menor", "primeira_negativa", "falta", "duvidosos_qtd", "total_duvidoso"):
        v = s[k]
        v = cent(v) if k in ("saldo_atual", "menor_saldo", "falta", "total_duvidoso") else v
        if e[k] != v:
            d.append((k, e[k], v))
    for a, b in zip(e["semanas"], s["semanas"]):
        for k in ("inicio", "fim", "saldo_inicial", "entradas", "saidas", "saldo_final"):
            v = b[k] if k in ("inicio", "fim") else cent(b[k])
            if a[k] != v:
                d.append((f"semana {a['semana']} {k}", a[k], v))
    if len(s["semanas"]) != 13:
        d.append(("semanas", 13, len(s["semanas"])))
    return d


def main():
    binario = os.environ.get("BACKEND")
    if not binario or not Path(binario).exists():
        sys.exit("informe BACKEND=caminho do back-end já compilado")
    pasta = tempfile.mkdtemp(prefix="ledvia-r4-")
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
        saida = [(nome, cx.caixa(m, t), lancar(m, t, i + 1)) for i, (nome, m, t) in enumerate(EMPRESAS)]
    finally:
        proc.terminate()
        proc.wait(10)
    total = 0
    for nome, e, s in saida:
        d = conferir(e, s)
        total += len(d)
        print(f"empresa {nome}: {len(d)} diferenças; pior momento: conta semana {e['semana_menor']} com {brl(e['menor_saldo'])}, "
              f"sistema semana {s['semana_menor']} com {brl(cent(s['menor_saldo']))}")
        for k, x, y in d:
            print(f"      {k}: conta {brl(x) if isinstance(x, int) and 'semana ' in k or k in ('saldo_atual', 'menor_saldo', 'falta', 'total_duvidoso') else x}"
                  f" | sistema {brl(y) if isinstance(y, int) and 'semana ' in k or k in ('saldo_atual', 'menor_saldo', 'falta', 'total_duvidoso') else y}")
        for h in s.get("hipoteses", []):
            print(f"      hipótese do sistema: {h}")
    print(f"{total} diferenças em {time.time() - inicio:.0f} s. Servidor em {pasta}")
    sys.exit(1 if total else 0)


if __name__ == "__main__":
    main()
