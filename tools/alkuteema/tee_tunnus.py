#!/usr/bin/env python3
"""beta.48: Deplexin valmis alkutunnus (5 s), alkuperäinen.

Kaamoksen yötaivas, tähdet ja revontulet; kolme tunturikerrosta; Deplexin merkki (kultainen kiekko ja
toistokolmio, sama kuin favicon.svg) nousee tunturin takaa kuin aurinko, horisonttiviiva piirtyy ja
nimi (oletus "Deplex", `--nimi`) ilmestyy. Ääni: yksi pehmeä kaksisävelinen sointi (E5 + H5), syntetisoitu.

Ruudut piirretään selaimessa (Playwright, canvas) aikaleiman mukaan ja koodataan ffmpegillä:
H.264 High 4.0, yuv420p, 1920×1080 25 fps, AAC 48 kHz, faststart (Range-toisto heti alusta).

  python3 tools/alkuteema/tee_tunnus.py web/static/alkuteema/tunnus.mp4 [--nimi Deplex] [--esikatselu kuva.png]
"""
from __future__ import annotations

import argparse
import json
from html import escape as html_escape
import os
import subprocess
import sys
import tempfile

from playwright.sync_api import sync_playwright

W, H, FPS, KESTO = 1920, 1080, 25, 5.0
JUURI = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
FONTTI = os.path.join(JUURI, "web", "node_modules", "@fontsource-variable", "newsreader", "files", "newsreader-latin-opsz-normal.woff2")

MERKKI = """<svg xmlns='http://www.w3.org/2000/svg' viewBox='72 72 368 368' width='368' height='368'>
<defs>
<radialGradient id='kulta' cx='0.64' cy='0.34' r='0.78'><stop offset='0' stop-color='#f7e3ab'/><stop offset='0.55' stop-color='#e0bc68'/><stop offset='1' stop-color='#bf9440'/></radialGradient>
<linearGradient id='terva' gradientUnits='userSpaceOnUse' x1='72' y1='72' x2='256' y2='440'><stop offset='0' stop-color='#2b2117'/><stop offset='1' stop-color='#110c08'/></linearGradient>
<clipPath id='kuu'><circle cx='256' cy='256' r='184'/></clipPath>
</defs>
<path fill-rule='evenodd' fill='url(#kulta)' d='M72.00,256.00 a184.00,184.00 0 1,0 368.00,0 a184.00,184.00 0 1,0 -368.00,0 Z M208.76,195.08 L208.76,316.92 Q208.76,335.57 224.95,326.32 L331.81,265.25 Q348.00,256.00 331.81,246.75 L224.95,185.68 Q208.76,176.43 208.76,195.08 Z'/>
<g clip-path='url(#kuu)'><circle cx='-1.60' cy='248.54' r='178.48' fill='url(#terva)'/></g>
</svg>"""

SIVU = r"""<!doctype html><html><head><meta charset="utf-8"><style>
@font-face { font-family: 'Newsreader'; src: url('file://FONTTI') format('woff2'); font-weight: 200 800; }
html, body { margin: 0; background: #000; }
canvas { display: block; }
</style></head><body><canvas id="c" width="WW" height="HH"></canvas>
<span style="font-family: Newsreader; position: absolute; opacity: 0">NIMI_HTML</span>
<script>
const W = WW, H = HH;
const c = document.getElementById('c'), g = c.getContext('2d');
const merkki = new Image();
merkki.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(`MERKKI`);
// Toistettava satunnaisuus (tähdet ja tunturit samat joka ajossa).
let s = 20261108;
const rnd = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
const tahdet = Array.from({ length: 140 }, () => ({ x: rnd() * W, y: rnd() * H * 0.55, r: 0.6 + rnd() * 1.4, v: rnd() * 6.28, n: 0.6 + rnd() * 1.6 }));
const tunturit = [0, 1, 2].map((k) => {
  const aallot = [0, 1, 2].map(() => ({ f: 0.6 + rnd(), v: rnd() * 6.28, a: 0.5 + rnd() * 0.5 }));
  return { pohja: H * (0.66 + 0.1 * k), korkeus: H * (0.17 - 0.035 * k), aallot,
           vari: ['#14223a', '#0d182b', '#070d18'][k] };
});
const clamp = (x) => Math.max(0, Math.min(1, x));
const ease = (x) => 1 - Math.pow(1 - clamp(x), 3);
const valilla = (t, a, b) => clamp((t - a) / (b - a));

function tunturi(k, nousu) {
  const T = tunturit[k];
  g.beginPath();
  g.moveTo(0, H);
  for (let i = 0; i <= 96; i++) {
    const x = (W * i) / 96, u = (i / 96) * 6.2832;
    let y = 0;
    T.aallot.forEach((a, j) => (y += a.a * (0.5 + 0.5 * Math.sin(a.f * u * (j + 1) + a.v))));
    g.lineTo(x, T.pohja + nousu - (T.korkeus * y) / 2.2);
  }
  g.lineTo(W, H);
  g.closePath();
  g.fillStyle = T.vari;
  g.fill();
}

window.piirra = (t) => {
  // Taivas
  const sky = g.createLinearGradient(0, 0, 0, H);
  sky.addColorStop(0, '#05080f');
  sky.addColorStop(0.55, '#0d1628');
  sky.addColorStop(1, '#1b2a48');
  g.globalAlpha = 1;
  g.fillStyle = sky;
  g.fillRect(0, 0, W, H);
  // Tähdet
  const ta = ease(valilla(t, 0.1, 1.2));
  for (const st of tahdet) {
    g.globalAlpha = ta * (0.35 + 0.35 * Math.sin(st.v + t * st.n * 2));
    g.fillStyle = '#e8eef7';
    g.beginPath(); g.arc(st.x, st.y, st.r, 0, 6.2832); g.fill();
  }
  // Revontulet: kolme aaltoilevaa, sumeaa nauhaa
  const ra = ease(valilla(t, 0.5, 2.4)) * 0.85;
  g.save();
  g.filter = 'blur(26px)';
  for (let k = 0; k < 3; k++) {
    const y0 = H * (0.16 + 0.07 * k);
    g.globalAlpha = ra * (0.30 - 0.07 * k);
    g.strokeStyle = ['#5fe0b0', '#3fc7a0', '#7aa7e6'][k];
    g.lineWidth = 70 - 16 * k;
    g.lineCap = 'round';
    g.beginPath();
    for (let i = 0; i <= 80; i++) {
      const x = -100 + ((W + 200) * i) / 80;
      const y = y0 + H * 0.05 * Math.sin((i / 80) * 6.2832 * 1.2 + k * 1.7 + t * 0.55) + H * 0.02 * Math.sin((i / 80) * 17 + t * 0.9 + k);
      i ? g.lineTo(x, y) : g.moveTo(x, y);
    }
    g.stroke();
  }
  g.restore();
  // Merkki nousee takimmaisen tunturin takaa
  const n = ease(valilla(t, 0.9, 2.7));
  const koko = 250;
  const my = H * 0.66 - n * (H * 0.66 - H * 0.36);
  // hehku merkin takana
  g.save();
  const hehku = g.createRadialGradient(W / 2, my, 0, W / 2, my, koko * 1.6);
  hehku.addColorStop(0, 'rgba(224,188,104,0.30)');
  hehku.addColorStop(1, 'rgba(224,188,104,0)');
  g.globalAlpha = n;
  g.fillStyle = hehku;
  g.fillRect(0, 0, W, H);
  g.globalAlpha = clamp(n * 1.4);
  if (merkki.complete) g.drawImage(merkki, W / 2 - koko / 2, my - koko / 2, koko, koko);
  g.restore();
  // Tunturit (nousevat hieman)
  const tn = (1 - ease(valilla(t, 0, 1.6))) * 40;
  g.globalAlpha = 1;
  tunturi(0, tn * 1.2); tunturi(1, tn * 0.8); tunturi(2, tn * 0.5);
  // Horisonttiviiva
  const hv = ease(valilla(t, 1.7, 2.7));
  if (hv > 0) {
    const y = H * 0.585, puoli = W * 0.24 * hv;
    const lg = g.createLinearGradient(W / 2 - puoli, 0, W / 2 + puoli, 0);
    lg.addColorStop(0, 'rgba(224,188,104,0)');
    lg.addColorStop(0.5, 'rgba(240,210,140,1)');
    lg.addColorStop(1, 'rgba(224,188,104,0)');
    g.save();
    g.shadowColor = 'rgba(224,188,104,0.9)';
    g.shadowBlur = 18;
    g.fillStyle = lg;
    g.fillRect(W / 2 - puoli, y - 1.5, puoli * 2, 3);
    g.restore();
  }
  // Nimi
  const na = ease(valilla(t, 2.3, 3.3));
  if (na > 0) {
    g.save();
    g.globalAlpha = na;
    g.fillStyle = '#eef2f6';
    g.font = '500 128px Newsreader';
    g.textAlign = 'center';
    g.textBaseline = 'alphabetic';
    g.shadowColor = 'rgba(0,0,0,0.5)';
    g.shadowBlur = 24;
    g.fillText(NIMI_JS, W / 2, H * 0.585 + 140 - 14 * na);
    g.restore();
  }
  // Häivytys mustaan alussa ja lopussa
  const musta = Math.max(1 - valilla(t, 0, 0.6), valilla(t, 4.2, 5.0));
  if (musta > 0) {
    g.globalAlpha = musta;
    g.fillStyle = '#000';
    g.fillRect(0, 0, W, H);
    g.globalAlpha = 1;
  }
};
</script></body></html>"""


def aani(polku: str) -> None:
    """Yksi pehmeä sointi 1,8 s kohdalla: E5 + H5, nopea nousu, eksponentiaalinen vaimeneminen."""
    expr = (
        "if(lt(t,1.8),0,"
        "0.16*(sin(2*PI*659.25*t)+0.6*sin(2*PI*987.77*t)+0.18*sin(2*PI*1318.5*t))"
        "*min(1,(t-1.8)/0.012)*exp(-(t-1.8)*1.5))"
    )
    subprocess.run(
        ["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i", f"aevalsrc='{expr}|{expr}':s=48000:d={KESTO}",
         "-af", "afade=t=out:st=4.3:d=0.7", polku],
        check=True,
    )


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("ulos")
    ap.add_argument("--nimi", default="Deplex", help="tunnuksessa näkyvä nimi")
    ap.add_argument("--esikatselu", help="tallenna yksi ruutu (3,6 s) kuvaksi")
    a = ap.parse_args()
    if not os.path.exists(FONTTI):
        print(f"fontti puuttuu: {FONTTI} (aja npm ci web-kansiossa)", file=sys.stderr)
        return 1
    with tempfile.TemporaryDirectory() as tmp:
        sivu = SIVU.replace("FONTTI", FONTTI).replace("WW", str(W)).replace("HH", str(H)).replace("MERKKI", MERKKI)
        sivu = sivu.replace("NIMI_JS", json.dumps(a.nimi)).replace("NIMI_HTML", html_escape(a.nimi))
        html = os.path.join(tmp, "tunnus.html")
        open(html, "w", encoding="utf-8").write(sivu)
        with sync_playwright() as p:
            b = p.chromium.launch()
            pg = b.new_page(viewport={"width": W, "height": H})
            pg.goto("file://" + html)
            pg.evaluate("document.fonts.ready")
            pg.wait_for_function("document.fonts.check('500 128px Newsreader')")
            pg.wait_for_timeout(200)
            canvas = pg.locator("#c")
            maara = int(KESTO * FPS)
            for i in range(maara):
                pg.evaluate(f"piirra({i / FPS})")
                canvas.screenshot(path=os.path.join(tmp, f"r{i:04d}.png"))
            if a.esikatselu:
                pg.evaluate("piirra(3.6)")
                canvas.screenshot(path=a.esikatselu)
            b.close()
        wav = os.path.join(tmp, "aani.wav")
        aani(wav)
        os.makedirs(os.path.dirname(os.path.abspath(a.ulos)), exist_ok=True)
        subprocess.run(
            ["ffmpeg", "-y", "-loglevel", "error", "-framerate", str(FPS), "-i", os.path.join(tmp, "r%04d.png"), "-i", wav,
             "-c:v", "libx264", "-preset", "slow", "-crf", "20", "-profile:v", "high", "-level", "4.0", "-pix_fmt", "yuv420p",
             "-g", str(FPS * 2), "-c:a", "aac", "-b:a", "128k", "-ar", "48000", "-shortest", "-movflags", "+faststart",
             "-metadata", f"title={a.nimi}", "-metadata", "comment=Deplexin alkutunnus", a.ulos],
            check=True,
        )
    print(f"{a.ulos}: {os.path.getsize(a.ulos)} tavua")
    return 0


if __name__ == "__main__":
    sys.exit(main())
