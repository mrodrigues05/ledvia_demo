#!/usr/bin/env python3
"""Leitura de referência, independente do notas.js: ElementTree com namespaces.
Uso: referencia.py <acervo> <saida.json>"""
import json, os, re, sys
import xml.etree.ElementTree as ET

def loc(t): return t.rsplit('}', 1)[-1] if isinstance(t, str) else ''
def filhos(e, nome): return [x for x in e.iter() if loc(x.tag) == nome]
def um(e, *nomes):
    if e is None: return None
    for n in nomes:
        for x in e.iter():
            if loc(x.tag) == n and x is not e: return x
    return None
def tx(e, *nomes):
    x = um(e, *nomes)
    return (''.join(x.itertext()).strip() if x is not None else '')
def so(s): return re.sub(r'\D', '', s or '')
def alfa(s): return re.sub(r'[^0-9A-Z]', '', (s or '').upper())
def dc(s):
    # CPF ou CNPJ; o CNPJ emitido desde jul/2026 tem letras nas 12 primeiras posições
    a, n = alfa(s), so(s)
    return a if re.fullmatch(r'[0-9A-Z]{12}\d\d', a) or len(n) not in (0, 11, 14) else n
def chv(s): return re.sub(r'^[A-Z]+', '', alfa(s))
def f(s):
    try: return float(s)
    except: return 0.0
def data(s):
    s = (s or '').strip()
    m = re.match(r'(\d{4})-(\d{2})-(\d{2})', s)
    if m: return '-'.join(m.groups())
    m = re.match(r'(\d{2})/(\d{2})/(\d{4})', s)
    return f'{m[3]}-{m[2]}-{m[1]}' if m else None

def parse(caminho):
    b = open(caminho, 'rb').read()
    b = b.lstrip(b'\xef\xbb\xbf').lstrip()
    try:
        raiz = ET.fromstring(b)
    except ET.ParseError as e:
        if 'junk after document element' not in str(e): raise
        # vários documentos no mesmo arquivo: junta sob uma raiz
        corpo = re.sub(rb'<\?xml[^>]*\?>', b'', b)
        raiz = ET.fromstring(b'<multiplos>' + corpo + b'</multiplos>')
    # resposta SOAP com o XML escapado num texto (só quando fora dele não há nota)
    if any(loc(x.tag) in ('CompNfse', 'ComplNfse', 'infNFe', 'infNFSe', 'InfNfse', 'NFe', 'nfse') for x in raiz.iter()): return raiz
    for x in list(raiz.iter()):
        t = (x.text or '').strip()
        if len(x) == 0 and t.startswith('<') and len(t) > 40:
            try:
                x.append(ET.fromstring(re.sub(r'<\?xml[^>]*\?>', '', t).encode('utf-8')))
            except ET.ParseError:
                pass
    return raiz

def nfe(raiz):
    saida = []
    for inf in [i for i in filhos(raiz, 'infNFe') if any(loc(c.tag) == 'ide' for c in i)]:
        ide, emit, dest, tot = um(inf, 'ide'), um(inf, 'emit'), um(inf, 'dest'), um(inf, 'ICMSTot')
        chave = chv(inf.get('Id', ''))
        cstat = ''
        for p in filhos(raiz, 'infProt'):
            if not chave or chv(tx(p, 'chNFe')) == chave: cstat = tx(p, 'cStat'); break
        itens = []
        for det in [d for d in inf if loc(d.tag) == 'det']:
            p = um(det, 'prod')
            v = lambda k: f(tx(p, k))
            itens.append([so(tx(p, 'CFOP')), round(v('vProd') - v('vDesc') + v('vFrete') + v('vSeg') + v('vOutro'), 2)])
        t = (lambda k: f(tx(tot, k))) if tot is not None else (lambda k: 0.0)
        saida.append({
            'tipo': 'nfce' if tx(ide, 'mod') == '65' else 'nfe', 'chave': 'nfe:' + chave if chave else None,
            'data': data(tx(ide, 'dhEmi', 'dEmi')), 'homologacao': tx(ide, 'tpAmb') == '2', 'cStat': cstat,
            'emit': dc(tx(emit, 'CNPJ', 'CPF')), 'dest': dc(tx(dest, 'CNPJ', 'CPF', 'idEstrangeiro')) if dest is not None else '',
            'itens': itens, 'soma_itens': round(sum(i[1] for i in itens), 2),
            'total_bloco': round(t('vProd') - t('vDesc') + t('vFrete') + t('vSeg') + t('vOutro'), 2), 'vNF': t('vNF'),
        })
    return saida

def evento(raiz):
    canc = []
    for ev in filhos(raiz, 'infEvento'):
        if tx(ev, 'tpEvento') == '110111': canc.append('nfe:' + chv(tx(ev, 'chNFe')))
    for c in filhos(raiz, 'infCanc'): canc.append('nfe:' + chv(tx(c, 'chNFe')))
    for ped in filhos(raiz, 'infPedReg'):
        if um(ped, 'e101101', 'e105102') is not None: canc.append('nfse:' + chv(tx(ped, 'chNFSe')))
    return canc

def ch(e, *caminhos):
    """Primeiro caminho que existe, só por filhos diretos: 'A/B|C/D' (| = alternativas no passo)."""
    if e is None: return None
    for cam in caminhos:
        atual = [e]
        for passo in cam.split('/'):
            nomes = passo.split('|')
            atual = [f for a in atual for f in a if loc(f.tag) in nomes]
            if not atual: break
        if atual: return atual[0]
    return None
def ct(e, *caminhos):
    x = ch(e, *caminhos)
    return ''.join(x.itertext()).strip() if x is not None else ''
def vbr(s):
    s = (s or '').strip()
    if not s: return 0.0
    if ',' in s: s = s.replace('.', '').replace(',', '.')
    try: return float(s)
    except: return float('nan')
DOC = 'CNPJ|CPF|Cnpj|Cpf|NIF'

def nfse_nacional(raiz):
    notas = []
    for nf in [x for x in raiz.iter() if loc(x.tag) == 'infNFSe']:
        dps = ch(nf, 'DPS/infDPS')
        notas.append({'leiaute': 'nacional', 'numero': ct(nf, 'nNFSe'), 'data': data(ct(dps, 'dhEmi')),
            'emit': dc(ct(dps, 'prest/CNPJ|CPF')) or dc(ct(nf, 'emit/CNPJ|CPF')),
            'dest': dc(ct(dps, 'toma/CNPJ|CPF|NIF')),
            'valor': round(vbr(ct(dps, 'valores/vServPrest/vServ')) - vbr(ct(dps, 'valores/vDescCondIncond/vDescIncond')), 2),
            'cancelada': False, 'id': chv(nf.get('Id', ''))})
    return notas

def nfse_abrasf(raiz):
    notas = []
    comps = [x for x in raiz.iter() if loc(x.tag) in ('CompNfse', 'ComplNfse')]
    infs = [(c, ch(c, 'Nfse/InfNfse', 'tcCompNfse/Nfse/InfNfse')) for c in comps] or [(None, x) for x in raiz.iter() if loc(x.tag) == 'InfNfse']
    for comp, inf in infs:
        if inf is None: continue
        decl = ch(inf, 'DeclaracaoPrestacaoServico/InfDeclaracaoPrestacaoServico', 'DeclaracaoPrestacaoServico')
        v1 = ch(inf, 'Servico/Valores')
        v2 = ch(decl, 'Servico/Valores')
        val = v1 if v1 is not None else v2
        notas.append({'leiaute': 'abrasf2' if decl is not None else 'abrasf1', 'numero': ct(inf, 'Numero'), 'data': data(ct(inf, 'DataEmissao')),
            'emit': dc(ct(inf, f'PrestadorServico/IdentificacaoPrestador/CpfCnpj/{DOC}', f'PrestadorServico/IdentificacaoPrestador/{DOC}')) or dc(ct(decl, f'Prestador/CpfCnpj/{DOC}', f'Prestador/IdentificacaoPrestador/CpfCnpj/{DOC}', f'Prestador/{DOC}')),
            'dest': dc(ct(inf, f'TomadorServico/IdentificacaoTomador/CpfCnpj/{DOC}')) or dc(ct(decl, f'Tomador|TomadorServico/IdentificacaoTomador/CpfCnpj/{DOC}')),
            'valor': round(vbr(ct(val, 'ValorServicos')) - vbr(ct(val, 'DescontoIncondicionado')), 2),
            'cancelada': comp is not None and ch(comp, 'NfseCancelamento') is not None,
            'substituida': comp is not None and ch(comp, 'NfseSubstituicao') is not None})
    return notas

def nfse_sp(raiz):
    notas = []
    for nf in [x for x in raiz.iter() if loc(x.tag) == 'NFe' and ch(x, 'ChaveNFe') is not None]:
        notas.append({'leiaute': 'sp', 'numero': ct(nf, 'ChaveNFe/NumeroNFe'), 'data': data(ct(nf, 'DataEmissaoNFe', 'ChaveNFe/DataEmissaoNFe')),
            'emit': dc(ct(nf, 'CPFCNPJPrestador/CNPJ|CPF')), 'dest': dc(ct(nf, 'CPFCNPJTomador/CNPJ|CPF')),
            'valor': round(vbr(ct(nf, 'ValorServicos')), 2), 'cancelada': ct(nf, 'StatusNFe')[:1].upper() == 'C'})
    return notas

def nfse_ipm(raiz):
    notas = []
    for r in [x for x in raiz.iter() if loc(x.tag) == 'nfse' and ch(x, 'nf/numero_nfse') is not None]:
        desc = ct(r, 'nf/situacao_descricao_nfse')
        notas.append({'leiaute': 'ipm', 'numero': ct(r, 'nf/numero_nfse'), 'data': data(ct(r, 'nf/data_nfse')),
            'emit': dc(ct(r, 'prestador/cpfcnpj')), 'dest': dc(ct(r, 'tomador/cpfcnpj')),
            'valor': round(vbr(ct(r, 'nf/valor_total')) - vbr(ct(r, 'nf/valor_desconto')), 2),
            'cancelada': ('cancel' in desc.lower() or 'substitu' in desc.lower())})
    return notas

def nfse(raiz):
    for fn in (nfse_nacional, nfse_abrasf, nfse_sp, nfse_ipm):
        n = fn(raiz)
        if n: return n[0]['leiaute'], n
    if any(loc(x.tag) == 'infDPS' for x in raiz.iter()): return 'dps_sem_nfse', []
    return None, []

def main():
    acervo, saida = sys.argv[1], sys.argv[2]
    man = json.load(open(os.path.join(acervo, 'manifesto.json')))
    res = {}
    for m in man:
        try:
            raiz = parse(os.path.join(acervo, m['arquivo']))
        except Exception as e:
            res[m['arquivo']] = {'xml_invalido': str(e)[:120]}; continue
        r = {'raiz': loc(raiz.tag), 'nfe': nfe(raiz), 'canceladas': evento(raiz)}
        if not r['nfe'] and not r['canceladas']:
            lei, ns = nfse(raiz)
            if lei: r['leiaute'], r['nfse'] = lei, ns
        res[m['arquivo']] = r
    json.dump(res, open(saida, 'w'), indent=1, ensure_ascii=False)
    print('referência', len(res))
main()
