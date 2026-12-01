#!/usr/bin/env python3
"""Pelirivit selaimessa (beta.44, päätös 7.11.2026, pelivirta) testi-RomM:ää vasten.

Ajetaan puhtaaseen tietokantaan. Käy läpi:
  P1. Etusivu: rivit "Uusimmat pelit" ja "Suosikkipelit" kirjastorivien jälkeen; pelikortti avaa pelin RomM:ssä
      uuteen välilehteen; kansikuva latautuu ytimen kautta; "Näytä kaikki" vie RomM:ään uuteen välilehteen
  P2. Asetukset → Etusivu: pelirivit listassa; Suosikkipelit poistetaan ja lisätään takaisin Pelit-valinnalla;
      sama pelirivi toista kertaa estetään; ohje näkyy; tallennus onnistuu
  P3. Profiilimuokkain: aikuiselle ei pelivalintaa; uudelle lapselle valinta "Ikärajan mukaan" oletuksena;
      "Ei pelejä" tallentuu, ja lapsen etusivulla ei ole pelirivejä
  P4. Puhelinnäkymä: pelirivi ei aiheuta vaakavieritystä; ei JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
ROMM = "http://127.0.0.1:9950"


def rivit(page):
    return page.evaluate("""() => [...document.querySelectorAll('main section.row header h2, main section.services h2')].map(h => h.textContent.trim())""")


def asetusrivit(page):
    return page.evaluate("""() => [...document.querySelectorAll('[data-etusivu-asetukset] .rows li .lbl')].map(e => {
        const c = e.cloneNode(true); c.querySelectorAll('.hidden-badge').forEach(b => b.remove()); return c.textContent.trim(); })""")


def pelirivi(page, nimi):
    return page.locator("main section.row", has=page.locator("header h2", has_text=nimi))


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-pelit-e2e", "Pelit Selain", ["role-admin"])

        print("P1. Etusivu")
        page.goto(BASE + "/")
        uus = pelirivi(page, "Uusimmat pelit")
        expect(uus.locator("[data-peli]").first).to_be_visible(timeout=10000)
        r = rivit(page)
        check("pelirivit kirjastorivien jälkeen", r[-2:] == ["Uusimmat pelit", "Suosikkipelit"] and r.index("Elokuvat") < r.index("Uusimmat pelit"), r)
        kortit = uus.locator("[data-peli]")
        check("uusimmat: 9 peliä", kortit.count() == 9, kortit.count())
        eka = kortit.first
        check("kortti avaa RomM:n uuteen välilehteen", eka.get_attribute("href") == ROMM + "/rom/109" and eka.get_attribute("target") == "_blank"
              and "noopener" in (eka.get_attribute("rel") or ""), (eka.get_attribute("href"), eka.get_attribute("target")))
        expect(eka.locator(".name")).to_have_text("Kirby's Adventure")
        page.wait_for_function("""() => { const i = document.querySelector('[data-peli="109"] img'); return i && i.complete && i.naturalWidth > 0; }""", timeout=8000)
        src = eka.locator("img").get_attribute("src") or ""
        check("kansikuva ytimen kautta", src.startswith("/pelikuva/109"), src)
        kaikki = uus.locator("a.all")
        check("Näytä kaikki → RomM uuteen välilehteen", kaikki.get_attribute("href") == ROMM and kaikki.get_attribute("target") == "_blank", kaikki.get_attribute("href"))
        suos = pelirivi(page, "Suosikkipelit").locator("[data-peli] .name").all_inner_texts()
        check("suosikkipelit", suos == ["Doom", "Lemmings", "Super Mario Bros.", "Tetris"], suos)
        uus.scroll_into_view_if_needed()
        shot(page, "pelit_etusivu")

        print("P2. Asetukset → Etusivu")
        page.goto(BASE + "/etusivu")  # beta.59: etusivun rivit omalla sivullaan
        expect(page.locator("[data-etusivu-asetukset] .rows li").first).to_be_visible(timeout=10000)
        a = asetusrivit(page)
        check("pelirivit asetuslistassa", a[-2:] == ["Uusimmat pelit", "Suosikkipelit"], a)
        page.locator("[data-etusivu-asetukset] .rows li").nth(len(a) - 1).get_by_role("button", name="Poista rivi").click()
        page.locator("[data-laji='games']").click()
        expect(page.get_by_text("Pelit avautuvat Pelit-palvelussa uudessa välilehdessä.", exact=False)).to_be_visible()
        page.locator("[data-pelilista='latest']").click()
        expect(page.locator("[data-lisaa]")).to_be_disabled()
        check("sama pelirivi toista kertaa estetään", page.get_by_text("Tämä rivi on jo listalla.").is_visible())
        page.locator("[data-pelilista='favorites']").click()
        page.locator("[data-lisaa]").click()
        a = asetusrivit(page)
        check("Suosikkipelit lisätty takaisin", a[-1] == "Suosikkipelit", a)
        shot(page, "pelit_asetukset")
        page.locator("[data-tallenna]").click()
        expect(page.get_by_text("Etusivu tallennettu.")).to_be_visible()

        print("P3. Profiilimuokkain")
        page.goto(BASE + "/asetukset?osio=profiilit")
        page.get_by_role("button", name="Lisää profiili").click()
        dialog = page.locator("dialog[open]")
        expect(dialog).to_be_visible()
        check("aikuiselle ei pelivalintaa", dialog.locator("[data-pelitila]").count() == 0)
        dialog.locator("input.input").fill("Biret")
        dialog.get_by_text("Lapsi", exact=True).click()
        tila = dialog.locator("[data-pelitila]")
        expect(tila).to_be_visible()
        check("lapselle oletuksena ikärajan mukaan", tila.get_by_label("Ikärajan mukaan").is_checked())
        check("ohje mainitsee ESRB/PEGI", "PEGI" in tila.locator(".hint").inner_text())
        dialog.locator(".libs label", has_text="Elokuvat").locator("input").check()
        tila.get_by_label("Ei pelejä").check()
        shot(page, "pelit_lapsiprofiili")
        dialog.get_by_role("button", name="Tallenna").click()
        expect(page.locator("dialog[open]")).to_have_count(0, timeout=8000)
        profiilit = page.evaluate("""async () => (await (await fetch('/api/profiles')).json()).profiles""")
        biret = next((x for x in profiilit if x["name"] == "Biret"), None)
        check("lapsen pelitila tallentui: no", biret is not None and biret.get("games") == "no", biret)

        page.locator("header .who").click()
        page.get_by_role("menuitem", name="Vaihda profiilia").click()
        expect(page.get_by_text("Valitse profiili")).to_be_visible()
        page.locator(".picker li button", has_text="Biret").click()
        expect(page.locator("main section.row").first).to_be_visible(timeout=10000)
        page.wait_for_timeout(800)
        r = rivit(page)
        check("lapsi (Ei pelejä): ei pelirivejä", "Uusimmat pelit" not in r and "Suosikkipelit" not in r and page.locator("[data-peli]").count() == 0, r)
        ctx.close()

        print("P4. Puhelinnäkymä")
        ctx, page, errors2 = kirjaudu(browser, "testi-sub-pelit-mobiili", "Pelit Puhelin", ["role-admin"], viewport=(390, 844))
        page.goto(BASE + "/")
        expect(pelirivi(page, "Uusimmat pelit").locator("[data-peli]").first).to_be_visible(timeout=10000)
        leveys = page.evaluate("() => document.documentElement.scrollWidth - window.innerWidth")
        check("ei vaakavieritystä", leveys <= 1, leveys)
        pelirivi(page, "Uusimmat pelit").scroll_into_view_if_needed()
        shot(page, "pelit_puhelin")
        kaikki_virheet = [e for e in errors + errors2 if "favicon" not in e and "401 (Unauthorized)" not in e]
        check("ei JS-virheitä", not kaikki_virheet, kaikki_virheet[:3])
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Pelirivit selaimessa toimivat.")


if __name__ == "__main__":
    main()
