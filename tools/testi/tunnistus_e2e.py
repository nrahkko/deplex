#!/usr/bin/env python3
"""Kirjaston tunnistuksen korjaus selaimessa (1.1).

  T1. Kohdesivu: "Väärä elokuva?" aikuiselle; ikkuna: haku esitäytetty kansion nimestä ja vuodesta, nykyinen merkitty
  T2. Valinta → vahvistus → Vaihda: "korjataan" ja sitten uudet tiedot ja "Tunnistus korjattu"
  T3. Peru korjaus: vanhat tiedot takaisin, "Korjaus peruttu"
  T4. Sarja: "Väärä sarja?"
  T5. Puhelimen leveys: ikkuna mahtuu; ei konsolivirheitä
"""
import hashlib
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def main():
    m1, s1 = gid("m1"), gid("s1")
    jf_ctl("/_test/patch", {"id": m1, "fields": {"ProviderIds": {"Tmdb": "700002", "Imdb": "tt7000002"}, "ProductionYear": 1987,
                                                 "Overview": "Vanha kauhuelokuva samalla nimellä.",
                                                 "Path": "/media/elokuvat/Revontulten yö (2024)/Revontulten.yo.2024.1080p.webm"}})
    jf_ctl("/_test/patch", {"id": s1, "fields": {"ProviderIds": {"Tmdb": "800002"}, "ProductionYear": 1979}})
    jf_ctl("/_test/tunnistus", {"viive": 1.2})
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])

        print("T1. Kohdesivu ja hakuikkuna")
        a.goto(BASE + f"/kohde/{m1}")
        expect(a.locator("h1#otsikko")).to_have_text("Revontulten yö", timeout=10000)
        check("vuosi väärä ennen korjausta", "1987" in a.locator("p.meta").inner_text())
        nappi = a.locator("[data-korjaus-avaa]")
        check("linkin teksti", nappi.inner_text().strip() == "Väärä elokuva?", nappi.inner_text())
        nappi.click()
        d = a.locator("[data-tunnistus-korjaus]")
        expect(d.locator("[data-tunnistus-tulos]")).to_have_count(2, timeout=8000)
        check("haku esitäytetty kansion nimestä ja vuodesta", d.locator("[data-tunnistus-haku]").input_value() == "Revontulten yö"
              and d.locator("[data-tunnistus-vuosi]").input_value() == "2024")
        check("otsikko ja nykyinen merkitty", "Mikä elokuva tämä on?" in d.inner_text() and "Nykyinen" in d.locator("[data-tunnistus-tulos='700002']").inner_text()
              and d.locator("[data-tunnistus-tulos='700001'] [data-tunnistus-valitse]").count() == 1)
        try:
            a.wait_for_function("() => { const i = document.querySelector(\"[data-tunnistus-tulos='700001'] img\"); return i && i.complete && i.naturalWidth > 0; }", timeout=8000)
            ok = True
        except Exception:  # noqa: BLE001
            ok = False
        check("julisteet ytimen kautta", ok)
        shot(a, "v11_tunnistus_haku")

        print("T2. Valinta ja vahvistus")
        d.locator("[data-tunnistus-tulos='700001'] [data-tunnistus-valitse]").click()
        v = d.locator("[data-tunnistus-vahvistus]")
        expect(v).to_be_visible(timeout=5000)
        check("vahvistus kertoo valinnan ja vaikutuksen", "Vaihdetaanko tunnistukseksi Revontulten yö (2024)?" in v.inner_text()
              and "kaikille" in v.inner_text(), v.inner_text())
        shot(a, "v11_tunnistus_vahvistus")
        v.locator("[data-tunnistus-vaihda]").click()
        tila = a.locator("[data-tunnistus-tila]")
        expect(tila).to_have_attribute("data-tunnistus-tila", "kaynnissa", timeout=5000)
        check("korjataan-teksti", "Tunnistusta korjataan" in tila.inner_text(), tila.inner_text())
        expect(a.locator("[data-tunnistus-korjattu]")).to_be_visible(timeout=15000)
        txt = a.locator("[data-tunnistus-tila]").inner_text()
        check("uudet tiedot ja merkintä", "2024" in a.locator("p.meta").inner_text() and "Oikea revontulielokuva." in a.locator("main").inner_text()
              and "Aino Testi" in txt and "Aiemmin: Revontulten yö (1987)" in txt, txt)
        shot(a, "v11_tunnistus_korjattu")

        print("T3. Peru korjaus")
        a.locator("[data-korjaus-peru]").click()
        expect(a.locator("[data-tunnistus-peruttu]")).to_be_visible(timeout=15000)
        check("vanhat tiedot takaisin", "1987" in a.locator("p.meta").inner_text() and a.locator("[data-korjaus-peru]").count() == 0)

        print("T4. Sarja")
        a.goto(BASE + f"/kohde/{s1}")
        expect(a.locator("[data-korjaus-avaa]")).to_have_text("Väärä sarja?", timeout=10000)
        a.locator("[data-korjaus-avaa]").click()
        d = a.locator("[data-tunnistus-korjaus]")
        expect(d.locator("[data-tunnistus-tulos='800001']")).to_be_visible(timeout=8000)
        check("sarjan otsikko", "Mikä sarja tämä on?" in d.inner_text())
        d.locator("[data-tunnistus-tulos='800001'] [data-tunnistus-valitse]").click()
        d.locator("[data-tunnistus-vaihda]").click()
        expect(a.locator("[data-tunnistus-korjattu]")).to_be_visible(timeout=15000)
        check("sarja korjattu", "2025" in a.locator("p.meta").inner_text())

        print("T5. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + f"/kohde/{m1}")
        expect(ph.locator("[data-korjaus-avaa]")).to_be_visible(timeout=10000)
        ph.locator("[data-korjaus-avaa]").click()
        expect(ph.locator("[data-tunnistus-tulos]").first).to_be_visible(timeout=8000)
        leveys = ph.evaluate("document.documentElement.scrollWidth")
        check("ei vaakavieritystä puhelimessa", leveys <= 390, leveys)
        shot(ph, "v11_tunnistus_puhelin")

        virheet = [e for e in errors if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()
    jf_ctl("/_test/tunnistus", {})

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Tunnistuksen korjaus selaimessa OK")


if __name__ == "__main__":
    main()
