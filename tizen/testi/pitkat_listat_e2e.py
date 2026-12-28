#!/usr/bin/env python3
"""Samsung-sovelluksen pitkät listat ja pitkät tekstit: kohdistettu rivi pysyy aina näkyvissä.

  P1. Elokuva, jossa on 40 tekstitystä ja 8 ääniraitaa: valikko mahtuu ruudulle ja vierii, käyttöliittymän kieli ensin
  P2. Sarja, jossa on 18 kautta ja 30 jaksoa: kaudet vierivät sivulle, jaksot alas
  P3. Saksaksi (pisimmät tekstit): sarjan kielivalinnat ja kirjaston suodattimet mahtuvat ruudulle
  P4. Kotivideokirjasto on valikossa
Pitkät tiedot lisätään ytimen vastauksiin testissä. Ks. apurit.py."""
import re

from playwright.sync_api import sync_playwright

from apurit import Televisio, check, liita, loppu, tili

KIELET = "chi cze dan dut est fin fre ger gre heb hin hun ind ita jpn kor may nob pol por rum rus slo spa swe tha tur ukr vie eng".split()


def pitka_toisto(r):
    v = r.fetch()
    js = v.json()
    js["subtitles"] = [{"index": 10 + i, "language": KIELET[i % len(KIELET)], "title": f"Raita {i}", "kind": "text" if i % 2 else "burn",
                        "url": f"/stream/olematon/{i}.vtt" if i % 2 else None} for i in range(40)]
    js["audioTracks"] = [{"index": 1 + i, "language": KIELET[i], "title": f"Ääni {i}", "channels": 6 if i else 2} for i in range(8)]
    js["defaultSubtitleIndex"] = -1
    r.fulfill(response=v, json=js)


def main():
    b, me = tili("testi-sub-aino", "Aino Testi")
    tunniste, laite = liita(b, me)
    with sync_playwright() as p:
        t = Televisio(p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"]), "de-DE")
        s = t.s

        def nakyvissa():
            """Kohdistettu elementti kokonaan ruudulla eikä oman ikkunansa ulkopuolella."""
            return s.evaluate("""(function(){var e=document.querySelector('.kohd');if(!e)return 'ei kohdistusta';var r=e.getBoundingClientRect();
              if(r.left<0||r.right>1920||r.top<0||r.bottom>1080)return [r.left,r.top,r.right,r.bottom];
              for(var p=e.parentNode;p&&p!==document.body;p=p.parentNode){if(getComputedStyle(p).overflow!=='hidden')continue;
                var q=p.getBoundingClientRect();if(r.top<q.top-1||r.bottom>q.bottom+1||r.left<q.left-1||r.right>q.right+1)return [p.className,r.top,r.bottom,q.top,q.bottom]}
              return true})()""")

        def kay_lapi(nappi, kertaa):
            huonot = []
            for i in range(kertaa):
                t.paina(nappi, tauko=40)
                n = nakyvissa()
                if n is not True:
                    huonot.append((i, t.kohd(), n))
            return huonot

        t.avaa(tunniste, laite)
        print("P1. 40 tekstitystä ja 8 ääniraitaa")
        t.valikko("Elokuvat")
        s.wait_for_selector(".ruudukko .kortti")
        palkki = s.evaluate("[].map.call(document.querySelectorAll('.suodatin .nappi, .suodatin .maara'), function(e){return e.getBoundingClientRect().right})")
        check("suodattimet ruudulla saksaksi", max(palkki) <= 1900, palkki)
        t.paina("ArrowRight", "Enter")
        s.wait_for_selector(".kohde .nappi.kohd")
        s.route(re.compile(r"/api/playback/[0-9a-f-]+$"), pitka_toisto)
        t.paina("Enter")
        t.odota("document.body.classList.contains('toisto')")
        s.wait_for_timeout(1500)
        t.paina("ArrowDown", tauko=400)
        rivit = t.tekstit("#soitin .lista .jakso")
        check("kaikki raidat listassa", len(rivit) == 1 + 40 + 8, len(rivit))
        check("käyttöliittymän kieli ja englanti ensin", rivit[1:4] == ["Deutsch", "Deutsch", "Englisch"], rivit[:5])
        laatikko = s.evaluate("(function(){var r=document.querySelector('#soitin .lista').getBoundingClientRect();return [r.top,r.bottom]})()")
        check("lista mahtuu ruudulle", laatikko[0] >= 0 and laatikko[1] <= 1080, laatikko)
        t.kuva("p1_alku")
        huonot = kay_lapi("ArrowDown", 48)
        check("alas viimeiseen: jokainen rivi näkyvissä", not huonot and (t.kohd() or "").startswith("ääni "), (huonot[:3], t.kohd()))
        t.kuva("p1_loppu")
        huonot = kay_lapi("ArrowUp", 48)
        check("takaisin ylös: jokainen rivi näkyvissä", not huonot and t.kohd() == "tekstitys Keine Untertitel", (huonot[:3], t.kohd()))
        otsikko = s.evaluate("(function(){var a=document.querySelector('#soitin .lista h2').getBoundingClientRect(),b=document.querySelector('#soitin .kikkuna').getBoundingClientRect();return a.top>=b.top-1})()")
        check("otsikko näkyy ylimmällä rivillä", otsikko)
        t.paina("Escape", tauko=200)
        t.paina("Escape", tauko=800)
        t.paina("Escape", "Escape")

        print("P2. 18 kautta ja 30 jaksoa")

        def pitkat_kaudet(r):
            v = r.fetch()
            js = v.json()
            js["items"] = [{**js["items"][0], "name": f"Staffel {i + 1}", "indexNumber": i + 1} for i in range(18)]
            r.fulfill(response=v, json=js)

        def pitkat_jaksot(r):
            v = r.fetch()
            js = v.json()
            js["items"] = [{**js["items"][0], "name": f"Folge mit einem Namen {i + 1}", "indexNumber": i + 1} for i in range(30)]
            r.fulfill(response=v, json=js)

        def pitka_kuvaus(r):
            v = r.fetch()
            js = v.json()
            if js.get("type") == "series":
                js["overview"] = "Eine sehr lange Beschreibung der Serie, die über mehrere Zeilen geht. " * 12
            elif js.get("type") == "episode":
                js["media"] = {**(js.get("media") or {}), "audio": [{"index": 1, "language": "ger"}, {"index": 2, "language": "eng"}],
                               "subtitles": [{"index": 3, "language": "ger"}]}
            r.fulfill(response=v, json=js)

        s.route(re.compile(r"/api/shows/[^/]+/seasons"), pitkat_kaudet)
        s.route(re.compile(r"/api/shows/[^/]+/episodes"), pitkat_jaksot)
        s.route(re.compile(r"/api/items/[0-9a-f-]+$"), pitka_kuvaus)
        t.valikko("Sarjat")
        s.wait_for_selector(".ruudukko .kortti")
        s.wait_for_timeout(500)
        t.paina("ArrowRight", "Enter")
        s.wait_for_selector(".kaudet .nappi.kohd")
        s.wait_for_selector(".jaksorivi")
        s.wait_for_timeout(500)
        leveys = s.evaluate("Math.max.apply(null, [].map.call(document.querySelectorAll('.kieliRivi .nappi'), function(e){return e.getBoundingClientRect().right}))")
        check("P3: kielivalinnat ruudulla saksaksi", 0 < leveys <= 1900, leveys)
        t.kuva("p2_sarja_de")
        huonot = kay_lapi("ArrowRight", 17)
        check("kaudet vierivät: viimeinen näkyvissä", not huonot and t.kohd() == "kausi Staffel 18", (huonot[:3], t.kohd()))
        t.kuva("p2_kaudet")
        s.wait_for_timeout(1500)
        check("nopean selauksen jälkeen vain viimeisen kauden jaksot", s.locator(".jaksorivi").count() == 30, s.locator(".jaksorivi").count())
        t.paina("ArrowDown")
        check("kaudelta alas: ensimmäinen jakso", t.kohd() == "jakso Folge mit einem Namen 1", t.kohd())
        t.paina("ArrowUp")
        check("jaksosta ylös: sama kausi", t.kohd() == "kausi Staffel 18", t.kohd())
        huonot = kay_lapi("ArrowDown", 30)
        check("jaksot vierivät: viimeinen näkyvissä", not huonot and (t.kohd() or "").endswith("30"), (huonot[:3], t.kohd()))
        t.kuva("p2_jaksot")
        huonot = kay_lapi("ArrowUp", 29)
        check("ylös ensimmäiseen jaksoon", not huonot and (t.kohd() or "").endswith("Namen 1"), (huonot[:3], t.kohd()))

        print("P4. Kotivideot")

        def kotivideoksi(r):
            v = r.fetch()
            js = v.json()
            for l in js["libraries"]:
                if l["name"] == "Elokuvat":
                    l.update(name="Kotivideot", type="homevideos")
            r.fulfill(response=v, json=js)

        s.route(re.compile(r"/api/libraries$"), kotivideoksi)
        s.reload()
        t.odota("document.querySelectorAll('.valikko .rivi').length >= 7")
        t.valikko("Kotivideot")
        s.wait_for_selector(".ruudukko .kortti")
        check("kotivideokirjasto valikossa, määrä videoina", re.fullmatch(r"\d+ Videos", t.teksti(".suodatin .maara")), t.teksti(".suodatin .maara"))
        check("ei JavaScript-virheitä", not t.virheet, t.virheet)
    loppu("Pitkät listat")


if __name__ == "__main__":
    main()
