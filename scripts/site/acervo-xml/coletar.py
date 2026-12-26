#!/usr/bin/env python3
"""Coleta XML fiscais publicados em repositórios abertos (busca de código do GitHub).
Uso: coletar.py <pasta-acervo> [consulta ...]. Grava <acervo>/<grupo>/<n>.xml e manifesto.json."""
import json, os, subprocess, sys, time, urllib.request, hashlib

ACERVO = sys.argv[1]
CONSULTAS = {
    "nfe": ['nfeProc infProt extension:xml', 'nfeProc "versao=\\"4.00\\"" extension:xml', 'procNFe protNFe extension:xml'],
    "nfe_antiga": ['infNFe "<dEmi>" extension:xml'],
    "nfce": ['"<mod>65</mod>" nfeProc extension:xml'],
    "evento_nfe": ['procEventoNFe 110111 extension:xml', 'procEventoNFe 110110 extension:xml', 'retCancNFe infCanc extension:xml'],
    "nfse_nacional": ['"sped.fazenda.gov.br/nfse" infNFSe extension:xml', '"sped.fazenda.gov.br/nfse" infDPS extension:xml'],
    "evento_nfse_nacional": ['"sped.fazenda.gov.br/nfse" e101101 extension:xml'],
    "abrasf": ['CompNfse InfNfse extension:xml', 'ConsultarNfseResposta CompNfse extension:xml', 'ConsultarLoteRpsResposta CompNfse extension:xml', 'GerarNfseResposta CompNfse extension:xml', 'ListaNfse CompNfse extension:xml'],
    "abrasf_cancelamento": ['NfseCancelamento CompNfse extension:xml'],
    "abrasf_substituicao": ['NfseSubstituicao extension:xml', 'SubstituicaoNfse NfseSubstituidora extension:xml'],
    "ginfes": ['ginfes CompNfse extension:xml'],
    "betha": ['betha CompNfse extension:xml'],
    "issnet": ['issnetonline CompNfse extension:xml'],
    "sp_paulistana": ['"prefeitura.sp.gov.br/nfe" ChaveNFe extension:xml', 'RetornoConsulta NumeroNFe ValorServicos extension:xml'],
    "ipm": ['numero_nfse valor_total prestador extension:xml'],
    "dsf": ['ConsultarNotaResposta NumeroNota extension:xml', 'RetornoConsultaNota extension:xml'],
    "outras_nfse": ['tcNfse ValorServicos extension:xml', 'nfse "ValorServicos" "CnpjPrestador" extension:xml', '"<nfse>" "<valor_servicos>" extension:xml'],
    "cte": ['cteProc infCte extension:xml'],
}
grupos = sys.argv[2:] or list(CONSULTAS)
man_path = os.path.join(ACERVO, "manifesto.json")
manifesto = json.load(open(man_path)) if os.path.exists(man_path) else []
vistos = {m["sha256"] for m in manifesto}
urls = {m["url"] for m in manifesto}

def busca(q, pagina):
    for tent in range(4):
        r = subprocess.run(["gh", "api", "-X", "GET", "search/code", "-f", f"q={q}", "-f", "per_page=50", "-f", f"page={pagina}"], capture_output=True, text=True)
        if r.returncode == 0:
            return json.loads(r.stdout).get("items", [])
        if "rate limit" in r.stderr.lower() or "403" in r.stderr:
            time.sleep(30 * (tent + 1)); continue
        print("  erro busca", r.stderr[:200], file=sys.stderr); return []
    return []

for g in grupos:
    os.makedirs(os.path.join(ACERVO, g), exist_ok=True)
    for q in CONSULTAS[g]:
        for pagina in (1, 2):
            itens = busca(q, pagina)
            print(f"{g} | {q} | p{pagina}: {len(itens)}", flush=True)
            for it in itens:
                repo, caminho = it["repository"]["full_name"], it["path"]
                ref = it["url"].split("ref=")[-1]
                url = f"https://raw.githubusercontent.com/{repo}/{ref}/{urllib.request.quote(caminho)}"
                if url in urls: continue
                try:
                    dados = urllib.request.urlopen(url, timeout=30).read(3_000_000)
                except Exception as e:
                    print("  falhou", url, e, file=sys.stderr); continue
                h = hashlib.sha256(dados).hexdigest()
                urls.add(url)
                if h in vistos: continue
                vistos.add(h)
                nome = f"{g}/{len([m for m in manifesto if m['grupo'] == g]):04d}.xml"
                open(os.path.join(ACERVO, nome), "wb").write(dados)
                manifesto.append({"arquivo": nome, "grupo": g, "consulta": q, "repo": repo, "caminho": caminho, "url": url, "sha256": h, "bytes": len(dados)})
            json.dump(manifesto, open(man_path, "w"), indent=1, ensure_ascii=False)
            time.sleep(7)
            if len(itens) < 50: break
print("total", len(manifesto))
