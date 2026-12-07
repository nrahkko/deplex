#!/usr/bin/env python3
"""Yläpalkin ryhmät, asetusten alivalikot ja logo (0.20.0, palaute 7.12.2026).

  V1. Yläpalkissa vain ryhmät Koti · Elokuvat · Videot · Sarjat · (Suora TV) · Musiikki · Kuvat; yhden kirjaston ryhmä
      on suora linkki, eikä kirjastojen nimiä näy palkissa
  V2. Monta kirjastoa (rajapinnan vastaus jäljitelty): ryhmä on painike, hiiri avaa alavalikon ja kaikki kirjastot
      näkyvät; kirjaston valinta avaa sen ja merkitsee ryhmän aktiiviseksi; Esc sulkee
  V3. Kosketus: napautus avaa ja toinen napautus sulkee (ei hover-tilaa); alavalikko mahtuu näyttöön 390 px leveydellä
  V4. Musiikin alla musiikkikirjastot sekä Radiopaja, Live-radio ja Podcastit (kun ne ovat käytössä)
  V5. Näppäimistö: nuoli alas avaa ja siirtää kohdistuksen ensimmäiseen kohtaan
  V6. Asetusten alivalikot: Perhe, Turvallisuus, Laite ja Ylläpidon Tehtävät, Sisältö ja Laitteet saavat osat
      (ensimmäisenä Kaikki: ilman valintaa osio näyttää kaiken, osa rajaa näkymän); osioilla ilman osia ei
      alivalikkoa; Tila avautuu ensimmäiseen osaansa; aktiivisen pääkohdan painallus vetää alivalikon takaisin
  V7. Vanha ankkuri (#kanavalahteet) avaa oikean osan; haun tulos vie osaan (Kieli › Laite)
  V8. Logo: merkki ja nimi; puhelimella vain merkki
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import json
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def nav_tekstit(page):
    return [t.strip() for t in page.locator("header nav > a, header nav > button").all_inner_texts()]


def jaljittele_kirjastot(page):
    """Korvaa /api/libraries-vastauksen: monta elokuva-, sarja- ja videokirjastoa sekä musiikki ja Radiopaja."""
    def kasittele(route):
        r = route.fetch()
        data = r.json()
        libs = data.get("libraries", [])
        radio = [lb for lb in libs if lb.get("radio")]
        omat = [
            {"id": "aa000000000000000000000000000001", "name": "Elokuvat (NAS)", "type": "movies", "image": None},
            {"id": "aa000000000000000000000000000002", "name": "Elokuvat, lisälevy", "type": "movies", "image": None},
            {"id": "aa000000000000000000000000000003", "name": "Lasten elokuvat", "type": "movies", "image": None},
            {"id": "aa000000000000000000000000000004", "name": "Sarjat", "type": "tvshows", "image": None},
            {"id": "aa000000000000000000000000000005", "name": "Dokumenttisarjat", "type": "tvshows", "image": None},
            {"id": "aa000000000000000000000000000006", "name": "Kotivideot", "type": "homevideos", "image": None},
            {"id": "aa000000000000000000000000000007", "name": "GoPro", "type": "homevideos", "image": None},
            {"id": "aa000000000000000000000000000008", "name": "Musiikki", "type": "music", "image": None},
        ]
        route.fulfill(status=200, content_type="application/json", body=json.dumps({**data, "libraries": omat + radio}))
    page.route("**/api/libraries", kasittele)


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()

        print("V1. Ryhmät yläpalkissa")
        actx, a, aerr = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        expect(a.locator("header nav [data-nav=koti]")).to_be_visible(timeout=10000)
        a.wait_for_timeout(800)
        n = nav_tekstit(a)
        check("ryhmät järjestyksessä", n[:3] == ["Koti", "Elokuvat", "Sarjat"] and "Musiikki" in n, n)
        check("yhden kirjaston ryhmä on linkki", a.locator("header nav a[data-nav=elokuvat]").count() == 1)
        check("ei alavalikkoa", a.locator("[data-alavalikko]").count() == 0)
        shot(a, "valikko_1_ryhmat")

        print("V2. Monta kirjastoa: hiiri")
        jaljittele_kirjastot(a)
        a.goto(BASE + "/")
        nappi = a.locator("header nav button[data-nav=elokuvat]")
        expect(nappi).to_be_visible(timeout=10000)
        n = nav_tekstit(a)
        check("palkissa ryhmät, ei kirjastojen nimiä", n[:4] == ["Koti", "Elokuvat", "Videot", "Sarjat"] and "GoPro" not in n and "Lasten elokuvat" not in n, n)
        nappi.hover()
        valikko = a.locator("[data-alavalikko=elokuvat]")
        expect(valikko).to_be_visible(timeout=3000)
        check("kaikki elokuvakirjastot", valikko.locator("a").all_inner_texts() == ["Elokuvat (NAS)", "Elokuvat, lisälevy", "Lasten elokuvat"], valikko.locator("a").all_inner_texts())
        check("aria-expanded", nappi.get_attribute("aria-expanded") == "true")
        shot(a, "valikko_2_hiiri")
        a.mouse.move(700, 500)  # kuvakaappaus vierittää sivua, ja vieritys sulkee alavalikon
        nappi.hover()
        expect(valikko).to_be_visible(timeout=3000)
        valikko.locator("a", has_text="Lasten elokuvat").click()
        a.wait_for_url("**/kirjasto/aa000000000000000000000000000003", timeout=5000)
        expect(a.locator("[data-alavalikko]")).to_have_count(0)
        check("ryhmä aktiivinen kirjastossa", "active" in (a.locator("header nav button[data-nav=elokuvat]").get_attribute("class") or ""))
        a.locator("header nav button[data-nav=sarjat]").hover()
        expect(a.locator("[data-alavalikko=sarjat]")).to_be_visible(timeout=3000)
        a.keyboard.press("Escape")
        expect(a.locator("[data-alavalikko]")).to_have_count(0)
        check("Esc sulkee", True)
        a.mouse.move(700, 500)

        print("V4. Musiikki")
        a.locator("header nav button[data-nav=musiikki]").click()
        mv = a.locator("[data-alavalikko=musiikki]")
        expect(mv).to_be_visible(timeout=3000)
        mt = mv.locator("a").all_inner_texts()
        check("musiikki ja Radiopajan osat", mt[0] == "Musiikki" and any("Live" in x for x in mt) and "Podcastit" in mt, mt)
        if mv.locator("[data-alalinkki=live]").count():
            mv.locator("[data-alalinkki=live]").click()
            a.wait_for_url("**/radiopaja?osio=live", timeout=5000)
            check("Live-radio avautuu", a.locator("[data-radiopaja=live]").count() == 1)
        check("selain ilman virheitä", not [e for e in aerr if "401" not in e], aerr)

        print("V5. Näppäimistö")
        a.goto(BASE + "/")
        nappi = a.locator("header nav button[data-nav=videot]")
        expect(nappi).to_be_visible(timeout=10000)
        nappi.focus()
        a.keyboard.press("ArrowDown")
        expect(a.locator("[data-alavalikko=videot]")).to_be_visible(timeout=3000)
        a.wait_for_timeout(100)
        check("kohdistus ensimmäiseen", a.evaluate("document.activeElement && document.activeElement.textContent") == "Kotivideot")
        a.keyboard.press("Escape")

        print("V6. Asetusten alivalikot")
        for alue, osio, osat in [("asetukset", "perhe", ["profiilit", "laitteet"]), ("asetukset", "turvallisuus", ["tili", "avaimet", "pin"]),
                                 ("asetukset", "laite", ["kieli", "toisto"]), ("yllapito", "tehtavat", ["vikailmoitukset"]),
                                 ("yllapito", "sisalto", ["alkuteemat", "kanavalahteet"]), ("yllapito", "laitteet", ["tv", "mobiili"])]:
            a.goto(BASE + f"/{alue}?osio={osio}", wait_until="domcontentloaded")  # reitin jäljittely ei hidasta latausta
            av = a.locator(f"[data-osat={osio}]")
            expect(av).to_be_visible(timeout=10000)
            expect(av.locator(f"a[data-kohta={osat[-1]}]")).to_be_visible(timeout=5000)
            kohdat = [x.get_attribute("data-kohta") for x in av.locator("a").all()]
            check(f"{osio}: Kaikki ja osat {kohdat}", kohdat[0] == "" and all(o in kohdat for o in osat), kohdat)
            check(f"{osio}: ilman valintaa kaikki osat näkyvät (Kaikki valittu)", av.locator("a[aria-current=page]").get_attribute("data-kohta") == "")
        a.goto(BASE + "/asetukset?osio=perhe")
        expect(a.locator("[data-osat=perhe] a[data-kohta=kutsut]")).to_be_visible(timeout=10000)
        check("Perhe: kutsut ylläpitäjälle", True)
        a.goto(BASE + "/asetukset?osio=perhe&kohta=laitteet")
        expect(a.locator("section[aria-labelledby=laitteet]")).to_be_visible(timeout=10000)
        check("Laitteet-osa: ei profiililistaa", a.locator("section[aria-labelledby=profiilit]").count() == 0)
        a.locator("[data-osat=perhe] a[data-kohta='']").click()
        expect(a.locator("section[aria-labelledby=profiilit]")).to_be_visible(timeout=5000)
        check("Kaikki: profiilit ja laitteet samalla sivulla", a.locator("section[aria-labelledby=laitteet]").count() == 1)
        a.goto(BASE + "/asetukset?osio=profiili")
        a.wait_for_timeout(500)
        check("Profiili: ei alivalikkoa", a.locator("[data-osat]").count() == 0)
        a.goto(BASE + "/yllapito?osio=tila")
        av = a.locator("[data-osat=tila]")
        expect(av).to_be_visible(timeout=10000)
        check("Tila: ensimmäinen osa valittu, ei Kaikki-kohtaa", av.locator("a[aria-current=page]").get_attribute("data-kohta") == "palvelin" and av.locator("a[data-kohta='']").count() == 0)
        tila = a.locator(".sivupalkki a[data-osio=tila]")
        tila.click()
        expect(av).to_have_count(0)
        check("pääkohdan painallus vetää alivalikon takaisin", tila.get_attribute("aria-expanded") == "false" and "osio=tila" in a.url)
        shot(a, "valikko_6_kiinni")
        tila.click()
        expect(a.locator("[data-osat=tila]")).to_be_visible(timeout=3000)
        check("toinen painallus avaa", tila.get_attribute("aria-expanded") == "true")
        a.locator(".sivupalkki a[data-osio=sisalto]").click()
        expect(a.locator("[data-osat=sisalto]")).to_be_visible(timeout=5000)
        check("toinen osio avautuu alivalikkoineen", a.locator("[data-osat=tila]").count() == 0)
        a.goto(BASE + "/yllapito?osio=tehtavat")
        expect(a.locator("[data-osat=tehtavat]")).to_be_visible(timeout=10000)
        a.locator(".sivupalkki a[data-osio=tehtavat]").click()
        expect(a.locator("[data-osat=tehtavat]")).to_have_count(0)
        a.locator(".sivupalkki a[data-osio=tila]").click()
        expect(a.locator("[data-osat=tila]")).to_be_visible(timeout=5000)
        check("vedetty alivalikko ei jää kiinni toisessa osiossa", True)

        print("V7. Ankkuri ja haku")
        a.goto(BASE + "/yllapito#kanavalahteet")
        a.wait_for_url("**/yllapito?osio=sisalto&kohta=kanavalahteet*", timeout=8000)
        check("ankkuri → Sisältö › Kanavalähteet", a.locator("[data-osat=sisalto] a[aria-current=page]").get_attribute("data-kohta") == "kanavalahteet")
        a.goto(BASE + "/asetukset")
        kentta = a.locator("[data-asetushaku]:visible").first
        expect(kentta).to_be_visible(timeout=10000)
        kentta.fill("kieli")
        tulos = a.locator("[data-hakutulokset] a", has_text="Kieli").first
        expect(tulos).to_be_visible(timeout=3000)
        check("tulos näyttää osan", "›" in tulos.inner_text(), tulos.inner_text())
        tulos.click()
        a.wait_for_url("**/asetukset?osio=laite&kohta=kieli", timeout=5000)
        expect(a.locator("section[aria-labelledby=kieli]")).to_be_visible(timeout=5000)

        print("V8. Logo")
        a.goto(BASE + "/")
        logo = a.locator("header [data-logo]")
        expect(logo).to_be_visible(timeout=10000)
        check("merkki ja nimi", logo.locator("svg").count() == 1 and logo.locator(".sana").inner_text() == "Deplex")
        a.unroute_all(behavior="ignoreErrors")
        actx.close()

        print("V3. Kosketus puhelimessa")
        kctx, _, _ = kirjaudu(browser, "testi-sub-onni", "Onni Testi", ["role-user"], viewport=(390, 844))
        tila = kctx.storage_state()
        kctx.close()
        tctx = browser.new_context(viewport={"width": 390, "height": 844}, has_touch=True, is_mobile=True, locale="fi-FI",
                                   storage_state=tila, extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        tp = tctx.new_page()
        jaljittele_kirjastot(tp)
        tp.goto(BASE + "/")
        nappi = tp.locator("header nav button[data-nav=elokuvat]")
        expect(nappi).to_be_visible(timeout=10000)
        nappi.tap()
        v = tp.locator("[data-alavalikko=elokuvat]")
        expect(v).to_be_visible(timeout=3000)
        laatikko = v.bounding_box()
        check("napautus avaa; alavalikko mahtuu näyttöön", laatikko and laatikko["x"] >= 0 and laatikko["x"] + laatikko["width"] <= 390, laatikko)
        check("ei vaakavieritystä", tp.evaluate("document.documentElement.scrollWidth") <= 390)
        tp.screenshot(path=os.path.join(OUT, "valikko_3_puhelin.png"))
        nappi.tap()
        expect(tp.locator("[data-alavalikko]")).to_have_count(0)
        check("toinen napautus sulkee", True)
        nappi.tap()
        expect(v).to_be_visible(timeout=3000)
        v.locator("a").nth(1).tap()
        tp.wait_for_url("**/kirjasto/aa000000000000000000000000000002", timeout=5000)
        check("kirjasto avautuu napautuksella", True)
        check("puhelimella logossa vain merkki", not tp.locator("header [data-logo] .sana").is_visible())
        tp.unroute_all(behavior="ignoreErrors")
        tctx.close()

        browser.close()
    print()
    print("VIRHEITÄ:", len(FAILS))
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
