#!/usr/bin/env python3
"""deplex-adbreaks-kontin logiikka ilman comskipiä (beta.46): logokatkot.awk ja mainos.sh tynkä-comskipillä.

  A1. (9 s liukuva keskiarvo kaventaa reunoja 2 s.) Logo puuttuu 300 s (ei comskip-tukea) → katko (≥ 240 s); 100 s comskipin tukemana → katko, alku siirtyy
      ensimmäiseen mustaan ruutuun; 100 s ilman tukea → ei katkoa; 20 s → ei katkoa
  A2. Logo alle 40 % ruuduista (logoa ei tunnistettu) → ei yhtään katkoa
  A3. mainos.sh: avain = sha256(suhteellinen polku + "\\n" + koko)[:32] (sama kuin ytimessä), tila.json,
      valmista ei ajeta uudelleen, keskeneräinen (alle 15 min vanha) tallenne odottaa, comskipin virhe → .virhe
Ajetaan: python3 tools/testi/mainos_testi.py (ei tarvitse testipinoa).
"""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
AWK = os.path.join(ROOT, "deploy", "adbreaks", "logokatkot.awk")
SH = os.path.join(ROOT, "deploy", "adbreaks", "mainos.sh")
INI = os.path.join(ROOT, "deploy", "adbreaks", "comskip.ini")
FPS = 25


def csv(path, kesto, ilman, mustat=(), logo_pois=False):
    with open(path, "w") as f:
        f.write("sep=,\nframe,brightness,scene_change,logo,uniform,sound,minY,MaxY,ar_ratio,goodEdge,isblack,cutscene, MinX, MaxX, hasBright, Dimcount,PTS,25.000000\n")
        mf = {int(m * FPS) for m in mustat}
        for fr in range(1, kesto * FPS):
            t = fr / FPS
            logo = 0 if logo_pois or any(a <= t < b for a, b in ilman) else 1
            musta = 16 if fr in mf else 0
            f.write(f"{fr},{16 if musta else 90},0,{logo},0,2000,10,1070,1.78,1.0,{musta},0,0,1910,0,0,{t:.2f},0,2\n")


def awk(csvp, edl):
    r = subprocess.run(["awk", "-v", f"EDL={edl}", "-f", AWK, csvp], capture_output=True, text=True)
    return r.returncode, [tuple(float(x) for x in l.split("\t")[:2]) for l in r.stdout.splitlines() if l.strip()], r.stderr


def main():
    d = tempfile.mkdtemp()
    try:
        print("A1. Katkosääntö")
        c = os.path.join(d, "t.csv")
        e = os.path.join(d, "t.edl")
        csv(c, 2400, [(600, 900), (1200, 1300), (1500, 1520), (2000, 2100)], mustat=[1210.0])
        with open(e, "w") as f:
            f.write("1250.00\t1280.00\t3\n")
        rc, katkot, loki = awk(c, e)
        check("kaksi katkoa: pitkä ilman tukea ja comskipin tukema; alku mustaan ruutuun",
              rc == 0 and katkot == [(602.0, 898.0), (1210.0, 1298.0)], (rc, katkot, loki))
        print("A2. Logoa ei tunnistettu")
        csv(c, 1200, [], logo_pois=True)
        rc, katkot, loki = awk(c, e)
        check("ei katkoja, kun logoa ei ole", rc == 0 and katkot == [] and "ei merkintöjä" in loki, (rc, katkot, loki))

        print("A3. mainos.sh")
        tall, out, bindir = (os.path.join(d, x) for x in ("tallenteet", "mainokset", "bin"))
        for p in (os.path.join(tall, "Other", "Elokuva X"), out, bindir):
            os.makedirs(p)
        valmis = os.path.join(tall, "Other", "Elokuva X", "Elokuva X 2026.ts")
        with open(valmis, "wb") as f:
            f.write(b"x" * 4321)
        vanha = time.time() - 3600
        os.utime(valmis, (vanha, vanha))
        kesken = os.path.join(tall, "Other", "Kesken.ts")
        with open(kesken, "wb") as f:
            f.write(b"y" * 10)
        rikki = os.path.join(tall, "Other", "Rikki.ts")
        with open(rikki, "wb") as f:
            f.write(b"z" * 7)
        os.utime(rikki, (vanha, vanha))
        csv(os.path.join(d, "malli.csv"), 1200, [(300, 600)])
        with open(os.path.join(bindir, "comskip"), "w") as f:
            f.write(f"""#!/bin/sh
for a in "$@"; do case $a in --output=*) o=${{a#--output=}};; --output-filename=*) n=${{a#--output-filename=}};; esac; done
case "$*" in *Rikki*) echo "rikki" >&2; exit 2;; esac
echo "$*" >> {d}/kutsut
cp {d}/malli.csv "$o/$n.csv"; printf '310\\t500\\t3\\n' > "$o/$n.edl"; exit 1
""")
        os.chmod(os.path.join(bindir, "comskip"), 0o755)
        env = dict(os.environ, PATH=f"{bindir}:{os.environ['PATH']}", MAINOS_TALLENTEET=tall, MAINOS_TULOKSET=out,
                   MAINOS_INI=INI, MAINOS_AWK=AWK, MAINOS_VAKAA_MIN="15")
        r = subprocess.run(["sh", SH, "kerran"], env=env, capture_output=True, text=True)
        avain = hashlib.sha256("Other/Elokuva X/Elokuva X 2026.ts\n4321".encode()).hexdigest()[:32]
        edl = os.path.join(out, avain + ".edl")
        check("valmis tallenne tunnistettu, avain kuten ytimessä, katko logosta", r.returncode == 0 and os.path.exists(edl)
              and open(edl).read().split("\t")[:2] == ["302.00", "598.00"], (r.returncode, os.listdir(out), r.stdout[-400:]))
        tila = json.load(open(os.path.join(out, "tila.json")))
        check("tila.json: 2 valmista tallennetta (kesken ei listalla), 1 ajettu, 1 virhe", (tila["ajettu"], tila["virheita"]) == (1, 1) and tila["tallenteita"] == 2, tila)
        check("keskeneräistä ei ajettu", "Kesken" not in open(os.path.join(d, "kutsut")).read())
        check("virheellinen → .virhe", any(n.endswith(".virhe") for n in os.listdir(out)), os.listdir(out))
        r = subprocess.run(["sh", SH, "kerran"], env=env, capture_output=True, text=True)
        tila = json.load(open(os.path.join(out, "tila.json")))
        check("toinen kierros: valmista eikä virheellistä ajeta uudelleen", (tila["ajettu"], tila["valmiita"], tila["virheita"]) == (0, 1, 1)
              and open(os.path.join(d, "kutsut")).read().count("\n") == 1, tila)
    finally:
        shutil.rmtree(d)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("deplex-adbreaks toimii.")


if __name__ == "__main__":
    main()
