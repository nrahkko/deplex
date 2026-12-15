#!/usr/bin/env python3
"""Kielimalli selaimessa (0.39.0): sh tools/testi/kaynnista.sh && python3 tools/testi/kielimalli_e2e.py

  L1. Ilman kielimallia: ei painiketta nimikkeen sivulla, ei vinkkejä haulla, ylläpito kertoo ettei ole käytössä
  L2. Ylläpito: oman verkon osoite → "Oma verkko", tallennus, kokeilu vastaa
  L3. Nimikkeen sivu: Kerro taustoista → vastaus ja huomautus; oma kysymys
  L4. Haku: Mitä katsoisin? → vinkit perusteluineen; puhelimella ilman vaakavieritystä
  L5. Asetukset → Yksityisyys: vinkit pois itseltä → osio katoaa haulta; takaisin
  L6. Pilvi: varoitus, tallennus vasta vahvistuksella; profiilin hyväksyntä ennen ensimmäistä viestiä; peruminen asetuksista
  L7. Poisto: painike katoaa, ylläpito kertoo ettei ole käytössä
  L8. Ei JavaScript-virheitä
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []
ADMIN = BASE + "/yllapito?osio=palvelinasetukset&kohta=tekoaly"


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def ei_vaakavieritysta(page):
    return not page.evaluate("document.documentElement.scrollWidth > window.innerWidth + 1")


def main():
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1280, "height": 900}, locale="fi-FI", extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=15000)
        errors.clear()
        item = page.evaluate("fetch('/api/search?q=revon').then(r => r.json()).then(j => j.items.find(i => i.name === 'Revontulten yö').id)")
        KOHDE = BASE + "/kohde/" + item

        print("L1. Ilman kielimallia")
        page.goto(KOHDE)
        expect(page.locator("h1")).to_be_visible(timeout=8000)
        page.wait_for_timeout(600)
        check("ei painiketta nimikkeen sivulla", page.locator("[data-tekoaly-lisatieto]").count() == 0)
        page.goto(BASE + "/haku")
        page.wait_for_timeout(800)
        check("ei vinkkejä haulla", page.locator("[data-tekoaly-vinkit]").count() == 0)
        page.goto(ADMIN)
        expect(page.locator("[data-testid=kielimalli-admin]")).to_be_visible(timeout=8000)
        expect(page.locator("[data-llm-tila=ei]")).to_be_visible(timeout=8000)
        check("ylläpito: ei käytössä", True)

        print("L2. Ylläpito: oma verkko")
        page.locator("[data-llm-url]").fill("http://127.0.0.1:9990")
        expect(page.locator("[data-llm-luokka=oma]")).to_be_visible()
        check("ei pilvivaroitusta", page.locator("[data-llm-pilvivaroitus]").count() == 0)
        page.locator("[data-llm-malli]").fill("testimalli")
        page.locator("[data-llm-tallenna]").click()
        expect(page.locator("[data-llm-ilmoitus]")).to_have_text("Tallennettu.", timeout=8000)
        page.locator("[data-llm-kokeile]").click()
        expect(page.locator("[data-llm-testi=ok]")).to_be_visible(timeout=8000)
        check("kokeilu: malli vastaa", "Malli vastaa" in page.locator("[data-llm-testi]").inner_text())
        page.screenshot(path=os.path.join(OUT, "L2-yllapito.png"), full_page=True)

        print("L3. Nimikkeen sivu")
        page.goto(KOHDE)
        expect(page.locator("[data-lisatieto-avaa]")).to_be_visible(timeout=8000)
        page.locator("[data-lisatieto-avaa]").click()
        expect(page.locator("[data-lisatieto-vastaus]")).to_be_visible(timeout=10000)
        check("vastaus", "Testivastaus: Revontulten yö" in page.locator("[data-lisatieto-vastaus]").inner_text())
        check("kerrotaan minne viestit menevät", "omassa verkossasi" in page.locator("[data-lisatieto-minne]").inner_text())
        page.locator("[data-lisatieto-kysymys]").fill("Missä tämä on kuvattu?")
        page.locator("[data-lisatieto-kysy]").click()
        page.wait_for_timeout(1200)
        check("oma kysymys", page.locator("[data-lisatieto-vastaus]").count() == 1)
        page.screenshot(path=os.path.join(OUT, "L3-lisatieto.png"), full_page=True)
        page.set_viewport_size({"width": 390, "height": 844})
        page.wait_for_timeout(400)
        check("nimikkeen sivu puhelimella ilman vaakavieritystä", ei_vaakavieritysta(page))
        page.screenshot(path=os.path.join(OUT, "L3-lisatieto-puhelin.png"), full_page=True)
        page.set_viewport_size({"width": 1280, "height": 900})

        print("L4. Vinkit")
        page.goto(BASE + "/haku")
        expect(page.locator("[data-tekoaly-vinkit]")).to_be_visible(timeout=8000)
        page.locator("[data-vinkit-toive]").fill("jotain jännittävää")
        page.locator("[data-vinkit-ehdota]").click()
        expect(page.locator("[data-vinkki]").first).to_be_visible(timeout=10000)
        check("kaksi vinkkiä", page.locator("[data-vinkki]").count() == 2, page.locator("[data-vinkki]").count())
        check("perustelut", "Testiperuste yksi" in page.locator("[data-tekoaly-vinkit]").inner_text())
        page.screenshot(path=os.path.join(OUT, "L4-vinkit.png"), full_page=True)
        page.set_viewport_size({"width": 390, "height": 844})
        page.wait_for_timeout(400)
        check("haku puhelimella ilman vaakavieritystä", ei_vaakavieritysta(page))
        page.screenshot(path=os.path.join(OUT, "L4-vinkit-puhelin.png"), full_page=True)
        page.set_viewport_size({"width": 1280, "height": 900})

        print("L5. Profiilin valinta")
        page.goto(BASE + "/asetukset?osio=yksityisyys")
        expect(page.locator("[data-kielimalli-vinkit]")).to_be_visible(timeout=8000)
        check("vinkit päällä", page.locator("[data-kielimalli-vinkit]").is_checked())
        page.locator("[data-kielimalli-vinkit]").uncheck()
        page.wait_for_timeout(800)
        page.goto(BASE + "/haku")
        page.wait_for_timeout(800)
        check("pois: ei vinkkejä", page.locator("[data-tekoaly-vinkit]").count() == 0)
        page.goto(BASE + "/asetukset?osio=yksityisyys")
        expect(page.locator("[data-kielimalli-vinkit]")).to_be_visible(timeout=8000)
        page.locator("[data-kielimalli-vinkit]").check()
        page.wait_for_timeout(800)
        page.goto(BASE + "/haku")
        expect(page.locator("[data-tekoaly-vinkit]")).to_be_visible(timeout=8000)
        check("päälle: vinkit palaavat", True)

        print("L6. Pilvi")
        page.goto(ADMIN)
        expect(page.locator("[data-llm-url]")).to_be_visible(timeout=8000)
        page.locator("[data-llm-url]").fill("https://api.example.com/v1")
        expect(page.locator("[data-llm-pilvivaroitus]")).to_be_visible()
        check("pilvivaroitus nimeää palvelun", "api.example.com" in page.locator("[data-llm-pilvivaroitus]").inner_text())
        check("tallennus estetty ilman vahvistusta", page.locator("[data-llm-tallenna]").is_disabled())
        page.locator("[data-llm-vahvista]").check()
        page.locator("[data-llm-tallenna]").click()
        expect(page.locator("[data-llm-ilmoitus]")).to_have_text("Tallennettu.", timeout=8000)
        page.screenshot(path=os.path.join(OUT, "L6-pilvi-yllapito.png"), full_page=True)
        page.goto(KOHDE)
        expect(page.locator("[data-lisatieto-avaa]")).to_be_visible(timeout=8000)
        page.locator("[data-lisatieto-avaa]").click()
        expect(page.locator("[data-pilvi-suostumus]")).to_be_visible(timeout=5000)
        check("hyväksyntä nimeää palvelun", "api.example.com" in page.locator("[data-pilvi-suostumus]").inner_text())
        page.screenshot(path=os.path.join(OUT, "L6-pilvi-hyvaksynta.png"), full_page=True)
        page.locator("[data-pilvi-hyvaksy]").click()
        expect(page.locator("[data-lisatieto-minne]")).to_be_visible(timeout=5000)
        check("hyväksynnän jälkeen kerrotaan palvelu", "api.example.com" in page.locator("[data-lisatieto-minne]").inner_text())
        page.goto(BASE + "/asetukset?osio=yksityisyys")
        expect(page.locator("[data-kielimalli-peru]")).to_be_visible(timeout=8000)
        page.locator("[data-kielimalli-peru]").click()
        page.wait_for_timeout(800)
        check("peruminen asetuksista", page.locator("[data-kielimalli-peru]").count() == 0)
        page.goto(BASE + "/haku")
        expect(page.locator("[data-tekoaly-vinkit]")).to_be_visible(timeout=8000)
        page.locator("[data-vinkit-ehdota]").click()
        expect(page.locator("[data-pilvi-suostumus]")).to_be_visible(timeout=5000)
        check("vinkit: hyväksyntä kysytään taas", True)

        print("L7. Poisto")
        page.goto(ADMIN)
        expect(page.locator("[data-llm-poista]")).to_be_visible(timeout=8000)
        page.locator("[data-llm-poista]").click()
        expect(page.locator("[data-llm-tila=ei]")).to_be_visible(timeout=8000)
        page.goto(KOHDE)
        expect(page.locator("h1")).to_be_visible(timeout=8000)
        page.wait_for_timeout(600)
        check("painike poistunut", page.locator("[data-tekoaly-lisatieto]").count() == 0)

        print("L8. Konsoli")
        check("ei JavaScript-virheitä", not errors, errors)
        browser.close()
    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: " + ", ".join(FAILS))
        sys.exit(1)
    print("KAIKKI OK")


if __name__ == "__main__":
    main()
