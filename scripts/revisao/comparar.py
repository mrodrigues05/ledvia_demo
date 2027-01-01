"""Lança os casos de casos.json num back-end de verdade e compara o DAS ao centavo.

    BACKEND=caminho/do/backend python3 scripts/revisao/comparar.py [parte do grupo ou do id]

Sobe o servidor em banco novo, sem IA e sem agendador, e encerra só esse processo.
Sai com 0 se tudo bate e 1 se há diferença. Variáveis: PORT (4951), FRONTEND_DIST.
"""
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from decimal import Decimal
from pathlib import Path

AQUI = Path(__file__).resolve().parent
PORTA = os.environ.get("PORT", "4951")
BASE = f"http://127.0.0.1:{PORTA}/api"
token = None


def api(metodo, caminho, corpo=None, arquivos=None):
    cab = {"authorization": f"Bearer {token}"} if token else {}
    dados = None
    if arquivos:
        lim = "limite-da-revisao"
        cab["content-type"] = f"multipart/form-data; boundary={lim}"
        dados = b"".join(
            f'--{lim}\r\nContent-Disposition: form-data; name="arquivo"; filename="{n}"\r\nContent-Type: application/octet-stream\r\n\r\n'.encode() + c + b"\r\n"
            for n, c in arquivos) + f"--{lim}--\r\n".encode()
    elif corpo is not None:
        cab["content-type"] = "application/json"
        dados = json.dumps(corpo).encode()
    ped = urllib.request.Request(BASE + caminho, data=dados, headers=cab, method=metodo)
    try:
        with urllib.request.urlopen(ped, timeout=30) as r:
            t = r.read()
    except urllib.error.HTTPError as e:
        raise RuntimeError(f"{metodo} {caminho}: {e.code} {e.read()[:300].decode()}") from None
    return json.loads(t, parse_float=Decimal) if t else None


def reais(c):
    return f"{c // 100}.{c % 100:02d}"


def cent(v):
    return int((Decimal(v) * 100).to_integral_value())


def planilha(c):
    out = ["Data;Descrição;Categoria;Tipo;Valor"]
    for i, (mes, nat, cat, v) in enumerate(c["lancamentos"]):
        entra = nat == "venda" or (nat == "nao_receita") or cat == "Devolução de compras"
        out.append(f"{mes}-10;Linha {i + 1};{cat};{'receita' if entra else 'despesa'};{reais(v).replace('.', ',')}")
    return "\n".join(out).encode()


# ---------- notas ----------
# tipo -> (CFOP, CSOSN, CST de PIS/Cofins, NCM, modelo)
NFE = {
    "revenda": ("5102", "102", "49", "39241000", 55),
    "revenda_st": ("5405", "500", "49", "39241000", 55),
    "revenda_monofasica": ("5102", "102", "04", "33051000", 55),
    "revenda_st_monofasica": ("5405", "500", "04", "33051000", 55),
    "bebida_fria_cst06": ("5102", "102", "06", "22021000", 65),
    "cesta_basica_cst06": ("5102", "102", "06", "10063021", 65),
    "monofasico_cst_comum": ("5102", "102", "49", "33051000", 55),
    "producao": ("5101", "101", "49", "39241000", 55),
    "exportacao_revenda": ("7102", "300", "49", "39241000", 55),
    "exportacao_producao": ("7101", "300", "49", "39241000", 55),
    "revenda_cst60": ("5405", "60", "49", "39241000", 55),
    "revenda_cst05": ("5102", "102", "05", "33051000", 55),
    "fim_exportacao": ("5502", "300", "49", "39241000", 55),
}
OUTRO = "44555666000199"  # dígito errado de propósito


def xml_nfe(cnpj, chave, mes, tipo, valor):
    devolve = tipo.startswith("devolucao:")
    cfop, csosn, cst, ncm, mod = NFE[tipo.split(":")[-1]]
    if devolve:
        cfop = {"5102": "1202", "5405": "1411"}[cfop]
    g_icms = {"101": "ICMSSN101", "102": "ICMSSN102", "300": "ICMSSN102", "500": "ICMSSN500", "60": "ICMS60"}[csosn]
    campo = "CST" if csosn == "60" else "CSOSN"

    def contrib(t):
        g = {"49": "Outr", "04": "NT", "05": "Outr", "06": "NT"}[cst]
        extra = f"<vBC>0.00</vBC><p{t}>0.00</p{t}><v{t}>0.00</v{t}>" if g == "Outr" else ""
        return f"<{t}><{t}{g}><CST>{cst}</CST>{extra}</{t}{g}></{t}>"
    dest = f"<dest><CNPJ>{OUTRO}</CNPJ><xNome>Mercado Beta Ltda</xNome></dest>" if mod == 55 else ""
    v = reais(valor)
    return (
        f'<?xml version="1.0" encoding="UTF-8"?><nfeProc xmlns="http://www.portalfiscal.inf.br/nfe" versao="4.00"><NFe><infNFe Id="NFe{chave}" versao="4.00">'
        f"<ide><cUF>35</cUF><mod>{mod}</mod><serie>1</serie><nNF>{int(chave[-9:])}</nNF><dhEmi>{mes}-10T10:00:00-03:00</dhEmi><tpNF>{0 if devolve else 1}</tpNF>"
        f"<tpAmb>1</tpAmb><finNFe>{4 if devolve else 1}</finNFe></ide><emit><CNPJ>{cnpj}</CNPJ><xNome>Empresa de Teste</xNome></emit>{dest}"
        f'<det nItem="1"><prod><cProd>1</cProd><xProd>Produto de teste</xProd><NCM>{ncm}</NCM><CFOP>{cfop}</CFOP><vProd>{v}</vProd><indTot>1</indTot></prod>'
        f"<imposto><ICMS><{g_icms}><orig>0</orig><{campo}>{csosn}</{campo}></{g_icms}></ICMS>{contrib('PIS')}{contrib('COFINS')}</imposto></det>"
        f"<total><ICMSTot><vProd>{v}</vProd><vNF>{v}</vNF></ICMSTot></total></infNFe></NFe>"
        f'<protNFe versao="4.00"><infProt><chNFe>{chave}</chNFe><cStat>100</cStat></infProt></protNFe></nfeProc>').encode()


def xml_nfse(cnpj, chave, mes, valor, retido):
    trib = f"<trib><tribMun><tribISSQN>1</tribISSQN><tpRetISSQN>{2 if retido else 1}</tpRetISSQN></tribMun></trib>"
    return (
        '<?xml version="1.0" encoding="UTF-8"?><NFSe xmlns="http://www.sped.fazenda.gov.br/nfse" versao="1.00">'
        f'<infNFSe Id="NFS{chave}"><nNFSe>{int(chave[-9:])}</nNFSe><emit><CNPJ>{cnpj}</CNPJ><xNome>Empresa de Teste</xNome></emit>'
        f'<DPS versao="1.00"><infDPS Id="DPS{chave}"><tpAmb>1</tpAmb><dhEmi>{mes}-10T09:00:00-03:00</dhEmi><dCompet>{mes}-10</dCompet>'
        f"<prest><CNPJ>{cnpj}</CNPJ></prest><toma><CNPJ>{OUTRO}</CNPJ><xNome>Mercado Beta Ltda</xNome></toma>"
        f"<serv><cServ><xDescServ>Projeto</xDescServ></cServ></serv><valores><vServPrest><vServ>{reais(valor)}</vServ></vServPrest>{trib}</valores>"
        "</infDPS></DPS></infNFSe></NFSe>").encode()


def xml_abrasf(cnpj, numero, mes, valor):
    return (
        '<?xml version="1.0" encoding="UTF-8"?><ConsultarNfseResposta xmlns="http://www.abrasf.org.br/nfse.xsd"><ListaNfse><CompNfse>'
        f'<Nfse versao="2.04"><InfNfse Id="n{numero}"><Numero>{numero}</Numero><DataEmissao>{mes}-10T15:00:00</DataEmissao>'
        f"<PrestadorServico><IdentificacaoPrestador><CpfCnpj><Cnpj>{cnpj}</Cnpj></CpfCnpj></IdentificacaoPrestador><RazaoSocial>Empresa de Teste</RazaoSocial></PrestadorServico>"
        f"<DeclaracaoPrestacaoServico><InfDeclaracaoPrestacaoServico><Competencia>{mes}-10</Competencia><Servico><Valores><ValorServicos>{reais(valor)}</ValorServicos></Valores>"
        f"<IssRetido>1</IssRetido></Servico><Prestador><CpfCnpj><Cnpj>{cnpj}</Cnpj></CpfCnpj></Prestador><TomadorServico><RazaoSocial>Mercado Beta Ltda</RazaoSocial></TomadorServico>"
        "</InfDeclaracaoPrestacaoServico></DeclaracaoPrestacaoServico></InfNfse></Nfse></CompNfse></ListaNfse></ConsultarNfseResposta>").encode()


def notas(c, cnpj):
    out = []
    for i, (mes, tipo, valor) in enumerate(c["notas"], 1):
        n = int(c["id"]) * 100 + i
        if tipo.endswith("abrasf"):
            x = xml_abrasf(cnpj, n, mes, valor)
        elif tipo.startswith("servico"):
            x = xml_nfse(cnpj, f"35503082{n:042d}", mes, valor, tipo == "servico_iss_retido")
        else:
            x = xml_nfe(cnpj, f"3526{n:040d}", mes, tipo, valor)
        out.append((f"{c['id']}-{i}.xml", x))
    return out


SEGMENTO = {"I": "Comércio varejista", "II": "Indústria", "III": "Serviços", "IV": "Serviços", "V": "Serviços"}


def rodar(c):
    cnpj = f"11{int(c['id']):06d}000100"
    cli = api("POST", "/clientes", {"nome": f"Caso {c['id']}", "cnpj": cnpj, "regime_tributario": "simples_nacional", "segmento": SEGMENTO[c["anexo"]]})["id"]
    api("PUT", f"/clientes/{cli}/tributacao", {"anexo_simples": c["anexo"], "fator_r": c["fator_r"]})
    api("POST", f"/clientes/{cli}/arquivos", arquivos=[("caso.csv", planilha(c))])
    if c.get("notas"):
        api("POST", f"/clientes/{cli}/arquivos", arquivos=notas(c, cnpj))
    pa = c["competencia"]
    s = api("GET", f"/clientes/{cli}/simples?competencia={pa}")
    veio = {"simples": {"rbt12_centavos": cent(s["rbt12"]), "meses_base": s["meses_base"], "anexo_aplicado": s["anexo_aplicado"], "faixa": s["faixa"],
                        "receita_centavos": cent(s["receita_mes"]), "das_centavos": cent(s["das_estimado"])}}
    if s.get("fator_r") is not None:
        veio["simples"]["fator_r"] = s["fator_r"]["razao"]
    bruto = {"simples": s}
    if "reforma" in c["esperado"]:
        # item 22: simulação de 2027 com 100% das vendas a empresas; o crédito "no DAS" é a parte de CBS + IBS
        f = api("GET", f"/clientes/{cli}/reforma?competencia={pa}&b2b=100")
        bruto["reforma"] = f
        veio["reforma"] = {"faixa": f["faixa"], "das12_centavos": cent(f["dentro"]["custo_empresa"]), "no_das_centavos": cent(f["dentro"]["credito_clientes"])}
    if c.get("notas"):
        p = api("GET", f"/clientes/{cli}/simples/separado?competencia={pa}")
        bruto["separado"] = p and p["mes"]
        m = p and p["mes"]
        por = {}
        for k in (m or {}).get("classes", []):
            for t in k["fora"]:
                nome = "PIS" if t["tributo"].startswith("PIS") else t["tributo"].capitalize() if t["tributo"].upper() == "COFINS" else t["tributo"]
                if t["centavos"]:
                    por[nome] = por.get(nome, 0) + t["centavos"]
        veio["separado"] = m and {**{k: m[k] for k in ("cheio_centavos", "fora_centavos", "separado_centavos")}, "por_tributo": dict(sorted(por.items()))}
    return veio, bruto


def diferencas(esperado, veio):
    d = []
    for parte, e in esperado.items():
        v = veio.get(parte)
        for k, x in e.items():
            y = v.get(k) if v else None
            if k == "fator_r":
                if y is None or abs(Decimal(x) - Decimal(y)) > Decimal("0.0001"):
                    d.append((f"{parte}.{k}", x, y))
            elif x != y:
                d.append((f"{parte}.{k}", x, y))
    return d


def main():
    global token
    binario = os.environ.get("BACKEND")
    if not binario or not Path(binario).exists():
        sys.exit("informe BACKEND=caminho do back-end já compilado")
    filtro = sys.argv[1] if len(sys.argv) > 1 else ""
    casos = [c for c in json.loads((AQUI / "casos.json").read_text(encoding="utf-8")) if filtro in c["grupo"] or filtro == c["id"]]
    pasta = tempfile.mkdtemp(prefix="ledvia-r1-")
    log = open(f"{pasta}/servidor.log", "w")
    proc = subprocess.Popen([os.path.abspath(binario)], cwd=pasta, stdout=log, stderr=log, env={
        "PATH": os.environ["PATH"], "HOME": pasta, "AGENDADOR": "desligado", "PORT": PORTA, "ANTHROPIC_API_KEY": "",
        "DATABASE_URL": f"sqlite://{pasta}/a.db?mode=rwc", "FRONTEND_DIST": os.environ.get("FRONTEND_DIST", str(AQUI.parents[1] / "frontend/dist"))})
    inicio = time.time()
    saida, iguais_das = [], 0
    try:
        for _ in range(300):
            if proc.poll() is not None:
                sys.exit(f"o back-end não subiu; veja {pasta}/servidor.log")
            try:
                api("GET", "/saude")
                break
            except (OSError, RuntimeError):
                time.sleep(0.1)
        token = api("POST", "/configuracao-inicial", {"escritorio": "Escritório de Teste", "nome": "Pessoa de Teste", "email": "teste@teste.example", "senha": "senha-de-teste-1"})["token"]
        for c in casos:
            try:
                veio, bruto = rodar(c)
                d = diferencas(c["esperado"], veio)
            except RuntimeError as e:
                # acima de R$ 4,8 milhões o certo é recusar, dizendo o limite
                recusa = "recusado" in c["esperado"]["simples"] and "passa do limite" in str(e)
                veio, bruto, d = {}, {}, [] if recusa else [("erro", "", str(e))]
            # o aviso que o caso pede (V8: "Olhe aqui" da devolução de 2027 sobre venda de 2026)
            if c.get("aviso") and bruto and not any(a.startswith(c["aviso"]) for a in bruto["simples"].get("avisos", [])):
                d.append(("simples.avisos", c["aviso"], "sem o aviso"))
            iguais_das += not any(k in ("erro", "simples.das_centavos", "separado.separado_centavos") for k, _, _ in d)
            if d:
                bate_lei = "esperado_lei" in c and veio and not diferencas(c["esperado_lei"], veio)
                print(f"{c['id']} {c['grupo']}: {c['nome']}" + ("  [bate com esperado_lei]" if bate_lei else ""))
                for k, x, y in d:
                    print(f"      {k}: conta {x} | sistema {y}")
            saida.append({"id": c["id"], "diferencas": d, "sistema": bruto})
    finally:
        proc.terminate()
        proc.wait(10)
    Path(pasta, "resultado.json").write_text(json.dumps(saida, ensure_ascii=False, indent=1, default=str), encoding="utf-8")
    ruins = sum(bool(s["diferencas"]) for s in saida)
    print(f"{len(casos)} casos em {time.time() - inicio:.0f} s: {len(casos) - ruins} iguais em tudo, {iguais_das} com o DAS igual ao centavo. Detalhe em {pasta}/resultado.json")
    sys.exit(1 if ruins else 0)


if __name__ == "__main__":
    main()
