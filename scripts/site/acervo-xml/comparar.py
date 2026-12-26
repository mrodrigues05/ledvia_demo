#!/usr/bin/env python3
"""Compara a leitura da calculadora (ler.mjs) com a de referência (referencia.py), arquivo a arquivo.
Uso: comparar.py <acervo> <calc.json> <ref.json> [grupo...]"""
import json, os, sys, collections
acervo, calc, ref = sys.argv[1:4]
grupos = set(sys.argv[4:])
man = json.load(open(os.path.join(acervo, 'manifesto.json')))
C, R = json.load(open(calc)), json.load(open(ref))
cont = collections.Counter(); exemplos = collections.defaultdict(list)
def nota(m, cat, det=''):
    cont[(m['grupo'], cat)] += 1
    if len(exemplos[(m['grupo'], cat)]) < 4: exemplos[(m['grupo'], cat)].append(f"{m['arquivo']} {m['repo']}/{m['caminho']} {det}")
for m in man:
    if grupos and m['grupo'] not in grupos: continue
    c, r = C.get(m['arquivo']), R.get(m['arquivo'])
    if c is None or r is None: continue
    if 'xml_invalido' in r:
        nota(m, 'xml inválido (ref)' + (' e calc recusou' if c['desconhecido'] else ' MAS calc leu'), r['xml_invalido']); continue
    if r['nfe']:
        cn = [n for n in c['notas'] if n['tipo'] in ('nfe', 'nfce')]
        if len(cn) != len(r['nfe']): nota(m, 'nfe: quantidade diferente', f"calc={len(cn)} ref={len(r['nfe'])}"); continue
        for a, b in zip(cn, r['nfe']):
            difs = []
            if a['chave'] != b['chave']: difs.append(f"chave {a['chave']}≠{b['chave']}")
            if a['data'] != b['data']: difs.append(f"data {a['data']}≠{b['data']}")
            if a['emit']['doc'] != b['emit']: difs.append(f"emit {a['emit']['doc']}≠{b['emit']}")
            if a['dest']['doc'] != b['dest']: difs.append(f"dest {a['dest']['doc']}≠{b['dest']}")
            if a['cStat'] != b['cStat']: difs.append(f"cStat {a['cStat']}≠{b['cStat']}")
            if a['homologacao'] != b['homologacao']: difs.append('tpAmb')
            sc = round(sum(o[2] for o in a['ops']), 2)
            if abs(sc - b['soma_itens']) > 0.011: difs.append(f"itens {sc}≠{b['soma_itens']}")
            if abs(b['soma_itens'] - b['total_bloco']) > 0.011: difs.append(f"[nota] itens {b['soma_itens']} ≠ ICMSTot {b['total_bloco']}")
            nota(m, 'nfe: diferente' if difs else 'nfe: igual', '; '.join(difs))
        continue
    if r['canceladas']:
        nota(m, 'evento: igual' if sorted(c['canceladas']) == sorted(r['canceladas']) else 'evento: diferente', f"calc={c['canceladas']} ref={r['canceladas']}"); continue
    if 'nfse' in r:
        # preenchido pela referência de NFS-e
        cn = [n for n in c['notas'] if n['tipo'] == 'nfse']
        rn = r['nfse']
        if not rn: nota(m, f"nfse sem nota na ref ({r.get('leiaute')})" + (' e calc nada' if not cn else f' MAS calc leu {len(cn)}')); continue
        if len(cn) != len(rn): nota(m, f"nfse {r.get('leiaute')}: quantidade diferente", f"calc={len(cn)} ref={len(rn)}"); continue
        difs_t = []
        for a, b in zip(cn, rn):
            difs = []
            for k in ('data', 'cancelada'):
                if a.get(k) != b.get(k): difs.append(f"{k} {a.get(k)}≠{b.get(k)}")
            if a['emit']['doc'] != b['emit']: difs.append(f"emit {a['emit']['doc']}≠{b['emit']}")
            if a['dest']['doc'] != b['dest']: difs.append(f"dest {a['dest']['doc']}≠{b['dest']}")
            if a['valor'] is None: difs.append('sem valor (fica de fora)')
            elif abs(a['valor'] - b['valor']) > 0.011: difs.append(f"valor {a['valor']}≠{b['valor']}")
            if b.get('substituida') and not a.get('substituida'): difs.append('substituída não marcada')
            difs_t += difs
        nota(m, f"nfse {r.get('leiaute')}: " + ('diferente' if difs_t else 'igual'), '; '.join(difs_t[:4])); continue
    # nada reconhecido pela referência
    nota(m, f"outro ({r['raiz']})" + (': calc ignorou' if c['desconhecido'] or not (c['notas'] or c['canceladas']) else f": calc leu {len(c['notas'])} nota(s)"))
for k in sorted(cont):
    print(f"{cont[k]:5d}  {k[0]:<22} {k[1]}")
print()
for k in sorted(exemplos):
    if 'igual' in k[1]: continue
    print('==', k[0], k[1])
    for e in exemplos[k]: print('   ', e[:260])
