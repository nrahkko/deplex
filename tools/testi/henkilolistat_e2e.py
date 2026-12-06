#!/usr/bin/env python3
"""Kohdesivun henkilölistat lyhyinä (1.4.2, päätös 5.12.2026): kolme nimeä näkyvissä, loput napista.

  H1. Näyttelijät: kolme näkyvissä ja "Näytä kaikki (10)"; avaus koko listaan ja sulku takaisin
      (aria-expanded), sulkiessa nappi pysyy näkyvissä
  H2. Käsikirjoitus: kolme nimeä ja "ja 2 muuta"; avaus näyttää kaikki; nimet pilkulla ja välilyönnillä
  H3. Raja: neljä nimeä näytetään kaikki ilman nappia; kaksi ohjaajaa pilkulla ja välilyönnillä
  H4. Puhelin: nappi kosketettavan kokoinen, ei vaakavieritystä, ei konsolivirheitä
Ajetaan puhtaaseen tietokantaan. Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def elokuva(avain, nimi, ihmiset):
    jf_ctl("/_test/lisaa", {"avain": avain, "ihmiset": ihmiset, "kentat": {
        "Name": nimi, "Type": "Movie", "Library": "Elokuvat", "ProductionYear": 2013, "OfficialRating": "K-7",
        "RunTimeTicks": 20 * 60 * 10_000_000, "Container": "webm", "Media": "webm", "DateCreated": "2026-12-01T10:00:00Z",
        "Genres": ["Animaatio"]}})
    return gid(avain)


def main():
    iso = elokuva("hl-iso", "Iso näyttelijäkaarti",
                  [["Ohjaaja Yksi", "Director", None]]
                  + [[f"Kirjoittaja {i}", "Writer", None] for i in range(1, 6)]
                  + [[f"Näyttelijä {i}", "Actor", f"Rooli {i}"] for i in range(1, 11)])
    raja = elokuva("hl-raja", "Neljä näyttelijää",
                   [["Ohjaaja A", "Director", None], ["Ohjaaja B", "Director", None]]
                   + [[f"Käsikirjoittaja {i}", "Writer", None] for i in range(1, 5)]
                   + [[f"Esiintyjä {i}", "Actor", f"Osa {i}"] for i in range(1, 5)])
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])

        print("H1. Näyttelijät")
        a.goto(BASE + f"/kohde/{iso}")
        expect(a.locator("h1#otsikko")).to_have_text("Iso näyttelijäkaarti", timeout=10000)
        rivit = a.locator("[data-henkilot='nayttelijat'] li")
        nappi = a.locator("[data-henkilot-lisaa='nayttelijat']")
        check("aluksi kolme näyttelijää", rivit.count() == 3, rivit.count())
        check("kolme ensimmäistä järjestyksessä", rivit.locator(".person").all_inner_texts() == ["Näyttelijä 1", "Näyttelijä 2", "Näyttelijä 3"],
              rivit.locator(".person").all_inner_texts())
        check("nappi kertoo määrän", nappi.inner_text() == "Näytä kaikki (10)" and nappi.get_attribute("aria-expanded") == "false",
              (nappi.inner_text(), nappi.get_attribute("aria-expanded")))
        shot(a, "v142_nayttelijat_kiinni")
        nappi.click()
        expect(rivit).to_have_count(10)
        check("avaus näyttää kaikki", rivit.count() == 10 and "Rooli 10" in a.locator("[data-henkilot='nayttelijat']").inner_text())
        check("nappi sulkee", nappi.inner_text() == "Näytä vähemmän" and nappi.get_attribute("aria-expanded") == "true",
              (nappi.inner_text(), nappi.get_attribute("aria-expanded")))
        shot(a, "v142_nayttelijat_auki")
        nappi.scroll_into_view_if_needed()
        nappi.click()
        expect(rivit).to_have_count(3)
        laatikko = nappi.bounding_box()
        korkeus = a.viewport_size["height"]
        check("sulkiessa nappi jää näkyviin", laatikko is not None and 0 <= laatikko["y"] and laatikko["y"] + laatikko["height"] <= korkeus,
              (laatikko, korkeus))
        check("henkilölinkit toimivat lyhennetyssä listassa", a.locator(f"a[data-henkilo-linkki='{gid('Näyttelijä 2')}']").count() == 1)

        print("H2. Käsikirjoitus")
        kirj = a.locator("[data-henkilot='kasikirjoitus'] dd")
        check("kolme nimeä ja 'ja 2 muuta'", kirj.inner_text().strip() == "Kirjoittaja 1, Kirjoittaja 2, Kirjoittaja 3 ja 2 muuta",
              kirj.inner_text())
        a.locator("[data-henkilot-lisaa='kasikirjoitus']").click()
        expect(a.locator("[data-henkilot-lisaa='kasikirjoitus']")).to_have_count(0)
        check("avaus näyttää kaikki viisi", kirj.inner_text().strip()
              == "Kirjoittaja 1, Kirjoittaja 2, Kirjoittaja 3, Kirjoittaja 4, Kirjoittaja 5", kirj.inner_text())
        check("yksi ohjaaja ilman nappia", a.locator("[data-henkilot='ohjaus'] dd").inner_text().strip() == "Ohjaaja Yksi"
              and a.locator("[data-henkilot-lisaa='ohjaus']").count() == 0)

        print("H3. Raja ja pilkut")
        a.goto(BASE + f"/kohde/{raja}")
        expect(a.locator("h1#otsikko")).to_have_text("Neljä näyttelijää", timeout=10000)
        check("neljä näyttelijää ilman nappia", a.locator("[data-henkilot='nayttelijat'] li").count() == 4
              and a.locator("[data-henkilot-lisaa]").count() == 0, a.locator("[data-henkilot-lisaa]").count())
        check("neljä käsikirjoittajaa kaikki", a.locator("[data-henkilot='kasikirjoitus'] dd").inner_text().strip()
              == "Käsikirjoittaja 1, Käsikirjoittaja 2, Käsikirjoittaja 3, Käsikirjoittaja 4")
        check("ohjaajat pilkulla ja välilyönnillä", a.locator("[data-henkilot='ohjaus'] dd").inner_text().strip() == "Ohjaaja A, Ohjaaja B",
              a.locator("[data-henkilot='ohjaus'] dd").inner_text())

        print("H4. Puhelin")
        a.set_viewport_size({"width": 390, "height": 844})
        a.goto(BASE + f"/kohde/{iso}")
        expect(a.locator("h1#otsikko")).to_have_text("Iso näyttelijäkaarti", timeout=10000)
        nappi = a.locator("[data-henkilot-lisaa='nayttelijat']")
        nappi.scroll_into_view_if_needed()
        laatikko = nappi.bounding_box()
        check("nappi kosketettava (vähintään 40 px korkea)", laatikko is not None and laatikko["height"] >= 40, laatikko)
        check("ei vaakavieritystä", a.evaluate("document.documentElement.scrollWidth") <= 390)
        a.locator("[data-henkilot='ohjaus']").scroll_into_view_if_needed()
        a.screenshot(path=os.path.join(sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat", "v142_puhelin.png"))
        nappi.click()
        a.wait_for_timeout(300)
        check("puhelimessa avautuu", a.locator("[data-henkilot='nayttelijat'] li").count() == 10)

        virheet = [e for e in errors if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Henkilölistat OK")


if __name__ == "__main__":
    main()
