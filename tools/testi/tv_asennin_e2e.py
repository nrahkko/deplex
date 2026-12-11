"""0.25.0: työpöytäsovelluksen TV-asentimen (Android TV) päästä päähän -testi.

Oikea sovellus (debug-käännös) Xvfb:ssä tauri-driverin kautta. Julkaisu on paikallinen HTTP-palvelin, jossa on oikea
Deplexin TV-APK (DEPLEX_TESTI_APK, oletus: haetaan v0.24.0 GitHubista) ja sen SHA256SUMS. Televisio on ADB-jäljitelmä
(mock_adb.py), joka tarkistaa allekirjoitukset oikeasti ja kirjaa asennetun paketin tiivisteen.

  V1 TV-ikkunan komennot eivät ole aloitussivun käytössä
  V2 internetin osoite hylätään (vain kotiverkko)
  V3 julkaisun tiiviste ei täsmää → ei asennusta
  V4 asennus: televisio hyväksyy avaimen, oikea APK asennetaan tavulleen, sovellus avataan, sivu kertoo valmiista
  V5 sama avain uudelleen: televisio ei kysy (avain on tallessa sovelluskansiossa, 0600)
  V6 televisio hylkää yhteyden → selkeä virhe
"""
import hashlib
import http.server
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
import json

sys.path.insert(0, os.path.dirname(__file__))
import tyopoyta_e2e as t  # noqa: E402

check = t.check
VERSIO = next(r.split('"')[1] for r in open(os.path.join(t.JUURI, "desktop", "Cargo.toml")) if r.startswith("version"))


def julkaisupalvelin(hakemisto):
    class K(http.server.SimpleHTTPRequestHandler):
        def __init__(self, *a, **k):
            super().__init__(*a, directory=hakemisto, **k)

        def log_message(self, *a):
            pass
    p = http.server.ThreadingHTTPServer(("127.0.0.1", 0), K)
    threading.Thread(target=p.serve_forever, daemon=True).start()
    return p


def main():
    tmp = tempfile.mkdtemp(prefix="deplex-tvasennin-")
    apk = os.environ.get("DEPLEX_TESTI_APK")
    if not apk:
        apk = os.path.join(tmp, "lahde.apk")
        urllib.request.urlretrieve("https://github.com/nrahkko/deplex/releases/download/v0.24.0/deplex-tv-0.24.0.apk", apk)
    data = open(apk, "rb").read()
    tiiviste = hashlib.sha256(data).hexdigest()
    jul = os.path.join(tmp, "julkaisut", f"v{VERSIO}")
    os.makedirs(jul)
    open(os.path.join(jul, f"deplex-tv-{VERSIO}.apk"), "wb").write(data)
    sums = os.path.join(jul, "SHA256SUMS")
    open(sums, "w").write(f"{'0' * 64}  deplex-tv-{VERSIO}.apk\n")
    palvelin = julkaisupalvelin(os.path.join(tmp, "julkaisut"))
    adb_loki, adb_loki2 = os.path.join(tmp, "adb.json"), os.path.join(tmp, "adb2.json")
    adb = subprocess.Popen([sys.executable, os.path.join(t.JUURI, "tools", "testi", "mock_adb.py"), "5597"],
                           env=dict(os.environ, MOCK_ADB_LOKI=adb_loki, MOCK_ADB_VIIVE="1.5"))
    adb2 = subprocess.Popen([sys.executable, os.path.join(t.JUURI, "tools", "testi", "mock_adb.py"), "5598"],
                            env=dict(os.environ, MOCK_ADB_LOKI=adb_loki2, MOCK_ADB_VIIVE="0.3", MOCK_ADB_HYLKAA="1"))
    env = dict(os.environ, DISPLAY=":96", XDG_CONFIG_HOME=os.path.join(tmp, "config"), XDG_DATA_HOME=os.path.join(tmp, "data"),
               XDG_CACHE_HOME=os.path.join(tmp, "cache"), LANG="fi_FI.UTF-8", WEBKIT_DISABLE_COMPOSITING_MODE="1",
               DEPLEX_TESTI_TV="1", DEPLEX_TESTI_JULKAISUT=f"http://127.0.0.1:{palvelin.server_address[1]}")
    xvfb = subprocess.Popen(["Xvfb", ":96", "-screen", "0", "1440x900x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    ajuri = subprocess.Popen([shutil.which("tauri-driver") or os.path.expanduser("~/.cargo/bin/tauri-driver")], env=env,
                             stdout=open(os.path.join(tmp, "ajuri.log"), "w"), stderr=subprocess.STDOUT)
    time.sleep(2)
    w = None
    try:
        w = t.Ikkuna()
        kahvat = t.wd("GET", w.s + "/window/handles")
        for _ in range(20):
            if len(kahvat) >= 2:
                break
            time.sleep(0.5)
            kahvat = t.wd("GET", w.s + "/window/handles")
        check(len(kahvat) >= 2, "TV-ikkuna avautui", kahvat)

        def ikkunaan(osoite_sisaltaa):
            for k in t.wd("GET", w.s + "/window/handles"):
                t.wd("POST", w.s + "/window", {"handle": k})
                if osoite_sisaltaa in (w.js("return location.pathname") or ""):
                    return True
            return False

        print("V1. Aloitussivu ei saa TV-komentoja")
        check(ikkunaan("index.html") or ikkunaan("/"), "pääikkuna löytyi")
        r = w.js_async("const d=arguments[arguments.length-1];window.__TAURI_INTERNALS__.invoke('tv_asenna',{osoite:'127.0.0.1:5597'}).then(()=>d('sallittu'),e=>d('kielletty:'+e))")
        check(str(r).startswith("kielletty"), "tv_asenna kielletty aloitussivulta", r)
        check(ikkunaan("tv.html"), "TV-ikkunaan")
        check(w.odota("return document.querySelectorAll('#android-vaiheet li').length===5 && document.body.innerText.includes('deplex-tv-samsung-')", 10),
              "ohjeet ja Samsung-paketin osoite näkyvät", w.js("return document.body.innerText.slice(0,400)"))

        def asenna(osoite, aika=40):
            w.js("document.getElementById('osoite').value=arguments[0];document.getElementById('virhe').hidden=true;document.getElementById('tila').textContent='';", osoite)
            w.klikkaa("#asenna")
            time.sleep(0.3)
            w.odota("return !document.getElementById('asenna').disabled", aika)
            return w.js("return [document.getElementById('tila').textContent, document.getElementById('virhe').hidden ? '' : document.getElementById('virhe').textContent]")

        print("V2. Vain kotiverkko")
        tila, virhe = asenna("8.8.8.8")
        check("kotiverkon" in virhe, "internetin osoite hylätään", virhe)

        print("V3. Väärä tiiviste")
        tila, virhe = asenna("127.0.0.1:5597")
        check("tiiviste" in virhe, "julkaisun tiiviste ei täsmää → ei asennusta", virhe)
        check(not json.load(open(adb_loki))["asennukset"], "televisioon ei asennettu mitään", json.load(open(adb_loki)))

        print("V4. Asennus")
        open(sums, "w").write(f"{tiiviste}  deplex-tv-{VERSIO}.apk\n")
        tila, virhe = asenna("127.0.0.1:5597")
        loki = json.load(open(adb_loki))
        check(not virhe and ("Valmis" in tila or "Done" in tila), "sivu kertoo valmiista", (tila, virhe))
        check(loki["asennukset"] == [tiiviste], "oikea APK asennettiin tavulleen", loki["asennukset"])
        check(any("io.github.nrahkko.deplex.tv" in k for k in loki["komennot"]), "sovellus avattiin televisiossa", loki["komennot"])
        avain = os.path.join(tmp, "config", "io.github.nrahkko.deplex.desktop", "adb", "adbkey")
        check(os.path.isfile(avain) and (os.stat(avain).st_mode & 0o777) == 0o600, "ADB-avain sovelluskansiossa (0600)", avain)
        check(not os.listdir(os.path.join(tmp, "cache", "io.github.nrahkko.deplex.desktop")), "ladattu APK siivottiin välimuistista")

        print("V5. Sama avain uudelleen")
        tila, virhe = asenna("127.0.0.1:5597")
        loki = json.load(open(adb_loki))
        check(not virhe and len(loki["asennukset"]) == 2 and len(loki["hyvaksytyt"]) == 1, "televisio tunsi avaimen (ei uutta hyväksyntää)", loki["hyvaksytyt"].__len__())

        print("V6. Televisio hylkää")
        tila, virhe = asenna("127.0.0.1:5598", 90)
        check("ei hyväksynyt" in virhe or "yhteyttä" in virhe, "hylkäys kerrotaan", virhe)
        check(not json.load(open(adb_loki2))["asennukset"], "hylätylle ei asennettu")
    finally:
        if w:
            w.sulje()
        ajuri.terminate()
        xvfb.terminate()
        adb.terminate()
        adb2.terminate()
        palvelin.shutdown()
        shutil.rmtree(tmp, ignore_errors=True)
    print(f"\n{'TV-asennin toimii.' if not t.FAILS else 'VIRHEITÄ: ' + str(len(t.FAILS))}")
    sys.exit(1 if t.FAILS else 0)


if __name__ == "__main__":
    main()
