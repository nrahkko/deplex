#!/usr/bin/env python3
"""Tallenteiden tunnistus selaimessa (beta.61).

  E1. Tallenteet-lista: siistitty nimi, juliste ja vuosi tunnistetulla; Tiedot-linkki kohdesivulle
  E2. Kohdesivu: elokuvan tiedot, merkintä "TV-tallenne" ja oppaan nimi
  E3. Korjaus: "Väärä tunnistus? Vaihda" → haku → Valitse; sivu päivittyy
  E4. Tunnistamaton: "Tunnista elokuva tai sarja" → valinta; "Ei mikään näistä" palauttaa oppaan tiedot
  E5. Puhelimen leveys: ikkuna mahtuu; ei konsolivirheitä
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def main():
    tg = jf_ctl("/_test/livetv/recording", {"name": "Elokuva: Top Gun: Maverick (12)"})["Id"]
    beck = jf_ctl("/_test/livetv/recording", {"name": "Elokuva: Beck: Kartelli (11) (16)", "channel": "tv2"})["Id"]
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])

        print("E1. Tallenteet-lista")
        a.goto(BASE + "/tv?nakyma=tallenteet")
        expect(a.locator("ul.recs li")).to_have_count(2, timeout=10000)
        # Tunnistus tehdään taustalla ensimmäisen listauksen jälkeen: ladataan uudelleen, kunnes juliste näkyy.
        for _ in range(20):
            if a.locator("[data-tallenne-juliste]").count():
                break
            a.wait_for_timeout(500)
            a.reload()
            expect(a.locator("ul.recs li")).to_have_count(2, timeout=10000)
        txt = a.locator("ul.recs").inner_text()
        check("siistityt nimet, vuosi tunnistetulla", "Top Gun: Maverick (2022)" in txt and "Beck: Kartelli" in txt and "Elokuva:" not in txt, txt)
        check("juliste vain tunnistetulla", a.locator("[data-tallenne-juliste]").count() == 1)
        try:
            a.wait_for_function("() => { const i = document.querySelector('[data-tallenne-juliste]'); return i && i.complete && i.naturalWidth > 0; }", timeout=8000)
            ok = True
        except Exception:  # noqa: BLE001
            ok = False
        check("juliste latautuu", ok)
        shot(a, "beta61_tallenteet")
        a.locator(f"a[data-tallenne-tiedot][href='/kohde/{tg}']").click()

        print("E2. Kohdesivu")
        expect(a.locator("h1#otsikko")).to_have_text("Top Gun: Maverick", timeout=10000)
        sivu = a.locator("main").inner_text()
        check("elokuvan tiedot", "2022" in sivu and "Toiminta" in sivu and "Maverick kouluttaa" in sivu and "Tom Cruise" in sivu and "Joseph Kosinski" in sivu, sivu[:400])
        m = a.locator("[data-tallenne]")
        check("merkintä ja oppaan nimi", m.get_attribute("data-tallenne") == "auto" and "TV-tallenne" in m.inner_text()
              and "Oppaassa: Elokuva: Top Gun: Maverick (12)" in m.inner_text(), m.inner_text())
        shot(a, "beta61_kohdesivu")

        print("E3. Väärä tunnistus? Vaihda")
        nappi = a.locator("[data-tunnistus-avaa]")
        check("painikkeen teksti", nappi.inner_text().strip() == "Väärä tunnistus? Vaihda", nappi.inner_text())
        nappi.click()
        d = a.locator("[data-tallenne-tunnistus]")
        # 1.12.0: myös sarja (Top Gun: Maverick -sarja), merkitty lajilla.
        expect(d.locator("[data-tunnistus-tulos]")).to_have_count(3, timeout=8000)
        check("sarja merkitty sarjaksi", d.locator("[data-tunnistus-tyyppi='series']").count() == 1 and "sarja" in d.locator("[data-tunnistus-tyyppi='series']").inner_text(),
              d.locator("[data-tunnistus-tyyppi='series']").all_inner_texts())
        check("haku esitäytetty tallenteen nimellä", d.locator("[data-tunnistus-haku]").input_value() == "Top Gun: Maverick")
        check("nykyinen merkitty, toinen valittavissa", "Nykyinen" in d.locator("[data-tunnistus-tulos='613001']").inner_text()
              and d.locator("[data-tunnistus-tulos='613002'] [data-tunnistus-valitse]").count() == 1)
        shot(a, "beta61_korjaus")
        d.locator("[data-tunnistus-tulos='613002'] [data-tunnistus-valitse]").click()
        expect(a.locator("h1#otsikko")).to_have_text("Top Gun", timeout=10000)
        check("sivu päivittyi valittuun elokuvaan", "1986" in a.locator("main").inner_text() and a.locator("[data-tallenne]").get_attribute("data-tallenne") == "kasin")

        print("E4. Tunnistamaton tallenne")
        a.goto(BASE + f"/kohde/{beck}")
        expect(a.locator("h1#otsikko")).to_have_text("Beck: Kartelli", timeout=10000)
        nappi = a.locator("[data-tunnistus-avaa]")
        check("painike: Tunnista elokuva tai sarja", nappi.inner_text().strip() == "Tunnista elokuva tai sarja", nappi.inner_text())
        nappi.click()
        d = a.locator("[data-tallenne-tunnistus]")
        expect(d.locator("[data-tunnistus-tulos='613003']")).to_be_visible(timeout=8000)
        d.locator("[data-tunnistus-haku]").fill("tyhjä haku")
        d.locator("form button[type=submit]").click()
        expect(d.locator("[data-tunnistus-tyhja]")).to_be_visible(timeout=8000)
        d.locator("[data-tunnistus-haku]").fill("beck")
        d.locator("form button[type=submit]").click()
        d.locator("[data-tunnistus-tulos='613003'] [data-tunnistus-valitse]").click()
        expect(a.locator("h1#otsikko")).to_have_text("Beck 31 – Kartelli", timeout=10000)
        check("valinta näkyy", "Peter Haber" in a.locator("main").inner_text())
        a.locator("[data-tunnistus-avaa]").click()
        a.locator("[data-tunnistus-poista]").click()
        expect(a.locator("h1#otsikko")).to_have_text("Beck: Kartelli", timeout=10000)
        check("Ei mikään näistä: oppaan tiedot", a.locator("[data-tallenne]").get_attribute("data-tallenne") == "ei"
              and "Tallenne:" in a.locator("main").inner_text())

        print("E5. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + f"/kohde/{tg}")
        expect(ph.locator("[data-tunnistus-avaa]")).to_be_visible(timeout=10000)
        ph.locator("[data-tunnistus-avaa]").click()
        expect(ph.locator("[data-tunnistus-tulos]").first).to_be_visible(timeout=8000)
        leveys = ph.evaluate("document.documentElement.scrollWidth")
        check("ei vaakavieritystä puhelimessa", leveys <= 390, leveys)
        shot(ph, "beta61_korjaus_puhelin")
        ph.goto(BASE + "/tv?nakyma=tallenteet")
        expect(ph.locator("ul.recs li")).to_have_count(2, timeout=10000)
        check("lista mahtuu puhelimeen", ph.evaluate("document.documentElement.scrollWidth") <= 390)

        virheet = [e for e in errors if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Tallenteiden tunnistus selaimessa OK")


if __name__ == "__main__":
    main()
