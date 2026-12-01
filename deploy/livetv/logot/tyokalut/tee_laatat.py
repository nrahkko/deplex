#!/usr/bin/env python3
"""Kanavalogoista yhtenäiset laatat (480×270, vaalea pohja), jotka näkyvät samanlaisina
verkkosivulla, TV-sovelluksessa ja Chromecastin tiedoissa. Käyttö: tee_laatat.py raaka/ valmiit/"""
import sys, os, glob
from PIL import Image

W, H = 480, 270
POHJA = (243, 241, 236, 255)  # #F3F1EC – kaikki logot erottuvat tällä (tarkistettu kontaktiarkista)
LEVEA = (380, 160)   # leveät logot
NELIO = (220, 200)   # neliömäiset (ympyrälogot, numerot)

src, dst = sys.argv[1], sys.argv[2]
os.makedirs(dst, exist_ok=True)
for f in sorted(glob.glob(os.path.join(src, "*.png"))):
    im = Image.open(f).convert("RGBA")
    bbox = im.getchannel("A").getbbox()
    if bbox:
        im = im.crop(bbox)
    # Läpinäkymätön valkoinen kehys (esim. TV5 Monde Info): rajataan valkoisen ulkopuolelta.
    if all(im.getpixel(p)[3] > 250 and min(im.getpixel(p)[:3]) > 240 for p in [(0, 0), (im.size[0] - 1, im.size[1] - 1)]):
        from PIL import ImageChops
        ero = ImageChops.difference(im.convert("RGB"), Image.new("RGB", im.size, (255, 255, 255))).convert("L").point(lambda v: 255 if v > 24 else 0)
        if ero.getbbox():
            im = im.crop(ero.getbbox())
        # Valkoinen pohja läpinäkyväksi, jotta logo istuu laatan pohjaan.
        px = im.load()
        for y in range(im.size[1]):
            for x in range(im.size[0]):
                r, g, b, a = px[x, y]
                if min(r, g, b) > 238:
                    px[x, y] = (r, g, b, 0)
    w, h = im.size
    mw, mh = NELIO if w / h < 1.4 else LEVEA
    k = min(mw / w, mh / h)
    im = im.resize((max(1, round(w * k)), max(1, round(h * k))), Image.LANCZOS)
    laatta = Image.new("RGBA", (W, H), POHJA)
    laatta.alpha_composite(im, ((W - im.size[0]) // 2, (H - im.size[1]) // 2))
    out = os.path.join(dst, os.path.basename(f))
    laatta.convert("RGB").save(out, optimize=True)
    print(os.path.basename(f), f"{w}x{h} -> {im.size[0]}x{im.size[1]}", os.path.getsize(out))
