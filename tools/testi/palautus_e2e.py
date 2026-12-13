#!/usr/bin/env python3
"""Salasanan palautus selaimessa (Deplex 0.33.0). Ajetaan asennusvelhon (velho_e2e.py) jälkeen samaan kantaan:
ylläpitäjä "aino" on olemassa ja pääprofiilin PIN on asetettu.

  P1. Asetukset → Perhe: ylläpitäjä luo tilille palautuslinkin; linkki ja ohje näkyvät rivin alla
  P2. Linkki avautuu ilman kirjautumista: uusi salasana kahteen kertaan, eri salasanat hylätään
  P3. Uusi salasana kelpaa kirjautumiseen, vanha ei; käytetty linkki näyttää ilmoituksen
  P4. Sivu mahtuu puhelimen leveyteen eikä tuota JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import re
import sys

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []
VANHA = "velhosalasana-123"
UUSI = "palautettu-salasana-456"


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"), flush=True)
    if not cond:
        FAILS.append(name)


def kirjaudu(page, salasana):
    page.goto(BASE + "/login")
    page.locator("input[autocomplete=username]").fill("aino")
    page.locator("input[autocomplete=current-password]").fill(salasana)
    page.locator("button.cta[type=submit]").click()


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        errors = []
        ctx = browser.new_context(locale="fi-FI", viewport={"width": 1280, "height": 900})
        page = ctx.new_page()
        page.on("pageerror", lambda e: errors.append(str(e)))

        print("P1. Ylläpitäjä luo palautuslinkin")
        kirjaudu(page, VANHA)
        page.get_by_role("button", name=re.compile("^Aino")).click(timeout=15000)
        expect(page.get_by_role("button", name="Numero 2")).to_be_visible(timeout=15000)
        for d in "2468":
            page.get_by_role("button", name=f"Numero {d}").click()
        page.get_by_role("button", name="Vahvista").click()
        expect(page.get_by_role("heading", name="Valitse profiili")).to_have_count(0, timeout=10000)
        page.goto(BASE + "/asetukset?osio=perhe&kohta=kutsut")
        nappi = page.locator("[data-palautuslinkki=aino]")
        expect(nappi).to_be_visible(timeout=10000)
        check("painike näkyy paikallisella tilillä", nappi.inner_text().strip() == "Salasanan palautuslinkki", nappi.inner_text())
        nappi.click()
        paneeli = page.locator("[data-palautuspaneeli]")
        expect(paneeli).to_be_visible(timeout=10000)
        url = paneeli.locator("code").inner_text().strip()
        teksti = paneeli.inner_text()
        check("linkki näkyy", re.match(r"^http://localhost:8080/palauta/[A-Za-z0-9_-]{40,}$", url) is not None, url[:60])
        check("ohje kertoo voimassaolon ja kaksivaiheisen poistumisen", "24" in teksti and "kaksivaihei" in teksti.lower(), teksti[:300])
        yli = page.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth")
        check("ei vaakavieritystä", yli <= 0, yli)
        page.screenshot(path=os.path.join(OUT, "palautus_1_linkki.png"), full_page=True)

        print("P2. Linkki ilman kirjautumista")
        vieras = browser.new_context(locale="fi-FI", viewport={"width": 390, "height": 800})
        v = vieras.new_page()
        v.on("pageerror", lambda e: errors.append(str(e)))
        v.goto(url)
        kentat = v.locator("input[autocomplete=new-password]")
        expect(kentat.first).to_be_visible(timeout=10000)
        check("sivulla tilin nimi", "Aino" in v.locator(".lead").first.inner_text(), v.locator(".lead").first.inner_text())
        check("kaksi salasanakenttää", kentat.count() == 2, kentat.count())
        yli = v.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth")
        check("mahtuu puhelimen leveyteen", yli <= 0, yli)
        v.screenshot(path=os.path.join(OUT, "palautus_2_lomake.png"), full_page=True)
        kentat.nth(0).fill(UUSI)
        kentat.nth(1).fill(UUSI + "x")
        v.locator("button.cta[type=submit]").click()
        expect(v.locator(".err")).to_be_visible(timeout=5000)
        check("eri salasanat hylätään", v.locator("[data-palautus-valmis]").count() == 0)
        kentat.nth(1).fill(UUSI)
        v.locator("button.cta[type=submit]").click()
        expect(v.locator("[data-palautus-valmis]")).to_be_visible(timeout=10000)
        check("valmis-ilmoitus ja linkki kirjautumiseen", v.locator("a.cta[href='/login']").count() == 1)
        v.screenshot(path=os.path.join(OUT, "palautus_3_valmis.png"), full_page=True)

        print("P3. Kirjautuminen ja käytetty linkki")
        kirjaudu(v, VANHA)
        expect(v.locator("[role=alert], .err").first).to_be_visible(timeout=10000)
        check("vanha salasana ei kelpaa", "/login" in v.url, v.url)
        kirjaudu(v, UUSI)
        expect(v.get_by_role("button", name=re.compile("^Aino"))).to_be_visible(timeout=15000)
        check("uusi salasana kelpaa", True)
        page.goto(BASE + "/asetukset?osio=perhe&kohta=kutsut")
        page.wait_for_timeout(1500)
        check("ylläpitäjän vanha istunto päättyi", "/login" in page.url or page.locator("input[autocomplete=current-password]").count() == 1, page.url)
        kolmas = browser.new_context(locale="fi-FI", viewport={"width": 390, "height": 800})
        k = kolmas.new_page()
        k.on("pageerror", lambda e: errors.append(str(e)))
        k.goto(url)
        expect(k.locator("[data-palautus-vanha]")).to_be_visible(timeout=10000)
        check("käytetty linkki näyttää ilmoituksen", k.locator("input[type=password]").count() == 0)
        k.screenshot(path=os.path.join(OUT, "palautus_4_kaytetty.png"), full_page=True)
        k.goto(BASE + "/palauta/ei-ole-linkki")
        expect(k.locator("[data-palautus-vanha]")).to_be_visible(timeout=10000)
        check("virheellinen linkki näyttää saman ilmoituksen", True)

        print("P4. Virheet")
        check("ei JS-virheitä", not errors, errors)
        browser.close()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Salasanan palautus toimii.")


if __name__ == "__main__":
    main()
