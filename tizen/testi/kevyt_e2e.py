#!/usr/bin/env python3
"""Kevyen TV-käyttöliittymän (Tizen) päästä päähän -testi testiympäristöä vasten.

Edellyttää: testiympäristö käynnissä (tools/testi/kaynnista.sh), omistajan PIN 1234 ja
välityspalvelin `python3 tizen/testi/valityspalvelin.py 8790`. Ohjaus pelkillä kaukosäätimen näppäimillä.
Selain on nykyinen Chromium, joten tämä todentaa logiikan ja rajapinnan, ei Chromium 56 -yhteensopivuutta
(se tarkistetaan erikseen: ES5-jäsennys ja televisiossa ajettava koeajo)."""
import json
import os
import sys
import time

from playwright.sync_api import sync_playwright

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tools", "testi"))
from api_testi import Browser, jf_ctl, oidc_ctl  # noqa: E402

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
        sivu = selain.new_context(viewport={"width": 1920, "height": 1080}).new_page()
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
        check("kohdistus on Hae uusi koodi -napissa", kohd() == "Hae uusi koodi", kohd())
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
        kuva("06_elokuva")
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
        paina("ArrowDown")
        check("alas toiston aikana avaa tekstitysvalikon", kohd() == "tekstitys Ei tekstitystä", kohd())
        rivit = sivu.eval_on_selector_all("#soitin .lista .jakso", "l => l.map(e => e.textContent)")
        check("tekstitysvalikossa kielet suomeksi, ei tiedostomuotoja", all("SUBRIP" not in r and " - " not in r for r in rivit), rivit)
        kuva("07b_tekstitys")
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

        print("K5. Sarja: kaudet ja jaksot")
        paina("Escape")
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
        # 0.3.0: jakson loputtua seuraava jakso tarjotaan ja alkaa OK:lla heti.
        ensimmainen = u
        sivu.evaluate("document.getElementById('video').dispatchEvent(new Event('ended'))")
        odota("document.querySelector('#soitin .tila').textContent.indexOf('Seuraava jakso') === 0")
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
        check("kohdistus tekstitysasetuksessa", kohd() == "asetus tekstitys", kohd())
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
        check("takaisin asetuksiin", kohd() == "asetus tekstitys", kohd())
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

        print("K7b. Haku, tallenteet ja kokeiluasetukset (0.3.0)")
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

        print("K8. Uudelleenkäynnistys ja laitteen poisto")
        sivu.reload()
        odota("document.querySelector('.valikko .rivi')", 15000)
        check("käynnistys muistaa laitteen ja profiilin", nakyma() == "paa", nakyma())
        odota("document.querySelectorAll('.valikko .rivi').length >= 7")
        sivu.evaluate("(function(){var l=document.querySelectorAll('.valikko .rivi');l[l.length-1]._valitse()})()")
        odota("document.querySelector('.sisalto .nappi')")
        sivu.evaluate("(function(){var l=document.querySelectorAll('.nappi');for(var i=0;i<l.length;i++)if(l[i].textContent==='Poista televisio Deplexistä')l[i]._valitse()})()")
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
