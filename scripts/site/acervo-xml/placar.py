#!/usr/bin/env python3
"""Placar de uma leitura da calculadora contra a referência: notas certas, erradas e não lidas.
Uso: placar.py <calc.json> <ref.json>  (rode com python3 -I)

Certa = mesma data, emitente, destinatário, valor (até 1 centavo) e situação (cancelada,
substituída, protocolo). Na NF-e, o valor é a soma dos itens; nota cujo total do bloco ICMSTot
não bate com os itens é defeito da própria nota (exemplo feito à mão), não do leitor."""
import collections, json, sys

C, R = json.load(open(sys.argv[1])), json.load(open(sys.argv[2]))
nfe, nfse, por = collections.Counter(), collections.Counter(), collections.Counter()

for a, r in R.items():
    c = C[a]
    if r.get('nfe'):
        cn = [n for n in c['notas'] if n['tipo'] in ('nfe', 'nfce')]
        if len(cn) != len(r['nfe']):
            nfe['não lidas ou a mais'] += len(r['nfe'])
        for x, b in zip(cn, r['nfe']) if len(cn) == len(r['nfe']) else []:
            soma = round(sum(o[2] for o in x['ops']), 2)
            if (x['chave'], x['data'], x['emit']['doc'], x['dest']['doc'], x['cStat']) != (b['chave'], b['data'], b['emit'], b['dest'], b['cStat']) or abs(soma - b['soma_itens']) > .011:
                nfe['erradas'] += 1
            elif abs(b['soma_itens'] - b['total_bloco']) > .011:
                nfe['certas (itens ≠ total na própria nota)'] += 1
            else:
                nfe['certas'] += 1
    cn = [n for n in c['notas'] if n['tipo'] == 'nfse']
    if r.get('nfse'):
        if len(cn) != len(r['nfse']):
            nfse['não lidas ou a mais'] += len(r['nfse'])
            por[r['leiaute'] + ': não lida'] += len(r['nfse'])
            continue
        for x, b in zip(cn, r['nfse']):
            if x.get('valor') is None:
                nfse['sem o valor no XML (fora, com aviso)'] += 1
                continue
            if b['valor'] != b['valor'] and not x['emit']['doc']:  # NaN: modelo com campos a preencher
                nfse['modelo sem dados (não entra: sem emitente)'] += 1
                continue
            ok = (x['data'], x['emit']['doc'], x['dest']['doc'], x['cancelada'], bool(x.get('substituida'))) == (b['data'], b['emit'], b['dest'], b['cancelada'], bool(b.get('substituida'))) and abs(x['valor'] - b['valor']) <= .011
            nfse['certas' if ok else 'erradas'] += 1
            if not ok:
                por[b['leiaute'] + ': errada'] += 1
    elif r.get('leiaute') == 'dps_sem_nfse' and cn:
        nfse['pedido (DPS/RPS) contado como nota'] += 1
    elif r.get('raiz') in ('cteProc', 'CTe', 'CTeSimp') and c['notas']:
        nfe['CT-e que virou NF-e'] += 1

ev = [a for a, r in R.items() if r.get('canceladas')]
ev_ok = sum(1 for a in ev if sorted(C[a]['canceladas']) == sorted(R[a]['canceladas']))
print('NF-e e NFC-e:', dict(nfe))
print('NFS-e:', dict(nfse))
if por:
    print('   por leiaute:', dict(por))
print(f'eventos de cancelamento iguais: {ev_ok} de {len(ev)}')
