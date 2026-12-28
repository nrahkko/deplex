#!/usr/bin/env python3
"""Samsung-sovelluksen etätoisto puhelimesta tai selaimesta ("Toista telkkarissa").

  E1. Sovellus avaa komentokanavan → televisio näkyy toisen tilin (Hannu) listalla samassa verkossa
  E2. Hannu lähettää elokuvan → televisio näyttää lupakyselyn → Salli kerran → toisto alkaa televisiossa
      pyytäjän tunnisteella (X-Media-Etatoisto), otsikko ja "Puhelimesta: Hannu Testi" näkyvät
  E3. Kaukosäädin puhelimesta: tauko, jatko, kelaus, tekstitys ja ääniraita (etätoisto säilyy, vaikka toisto avataan uudelleen)
  E4. Lopetus puhelimesta → soitin sulkeutuu ja ilmoitus näkyy
  E5. Hylkää kaukosäätimen Takaisin-näppäimellä → puhelin saa 403
  E6. Deplex pois ruudulta (visibilitychange) → televisio poistuu listalta
  E7. Vanhalla tunnisteella kesken jäänyt kysely ei pudota uutta liitosta

Välityspalvelin: `KEVYT_IP=10.20.3.17 python3 tizen/testi/valityspalvelin.py 8790`; ydin: DEPLEX_TV_PRESENT_S=3. Ks. apurit.py."""
import threading

from playwright.sync_api import sync_playwright

from apurit import HOME_PHONE, KOODI, Televisio, cast_play, check, devices, loppu, mediatv, tili

NIMI = "Mökin Samsung"


def taustalla(f):
    tulos = {}
    t = threading.Thread(target=lambda: tulos.update(r=f()), daemon=True)
    t.start()
    return t, tulos


def main():
    a, ame = tili("testi-sub-aino", "Aino Testi")
    with sync_playwright() as p:
        t = Televisio(p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"]))
        s = t.s
        print("E0. Televisio liitetään")
        t.avaa()
        t.odota(KOODI)
        st, js, _ = a.api("POST", "/api/laite/hyvaksy", {"code": t.teksti(".koodi"), "approve": True, "name": NIMI}, csrf=ame["csrf"])
        check("tili hyväksyy television", st == 200, (st, js))
        t.odota_nakyma("profiilit")
        s.wait_for_timeout(1500)
        check("komentokanava auki jo ennen profiilin valintaa", any(m == "GET" and u.startswith("/api/laite/komennot?odota=25&ohjaus=1") for m, u, _, _ in t.pyynnot))

        print("E1. Hannu näkee television")
        h, hme = tili("testi-sub-hannu", "Hannu Testi", ["role-user"])
        _, lib, _ = h.api("GET", "/api/libraries")
        libs = {l["name"]: l["id"] for l in lib["libraries"]}
        _, elokuvat, _ = h.api("GET", f"/api/items?parentId={libs['Elokuvat']}&limit=20")
        elokuva = elokuvat["items"][0]
        st, js = devices(h, HOME_PHONE)
        d = mediatv(js, NIMI)
        check("televisio Hannun listalla", st == 200 and len(d) == 1, js)
        check("kaukosäädin tarjolla (ohjaus=1)", d and "pause" in d[0].get("controls", []), d)
        kahva = d[0]["id"] if d else "mtv-puuttuu"

        print("E2. Lupakysely ja toisto")
        saie, tulos = taustalla(lambda: cast_play(h, hme, kahva, {"itemId": elokuva["id"], "startTicks": 30_000_000}))
        s.wait_for_selector(".lupa")
        teksti = t.teksti(".lupa")
        check("lupakysely: kuka ja mitä", "Hannu Testi haluaa katsoa televisiosta" in teksti and elokuva["name"] in teksti, teksti)
        check("aika ja Takaisin-näppäimen merkitys", " s kuluessa. Takaisin hylkää." in teksti, teksti)
        check("vaihtoehdot: Salli kerran, Salli aina, Hylkää", t.tekstit(".lupa .nappi") == ["Salli kerran", "Salli aina", "Hylkää"], t.tekstit(".lupa .nappi"))
        check("kohdistus Salli kerran", t.teksti(".lupa .nappi.kohd") == "Salli kerran")
        t.kuva("e2_lupa")
        t.paina("Enter")
        saie.join(20)
        st, js, _ = tulos.get("r", (None, None, None))
        check("puhelin: toisto alkoi televisiossa", st == 200, (st, js))
        t.odota("document.body.classList.contains('toisto') && document.getElementById('video').getAttribute('src')")
        pb = [o for m, u, _, o in t.pyynnot if m == "POST" and u == f"/api/playback/{elokuva['id']}"]
        check("toisto pyytäjän tunnisteella", pb and pb[-1].get("x-media-etatoisto", "").count(".") == 1, pb[-1:])
        check("otsikko televisiossa", t.teksti("#soitin .otsikko") == elokuva["name"], t.teksti("#soitin .otsikko"))
        check("lähettäjä näkyy", "Puhelimesta: Hannu Testi" in t.teksti("#soitin"), t.teksti("#soitin .ala"))
        s.wait_for_timeout(1500)
        t.kuva("e2_toisto")
        _, js, _ = h.api("GET", f"/api/cast/{kahva}", extra={"X-Real-Ip": HOME_PHONE})
        check("puhelin näkee toiston", (js or {}).get("session", {}).get("title") == elokuva["name"], js)

        print("E3. Kaukosäädin puhelimesta")

        def ohjaa(**runko):
            return h.api("POST", f"/api/cast/{kahva}/control", runko, csrf=hme["csrf"], extra={"X-Real-Ip": HOME_PHONE})

        st, _, _ = ohjaa(action="pause")
        check("tauko 200", st == 200, st)
        t.odota("document.getElementById('video').paused")
        check("televisio pysähtyi", s.evaluate("document.getElementById('video').paused"))
        ohjaa(action="play")
        t.odota("!document.getElementById('video').paused")
        check("televisio jatkaa", not s.evaluate("document.getElementById('video').paused"))
        ohjaa(action="seek", value=14)
        t.odota("document.getElementById('video').currentTime >= 13.5")
        check("kelaus puhelimesta", s.evaluate("document.getElementById('video').currentTime") < 20, s.evaluate("document.getElementById('video').currentTime"))
        _, js, _ = h.api("GET", f"/api/cast/{kahva}", extra={"X-Real-Ip": HOME_PHONE})
        istunto = (js or {}).get("session", {})
        teksti = next((x["index"] for x in istunto.get("subtitles", []) if x.get("kind") == "text"), None)
        aani = next((x["index"] for x in istunto.get("audioTracks", []) if x["index"] != istunto.get("audioIndex")), None)
        check("puhelin näkee raidat", teksti is not None and aani is not None, istunto)
        ohjaa(action="subtitle", value=teksti)
        t.odota("document.querySelector('#video track')")
        check("tekstitys puhelimesta", s.evaluate("document.querySelector('#video track').src").find("/stream/") > 0)
        ennen = len(t.toistot())
        ohjaa(action="audio", value=aani)
        s.wait_for_timeout(2000)
        uusi = t.toistot()[ennen:]
        check("ääniraita puhelimesta: toisto avataan uudelleen, tekstitys säilyy", len(uusi) == 1 and uusi[0][1].get("audioIndex") == aani and uusi[0][1].get("subtitleIndex") == teksti, uusi)
        otsake = [o for m, u, _, o in t.pyynnot if m == "POST" and u == f"/api/playback/{elokuva['id']}"][-1]
        check("pyytäjän tunniste mukana", otsake.get("x-media-etatoisto", "").count(".") == 1)
        _, js, _ = h.api("GET", f"/api/cast/{kahva}", extra={"X-Real-Ip": HOME_PHONE})
        check("etätoisto jatkuu puhelimen silmin", (js or {}).get("session", {}).get("title") == elokuva["name"], js)

        print("E4. Lopetus puhelimesta")
        st, _, _ = ohjaa(action="stop")
        check("lopetus 200", st == 200, st)
        t.odota("!document.body.classList.contains('toisto')")
        check("soitin sulkeutui", s.evaluate("document.getElementById('soitin').className") == "piilo")
        t.odota("document.getElementById('ilmoitus').textContent.indexOf('Puhelin lopetti') >= 0", 5000)
        otsakkeet = [o for m, u, _, o in t.pyynnot if m == "POST" and u == "/api/playback/report"]
        check("raportit pyytäjän tunnisteella", otsakkeet and all("x-media-etatoisto" in o for o in otsakkeet), len(otsakkeet))

        print("E5. Hylkää Takaisin-näppäimellä")
        saie, tulos = taustalla(lambda: cast_play(h, hme, kahva, {"itemId": elokuva["id"]}))
        s.wait_for_selector(".lupa")
        t.paina("Escape")
        saie.join(20)
        check("puhelin: hylätty (403)", tulos.get("r", (None,))[0] == 403, tulos)
        check("lupaikkuna suljettu, televisio ei toista", s.evaluate("!document.querySelector('.lupa') && !document.body.classList.contains('toisto')"))

        print("E6. Deplex pois ruudulta")
        s.evaluate("window._piilossa = true; Object.defineProperty(document, 'hidden', {configurable: true, get: function(){return window._piilossa}}); document.dispatchEvent(new Event('visibilitychange'))")
        s.wait_for_timeout(1500)
        st, js = devices(h, HOME_PHONE)
        check("televisio poistui listalta", not mediatv(js, NIMI), js)
        check("DELETE /api/laite/komennot lähti", any(m == "DELETE" and u == "/api/laite/komennot" for m, u, _, _ in t.pyynnot))
        s.evaluate("window._piilossa = false; document.dispatchEvent(new Event('visibilitychange'))")
        s.wait_for_timeout(1500)
        _, js = devices(h, HOME_PHONE)
        check("takaisin ruudulle: televisio taas listalla", len(mediatv(js, NIMI)) == 1, js)

        print("E7. Laite poistetaan ja liitetään heti uudelleen")
        laite = s.evaluate("localStorage.getItem('media.laite')")
        # Komentokanavan pitkä kysely on kesken vanhalla tunnisteella, kun laite poistetaan selaimessa.
        st, _, _ = a.api("DELETE", f"/api/laitteet/{laite}", csrf=ame["csrf"])
        check("laite poistettu", st == 200, st)
        s.wait_for_timeout(500)
        t.odota_nakyma("liitos", 40000)
        t.odota(KOODI)
        a.api("POST", "/api/laite/hyvaksy", {"code": t.teksti(".koodi"), "approve": True, "name": NIMI}, csrf=ame["csrf"])
        t.odota_nakyma("profiilit")
        uusi = s.evaluate("localStorage.getItem('media.token')")
        s.wait_for_timeout(3000)
        check("uusi liitos pysyy", uusi and s.evaluate("localStorage.getItem('media.token')") == uusi and t.nakyma() == "profiilit", t.nakyma())
        check("ei JavaScript-virheitä", not t.virheet, t.virheet)
    loppu("Etätoisto")


if __name__ == "__main__":
    main()
