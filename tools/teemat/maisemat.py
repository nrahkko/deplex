#!/usr/bin/env python3
"""beta.47: kuvateemat (Deplexin demojulisteiden paletit ja tunturimaisemat).

Tuottaa app.css:n alueen `MAISEMAT ALKU` … `MAISEMAT LOPPU`:
  - jokaisen kuvateeman paletti (:root[data-theme=…])
  - maisemakuva (SVG data-URL) ja taivaan liukuväri muuttujina --maisema-<teema> ja --taivas-<teema>,
    joita käyttävät sekä sivun tausta että asetusten teemanäytteet

Maisema on piirretty samalla tavalla kuin Deplexin `tools/docs/demo_jellyfin.py`:n julisteet (taivaan liukuväri,
aurinko, kolme tunturikerrosta, Revontulissa revontulet), mutta hillitympänä, koska teksti on sen päällä.
Maiseman voimakkuus haetaan suurimmaksi, jolla himmein teksti (--mist) erottuu jokaisesta pinnasta (pohjat,
horisontti, auringon hehku, tunturit, revontulet) vähintään 4,6:1 ja --snow 7,2:1. Lisäksi --sun pohjia vasten ja
--sun-ink korostusta vasten ≥ 4,5:1 (WCAG AA). Ajo kaatuu, jos ehto ei täyty.

  python3 tools/teemat/maisemat.py --tarkista       # vain tarkistus
  python3 tools/teemat/maisemat.py --vertaa web/src/lib/styles/app.css   # tarkistus + app.css ajan tasalla
  python3 tools/teemat/maisemat.py --kirjoita web/src/lib/styles/app.css
"""
from __future__ import annotations

import argparse
import functools
import math
import random
import sys
import urllib.parse

ALKU = "/* MAISEMAT ALKU (tools/teemat/maisemat.py tuottaa, älä muokkaa käsin) */"
LOPPU = "/* MAISEMAT LOPPU */"

# (julisteen taivas ylhäällä, taivas alhaalla, maa) Deplexin demo_jellyfin.py:stä.
JULISTEET = {
    "pitkayo": ("#0b1d3a", "#3d6e9c", "#0a1424"),  # The Long Polar Night
    "porotie": ("#f2b57a", "#f7e1c4", "#5b4636"),  # Reindeer Road
    "lasisatama": ("#14232e", "#5a8a8f", "#0d171e"),  # Glass Harbour
    "juhannus": ("#ffcf6b", "#ff8f70", "#3b2b4a"),  # Midsummer Static
    "kupari": ("#7a2e1d", "#e0a15e", "#2b1a14"),  # Copper Valley
    "revontulet": ("#05140f", "#1f6e57", "#030a08"),  # Aurora Signal
    "yojuna": ("#101b2d", "#4f7ea8", "#0a111d"),  # Northern Line
    "tundra": ("#e9c46a", "#f4f1de", "#6b4f2a"),  # Tundra Kitchen
}

# Käyttöliittymän paletit. Vaaleissa omat lingon/lichen/shadow/color-scheme.
PALETIT = {
    "pitkayo": dict(n0="#0a1424", n1="#0f1c33", n2="#162a47", n3="#1f3659", line="#284266", snow="#eef3f9",
                    frost="#a9bfd8", mist="#8098b5", sun="#8fbbe6", ink="#0a1424"),
    "lasisatama": dict(n0="#0d171e", n1="#13232b", n2="#1b313b", n3="#243f4a", line="#2d4c57", snow="#eaf4f4",
                       frost="#a3c4c6", mist="#7aa0a4", sun="#7cc3c4", ink="#0d171e"),
    "juhannus": dict(n0="#1d1525", n1="#271d32", n2="#33263f", n3="#3f304d", line="#4a3959", snow="#fbefe6",
                     frost="#e0c3c9", mist="#b496a8", sun="#ffb36b", ink="#2a1608"),
    "kupari": dict(n0="#1c110d", n1="#261813", n2="#32201a", n3="#3f2a21", line="#4b3328", snow="#f8ece2",
                   frost="#dcb79a", mist="#b48b6e", sun="#e0a15e", ink="#2b1a14"),
    "revontulet": dict(n0="#030a08", n1="#07130f", n2="#0d2119", n3="#142c22", line="#1b3a2d", snow="#e6f6ef",
                       frost="#9fcfbd", mist="#6c9c8a", sun="#5fe0b0", ink="#03140d"),
    "yojuna": dict(n0="#0a111d", n1="#101a2b", n2="#172640", n3="#20314f", line="#293c5e", snow="#edf2f8",
                   frost="#a6b9d1", mist="#7c91ae", sun="#f3e0a8", ink="#0a111d"),
    "porotie": dict(n0="#f7ebdc", n1="#fbf3e9", n2="#fffaf3", n3="#efdfcb", line="#e0ccb3", snow="#3a2a1f",
                    frost="#5b4636", mist="#77604c", sun="#a5521f", ink="#ffffff", vaalea=True),
    "tundra": dict(n0="#f4f1de", n1="#f9f7ec", n2="#ffffff", n3="#e9e4c9", line="#d8d0ae", snow="#2e2414",
                   frost="#5a4a2e", mist="#746443", sun="#8a5d0c", ink="#ffffff", vaalea=True),
}

LEVEYS, KORKEUS = 1600, 700
AURINKO_PEITTO = 0.55
MIST_SIIRTO = 0.45
REVONTULI, REVONTULI_PEITTO = "#78ffbe", 0.14


def rgb(h: str) -> tuple[int, int, int]:
    h = h.lstrip("#")
    return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)


def hexa(c) -> str:
    return "#" + "".join(f"{max(0, min(255, round(x))):02x}" for x in c)


def sekoita(a: str, b: str, t: float) -> str:
    x, y = rgb(a), rgb(b)
    return hexa([x[i] + (y[i] - x[i]) * t for i in range(3)])


def lum(h: str) -> float:
    def k(v):
        s = v / 255
        return s / 12.92 if s <= 0.04045 else ((s + 0.055) / 1.055) ** 2.4

    r, g, b = rgb(h)
    return 0.2126 * k(r) + 0.7152 * k(g) + 0.0722 * k(b)


def kontrasti(a: str, b: str) -> float:
    x, y = sorted([lum(a), lum(b)], reverse=True)
    return (x + 0.05) / (y + 0.05)


def _varit(nimi: str, t: float, s: float) -> dict:
    ylä, ala, maa = JULISTEET[nimi]
    p = PALETIT[nimi]
    n0 = p["n0"]
    vaalea = p.get("vaalea", False)
    horisontti = sekoita(n0, ala, t)
    keski = sekoita(n0, ylä, t * 0.5)
    # Aurinko: kerma tummissa, julisteen yläväri vaaleissa (vaalea aurinko ei näkyisi vaalealla taivaalla).
    aurinko = sekoita(horisontti, ylä, s) if vaalea else sekoita(horisontti, "#fff8e8", s)
    # Hehku piirretään peittävyydellä AURINKO_PEITTO, joten kirkkain kohta on sekoitus horisontin kanssa.
    kirkkain = sekoita(horisontti, aurinko, AURINKO_PEITTO)
    # Tunturit: takimmainen lähellä horisonttia, etummainen lähellä pohjaa.
    if vaalea:
        # Vaaleissa tunturit tummuvat horisontin mukana: tumma tunturi heikentäisi tumman tekstin kontrastia.
        kohde = sekoita(n0, maa, 0.4 * t)
        tunturit = [sekoita(horisontti, kohde, 0.45), sekoita(horisontti, kohde, 0.75), sekoita(n0, maa, 0.25 * t)]
    else:
        pohja = sekoita(n0, maa, 0.5)
        tunturit = [sekoita(horisontti, pohja, 0.45), sekoita(horisontti, pohja, 0.72), sekoita(n0, maa, 0.3)]
    return dict(horisontti=horisontti, keski=keski, aurinko=aurinko, kirkkain=kirkkain, tunturit=tunturit)


def _pinnat(nimi: str, v: dict) -> dict:
    p = PALETIT[nimi]
    d = {"night-0": p["n0"], "night-1": p["n1"], "horisontti": v["horisontti"], "aurinko": v["kirkkain"]}
    d.update({f"tunturi{k}": c for k, c in enumerate(v["tunturit"])})
    if nimi == "revontulet":
        d["revontuli"] = sekoita(v["horisontti"], REVONTULI, REVONTULI_PEITTO)
    return d


def mist(nimi: str) -> str:
    """Paletin --mist, siirrettynä enintään MIST_SIIRTO verran kohti --frost:ia, jotta maisema saa näkyä."""
    p = PALETIT[nimi]
    return sekoita(p["mist"], p["frost"], MIST_SIIRTO)


def _kelpaa(nimi: str, v: dict) -> bool:
    p = PALETIT[nimi]
    m = mist(nimi)
    return all(kontrasti(m, c) >= 4.6 and kontrasti(p["snow"], c) >= 7.2 for c in _pinnat(nimi, v).values())


@functools.lru_cache(maxsize=None)
def maiseman_varit(nimi: str) -> dict:
    """Voimakkain maisema (horisontin osuus t, auringon osuus s), jonka päällä teksti pysyy luettavana."""
    vaalea = PALETIT[nimi].get("vaalea", False)
    tmax, smax = (0.55, 0.45) if vaalea else (0.45, 0.40)
    # Horisontti ja aurinko himmenevät yhdessä, jotta kumpikaan ei vie toisen osuutta.
    for ki in range(100, -1, -1):
        t, s = round(tmax * ki / 100, 3), round(smax * ki / 100, 3)
        v = _varit(nimi, t, s)
        if _kelpaa(nimi, v):
            v["maara"] = (t, s)
            return v
    raise SystemExit(f"{nimi}: maisemaa ei saa luettavaksi")


def pinnat(nimi: str) -> dict:
    return _pinnat(nimi, maiseman_varit(nimi))


def tunturi(r: random.Random, kerros: int) -> str:
    """Kolmen siniaallon summa kuten julisteissa, piirrettynä 64 pisteen murtoviivana."""
    pohja = KORKEUS * (0.52 + 0.14 * kerros)
    korkeus = KORKEUS * (0.20 - 0.04 * kerros)
    aallot = [(r.uniform(0.6, 1.6), r.uniform(0, 6.28), r.uniform(0.5, 1.0)) for _ in range(3)]
    pisteet = []
    for i in range(65):
        x = LEVEYS * i / 64
        u = i / 64 * 2 * math.pi
        y = pohja - korkeus * sum(a * (0.5 + 0.5 * math.sin(f * u * (k + 1) + v)) for k, (f, v, a) in enumerate(aallot)) / 2.2
        pisteet.append(f"{x:.0f} {y:.0f}")
    return "M0 " + str(KORKEUS) + " L" + " L".join(pisteet) + f" L{LEVEYS} {KORKEUS} Z"


def svg(nimi: str) -> str:
    v = maiseman_varit(nimi)
    r = random.Random(f"ceavzil-{nimi}")
    sx = r.uniform(0.22, 0.78) * LEVEYS
    sy = KORKEUS * r.uniform(0.40, 0.52)
    sr = KORKEUS * 0.42
    osat = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {LEVEYS} {KORKEUS}" preserveAspectRatio="xMidYMax slice">',
        f'<defs><radialGradient id="a"><stop offset="0" stop-color="{v["aurinko"]}"/>'
        f'<stop offset=".18" stop-color="{v["aurinko"]}" stop-opacity=".85"/>'
        f'<stop offset="1" stop-color="{v["aurinko"]}" stop-opacity="0"/></radialGradient></defs>',
        f'<circle cx="{sx:.0f}" cy="{sy:.0f}" r="{sr:.0f}" fill="url(#a)" opacity="{AURINKO_PEITTO}"/>',
    ]
    if nimi == "revontulet":
        for k in range(3):
            y0 = KORKEUS * (0.10 + 0.08 * k)
            vaihe = r.uniform(0, 6.28)
            pts = " L".join(
                f"{LEVEYS * i / 40:.0f} {y0 + KORKEUS * 0.05 * math.sin(i / 40 * 2 * math.pi * 1.3 + vaihe):.0f}" for i in range(41)
            )
            osat.append(f'<path d="M{pts}" fill="none" stroke="{REVONTULI}" stroke-opacity="{REVONTULI_PEITTO}" stroke-width="{34 - 8 * k}" stroke-linecap="round"/>')
    for k, vari in enumerate(v["tunturit"]):
        osat.append(f'<path d="{tunturi(r, k)}" fill="{vari}"/>')
    osat.append("</svg>")
    return "".join(osat)


def data_url(s: str) -> str:
    return "url(\"data:image/svg+xml," + urllib.parse.quote(s.replace('"', "'"), safe=" =:/,.-'()") + "\")"


def tarkista() -> list[str]:
    virheet = []
    for nimi, p in PALETIT.items():
        m = mist(nimi)
        for pinta, c in pinnat(nimi).items():
            if kontrasti(m, c) < 4.5:
                virheet.append(f"{nimi}: --mist / {pinta} {kontrasti(m, c):.2f}")
            if kontrasti(p["snow"], c) < 7:
                virheet.append(f"{nimi}: --snow / {pinta} {kontrasti(p['snow'], c):.2f}")
        if kontrasti(m, p["n2"]) < 4.0:
            virheet.append(f"{nimi}: --mist / night-2 {kontrasti(m, p['n2']):.2f}")
        if kontrasti(p["frost"], p["n0"]) < 1.2 * kontrasti(m, p["n0"]):
            virheet.append(f"{nimi}: --frost ei erotu --mist:stä")
        for pinta in ("n0", "n1", "n2"):
            if kontrasti(p["sun"], p[pinta]) < 4.5:
                virheet.append(f"{nimi}: --sun / {pinta} {kontrasti(p['sun'], p[pinta]):.2f}")
        if kontrasti(p["ink"], p["sun"]) < 4.5:
            virheet.append(f"{nimi}: --sun-ink / --sun {kontrasti(p['ink'], p['sun']):.2f}")
    return virheet


def css() -> str:
    rivit = [ALKU, ""]
    rivit.append("/* Maisemakuvat ja taivaat kaikille kuvateemoille (myös asetusten teemanäytteet tarvitsevat ne). */")
    rivit.append(":root {")
    for nimi in PALETIT:
        v = maiseman_varit(nimi)
        n0 = PALETIT[nimi]["n0"]
        rivit.append(f"\t--maisema-{nimi}: {data_url(svg(nimi))};")
        rivit.append(f"\t--taivas-{nimi}: linear-gradient(180deg, {n0} 0%, {n0} 30%, {v['keski']} 62%, {v['horisontti']} 100%);")
        rivit.append(f"\t--korostus-{nimi}: {PALETIT[nimi]['sun']};")
    rivit.append("}")
    for nimi, p in PALETIT.items():
        r, g, b = rgb(p["sun"])
        n = rgb(p["n0"])
        rivit += ["", f":root[data-theme='{nimi}'] {{"]
        for avain, muuttuja in (("n0", "night-0"), ("n1", "night-1"), ("n2", "night-2"), ("n3", "night-3"),
                                ("line", "line"), ("snow", "snow"), ("frost", "frost"), ("mist", "mist"),
                                ("sun", "sun"), ("ink", "sun-ink")):
            rivit.append(f"\t--{muuttuja}: {mist(nimi) if avain == 'mist' else p[avain]};")
        if p.get("vaalea"):
            s = rgb(p["snow"])
            rivit += [
                f"\t--sun-soft: rgb({r} {g} {b} / 0.12);",
                "\t--lingon: #a8283a;",
                "\t--lichen: #2f6a46;",
                f"\t--scrim: rgb({rgb(p['n1'])[0]} {rgb(p['n1'])[1]} {rgb(p['n1'])[2]} / 0.84);",
                f"\t--shadow: 0 14px 30px -18px rgb({s[0]} {s[1]} {s[2]} / 0.45);",
                "\tcolor-scheme: light;",
            ]
        else:
            rivit += [f"\t--sun-soft: rgb({r} {g} {b} / 0.16);", f"\t--scrim: rgb({n[0]} {n[1]} {n[2]} / 0.74);"]
        rivit += [f"\t--maisema: var(--maisema-{nimi});", f"\t--taivas: var(--taivas-{nimi});", "}"]
    rivit += ["", LOPPU]
    return "\n".join(rivit)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--tarkista", action="store_true")
    ap.add_argument("--kirjoita")
    ap.add_argument("--vertaa", help="app.css: kaatuu, jos alue ei vastaa tätä skriptiä")
    a = ap.parse_args()
    virheet = tarkista()
    for nimi in PALETIT:
        v = maiseman_varit(nimi)
        print(f"{nimi:11} t,s {v['maara']} mist {mist(nimi)} horisontti {v['horisontti']} aurinko {v['aurinko']} tunturit {' '.join(v['tunturit'])}")
    if virheet:
        print("KONTRASTI EI RIITÄ:\n  " + "\n  ".join(virheet), file=sys.stderr)
        return 1
    print("kontrastit OK")
    if a.vertaa:
        teksti = open(a.vertaa, encoding="utf-8").read()
        alue = teksti[teksti.index(ALKU):teksti.index(LOPPU) + len(LOPPU)] if ALKU in teksti else ""
        if alue != css():
            print(f"{a.vertaa}: maisema-alue ei vastaa skriptiä (aja --kirjoita)", file=sys.stderr)
            return 1
        print(f"{a.vertaa}: maisema-alue ajan tasalla")
    if a.kirjoita:
        teksti = open(a.kirjoita, encoding="utf-8").read()
        uusi = css()
        if ALKU in teksti:
            alku = teksti.index(ALKU)
            loppu = teksti.index(LOPPU) + len(LOPPU)
            teksti = teksti[:alku] + uusi + teksti[loppu:]
        else:
            ankkuri = "\n:root {\n\t--font-ui"
            i = teksti.index(ankkuri)
            teksti = teksti[:i] + "\n" + uusi + "\n" + teksti[i:]
        open(a.kirjoita, "w", encoding="utf-8").write(teksti)
        print(f"kirjoitettu {a.kirjoita}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
