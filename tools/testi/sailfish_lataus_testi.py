"""0.30.0: Sailfishin offline-lataukset (sailfish/src/lataaja.h) Qt5:llä ilman Silicaa, oikeaa ydintä ja oikeaa
matkaversioiden tekijää vasten. Laite paritetaan kuten Sailfish-sovellus (DeplexSailfish/-tunniste, Bearer).

  F1 matkaversio laitteen tunnisteella: valmistelu ja tila
  F2 lataus sovelluksen kansioon: video, tekstitys ja juliste; video tavulleen sama kuin palvelimella
  F3 jatko: keskeneräinen osa jatkuu Range-pyynnöllä (alku säilyy, loppu haetaan)
  F4 käyttöliittymä (Silica-tynkä): Lataukset-sivu ja soitin ladatulla tiedostolla ilman QML-virheitä
  F5 rajat: toisen palvelimen osoite, väärä avain ja polku ulos hylätään
  F6 poisto vie tiedostot
  F7 päivitys: paketti julkaisusta SHA256SUMSia vasten, ilman laitetunnistetta; väärä summa hylätään
"""
import hashlib
import http.server
import threading
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, jf_ctl, ydin_log_count  # noqa: E402
from laite_testi import poll, start, tv  # noqa: E402
from matka_testi import FFMPEG, KANSIO, LOKI, MEDIA, tiedostot  # noqa: E402
from omat_testi import login  # noqa: E402

JUURI = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
UA = "DeplexSailfish/0.30.0-testi"
PALVELIN = f"http://{CORE[0]}:{CORE[1]}"


def kaanna(tyo):
    src = os.path.join(JUURI, "sailfish", "src")
    moc = "/usr/lib/qt5/bin/moc" if os.path.exists("/usr/lib/qt5/bin/moc") else "/usr/lib/x86_64-linux-gnu/qt5/bin/moc"
    for h in ("lataaja", "asetukset", "paivitys"):
        subprocess.run([moc, os.path.join(src, f"{h}.h"), "-o", os.path.join(tyo, f"moc_{h}.cpp")], check=True)
    liput = subprocess.run(["pkg-config", "--cflags", "--libs", "Qt5Core", "Qt5Network", "Qt5Qml"], capture_output=True, text=True).stdout.split()
    ohjelma = os.path.join(tyo, "lataaja_testi")
    k = subprocess.run(["g++", "-std=c++14", "-fPIC", "-Wall", '-DDEPLEX_VERSIO="0.30.0-testi"', "-I", src,
                        os.path.join(JUURI, "sailfish", "testi", "lataaja_testi.cpp"), os.path.join(tyo, "moc_lataaja.cpp"),
                        os.path.join(tyo, "moc_asetukset.cpp"), os.path.join(tyo, "moc_paivitys.cpp"), "-o", ohjelma] + liput, capture_output=True, text=True)
    check("lataaja kääntyy (Qt5, -Wall)", k.returncode == 0 and "warning" not in k.stderr, k.stderr[-1500:])
    sovellus = os.path.join(tyo, "deplex")
    liput = subprocess.run(["pkg-config", "--cflags", "--libs", "Qt5Quick", "Qt5Qml", "Qt5Network", "Qt5Gui", "Qt5Core"], capture_output=True, text=True).stdout.split()
    k = subprocess.run(["g++", "-std=c++14", "-fPIC", "-DDEPLEX_EI_SAILFISHAPP", '-DDEPLEX_VERSIO="0.0.0-testi"', "-I", src, os.path.join(src, "harbour-deplex.cpp"),
                        os.path.join(tyo, "moc_lataaja.cpp"), os.path.join(tyo, "moc_asetukset.cpp"), os.path.join(tyo, "moc_paivitys.cpp"), "-o", sovellus] + liput,
                       capture_output=True, text=True)
    check("sovellus kääntyy (Qt5)", k.returncode == 0, k.stderr[-1500:])
    return ohjelma, sovellus


def kayttoliittyma(tyo, sovellus, token, avain):
    ui = os.path.join(tyo, "ui")
    shutil.copytree(os.path.join(JUURI, "sailfish", "qml"), os.path.join(ui, "qml"))
    for kansio, _, nimet in os.walk(os.path.join(ui, "qml")):
        for t in nimet:
            if t.endswith(".qml"):
                p = os.path.join(kansio, t)
                rivit = [r for r in open(p, encoding="utf-8") if "EnterKey." not in r]
                open(p, "w", encoding="utf-8").writelines(rivit)
    hakemisto = os.path.join(tyo, "config", "io.github.nrahkko", "harbour-deplex")
    os.makedirs(hakemisto, exist_ok=True)
    with open(os.path.join(hakemisto, "asetukset.ini"), "w") as f:
        f.write(f"[General]\npalvelin={PALVELIN}\ntunniste={token}\nlaiteId=x\n")
    sivut = "file://" + os.path.join(ui, "qml", "pages") + "/"
    ohjelma = [{"sivu": sivut + "Lataukset.qml"}, {"sivu": sivut + "Soitin.qml", "ominaisuudet": {"latausAvain": avain}},
               {"toiminto": "valitseTeksti", "argumentit": [None]}, {"sivu": sivut + "Lataukset.qml", "ominaisuudet": {"eiVerkkoa": True}}]
    env = dict(os.environ, QT_QPA_PLATFORM="offscreen", XDG_CONFIG_HOME=os.path.join(tyo, "config"), XDG_DATA_HOME=os.path.join(tyo, "data"),
               QT_QUICK_BACKEND="software", QML2_IMPORT_PATH=os.path.join(JUURI, "tools", "testi", "sailfish_tynka"))
    try:
        ajo = subprocess.run([sovellus, "--sivut", json.dumps(ohjelma)], cwd=ui, capture_output=True, text=True, env=env, timeout=120)
        loki = ajo.stdout + ajo.stderr
    except subprocess.TimeoutExpired as e:
        loki = "AIKAKATKAISU " + str(e.stdout or b"")[-1500:] + str(e.stderr or b"")[-1500:]
    rivit = loki.splitlines()
    avatut = [r.split("TYNKÄ sivu ", 1)[1] for r in rivit if "TYNKÄ sivu " in r]
    check("sivut avautuivat (Lataukset, soitin, Lataukset ilman verkkoa)", "TYNKÄ valmis" in loki and len([a for a in avatut if a.startswith(sivut)]) >= 3, rivit[-30:])
    virheet = [r for r in rivit if "TYNKÄ-VIRHE" in r or (("/qml/" in r or "qml:" in r) and any(
        x in r for x in ("Error", "error", "Cannot", "Unable", "non-existent", "is not", "undefined", "null", "Invalid")))]
    check("ei QML-virheitä", not virheet, virheet[:25])
    puuttuu = [r for r in rivit if "Tiedosto puuttuu" in r or "File missing" in r]
    check("soitin löysi ladatun tiedoston", not puuttuu, puuttuu)


class Julkaisut(http.server.SimpleHTTPRequestHandler):
    otsakkeet = []

    def do_GET(self):
        Julkaisut.otsakkeet.append(dict(self.headers))
        return super().do_GET()

    def log_message(self, *a):
        pass


def aja(ohjelma, tyo, token, kansio, *args, palvelin=PALVELIN):
    env = dict(os.environ, XDG_CONFIG_HOME=os.path.join(tyo, "config"), XDG_DATA_HOME=os.path.join(tyo, "data"), QT_QPA_PLATFORM="offscreen")
    r = subprocess.run([ohjelma, palvelin, token, kansio, *args], capture_output=True, text=True, env=env, timeout=180)
    return r.returncode, r.stdout, r.stderr


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    _, muunnos = tiedostot()
    iid = jf_ctl("/_test/lisaa", {"avain": "matka-sailfish", "kentat": {
        "Name": "Sailfish-elokuva", "Type": "Movie", "Library": "Elokuvat", "ProductionYear": 2025, "OfficialRating": "K-7",
        "RunTimeTicks": 8 * 10_000_000, "Container": "webm", "Media": "webm", "Path": muunnos, "DateCreated": "2026-12-12T10:00:00Z"}})["Id"]
    tekija = subprocess.Popen([os.environ.get("MATKA_BIN", os.path.join(JUURI, "target", "debug", "deplex-matka"))],
                              env=dict(os.environ, MATKA_KANSIO=KANSIO, MATKA_JUURET=MEDIA, MATKA_FFMPEG=FFMPEG, MATKA_KOODERI="libx264"),
                              stdout=open(os.path.join(LOKI, "matka-tekija-sailfish.log"), "w"), stderr=subprocess.STDOUT)
    tyo = tempfile.mkdtemp(prefix="sfos-lataus-")
    try:
        a, me = login("testi-sub-sailfish-lataus", "Sailfish Lataus", ["role-admin"])
        _, libs, _ = a.api("GET", "/api/libraries")
        st, aikuinen, _ = a.api("POST", "/api/profiles", {"name": "Puhelin Aikuinen", "kind": "adult", "allowedLibraries": [x["id"] for x in libs["libraries"]],
                                                          "avatarColor": "#2196f3"}, csrf=me["csrf"])
        _, js, _ = start("Jolla")
        a.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True, "name": "Jolla"}, csrf=me["csrf"])
        token = poll(js["poll"])[1]["token"]
        h = {"User-Agent": UA}
        tv("POST", "/api/session/profile", {"profileId": aikuinen["id"]}, token=token, extra=h)

        print("F1. Matkaversio laitteen tunnisteella")
        st, v, _ = tv("POST", f"/api/items/{iid}/matka", {}, token=token, extra=h)
        check("pyyntö jonoon", st == 200 and v.get("avain"), (st, v))
        avain = v["avain"]
        loppu = time.time() + 120
        while time.time() < loppu and v.get("tila") not in ("valmis", "virhe"):
            time.sleep(1)
            st, v, _ = tv("GET", f"/api/items/{iid}/matka", None, token=token, extra=h)
        check("valmis", v.get("tila") == "valmis" and v.get("video"), v)

        print("F2. Lataus kansioon")
        ohjelma, sovellus = kaanna(tyo)
        kansio = os.path.join(tyo, "data", "io.github.nrahkko", "harbour-deplex", "lataukset")
        _, kohde, _ = tv("GET", f"/api/items/{iid}", None, token=token, extra=h)
        juliste = (kohde.get("images") or {}).get("poster") or (kohde.get("images") or {}).get("primary") or ""
        check("kohteella on juliste", juliste.startswith("/img/"), kohde.get("images"))
        tiedot = {"avain": avain, "itemId": iid, "lahdeId": v.get("lahdeId", ""), "nimi": v.get("nimi", ""), "tyyppi": "movie",
                  "kesto": 8, "video": v["video"], "tekstit": v.get("tekstit", []), "juliste": juliste}
        koodi, out, err = aja(ohjelma, tyo, token, kansio, "lisaa", json.dumps(tiedot))
        lista = json.loads(out.strip().splitlines()[-1]) if out.strip() else []
        l = lista[0] if lista else {}
        check("lataus valmis", koodi == 0 and l.get("tila") == "valmis", (koodi, out[-500:], err[-500:]))
        palvelimen = open(os.path.join(KANSIO, "valmis", f"{avain}.mp4"), "rb").read()
        video = os.path.join(kansio, f"{avain}.mp4")
        check("video tavulleen sama", os.path.isfile(video) and open(video, "rb").read() == palvelimen)
        check("tekstitys kansiossa (WebVTT)", os.path.isfile(os.path.join(kansio, f"{avain}.0.vtt")) and open(os.path.join(kansio, f"{avain}.0.vtt"), "rb").read().startswith(b"WEBVTT"))
        check("juliste kansiossa", os.path.isfile(os.path.join(kansio, f"{avain}.jpg")))
        koodi, out, _ = aja(ohjelma, tyo, token, kansio, "lista", avain)
        check("soittimen osoite on paikallinen tiedosto", f"VIDEO file://{video}" in out, out[-300:])

        print("F3. Jatko keskeytyneestä")
        aja(ohjelma, tyo, token, kansio, "poista", avain)
        puoli = len(palvelimen) // 2
        os.makedirs(kansio, exist_ok=True)
        open(os.path.join(kansio, f"{avain}.mp4.osa"), "wb").write(palvelimen[:puoli])
        koodi, out, err = aja(ohjelma, tyo, token, kansio, "lisaa", json.dumps(tiedot))
        check("jatko valmis", koodi == 0 and '"tila":"valmis"' in out, (out[-400:], err[-300:]))
        check("jatkettu tiedosto tavulleen sama", open(video, "rb").read() == palvelimen)

        print("F4. Käyttöliittymä")
        kayttoliittyma(tyo, sovellus, token, avain)

        print("F5. Rajat")
        koodi, out, _ = aja(ohjelma, tyo, token, kansio, "lisaa", json.dumps(dict(tiedot, avain="0" * 24, video="https://evil.example.com/x.mp4")))
        check("toisen palvelimen osoite hylätään", "VIRHE" in out and "palvelimen" in out, out)
        koodi, out, _ = aja(ohjelma, tyo, token, kansio, "lisaa", json.dumps(dict(tiedot, avain="../../x", video=v["video"])))
        check("väärä avain hylätään", "VIRHE" in out and "avain" in out, out)
        koodi, out, _ = aja(ohjelma, tyo, token, kansio, "lisaa", json.dumps(dict(tiedot, avain="1" * 24, video="/api/../../etc/passwd")))
        check("polku palvelimen ulkopuolelle hylätään", "VIRHE" in out, out)

        print("F6. Poisto")
        koodi, out, _ = aja(ohjelma, tyo, token, kansio, "poista", avain)
        check("lista tyhjä", out.strip().splitlines()[-1] == "[]", out)
        check("tiedostot pois", not any(n.startswith(avain) for n in os.listdir(kansio)), os.listdir(kansio))

        print("F7. Päivitys")
        julkaisut = os.path.join(tyo, "julkaisut")
        os.makedirs(os.path.join(julkaisut, "v9.9.9"))
        os.makedirs(os.path.join(julkaisut, "v9.9.8"))
        paketti = os.urandom(300_000)
        open(os.path.join(julkaisut, "v9.9.9", "harbour-deplex-9.9.9.aarch64.rpm"), "wb").write(paketti)
        open(os.path.join(julkaisut, "v9.9.9", "SHA256SUMS"), "w").write(
            f"{hashlib.sha256(b'x').hexdigest()}  deplex-desktop-9.9.9-amd64.deb\n{hashlib.sha256(paketti).hexdigest()}  harbour-deplex-9.9.9.aarch64.rpm\n")
        open(os.path.join(julkaisut, "v9.9.8", "harbour-deplex-9.9.8.aarch64.rpm"), "wb").write(paketti)
        open(os.path.join(julkaisut, "v9.9.8", "SHA256SUMS"), "w").write(f"{hashlib.sha256(b'muu').hexdigest()}  harbour-deplex-9.9.8.aarch64.rpm\n")
        palvelu = http.server.ThreadingHTTPServer(("127.0.0.1", 0), lambda *a: Julkaisut(*a, directory=julkaisut))
        threading.Thread(target=palvelu.serve_forever, daemon=True).start()
        juuri = f"http://127.0.0.1:{palvelu.server_address[1]}"
        lataus = os.path.join(tyo, "Downloads")
        os.environ["DEPLEX_PAIVITYS_ARCH"] = "aarch64"
        try:
            _, out, err = aja(ohjelma, tyo, "", lataus, "paivita", "9.9.9", palvelin=juuri)
            rpm = os.path.join(lataus, "harbour-deplex-9.9.9.aarch64.rpm")
            check("paketti ladattu ja tarkistettu", f"PAIVITYS valmis file://{rpm}" in out and open(rpm, "rb").read() == paketti, (out, err[-300:]))
            check("julkaisuihin ei lähetetty laitetunnistetta", Julkaisut.otsakkeet and all("Authorization" not in h for h in Julkaisut.otsakkeet), Julkaisut.otsakkeet)
            _, out, _ = aja(ohjelma, tyo, "", lataus, "paivita", "9.9.8", palvelin=juuri)
            check("väärä summa hylätään eikä tiedostoa jää", "PAIVITYS virhe" in out and not any(n.startswith("harbour-deplex-9.9.8") for n in os.listdir(lataus)), (out, os.listdir(lataus)))
            _, out, _ = aja(ohjelma, tyo, "", lataus, "paivita", "../9", palvelin=juuri)
            check("virheellinen versio hylätään", "PAIVITYS virhe" in out, out)
        finally:
            palvelu.shutdown()
            os.environ.pop("DEPLEX_PAIVITYS_ARCH", None)
    finally:
        tekija.terminate()
        tekija.wait(10)
        shutil.rmtree(tyo, ignore_errors=True)
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Sailfishin lataukset toimivat.")


if __name__ == "__main__":
    main()
