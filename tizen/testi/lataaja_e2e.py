#!/usr/bin/env python3
"""Samsung-sovelluksen lataaja: itsestään päivittyminen ja palvelimen osoitteen kysely. Edellyttää välityspalvelimen portissa 8790;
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


def kysy(t):
    urllib.request.urlopen(urllib.request.Request(f"{OSOITE}/_koe/kysy?tila={t}", data=b"", method="POST"), timeout=5)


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

        print("P1. Tyhjä televisio, palvelin ei vielä jaa kevyttä käyttöliittymää (vanha palvelin: verkkosivu vastaa 200)")
        tila("html")
        l = kaynnista()
        check("käytetään paketin versiota", l[0].startswith("paketti") and l[1] == VERSIO and not l[2], l)
        check("ulkoasu latautui paketista", sivu.evaluate("getComputedStyle(document.querySelector('.koodi, .nappi')).fontSize") != "16px")

        print("P2. Palvelin jakaa käyttöliittymän")
        tila("ok")
        l = kaynnista()
        check("versio palvelimelta ja talteen television muistiin", l[0] == "palvelin" and l[2], l)
        check("ulkoasu palvelimelta", sivu.evaluate("!!document.getElementById('kevyt-tyylit')"))
        check("alkuruudun Deplex-teksti korvautui näkymällä", sivu.evaluate("document.getElementById('juuri').children.length") == 1)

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
        print("P7. Yleinen paketti (0.25.0): palvelimen osoite kysytään")
        kysy("https")
        sivu.goto(OSOITE + "/index.html")
        sivu.evaluate("localStorage.clear()")
        sivu.goto(OSOITE + "/index.html")
        sivu.wait_for_selector("#palvelin", timeout=10000)
        check("tyhjä televisio kysyy osoitteen", sivu.evaluate("document.activeElement && document.activeElement.id") == "palvelin")
        sivu.fill("#palvelin", OSOITE)
        sivu.press("#palvelin", "Enter")
        sivu.wait_for_timeout(500)
        check("http-osoite hylätään tuotantopaketissa", "https" in sivu.inner_text("#palvelin-tila") and not sivu.evaluate("localStorage.getItem('media.kevyt.palvelin')"), sivu.inner_text("#palvelin-tila"))
        sivu.fill("#palvelin", "javascript:alert(1)")
        sivu.press("#palvelin", "Enter")
        sivu.wait_for_timeout(300)
        check("muu kuin osoite hylätään", not sivu.evaluate("localStorage.getItem('media.kevyt.palvelin')"))
        kysy("http")
        sivu.goto(OSOITE + "/index.html")
        sivu.wait_for_selector("#palvelin", timeout=10000)
        sivu.fill("#palvelin", OSOITE.replace("127.0.0.1", "127.0.0.1") + "/")
        sivu.press("#palvelin", "Enter")
        sivu.wait_for_function("window.MediaKevyt && document.querySelector('#juuri .keski, #juuri .sivu')", timeout=15000)
        check("oikea osoite: sovellus käynnistyy palvelimelta", sivu.evaluate("window.MediaKevyt.lahde") == "palvelin", sivu.evaluate("window.MediaKevyt.lahde"))
        check("osoite tallennettiin ilman loppukauttaviivaa", sivu.evaluate("localStorage.getItem('media.kevyt.palvelin')") == OSOITE)
        sivu.goto(OSOITE + "/index.html")
        sivu.wait_for_function("window.MediaKevyt && document.querySelector('#juuri .keski, #juuri .sivu')", timeout=15000)
        check("seuraava käynnistys ei kysy osoitetta", not sivu.query_selector("#palvelin") and sivu.evaluate("window.MEDIA_BASE") == OSOITE)
        sivu.evaluate("localStorage.setItem('media.kevyt.palvelin', 'http://127.0.0.1:1')")
        kysy("https")
        sivu.goto(OSOITE + "/index.html")
        sivu.wait_for_selector("#palvelin", timeout=10000)
        check("tallennettu http-osoite ei kelpaa tuotantopaketissa (kysytään uudelleen)", True)
        for kieli, ohje, virhe in (("fi-FI", "Kirjoita Deplex-palvelimesi", "Osoite ei kelpaa"), ("sv-FI", "Skriv adressen", "Adressen är inte giltig"),
                                   ("ja-JP", "Enter the address", "That address is not valid")):
            ctx = selain.new_context(viewport={"width": 1920, "height": 1080}, locale=kieli)
            uusi = ctx.new_page()
            uusi.goto(OSOITE + "/index.html")
            uusi.wait_for_selector("#palvelin", timeout=10000)
            uusi.fill("#palvelin", "ei osoite")
            uusi.press("#palvelin", "Enter")
            uusi.wait_for_timeout(200)
            check(f"osoitteen kysely television kielellä ({kieli})", ohje in uusi.inner_text("#juuri") and virhe in uusi.inner_text("#palvelin-tila"), uusi.inner_text("#juuri"))
            ctx.close()
        kysy("pois")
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
