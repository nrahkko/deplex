"""0.42.3: toisto oikeaa Jellyfiniä vasten: asennettu Deplex, oikea video ja se, mitä striimistä todella kuuluu ja näkyy.

Muut toistotestit käyttävät Jellyfinin jäljitelmää. Versiossa 0.41.0 jäljitelmä otti valitun ääniraidan huomioon, oikea
Jellyfin ei, ja vika meni julkaisuun. Siksi tämä testi ajetaan jokaisesta julkaisusta (CI: installer-e2e): se tekee
elokuvan, jonka ääniraidat ovat eri taajuuksia ja kuvatekstitys valkoinen palkki, ja purkaa ytimen antaman striimin
ffmpegillä.

  python3 tools/testi/oikea_jellyfin_testi.py --media <isännän mediakansio> [--osoite http://localhost:8080]
          [--jellyfin deplex-jellyfin] [--ydin http://deplex:8080] [--televisio <app-debug.apk>]

Asennustunniste ympäristömuuttujassa ASETUSTUNNUS. Mediakansiossa on oltava kansio movies; asennuksen on oltava uusi.
`--televisio`: J1–J2 ja sitten Android TV -sovellus emulaattorissa samaan asennukseen (android_tv_e2e.py, CI: tv-e2e).

  J1 käyttöönotto rajapinnasta: pääkäyttäjä, kirjasto ja valmis
  J2 Jellyfin löytää elokuvan raitoineen
  J3 ääniraidat: profiilin kieli, valittu raita kuuluu, valinta muistetaan, takaisin oletukseen
  J4 kuvatekstitys poltetaan kuvaan, myös toisen ääniraidan kanssa, ja sen saa pois, vaikka se on profiilin oletus
  J5 tekstimuotoinen tekstitys (ASS) avautuu
  J6 työpöytäsovelluksen mpv: suora toisto ja tekstitysraidan numero
  J7 televisio (Samsung-sovelluksen kyvyt): kirjastonäkymän järjestys ja 480p-muunnos
  J8 Android TV: soitin näyttää tiedoston oman kuvatekstityksen itse, joten videota ei muunneta sen takia
  J9 suora TV: kanavalähde ylläpidosta, ja uuden asennuksen ensimmäinen tallenne näkyy heti (0.44.0)
"""
import argparse
import array
import datetime
import http.server
import json
import os
import secrets
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

FFMPEG = "/usr/lib/jellyfin-ffmpeg/ffmpeg"
AANET = {1: 440, 2: 660, 3: 880, 4: 1100}
FAILS = []


def check(cond, name, info=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f" — {info}"), flush=True)
    if not cond:
        FAILS.append(name)


def pgs(polku):
    """Pieni PGS-kuvatekstitys: valkoinen palkki kuvan alareunassa 1–55 s."""
    w, h, bw, bh, bx, by = 640, 360, 400, 60, 120, 280

    def osa(t, laji, d):
        return b"PG" + struct.pack(">IIBH", int(t * 90000), 0, laji, len(d)) + d

    def naytto(t, paalla, n):
        pcs = struct.pack(">HHBHBBBB", w, h, 0x10, n, 0x80 if paalla else 0, 0, 0, 1 if paalla else 0)
        if paalla:
            pcs += struct.pack(">HBBHH", 0, 0, 0, bx, by)
        o = osa(t, 0x16, pcs) + osa(t, 0x17, bytes([1]) + struct.pack(">BHHHH", 0, bx, by, bw, bh))
        if paalla:
            o += osa(t, 0x14, bytes([0, 0, 0, 16, 128, 128, 0, 1, 235, 128, 128, 255]))
            r = b"".join(bytes([0, 0xC0 | (bw >> 8), bw & 255, 1, 0, 0]) for _ in range(bh))
            o += osa(t, 0x15, struct.pack(">HBB", 0, 0, 0xC0) + (len(r) + 4).to_bytes(3, "big") + struct.pack(">HH", bw, bh) + r)
        return o + osa(t, 0x80, b"")

    with open(polku, "wb") as f:
        f.write(naytto(1, True, 0) + naytto(55, False, 1))


ASS = """[Script Info]
ScriptType: v4.00+
[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,40,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:50.00,Default,,0,0,0,,Testirepliikki
"""


def jellyfinin_ffmpeg(kontti):
    """Ffmpeg Jellyfinin omasta kuvasta: kansio näkyy polussa /m (koneella ei tarvita ffmpegiä)."""
    kuva = subprocess.run(["docker", "inspect", "-f", "{{.Config.Image}}", kontti], capture_output=True, text=True, check=True).stdout.strip()

    def aja(kansio, *args):
        r = subprocess.run(["docker", "run", "--rm", "--user", f"{os.getuid()}:{os.getgid()}", "-v", f"{kansio}:/m", "--entrypoint", FFMPEG, kuva, "-y", "-loglevel", "error", *args],
                           capture_output=True, text=True)
        if r.returncode != 0:
            sys.exit(f"testielokuvaa ei voitu tehdä: {r.stderr[-600:]}")
        subprocess.run(["chmod", "-R", "a+rX", kansio], check=False)

    return aja


def tee_elokuva(media, kontti):
    """60 s: H.264, kolme AAC-raitaa (440, 660, 880 Hz), E-AC-3 (1100 Hz), ASS ja PGS. Ffmpeg Jellyfinin omasta kuvasta."""
    kansio = os.path.join(media, "movies", "Raitatesti (2020)")
    os.makedirs(kansio, exist_ok=True)
    with open(os.path.join(kansio, "t.ass"), "w") as f:
        f.write(ASS)
    pgs(os.path.join(kansio, "t.sup"))
    args = ["-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=60"]
    for hz in AANET.values():
        args += ["-f", "lavfi", "-i", f"sine={hz}:d=60"]
    args += ["-i", "/m/t.ass", "-i", "/m/t.sup"]
    for i in range(7):
        args += ["-map", str(i)]
    args += ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k", "-c:a:3", "eac3", "-c:s", "copy",
             "-disposition:a", "0", "-disposition:a:0", "default", "-disposition:s", "0"]
    for i, kieli in enumerate(("eng", "fin", "sme", "swe")):
        args += [f"-metadata:s:a:{i}", f"language={kieli}"]
    args += ["-metadata:s:s:0", "language=fin", "-metadata:s:s:1", "language=eng", "/m/Raitatesti (2020).mkv"]
    jellyfinin_ffmpeg(kontti)(kansio, *args)
    for t in ("t.ass", "t.sup"):
        os.remove(os.path.join(kansio, t))


def tee_televisiotesti(media, kontti):
    """12 s, 1280×720, yksi ääniraita: toinen elokuva järjestykseen ja lähde, jota 480p pienentää."""
    kansio = os.path.join(media, "movies", "Televisiotesti (2021)")
    os.makedirs(kansio, exist_ok=True)
    jellyfinin_ffmpeg(kontti)(kansio, "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=25:d=12", "-f", "lavfi", "-i", "sine=440:d=12",
                              "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "/m/Televisiotesti (2021).mkv")


def kanavapalvelin(kontti, isanta=None):
    """Yhden testikanavan lista, opas ja reaaliaikainen lähetys Jellyfinin kontille.

    `isanta` = tämän koneen nimi kontista katsottuna (Mac: host.docker.internal), oletus kontin verkon yhdyskäytävä."""
    kansio = tempfile.mkdtemp()
    jellyfinin_ffmpeg(kontti)(kansio, "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=20", "-f", "lavfi", "-i", "sine=440:d=20", "-c:v", "libx264", "-preset", "ultrafast",
                              "-g", "25", "-pix_fmt", "yuv420p", "-c:a", "aac", "-f", "mpegts", "/m/kanava.ts")
    with open(os.path.join(kansio, "kanava.ts"), "rb") as f:
        lahetys = f.read()
    verkot = subprocess.run(["docker", "inspect", "-f", "{{range .NetworkSettings.Networks}}{{println .Gateway}}{{end}}", kontti], capture_output=True, text=True, check=True).stdout
    kuuntelu = "127.0.0.1" if isanta else verkot.split()[0]
    alku = datetime.datetime.now(datetime.timezone.utc).replace(second=0, microsecond=0) - datetime.timedelta(minutes=5)

    class Kasittelija(http.server.BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            osoite = f"{isanta or kuuntelu}:{self.server.server_address[1]}"
            if self.path == "/kanava.ts":
                self.send_response(200)
                self.send_header("Content-Type", "video/mp2t")
                self.end_headers()
                t0, i, pala = time.monotonic(), 0, 188 * 40
                try:
                    while True:
                        self.wfile.write(lahetys[i % len(lahetys):][:pala])
                        i += len(lahetys[i % len(lahetys):][:pala])
                        time.sleep(max(0, t0 + i / (len(lahetys) / 20) - time.monotonic()))
                except OSError:
                    return
            if self.path == "/kanavat.m3u":
                r = f'#EXTM3U\n#EXTINF:-1 tvg-id="testi" tvg-chno="1",Testikanava\nhttp://{osoite}/kanava.ts\n'
            else:
                r = '<?xml version="1.0" encoding="UTF-8"?><tv><channel id="testi"><display-name>Testikanava</display-name></channel>'
                for n, nimi in enumerate(("Testiohjelma", "Seuraava ohjelma")):
                    a, b = (alku + datetime.timedelta(hours=h) for h in (n, n + 1))
                    r += f'<programme start="{a:%Y%m%d%H%M%S} +0000" stop="{b:%Y%m%d%H%M%S} +0000" channel="testi"><title>{nimi}</title><desc>Kuvaus.</desc></programme>'
                r += "</tv>"
            self.send_response(200)
            self.send_header("Content-Length", str(len(r.encode())))
            self.end_headers()
            self.wfile.write(r.encode())

    p = http.server.ThreadingHTTPServer((kuuntelu, 0), Kasittelija)
    threading.Thread(target=p.serve_forever, daemon=True).start()
    return f"http://{isanta or kuuntelu}:{p.server_address[1]}"


class Deplex:
    def __init__(self, osoite, jellyfin, ydin):
        self.osoite, self.jellyfin, self.ydin = osoite.rstrip("/"), jellyfin, ydin.rstrip("/")
        self.evasteet, self.csrf = {}, None

    def kutsu(self, m, polku, runko=None, otsakkeet=None):
        h = {"Accept": "application/json", "Origin": self.osoite}
        if runko is not None:
            h["Content-Type"] = "application/json"
        if self.evasteet:
            h["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.evasteet.items())
        if self.csrf:
            h["X-CSRF-Token"] = self.csrf
        h.update(otsakkeet or {})
        data = json.dumps(runko).encode() if runko is not None else (None if m == "GET" else b"")
        try:
            r = urllib.request.urlopen(urllib.request.Request(self.osoite + polku, method=m, data=data, headers=h), timeout=60)
            st = r.status
        except urllib.error.HTTPError as e:
            r, st = e, e.code
        for v in r.headers.get_all("Set-Cookie") or []:
            nimi, _, arvo = v.split(";")[0].partition("=")
            if arvo:
                self.evasteet[nimi] = arvo
        d = r.read()
        try:
            return st, json.loads(d) if d else None
        except ValueError:
            return st, d[:300]

    def odota(self, tekija, kertoja=60, vali=2):
        for _ in range(kertoja):
            v = tekija()
            if v:
                return v
            time.sleep(vali)
        return None

    def ffmpeg(self, url, *args):
        """Purkaa ytimen antaman osoitteen Jellyfinin kontissa (sama sisäverkko; koneella ei tarvita ffmpegiä)."""
        kohde = url if url.startswith("http") else self.ydin + url
        r = subprocess.run(["docker", "exec", self.jellyfin, FFMPEG, "-loglevel", "error", "-t", "5", "-i", kohde, *args, "-"], capture_output=True)
        return r.stdout, r.stderr.decode("utf-8", "replace")[-300:]

    def taajuus(self, url):
        raaka, virhe = self.ffmpeg(url, "-map", "0:a:0", "-ac", "1", "-ar", "16000", "-f", "s16le")
        a = array.array("h")
        a.frombytes(raaka[:len(raaka) // 2 * 2])
        a = a[8000:40000]
        if len(a) < 8000:
            return f"ei ääntä: {virhe}"
        return round(sum(1 for i in range(1, len(a)) if (a[i - 1] < 0) != (a[i] < 0)) / 2 / (len(a) / 16000))

    def palkki(self, url):
        """Montako prosenttia kuvatekstityksen paikasta on valkoista 3 s kohdalla (testikuva yksin: noin kolmannes)."""
        raaka, virhe = self.ffmpeg(url, "-map", "0:v:0", "-vf", r"select=gte(t\,3),scale=640:360,crop=300:30:170:295,format=gray",
                                   "-frames:v", "1", "-f", "rawvideo")
        return round(100 * sum(1 for x in raaka if x > 200) / len(raaka)) if raaka else f"ei kuvaa: {virhe}"


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--media", required=True)
    p.add_argument("--osoite", default="http://localhost:8080")
    p.add_argument("--jellyfin", default="deplex-jellyfin")
    p.add_argument("--ydin", default="http://deplex:8080")
    p.add_argument("--isanta", help="tämän koneen nimi konteista (oletus: verkon yhdyskäytävä)")
    p.add_argument("--televisio", metavar="APK")
    a = p.parse_args()
    d = Deplex(a.osoite, a.jellyfin, a.ydin)
    tee_elokuva(os.path.abspath(a.media), a.jellyfin)
    tee_televisiotesti(os.path.abspath(a.media), a.jellyfin)

    print("J1. Käyttöönotto")
    tunnus = {"X-Setup-Token": os.environ["ASETUSTUNNUS"]}
    d.odota(lambda: (d.kutsu("GET", "/api/setup/status")[1] or {}).get("jellyfin", {}).get("ready"), 90)
    salasana = secrets.token_urlsafe(18)
    st, r = d.kutsu("POST", "/api/setup/admin", {"name": "Testi", "username": "testi", "password": salasana}, tunnus)
    check(st == 200, "pääkäyttäjä luotu", (st, r))
    d.csrf = (d.kutsu("GET", "/api/me")[1] or {}).get("csrf")
    # "homevideos" = elokuvakirjasto ilman verkkohakuja: nimi ja kuvat eivät riipu verkosta.
    st, r = d.kutsu("POST", "/api/setup/libraries", [{"name": "Testit", "type": "homevideos", "paths": ["/media/movies"]}], tunnus)
    check(st == 200 and r.get("applied") is True, "kirjasto luotu Jellyfiniin", (st, r))
    st, r = d.kutsu("POST", "/api/setup/finish", None, tunnus)
    check(st == 200 and (r.get("checks") or {}).get("jellyfin") == "ok", "käyttöönotto valmis", (st, r))
    pid = d.kutsu("GET", "/api/profiles")[1]["profiles"][0]["id"]
    st = d.odota(lambda: d.kutsu("POST", "/api/session/profile", {"profileId": pid})[0] in (200, 204), 20)
    check(st, "profiili avattu")
    d.csrf = (d.kutsu("GET", "/api/me")[1] or {}).get("csrf")

    print("J2. Kirjasto")

    def elokuva():
        for i in (d.kutsu("GET", "/api/items?type=movie&limit=10")[1] or {}).get("items") or []:
            k = d.kutsu("GET", f"/api/items/{i['id']}")[1]
            if len(((k or {}).get("media") or {}).get("audio") or []) == 4:
                return k
        return None

    def suora_tv():
        """Kanavalähde ylläpidosta ja palvelimen uudelleenkäynnistys (vaatii tuoreen kirjautumisen); palauttaa kanavan."""
        lahde = kanavapalvelin(a.jellyfin, a.isanta)
        st, r = d.kutsu("PUT", "/api/admin/jarjestelma/viritin",
                        {"arvo": {"tuners": [{"name": "Testi", "kind": "m3u", "url": lahde + "/kanavat.m3u", "count": 2, "guide": lahde + "/opas.xml"}]}, "salaisuudet": {}, "pakota": False})
        check(st == 200, "kanavalähde tallennettu", (st, r))
        st, r = d.kutsu("POST", "/api/admin/jarjestelma/uudelleenkaynnistys")
        check(st in (200, 202, 204), "palvelimen uudelleenkäynnistys", (st, r))

        def kanava():
            try:
                kanavat = (d.kutsu("GET", "/api/livetv/channels")[1] or {}).get("channels") or []
            except (OSError, AttributeError):   # käynnistyy uudelleen
                return None
            return next((c for c in kanavat if (c.get("now") or {}).get("name") == "Testiohjelma"), None)

        c = d.odota(kanava, 60)
        check(c, "kanava ja sen ohjelma näkyvät")
        return c

    k = d.odota(elokuva, 90)
    check(k, "elokuva ja neljä ääniraitaa näkyvät")
    if not k:
        return
    check([x["index"] for x in k["media"]["audio"]] == [1, 2, 3, 4] and [x["index"] for x in k["media"]["subtitles"]] == [5, 6],
          "raitojen numerot", k["media"])
    if a.televisio:
        # Television sovellus samaan kirjastoon. Raitatestit J3–J8 ajetaan omassa työssään (CI: installer-e2e).
        import android_tv_e2e
        android_tv_e2e.tee_elokuvat(os.path.abspath(a.media), jellyfinin_ffmpeg(a.jellyfin), pgs)
        # Kirjaston haku, PIN ja television hyväksyntä vaativat tuoreen kirjautumisen.
        st, r = d.kutsu("POST", "/api/auth/local/reauth", {"password": salasana})
        d.csrf = (d.kutsu("GET", "/api/me")[1] or {}).get("csrf")
        check(st in (200, 204) and d.kutsu("POST", "/api/admin/scan")[0] == 200, "kirjaston haku käynnistyi", (st, r))
        kirjasto = d.kutsu("GET", "/api/libraries")[1]["libraries"][0]["id"]
        check(d.odota(lambda: (d.kutsu("GET", f"/api/items?parentId={kirjasto}&limit=1")[1] or {}).get("total") == 4, 60), "neljä elokuvaa kirjastossa")
        st, r = d.kutsu("POST", f"/api/profiles/{pid}/pin", {"pin": android_tv_e2e.PIN})
        check(st in (200, 204), "profiilin PIN televisiota varten", (st, r))
        suora_tv()
        android_tv_e2e.testaa(d, a.televisio, check)
        return

    caps = {"hevc": False, "av1": False, "vp9": False, "mkv": True, "webm": True, "ac3": False, "eac3": False, "opus": True, "flac": True,
            "hlsNative": False, "natiivi": False}

    def toisto(**valinnat):
        st, r = d.kutsu("POST", f"/api/playback/{k['id']}", {"caps": caps, "startTicks": 0, **valinnat})
        if st != 200:
            check(False, f"toiston aloitus {valinnat}", (st, r))
            return None
        return r

    def aani(nimi, raita, **valinnat):
        r = toisto(**valinnat)
        if r:
            hz = d.taajuus(r["url"])
            check(isinstance(hz, int) and abs(hz - AANET[raita]) < 30 and r["defaultAudioIndex"] == raita, f"{nimi} ({r['playMethod']})",
                  f"kuuluu {hz} Hz, sivu näyttää raidan {r['defaultAudioIndex']}, odotettu {AANET[raita]} Hz = raita {raita}")
        return r

    pohja = d.kutsu("GET", "/api/me/soitin")[1]

    def asetukset(**muutos):
        st, r = d.kutsu("PUT", "/api/me/soitin", {**pohja, **muutos})
        check(st == 200, f"profiilin asetus {muutos}", (st, r))

    print("J3. Ääniraidat")
    r = aani("ilman valintaa oletusraita", 1)
    check(r and r["playMethod"] == "DirectPlay", "oletusraita suoraan ilman muunnosta", r and r["playMethod"])
    asetukset(audioLanguage="fin", audioLanguage2="eng")
    aani("profiilin kieli (suomi) ilman valintaa", 2)
    r = toisto(caps={**caps, "aaniraidat": True})
    check(r and (r["playMethod"], r["defaultAudioIndex"]) == ("DirectPlay", 2), "sama Android TV:llä ilman muunnosta", r and (r["playMethod"], r["defaultAudioIndex"]))
    asetukset()
    aani("valittu kolmas raita kuuluu", 3, audioIndex=3, audioChosen=True)
    aani("valinta muistetaan seuraavalla kerralla", 3)
    aani("valittu toinen raita kuuluu", 2, audioIndex=2, audioChosen=True)
    aani("raita, jota selain ei osaa (E-AC-3), kuuluu muunnettuna", 4, audioIndex=4, audioChosen=True)
    aani("takaisin oletusraitaan", 1, audioIndex=1, audioChosen=True)

    print("J4. Kuvatekstitys (PGS)")

    def kuvateksti(nimi, nakyy, **valinnat):
        r = toisto(**valinnat)
        if r:
            pros = d.palkki(r["url"])
            check(isinstance(pros, int) and (pros > 90) == nakyy, f"{nimi} ({r['playMethod']})", f"valkoista {pros} %")
        return r

    kuvateksti("ilman valintaa ei tekstitystä", False)
    kuvateksti("valittu kuvatekstitys näkyy", True, subtitleIndex=6)
    r = kuvateksti("kuvatekstitys ja kolmas ääniraita yhtä aikaa: kuva", True, subtitleIndex=6, audioIndex=3)
    if r:
        hz = d.taajuus(r["url"])
        check(isinstance(hz, int) and abs(hz - 880) < 30, "kuvatekstitys ja kolmas ääniraita yhtä aikaa: ääni", hz)
    asetukset(subtitleLanguage="eng", subtitleMode="always")
    kuvateksti("profiilin oletustekstitys näkyy ilman valintaa", True)
    kuvateksti("oletustekstityksen saa pois", False, subtitleIndex=-1)
    r = kuvateksti("oletustekstityksen saa pois myös toisen ääniraidan kanssa: kuva", False, subtitleIndex=-1, audioIndex=3)
    if r:
        hz = d.taajuus(r["url"])
        check(isinstance(hz, int) and abs(hz - 880) < 30, "oletustekstityksen saa pois myös toisen ääniraidan kanssa: ääni", hz)
    asetukset()

    print("J5. Tekstimuotoinen tekstitys (ASS)")
    r = toisto(subtitleIndex=5)
    if r:
        t = next((x for x in r["subtitles"] if x["index"] == 5), {})
        check(r["playMethod"] == "DirectPlay" and t.get("kind") == "text", "ei muunnosta tekstityksen takia", (r["playMethod"], t.get("kind")))
        for kentta in ("url", "assUrl"):
            u = t.get(kentta)
            with urllib.request.urlopen(u if u.startswith("http") else d.osoite + u, timeout=60) as x:
                check("Testirepliikki" in x.read().decode("utf-8", "replace"), f"tekstitys avautuu ({kentta})")

    print("J6. Työpöytäsovelluksen mpv")
    caps["natiivi"] = True
    for teksti, odotus in ((5, 1), (6, 2), (-1, "no")):
        r = toisto(subtitleIndex=teksti)
        check(r and r["playMethod"] == "DirectPlay" and r["mpvTekstitys"] == odotus, f"tekstitys {teksti} → mpv:n raita {odotus}",
              r and (r["playMethod"], r["mpvTekstitys"]))
    r = toisto(audioIndex=3)
    check(r and r["playMethod"] == "DirectPlay", "toinen ääniraita ilman muunnosta (mpv valitsee sen tiedostosta)", r and r["playMethod"])

    print("J7. Televisio: kirjastonäkymä ja 480p")
    kirjasto = d.kutsu("GET", "/api/libraries")[1]["libraries"][0]["id"]
    lyhyt = d.odota(lambda: next((i for i in (d.kutsu("GET", "/api/items?type=movie&limit=10")[1] or {}).get("items") or [] if i["id"] != k["id"]), None), 30)
    check(lyhyt, "toinen elokuva löytyi")
    if not lyhyt:
        return
    pitka = k["id"]
    for kysely, odotus in (("sort=name", [pitka, lyhyt["id"]]), ("sort=name&order=desc", [lyhyt["id"], pitka]), ("sort=length", [pitka, lyhyt["id"]]),
                           ("sort=length&order=asc", [lyhyt["id"], pitka]), ("sort=year", [lyhyt["id"], pitka])):
        # Luettelo pysyy muistissa viisi minuuttia; tämä on testin ensimmäinen haku, joten molemmat ovat jo kirjastossa.
        st, r = d.kutsu("GET", f"/api/nakyma/{kirjasto}?{kysely}")
        check(st == 200 and [i["id"] for i in r["items"]] == odotus and r["total"] == 2, f"järjestys {kysely}", (st, r if st != 200 else [i["name"] for i in r["items"]]))
    st, r = d.kutsu("GET", f"/api/nakyma/{kirjasto}/valinnat")
    check(st == 200 and r["total"] == 2, "suodattimien määrät", (st, r))
    tv = {"hevc": False, "av1": False, "vp9": False, "mkv": False, "webm": False, "ac3": False, "eac3": False, "opus": False, "flac": False, "hlsNative": True}
    st, r = d.kutsu("POST", f"/api/playback/{lyhyt['id']}", {"caps": tv, "startTicks": 0, "quality": "480p"})
    check(st == 200 and r["quality"]["applied"] == "480p" and r["playMethod"] == "Transcode", "480p muunnetaan", (st, r and r.get("quality"), r and r.get("playMethod")))
    if st == 200:
        ruutu, virhe = d.ffmpeg(r["url"], "-map", "0:v:0", "-frames:v", "1", "-pix_fmt", "gray", "-f", "rawvideo")
        check(400_000 <= len(ruutu) <= 854 * 480, "kuva on enintään 854×480", f"{len(ruutu)} kuvapistettä {virhe}")
        st, _ = d.kutsu("POST", "/api/playback/report", {"event": "start", "itemId": lyhyt["id"], "mediaSourceId": r["mediaSourceId"], "playSessionId": r["playSessionId"],
                                                         "playMethod": r["playMethod"], "positionTicks": 0, "isPaused": False, "laatuLaski": {"mista": "720p", "mihin": "480p", "syy": "testi"}})
        check(st in (200, 204), "raportti laadun laskusta", st)

    print("J8. Android TV: tiedoston oma kuvatekstitys")
    caps.update(natiivi=False, kuvatekstit=True)

    def oma(nimi, odotus, **valinnat):
        r = toisto(**valinnat)
        laji = next((x["kind"] for x in (r or {}).get("subtitles") or [] if x["index"] == 6), None)
        check(r and (r["playMethod"], r["defaultSubtitleIndex"], laji) == odotus, nimi, r and (r["playMethod"], r["defaultSubtitleIndex"], laji))
        return r

    r = oma("valittu kuvatekstitys ilman muunnosta", ("DirectPlay", 6, "embed"), subtitleIndex=6)
    check(r and r["bitrate"] > 100_000, "tiedoston bittinopeus soittimen puskurille", r and r["bitrate"])
    asetukset(subtitleLanguage="eng", subtitleMode="always")
    oma("profiilin oletustekstitys ilman muunnosta", ("DirectPlay", 6, "embed"))
    oma("oletustekstityksen saa pois", ("DirectPlay", -1, "embed"), subtitleIndex=-1)
    r = kuvateksti("oletustekstitys poltetaan, kun ääniraita vaatii muunnoksen: kuva", True, audioIndex=3)
    check(r and next(x["kind"] for x in r["subtitles"] if x["index"] == 6) == "burn", "muunnoksessa tekstitys on kuvassa", r and r["subtitles"])
    if r:
        hz = d.taajuus(r["url"])
        check(isinstance(hz, int) and abs(hz - 880) < 30, "oletustekstitys poltetaan, kun ääniraita vaatii muunnoksen: ääni", hz)
    asetukset()
    kuvateksti("valittu kuvatekstitys poltetaan, kun ääniraita vaatii muunnoksen", True, subtitleIndex=6, audioIndex=3)
    # Ääniraita tiedostosta: alkuperäinen ääni ilman muunnosta, jos soitin osaa koodekin.
    caps["aaniraidat"] = True

    def raita(nimi, odotus, **valinnat):
        r = toisto(**valinnat)
        check(r and (r["playMethod"], r["defaultAudioIndex"]) == odotus, nimi, r and (r["playMethod"], r["defaultAudioIndex"]))
        return r

    raita("valittu ääniraita ilman muunnosta", ("DirectPlay", 3), audioIndex=3)
    raita("valittu ääniraita ja kuvatekstitys ilman muunnosta", ("DirectPlay", 3), audioIndex=3, subtitleIndex=6)
    asetukset(audioLanguage="fin", audioLanguage2="eng", subtitleLanguage="eng", subtitleMode="always")
    raita("J3:ssa muistettu raita voittaa profiilin kielen", ("DirectPlay", 1))
    asetukset()
    aani("ääniraita, jota televisio ei osaa, kuuluu muunnettuna", 4, audioIndex=4)

    print("J9. Suora TV ja ensimmäinen tallenne")
    d.kutsu("POST", "/api/auth/local/reauth", {"password": salasana})
    d.csrf = (d.kutsu("GET", "/api/me")[1] or {}).get("csrf")
    c = suora_tv()

    def tallenteet(kesken):
        return [x for x in (d.kutsu("GET", "/api/livetv/recordings")[1] or {}).get("items") or [] if x["name"] == "Testiohjelma" and x["inProgress"] == kesken]

    if not c:
        return
    st, r = d.kutsu("POST", "/api/livetv/timers", {"programId": c["now"]["id"]})
    check(st == 200 and r.get("timerId"), "tallennus alkaa", (st, r))
    t0 = time.time()
    check(d.odota(lambda: tallenteet(True), 60), f"ensimmäinen tallenne näkyy jo tallennuksen aikana ({time.time() - t0:.0f} s)", d.kutsu("GET", "/api/livetv/recordings"))
    st, _ = d.kutsu("DELETE", f"/api/livetv/timers/{r['timerId']}")
    valmis = d.odota(lambda: tallenteet(False), 30)
    check(st == 204 and valmis, "lopetettu tallenne on valmis", (st, valmis))
    r = d.kutsu("POST", f"/api/playback/{valmis[0]['id']}", {"caps": caps, "startTicks": 0})[1] if valmis else None
    hz = d.taajuus(r["url"]) if r else None
    check(isinstance(hz, int) and abs(hz - 440) < 30, "tallenne toistuu", hz)


if __name__ == "__main__":
    main()
    print(f"\n{'Toisto toimii oikealla Jellyfinillä.' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)
