#!/usr/bin/env python3
"""deplex-teksti: suoran TV:n tekstittäjäpalvelin (beta.64, päätös 11.11.2026, A2).

Palvelin käynnistetään valeffmpegillä (kirjoittaa valitsimet lokiin ja tuottaa tavuja, kunnes se lopetetaan).
  S1. /terve
  S2. Tuntematon kanava, rikkinäinen koodaus, polun karkaaminen ja väärä metodi torjutaan
  S3. Lähetys: 200 video/mp2t, ffmpeg saa lähteen osoitteen ja näytönohjaimen suotimet
  S4. Lukijan sulkiessa ffmpeg lopetetaan ja paikka vapautuu
  S5. ffmpeg ei tuota lähetystä (ei tekstitysraitaa tai lähde alhaalla) → 502
  S6. Samanaikaisten lähetysten raja → 503
  S7. HEAD ei käynnistä ffmpegiä
  S8. Virheellinen asetus pysäyttää käynnistyksen
  S9. Äänikorjaus (/a/, 17.11.2026): kopiointi oikealla äänimuodolla, oma paikkaraja, vain listan kanavat
Ei tarvitse tietokantaa eikä ydintä.
"""
import http.client
import json
import os
import stat
import subprocess
import sys
import tempfile
import time

BIN = os.environ.get("TEKSTI_BIN", "./target/release/deplex-teksti")
PORT = 9811
FAILS = []


def check(name, ok, info=""):
    print(f"  {'OK ' if ok else 'VIRHE'} {name}" + ("" if ok else f"  {info}"))
    if not ok:
        FAILS.append(name)


VALE = """#!/usr/bin/env python3
import os, sys, time
a = sys.argv[1:]
url = a[a.index('-i') + 1]
with open(os.environ['VALE_LOKI'], 'a') as f:
    f.write(str(os.getpid()) + ' ' + ' '.join(a) + '\\n')
if 'Rikki' in url:
    sys.stderr.write('Stream specifier s:0 matches no streams\\n')
    sys.exit(1)
out = sys.stdout.buffer
while True:
    out.write(b'G' * 18800)
    out.flush()
    time.sleep(0.02)
"""


def pyynto(metodi, polku):
    c = http.client.HTTPConnection("127.0.0.1", PORT, timeout=10)
    c.request(metodi, polku)
    r = c.getresponse()
    return c, r


def tila():
    c, r = pyynto("GET", "/terve")
    js = json.loads(r.read())
    c.close()
    return r.status, js


def elossa(pid):
    try:
        with open(f"/proc/{pid}/stat") as f:
            return f.read().split()[2] != "Z"
    except OSError:
        return False


def main():
    tmp = tempfile.mkdtemp(prefix="teksti-testi-")
    vale, loki = os.path.join(tmp, "ffmpeg"), os.path.join(tmp, "loki")
    with open(vale, "w") as f:
        f.write(VALE)
    os.chmod(vale, os.stat(vale).st_mode | stat.S_IXUSR)
    open(loki, "w").close()
    env = dict(os.environ, TEKSTI_KUUNTELE=f"127.0.0.1:{PORT}", TEKSTI_LAHDE="http://lahde.test:55555/", TEKSTI_KANAVAT="MTV3 HD, Nelonen HD,Rikki HD",
               TEKSTI_FFMPEG=vale, TEKSTI_ENINTAAN="2", VALE_LOKI=loki,
               TEKSTI_AANIKORJAUS="TV5 HD=aac_latm, Kutonen HD=aac_latm", TEKSTI_AANI_ENINTAAN="1")

    print("S8. Virheellinen asetus")
    for nimi, muutos in (("kanavan nimessä kauttaviiva", {"TEKSTI_KANAVAT": "MTV3/HD"}), ("lähde puuttuu", {"TEKSTI_LAHDE": ""}), ("tuntematon tila", {"TEKSTI_TILA": "x"}),
                         ("äänikorjauksen muoto ei listalla", {"TEKSTI_AANIKORJAUS": "TV5 HD=copy"}), ("äänikorjaus ilman muotoa", {"TEKSTI_AANIKORJAUS": "TV5 HD"})):
        p = subprocess.run([BIN], env=dict(env, **muutos), capture_output=True, timeout=10)
        check(f"käynnistys pysähtyy: {nimi}", p.returncode == 2, (p.returncode, p.stderr[-200:]))

    srv = subprocess.Popen([BIN], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        for _ in range(50):
            try:
                tila()
                break
            except OSError:
                time.sleep(0.1)

        def rivit():
            with open(loki) as f:
                return [r.split(" ", 1) for r in f.read().splitlines()]

        print("S1. Tila")
        st, js = tila()
        check("/terve", st == 200 and js == {"tila": "ok", "kaynnissa": 0, "enintaan": 2, "kanavia": 3, "aani_kaynnissa": 0, "aani_enintaan": 1, "aani_kanavia": 2}, (st, js))

        print("S2. Torjunnat")
        for nimi, metodi, polku, odotus in (("tuntematon kanava", "GET", "/k/TV5%20HD", 404), ("rikkinäinen koodaus", "GET", "/k/MTV3%2", 404),
                                             ("polun karkaaminen", "GET", "/k/..%2F..%2Fetc", 404), ("muu polku", "GET", "/", 404),
                                             ("väärä metodi", "POST", "/k/MTV3%20HD", 405), ("pieni kirjain ei kelpaa", "GET", "/k/mtv3%20hd", 404),
                                             ("äänikorjaus: kanava ei listalla", "GET", "/a/MTV3%20HD", 404), ("tekstitys: äänikorjauskanava ei listalla", "GET", "/k/Kutonen%20HD", 404)):
            c, r = pyynto(metodi, polku)
            check(f"{nimi} → {odotus}", r.status == odotus, r.status)
            c.close()
        check("torjunnat eivät käynnistäneet ffmpegiä", rivit() == [], rivit())

        print("S3. Lähetys")
        c, r = pyynto("GET", "/k/MTV3%20HD")
        data = r.read(200_000)
        check("200 video/mp2t ja tavuja", r.status == 200 and r.getheader("Content-Type") == "video/mp2t" and data == b"G" * 200_000, (r.status, r.getheader("Content-Type"), len(data)))
        rv = rivit()
        v = rv[0][1] if rv else ""
        check("ffmpeg sai lähteen osoitteen", " -i http://lahde.test:55555/MTV3%20HD " in v, v)
        check("näytönohjaimen suotimet ja koodaus, ääni kopiona", "overlay_cuda" in v and "yadif_cuda" in v and "h264_nvenc" in v and "-c:a copy" in v and v.endswith("-f mpegts pipe:1"), v)
        check("paikka varattu", tila()[1]["kaynnissa"] == 1, tila())

        print("S4. Lukija sulkee")
        pid = int(rv[0][0])
        check("ffmpeg käynnissä lähetyksen ajan", elossa(pid))
        r.close()
        c.close()
        loppu = time.time() + 5
        while time.time() < loppu and (elossa(pid) or tila()[1]["kaynnissa"]):
            time.sleep(0.1)
        check("ffmpeg lopetettu ja paikka vapaa", not elossa(pid) and tila()[1]["kaynnissa"] == 0, (elossa(pid), tila()))

        print("S5. Lähetys ei aukea")
        c, r = pyynto("GET", "/k/Rikki%20HD")
        check("502, kun ffmpeg ei tuota lähetystä", r.status == 502, r.status)
        c.close()
        time.sleep(0.2)
        check("paikka vapaa virheen jälkeen", tila()[1]["kaynnissa"] == 0, tila())

        print("S6. Raja")
        auki = [pyynto("GET", "/k/MTV3%20HD"), pyynto("GET", "/k/Nelonen%20HD")]
        check("kaksi lähetystä yhtä aikaa", all(r.status == 200 for _, r in auki) and tila()[1]["kaynnissa"] == 2, tila())
        c3, r3 = pyynto("GET", "/k/MTV3%20HD")
        check("kolmas → 503", r3.status == 503, r3.status)
        c3.close()
        for c, r in auki:
            r.close()
            c.close()
        loppu = time.time() + 5
        while time.time() < loppu and tila()[1]["kaynnissa"]:
            time.sleep(0.1)
        check("paikat vapautuvat", tila()[1]["kaynnissa"] == 0, tila())

        print("S7. HEAD")
        n = len(rivit())
        c, r = pyynto("HEAD", "/k/MTV3%20HD")
        check("HEAD 200 ilman ffmpegiä", r.status == 200 and len(rivit()) == n, (r.status, len(rivit()), n))
        c.close()

        print("S9. Äänikorjaus")
        n = len(rivit())
        c, r = pyynto("GET", "/a/TV5%20HD")
        data = r.read(100_000)
        check("200 video/mp2t ja tavuja", r.status == 200 and r.getheader("Content-Type") == "video/mp2t" and len(data) == 100_000, (r.status, len(data)))
        v = rivit()[n][1]
        check("lähde luetaan oikealla äänimuodolla", " -c:a aac_latm -i http://lahde.test:55555/TV5%20HD " in v, v)
        check("kuva ja ääni kopioidaan, ei näytönohjainta", " -c copy " in v and "cuda" not in v and "nvenc" not in v and v.endswith("-f mpegts pipe:1"), v)
        t = tila()[1]
        check("oma paikkalaskuri (tekstityksen paikat vapaina)", t["aani_kaynnissa"] == 1 and t["kaynnissa"] == 0, t)
        c2, r2 = pyynto("GET", "/a/Kutonen%20HD")
        check("äänikorjauksen raja → 503", r2.status == 503, r2.status)
        c2.close()
        c3, r3 = pyynto("GET", "/k/MTV3%20HD")
        check("tekstitys aukeaa, vaikka äänikorjauksen paikat ovat täynnä", r3.status == 200, r3.status)
        r3.close()
        c3.close()
        pid = int(rivit()[n][0])
        r.close()
        c.close()
        loppu = time.time() + 5
        while time.time() < loppu and (elossa(pid) or tila()[1]["aani_kaynnissa"] or tila()[1]["kaynnissa"]):
            time.sleep(0.1)
        check("ffmpeg lopetettu ja paikat vapaat", not elossa(pid) and tila()[1]["aani_kaynnissa"] == 0 and tila()[1]["kaynnissa"] == 0, tila())
        m = len(rivit())
        c, r = pyynto("HEAD", "/a/TV5%20HD")
        check("HEAD 200 ilman ffmpegiä", r.status == 200 and len(rivit()) == m, r.status)
        c.close()
    finally:
        srv.terminate()
        ulos = srv.communicate(timeout=5)[0]
    check("loki: avattu, suljettu ja virhe kirjattu", "avattu laji=teksti kanava=\"MTV3 HD\"" in ulos and "avattu laji=aani kanava=\"TV5 HD\"" in ulos and "syy=\"lukija sulki\"" in ulos and "ffmpeg ei tuottanut lähetystä" in ulos
          and "matches no streams" in ulos, ulos[-600:])

    print(f"\n{'KAIKKI OK' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
