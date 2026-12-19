"""Mede latência HTTP (p50/p95) de endpoints da Ledvia."""
import json, statistics, sys, time, urllib.request
base, cli, reps = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
def t(metodo, url, corpo=None):
    r = urllib.request.Request(base + url, method=metodo, data=json.dumps(corpo).encode() if corpo else None, headers={"Content-Type": "application/json"})
    i = time.perf_counter(); urllib.request.urlopen(r).read(); return (time.perf_counter() - i) * 1000
out = {}
for nome, m, u, c in [("painel (resumo)", "GET", f"/api/clientes/{cli}/resumo?competencia=2026-11", None),
                      ("FP&A (leitura)", "GET", f"/api/clientes/{cli}/fpa?competencia=2026-11", None),
                      ("fechamento (regras)", "POST", f"/api/clientes/{cli}/fechamentos", {"competencia": "2026-11"})]:
    v = sorted(t(m, u, c) for _ in range(reps if nome != "fechamento (regras)" else max(3, reps // 4)))
    out[nome] = (statistics.median(v), v[int(len(v) * 0.95) - 1] if len(v) > 1 else v[0])
for k, (p50, p95) in out.items(): print(f"{k:22s} p50 {p50:8.1f} ms   p95 {p95:8.1f} ms")
