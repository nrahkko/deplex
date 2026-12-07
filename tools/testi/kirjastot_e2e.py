#!/usr/bin/env python3
"""0.9.0: Ylläpito → Kirjastot ja yksityinen näkymä selaimessa (Playwright + Chromium, paikallinen testipino).

  K1. Kirjastot-osio: ympäristön kirjastot lukittuina, lisäysnappi
  K2. Uusi kotivideokirjasto kansiovalitsimella (/media → koti), näkyy listassa "vain valituille"
  K3. Jako: Kotivideot kaikille ("Kuka näkee" -ruutu)
  K4. Yksityinen kirjasto: valinta, PIN-koodin asetus lomakkeelta, tallennus
  K5. Profiilivalikko → Yksityiset kirjastot: yksityinen näkymä (merkki, valikossa vain yksityinen kirjasto)
  K6. Lukitse: takaisin tavalliseen näkymään; avaus uudelleen PIN-koodilla
  K7. ei JavaScript-virheitä
Ajo: python3 tools/testi/kirjastot_e2e.py [kuvakansio] (tyhjä tietokanta, pino käynnissä).
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl  # noqa: E402

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def nav_nimet(page):
    """Yläpalkista avautuvat kirjastot (0.20.0: ryhmien alla; yhden kirjaston ryhmä on suora linkki)."""
    return [a.get_attribute("data-kirjasto") for a in page.locator("header nav a[data-kirjasto]").all()]


def main():
    jf_ctl("/_test/media-dirs", {"/media": ["aikuiset", "elokuvat", "koti", "musiikki", "sarjat"]})
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI")
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("dialog", lambda d: d.accept())

        page.goto(BASE + "/auth/login")
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        errors.clear()

        print("K1. Kirjastot-osio")
        page.goto(BASE + "/yllapito?osio=kirjastot")
        expect(page.locator("[data-kirjastot]")).to_be_visible(timeout=8000)
        expect(page.locator("li[data-kirjasto=Elokuvat]")).to_be_visible()
        check("ympäristön kirjasto lukittu (ei poistonappia)", page.locator("li[data-kirjasto=Elokuvat] [data-poista-kirjasto]").count() == 0)
        page.screenshot(path=f"{OUT}/kirjastot_1_lista.png", full_page=True)

        print("K2. Uusi kotivideokirjasto")
        page.click("[data-lisaa-kirjasto]")
        page.fill("[data-kirjasto-nimi]", "Kotivideot")
        page.select_option("[data-kirjasto-tyyppi]", "homevideos")
        check("kotivideoiden selitys näkyy", page.get_by_text("mitään ei haeta internetistä").is_visible())
        page.click("[data-lisaa-kansio]")
        page.click("[data-juuri='/media']")
        page.locator("[data-alikansio='/media/koti'] [data-valitse-kansio]").click()
        expect(page.locator("[data-kirjasto-kansio='/media/koti']")).to_be_visible()
        page.screenshot(path=f"{OUT}/kirjastot_2_uusi.png", full_page=True)
        page.click("[data-tallenna-kirjasto]")
        rivi = page.locator("li[data-kirjasto=Kotivideot]")
        expect(rivi).to_be_visible(timeout=8000)
        check("uusi kirjasto vain valituille", "Vain valituille" in rivi.inner_text(), rivi.inner_text())

        print("K3. Jako kaikille")
        rivi.locator("[data-muokkaa-kirjasto]").click()
        page.check("[data-kaikille]")
        page.click("[data-tallenna-kirjasto]")
        expect(page.locator("li[data-kirjasto=Kotivideot]")).to_contain_text("Jaettu kaikille", timeout=8000)
        check("jaettu kaikille", True)

        print("K4. Yksityinen kirjasto")
        page.click("[data-lisaa-kirjasto]")
        page.fill("[data-kirjasto-nimi]", "Aikuisille")
        page.click("[data-lisaa-kansio]")
        page.click("[data-juuri='/media']")
        page.locator("[data-alikansio='/media/aikuiset'] [data-valitse-kansio]").click()
        page.check("[data-yksityinen-kirjasto]")
        expect(page.locator("[data-yksityinen-pin-puuttuu]")).to_be_visible()
        page.locator("[data-yksityinen-pin-puuttuu] button").click()
        enter_pin(page, "8642")
        page.wait_for_timeout(300)
        enter_pin(page, "8642")
        expect(page.get_by_text("Yksityinen PIN on asetettu")).to_be_visible(timeout=5000)
        page.screenshot(path=f"{OUT}/kirjastot_3_yksityinen.png", full_page=True)
        page.click("[data-tallenna-kirjasto]")
        expect(page.locator("li[data-kirjasto=Aikuisille]")).to_contain_text("Yksityinen", timeout=8000)
        check("yksityinen kirjasto tallennettu", True)

        print("K5. Yksityinen näkymä")
        page.goto(BASE + "/")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        check("tavallisessa valikossa ei yksityistä", "Aikuisille" not in nav_nimet(page), nav_nimet(page))
        page.click("button.who")
        page.click("[data-valikko-yksityinen]")
        page.wait_for_load_state("networkidle")
        expect(page.locator("[data-yksityinen-tila]")).to_be_visible(timeout=10000)
        page.wait_for_timeout(800)
        nimet = nav_nimet(page)
        check("yksityisessä näkymässä vain yksityinen kirjasto", "Aikuisille" in nimet and "Elokuvat" not in nimet, nimet)
        page.screenshot(path=f"{OUT}/kirjastot_4_yksityinen_nakyma.png")

        print("K6. Lukitse ja avaa")
        page.click("[data-yksityinen-lukitse]")
        page.wait_for_load_state("networkidle")
        expect(page.locator("[data-yksityinen-tila]")).to_have_count(0, timeout=10000)
        page.wait_for_timeout(800)
        check("lukittu: tavallinen näkymä", "Elokuvat" in nav_nimet(page) and "Aikuisille" not in nav_nimet(page), nav_nimet(page))
        page.click("button.who")
        page.click("[data-valikko-yksityinen]")
        expect(page.locator("[data-yksityinen-pin=avaa]")).to_be_visible(timeout=5000)
        enter_pin(page, "8642")
        expect(page.locator("[data-yksityinen-tila]")).to_be_visible(timeout=10000)
        check("PIN avasi yksityisen näkymän", True)
        page.click("button.who")
        page.click("[data-valikko-yksityinen-pois]")
        expect(page.locator("[data-yksityinen-tila]")).to_have_count(0, timeout=10000)

        print("K7. Virheet")
        check("ei JavaScript-virheitä", not errors, errors)
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kirjastojen selaintestit läpi.")


if __name__ == "__main__":
    main()
