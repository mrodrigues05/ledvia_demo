import sys, os
out = sys.argv[1]
meses = ["jan","fev","mar","abr","mai","jun","jul","ago","set","out","nov"]
res = [38,42,31,47,52,44,58,61,49,66,72]  # resultado em mil
mx = max(res)

def barras(cor_class):
    w=640; h=150; bw=36; gap=(w-len(res)*bw)/(len(res)-1)
    s=[f'<svg viewBox="0 0 {w} {h+22}" class="graf" role="img" aria-label="Resultado mensal">']
    for i in range(4):
        y=h-(h*i/3); s.append(f'<line x1="0" x2="{w}" y1="{y:.1f}" y2="{y:.1f}" class="grade"/>')
    for i,(m,v) in enumerate(zip(meses,res)):
        x=i*(bw+gap); bh=h*v/mx*0.8; y=h-bh
        cls = "barra atual" if i==len(res)-1 else "barra"
        s.append(f'<path d="M{x:.1f},{h} V{y+4:.1f} Q{x:.1f},{y:.1f} {x+4:.1f},{y:.1f} H{x+bw-4:.1f} Q{x+bw:.1f},{y:.1f} {x+bw:.1f},{y+4:.1f} V{h} Z" class="{cls}"/>')
        s.append(f'<text x="{x+bw/2:.1f}" y="{h+16}" class="eixo" text-anchor="middle">{m}</text>')
    s.append(f'<text x="{w:.1f}" y="{h-h*res[-1]/mx*0.8-8:.1f}" class="rot" text-anchor="end">72,4 mil</text>')
    s.append('</svg>'); return "".join(s)

def pagina(d):
    return f'''<!DOCTYPE html><html lang="pt-BR"><head><meta charset="utf-8"><title>{d["titulo"]}</title>
<link rel="preconnect" href="https://fonts.googleapis.com"><link href="{d["fontes"]}" rel="stylesheet">
<style>
*{{box-sizing:border-box;margin:0;padding:0}}
body{{width:1440px;height:900px;display:grid;grid-template-columns:248px 1fr;background:var(--fundo);color:var(--texto);font-family:var(--ui);font-size:14px;-webkit-font-smoothing:antialiased}}
.lat{{background:var(--lat);color:var(--lat-t);padding:24px 18px;display:flex;flex-direction:column;gap:28px;border-right:1px solid var(--lat-borda)}}
.nav{{display:flex;flex-direction:column;gap:2px}}
.nav a{{display:flex;align-items:center;gap:10px;padding:9px 12px;border-radius:var(--r-sm);color:var(--lat-t2);text-decoration:none;font-weight:500}}
.nav a.on{{background:var(--lat-on);color:var(--lat-t-on)}}
.nav i{{width:16px;height:16px;border-radius:4px;border:1.6px solid currentColor;display:inline-block;opacity:.85}}
.cli{{font-size:12px;color:var(--lat-t2)}} .cli b{{display:block;color:var(--lat-t);font-size:14px;font-weight:600;margin-top:4px}}
.rod{{margin-top:auto;font-size:12px;color:var(--lat-t2)}}
main{{padding:28px 36px;display:flex;flex-direction:column;gap:22px;overflow:hidden}}
.cab{{display:flex;align-items:flex-end;justify-content:space-between}}
.sobre{{font-size:12px;letter-spacing:var(--sobre-ls);text-transform:uppercase;color:var(--texto-3);font-weight:600}}
h1{{font-family:var(--disp);font-weight:var(--disp-w);font-size:var(--h1);letter-spacing:var(--disp-ls);line-height:1.1;margin-top:6px}}
.acoes{{display:flex;gap:10px}}
.btn{{font:inherit;font-weight:600;padding:10px 16px;border-radius:var(--r-btn);border:1px solid var(--borda-f);background:var(--sup);color:var(--texto)}}
.btn.p{{background:var(--pri);color:var(--pri-t);border-color:var(--pri)}}
.kpis{{display:grid;grid-template-columns:repeat(4,1fr);gap:var(--gap)}}
.card{{background:var(--sup);border:var(--card-borda);border-radius:var(--r);box-shadow:var(--sombra)}}
.kpi{{padding:18px 20px}}
.kpi span{{font-size:12px;color:var(--texto-2);font-weight:500}}
.kpi strong{{display:block;font-family:var(--num);font-weight:var(--num-w);font-size:30px;letter-spacing:-.02em;margin:6px 0 4px;font-variant-numeric:tabular-nums}}
.kpi small{{font-size:12px;color:var(--texto-3)}} .up{{color:var(--bom);font-weight:600}} .dn{{color:var(--ruim);font-weight:600}}
.kpi.dest{{background:var(--dest);color:var(--dest-t);border-color:transparent}} .kpi.dest span,.kpi.dest small{{color:var(--dest-t2)}} .kpi.dest .up{{color:var(--dest-t)}}
.grid{{display:grid;grid-template-columns:1.45fr 1fr;gap:var(--gap);flex:1;min-height:0}}
.painel{{padding:20px 22px;display:flex;flex-direction:column;gap:14px}}
.painel h2{{font-family:var(--h2f);font-size:17px;font-weight:var(--h2w);letter-spacing:-.01em}}
.ph{{display:flex;justify-content:space-between;align-items:baseline}} .ph em{{font-style:normal;font-size:12px;color:var(--texto-3)}}
.graf{{width:100%;height:auto}} .grade{{stroke:var(--borda);stroke-width:1}} .barra{{fill:var(--barra)}} .barra.atual{{fill:var(--barra-on)}}
.eixo{{font-size:11px;fill:var(--texto-3);font-family:var(--ui)}} .rot{{font-size:12px;font-weight:700;fill:var(--texto);font-family:var(--ui)}}
table{{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums}}
td{{padding:7px 0;border-bottom:1px solid var(--borda)}} td:last-child{{text-align:right;font-family:var(--num-t)}}
tr.tot td{{font-weight:700;border-bottom:0;border-top:1px solid var(--texto-2);padding-top:9px}}
.neg{{color:var(--ruim)}}
.ia{{background:var(--ia-fundo);color:var(--ia-t);border:var(--ia-borda)}}
.ia .tag{{display:inline-flex;align-items:center;gap:6px;font-size:11px;font-weight:700;letter-spacing:.06em;text-transform:uppercase;color:var(--ia-acento)}}
.ia .tag::before{{content:"";width:7px;height:7px;border-radius:50%;background:var(--ia-acento)}}
.perg{{align-self:flex-end;background:var(--ia-bolha);color:var(--ia-bolha-t);padding:9px 13px;border-radius:14px 14px 4px 14px;font-size:13px;max-width:85%}}
.resp{{font-size:13.5px;line-height:1.55;color:var(--ia-t)}} .resp b{{font-weight:650}}
.resp ul{{margin:8px 0 0 16px}} .resp li{{margin:3px 0}}
.campo{{margin-top:auto;display:flex;align-items:center;justify-content:space-between;border:1px solid var(--ia-campo-b);background:var(--ia-campo);border-radius:var(--r-btn);padding:10px 12px;font-size:13px;color:var(--ia-t2)}}
.campo b{{background:var(--pri);color:var(--pri-t);width:28px;height:28px;border-radius:var(--r-sm);display:grid;place-items:center;font-size:15px}}
.col{{display:flex;flex-direction:column;gap:var(--gap);min-height:0}} .col>.card:last-child{{flex:1}}
{d["css"]}
</style></head><body>
<aside class="lat">{d["marca"]}
<div class="cli">Cliente<b>Padaria Bom Trigo Ltda.</b></div>
<nav class="nav"><a class="on"><i></i>Painel</a><a><i></i>Fechamento</a><a><i></i>Assistente</a><a><i></i>Fontes de dados</a></nav>
<div class="rod">Escritório Almeida &amp; Sousa<br>Dados atualizados há 12 min</div></aside>
<main>
<div class="cab"><div><div class="sobre">Fechamento · novembro de 2026</div><h1>Padaria Bom Trigo</h1></div>
<div class="acoes"><button class="btn">Exportar PDF</button><button class="btn p">Gerar fechamento</button></div></div>
<div class="kpis">
<div class="card kpi dest"><span>Resultado do mês</span><strong>R$ 72.410</strong><small><b class="up">+9,7%</b> vs. outubro</small></div>
<div class="card kpi"><span>Receita bruta</span><strong>R$ 318.950</strong><small><b class="up">+4,2%</b> vs. outubro</small></div>
<div class="card kpi"><span>Margem líquida</span><strong>22,7%</strong><small><b class="up">+1,1 p.p.</b></small></div>
<div class="card kpi"><span>Caixa disponível</span><strong>R$ 146.200</strong><small><b class="dn">−6,8%</b> vs. outubro</small></div>
</div>
<div class="grid">
<div class="col">
<div class="card painel"><div class="ph"><h2>Resultado mensal</h2><em>R$ mil · 2026</em></div>{barras("x")}</div>
<div class="card painel"><div class="ph"><h2>DRE resumida</h2><em>novembro</em></div>
<table><tr><td>Receita bruta</td><td>318.950</td></tr><tr><td>Deduções e impostos</td><td class="neg">−29.480</td></tr>
<tr><td>Custo das mercadorias</td><td class="neg">−141.300</td></tr><tr><td>Despesas operacionais</td><td class="neg">−75.760</td></tr>
<tr class="tot"><td>Resultado líquido</td><td>72.410</td></tr></table></div>
</div>
<div class="card painel ia"><span class="tag">Assistente</span>
<div class="perg">Por que o caixa caiu se o lucro subiu?</div>
<div class="resp">O resultado subiu <b>R$ 6,4 mil</b>, mas o caixa caiu <b>R$ 10,7 mil</b> por dois motivos:
<ul><li><b>R$ 12,9 mil</b> em vendas a prazo ainda não recebidas (cartão, D+30).</li>
<li><b>R$ 8,2 mil</b> de estoque comprado para dezembro.</li></ul>
<p style="margin-top:8px">Nada fora do normal para a época. Sugiro conferir 2 recebíveis vencidos do iFood.</p></div>
<div class="campo">Pergunte sobre os números do cliente…<b>↑</b></div></div>
</div></main></body></html>'''

D = {}
# 1 — Institucional (JP Morgan, Morgan Stanley, Bain, BCG)
D["1-institucional"] = dict(titulo="Direção 1 — Institucional",
 fontes="https://fonts.googleapis.com/css2?family=Source+Serif+4:opsz,wght@8..60,400;8..60,500;8..60,600&family=IBM+Plex+Sans:wght@400;500;600;700&display=swap",
 marca='<div style="font-family:&quot;Source Serif 4&quot;,serif;font-size:25px;font-weight:600;letter-spacing:-.01em;color:#fff">Ledvia<div style="height:2px;width:28px;background:#C9A15B;margin-top:8px"></div></div>',
 css=""":root{--fundo:#F7F7F5;--sup:#FFFFFF;--texto:#0E1A2B;--texto-2:#475263;--texto-3:#6B7584;--borda:#E3E5E8;--borda-f:#C6CBD2;
--lat:#0B1F3A;--lat-t:#FFFFFF;--lat-t2:#A8B4C6;--lat-on:#17304F;--lat-t-on:#fff;--lat-borda:transparent;
--pri:#0B1F3A;--pri-t:#fff;--bom:#1E6B4A;--ruim:#A3262A;--dest:#0B1F3A;--dest-t:#fff;--dest-t2:#A8B4C6;
--barra:#C9CFD8;--barra-on:#0B1F3A;--ia-fundo:#FFFFFF;--ia-t:#0E1A2B;--ia-t2:#6B7584;--ia-acento:#9A7432;--ia-borda:1px solid #E3E5E8;
--ia-bolha:#EEF0F3;--ia-bolha-t:#0E1A2B;--ia-campo:#F7F7F5;--ia-campo-b:#C6CBD2;
--ui:"IBM Plex Sans",sans-serif;--disp:"Source Serif 4",serif;--disp-w:500;--disp-ls:-.015em;--h1:34px;--h2f:"Source Serif 4",serif;--h2w:600;
--num:"Source Serif 4",serif;--num-w:500;--num-t:"IBM Plex Sans";--sobre-ls:.12em;
--r:2px;--r-sm:2px;--r-btn:2px;--gap:16px;--card-borda:1px solid #E3E5E8;--sombra:none}""")
# 2 — Assinatura vibrante (Nubank, iFood, Itaú, Creditas)
D["2-assinatura"] = dict(titulo="Direção 2 — Assinatura",
 fontes="https://fonts.googleapis.com/css2?family=Plus+Jakarta+Sans:wght@400;500;600;700;800&display=swap",
 marca='<div style="display:flex;align-items:center;gap:10px"><svg width="34" height="34" viewBox="0 0 34 34"><rect width="34" height="34" rx="10" fill="#fff"/><path d="M11.5 8.5 V22.5 H24" fill="none" stroke="#3B2BF5" stroke-width="4.2" stroke-linecap="round" stroke-linejoin="round"/><path d="M11.5 27 H24" stroke="#3B2BF5" stroke-width="1.8" stroke-linecap="round"/><circle cx="23" cy="10.5" r="2.7" fill="#3B2BF5"/></svg><span style="font-family:Plus Jakarta Sans;font-weight:800;font-size:21px;letter-spacing:-.03em;color:#fff">ledvia</span></div>',
 css=""":root{--fundo:#F4F3FA;--sup:#FFFFFF;--texto:#16142B;--texto-2:#4E4B66;--texto-3:#6E6B86;--borda:#ECEAF5;--borda-f:#D9D6EA;
--lat:#3B2BF5;--lat-t:#FFFFFF;--lat-t2:#D6D2FF;--lat-on:rgba(255,255,255,.16);--lat-t-on:#fff;--lat-borda:transparent;
--pri:#3B2BF5;--pri-t:#fff;--bom:#0E7A4F;--ruim:#C8243A;--dest:#16142B;--dest-t:#fff;--dest-t2:#B9B6D3;
--barra:#D9D5FF;--barra-on:#3B2BF5;--ia-fundo:#16142B;--ia-t:#F3F2FA;--ia-t2:#A9A6C4;--ia-acento:#A89EFF;--ia-borda:0;
--ia-bolha:#3B2BF5;--ia-bolha-t:#fff;--ia-campo:#221F3D;--ia-campo-b:#34305A;
--ui:"Plus Jakarta Sans",sans-serif;--disp:"Plus Jakarta Sans";--disp-w:800;--disp-ls:-.035em;--h1:34px;--h2f:"Plus Jakarta Sans";--h2w:700;
--num:"Plus Jakarta Sans";--num-w:800;--num-t:"Plus Jakarta Sans";--sobre-ls:.06em;
--r:18px;--r-sm:10px;--r-btn:999px;--gap:16px;--card-borda:0;--sombra:0 1px 2px rgba(22,20,43,.05),0 8px 24px rgba(22,20,43,.05)}
.kpi.dest{background:#16142B}.btn{border-radius:999px}""")
# 3 — Grafite premium (private banking, Apple Card)
D["3-grafite"] = dict(titulo="Direção 3 — Grafite",
 fontes="https://fonts.googleapis.com/css2?family=Geist:wght@400;500;600;700&family=Geist+Mono:wght@400;500&display=swap",
 marca='<div style="display:flex;align-items:center;gap:10px"><svg width="30" height="30" viewBox="0 0 30 30"><rect x="3" y="8" width="24" height="4.5" rx="1" fill="#D7FF3A"/><rect x="3" y="17.5" width="15" height="4.5" rx="1" fill="#F2F2F0"/></svg><span style="font-family:Geist;font-weight:600;font-size:20px;letter-spacing:-.02em;color:#F2F2F0">Ledvia</span></div>',
 css=""":root{--fundo:#0C0C0D;--sup:#151517;--texto:#F2F2F0;--texto-2:#B4B4B0;--texto-3:#8A8A86;--borda:#26262A;--borda-f:#34343A;
--lat:#0C0C0D;--lat-t:#F2F2F0;--lat-t2:#8A8A86;--lat-on:#1C1C1F;--lat-t-on:#F2F2F0;--lat-borda:#1F1F22;
--pri:#D7FF3A;--pri-t:#0C0C0D;--bom:#8FE36B;--ruim:#FF7A6B;--dest:#D7FF3A;--dest-t:#0C0C0D;--dest-t2:#3A4410;
--barra:#2E2E33;--barra-on:#D7FF3A;--ia-fundo:#151517;--ia-t:#F2F2F0;--ia-t2:#8A8A86;--ia-acento:#D7FF3A;--ia-borda:1px solid #26262A;
--ia-bolha:#26262A;--ia-bolha-t:#F2F2F0;--ia-campo:#0C0C0D;--ia-campo-b:#34343A;
--ui:"Geist",sans-serif;--disp:"Geist";--disp-w:600;--disp-ls:-.03em;--h1:32px;--h2f:"Geist";--h2w:600;
--num:"Geist";--num-w:600;--num-t:"Geist Mono";--sobre-ls:.1em;
--r:12px;--r-sm:8px;--r-btn:8px;--gap:14px;--card-borda:1px solid #26262A;--sombra:none}
.kpi.dest .up{color:#0C0C0D}""")
for k,d in D.items():
    open(os.path.join(out,k+".html"),"w").write(pagina(d))
print("ok")
