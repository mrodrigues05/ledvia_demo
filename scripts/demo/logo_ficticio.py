"""Desenha o logo fictício do escritório da demonstração (Contabilidade Horizonte, que não existe).

    python3 scripts/demo/logo_ficticio.py scripts/demo/logo-ficticio.png

Formas simples feitas aqui, com a palavra "fictício" no próprio desenho. Pede Pillow e a fonte DejaVu.
"""
import sys

from PIL import Image, ImageDraw, ImageFont

E = 4  # desenha maior e reduz, para a borda sair lisa
im = Image.new("RGB", (560 * E, 160 * E), "white")
d = ImageDraw.Draw(im)
AZUL, OCRE = "#2F4B6E", "#C98A2B"
# linha do horizonte com meio sol por trás
d.pieslice([30 * E, 30 * E, 130 * E, 130 * E], 180, 360, fill=OCRE)
for y, x0, x1 in [(80, 10, 150), (96, 26, 134), (112, 42, 118)]:
    d.rectangle([x0 * E, y * E, x1 * E, (y + 7) * E], fill=AZUL)
fonte = lambda t, n: ImageFont.truetype(f"/usr/share/fonts/truetype/dejavu/{n}.ttf", t * E)
d.text((176 * E, 38 * E), "horizonte", font=fonte(56, "DejaVuSans-Bold"), fill=AZUL)
d.text((180 * E, 106 * E), "logo fictício", font=fonte(24, "DejaVuSans"), fill=AZUL)
im.resize((560, 160), Image.LANCZOS).quantize(64).save(sys.argv[1], optimize=True)
