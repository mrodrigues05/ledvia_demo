"""Comprime as capturas de capturar-inicio.cjs para site/inicio/img, em WebP. Uso: comprimir-inicio.py <pasta>"""
import io
import pathlib
import sys

from PIL import Image

destino = pathlib.Path(__file__).resolve().parents[2] / "site/inicio/img"
for png in sorted(pathlib.Path(sys.argv[1]).glob("*-*-*.png")):
    img = Image.open(png).convert("RGB")
    opcoes = []
    for ajuste in ({"lossless": True}, {"quality": 82}):
        b = io.BytesIO()
        img.save(b, "WEBP", method=6, **ajuste)
        opcoes.append(b.getvalue())
    menor = min(opcoes, key=len)
    (destino / f"{png.stem}.webp").write_bytes(menor)
    print(f"{png.stem}: {img.width // 2}x{img.height // 2} px, {len(menor) / 1024:.1f} KB")
