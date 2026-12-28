#!/usr/bin/env python3
"""Kevyen TV-käyttöliittymän (Tizen) päästä päähän -testi testiympäristöä vasten.

Edellyttää: testiympäristö käynnissä (tools/testi/kaynnista.sh), omistajan PIN 1234 ja
välityspalvelin `python3 tizen/testi/valityspalvelin.py 8790`. Ohjaus pelkillä kaukosäätimen näppäimillä.
Selain on nykyinen Chromium, joten tämä todentaa logiikan ja rajapinnan, ei Chromium 56 -yhteensopivuutta
(se tarkistetaan erikseen: ES5-jäsennys ja televisiossa ajettava koeajo)."""
import hashlib
import json
import os
import sys
import time

from playwright.sync_api import sync_playwright

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tools", "testi"))
from api_testi import Browser, jf_ctl, oidc_ctl  # Noqa: E402

OSOITE = os.environ.get("KEVYT", "http://127.0.0.1:8790")
PIN = os.environ.get("TESTI_PIN", "1234")
KUVAT = os.environ.get("KUVAT", "/tmp/kevyt_kuvat")
FAILS = []


def check(nimi, ehto, lisa=""):
    print(("  OK   " if ehto else "  VIRHE ") + nimi + ("" if ehto else f"  -> {lisa}"))
    if not ehto:
        FAILS.append(nimi)


def main():
    os.makedirs(KUVAT, exist_ok=True)
    with sync_playwright() as p:
        selain = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        sivu = selain.new_context(viewport={"width": 1920, "height": 1080}, locale="fi-FI").new_page()
        pyynnot, virheet = [], []
        sivu.on("request", lambda r: pyynnot.append((r.method, r.url.replace(OSOITE, ""), r.post_data)))
        sivu.on("pageerror", lambda e: virheet.append(str(e)))

        def kuva(nimi):
            sivu.screenshot(path=f"{KUVAT}/{nimi}.png")

        def paina(*napit, tauko=120):
            for n in napit:
                sivu.keyboard.press(n)
                sivu.wait_for_timeout(tauko)

        def kohd():
            return sivu.evaluate("(function(){var e=document.querySelector('.kohd');return e?(e.getAttribute('data-nimi')||e.textContent):null})()")

        def nakyma():
            return sivu.evaluate("window.MediaKevyt.Diag.rivit.filter(function(r){return r.laji==='nakyma'}).slice(-1)[0].d.nimi")

        def odota(js, ms=8000):
            sivu.wait_for_function(js, timeout=ms)

        def viimeisin(metodi, alku):
            for m, u, d in reversed(pyynnot):
                if m == metodi and u.startswith(alku) and not (alku == "/api/playback/" and u.endswith("/report")):
                    return u, (json.loads(d) if d else None)
            return None, None

        print("K1. Liittäminen koodilla")
        sivu.goto(OSOITE + "/index.html")
        odota("document.querySelector('.koodi') && /^[A-Z0-9]{4}-[A-Z0-9]{4}$/.test(document.querySelector('.koodi').textContent)")
        koodi = sivu.text_content(".koodi")
        check("liitoskoodi näkyy", bool(koodi), koodi)
        check("kohdistus on Uusi koodi -napissa", kohd() == "Uusi koodi", kohd())
        _, runko = viimeisin("POST", "/api/laite/pariliitos")
        check("laite ilmoittaa nimekseen Samsung-TV", runko and runko["name"].startswith("Samsung-TV"), runko)
        kuva("01_liitos")
        oidc_ctl("/_test/user", {"age_sso": 0})
        b = Browser()
        b.login(reauth=True)
        _, me, _ = b.api("GET", "/api/me")
        # Puhdas testikanta: omistajalle PIN, jotta television profiilivalinta kysyy sen.
        _, pl, _ = b.api("GET", "/api/profiles")
        oma = pl["profiles"][0]
        if not oma["hasPin"]:
            b.api("POST", "/api/session/profile", {"profileId": oma["id"]}, csrf=me["csrf"])
            st, _, _ = b.api("POST", f"/api/profiles/{oma['id']}/pin", {"pin": PIN}, csrf=me["csrf"])
            check("testin esivalmistelu: omistajan PIN asetettu", st == 200, st)
        st, js, _ = b.api("POST", "/api/laite/hyvaksy", {"code": koodi, "approve": True, "name": "Kevyt-testi"}, csrf=me["csrf"])
        check("puhelin hyväksyy laitteen", st == 200, (st, js))
        odota("document.querySelector('.profiili')", 15000)
        check("tunniste tallessa", sivu.evaluate("!!localStorage.getItem('media.token')"))
        check("käyttöliittymä tuli palvelimelta (itsestään päivittyvä)", sivu.evaluate("window.MediaKevyt.lahde") == "palvelin")
        laite_id = sivu.evaluate("localStorage.getItem('media.laite')")
        _, laitteet, _ = b.api("GET", "/api/laitteet")
        check("laite näkyy palvelimen laitelistassa", laite_id and laite_id in json.dumps(laitteet), laite_id)

        print("K2. Profiilin valinta ja PIN")
        check("profiilinäkymä", nakyma() == "profiilit", nakyma())
        check("kohdistus profiilissa", kohd() == "Aino Testi", kohd())
        kuva("02_profiilit")
        paina("Enter")
        odota("document.querySelector('.numerot')")
        check("PIN kysytään", nakyma() == "pin", nakyma())
        check("kohdistus numerossa 5", kohd() == "pin 5", kohd())
        paina("ArrowUp", "ArrowLeft")
        check("nuolet liikkuvat numeronäppäimistöllä (5 → 2 → 1)", kohd() == "pin 1", kohd())
        paina("Enter", "9", "9", "9")
        paina("ArrowDown", "ArrowDown", "ArrowDown", "ArrowRight", "ArrowRight")
        check("OK-nappi löytyy nuolilla", kohd() == "pin OK", kohd())
        paina("Enter")
        odota("!document.getElementById('ilmoitus').classList.contains('piilo')")
        check("väärä PIN: ilmoitus", "Väärä PIN" in sivu.text_content("#ilmoitus"), sivu.text_content("#ilmoitus"))
        check("väärän PINin jälkeen ollaan profiileissa", nakyma() == "profiilit", nakyma())
        paina("Enter")
        odota("document.querySelector('.numerot')")
        paina(*list(PIN))
        check("numeronäppäimet täyttävät PINin", sivu.text_content(".pin") == "•" * len(PIN), sivu.text_content(".pin"))
        kuva("03_pin")
        paina("ArrowDown", "ArrowDown", "ArrowRight", "Enter")
        odota("document.querySelector('.valikko .rivi')", 15000)
        odota("document.querySelectorAll('.valikko .rivi').length >= 7")

        print("K3. Päänäkymä")
        rivit = sivu.eval_on_selector_all(".valikko .rivi", "l => l.map(e => e.textContent)")
        check("valikko: Koti, Haku, Suora TV, Tallenteet, Elokuvat, Sarjat, Asetukset (ei Musiikkia)",
              rivit == ["Koti", "Haku", "Suora TV", "Tallenteet", "Elokuvat", "Sarjat", "Asetukset"], rivit)
        odota("document.querySelector('.hylly .kortti')")
        otsikot = sivu.eval_on_selector_all(".hylly .otsikko", "l => l.map(e => e.textContent)")
        check("Koti: hyllyt ilman musiikkia", otsikot and all("Musiikki" not in o for o in otsikot), otsikot)
        sivu.wait_for_timeout(1500)
        ladatut = sivu.evaluate("Array.prototype.filter.call(document.querySelectorAll('.kortti .kuva'), function(e){return e.style.backgroundImage.indexOf('blob:')>=0}).length")
        check("kuvat latautuvat tunnisteella (blob)", ladatut >= 1, ladatut)
        kuva("04_koti")
        paina("ArrowRight")
        eka = kohd()
        check("oikealle: kohdistus ensimmäiseen korttiin", eka and not eka.startswith("valikko"), eka)
        paina("ArrowRight")
        check("oikealle: seuraava kortti", kohd() != eka, kohd())
        paina("ArrowLeft", "ArrowLeft")
        check("vasemmalle reunasta: takaisin valikkoon", kohd() == "valikko Koti", kohd())

        print("K4. Kirjasto ja elokuvan sivu")
        # Ensimmäiselle elokuvalle (Aikuisten elokuva) kirjaston lisämateriaali ja luvut.
        m3 = hashlib.md5(b"m3").hexdigest()
        lisa_id = hashlib.md5(b"kevyt-lisa-1").hexdigest()
        jf_ctl("/_test/lisaa", {"avain": "kevyt-lisa-1", "kentat": {
            "Name": "Kuvauksissa", "Type": "Video", "Library": "Elokuvat", "OwnerId": m3, "ExtraType": "BehindTheScenes",
            "OfficialRating": "K-7", "RunTimeTicks": 90 * 10_000_000, "Container": "webm", "Media": "webm",
            "DateCreated": "2026-12-01T10:00:00Z"}})
        jf_ctl("/_test/luvut", {"id": m3, "luvut": [[0, "Alku"], [6, "Keskikohta"], [12, "End Credits"]]})
        paina("ArrowDown", "ArrowDown", "ArrowDown", "ArrowDown")
        check("valikko alas: Elokuvat", kohd() == "valikko Elokuvat", kohd())
        odota("document.querySelector('.ruudukko .kortti')")
        maara = sivu.evaluate("document.querySelectorAll('.ruudukko .kortti').length")
        check("kirjaston kohteet näkyvät", maara >= 3, maara)
        kuva("05_elokuvat")
        paina("ArrowRight")
        elokuva = kohd()
        paina("Enter")
        odota("document.querySelector('.kohde h1')")
        check("elokuvan sivu aukeaa", nakyma() == "kohde" and sivu.text_content(".kohde h1") == elokuva, (nakyma(), elokuva))
        odota("document.querySelector('.kohde .nappi.kohd')")
        check("kohdistus Toista-napissa", kohd() in ("Toista", "Jatka"), kohd())
        # Ääni ja tekstitys valitaan ennen toistoa; OK kiertää vaihtoehdot.
        napit = lambda: sivu.eval_on_selector_all(".kohde .nappi", "l => l.map(e => e.textContent)")
        paina("ArrowDown")
        check("alas: äänivalinta", kohd() == "Ääni", kohd())
        check("oletuksena Oletus", "Ääni: Oletus" in napit() and "Tekstitys: Oletus" in napit(), napit())
        paina("Enter")
        aani = next((t for t in napit() if t.startswith("Ääni: ")), "")
        check("OK vaihtaa ääniraidan", aani not in ("", "Ääni: Oletus"), aani)
        paina("ArrowRight")
        check("oikealle: tekstitysvalinta", kohd() == "Tekstitys", kohd())
        paina("Enter")
        check("tekstitys: Ei tekstitystä", "Tekstitys: Ei tekstitystä" in napit(), napit())
        kuva("06c_valinnat")
        paina("ArrowUp")
        check("ylös: Toista-rivi", kohd() in ("Toista", "Jatka", "Alusta", "Lisämateriaalit"), kohd())
        for _ in range(4):
            if kohd() in ("Toista", "Jatka"):
                break
            paina("ArrowLeft")
        check("Toista kohdistettu", kohd() in ("Toista", "Jatka"), kohd())
        paina("Enter")
        odota("document.body.classList.contains('toisto')")
        sivu.wait_for_timeout(500)
        u, runko = viimeisin("POST", "/api/playback/")
        check("valinnat toistopyynnössä", runko is not None and isinstance(runko.get("audioIndex"), int) and runko.get("subtitleIndex") == -1, runko)
        paina("Escape")
        sivu.wait_for_timeout(900)
        check("takaisin elokuvan sivulle, valinnat säilyvät", nakyma() == "kohde" and "Tekstitys: Ei tekstitystä" in napit(), (nakyma(), napit()))
        # Valinnat takaisin oletukseen kiertämällä, jotta muut vaiheet toistavat oletusraidoilla.
        odota("document.querySelector('.kohde .nappi.kohd')")
        if kohd() not in ("Ääni", "Tekstitys"):
            paina("ArrowDown")
        if kohd() == "Tekstitys":
            paina("ArrowLeft")
        for _ in range(12):
            if "Ääni: Oletus" in napit():
                break
            paina("Enter")
        paina("ArrowRight")
        for _ in range(20):
            if "Tekstitys: Oletus" in napit():
                break
            paina("Enter")
        check("valinnat palautettu oletukseen", "Ääni: Oletus" in napit() and "Tekstitys: Oletus" in napit(), napit())
        # Oma arvio kaukosäätimellä.
        paina("ArrowLeft", "ArrowDown")
        check("alas: arviopainikkeet", (kohd() or "").startswith("arvio Ei minun juttuni"), kohd())
        paina("ArrowRight", "Enter")
        sivu.wait_for_timeout(400)
        u, runko = viimeisin("PUT", "/api/me/arvio")
        check("Pidin tallentuu (kohde rungossa, ei polussa)", u == "/api/me/arvio" and runko and runko["arvo"] == 1 and len(runko["itemId"]) == 32, (u, runko))
        check("valinta merkitty", "✓ Pidin" in sivu.text_content(".kohde .arviot"), sivu.text_content(".kohde .arviot"))
        kuva("06a_arvio")
        paina("Enter")
        sivu.wait_for_timeout(400)
        u, runko = viimeisin("PUT", "/api/me/arvio")
        check("sama painike poistaa arvion", runko is not None and runko["arvo"] is None and "✓" not in sivu.text_content(".kohde .arviot"), runko)
        # Lisämateriaalit-nappi samalla rivillä (ei muuta asettelua) ja oma näkymä.
        odota("Array.prototype.some.call(document.querySelectorAll('.kohde .nappi'), function(e){return e.textContent.indexOf('Lisämateriaalit')===0})")
        paina("ArrowUp", "ArrowUp")
        # Pidin → valintarivi → Toista-rivi. Pidin-napin yläpuolella Lisämateriaalit-nappi (lähin), muuten Toista.
        check("ylös takaisin Toista-riville", kohd() in ("Toista", "Jatka", "Lisämateriaalit"), kohd())
        check("Lisämateriaalit-nappi Toista-rivillä", "Lisämateriaalit (1)" in sivu.eval_on_selector_all(".kohde .nappi", "l => l.map(e => e.textContent)"),
              sivu.eval_on_selector_all(".kohde .nappi", "l => l.map(e => e.textContent)"))
        kuva("06_elokuva")
        if kohd() != "Lisämateriaalit":
            paina("ArrowRight")
        check("Lisämateriaalit kohdistettu", kohd() == "Lisämateriaalit", kohd())
        paina("Enter")
        odota("document.querySelector('.lisaikkuna .kortti.kohd')")
        check("lisämateriaalinäkymä, kohdistus ensimmäisessä", nakyma() == "lisat" and kohd() == "lisä Kuvauksissa", (nakyma(), kohd()))
        check("kortissa laji ja kesto", sivu.text_content(".lisaikkuna .lisatieto") == "Kulissien takaa · 2 min", sivu.text_content(".lisaikkuna .lisatieto"))
        sivu.wait_for_timeout(800)
        kuva("06b_lisamateriaalit")
        paina("Enter")
        odota("document.body.classList.contains('toisto')")
        sivu.wait_for_timeout(500)
        u, _ = viimeisin("POST", "/api/playback/")
        check("lisämateriaali toistuu omassa soittimessa", u == "/api/playback/" + lisa_id, u)
        paina("Escape")
        sivu.wait_for_timeout(500)
        check("Takaisin toistosta: lisämateriaalinäkymään", nakyma() == "lisat" and not sivu.evaluate("document.body.classList.contains('toisto')"), nakyma())
        paina("Escape")
        sivu.wait_for_timeout(900)
        check("Takaisin: elokuvan sivulle, kohdistus Toista-napissa", nakyma() == "kohde" and kohd() in ("Toista", "Jatka"), (nakyma(), kohd()))
        paina("Enter")
        odota("document.body.classList.contains('toisto')")
        sivu.wait_for_timeout(800)
        u, runko = viimeisin("POST", "/api/playback/")
        check("toistopyyntö: vain H.264, natiivi HLS", runko and runko["caps"]["hlsNative"] is True and runko["caps"]["hevc"] is False, runko)
        src = sivu.evaluate("document.getElementById('video').getAttribute('src')")
        check("video saa allekirjoitetun osoitteen", bool(src) and src.startswith("/stream/"), src)
        rap = [json.loads(d) for m, u, d in pyynnot if u == "/api/playback/report"][-1:]
        rap = rap[0] if rap else None
        check("toiston alku raportoidaan", rap and rap["event"] == "start", rap)
        kuva("07_toisto")
        # Kohtaukset ylänuolella, kun tiedostossa on luvut.
        odota("document.querySelector('#soitin .ala .himmea').textContent.indexOf('▲: kohtaukset') >= 0")
        check("vihje: ▲ kohtaukset, ▼ tekstitys ja ääni", "▼: tekstitys ja ääni" in sivu.text_content("#soitin .ala .himmea"), sivu.text_content("#soitin .ala .himmea"))
        u, _ = viimeisin("GET", "/api/items/" + m3 + "/kohtaukset")
        check("kohtaukset haetaan toistettavalle versiolle", u and "lahde=" in u, u)
        paina("ArrowUp")
        odota("document.querySelector('#soitin .kohtauslista')")
        rivit = sivu.eval_on_selector_all("#soitin .kohtauslista .jakso", "l => l.map(e => e.textContent)")
        check("kohtaukset: aika ja nimi, roolin nimi suomeksi", rivit == ["0:00Alku", "0:06Keskikohta", "0:12Lopputekstit"], rivit)
        check("kohdistus nykyisessä kohtauksessa", kohd() == "kohtaus Alku", kohd())
        kuva("07a_kohtaukset")
        paina("ArrowDown", "Enter")
        sivu.wait_for_timeout(300)
        valittu = sivu.evaluate("(function(){var r=window.MediaKevyt.Diag.rivit.filter(function(r){return r.laji==='kohtaus'});return r.length?r[r.length-1].d.alku:null})()")
        check("OK siirtyy kohtaukseen ja sulkee listan", valittu == 6 and not sivu.evaluate("!!document.querySelector('#soitin .lista')"), valittu)
        paina("ArrowDown")
        check("alas toiston aikana avaa tekstitysvalikon", kohd() == "tekstitys Ei tekstitystä", kohd())
        rivit = sivu.eval_on_selector_all("#soitin .lista .jakso", "l => l.map(e => e.textContent)")
        check("tekstitysvalikossa kielet suomeksi, ei tiedostomuotoja", all("SUBRIP" not in r and " - " not in r for r in rivit), rivit)
        kuva("07b_tekstitys")
        # Tekstityksen ajoitus valitulle tekstimuotoiselle tekstitykselle (ydin siirtää ajat).
        check("ilman tekstitystä ei ajoitusrivejä", not sivu.evaluate("!!document.querySelector('#soitin .lista [data-ajoitus]')"))
        suomi = next((i for i, r in enumerate(rivit) if "suomi" in r.lower()), None)
        check("tekstitysvalikossa suomi", suomi is not None, rivit)
        if suomi is not None:
            paina(*(["ArrowDown"] * suomi), "Enter")
            sivu.wait_for_timeout(500)
            paina("ArrowDown")
            ots = "document.querySelector('#soitin .lista [data-ajoitus]')"
            check("tekstityksen valinnan jälkeen ajoitusrivit", sivu.evaluate(f"!!{ots} && {ots}.textContent") == "Tekstityksen ajoitus: 0,00 s", sivu.evaluate(f"{ots} && {ots}.textContent"))
            for _ in range(10):
                if kohd() == "ajoitus myöhemmin":
                    break
                paina("ArrowDown")
            check("kohdistus riville Myöhemmin", kohd() == "ajoitus myöhemmin", kohd())
            paina("Enter", "Enter")
            sivu.wait_for_timeout(500)
            raita = sivu.evaluate("(function(){var t=document.querySelector('#video track');return t?t.getAttribute('src'):null})()")
            check("+0,50 s: otsikko päivittyy, raita siirrettynä, lista jää auki",
                  sivu.evaluate(f"{ots}.textContent") == "Tekstityksen ajoitus: +0,50 s" and raita and raita.endswith("siirto=500")
                  and kohd() == "ajoitus myöhemmin", (sivu.evaluate(f"{ots} && {ots}.textContent"), raita, kohd()))
            avain = sivu.evaluate("(function(){for(var i=0;i<localStorage.length;i++){var k=localStorage.key(i);if(k.indexOf('media.tekstisiirto.')===0)return localStorage.getItem(k)}return null})()")
            check("ajoitus tallentuu laitteelle kohdekohtaisesti", avain == "500", avain)
            kuva("07c_ajoitus")
            paina("ArrowDown", "Enter")
            sivu.wait_for_timeout(300)
            raita = sivu.evaluate("(function(){var t=document.querySelector('#video track');return t?t.getAttribute('src'):null})()")
            avain = sivu.evaluate("(function(){for(var i=0;i<localStorage.length;i++){var k=localStorage.key(i);if(k.indexOf('media.tekstisiirto.')===0)return localStorage.getItem(k)}return null})()")
            check("Nollaa: raita ilman siirtoa, tallennus poistuu", sivu.evaluate(f"{ots}.textContent") == "Tekstityksen ajoitus: 0,00 s" and raita and "siirto=" not in raita and avain is None,
                  (raita, avain))
        paina("Escape")
        check("Takaisin sulkee valikon, toisto jatkuu", sivu.evaluate("document.body.classList.contains('toisto') && !document.querySelector('#soitin .lista')"))
        paina("Escape")
        sivu.wait_for_timeout(500)
        rap = [json.loads(d) for m, u, d in pyynnot if u == "/api/playback/report"][-1:]
        rap = rap[0] if rap else None
        check("Takaisin lopettaa toiston ja raportoi", rap and rap["event"] == "stop" and not sivu.evaluate("document.body.classList.contains('toisto')"), rap)
        check("videon lähde vapautettu", sivu.evaluate("document.getElementById('video').getAttribute('src')") is None)
        paina("Escape")
        sivu.wait_for_timeout(300)
        check("Takaisin palaa kirjastoon samaan korttiin", nakyma() == "paa" and kohd() == elokuva, (nakyma(), kohd()))

        print("K4b. Järjestys, kategoria ja ikä")
        kortit = lambda: sivu.eval_on_selector_all(".ruudukko .kortti .nimi", "l => l.map(e => e.textContent)")
        palkki = lambda: sivu.eval_on_selector_all(".suodatin .nappi", "l => l.filter(e => e.offsetWidth > 0).map(e => e.textContent)")
        lepo = lambda: sivu.wait_for_timeout(600)
        aakkoset = kortit()
        paina("ArrowUp")
        check("ylös ensimmäiseltä riviltä: suodattimet", (kohd() or "").startswith("suodatin "), kohd())
        check("oletukset, ei Tyhjennä-nappia", palkki() == ["Järjestys: Nimi A–Ö", "Kategoria: Kaikki", "Ikä: Kaikki"], palkki())
        while kohd() != "suodatin järjestys":
            paina("ArrowLeft")
        paina("Enter")
        check("järjestyslista: kohdistus nykyisessä", nakyma() == "valinta" and (kohd() or "").startswith("valinta Nimi"), (nakyma(), kohd()))
        kuva("05b_jarjestys")
        paina("Enter")
        lepo()
        check("saman valinta kääntää suunnan", palkki()[0] == "Järjestys: Nimi Ö–A" and kortit() == aakkoset[::-1], (palkki(), kortit()))
        check("kohdistus palaa nappiin", kohd() == "suodatin järjestys", kohd())
        paina("Enter", "ArrowDown", "ArrowDown", "ArrowDown", "ArrowDown", "Enter")
        lepo()
        check("pituus: pisin ensin", palkki()[0] == "Järjestys: Pituus pisin ensin", palkki())
        u, _ = viimeisin("GET", "/api/nakyma/")
        check("pyyntö: length, desc", "sort=length&order=desc" in u, u)
        paina("ArrowRight", "ArrowRight", "Enter")
        lepo()
        check("ikälista aukeaa: Kaikki ja vain ne, joissa on sisältöä", nakyma() == "valinta" and kohd() == "valinta Kaikki", (nakyma(), kohd()))
        kuva("05c_ika")
        paina("Escape")
        check("Takaisin ei muuta valintaa", palkki()[2] == "Ikä: Kaikki" and kohd() == "suodatin ikä", (palkki(), kohd()))
        paina("Enter", "ArrowDown", "Enter")
        lepo()
        check("ikäryhmä rajaa", palkki()[2] != "Ikä: Kaikki" and 0 < len(kortit()) < len(aakkoset), (palkki(), kortit()))
        check("Tyhjennä näkyy", palkki()[-1] == "Tyhjennä", palkki())
        kuva("05d_rajattu")
        sivu.evaluate("document.querySelectorAll('.ruudukko .kortti').length")
        paina("ArrowDown", "Enter")
        odota("document.querySelector('.kohde h1')")
        paina("Escape")
        sivu.wait_for_timeout(300)
        check("elokuvan sivulta takaisin samoin valinnoin", palkki()[2] != "Ikä: Kaikki" and nakyma() == "paa", palkki())
        paina("ArrowUp")
        while kohd() != "suodatin tyhjennä":
            paina("ArrowRight")
        paina("Enter")
        lepo()
        check("Tyhjennä palauttaa oletukset", palkki() == ["Järjestys: Nimi A–Ö", "Kategoria: Kaikki", "Ikä: Kaikki"] and kortit() == aakkoset, (palkki(), kortit()))

        print("K5. Sarja: kaudet ja jaksot")
        paina("ArrowDown", "Escape")
        check("Takaisin sisällöstä: valikkoon", kohd() == "valikko Elokuvat", kohd())
        paina("ArrowDown")
        odota("document.querySelector('.ruudukko .kortti')")
        sivu.wait_for_timeout(400)
        paina("ArrowRight", "Enter")
        odota("document.querySelector('.kaudet .nappi')")
        odota("document.querySelector('.jaksot .jakso')")
        check("kausi kohdistettu ja jaksot näkyvät", (kohd() or "").startswith("kausi "), kohd())
        kuva("08_sarja")
        paina("ArrowDown")
        check("alas: jaksoon", (kohd() or "").startswith("jakso "), kohd())
        paina("Enter")
        odota("document.body.classList.contains('toisto')")
        sivu.wait_for_timeout(500)
        u, _ = viimeisin("POST", "/api/playback/")
        check("jakson toisto pyydetään", bool(u), u)
        # Jakson loputtua seuraava jakso tarjotaan ja alkaa OK:lla heti.
        ensimmainen = u
        sivu.evaluate("document.getElementById('video').dispatchEvent(new Event('ended'))")
        odota("document.querySelector('#soitin .tila').textContent.indexOf('Seuraava jakso alkaa') === 0")
        check("jakson lopussa: seuraava jakso lähtölaskennalla", "Jakso 2" in sivu.text_content("#soitin .tila"), sivu.text_content("#soitin .tila"))
        kuva("08b_seuraava")
        paina("Enter")
        sivu.wait_for_timeout(700)
        u2, _ = viimeisin("POST", "/api/playback/")
        check("OK aloittaa seuraavan jakson heti", u2 and u2 != ensimmainen and "Jakso 2" in sivu.text_content("#soitin .alaots"), (u2, sivu.text_content("#soitin .alaots")))
        sivu.evaluate("document.getElementById('video').dispatchEvent(new Event('ended'))")
        sivu.wait_for_timeout(900)
        check("viimeisen jakson jälkeen toisto päättyy", not sivu.evaluate("document.body.classList.contains('toisto')"))
        paina("Escape")
        sivu.wait_for_timeout(300)
        check("takaisin päänäkymään", nakyma() == "paa", nakyma())

        print("K6. Suora TV")
        paina("Escape", "ArrowUp", "ArrowUp", "ArrowUp")
        check("valikko: Suora TV", kohd() == "valikko Suora TV", kohd())
        odota("document.querySelector('.kanava')")
        kanavia = sivu.evaluate("document.querySelectorAll('.kanava').length")
        check("kanavalista näkyy", kanavia >= 5, kanavia)
        kuva("09_kanavat")
        paina("ArrowRight", "ArrowDown", "ArrowDown")
        check("kolmas kanava kohdistettu (MTV3)", "MTV3" in (kohd() or ""), kohd())
        paina("Enter")
        odota("document.body.classList.contains('toisto')")
        sivu.wait_for_timeout(1500)
        avaukset = [(u, json.loads(d)) for m, u, d in pyynnot if m == "POST" and u.startswith("/api/livetv/play/")]
        check("kanavan avaus pyytää tekstitystä oletuksena", avaukset and avaukset[0][1]["subtitles"] is True, avaukset[:1])
        check("otsikossa kanavan nimi", "MTV3" in sivu.text_content("#soitin .otsikko"), sivu.text_content("#soitin .otsikko"))
        kuva("10_suora")
        ennen = len(avaukset)
        paina("ArrowUp")
        sivu.wait_for_timeout(1200)
        check("ylös: seuraava kanava (Nelonen)", "Nelonen" in sivu.text_content("#soitin .otsikko"), sivu.text_content("#soitin .otsikko"))
        pysaytykset = [u for m, u, d in pyynnot if m == "POST" and u == "/api/livetv/stop"]
        check("edellinen kanava vapautetaan vaihdossa", len(pysaytykset) >= 1, len(pysaytykset))
        paina("ArrowDown", "ArrowDown")
        sivu.wait_for_timeout(1200)
        check("alas kahdesti: Yle TV2", "Yle TV2" in sivu.text_content("#soitin .otsikko"), sivu.text_content("#soitin .otsikko"))
        paina("Escape")
        sivu.wait_for_timeout(600)
        check("Takaisin sulkee suoran lähetyksen", not sivu.evaluate("document.body.classList.contains('toisto')") and nakyma() == "paa")
        check("kohdistus palaa kanavalistaan", (kohd() or "").startswith("kanava "), kohd())

        print("K7. Asetukset")
        paina("Escape", "ArrowDown", "ArrowDown", "ArrowDown", "ArrowDown")
        check("valikko: Asetukset", kohd() == "valikko Asetukset", kohd())
        paina("ArrowRight")
        check("kohdistus tekstitysasetuksessa", kohd() == "asetus tvteksti", kohd())
        paina("Enter")
        check("tekstitys pois tallentuu", sivu.evaluate("localStorage.getItem('media.tvteksti')") == "0")
        kuva("11_asetukset")
        paina("Escape", "ArrowUp", "ArrowUp", "ArrowUp", "ArrowUp", "ArrowRight", "Enter")
        odota("document.body.classList.contains('toisto')")
        sivu.wait_for_timeout(800)
        _, runko = viimeisin("POST", "/api/livetv/play/")
        check("asetus pois: kanava avataan ilman tekstitystä", runko and runko["subtitles"] is False, runko)
        paina("Escape")
        sivu.wait_for_timeout(500)
        paina("Escape", "ArrowDown", "ArrowDown", "ArrowDown", "ArrowDown", "ArrowRight")
        check("takaisin asetuksiin", kohd() == "asetus tvteksti", kohd())
        paina("Enter")
        check("tekstitys takaisin päälle", sivu.evaluate("localStorage.getItem('media.tvteksti')") == "1")
        paina("ArrowDown")
        check("kokeiluasetus: alkuperäinen ääni", kohd() == "asetus alkupaani", kohd())
        paina("ArrowDown", "ArrowRight")
        check("nuolilla Tietoja laitteesta -nappiin", kohd() == "Tietoja laitteesta", kohd())
        kuva("11b_asetukset")
        paina("Enter")
        odota("document.querySelector('.diag')")
        check("laitetiedot näkyvät", "canPlayType" in sivu.text_content(".diag") or "soi" in sivu.text_content(".diag"))
        kuva("12_tiedot")
        paina("Escape")

        print("K7b. Haku, tallenteet ja kokeiluasetukset")
        tallenne = jf_ctl("/_test/livetv/recording", {"name": "Koetallenne kevyelle"})["Id"]
        paina("Escape", "ArrowUp", "ArrowUp", "ArrowUp", "ArrowUp", "ArrowUp")
        check("valikko: Haku", kohd() == "valikko Haku", kohd())
        paina("ArrowRight")
        check("kohdistus hakukentässä", kohd() == "hakukenttä", kohd())
        paina("Enter")
        check("OK avaa kentän kirjoitettavaksi", sivu.evaluate("document.activeElement.tagName") == "INPUT")
        sivu.keyboard.type("revon", delay=40)
        odota("document.querySelectorAll('.sisalto .ruudukko .kortti').length >= 1")
        tulokset = sivu.eval_on_selector_all(".sisalto .ruudukko .kortti", "l => l.map(e => e.getAttribute('data-nimi'))")
        check("haku löytää elokuvan", any("Revontulten" in (x or "") for x in tulokset), tulokset)
        kuva("13_haku")
        paina("ArrowDown")
        sivu.wait_for_timeout(900)
        check("alas siirtää kentästä tuloksiin", sivu.evaluate("document.activeElement.tagName") != "INPUT" and "Revontulten" in (kohd() or ""), kohd())
        paina("Enter")
        odota("document.querySelector('.kohde h1')")
        check("hakutulos avaa kohteen sivun", "Revontulten" in sivu.text_content(".kohde h1"), sivu.text_content(".kohde h1"))
        paina("Escape", "Escape")
        check("takaisin: valikko Haku", kohd() == "valikko Haku", kohd())
        paina("ArrowDown", "ArrowDown")
        check("valikko: Tallenteet", kohd() == "valikko Tallenteet", kohd())
        odota("document.querySelector('.sisalto .kanava')")
        paina("ArrowRight")
        check("tallenne listassa", "Koetallenne kevyelle" in (kohd() or ""), kohd())
        kuva("14_tallenteet")
        paina("Enter")
        odota("document.body.classList.contains('toisto')")
        sivu.wait_for_timeout(600)
        u, runko = viimeisin("POST", "/api/playback/")
        check("tallenne toistuu", u and tallenne in u and runko["caps"]["ac3"] is False, (u, runko))
        paina("Escape")
        sivu.wait_for_timeout(400)
        # Kokeilu päälle: seuraava toisto pyytää AC-3:n ja HEVC:n sellaisenaan; suora TV pysyy perusjoukossa.
        sivu.evaluate("localStorage.setItem('media.alkupaani','1'); localStorage.setItem('media.alkupkuva','1')")
        paina("Enter")
        odota("document.body.classList.contains('toisto')")
        sivu.wait_for_timeout(600)
        _, runko = viimeisin("POST", "/api/playback/")
        check("kokeilu päällä: AC-3 ja HEVC pyydetään alkuperäisinä", runko["caps"]["ac3"] is True and runko["caps"]["eac3"] is True and runko["caps"]["hevc"] is True, runko["caps"])
        ennen = len([1 for m, u, d in pyynnot if m == "POST" and u.startswith("/api/playback/") and not u.endswith("/report")])
        sivu.evaluate("(function(){var v=document.getElementById('video');Object.defineProperty(v,'error',{value:{code:4},configurable:true});v.dispatchEvent(new Event('error'))})()")
        sivu.wait_for_timeout(900)
        _, runko = viimeisin("POST", "/api/playback/")
        jalkeen = len([1 for m, u, d in pyynnot if m == "POST" and u.startswith("/api/playback/") and not u.endswith("/report")])
        check("kokeilu ei toistu: sama kohde avataan heti yhteensopivana", jalkeen == ennen + 1 and runko["caps"]["ac3"] is False and runko["caps"]["hevc"] is False, (ennen, jalkeen, runko["caps"]))
        check("katsojalle kerrotaan vaihdosta", "yhteensopivaan" in sivu.text_content("#ilmoitus"), sivu.text_content("#ilmoitus"))
        sivu.evaluate("localStorage.removeItem('media.alkupaani'); localStorage.removeItem('media.alkupkuva')")
        paina("Escape")
        sivu.wait_for_timeout(400)

        print("K5c. Sarjan, kauden ja jakson ääni ja tekstitys")
        g = lambda n: hashlib.md5(n.encode()).hexdigest()
        jf_ctl("/_test/patch", {"id": g("e1"), "fields": {"Media": "webm", "Container": "webm"}})
        jf_ctl("/_test/patch", {"id": g("e2"), "fields": {"AudioOverride": [
            {"Codec": "opus", "Language": "eng", "Channels": 2, "IsDefault": False},
            {"Codec": "opus", "Language": "fin", "Channels": 2, "IsDefault": True}]}})
        jf_ctl("/_test/lisaa", {"avain": "se2-kevyt", "kentat": {
            "Name": "Kausi 2", "Type": "Season", "Library": "Sarjat", "SeriesId": g("s1"), "SeriesName": "Tunturin tarinat",
            "IndexNumber": 2, "IsFolder": True, "ChildCount": 1, "OfficialRating": "K-7", "DateCreated": "2026-10-09T10:00:00Z"}})
        jf_ctl("/_test/lisaa", {"avain": "e3-kevyt", "kentat": {
            "Name": "Kakkoskausi", "Type": "Episode", "Library": "Sarjat", "SeriesId": g("s1"), "SeriesName": "Tunturin tarinat",
            "SeasonId": g("se2-kevyt"), "ParentIndexNumber": 2, "IndexNumber": 1, "OfficialRating": "K-7", "RunTimeTicks": 24 * 10_000_000,
            "Container": "webm", "Media": "webm", "DateCreated": "2026-10-09T10:00:00Z"}})
        sivu.reload()
        odota("document.querySelectorAll('.valikko .rivi').length >= 7", 15000)
        sivu.evaluate("(function(){var l=document.querySelectorAll('.valikko .rivi');for(var i=0;i<l.length;i++)if(l[i].textContent==='Sarjat')l[i]._valitse()})()")
        odota("Array.prototype.some.call(document.querySelectorAll('.kortti'), function(k){return k.textContent.indexOf('Tunturin tarinat')>=0})")
        sivu.evaluate("(function(){var l=document.querySelectorAll('.kortti');for(var i=0;i<l.length;i++)if(l[i].textContent.indexOf('Tunturin tarinat')>=0){l[i]._valitse();return}})()")
        odota("document.querySelectorAll('.kieliRivi .nappi').length >= 2", 15000)
        sivu.wait_for_timeout(600)
        kr = lambda: sivu.eval_on_selector_all(".kieliRivi .nappi", "l => l.map(e => e.textContent)")
        check("sarjan ja kauden valinnat", kr() == ["Sarjan ääni: Oletus", "Sarjan tekstitys: Oletus", "Kauden ääni: Oletus", "Kauden tekstitys: Oletus"], kr())
        valitse = "(function(t){var l=document.querySelectorAll('.kieliRivi .nappi');for(var i=0;i<l.length;i++)if(l[i].textContent.indexOf(t)===0){l[i]._valitse();return}})"
        sivu.evaluate(valitse + "('Sarjan ääni')")
        sivu.evaluate(valitse + "('Sarjan ääni')")
        sivu.evaluate(valitse + "('Sarjan tekstitys')")
        check("sarja: englanti, ei tekstitystä; kausi: kuten sarjassa",
              kr() == ["Sarjan ääni: Englanti", "Sarjan tekstitys: Ei tekstitystä", "Kauden ääni: kuten sarjassa", "Kauden tekstitys: kuten sarjassa"], kr())
        kuva("08c_sarjan_valinnat")
        odota("document.querySelectorAll('.jaksorivi').length >= 2")
        sivu.evaluate("(function(){var l=document.querySelectorAll('.jaksorivi .jakso');for(var i=0;i<l.length;i++)if(l[i].textContent.indexOf('Jakso 1')>=0&&l[i].className.indexOf('jaksovalinta')<0){l[i]._valitse();return}})()")
        odota("document.body.classList.contains('toisto')")
        sivu.wait_for_timeout(800)
        u, runko = viimeisin("POST", "/api/playback/")
        check("jakso 1: englanti = raita 2, ei tekstitystä", u and g("e1") in u.lower() and runko and runko.get("audioIndex") == 2 and runko.get("subtitleIndex") == -1, (u, runko))
        sivu.evaluate("document.getElementById('video').dispatchEvent(new Event('ended'))")
        sivu.wait_for_timeout(900)
        check("jakson lopussa seuraava jakso", "Seuraava jakso" in (sivu.text_content("#soitin .tila") or ""), sivu.text_content("#soitin .tila"))
        if "Seuraava jakso" in (sivu.text_content("#soitin .tila") or ""):
            paina("Enter")
            sivu.wait_for_timeout(900)
            u3, r3 = viimeisin("POST", "/api/playback/")
            eng = {g("e3-kevyt"): 2, g("e2"): 1}.get((u3 or "").split("/api/playback/")[-1].split("?")[0].lower())
            check("seuraava jakso perii kielet", r3 and eng is not None and r3.get("audioIndex") == eng and r3.get("subtitleIndex") == -1, (u3, r3))
        if sivu.evaluate("document.body.classList.contains('toisto')"):
            paina("Escape")
            sivu.wait_for_timeout(600)
        odota("document.querySelectorAll('.jaksorivi .jaksovalinta').length >= 1", 10000)
        sivu.evaluate("(function(){var l=document.querySelectorAll('.jaksorivi .jaksovalinta');if(l[0])l[0]._valitse()})()")
        odota("document.querySelector('.kohde .nappi') && Array.prototype.some.call(document.querySelectorAll('.kohde .nappi'), function(n){return n.textContent.indexOf('Ääni: ')===0})", 15000)
        check("jakson oma valinta: jakson sivu valikkoineen", nakyma() == "kohde", nakyma())
        kuva("08d_jakson_valinta")

        print("K8. Uudelleenkäynnistys ja laitteen poisto")
        sivu.reload()
        odota("document.querySelector('.valikko .rivi')", 15000)
        check("käynnistys muistaa laitteen ja profiilin", nakyma() == "paa", nakyma())
        odota("document.querySelectorAll('.valikko .rivi').length >= 7")
        sivu.evaluate("(function(){var l=document.querySelectorAll('.valikko .rivi');l[l.length-1]._valitse()})()")
        odota("document.querySelector('.sisalto .nappi')")
        sivu.evaluate("(function(){var l=document.querySelectorAll('.nappi');for(var i=0;i<l.length;i++)if(l[i].textContent==='Kirjaudu ulos tältä televisiolta')l[i]._valitse()})()")
        odota("document.querySelector('.koodi')", 15000)
        check("poiston jälkeen palataan liittämiseen", nakyma() == "liitos" and not sivu.evaluate("localStorage.getItem('media.token')"), nakyma())
        _, laitteet, _ = b.api("GET", "/api/laitteet")
        check("laite poistui palvelimelta", laite_id and laite_id not in json.dumps(laitteet), laite_id)

        loki = sivu.evaluate("fetch('/_koe/loki',{method:'POST'}).then(r=>r.json())")
        lajit = sorted({r["laji"] for r in loki})
        check("koeraportoija lähettää tapahtumat (käynnistys, näppäimet, näkymät)", {"kaynnistys", "nappain", "nakyma", "kohdistus"} <= set(lajit), lajit)
        check("ei JavaScript-virheitä", not virheet, virheet[:3])
        selain.close()

    print()
    if FAILS:
        print(f"{len(FAILS)} VIRHETTÄ:")
        for f in FAILS:
            print("  -", f)
        sys.exit(1)
    print("Kaikki kevyen TV-käyttöliittymän tarkistukset läpäisty.")


if __name__ == "__main__":
    t = time.time()
    main()
