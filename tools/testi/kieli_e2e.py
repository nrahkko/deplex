#!/usr/bin/env python3
"""Kielivalinta selaimessa (beta.29, päätös 1.11.2026: kielivalikko, laitekohtainen).

  K1. oletus suomi (selaimen kieli fi-FI); valikossa 7 kieltä (beta.32: pohjoissaame tarkistuksen jälkeen)
  K2. kirjautumissivulla kielen vaihto → sivu latautuu uudelleen ruotsiksi, <html lang="sv">,
      valinta tallessa (localStorage media-kieli)
  K3. profiilivalinta ja PIN-koodin asetus ruotsiksi, kielivalikko profiilivalinnassa
  K4. Asetukset → Språk: jokainen kieli vuorollaan; otsikot oikein, ei "undefined"- tai
      "[object"-tekstejä etusivulla, asetuksissa eikä suorassa TV:ssä
  K5. pohjoissaame valikosta: tarkistetut tekstit (Ásahusat, Ruoktu) ja 0.32.0:n luonnokset (osio Bearaš, ylläpidon
      Meattáhusdieđáhusat) saameksi; paluu suomeen → saame pysyy valikossa
  K6. ei JavaScript-virheitä
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import ohita_velho  # noqa: E402

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []

ODOTETUT = {
    # koodi: (asetusten otsikko, profiilivalinnan otsikko)
    "fi": ("Asetukset", "Valitse profiili"),
    "en": ("Settings", "Choose a profile"),
    "sv": ("Inställningar", "Välj profil"),
    "nb": ("Innstillinger", "Velg profil"),
    "de": ("Einstellungen", "Profil wählen"),
    "zh": ("设置", "选择用户"),
}


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def options(page):
    return page.locator("[data-testid=kielivalinta] option").evaluate_all("els => els.map(e => e.value)")


def choose(page, code):
    with page.expect_navigation():
        page.locator("[data-testid=kielivalinta]").first.select_option(code)
    page.wait_for_load_state("networkidle")


def no_raw(page, where):
    txt = page.locator("body").inner_text()
    bad = [w for w in ("undefined", "[object", "NaN") if w in txt]
    check(f"{where}: ei raakoja arvoja", not bad, bad)


def main():
    ohita_velho()  # J6: kielivalinta kirjautumissivulla, ei asennusvelhossa
    console_errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and console_errors.append(m.text))
        page.on("pageerror", lambda e: console_errors.append(str(e)))

        print("K1. Oletus")
        page.goto(BASE + "/")
        expect(page.get_by_role("button", name="Kirjaudu sisään")).to_be_visible(timeout=10000)
        check("<html lang=fi>", page.evaluate("document.documentElement.lang") == "fi")
        opts = options(page)
        check("valikossa 7 kieltä, saame kolmantena", opts == ["fi", "en", "se", "sv", "nb", "de", "zh"], opts)
        page.screenshot(path=os.path.join(OUT, "K1-kirjautuminen-fi.png"))

        print("K2. Kielen vaihto ennen kirjautumista")
        choose(page, "sv")
        expect(page.get_by_role("button", name="Logga in")).to_be_visible(timeout=10000)
        check("<html lang=sv>", page.evaluate("document.documentElement.lang") == "sv")
        check("valinta tallessa", page.evaluate("localStorage.getItem('media-kieli')") == "sv")
        page.screenshot(path=os.path.join(OUT, "K2-kirjautuminen-sv.png"))

        print("K3. Profiilivalinta ja PIN ruotsiksi")
        console_errors.clear()  # ennen kirjautumista /api/me → 401 on odotettu
        page.get_by_role("button", name="Logga in").click()
        expect(page.get_by_text("Välj en PIN-kod för huvudprofilen")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Ange samma PIN-kod igen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        check("etusivu ruotsiksi (Hem)", page.get_by_text("Hem", exact=True).count() >= 1)
        no_raw(page, "etusivu sv")
        page.locator("header button.who").click()
        page.get_by_role("menuitem", name="Byt profil").click()
        expect(page.get_by_role("heading", name="Välj profil")).to_be_visible(timeout=8000)
        check("kielivalikko profiilivalinnassa", page.locator("main.picker [data-testid=kielivalinta]").count() == 1)
        page.screenshot(path=os.path.join(OUT, "K3-profiilivalinta-sv.png"))
        page.locator("main.picker li button").first.click()
        expect(page.get_by_text("Ange PIN-kod")).to_be_visible(timeout=8000)
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)

        print("K4. Kaikki kielet Asetuksista")
        for code, (settings_title, picker_title) in ODOTETUT.items():
            page.goto(BASE + "/asetukset?osio=laite")  # beta.59: kieli Tämä laite -osiossa
            page.wait_for_load_state("networkidle")
            if page.evaluate("document.documentElement.lang") != code:
                choose(page, code)
            page.goto(BASE + "/asetukset")
            expect(page.get_by_role("heading", name=settings_title, exact=True)).to_be_visible(timeout=8000)
            check(f"{code}: Asetukset-otsikko {settings_title}", True)
            check(f"{code}: <html lang>", page.evaluate("document.documentElement.lang") == code)
            no_raw(page, f"asetukset {code}")
            page.screenshot(path=os.path.join(OUT, f"K4-asetukset-{code}.png"), full_page=True)
            page.goto(BASE + "/")
            expect(page.locator("section.hero")).to_be_visible(timeout=10000)
            no_raw(page, f"etusivu {code}")
            page.goto(BASE + "/tv")
            page.wait_for_load_state("networkidle")
            page.wait_for_timeout(600)
            no_raw(page, f"suora TV {code}")
            page.screenshot(path=os.path.join(OUT, f"K4-tv-{code}.png"))

        print("K5. Pohjoissaame")
        page.goto(BASE + "/asetukset?osio=laite")
        page.wait_for_load_state("networkidle")
        choose(page, "se")
        check("valikossa Davvisámegiella", "se" in options(page), options(page))
        page.goto(BASE + "/asetukset")
        expect(page.get_by_role("heading", name="Ásahusat", exact=True)).to_be_visible(timeout=8000)
        check("<html lang=se>", page.evaluate("document.documentElement.lang") == "se")
        check("valinta tallessa", page.evaluate("localStorage.getItem('media-kieli')") == "se")
        osa = page.locator(".sivupalkki a[data-osio=perhe]").inner_text().strip()
        check("luonnosteksti saameksi (osio Perhe = Bearaš)", osa == "Bearaš", osa)
        page.goto(BASE + "/yllapito?osio=tehtavat")  # beta.59: ylläpito omalla sivullaan
        expect(page.get_by_role("heading", name="Meattáhusdieđáhusat")).to_be_visible(timeout=8000)
        check("ylläpito saameksi (Meattáhusdieđáhusat)", True)
        no_raw(page, "asetukset se")
        page.screenshot(path=os.path.join(OUT, "K5-asetukset-se.png"), full_page=True)
        page.goto(BASE + "/")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        check("etusivu saameksi (Ruoktu)", page.get_by_text("Ruoktu", exact=True).count() >= 1)
        no_raw(page, "etusivu se")
        page.goto(BASE + "/asetukset?osio=laite")
        page.wait_for_load_state("networkidle")
        choose(page, "fi")
        check("suomeen palattua saame yhä valikossa", "se" in options(page), options(page))
        page.goto(BASE + "/asetukset")
        expect(page.get_by_role("heading", name="Asetukset", exact=True)).to_be_visible(timeout=8000)

        print("K6. Konsoli")
        check("ei JavaScript-virheitä", not console_errors, console_errors)
        browser.close()

    print(f"\n{'KAIKKI OK' if not FAILS else f'VIRHEITÄ {len(FAILS)}: ' + ', '.join(FAILS)}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
