"""0.44.0: Android TV -sovellus emulaattorissa asennettua Deplexiä ja oikeaa Jellyfiniä vasten.

Ajetaan testin oikea_jellyfin_testi.py kautta uuteen asennukseen (CI: tv-e2e):

  python3 tools/testi/oikea_jellyfin_testi.py --media <kansio> --televisio <app-debug.apk>

Sovellus on koottu osoitteella http://10.0.2.2:8090 (emulaattorin nimi isäntäkoneelle). Portissa vastaa tämän testin oma
välittäjä, jolla yhteyden saa hitaaksi. Emulaattorin on oltava käynnissä; `ADB` = adb-komento lisävalitsimineen.

  T1 käynnistys: television valikkokieli, liittäminen koodilla, profiili ja PIN numeronäppäimillä
  T2 koti, sivupalkki ja kirjasto: järjestys, ja Takaisin palaa samaan korttiin
  T3 raidat ennen toistoa: kuvatekstitys ja toinen ääniraita tiedostosta ilman muunnosta
  T4 tekstityksen vaihto kesken toiston
  T5 tiedosto, jota soitin ei osaa purkaa, toistuu palvelimen muuntamana
  T6 hidas yhteys: laatu laskee, toisto jatkuu, ja seuraava toisto alkaa samalla laadulla
  T7 haku: tuloksiin pääsee nuolilla, ja haku säilyy elokuvan sivulla käytäessä
  T8 suora TV: kanava, ajastus oppaasta ja ajastuksen peruutus tallenteissa
  T9 sovellus ei kaatunut
"""
import asyncio
import os
import re
import shlex
import struct
import subprocess
import threading
import time
import xml.etree.ElementTree as ET

PAKETTI = "io.github.nrahkko.deplex.tv"
PORTTI = 8090
PIN = "2580"
ELOKUVAT = ("Purkamaton (2022)", "Raitatesti (2020)", "Raskas (2023)", "Televisiotesti (2021)")


class Valittaja:
    """TCP-välittäjä portista PORTTI Deplexiin; `kbit` rajoittaa nopeutta sovellukseen päin (0 = ei rajaa)."""

    def __init__(self, kohde):
        self.isanta, _, portti = kohde.split("//")[-1].partition(":")
        self.portti, self.kbit, self.varaa, self.hetki = int(portti or 80), 0, 0.0, time.monotonic()
        threading.Thread(target=lambda: asyncio.run(self.aja()), daemon=True).start()

    async def aja(self):
        p = await asyncio.start_server(self.yhteys, "127.0.0.1", PORTTI)
        async with p:
            await p.serve_forever()

    async def odota_vuoroa(self, n):
        while self.kbit:
            nyt, nopeus = time.monotonic(), self.kbit * 125.0
            self.varaa = min(nopeus / 4, self.varaa + (nyt - self.hetki) * nopeus)
            self.hetki = nyt
            if self.varaa >= min(n, nopeus / 4):
                self.varaa -= n
                return
            await asyncio.sleep(0.02)

    async def putki(self, lue, kirjoita, rajoita):
        try:
            while d := await lue.read(16384):
                if rajoita:
                    await self.odota_vuoroa(len(d))
                kirjoita.write(d)
                await kirjoita.drain()
        except OSError:
            pass
        finally:
            kirjoita.close()

    async def yhteys(self, lue, kirjoita):
        try:
            lue2, kirjoita2 = await asyncio.open_connection(self.isanta, self.portti)
        except OSError:
            kirjoita.close()
            return
        await asyncio.gather(self.putki(lue, kirjoita2, False), self.putki(lue2, kirjoita, True))


class Televisio:
    def __init__(self):
        self.adb = shlex.split(os.environ.get("ADB", "adb"))

    def aja(self, *a, aika=60):
        return subprocess.run([*self.adb, *a], capture_output=True, timeout=aika)

    def sh(self, komento, aika=60):
        return self.aja("shell", komento, aika=aika).stdout.decode("utf-8", "replace")

    def nappi(self, *nimet):
        """Kaukosäätimen painallukset; luku = odotus sekunteina."""
        for n in nimet:
            if isinstance(n, (int, float)):
                time.sleep(n)
            else:
                self.sh(f"input keyevent KEYCODE_{n}")
                time.sleep(0.3)

    def avaa(self):
        self.sh(f"am start -n {PAKETTI}/{PAKETTI}.MainActivity")

    def ruutu(self):
        """Näkyvät tekstit ja kohdistetun kohteen tekstit (Compose näkyy käytettävyysrajapinnasta)."""
        self.sh("uiautomator dump /sdcard/deplex.xml")
        x = self.aja("exec-out", "cat", "/sdcard/deplex.xml").stdout
        try:
            juuri = ET.fromstring(x)
        except ET.ParseError:
            return [], ""

        def tekstit(e):
            return [t for n in e.iter("node") for t in (n.get("text"), n.get("content-desc")) if t]

        kohdistetut = [tekstit(n) for n in juuri.iter("node") if n.get("focused") == "true"]
        # Sisin kohdistettu, jolla on tekstiä (ulommat näkymät ovat myös "kohdistettuja").
        kohdalla = min((k for k in kohdistetut if k), key=len, default=[])
        return tekstit(juuri), " ".join(kohdalla)

    def odota(self, kuvio, sekunteja=45):
        """Odottaa tekstiä ruudulle; palauttaa sen. Toisen sovelluksen ikkuna päällä: avataan Deplex uudelleen."""
        loppu = time.time() + sekunteja
        kaikki = []
        while time.time() < loppu:
            kaikki, _ = self.ruutu()
            for t in kaikki:
                if re.search(kuvio, t):
                    return t
            if PAKETTI not in self.sh("dumpsys activity activities | grep -m1 topResumedActivity"):
                self.avaa()
            time.sleep(1)
        print("    ruudulla:", kaikki[:40], flush=True)
        return None

    def siirry(self, kuvio, nappi, enintaan=8):
        """Painaa `nappi`-painiketta, kunnes kohdistus on tekstissä `kuvio`."""
        kohdalla = ""
        for _ in range(enintaan + 1):
            _, kohdalla = self.ruutu()
            if re.search(kuvio, kohdalla):
                return True
            self.nappi(nappi)
        print(f"    kohdistus: {kohdalla!r}, haettiin {kuvio!r}", flush=True)
        return False

    def kirjasto(self):
        """Kirjaston elokuvat ruudun järjestyksessä ja kohdistettu kortti (None = kohdistus muualla)."""
        kaikki, kohdalla = self.ruutu()
        jarjestys = [t for t in dict.fromkeys(kaikki) if t in ELOKUVAT]
        return jarjestys, next((t for t in jarjestys if t in kohdalla), None), kohdalla

    def kortille(self, alku):
        """Kohdistus kirjaston korttiin, jonka nimi alkaa näin; kortit ovat yhdellä rivillä."""
        jarjestys, nyt, kohdalla = [], None, ""
        for _ in range(8):
            jarjestys, nyt, kohdalla = self.kirjasto()
            haettu = next((i for i, t in enumerate(jarjestys) if t.startswith(alku)), None)
            if nyt and nyt.startswith(alku):
                return True
            if nyt is None or haettu is None:
                self.nappi("DPAD_DOWN" if kohdalla.startswith("Sort") else "DPAD_RIGHT")
            else:
                self.nappi("DPAD_RIGHT" if haettu > jarjestys.index(nyt) else "DPAD_LEFT")
        print(f"    kohdistus: {kohdalla!r}, haettiin {alku!r}, ruudulla {jarjestys}", flush=True)
        return False

    def loki(self):
        return self.aja("logcat", "-d", "-v", "raw", "-s", "Deplex:D").stdout.decode("utf-8", "replace")

    def tyhjenna_loki(self):
        self.aja("logcat", "-c")

    def odota_loki(self, kuvio, sekunteja=45):
        loppu = time.time() + sekunteja
        while time.time() < loppu:
            m = re.search(kuvio, self.loki())
            if m:
                return m.group(0)
            time.sleep(1)
        print("    loki:", "\n         ".join(self.loki().splitlines()[-12:]), flush=True)
        return None

    def kuva(self):
        r = self.aja("exec-out", "screencap").stdout
        w, h = struct.unpack("<II", r[:8])
        return w, h, r[len(r) - w * h * 4:]

    def palkki(self):
        """Montako prosenttia kuvatekstityksen paikasta on valkoista (oikea_jellyfin_testi.pgs)."""
        w, h, p = self.kuva()
        n = v = 0
        for y in range(int(h * 0.81), int(h * 0.91), 6):
            for x in range(int(w * 0.22), int(w * 0.78), 6):
                i = (y * w + x) * 4
                n += 1
                v += min(p[i:i + 3]) > 200
        return round(100 * v / n)

    def liikkuu(self):
        """Muuttuuko kuva kahden sekunnin aikana (toisto on käynnissä)."""
        w, h, a = self.kuva()
        time.sleep(2)
        _, _, b = self.kuva()
        kohdat = range(0, w * h * 4, 4 * 997)
        return sum(a[i:i + 3] != b[i:i + 3] for i in kohdat) > len(kohdat) / 200


def odota(ehto, sekunteja):
    loppu = time.time() + sekunteja
    while time.time() < loppu:
        if ehto():
            return True
        time.sleep(1)
    return False


def tee_elokuvat(media, ffmpeg, pgs):
    """Purkamaton: Matroskan DVB-tekstitykseltä puuttuu CodecPrivate, ja Media3 hylkää koko tiedoston. Raskas: 6 Mbit/s.

    Pituudet: Raskas 180 s, Purkamaton 108 s (tekstitys on kuvaa pidempi), Raitatesti 60 s ja Televisiotesti 12 s."""
    k = os.path.join(media, "movies", "Purkamaton (2022)")
    os.makedirs(k, exist_ok=True)
    pgs(os.path.join(k, "t.sup"))
    ffmpeg(k, "-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=40", "-f", "lavfi", "-i", "sine=440:d=40", "-fix_sub_duration", "-i", "/m/t.sup", "-map", "0", "-map", "1", "-map", "2",
           "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-c:s", "dvb_subtitle", "-t", "39",
           "/m/Purkamaton (2022).mkv")
    os.remove(os.path.join(k, "t.sup"))
    k = os.path.join(media, "movies", "Raskas (2023)")
    os.makedirs(k, exist_ok=True)
    ffmpeg(k, "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=25:d=20", "-f", "lavfi", "-i", "sine=440:d=20", "-vf", "noise=alls=40:allf=t", "-c:v", "libx264", "-preset", "ultrafast",
           "-b:v", "6M", "-minrate", "6M", "-maxrate", "6M", "-bufsize", "6M", "-g", "25", "-pix_fmt", "yuv420p", "-c:a", "aac", "/m/osa.mkv")
    with open(os.path.join(k, "l.txt"), "w") as f:
        f.write("file 'osa.mkv'\n" * 9)
    ffmpeg(k, "-f", "concat", "-i", "/m/l.txt", "-c", "copy", "/m/Raskas (2023).mkv")
    for t in ("osa.mkv", "l.txt"):
        os.remove(os.path.join(k, t))


def suora_tv(tv, d, check):
    """Alkaa kirjastosta. Kanavalla "Testikanava" menee "Testiohjelma" ja sen jälkeen "Seuraava ohjelma"."""
    print("T8. Suora TV")
    check(tv.odota("^Live TV$", 20) and tv.siirry("^Testit$", "DPAD_LEFT", 4) and tv.siirry("^Live TV$", "DPAD_UP", 2), "suora TV sivupalkissa")
    tv.nappi("DPAD_CENTER")
    check(tv.odota("^Testikanava$", 30) and tv.odota("^Testiohjelma$", 5), "kanavalista ohjelmineen")
    tv.nappi("DPAD_CENTER", 3)
    check(odota(tv.liikkuu, 60), "kanava avautuu")
    tv.nappi("BACK", 1)
    check(tv.odota("^Programme guide$", 30) and tv.siirry("Testikanava", "DPAD_DOWN", 0), "takaisin kanavan riville")
    check(tv.siirry("Programme guide", "DPAD_UP", 3), "ohjelmaopas listan yllä")
    tv.nappi("DPAD_CENTER")
    tv.odota("^OK: watch now$", 30)
    tv.nappi("DPAD_RIGHT", 0.5)
    check(tv.odota("^Seuraava ohjelma$", 10) and tv.odota("^Starts at", 10), "tuleva ohjelma")
    tv.nappi("DPAD_CENTER")
    check(tv.odota("Record: press OK again", 10), "ensimmäinen OK kysyy")
    tv.nappi("DPAD_CENTER")
    check(tv.odota("^Recording scheduled", 20), "toinen OK ajastaa")
    tv.nappi("BACK", 1)
    check(tv.siirry("Recordings", "DPAD_DOWN", 2), "tallenteet oppaan alla")
    tv.nappi("DPAD_CENTER")
    check(tv.odota("^Seuraava ohjelma$", 30) and tv.siirry("^Cancel recording$", "DPAD_RIGHT", 2), "ajastus tallenteissa")
    tv.nappi("DPAD_CENTER", 0.5)
    check(tv.odota("^Confirm", 10), "peruutus kysytään")
    tv.nappi("DPAD_CENTER")
    check(d.odota(lambda: d.kutsu("GET", "/api/livetv/timers")[1]["timers"] == [], 10), "ajastus peruttu palvelimelta")


def testaa(d, apk, check):
    """`d` = oikea_jellyfin_testi.Deplex, kirjautuneena pääkäyttäjän profiiliin; kirjastossa ovat jo testielokuvat."""
    tv = Televisio()
    verkko = Valittaja(d.osoite)

    print("T1. Käynnistys ja liittäminen")
    r = tv.aja("install", "-r", "-g", apk, aika=300)
    check(r.returncode == 0, "sovellus asentuu", (r.stdout + r.stderr).decode()[-300:])
    tv.sh("settings put global window_animation_scale 0; settings put global transition_animation_scale 0")
    tv.tyhjenna_loki()
    tv.avaa()
    koodi = tv.odota(r"^[0-9A-Z]{4}-[0-9A-Z]{4}$", 120)
    check(koodi, "liittämiskoodi näkyy")
    if not koodi:
        return
    check(tv.odota("Connect this TV", 10), "tekstit television valikkokielellä (englanti)")
    st, r = d.kutsu("POST", "/api/laite/hyvaksy", {"code": koodi, "approve": True, "name": "Testitelevisio"})
    check(st == 200, "liittäminen hyväksytty", (st, r))
    check(tv.odota("Who.s watching", 60), "profiilin valinta")
    tv.nappi("DPAD_CENTER")
    check(tv.odota("^PIN: Testi$", 30), "pääprofiili kysyy PIN-koodin")
    tv.nappi(*PIN, "DPAD_CENTER")

    print("T2. Koti ja kirjasto")
    check(tv.odota("^Settings$", 60) and tv.siirry("^Home$", "DPAD_LEFT", 2), "koti ja sivupalkki")
    check(tv.siirry("^Testit$", "DPAD_DOWN", 4), "kirjasto sivupalkissa")
    tv.nappi("DPAD_CENTER")
    check(tv.odota("^4 videos$", 60), "kirjaston koko")
    jarjestys, nyt, _ = tv.kirjasto()
    check(jarjestys == list(ELOKUVAT) and nyt == ELOKUVAT[0], "nimen mukaan, kohdistus ensimmäisessä kortissa", (jarjestys, nyt))
    tv.nappi("DPAD_UP", "DPAD_CENTER")
    check(tv.odota("^Release year$", 20), "järjestyslista")
    tv.siirry("Length", "DPAD_DOWN", 5)
    tv.nappi("DPAD_CENTER", 2)
    check(tv.odota("Sort: Length, longest first", 20), "järjestys pituuden mukaan")
    jarjestys = [t.split()[0] for t in tv.kirjasto()[0]]
    check(jarjestys == ["Raskas", "Purkamaton", "Raitatesti", "Televisiotesti"], "pisin ensin", jarjestys)
    check(tv.kortille("Raitatesti"), "kortti nuolilla")
    tv.nappi("DPAD_CENTER")

    print("T3. Raidat ennen toistoa")
    check(tv.odota("^Subtitles: Default$", 60), "elokuvan sivu")
    tv.siirry("^Audio track", "DPAD_DOWN", 2)
    tv.nappi("DPAD_CENTER")
    check(tv.odota("^Sámi", 20) and tv.siirry("^Sámi", "DPAD_DOWN", 5), "ääniraidat kielen nimellä")
    tv.nappi("DPAD_CENTER", 1)
    tv.siirry("^Subtitles", "DPAD_RIGHT", 2)
    tv.nappi("DPAD_CENTER")
    check(tv.odota(r"^English \(PGS\)", 20) and tv.siirry(r"English \(PGS\)", "DPAD_DOWN", 5), "kuvatekstitys valikossa")
    tv.nappi("DPAD_CENTER", 1)
    tv.nappi("DPAD_UP")
    tv.siirry("^Play$", "DPAD_LEFT", 2)
    tv.tyhjenna_loki()
    tv.nappi("DPAD_CENTER")
    check(tv.odota_loki("avataan DirectPlay, ääni 3, tekstitys 6"), "suora toisto valituilla raidoilla")
    check(tv.odota_loki("ääniraita 3 tiedostosta: (sme|se)"), "soitin vaihtoi ääniraidan tiedostosta")
    check(odota(lambda: tv.palkki() > 90, 30), "kuvatekstitys näkyy", f"valkoista {tv.palkki()} %")
    check(tv.liikkuu(), "kuva liikkuu")

    print("T4. Tekstityksen vaihto toiston aikana")
    # Ohjaimet, alarivi (vikailmoitus, ääniraita, ajoitus, tekstitys) ja valikosta seuraava ylempi: ASS.
    tv.nappi("DPAD_DOWN", 0.6, "DPAD_DOWN", "DPAD_DOWN", "DPAD_RIGHT", "DPAD_RIGHT", "DPAD_RIGHT", "DPAD_CENTER", 1.5, "DPAD_UP", "DPAD_CENTER")
    check(tv.odota_loki(r"tekstitys: 6 → 5 \(text\)", 20), "tekstimuotoinen raita valittu")
    check(odota(lambda: tv.palkki() < 90, 20), "kuvatekstitys poistui")
    check(tv.loki().count("avataan ") == 1, "toisto ei alkanut alusta", tv.loki())
    tv.nappi("BACK", 1)
    if not tv.odota("^Subtitles: English", 6):
        tv.nappi("BACK")   # ensimmäinen Takaisin sulki vain ohjaimet
    check(tv.odota("^Subtitles: English", 30), "takaisin elokuvan sivulle, valinnat säilyivät")
    tv.nappi("BACK", 1)
    check(tv.odota("^4 videos$", 30) and (tv.kirjasto()[1] or "").startswith("Raitatesti"), "takaisin samaan korttiin", tv.kirjasto())

    print("T5. Tiedosto, jota soitin ei osaa")
    check(tv.kortille("Purkamaton"), "elokuva löytyy")
    tv.nappi("DPAD_CENTER")
    tv.odota("^Play$", 30)
    tv.tyhjenna_loki()
    tv.nappi("DPAD_CENTER")
    check(tv.odota_loki("ei toistu sellaisenaan"), "soitin hylkäsi tiedoston")
    check(tv.odota_loki("avataan Transcode"), "palvelin muuntaa sen")
    check(odota(tv.liikkuu, 60), "kuva liikkuu")
    tv.nappi("BACK", 1)
    if not tv.odota("^Play$|^Continue", 6):
        tv.nappi("BACK")
    tv.odota("^Play$|^Continue", 30)
    tv.nappi("BACK", 1)

    print("T6. Hidas yhteys")
    tv.odota("^4 videos$", 30)
    check(tv.kortille("Raskas"), "raskas elokuva")
    tv.nappi("DPAD_CENTER")
    tv.odota("^Play$", 30)
    tv.tyhjenna_loki()
    tv.nappi("DPAD_CENTER")
    check(tv.odota_loki("avataan DirectPlay"), "alkaa alkuperäisenä")
    verkko.kbit = 2500
    lasku = tv.odota_loki(r"hidas yhteys \(.*\): laatu \S+ → 720p", 150)
    verkko.kbit = 0
    check(lasku, "laatu laskee tasoon, joka keventää (1080p-raja ei keventäisi)")
    check(tv.odota_loki("avataan Transcode", 60) and odota(tv.liikkuu, 60), "toisto jatkuu")
    tv.nappi("BACK", 1)
    if not tv.odota("^Continue|^Play$", 6):
        tv.nappi("BACK")
    tv.odota("^Continue|^Play$", 30)
    tv.tyhjenna_loki()
    tv.nappi("DPAD_CENTER")
    check(tv.odota_loki(r"laatu 720p \(aloitus\)"), "seuraava toisto alkaa samalla laadulla (kodin ulkopuolella)")

    tv.nappi("BACK", 1)
    if not tv.odota("^Continue|^Play$", 6):
        tv.nappi("BACK")
    tv.odota("^Continue|^Play$", 30)
    tv.nappi("BACK", 1)

    print("T7. Haku")
    tv.odota("^4 videos$", 30)
    check(tv.siirry("^Testit$", "DPAD_LEFT", 4) and tv.siirry("^Search$", "DPAD_UP", 3), "haku sivupalkissa")
    tv.nappi("DPAD_CENTER")
    check(tv.odota("^Type a title", 20), "hakukenttä")
    tv.sh("input text purka")
    check(tv.odota("^Purkamaton", 30), "tulos")
    # adb:n painallukset tulevat näennäislaitteesta, kuten television oma säädin HDMI-johdon yli.
    if "mInputShown=true" in tv.sh("dumpsys input_method"):
        tv.nappi("BACK", 1)
    tv.nappi("DPAD_DOWN", 0.5)
    check(tv.siirry("Purkamaton", "DPAD_DOWN", 0), "nuoli alas vie tuloksiin")
    tv.nappi("DPAD_CENTER")
    check(tv.odota("^Continue|^Play$", 30), "tuloksesta elokuvan sivulle")
    tv.nappi("BACK", 1)
    check(tv.odota("^purka$", 20) and tv.siirry("Purkamaton", "DPAD_DOWN", 0), "haku ja kohdistus säilyivät")

    tv.nappi("BACK", 1)
    if not tv.odota("^Live TV$", 8):
        tv.nappi("BACK", 1)

    suora_tv(tv, d, check)

    print("T9. Kaatumiset")
    kaatui = tv.aja("logcat", "-d", "-b", "crash").stdout.decode("utf-8", "replace")
    check(PAKETTI not in kaatui, "ei kaatumisia", kaatui[-1500:])
