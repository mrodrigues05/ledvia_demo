"""Mede a latência de todas as rotas de leitura que a demo gravou (scripts/demo/gravar.cjs).

Uso: LEDVIA_TOKEN=<sessão de sócio> python3 rotas.py http://localhost:8080 demo-dados.json [id_do_cliente_grande]

Repete as rotas do cliente 1 e, se informado, as mesmas para um cliente grande
(ex.: o de scripts/bench/carga.py). Use o binário release.
"""
import collections, json, os, re, statistics, sys, time, urllib.error, urllib.request

base, gravado = sys.argv[1], sys.argv[2]
grande = sys.argv[3] if len(sys.argv) > 3 else None
tok = os.environ.get("LEDVIA_TOKEN", "")
caminhos = [p for p in json.load(open(gravado))["socio"] if not re.search(r"/lancamentos/\d+/origem", p)]
alvo = []
for p in caminhos:
    m = re.match(r"/api/clientes/(\d+)", p)
    if m and m.group(1) != "1":
        continue
    alvo.append(("demo", p))
    if m and grande:
        alvo.append(("grande", p.replace("/api/clientes/1", f"/api/clientes/{grande}", 1)))


def medir(u):
    r = urllib.request.Request(base + u, headers={"Authorization": "Bearer " + tok})
    i = time.perf_counter()
    try:
        urllib.request.urlopen(r).read()
        s = 200
    except urllib.error.HTTPError as e:
        e.read()
        s = e.code
    return (time.perf_counter() - i) * 1000, s


res = collections.defaultdict(list)
for qual, p in alvo:
    primeira = medir(p)
    v = [primeira] + ([medir(p) for _ in range(2)] if primeira[0] < 2000 else [])
    rota = re.sub(r"/\d+", "/:id", p.split("?")[0]) + ("?" + re.sub(r"=[^&]+", "=…", p.split("?")[1]) if "?" in p else "")
    res[(qual, rota)].append((statistics.median(x for x, _ in v), v[0][1]))
for qual in ("demo", "grande"):
    linhas = sorted(((max(xs)[0], statistics.median(x[0] for x in xs), max(xs)[1], len(xs), r) for (q, r), xs in res.items() if q == qual), reverse=True)
    if linhas:
        print(f"--- {qual} (pior variação, mediana, status, nº de variações, rota)")
        for pior, med, s, n, r in linhas[:25]:
            print(f"{pior:8.1f} ms  {med:7.1f} ms  {s}  {n:3d}  {r}")
