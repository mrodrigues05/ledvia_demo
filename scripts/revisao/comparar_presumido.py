"""Lança os casos de casos_presumido.py num back-end de verdade e compara ao centavo.

    BACKEND=caminho/do/backend python3 scripts/revisao/comparar_presumido.py [parte do grupo ou do id]

Sobe o servidor em banco novo, sem IA e sem agendador, e encerra só esse processo.
Sai com 0 se tudo bate e 1 se há diferença. Variáveis: PORT (4981), FRONTEND_DIST e
HOJE=AAAA-MM-DD, que adianta o relógio só do servidor de teste (relogio.c, precisa do cc) para fechar meses de 2027.
"""
import json
import os
import subprocess
import sys
import tempfile
import time
from datetime import date
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

os.environ.setdefault("PORT", "4981")
import comparar as api_teste  # noqa: E402  (a chamada HTTP e os XML de nota)
from casos_presumido import casos  # noqa: E402
from presumido import comparar, lancado, presumido, somar_meses  # noqa: E402

api, reais = api_teste.api, api_teste.reais
ENTRA = ("venda", "outras", "nada_entra")
HOJE = date.fromisoformat(os.environ.get("HOJE") or date.today().isoformat())
ULTIMO = somar_meses(f"{HOJE:%Y-%m}", -1)  # último mês terminado
RAIZ = Path(__file__).resolve().parents[2]


def planilha(c):
    out = ["Data;Descrição;Categoria;Tipo;Valor"]
    for i, (mes, nat, cat, v) in enumerate(c["linhas"], 1):
        out.append(f"{mes}-10;Linha {i};{cat};{'receita' if nat in ENTRA else 'despesa'};{reais(v).replace('.', ',')}")
    return "\n".join(out).encode()


def conferir_presumido(c, cli):
    e, s = presumido(c), api("GET", f"/clientes/{cli}/presumido?competencia={c['competencia']}")
    v = s["estimativa"]
    d = [(f"{t}.{k}", x, v[t][k]) for t in ("irpj", "csll") for k, x in e[t].items() if x != v[t][k]]
    d += [(k, e[k], v[k]) for k in ("receita_centavos", "outras_receitas_centavos", "total_centavos") if e[k] != v[k]]
    por_mes = [[m["competencia"], m["receita_centavos"], m["tributo"], m["centavos"]] for m in v["meses"]]
    d += [("meses", x, y) for x, y in zip(e["meses"], por_mes) if x != y] + ([("meses", len(e["meses"]), len(por_mes))] if len(e["meses"]) != len(por_mes) else [])
    imp, veio = lancado(c), s["lancado"] or {}
    d += [("lancado." + k, x, veio.get(k, 0)) for k, x in imp.items() if x != veio.get(k, 0)]
    return d, s


# nome da linha na resposta -> nome na nossa conta, pelo começo do rótulo
LINHA = (("IRPJ", "IRPJ"), ("CSLL", "CSLL"), ("PIS", "PIS/Cofins"), ("INSS", "INSS"), ("ISS", "ISS"), ("ICMS", "ICMS"), ("IPI", "IPI"))


def conferir_comparacao(c, cli):
    e, s = comparar(c), api("GET", f"/clientes/{cli}/comparar-regimes?competencia={c['competencia']}")
    v = s["comparacao"]
    d = [(k, e[k], v[k]) for k in ("situacao", "meses", "receita_centavos") if e[k] != v[k]]
    if e["situacao"] == "falta_informar":
        faltam = sorted(f["campo"] for f in v["faltam"])
        if len(faltam) != len(e["faltam"]):
            d.append(("faltam", e["faltam"], faltam))
        d += [("não pode haver vencedor", None, v[k]) for k in ("diferenca_centavos", "com_cbs") if v[k] is not None]
        if v["simples_centavos"] is not None and v["presumido_centavos"] is not None:
            d.append(("os dois totais com dado faltando", None, [v["simples_centavos"], v["presumido_centavos"]]))
    elif "simples" in e and v["situacao"] != "sem_simples":
        # o lado do Simples vem com o DAS repartido por tributo: aqui só o total é conferido
        veio = {}
        for linha in v["linhas"]:
            nome = next((n for p, n in LINHA if linha["tributo"].startswith(p)), linha["tributo"])
            veio[nome] = veio.get(nome, 0) + (linha["presumido_centavos"] or 0)
        d += [(f"presumido.{k}", e["presumido"].get(k, 0), veio.get(k, 0)) for k in {**e["presumido"], **veio} if e["presumido"].get(k, 0) != veio.get(k, 0)]
        d += [(k, e[k], v[k]) for k in ("simples_centavos", "presumido_centavos", "diferenca_centavos") if e[k] != v[k]]
        cbs = v["com_cbs"] and v["com_cbs"]["presumido_centavos"]
        if cbs != e["com_cbs"]:
            d.append(("com_cbs.presumido", e["com_cbs"], cbs))
    return d, s


def so_centavos(c, d):
    """Diferença só de arredondamento: até 2 centavos no trimestre e, em 12 meses, 12. No DAS, até R$ 2,40:
    a alíquota do sistema tem 6 casas, já visto na revisão do DAS."""
    limite = 2 if c["tipo"] == "presumido" else 240 if all(k in ("simples_centavos", "diferenca_centavos") or abs(x - y) <= 12 for k, x, y in d if isinstance(x, int) and isinstance(y, int)) else 12
    pares = [(x, y) if not isinstance(x, list) else (x[3], y[3]) if k == "meses" and len(x) == 4 and x[:3] == y[:3] else ("", 0) for k, x, y in d]
    return bool(d) and all(isinstance(x, int) and isinstance(y, int) and abs(x - y) <= limite for x, y in pares)


def rodar(c):
    c["ultimo"] = ULTIMO
    try:
        cnpj = f"22{int(c['id']):06d}000100"
        regime = "simples_nacional" if c.get("no_simples") else "lucro_presumido"
        cli = api("POST", "/clientes", {"nome": f"Caso {c['id']}", "cnpj": cnpj, "regime_tributario": regime, "segmento": "Serviços"})["id"]
        corpo = {"atividades_presumido": [{"atividade": k, "parte_pontos": p} for k, p in c["atividades"]]}
        info = c.get("informado")
        if c["tipo"] == "comparar":
            if c["no_simples"] and info.get("anexo"):  # quem está no Simples tem o anexo no cadastro
                api("PUT", f"/clientes/{cli}/tributacao", {"anexo_simples": info["anexo"], "fator_r": info.get("fator_r", False)})
            corpo["comparacao_regimes"] = info
        api("PUT", f"/clientes/{cli}/tributacao", corpo)
        api("POST", f"/clientes/{cli}/arquivos", arquivos=[("caso.csv", planilha(c))])
        if c.get("notas"):
            api("POST", f"/clientes/{cli}/arquivos", arquivos=api_teste.notas(c, cnpj))
        return (conferir_presumido if c["tipo"] == "presumido" else conferir_comparacao)(c, cli)
    except RuntimeError as erro:
        return [("erro", "", str(erro))], None


def main():
    binario = os.environ.get("BACKEND")
    if not binario or not Path(binario).exists():
        sys.exit("informe BACKEND=caminho do back-end já compilado")
    filtro = sys.argv[1] if len(sys.argv) > 1 else ""
    escolhidos = [c for c in casos if filtro in c["grupo"] or filtro == c["id"]]
    pasta = tempfile.mkdtemp(prefix="ledvia-r2-")
    extra = {}
    if HOJE != date.today():
        subprocess.run(["cc", "-shared", "-fPIC", "-O1", "-o", f"{pasta}/relogio.so", str(Path(__file__).with_name("relogio.c")), "-ldl"], check=True)
        extra = {"LD_PRELOAD": f"{pasta}/relogio.so", "RELOGIO_SALTO": str((HOJE - date.today()).days * 86_400)}
    inicio = time.time()
    with open(f"{pasta}/servidor.log", "w") as log:
        proc = subprocess.Popen([os.path.abspath(binario)], cwd=pasta, stdout=log, stderr=log, env={
            "PATH": os.environ["PATH"], "HOME": pasta, "AGENDADOR": "desligado", "PORT": os.environ["PORT"], "ANTHROPIC_API_KEY": "",
            "DATABASE_URL": f"sqlite://{pasta}/a.db?mode=rwc", "FRONTEND_DIST": os.environ.get("FRONTEND_DIST", str(RAIZ / "frontend/dist")), **extra})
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
        with ThreadPoolExecutor(int(os.environ.get("JUNTOS", "4"))) as fila:
            saida = list(fila.map(rodar, escolhidos))
    finally:
        proc.terminate()
        proc.wait(10)
    ruins = 0
    por_grupo = {}
    for c, (d, _) in zip(escolhidos, saida):
        g = por_grupo.setdefault(c["grupo"], [0, 0, 0])
        quase = so_centavos(c, d)
        g[0] += 1
        g[1] += not d
        g[2] += quase
        if d:
            ruins += 1
            print(f"{c['id']} {'(centavos) ' if quase else ''}{c['grupo']}: {c['nome']}" + (f"  [{c['obs']}]" if c["obs"] else ""))
            for k, x, y in d:
                print(f"      {k}: conta {x} | sistema {y}")
    Path(pasta, "resultado.json").write_text(json.dumps([{"id": c["id"], "diferencas": d, "sistema": s} for c, (d, s) in zip(escolhidos, saida)],
                                                        ensure_ascii=False, indent=1, default=str), encoding="utf-8")
    for g, (n, ok, quase) in por_grupo.items():
        print(f"  {g}: {n} casos, {ok} iguais, {quase} só com centavos de arredondamento, {n - ok - quase} diferentes")
    print(f"{len(saida)} casos em {time.time() - inicio:.0f} s: {len(saida) - ruins} iguais ao centavo, {sum(x[2] for x in por_grupo.values())} só com centavos de arredondamento. Detalhe em {pasta}/resultado.json")
    sys.exit(1 if ruins else 0)


if __name__ == "__main__":
    main()
