#!/usr/bin/env python3
"""Media kevyt: itsestään päivittymisen (lataajan) testi. Edellyttää välityspalvelimen portissa 8790;
ydintä ei tarvita (liitosnäkymän virheilmoitus riittää käynnistymisen merkiksi)."""
import os
import sys
import urllib.request

from playwright.sync_api import sync_playwright

OSOITE = os.environ.get("KEVYT", "http://127.0.0.1:8790")
FAILS = []
import re
VERSIO = re.search(r"var VERSIO = '([0-9.]+)'", open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "js", "app.js")).read()).group(1)


def check(nimi, ehto, lisa=""):
    print(("  OK   " if ehto else "  VIRHE ") + nimi + ("" if ehto else f"  -> {lisa}"))
    if not ehto:
        FAILS.append(nimi)


def tila(t):
    urllib.request.urlopen(urllib.request.Request(f"{OSOITE}/_koe/kevyt?tila={t}", data=b"", method="POST"), timeout=5)


def main():
    with sync_playwright() as p:
        selain = p.chromium.launch()
        sivu = selain.new_context(viewport={"width": 1920, "height": 1080}).new_page()
        virheet = []
        sivu.on("pageerror", lambda e: virheet.append(str(e)))

        def kaynnista():
            sivu.goto(OSOITE + "/index.html")
            sivu.wait_for_function("window.MediaKevyt && document.querySelector('#juuri .keski, #juuri .sivu')", timeout=15000)
            return sivu.evaluate("[window.MediaKevyt.lahde, window.MediaKevyt.versio, !!localStorage.getItem('media.kevyt.js'), localStorage.getItem('media.kevyt.huono')]")

        print("P1. Tyhjä televisio, palvelin ei vielä jaa kevyttä käyttöliittymää (vanha Media: verkkosivu vastaa 200)")
        tila("html")
        l = kaynnista()
        check("käytetään paketin versiota", l[0].startswith("paketti") and l[1] == VERSIO and not l[2], l)
        check("ulkoasu latautui paketista", sivu.evaluate("getComputedStyle(document.querySelector('.koodi, .nappi')).fontSize") != "16px")

        print("P2. Palvelin jakaa käyttöliittymän")
        tila("ok")
        l = kaynnista()
        check("versio palvelimelta ja talteen television muistiin", l[0] == "palvelin" and l[2], l)
        check("ulkoasu palvelimelta", sivu.evaluate("!!document.getElementById('kevyt-tyylit')"))
        check("alkuruudun Media-teksti korvautui näkymällä", sivu.evaluate("document.getElementById('juuri').children.length") == 1)

        print("P3. Palvelimella uusi versio")
        tila("uusi")
        l = kaynnista()
        check("uusi versio käytössä heti seuraavalla käynnistyksellä", l[0] == "palvelin" and l[1] == "9.9.9", l)

        print("P4. Palvelin ei vastaa")
        tila("poissa")
        l = kaynnista()
        check("viimeksi toiminut versio television muistista", l[0].startswith("muisti") and l[1] == "9.9.9", l)

        print("P5. Palvelimella rikkinäinen versio")
        tila("rikki")
        l = kaynnista()
        check("rikkinäinen versio hylätään ja palataan muistin versioon", l[0].startswith("muisti") and l[1] == "9.9.9" and l[3], l)
        check("näkymä on ehjä (ei tuplia)", sivu.evaluate("document.getElementById('juuri').children.length") == 1)
        l = kaynnista()
        check("samaa rikkinäistä versiota ei yritetä uudelleen", l[0].startswith("muisti") and "aiemmin" in l[0], l)
        sivu.evaluate("localStorage.removeItem('media.kevyt.js'); localStorage.removeItem('media.kevyt.css'); localStorage.removeItem('media.kevyt.tiiviste')")
        l = kaynnista()
        check("rikkinäinen palvelinversio ja tyhjä muisti: paketin versio", l[0].startswith("paketti") and l[1] == VERSIO, l)

        print("P6. Palvelin korjataan")
        tila("ok")
        l = kaynnista()
        check("korjattu versio otetaan käyttöön", l[0] == "palvelin" and l[1] == VERSIO, l)
        odottamattomat = [v for v in virheet if "eiOleOlemassa" not in v]
        check("ei odottamattomia JavaScript-virheitä", not odottamattomat, odottamattomat[:3])
        selain.close()
    print()
    if FAILS:
        print(f"{len(FAILS)} VIRHETTÄ: {FAILS}")
        sys.exit(1)
    print("Lataajan tarkistukset läpäisty.")


if __name__ == "__main__":
    main()
