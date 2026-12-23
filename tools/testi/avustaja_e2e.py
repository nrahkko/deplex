#!/usr/bin/env python3
"""Tekoälyavustaja ylläpidossa (0.42.0): sh tools/testi/kaynnista.sh && python3 tools/testi/avustaja_e2e.py

  A1. Sivu löytyy Palvelimen asetuksista; ohjetiedostojen linkit; kytkentä oletuksena pois
  A2. Kytkin päälle → osoite; tunnisteen luonti → arvo kerran ja esimerkkikomento; sivun lataus piilottaa arvon
  A3. Poisto ja sammutus
  A4. Puhelimella ei vaakavieritystä; englanniksi; ei JavaScript-virheitä
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

from kielimalli_e2e import ei_vaakavieritysta, enter_pin

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
SIVU = BASE + "/yllapito?osio=palvelinasetukset&kohta=avustaja"
FAILS = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def main():
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1280, "height": 900}, locale="fi-FI", extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=15000)
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))

        print("A1. Sivu ja ohjeet")
        page.goto(BASE + "/yllapito?osio=palvelinasetukset")
        expect(page.locator("a[href*='kohta=avustaja']").first).to_be_visible(timeout=10000)
        check("valikossa Tekoälyavustaja", "Tekoälyavustaja" in page.locator("a[href*='kohta=avustaja']").first.inner_text())
        page.goto(SIVU)
        osa = page.get_by_test_id("avustaja-admin")
        expect(osa).to_be_visible(timeout=10000)
        for f in ("deplex-assistant.md", "deplex-assistant.zip"):
            check(f"linkki {f}", (osa.locator(f"a[href$='/{f}']").get_attribute("href") or "").startswith("https://github.com/"))
        kytkin = osa.locator("[data-avustaja-kytkin]")
        expect(kytkin).to_be_visible()
        check("kytkentä oletuksena pois", not kytkin.is_checked() and osa.locator("[data-avustaja-luo]").count() == 0)

        print("A2. Tunniste")
        kytkin.check()
        expect(osa.locator("[data-avustaja-arvo=osoite]")).to_have_text(BASE + "/mcp")
        osa.locator("[data-avustaja-nimi]").fill("Oma työkalu")
        osa.locator("[data-avustaja-luo]").click()
        arvo = osa.locator("[data-avustaja-arvo=tunniste]")
        expect(arvo).to_be_visible()
        t = arvo.inner_text()
        check("arvo näkyy ja on esimerkissä", t.startswith("dplx_") and t in osa.locator("[data-avustaja-arvo=esimerkki]").inner_text(), t[:8])
        check("listassa", "Oma työkalu" in osa.locator("[data-avustaja-tunniste]").inner_text())
        page.screenshot(path=f"{OUT}/avustaja.png", full_page=True)
        page.reload()
        expect(osa.locator("[data-avustaja-tunniste]")).to_be_visible(timeout=10000)
        check("latauksen jälkeen arvo ei näy", t not in page.content())

        print("A4. Puhelin ja englanti")
        ph = browser.new_context(viewport={"width": 390, "height": 800}, locale="en-US", storage_state=ctx.storage_state(),
                                 extra_http_headers={"X-Real-Ip": "10.20.1.12"}).new_page()
        ph.on("pageerror", lambda e: errors.append(str(e)))
        ph.goto(SIVU)
        expect(ph.locator("[data-avustaja-tunniste]")).to_be_visible(timeout=10000)
        check("ei vaakavieritystä", ei_vaakavieritysta(ph))
        ph.screenshot(path=f"{OUT}/avustaja-puhelin.png", full_page=True)

        print("A3. Poisto ja sammutus")
        osa.locator("[data-avustaja-mitatoi]").click()
        expect(osa.locator("[data-avustaja-tunniste]")).to_have_count(0)
        kytkin.uncheck()
        expect(osa.locator("[data-avustaja-arvo=osoite]")).to_have_count(0)
        check("sammutettu", not kytkin.is_checked())
        check("ei JavaScript-virheitä", not errors, errors[:3])
        browser.close()
    print()
    if FAILS:
        print(f"{len(FAILS)} EPÄONNISTUI: {FAILS}")
        sys.exit(1)
    print("avustaja_e2e: kaikki läpi")


if __name__ == "__main__":
    main()
