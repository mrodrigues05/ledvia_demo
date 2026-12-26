#!/usr/bin/env python3
"""Gera notas fiscais fictícias para testar a calculadora da decisão de março.

Os CNPJ e CPF têm o dígito verificador errado de propósito: não coincidem com
nenhum documento real. Uso: gerar-notas-teste.py <pasta de saída>

Cria em <saída>:
  carteira.zip   notas da Comércio Alfa (NF-e, NFC-e, cancelamento, devolução,
                 remessa, compras de um fornecedor) e um delta.zip dentro dele com
                 as NFS-e da Studio Delta (padrão nacional e ABRASF)
  avulsas/       uma nota repetida, uma de homologação e uma carta de correção
  modelo.csv     a mesma ideia em planilha, para uma terceira empresa
  volume.zip     20 mil NF-e de 40 empresas (passa pela leitura em paralelo)
  esperado.json  os totais que a página deve mostrar
"""
import io
import json
import random
import sys
import zipfile
from pathlib import Path


def dv_errado(base, pesos_list):
    num = base
    for pesos in pesos_list:
        s = sum(int(d) * p for d, p in zip(num, pesos))
        r = s % 11
        dv = 0 if r < 2 else 11 - r
        num += str((dv + 1) % 10)  # dígito errado: documento que não existe
    return num


def cnpj(base12):
    return dv_errado(base12, [[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2], [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]])


def cpf(base9):
    return dv_errado(base9, [list(range(10, 1, -1)), list(range(11, 1, -1))])


ALFA = (cnpj("112223330001"), "Comércio Alfa Ltda")
BETA = (cnpj("445556660001"), "Mercado Beta Ltda")
GAMA = (cnpj("778889990001"), "Atacado Gama Ltda")
DELTA = (cnpj("223334440001"), "Studio Delta Projetos Ltda")
EPSILON = (cnpj("556667770001"), "Construtora Épsilon S.A.")
PESSOA = (cpf("123456789"), "Ana Pereira")
PESSOA2 = (cpf("987654321"), "Bruno Lima")

seq = [0]


def chave44():
    seq[0] += 1
    return f"3526{seq[0]:040d}"


def doc_xml(d):
    return f"<CNPJ>{d}</CNPJ>" if len(d) == 14 else f"<CPF>{d}</CPF>"


def nfe(emit, dest, data, itens, mod=55, tpnf=1, tpamb=1, chave=None, encoding="UTF-8", total_errado=False):
    """total_errado: o bloco ICMSTot não fecha com os itens (a Sefaz recusaria; o diagnóstico acusa)."""
    chave = chave or chave44()
    dets = "".join(
        f'<det nItem="{i + 1}"><prod><cProd>{i + 1}</cProd><xProd>Item {i + 1}</xProd><CFOP>{cfop}</CFOP>'
        f"<vProd>{v:.2f}</vProd>{f'<vDesc>{desc:.2f}</vDesc>' if desc else ''}{f'<vFrete>{fr:.2f}</vFrete>' if fr else ''}</prod><imposto/></det>"
        for i, (cfop, v, desc, fr) in enumerate(itens)
    )
    destxml = f"<dest>{doc_xml(dest[0])}<xNome>{dest[1]}</xNome></dest>" if dest else ""
    vprod = sum(v for _, v, _, _ in itens) + (10 if total_errado else 0)
    vdesc = sum(d for _, _, d, _ in itens)
    vfrete = sum(f for _, _, _, f in itens)
    total = (
        f"<total><ICMSTot><vProd>{vprod:.2f}</vProd><vFrete>{vfrete:.2f}</vFrete><vSeg>0.00</vSeg>"
        f"<vDesc>{vdesc:.2f}</vDesc><vOutro>0.00</vOutro><vNF>{vprod - vdesc + vfrete:.2f}</vNF></ICMSTot></total>"
    )
    xml = (
        f'<?xml version="1.0" encoding="{encoding}"?>'
        f'<nfeProc xmlns="http://www.portalfiscal.inf.br/nfe" versao="4.00"><NFe><infNFe Id="NFe{chave}" versao="4.00">'
        f"<ide><cUF>35</cUF><mod>{mod}</mod><serie>1</serie><nNF>{seq[0]}</nNF><dhEmi>{data}T10:00:00-03:00</dhEmi>"
        f"<tpNF>{tpnf}</tpNF><tpAmb>{tpamb}</tpAmb><finNFe>1</finNFe></ide>"
        f"<emit>{doc_xml(emit[0])}<xNome>{emit[1]}</xNome></emit>{destxml}{dets}{total}</infNFe></NFe>"
        f'<protNFe versao="4.00"><infProt><chNFe>{chave}</chNFe><cStat>100</cStat></infProt></protNFe></nfeProc>'
    )
    return chave, xml.encode("latin-1" if encoding.upper() == "ISO-8859-1" else "utf-8")


def cancelamento(chave):
    return (
        '<?xml version="1.0" encoding="UTF-8"?><procEventoNFe xmlns="http://www.portalfiscal.inf.br/nfe" versao="1.00">'
        f'<evento versao="1.00"><infEvento Id="ID110111{chave}01"><chNFe>{chave}</chNFe><tpEvento>110111</tpEvento>'
        "<detEvento><descEvento>Cancelamento</descEvento></detEvento></infEvento></evento></procEventoNFe>"
    ).encode()


def carta_correcao(chave):
    return (
        '<?xml version="1.0" encoding="UTF-8"?><procEventoNFe xmlns="http://www.portalfiscal.inf.br/nfe" versao="1.00">'
        f'<evento versao="1.00"><infEvento Id="ID110110{chave}01"><chNFe>{chave}</chNFe><tpEvento>110110</tpEvento>'
        "</infEvento></evento></procEventoNFe>"
    ).encode()


def nfse_nacional(prest, toma, data, valor, n):
    ch = f"35503082{n:042d}"
    tomaxml = f"<toma>{doc_xml(toma[0])}<xNome>{toma[1]}</xNome></toma>"
    xml = (
        '<?xml version="1.0" encoding="UTF-8"?><NFSe xmlns="http://www.sped.fazenda.gov.br/nfse" versao="1.00">'
        f'<infNFSe Id="NFS{ch}"><nNFSe>{n}</nNFSe><emit><CNPJ>{prest[0]}</CNPJ><xNome>{prest[1]}</xNome></emit>'
        f'<DPS versao="1.00"><infDPS Id="DPS{ch}"><tpAmb>1</tpAmb><dhEmi>{data}T09:00:00-03:00</dhEmi><dCompet>{data}</dCompet>'
        f"<prest><CNPJ>{prest[0]}</CNPJ></prest>{tomaxml}<serv><cServ><xDescServ>Projeto</xDescServ></cServ></serv>"
        f"<valores><vServPrest><vServ>{valor:.2f}</vServ></vServPrest></valores></infDPS></DPS></infNFSe></NFSe>"
    )
    return ch, xml.encode()


def nfse_cancelamento(ch):
    return (
        '<?xml version="1.0" encoding="UTF-8"?><evento xmlns="http://www.sped.fazenda.gov.br/nfse" versao="1.00">'
        f'<infEvento Id="EVT{ch}"><pedRegEvento><infPedReg Id="PRE{ch}101101"><tpAmb>1</tpAmb><chNFSe>{ch}</chNFSe>'
        "<e101101><xDesc>Cancelamento de NFS-e</xDesc><cMotivo>1</cMotivo></e101101></infPedReg></pedRegEvento></infEvento></evento>"
    ).encode()


def nfse_abrasf(prest, toma_nome, data, valor, numero, substitui=None, substituida_por=None):
    """substitui: número da nota que esta substitui; substituida_por: a que substituiu esta."""
    xml = (
        '<?xml version="1.0" encoding="UTF-8"?><ConsultarNfseResposta xmlns="http://www.abrasf.org.br/nfse.xsd"><ListaNfse><CompNfse>'
        f'<Nfse versao="2.04"><InfNfse Id="n{numero}"><Numero>{numero}</Numero><DataEmissao>{data}T15:00:00</DataEmissao>'
        + (f"<NfseSubstituida>{substitui}</NfseSubstituida>" if substitui else "")
        + f"<PrestadorServico><IdentificacaoPrestador><CpfCnpj><Cnpj>{prest[0]}</Cnpj></CpfCnpj></IdentificacaoPrestador>"
        f"<RazaoSocial>{prest[1]}</RazaoSocial></PrestadorServico><DeclaracaoPrestacaoServico><InfDeclaracaoPrestacaoServico>"
        f"<Servico><Valores><ValorServicos>{valor:.2f}</ValorServicos></Valores></Servico>"
        f"<Prestador><CpfCnpj><Cnpj>{prest[0]}</Cnpj></CpfCnpj></Prestador>"
        f"<TomadorServico><RazaoSocial>{toma_nome}</RazaoSocial></TomadorServico>"
        "</InfDeclaracaoPrestacaoServico></DeclaracaoPrestacaoServico></InfNfse></Nfse>"
        + (f"<NfseSubstituicao><SubstituicaoNfse><NfseSubstituidora>{substituida_por}</NfseSubstituidora></SubstituicaoNfse></NfseSubstituicao>" if substituida_por else "")
        + "</CompNfse></ListaNfse></ConsultarNfseResposta>"
    )
    return xml.encode()


def dps_sozinha(prest, data, valor):
    """O pedido de nota (DPS) sem a NFS-e emitida: não é venda."""
    return (
        '<?xml version="1.0" encoding="UTF-8"?><DPS xmlns="http://www.sped.fazenda.gov.br/nfse" versao="1.00">'
        f'<infDPS Id="DPS1"><tpAmb>1</tpAmb><dhEmi>{data}T09:00:00-03:00</dhEmi><prest><CNPJ>{prest[0]}</CNPJ></prest>'
        f"<valores><vServPrest><vServ>{valor:.2f}</vServ></vServPrest></valores></infDPS></DPS>"
    ).encode()


def cte(emit, chave_nfe):
    """CT-e (frete) que cita uma NF-e: não pode virar nota de venda."""
    return (
        '<?xml version="1.0" encoding="UTF-8"?><cteProc xmlns="http://www.portalfiscal.inf.br/cte" versao="4.00"><CTe>'
        f'<infCte Id="CTe1" versao="4.00"><ide><mod>57</mod></ide><emit><CNPJ>{emit[0]}</CNPJ><xNome>{emit[1]}</xNome></emit>'
        f"<vPrest><vTPrest>350.00</vTPrest></vPrest><infCTeNorm><infDoc><infNFe><chave>{chave_nfe}</chave></infNFe></infDoc></infCTeNorm>"
        "</infCte></CTe></cteProc>"
    ).encode()


def meses(ini_ano, ini_mes, n):
    a, m = ini_ano, ini_mes
    for _ in range(n):
        yield f"{a}-{m:02d}"
        m += 1
        if m > 12:
            a, m = a + 1, 1


def main():
    saida = Path(sys.argv[1])
    (saida / "avulsas").mkdir(parents=True, exist_ok=True)
    alfa, delta = {}, {}

    # Comércio Alfa: 14 meses (out/2025 a nov/2026); a janela é dez/2025 a nov/2026.
    for i, mes in enumerate(meses(2025, 10, 14)):
        enc = "ISO-8859-1" if i == 3 else "UTF-8"
        _, x = nfe(ALFA, BETA, f"{mes}-05", [("5102", 10000, 50, 100)], encoding=enc)
        alfa[f"alfa/{mes}-beta.xml"] = x
        alfa[f"alfa/{mes}-cpf.xml"] = nfe(ALFA, PESSOA, f"{mes}-07", [("5102", 3000, 0, 0)])[1]
        alfa[f"alfa/{mes}-nfce.xml"] = nfe(ALFA, None, f"{mes}-09", [("5102", 2000, 0, 0)], mod=65)[1]
        alfa[f"alfa/{mes}-remessa.xml"] = nfe(ALFA, BETA, f"{mes}-11", [("5949", 700, 0, 0)])[1]
        if i >= 2:  # compras de dez/2025 a nov/2026, emitidas pelo fornecedor
            alfa[f"alfa/recebidas/{mes}-gama.xml"] = nfe(GAMA, ALFA, f"{mes}-03", [("5102", 4000, 0, 0)])[1]
    # devolução de venda (nota de entrada emitida pela Alfa) e de compra (saída da Alfa ao fornecedor)
    alfa["alfa/2026-06-devolucao-beta.xml"] = nfe(ALFA, BETA, "2026-06-20", [("1202", 1000, 0, 0)], tpnf=0)[1]
    alfa["alfa/2026-08-devolucao-gama.xml"] = nfe(ALFA, GAMA, "2026-08-12", [("5202", 500, 0, 0)])[1]
    # venda cancelada
    ch, x = nfe(ALFA, BETA, "2026-05-15", [("5102", 50000, 0, 0)])
    alfa["alfa/2026-05-cancelada.xml"] = x
    alfa["alfa/2026-05-cancelada-evento.xml"] = cancelamento(ch)
    # nota que vai repetida (também avulsa)
    ch_rep, x_rep = nfe(ALFA, BETA, "2026-09-25", [("5102", 1200, 0, 0)])
    alfa["alfa/2026-09-extra.xml"] = x_rep

    # Studio Delta: NFS-e nacional de dez/2025 a nov/2026, uma ABRASF e uma cancelada.
    n = 100
    for mes in meses(2025, 12, 12):
        n += 1
        delta[f"{mes}-epsilon.xml"] = nfse_nacional(DELTA, EPSILON, f"{mes}-10", 8000, n)[1]
        n += 1
        delta[f"{mes}-pessoa.xml"] = nfse_nacional(DELTA, PESSOA2, f"{mes}-12", 1500, n)[1]
    # a nota 76 foi substituída pela 77: só a 77 conta
    delta["2026-07-condominio-substituida.xml"] = nfse_abrasf(DELTA, "Condomínio Residencial Jardim", "2026-07-14", 2500, 76, substituida_por=77)
    delta["2026-07-condominio.xml"] = nfse_abrasf(DELTA, "Condomínio Residencial Jardim", "2026-07-15", 2000, 77, substitui=76)
    delta["2026-08-pedido-dps.xml"] = dps_sozinha(DELTA, "2026-08-01", 3000)
    ch_c, x = nfse_nacional(DELTA, EPSILON, "2026-04-20", 8000, 999)
    delta["2026-04-cancelada.xml"] = x
    delta["2026-04-cancelada-evento.xml"] = nfse_cancelamento(ch_c)

    interno = io.BytesIO()
    with zipfile.ZipFile(interno, "w", zipfile.ZIP_DEFLATED) as z:
        for k, v in delta.items():
            z.writestr(k, v)
    with zipfile.ZipFile(saida / "carteira.zip", "w", zipfile.ZIP_DEFLATED) as z:
        for k, v in alfa.items():
            z.writestr(k, v, compress_type=zipfile.ZIP_STORED if k.endswith("-cpf.xml") else zipfile.ZIP_DEFLATED)
        z.writestr("delta.zip", interno.getvalue())

    (saida / "avulsas" / "repetida.xml").write_bytes(x_rep)
    # de homologação (fica fora da conta) e com o total errado (o diagnóstico acusa 1 nota que não bate)
    (saida / "avulsas" / "homologacao.xml").write_bytes(nfe(ALFA, BETA, "2026-10-01", [("5102", 99999, 0, 0)], tpamb=2, total_errado=True)[1])
    (saida / "avulsas" / "carta-correcao.xml").write_bytes(carta_correcao(ch_rep))
    (saida / "avulsas" / "leia-me.txt").write_bytes(b"isto nao e nota")
    (saida / "avulsas" / "frete-cte.xml").write_bytes(cte(GAMA, ch_rep))

    (saida / "modelo.csv").write_text(
        "cnpj_empresa;nome_empresa;tipo;data;documento;nome;valor\n"
        + "".join(
            f"{cnpj('334445550001')};Loja Zeta Ltda;venda;{mes}-10;{BETA[0]};Mercado Beta Ltda;5.000,00\n"
            f"{cnpj('334445550001')};Loja Zeta Ltda;venda;10/{mes[5:]}/{mes[:4]};;Consumidor final;2.500,00\n"
            f"{cnpj('334445550001')};Loja Zeta Ltda;compra;{mes}-02;{GAMA[0]};Atacado Gama Ltda;3.000,00\n"
            for mes in meses(2025, 12, 12)
        ),
        encoding="utf-8",
    )

    esperado = {
        ALFA[1]: {
            "documento": ALFA[0],
            "de": "2025-12", "ate": "2026-11",
            "vendas": {"empresas": 0, "sem_credito": 5000 * 12, "desconhecidas": 10050 * 12 - 1000 + 1200},
            "rbt12": 10050 * 12 - 1000 + 1200 + 5000 * 12,
            "compras": 4000 * 12 - 500,
        },
        DELTA[1]: {
            "documento": DELTA[0],
            "vendas": {"empresas": 8000 * 12, "sem_credito": 1500 * 12 + 2000, "desconhecidas": 0},
            "rbt12": 9500 * 12 + 2000,
            "compras": None,
        },
        "Loja Zeta Ltda": {
            "vendas": {"empresas": 0, "sem_credito": 30000, "desconhecidas": 60000},
            "rbt12": 90000,
            "compras": 36000,
        },
        "fora": {"canceladas": 2, "substituidas": 1, "repetidas": 1, "homologacao": 1, "sem_venda": 14, "fornecedores": 1},
        "nao_contam": {"pedido": 1, "cte": 1},
    }
    esperado["volume"] = volume(saida / "volume.zip")
    (saida / "esperado.json").write_text(json.dumps(esperado, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"notas em {saida}")


def volume(destino):
    """40 empresas x 500 NF-e de dez/2025 a nov/2026, compradores sorteados."""
    rnd = random.Random(7)
    empresas = [(cnpj(f"9{i:03d}00000001"), f"Cliente Volume {i} Ltda") for i in range(40)]
    compradores = [(cnpj(f"8{i:03d}00000001"), f"Comprador {i} Ltda") for i in range(300)]
    compradores += [(cpf(f"7{i:08d}"), f"Pessoa {i}") for i in range(300)]
    lista = list(meses(2025, 12, 12))
    totais = {}
    with zipfile.ZipFile(destino, "w", zipfile.ZIP_DEFLATED) as z:
        for e in empresas:
            cent = {"empresas": 0, "sem_credito": 0, "desconhecidas": 0}  # Ltda: regime a confirmar
            for k in range(500):
                dest = rnd.choice(compradores)
                itens = [("5102", rnd.randint(10000, 500000) / 100, 0, 0) for _ in range(rnd.randint(1, 4))]
                cent["desconhecidas" if len(dest[0]) == 14 else "sem_credito"] += sum(round(v * 100) for _, v, _, _ in itens)
                z.writestr(f"{e[1]}/{k}.xml", nfe(e, dest, f"{lista[k % 12]}-{1 + k % 28:02d}", itens)[1])
            totais[e[1]] = {k: v / 100 for k, v in cent.items()}
    return {"arquivo": destino.name, "notas": 20000, "empresas": 40, "amostra": {n: totais[n] for n in ("Cliente Volume 0 Ltda", "Cliente Volume 39 Ltda")}}


if __name__ == "__main__":
    main()
