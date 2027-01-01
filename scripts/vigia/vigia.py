"""Vigia semanal da lei (demanda V5): baixa cada fonte oficial das regras, guarda um resumo do texto
normativo e, na rodada seguinte, aponta o que mudou, quais regras dependem da fonte e as linhas novas.

    python3 -I scripts/vigia/vigia.py                      # roda, grava docs/regras/vigia.json e imprime o relatório
    python3 -I scripts/vigia/vigia.py --relatorio r.md     # o relatório também num arquivo (o workflow usa)
    python3 -I scripts/vigia/vigia.py --nao-gravar         # só compara, sem mexer no vigia.json

Fontes: os links de docs/regras/regras.json em sites do governo (gov.br, leg.br, jus.br) e as normas-chave e
listas de scripts/vigia/fontes.json. Do texto de cada página sai só a parte normativa (sem menu, cabeçalho e
rodapé, que mudam à toa). O vigia.json guarda, por fonte, o hash SHA-256 e o tamanho do texto, as datas e um
hash curto (6 letras) de cada linha, para apontar as linhas novas: o texto não é guardado. No relatório, cada
linha nova vem com o artigo ou anexo em que está.

Sai com 1 quando alguma fonte mudou (o workflow falha e mostra o relatório), 0 quando nada mudou. Fonte que
não abriu, ou que mostrou página de verificação de robô, não falha: aparece no relatório. A página de
verificação nunca é contornada. Só usa a biblioteca padrão do Python; não manda e-mail, mensagem nem commit.
"""
import argparse
import datetime
import hashlib
import html
import http.client
import json
import re
import sys
import time
import urllib.error
import urllib.request
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlsplit

RAIZ = Path(__file__).resolve().parents[2]
OFICIAIS = ("gov.br", "leg.br", "jus.br")
VERIFICACAO = re.compile(r"captcha|recaptcha|hcaptcha|cf-chl|challenge-platform|just a moment|verifique (que|se) você é humano|access denied|acesso negado", re.I)
INICIO_BLOCO = re.compile(r"^[\"“]?(Art\. ?\d|ANEXO\b|Anexo [IVXL]+\b|CAPÍTULO\b|TÍTULO\b|Seção [IVXL]+\b)")


class Texto(HTMLParser):
    """Texto visível, linha a linha. Com `alvo` (tag, atributo, valor), só o que está dentro do 1º elemento que casa."""

    QUEBRA = {"p", "br", "tr", "div", "li", "h1", "h2", "h3", "h4", "h5", "h6", "table", "section", "article"}

    def __init__(self, alvo=None):
        super().__init__(convert_charrefs=True)
        self.alvo, self.partes, self.pular, self.dentro, self.achou = alvo, [], 0, 0, False

    def handle_starttag(self, tag, attrs):
        if self.alvo and not self.achou and tag == self.alvo[0] and (self.alvo[1] is None or self.alvo[2] in (dict(attrs).get(self.alvo[1]) or "").split()):
            self.achou, self.dentro = True, 0
        if self.alvo and self.achou and self.dentro >= 0 and tag == self.alvo[0]:
            self.dentro += 1
        if tag in ("script", "style", "noscript", "template"):
            self.pular += 1
        if tag in self.QUEBRA:
            self.partes.append("\n")
        elif tag in ("td", "th"):
            self.partes.append(" | ")

    def handle_endtag(self, tag):
        if tag in ("script", "style", "noscript", "template"):
            self.pular = max(0, self.pular - 1)
        if self.alvo and self.achou and self.dentro > 0 and tag == self.alvo[0]:
            self.dentro -= 1
            if self.dentro == 0:
                self.dentro = -1  # acabou o elemento: o resto da página não entra

    def handle_data(self, data):
        if self.pular:
            return
        if self.alvo and not (self.achou and self.dentro > 0):
            return
        self.partes.append(data)

    def linhas(self):
        t = "".join(self.partes).replace("\xa0", " ").replace("\ufeff", "")
        out = []
        for linha in t.split("\n"):
            linha = re.sub(r"\s+", " ", linha).strip(" |")
            if linha:
                out.append(linha)
        return out


def visivel(pagina, alvo=None):
    p = Texto(alvo)
    p.feed(pagina)
    p.close()
    return p.linhas()


def entre(linhas, comeco, fim):
    """Linhas depois da primeira que casa `comeco` e antes da primeira que casa `fim` (as duas, regex)."""
    i = next((k for k, l in enumerate(linhas) if re.search(comeco, l)), None)
    if i is None:
        return []
    j = next((k for k in range(i + 1, len(linhas)) if re.search(fim, linhas[k])), len(linhas))
    return linhas[i + 1:j]


def extrair(url, pagina):
    """(tipo, linhas) do texto normativo da página. Lista vazia = não achou o texto."""
    host = urlsplit(url).hostname or ""
    if host.endswith("in.gov.br") and "/web/dou/" in url:
        return "norma", entre(visivel(pagina), r"^Órgão:", r"^Este conteúdo não substitui o publicado")
    if host == "legis.senado.leg.br":
        return "norma", entre(visivel(pagina), r"^Este texto não substitui o original publicado", r"ENGLISHESPAÑOLFRANÇAIS|^Senado Federal - Praça dos Três Poderes")
    if host.endswith("camara.leg.br") and "/legin/" in url:
        return "norma", entre(visivel(pagina), r"^(LEI|DECRETO|RESOLUÇÃO|EMENDA|MEDIDA PROVISÓRIA|INSTRUÇÃO)\b", r"^Este texto não substitui|^Publicação:")
    if host.endswith("gov.br"):
        for alvo in (("div", "id", "parent-fieldname-text"), ("div", "id", "content-core"), ("main", None, None), ("article", None, None)):
            linhas = visivel(pagina, alvo)
            if linhas:
                return "pagina", linhas
    linhas = visivel(pagina, ("main", None, None)) or visivel(pagina)
    return "pagina", linhas


def busca_dou(pagina, filtro):
    """Itens da busca do Diário Oficial (JSON dentro da página): 'dd/mm/aaaa | título | link', do mais novo
    (a busca pode mudar a ordem de uma vez para outra; a ordem por data e título não muda)."""
    m = re.search(r'<script id="_br_com_seatecnologia_in_buscadou_BuscaDouPortlet_params" type="application/json">(.*?)</script>', pagina, re.S)
    if not m:
        return []
    itens = []
    for x in json.loads(m.group(1)).get("jsonArray", []):
        titulo = re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", "", x.get("title", "")))).strip()
        if filtro.lower() in titulo.lower():
            itens.append(f"{x.get('pubDate', '')} | {titulo} | https://www.in.gov.br/web/dou/-/{x.get('urlTitle', '')}")
    data = lambda i: "".join(reversed(i.split(" | ")[0].split("/")))  # dd/mm/aaaa → aaaammdd
    return sorted(set(itens), key=lambda i: (data(i), i), reverse=True)


def onde(linhas):
    """Para cada linha, o artigo, anexo, capítulo ou seção em que ela está (o último começo visto)."""
    atual, out = "início", []
    for l in linhas:
        m = INICIO_BLOCO.match(l) and re.match(r"^[\"“]?(Art\. ?\d+[º°]?(-[A-Z])?|ANEXO [IVXL]+|Anexo [IVXL]+|CAPÍTULO [IVXL]+|TÍTULO [IVXL]+|Seção [IVXL]+)", l)
        if m:
            atual = m.group(1)
        out.append(atual)
    return out


def curto(linha):
    return resumo(linha)[:6]


def resumo(texto):
    return hashlib.sha256(texto.encode("utf-8")).hexdigest()


def baixar(url, tentativas=2):
    ped = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0", "Accept-Language": "pt-BR,pt;q=0.9"})
    erro = None
    for k in range(tentativas):
        try:
            with urllib.request.urlopen(ped, timeout=60) as r:
                corpo = r.read()
                return r.headers.get("content-type", ""), corpo, None
        except urllib.error.HTTPError as e:
            erro = f"HTTP {e.code}"
            if e.code < 500:
                break
        except (urllib.error.URLError, http.client.HTTPException, TimeoutError, OSError) as e:
            erro = f"{type(e).__name__}: {getattr(e, 'reason', e)}"
        if k + 1 < tentativas:
            time.sleep(5)
    return "", b"", erro


def fontes(regras, extras):
    """{url: {nome, regras, tipo, filtro}}: links oficiais de regras.json + normas-chave e listas de fontes.json."""
    por_url = {}
    for r in regras:
        for f in r.get("fontes", []):
            url = f.get("url", "").split("#")[0]
            host = urlsplit(url).hostname or ""
            if url and (f.get("tipo") == "oficial" or any(host == d or host.endswith("." + d) for d in OFICIAIS)):
                item = por_url.setdefault(url, {"nome": f.get("nome", url), "regras": set(), "tipo": "auto"})
                item["regras"].add(r["numero"])
    for grupo, tipo in (("normas", "auto"), ("listas", None)):
        for e in extras.get(grupo, []):
            item = por_url.setdefault(e["url"], {"nome": e["nome"], "regras": set(), "tipo": tipo or e.get("tipo", "auto")})
            item["nome"] = e["nome"]
            if tipo is None:
                item["tipo"], item["filtro"] = e.get("tipo", "auto"), e.get("filtro", "")
            item["regras"] |= set(e.get("regras", []))
            chaves = [c.lower() for c in e.get("chaves", [])]
            for r in regras:
                for f in r.get("fontes", []):
                    if f.get("url", "").split("#")[0] == e["url"] or any(c in f.get("nome", "").lower() for c in chaves):
                        item["regras"].add(r["numero"])
    for item in por_url.values():
        item["regras"] = sorted(item["regras"])
    return por_url


def ler(url, info, hoje):
    """Registro novo da fonte (sem comparar) e os blocos de texto de agora."""
    reg = {"nome": info["nome"], "regras": info["regras"], "conferido_em": hoje}
    tipo_http, corpo, erro = baixar(url)
    if erro:
        return {**reg, "estado": "nao_abriu", "erro": erro}, None
    if "pdf" in tipo_http.lower() or corpo[:5] == b"%PDF-":
        # sem biblioteca de PDF: o resumo é dos bytes (muda também se só o arquivo for regerado)
        return {**reg, "estado": "ok", "tipo": "pdf", "sha256": hashlib.sha256(corpo).hexdigest(), "tamanho": len(corpo)}, []
    pagina = corpo.decode("utf-8", errors="replace")
    if info["tipo"] == "busca_dou":
        itens = busca_dou(pagina, info.get("filtro", ""))
        if not itens:
            estado = "verificacao" if VERIFICACAO.search(pagina) else "sem_texto"
            return {**reg, "estado": estado, "erro": "a lista não veio na página"}, None
        texto = "\n".join(itens)
        return {**reg, "estado": "ok", "tipo": "lista", "sha256": resumo(texto), "tamanho": len(texto), "itens": itens}, itens
    tipo, linhas = extrair(url, pagina)
    texto = "\n".join(linhas)
    if len(texto) < 200:
        estado = "verificacao" if VERIFICACAO.search(pagina) else "sem_texto"
        return {**reg, "estado": estado, "erro": "a página abriu sem o texto esperado"}, None
    return {**reg, "estado": "ok", "tipo": tipo, "sha256": resumo(texto), "tamanho": len(texto),
            "linhas": "".join(sorted({curto(l) for l in linhas}))}, linhas


def comparar(antes, agora, linhas):
    """Quando o texto mudou: as linhas novas, cada uma com o artigo ou anexo em que está, e quantas saíram."""
    if agora.get("tipo") == "lista":
        velhos = set(antes.get("itens", []))
        return [("lista", i) for i in linhas if i not in velhos], 0
    if agora.get("tipo") == "pdf" or not linhas:
        return [], 0
    velhos = {antes.get("linhas", "")[k:k + 6] for k in range(0, len(antes.get("linhas", "")), 6)}
    novas = [(c, l) for c, l in zip(onde(linhas), linhas) if curto(l) not in velhos]
    return novas, len(velhos - {curto(l) for l in linhas})


def relatorio(hoje, linhas_mudou, primeira, falhas, iguais, total):
    r = [f"# Vigia da lei: {hoje}", "",
         f"{total} fontes: **{len(linhas_mudou)} mudaram**, {len(iguais)} sem mudança, {len(primeira)} lidas pela primeira vez, {len(falhas)} não abriram.", ""]
    if linhas_mudou:
        r += ["## Mudou (o job falha para alguém olhar)", ""]
        for nome, url, reg, ant, novas, sairam in linhas_mudou:
            r.append(f"### {nome}")
            r.append(f"- Link: {url}")
            r.append(f"- Regras que dependem: {', '.join(map(str, reg['regras'])) or 'nenhuma ligada'} (ver docs/piloto/regras-para-validar.md)")
            r.append(f"- Leitura anterior: {ant.get('conferido_em')}; tamanho {ant.get('tamanho')} → {reg.get('tamanho')}; hash {ant.get('sha256', '')[:12]} → {reg.get('sha256', '')[:12]}")
            if reg.get("tipo") == "lista":
                r.append(f"- Itens novos na lista ({len(novas)}):")
                r += [f"  - {i}" for _, i in novas[:20]]
            elif reg.get("tipo") == "pdf":
                r.append("- PDF: só os bytes são comparados. Abra o arquivo e compare com a leitura anterior.")
            else:
                r.append(f"- Linhas novas ou alteradas: {len(novas)}; linhas que saíram ou mudaram: {sairam}. As novas, com o lugar:")
                for c, l in novas[:25]:
                    r.append(f"  - **{c}**: {l if len(l) <= 400 else l[:400] + ' [...]'}")
                if len(novas) > 25:
                    r.append(f"  - (mais {len(novas) - 25} linhas: abra o link)")
                if not novas:
                    r.append("  - nenhuma linha nova: só saíram linhas ou mudou a ordem")
            r.append("")
    if falhas:
        r += ["## Não abriram (não falha o job; tente de novo ou abra à mão)", ""]
        r += [f"- {nome}: {reg.get('erro', reg['estado'])} ({url})" + (" **página de verificação de robô: não contornada**" if reg["estado"] == "verificacao" else "") for nome, url, reg in falhas]
        r.append("")
    if primeira:
        r += ["## Lidas pela primeira vez (sem comparação)", ""] + [f"- {nome} ({url})" for nome, url in primeira] + [""]
    if not linhas_mudou:
        r += ["Nada mudou nas fontes que abriram.", ""]
    return "\n".join(r)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--estado", default=str(RAIZ / "docs/regras/vigia.json"))
    ap.add_argument("--regras", default=str(RAIZ / "docs/regras/regras.json"))
    ap.add_argument("--fontes", default=str(RAIZ / "scripts/vigia/fontes.json"))
    ap.add_argument("--relatorio")
    ap.add_argument("--hoje", default=datetime.date.today().isoformat())
    ap.add_argument("--nao-gravar", action="store_true")
    ap.add_argument("--pausa", type=float, default=1.0, help="segundos entre uma página e outra")
    a = ap.parse_args()

    regras = json.loads(Path(a.regras).read_text(encoding="utf-8"))["regras"]
    extras = json.loads(Path(a.fontes).read_text(encoding="utf-8"))
    caminho = Path(a.estado)
    estado = json.loads(caminho.read_text(encoding="utf-8")) if caminho.exists() else {"fontes": {}}
    antigas = estado.get("fontes", {})
    lista = fontes(regras, extras)

    novas, mudou, primeira, falhas, iguais = {}, [], [], [], []
    for k, (url, info) in enumerate(sorted(lista.items())):
        if k:
            time.sleep(a.pausa)
        ant = antigas.get(url, {})
        try:
            reg, linhas = ler(url, info, a.hoje)
        except Exception as e:  # uma fonte com defeito não derruba a rodada
            reg, linhas = {"nome": info["nome"], "regras": info["regras"], "estado": "nao_abriu", "erro": f"{type(e).__name__}: {e}"}, None
        if reg["estado"] != "ok":
            falhas.append((info["nome"], url, reg))
            # guarda a última leitura boa, para comparar quando voltar a abrir
            novas[url] = {**{k2: v for k2, v in ant.items() if k2 not in ("estado", "erro")}, **{k2: reg[k2] for k2 in ("nome", "regras")},
                          "estado": reg["estado"], "erro": reg.get("erro"), "tentou_em": a.hoje}
            continue
        reg["lido_desde"] = ant.get("lido_desde") or a.hoje
        reg["mudou_em"] = ant.get("mudou_em")
        if not ant.get("sha256"):
            primeira.append((info["nome"], url))
        elif ant["sha256"] != reg["sha256"]:
            linhas_novas, sairam = comparar(ant, reg, linhas)
            if reg.get("tipo") == "lista" and not linhas_novas:
                iguais.append(info["nome"])  # só saíram itens antigos do fim da lista
            else:
                reg["mudou_em"] = a.hoje
                mudou.append((info["nome"], url, reg, ant, linhas_novas, sairam))
        else:
            iguais.append(info["nome"])
        novas[url] = reg

    texto = relatorio(a.hoje, mudou, primeira, falhas, iguais, len(lista))
    print(texto)
    if a.relatorio:
        Path(a.relatorio).write_text(texto + "\n", encoding="utf-8")
    if not a.nao_gravar:
        saida = {"sobre": "Resumo do texto normativo de cada fonte, gravado por scripts/vigia/vigia.py. Como ler: docs/regras/vigia.md.",
                 "rodada": a.hoje, "fontes": dict(sorted(novas.items()))}
        caminho.write_text(json.dumps(saida, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    return 1 if mudou else 0


if __name__ == "__main__":
    sys.exit(main())
