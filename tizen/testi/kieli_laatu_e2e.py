#!/usr/bin/env python3
"""Samsung-sovelluksen kielet ja laadun lasku hitaalla yhteydellä.

  K1. Kieli ilman valintaa: television valikkokieli, tuntematon → englanti; liittämisruudun kielirivi lippuina
  K2. Vaihto kaukosäätimellä: kohdistus avaa nimen, vahvistus molemmilla kielillä, peruutus, valinta säilyy televisiossa
  K3. Koko käyttöliittymä kielellä: kotinäkymän rivit, valikko, kellonajat ja päivät, kirjaston suodattimet
  K4. Asetusten kielirivi ja pohjoissaame
  L1. Kaksi latauspysähdystä kahden minuutin sisällä → pienempi taso samasta kohdasta, ilmoitus, raportissa laatuLaski
  L2. Yksi yli 8 s pysähdys → taas taso alas (480p); katsojan valitsema tekstitys säilyy
  L3. Kelauksen jälkeinen lataus ei laske laatua
  L4. Kodin ulkopuolella seuraava toisto alkaa samalla tasolla 6 tunnin ajan
  T1. Kuvaan piirretty oletustekstitys näkyy valittuna ja sen saa pois; ääniraidan vaihto säilyttää valinnan
Välityspalvelimen takana televisio on ytimelle kodin ulkopuolella, joten automaattinen laatu on 1080p. Ks. apurit.py."""
import json
import re

from playwright.sync_api import sync_playwright

from apurit import KOODI, PIN, Televisio, check, liita, loppu, tili

TOISTO = "document.body.classList.contains('toisto')"
KAY = "(function(){var v=document.getElementById('video');return v&&!v.paused&&v.currentTime>1})()"


def pysahdys(s, kertaa):
    s.evaluate("(n)=>{var v=document.getElementById('video');for(var i=0;i<n;i++){v.dispatchEvent(new Event('waiting'));v.dispatchEvent(new Event('playing'))}}", kertaa)


def main():
    b, me = tili("testi-sub-aino", "Aino Testi")
    with sync_playwright() as p:
        selain = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])

        print("K1. Kieli television valikkokielestä")
        for tv_kieli, kieli, otsikko in (("en-US", "en", "Connect this TV to Deplex"), ("sv-SE", "sv", "Anslut tv:n till Deplex"), ("nn-NO", "nb", "Koble TV-en til Deplex"),
                                         ("de-DE", "de", "Fernseher mit Deplex verbinden"), ("zh-TW", "zh", "将这台电视连接到 Deplex"), ("fr-FR", "en", "Connect this TV to Deplex")):
            t = Televisio(selain, tv_kieli)
            # Koodi tulee tässä testiltä: ydin rajoittaa saman osoitteen avoimia liitoksia.
            t.s.route("**/api/laite/pariliitos", lambda r: r.fulfill(json={"code": "ABCD-1234", "poll": "testi", "interval": 60, "expiresIn": 600}))
            t.avaa()
            t.odota(KOODI)
            check(f"{tv_kieli} → {kieli}", t.teksti("h1") == otsikko and t.s.evaluate("document.documentElement.lang") == kieli, (t.teksti("h1"), t.s.evaluate("navigator.language")))
            check(f"{kieli}: koodin voimassaolo minuutteina, ei täyttämättömiä kohtia", "10" in t.teksti(".koodi + .himmea") and "{" not in t.teksti("#juuri"), t.teksti(".koodi + .himmea"))
            t.kuva(f"k1_liitos_{tv_kieli}")
            t.ctx.close()

        t = Televisio(selain)
        s = t.s
        t.avaa()
        t.odota(KOODI)
        check("fi-FI → suomi", t.teksti("h1") == "Liitä televisio Deplexiin", t.teksti("h1"))
        check("seitsemän kieltä omilla nimillään", t.tekstit(".kielinappi") == ["✓ Suomi", "English", "Davvisámegiella", "Svenska", "Norsk", "Deutsch", "中文"], t.tekstit(".kielinappi"))
        check("otsikko monella kielellä", all(x in t.teksti(".kieliotsikko") for x in ("Kieli", "Language", "Giella", "Sprache")), t.teksti(".kieliotsikko"))
        check("seitsemän lippua", s.locator(".kielinappi .lippu svg").count() == 7)
        st, js, _ = b.api("POST", "/api/laite/hyvaksy", {"code": t.teksti(".koodi"), "approve": True}, csrf=me["csrf"])
        assert st == 200, (st, js)
        t.odota_nakyma("profiilit")
        s.wait_for_selector(".kielivalinta")

        print("K2. Vaihto kaukosäätimellä")

        def auki():
            return s.eval_on_selector_all(".kielinimi", "l => l.filter(e => e.offsetWidth > 0).map(e => e.textContent)")

        def lauseet():
            return t.tekstit(".kielivahvistus h2")

        check("vain valittu kieli nimenä", auki() == ["✓ Suomi"], auki())
        t.kohdista("Deutsch")
        check("kohdistettu kieli nimenä, muut lippuina", auki() == ["Deutsch"], auki())
        t.paina("Enter")
        s.wait_for_selector(".kielivahvistus")
        check("vahvistus molemmilla kielillä", lauseet() == ["Haluatko vaihtaa kielen suomesta saksaan?", "Möchtest du die Sprache von Finnisch auf Deutsch umstellen?"], lauseet())
        check("napit molemmilla kielillä", t.tekstit(".kielivahvistus .nappi") == ["OK", "Peruuta · Abbrechen"], t.tekstit(".kielivahvistus .nappi"))
        t.kuva("k2_vahvistus")
        t.paina("ArrowRight", "Enter", tauko=250)
        check("peruutus sulkee, kieli ennallaan", s.locator(".kielivahvistus").count() == 0 and t.teksti("h1") == "Kuka katsoo?", t.teksti("h1"))
        t.paina("ArrowUp")
        check("kohdistus pois rivistä: valittu taas nimenä", auki() == ["✓ Suomi"], auki())
        t.valitse("Davvisámegiella")
        check("pohjoissaamen lause", lauseet() == ["Haluatko vaihtaa kielen suomesta pohjoissaameen?", "Hálidatgo molsot giela suomas sámegillii?"], lauseet())
        t.paina("Escape")
        check("Takaisin sulkee vahvistuksen", s.locator(".kielivahvistus").count() == 0)
        t.valitse("Deutsch")
        t.paina("Enter")
        s.wait_for_load_state()
        t.odota_nakyma("profiilit")
        check("saksaksi", t.teksti("h1") == "Wer schaut zu?" and s.evaluate("localStorage.getItem('media.kieli')") == "de", t.teksti("h1"))
        s.reload()
        t.odota_nakyma("profiilit")
        check("valinta säilyy uudelleenkäynnistyksessä", t.teksti("h1") == "Wer schaut zu?", t.teksti("h1"))

        print("K3. Käyttöliittymä valitulla kielellä")
        s.wait_for_selector(".profiili")
        t.valitse("Aino Testi")
        t.pin()
        valikko = t.tekstit(".valikko .rivi")
        check("valikko saksaksi, kirjastot omilla nimillään", valikko == ["Start", "Suche", "Live-TV", "Aufnahmen", "Elokuvat", "Sarjat", "Einstellungen"], valikko)
        s.wait_for_selector(".hylly .otsikko")
        rivit = t.tekstit(".hylly .otsikko")
        check("kotinäkymän rivit saksaksi", rivit and all(r.startswith(("Neueste: ", "Neu für dich", "Weiterschauen", "Als Nächstes", "Für dich", "Meine Liste", "Weil ")) for r in rivit), rivit)
        t.kuva("k3_koti_de")
        t.valikko("Live-TV")
        s.wait_for_selector(".kanava .aika")
        ajat = [a for a in t.tekstit(".kanava .aika") if a]
        check("kellonajat kaksoispisteellä", ajat and all(re.fullmatch(r"\d\d:\d\d–\d\d:\d\d", a) for a in ajat), ajat[:3])
        t.valikko("Elokuvat")
        s.wait_for_selector(".ruudukko .kortti")
        palkki = s.eval_on_selector_all(".suodatin .nappi", "l => l.filter(e => e.offsetWidth > 0).map(e => e.textContent)")
        check("suodattimet saksaksi", palkki == ["Sortierung: Titel A–Z", "Kategorie: Alle", "Alter: Alle"], palkki)
        check("määrä saksaksi", re.fullmatch(r"\d+ Filme", t.teksti(".suodatin .maara")), t.teksti(".suodatin .maara"))
        leveys = s.evaluate("Math.max.apply(null, [].map.call(document.querySelectorAll('.suodatin .nappi, .suodatin .maara'), function(e){return e.getBoundingClientRect().right}))")
        check("napit mahtuvat ruudulle", leveys <= 1900, leveys)
        t.kuva("k3_elokuvat_de")

        print("K4. Asetusten kielirivi")
        t.valikko("Einstellungen")
        s.wait_for_selector(".sisalto .kielinappi")
        t.paina("ArrowRight")
        t.kuva("k4_asetukset_de")
        t.valitse("Davvisámegiella")
        t.paina("Enter")
        s.wait_for_load_state()
        t.odota("document.querySelectorAll('.valikko .rivi').length >= 7")
        valikko = t.tekstit(".valikko .rivi")
        check("valikko pohjoissaameksi", valikko == ["Ruoktu", "Oza", "Njuolggo-TV", "Báddemat", "Elokuvat", "Sarjat", "Ásahusat"], valikko)
        t.kuva("k4_koti_se")
        t.valikko("Ásahusat")
        s.wait_for_selector(".sisalto .kielinappi")
        t.paina("ArrowRight")
        t.valitse("Suomi")
        t.paina("Enter")
        s.wait_for_load_state()
        t.odota("document.querySelectorAll('.valikko .rivi').length >= 7")
        check("takaisin suomeksi (tallennettu valinta)", t.tekstit(".valikko .rivi")[0] == "Koti" and s.evaluate("localStorage.getItem('media.kieli')") == "fi", t.tekstit(".valikko .rivi"))

        print("L1. Kaksi pysähdystä → laatu alas")
        t.valikko("Elokuvat")
        s.wait_for_selector(".ruudukko .kortti")
        t.paina("ArrowRight", "Enter")
        s.wait_for_selector(".kohde .nappi.kohd")
        t.paina("Enter")
        t.odota(TOISTO)
        t.odota(KAY, 20000)
        eka = t.toistot()[-1][1]
        check("ensimmäinen toisto ilman laatua (automaattinen)", eka is not None and "quality" not in eka, eka)
        # Katsoja valitsee suomenkielisen tekstityksen kesken toiston: valinta säilyy laadun laskussa.
        t.paina("ArrowDown", tauko=300)
        s.evaluate("(function(){var l=document.querySelectorAll(\"#soitin .lista [data-nimi^='tekstitys ']\");for(var i=0;i<l.length;i++)if(/Suomi/.test(l[i].textContent)){l[i]._valitse();return}})()")
        s.wait_for_timeout(300)
        ennen = len(t.toistot())
        pysahdys(s, 2)
        s.wait_for_timeout(1500)
        uusi = t.toistot()[-1][1] if len(t.toistot()) > ennen else {}
        check("uusi toisto 720p samasta kohdasta", uusi.get("quality") == "720p" and uusi.get("startTicks", 0) > 5_000_000, uusi)
        check("kesken toiston valittu tekstitys säilyy", isinstance(uusi.get("subtitleIndex"), int) and uusi["subtitleIndex"] >= 0, uusi)
        check("ilmoitus ruudulla", "Yhteys on hidas: laatu 720p" in t.teksti("#ilmoitus"), t.teksti("#ilmoitus"))
        t.kuva("l1_laatu")
        s.wait_for_timeout(1500)
        rap = [r for r in t.raportit() if r.get("event") == "start"][-1:]
        check("aloitusraportissa laatuLaski", rap and rap[0].get("laatuLaski", {}).get("mista") == "1080p" and rap[0]["laatuLaski"].get("mihin") == "720p", rap)
        tal = json.loads(s.evaluate("localStorage.getItem('media.laatu')") or "null")
        check("kodin ulkopuolella taso tallentuu seuraavalle toistolle", tal and tal["taso"] == "720p", tal)

        print("L2. Yli 8 s pysähdys")
        t.odota(KAY, 20000)
        s.wait_for_timeout(4500)  # uuden toiston aloituskohtaan siirtyminen on kelaus (4 s)
        ennen = len(t.toistot())
        s.evaluate("document.getElementById('video').dispatchEvent(new Event('waiting'))")
        s.wait_for_timeout(9000)
        uusi = t.toistot()[-1][1] if len(t.toistot()) > ennen else {}
        check("pitkän pysähdyksen jälkeen 480p", uusi.get("quality") == "480p" and uusi.get("subtitleIndex", -1) >= 0, uusi)
        pysahdys(s, 0)
        t.odota(KAY, 20000)
        s.wait_for_timeout(4500)
        ennen = len(t.toistot())
        pysahdys(s, 2)
        s.wait_for_timeout(1000)
        check("alimmalta tasolta ei lasketa", len(t.toistot()) == ennen, t.toistot()[ennen:])

        print("L3. Kelaus ei laske")
        s.evaluate("localStorage.removeItem('media.laatu')")
        t.paina("Escape", tauko=900)
        s.wait_for_selector(".kohde .nappi.kohd")
        t.kohdista("Alusta") if s.locator('[data-nimi="Alusta"]').count() else None
        t.paina("Enter")
        t.odota(TOISTO)
        t.odota(KAY, 20000)
        ennen = len(t.toistot())
        s.evaluate("""(function(){var v=document.getElementById('video');
          for (var i = 0; i < 2; i++) { v.dispatchEvent(new Event('seeking')); v.dispatchEvent(new Event('waiting')); v.dispatchEvent(new Event('playing')); }})()""")
        s.wait_for_timeout(1500)
        check("kelauksen jälkeinen lataus ei käynnistä uutta toistoa", len(t.toistot()) == ennen, t.toistot()[ennen:])

        print("L4. Seuraava toisto samalla tasolla")
        for ika_h, odotus in ((0, "720p"), (7, None)):
            s.evaluate("(h)=>localStorage.setItem('media.laatu', JSON.stringify({taso: '720p', aika: Date.now() - h * 3600000}))", ika_h)
            t.paina("Escape", tauko=900)
            s.wait_for_selector(".kohde .nappi.kohd")
            t.paina("Enter")
            t.odota(TOISTO)
            s.wait_for_timeout(1200)
            check(f"{ika_h} h vanha taso: {odotus or 'ei vaikuta'}", t.toistot()[-1][1].get("quality") == odotus, t.toistot()[-1])
        t.paina("Escape", tauko=900)

        print("T1. Kuvaan piirretty oletustekstitys")
        _, pohja, _ = b.api("GET", "/api/me/soitin")
        st, js, _ = b.api("PUT", "/api/me/soitin", {**pohja, "audioLanguage": "orig", "subtitleLanguage": "eng", "subtitleMode": "always"}, csrf=me["csrf"])
        check("esivalmistelu: englanninkielinen tekstitys aina", st == 200, (st, js))
        t.paina("Enter")
        t.odota(TOISTO)
        t.odota(KAY, 20000)
        t.paina("ArrowDown", tauko=300)
        lista = t.tekstit("#soitin .lista .jakso")
        check("valittuna näkyy kuvaan piirretty tekstitys", "✓ Englanti (kuvaan piirretty)" in lista and "Ei tekstitystä" in lista, lista)
        t.kuva("t1_poltettu")
        ennen = len(t.toistot())
        t.paina("Enter", tauko=1500)
        uusi = t.toistot()[-1][1] if len(t.toistot()) > ennen else {}
        check("Ei tekstitystä avaa toiston ilman sitä", uusi.get("subtitleIndex") == -1, uusi)
        t.odota(KAY, 20000)
        t.paina("ArrowDown", tauko=300)
        s.evaluate("(function(){var l=document.querySelectorAll(\"#soitin .lista [data-nimi^='ääni ']\");for(var i=0;i<l.length;i++)if(l[i].textContent.indexOf('✓')<0){l[i]._valitse();return}})()")
        s.wait_for_timeout(1500)
        uusi = t.toistot()[-1][1]
        check("ääniraidan vaihto: tekstitys pysyy poissa", isinstance(uusi.get("audioIndex"), int) and uusi.get("subtitleIndex") == -1, uusi)
        t.paina("Escape")
        check("ei JavaScript-virheitä", not t.virheet, t.virheet)
        t.ctx.close()

        print("K5. Englanti: päivät ja ajat")
        tunniste, laite = liita(b, me, "Second TV")
        t = Televisio(selain, "en-GB")
        s = t.s
        t.avaa(tunniste, laite)
        t.valikko("Live TV")
        s.wait_for_selector(".opasrivi")
        t.paina("ArrowRight", "ArrowUp", "Enter")
        s.wait_for_selector(".opasSolu.nyt.valittu")
        t.paina(*["ArrowRight"] * 40)
        t.paina("Enter")
        check("opas englanniksi: kaksoispiste, päivä muodossa 28 Dec", re.search(r"(Mon|Tue|Wed|Thu|Fri|Sat|Sun) \d+ [A-Z][a-z]{2} \d\d:\d\d–\d\d:\d\d", t.teksti(".opasKanava") + " ") is not None
              or "Today" in t.teksti(".opasKanava"), t.teksti(".opasKanava"))
        check("alkamisaika englanniksi", t.teksti(".opasHuomio").startswith("Starts ") and " at " in t.teksti(".opasHuomio"), t.teksti(".opasTiedot"))
        t.kuva("k5_opas_en")
        check("ei JavaScript-virheitä", not t.virheet, t.virheet)
    loppu("Kielet ja laatu")


if __name__ == "__main__":
    assert PIN
    main()
