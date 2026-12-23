#!/usr/bin/env python3
"""Ylläpidon Tila osiin ja haku ylläpitoon (0.19.0, palaute 7.12.2026).

  T1. Tila avautuu ensimmäiseen osaan (Mediamoottori); sivupalkissa Tilan alla sisennetty alivalikko, muut osat
      eivät näy samalla sivulla
  T2. (0.33.0) Säädöt ovat omassa osiossaan Palvelimen asetukset: se avautuu ensimmäiseen osaansa (Osoite);
      alivalikosta osaan: osoite ?kohta=, vain sen osan sisältö (Suora TV: kanavalähteet + suoran TV:n palvelin)
  T3. Kanavalähteiden rivi ei mene kortin yli (esimerkkirivi lisättynä) leveyksillä 1440, 1100 ja 390
  T4. Muu osio: alivalikko kiinni
  T5. Puhelimessa: sivupalkki piilossa, osat rivinä otsikon alla, ei vaakavieritystä
  T6. Haku ylläpidossa: sivupalkin kenttä, tulos osa näkyvissä (Tila › Lataus- ja toivepalvelut), avaa osan ja
      korostaa otsikon, haku tyhjenee
  T7. Haku toimii osion ollessa auki; omien asetusten haku ennallaan
  T8. Vanhat osoitteet: ?osio=liitannaiset → Tila › Liitännäiset, ?osio=palvelin → Tila › Mediamoottori;
      (0.33.0) ?osio=tila&kohta=suoratv → Palvelimen asetukset › Suora TV
  T9. (0.20.1) Musiikkikirjaston kappale, jota moottori ei pystynyt lukemaan (ei kestoa), näkyy Mediamoottori-osassa
      kirjaston kohdalla; kun kesto palaa, ilmoitus poistuu
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402
from api_testi import JF, request  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
KOHDAT = ["palvelin", "liitannaiset", "jftehtavat", "loki", "varmuuskopio", "paivitykset"]  # 0.35.0: loki
# 0.36.0–0.38.0: linkkikortit, ulkoasut ja tekoäly
PA_KOHDAT = ["osoite", "palvelut", "linkkikortit", "ulkoasut", "tekoaly", "avustaja", "tekstitykset", "suoratv", "matka", "gpu", "kirjautuminen", "ominaisuudet"]


def yli_reunan(page):
    """Kanavalähteiden lohkon elementit, joiden oikea reuna on kortin (article) oikean reunan yli."""
    return page.evaluate("""() => {
        const a = document.querySelector('[data-ryhma=viritin]');
        if (!a) return ['ei lohkoa'];
        const raja = a.getBoundingClientRect().right + 1;
        return Array.from(a.querySelectorAll('*')).filter(e => e.getBoundingClientRect().width > 0 && e.getBoundingClientRect().right > raja)
            .map(e => e.tagName + (e.className ? '.' + String(e.className).split(' ')[0] : '') + ' ' + Math.round(e.getBoundingClientRect().right - raja));
    }""")


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, a, errors = kirjaudu(browser, "testi-tila-aino", "Aino Testi", ["role-admin"])
        a.set_viewport_size({"width": 1440, "height": 900})

        print("T1. Tila → Mediamoottori")
        a.goto(BASE + "/yllapito?osio=tila")
        expect(a.locator("section[aria-labelledby=palvelin]")).to_be_visible(timeout=10000)
        linkit = a.locator("[data-tila-kohdat] a").evaluate_all("l => l.map(x => x.dataset.kohta)")
        check("alivalikossa kaikki osat järjestyksessä", linkit == KOHDAT, linkit)
        check("ensimmäinen osa valittuna", a.locator("[data-tila-kohdat] a[aria-current=page]").get_attribute("data-kohta") == "palvelin")
        sis = a.locator("[data-tila-kohdat]").bounding_box()
        tila = a.locator(".sivupalkki a[data-osio=tila]").bounding_box()
        check("alivalikko sisennetty Tilan alle", sis["x"] > tila["x"] + 15 and sis["y"] >= tila["y"] + tila["height"] - 1, (sis, tila))
        check("muut osat eivät näy samalla sivulla", a.locator("[data-jarjestelma], #paivitykset, [data-tehtavat], [data-liitannaiset], [data-suoratv-admin]").count() == 0)
        shot(a, "tila-1-mediamoottori")

        print("T2. Osaan alivalikosta")
        a.locator(".sivupalkki a[data-osio=palvelinasetukset]").click()
        a.wait_for_url("**/yllapito?osio=palvelinasetukset")
        expect(a.locator("[data-ryhma=osoite]")).to_be_visible(timeout=10000)
        pa = a.locator("[data-osat=palvelinasetukset] a").evaluate_all("l => l.map(x => x.dataset.kohta)")
        check("Palvelimen asetusten osat järjestyksessä, ei Kaikki-kohtaa", pa == PA_KOHDAT, pa)
        check("Tilan alivalikko sulkeutui", a.locator("[data-tila-kohdat]").count() == 0)
        a.locator("[data-osat=palvelinasetukset] a[data-kohta=suoratv]").click()
        a.wait_for_url("**/yllapito?osio=palvelinasetukset&kohta=suoratv")
        expect(a.locator("[data-ryhma=viritin]")).to_be_visible(timeout=10000)
        expect(a.locator("[data-suoratv-admin]")).to_be_visible(timeout=10000)
        muut = a.locator("[data-ryhma=palvelut], [data-ryhma=osoite], [data-ryhma=oidc], section[aria-labelledby=palvelin], #paivitykset").count()
        check("vain Suora TV -osan sisältö", muut == 0, muut)
        check("Palvelimen asetukset valittuna sivupalkissa", a.locator(".sivupalkki a[data-osio=palvelinasetukset][aria-current=page]").count() == 1
              and a.locator(".sivupalkki a[data-osio=tila][aria-current=page]").count() == 0)
        shot(a, "tila-2b-palvelimen-asetukset")

        print("T3. Kanavalähteiden rivi kortin sisällä")
        # Testiympäristössä lähteet ovat pinon muuttujissa (lukittu näkymä); muokattava esimerkkirivi: velho_e2e V5.
        if a.locator("[data-lisaa-esimerkki]").count():
            a.locator("[data-lisaa-esimerkki]").click()
            expect(a.locator("[data-lahde=esimerkki]")).to_have_count(1)
        for leveys in (1440, 1100, 390):
            a.set_viewport_size({"width": leveys, "height": 900})
            a.wait_for_timeout(300)
            yli = yli_reunan(a)
            check(f"leveys {leveys}: ei mitään kortin yli", not yli, yli[:4])
        a.set_viewport_size({"width": 1100, "height": 900})
        a.locator("[data-ryhma=viritin]").screenshot(path=os.path.join(OUT, "tila-2-kanavalahteet.png"))

        print("T4. Muu osio")
        a.set_viewport_size({"width": 1440, "height": 900})
        a.locator(".sivupalkki a[data-osio=kirjastot]").click()
        a.wait_for_url("**/yllapito?osio=kirjastot")
        check("alivalikko kiinni", a.locator("[data-tila-kohdat]").count() == 0 and a.locator("[data-osat=palvelinasetukset]").count() == 0)

        print("T5. Puhelimessa")
        a.set_viewport_size({"width": 390, "height": 844})
        a.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=palvelut")
        expect(a.locator("[data-ryhma=palvelut]")).to_be_visible(timeout=10000)
        check("sivupalkki piilossa, osarivi näkyy", not a.locator(".sivupalkki").is_visible() and a.locator(".kohdat-rivi").is_visible())
        a.locator(".kohdat-rivi a", has_text="Ominaisuudet").click()
        a.wait_for_url("**/yllapito?osio=palvelinasetukset&kohta=ominaisuudet")
        expect(a.locator("[data-ryhma=ominaisuudet]")).to_be_visible(timeout=10000)
        check("Palvelimen asetukset: ei vaakavieritystä", not a.evaluate("document.documentElement.scrollWidth > window.innerWidth + 1"))
        a.goto(BASE + "/yllapito?osio=tila")
        a.locator(".kohdat-rivi a", has_text="Päivitykset").click()
        a.wait_for_url("**/yllapito?osio=tila&kohta=paivitykset")
        expect(a.locator("#paivitykset")).to_be_visible(timeout=10000)
        wide = a.evaluate("document.documentElement.scrollWidth > window.innerWidth + 1")
        check("ei vaakavieritystä", not wide)
        shot(a, "tila-3-puhelin")
        a.set_viewport_size({"width": 1440, "height": 900})

        print("T6. Haku ylläpidossa")
        a.goto(BASE + "/yllapito")
        kentta = a.locator(".sivupalkki [data-asetushaku]")
        expect(kentta).to_be_visible(timeout=10000)
        kentta.fill("api-avain")
        tulos = a.locator("[data-hakutulokset] a[data-osuma-kohta=palvelut]")
        expect(tulos).to_be_visible(timeout=5000)
        check("tulos kertoo osan", "Palvelimen asetukset › Lataus- ja toivepalvelut" in tulos.inner_text(), tulos.inner_text())
        shot(a, "tila-4-haku")
        tulos.click()
        a.wait_for_url("**/yllapito?osio=palvelinasetukset&kohta=palvelut")
        expect(a.locator(".hakukorostus")).to_have_count(1, timeout=5000)
        check("korostettu otsikko", "Lataus- ja toivepalvelut" in a.locator(".hakukorostus").inner_text())
        check("haku tyhjeni", kentta.input_value() == "")

        print("T7. Haku osion ollessa auki, omat asetukset")
        kentta.fill("näytönohjain")
        expect(a.locator("[data-hakutulokset] a[data-osuma-kohta=gpu]")).to_be_visible(timeout=5000)
        check("otsikkona Hakutulokset", a.locator(".sisalto h1").inner_text().strip() == "Hakutulokset")
        kentta.fill("")
        expect(a.locator("[data-ryhma=palvelut]")).to_be_visible(timeout=5000)
        a.goto(BASE + "/asetukset")
        a.locator("[data-asetushaku]:visible").first.fill("teema")
        expect(a.locator("[data-hakutulokset] li a").first).to_be_visible(timeout=5000)
        check("omien asetusten haku löytää teeman", "teema" in a.locator("[data-hakutulokset]").inner_text().lower())

        print("T8. Vanhat osoitteet")
        a.goto(BASE + "/asetukset?osio=liitannaiset")
        a.wait_for_url("**/yllapito?osio=tila&kohta=liitannaiset", timeout=10000)
        expect(a.locator("[data-liitannaiset]")).to_be_visible(timeout=10000)
        a.goto(BASE + "/asetukset?osio=palvelin")
        a.wait_for_url("**/yllapito?osio=tila&kohta=palvelin", timeout=10000)
        expect(a.locator("section[aria-labelledby=palvelin]")).to_be_visible(timeout=10000)
        check("vanha ?osio=palvelin → Mediamoottori", True)
        # 0.33.0: Tilasta siirtyneet osat ohjautuvat Palvelimen asetuksiin (kirjanmerkit, ohjeiden linkit).
        a.goto(BASE + "/yllapito?osio=tila&kohta=suoratv")
        a.wait_for_url("**/yllapito?osio=palvelinasetukset&kohta=suoratv", timeout=10000)
        expect(a.locator("[data-ryhma=viritin]")).to_be_visible(timeout=10000)
        a.goto(BASE + "/yllapito?osio=tila&kohta=osoite")
        a.wait_for_url("**/yllapito?osio=palvelinasetukset&kohta=osoite", timeout=10000)
        expect(a.locator("[data-ryhma=osoite]")).to_be_visible(timeout=10000)
        check("vanha Tila › Suora TV ja Tila › Osoite → Palvelimen asetukset", True)

        print("T9. Kappaleet, joita moottori ei pystynyt lukemaan")
        a.goto(BASE + "/yllapito?osio=tila&kohta=palvelin")
        expect(a.locator("section[aria-labelledby=palvelin] .libs")).to_be_visible(timeout=10000)
        check("ei ilmoitusta, kun kaikilla kappaleilla on kesto", a.locator("[data-lukemattomat]").count() == 0)
        kappale = hashlib.md5("al1:Ruoktu".encode()).hexdigest()  # testi-Jellyfinin tunniste (gid)
        request(JF, "POST", "/_test/patch", {"Content-Type": "application/json"}, {"id": kappale, "fields": {"RunTimeTicks": None}})
        a.reload()
        ilmoitus = a.locator("[data-lukemattomat]")
        expect(ilmoitus).to_be_visible(timeout=10000)
        check("Musiikki: 1 kappale, jota moottori ei lukenut", ilmoitus.get_attribute("data-lukemattomat") == "1"
              and "Musiikki" in ilmoitus.locator("xpath=..").inner_text() and "644" in ilmoitus.inner_text(), ilmoitus.locator("xpath=..").inner_text())
        shot(a, "tila_9_lukemattomat")
        request(JF, "POST", "/_test/patch", {"Content-Type": "application/json"}, {"id": kappale, "fields": {"RunTimeTicks": 12 * 10_000_000}})
        a.reload()
        expect(a.locator("section[aria-labelledby=palvelin] .libs")).to_be_visible(timeout=10000)
        a.wait_for_timeout(500)
        check("kesto palasi: ilmoitus poistui", a.locator("[data-lukemattomat]").count() == 0)

        vakavat = [e for e in errors if "favicon" not in e]
        check("ei konsolivirheitä", not vakavat, vakavat[:3])
        browser.close()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + ", ".join(FAILS))
        sys.exit(1)
    print("Tilan osat ja haku OK")


if __name__ == "__main__":
    main()
