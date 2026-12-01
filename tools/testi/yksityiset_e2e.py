#!/usr/bin/env python3
"""Yksityiset omat kanavat selaimessa (beta.31, päätös 2.11.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  S1. Aino (pääprofiili): Suora TV → Omat kanavat: lista ja kaksi kanavaa; listojen yläreunassa
      "Yksityiset kanavat" ja "Aseta PIN"; PIN kahdesti → auki tällä laitteella
  S2. Kanava yksityiseksi (merkki 🔒 Yksityinen); Nyt-näkymässä lukko-merkki ja "Lukitse"-rivi
  S3. Lukitse: kanava katoaa Nyt-näkymästä, rivi "Avaa PIN-koodilla"; Omat kanavat -välilehti lukossa
  S4. Avaus väärällä (virhe näkyy) ja oikealla PIN-koodilla; kanava takaisin; hallinta auki
  S5. Valinta: "Lisää yksityisinä" oletuksena päällä, uusi kanava yksityinen
  S6. Unohtunut PIN: uusi kirjautuminen → paluu Omat kanavat -välilehdelle → uusi PIN ilman vanhaa
  S7. Poista PIN: kanavat tavallisiksi, "Aseta PIN" takaisin
  S8. Puhelimen leveys: lukittu näkymä ja PIN-ikkuna mahtuvat
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import oidc_ctl, request  # noqa: E402
from omat_e2e import BASE, FAILS, LISTA, check, enter_pin, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
PIN = "1357"


def omat_nakyma(page):
    page.goto(BASE + "/tv?nakyma=omat")
    expect(page.locator("[data-omat]")).to_be_visible(timeout=10000)


def nyt(page):
    page.goto(BASE + "/tv")
    expect(page.locator("ol.channels")).to_be_visible(timeout=10000)


def main():
    request(("127.0.0.1", 9700), "POST", "/_test/reset", {}, {})
    with sync_playwright() as p:
        browser = p.chromium.launch()

        print("S1. Aseta PIN listojen yläreunasta")
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        omat_nakyma(a)
        a.locator("[data-omat-nimi]").fill("Testilista")
        a.locator("[data-omat-osoite]").fill(LISTA)
        a.locator("[data-omat-lisaa]").click()
        expect(a.locator("[data-omat-valinta]")).to_be_visible(timeout=10000)
        a.locator("[data-omat-ehdokas='0']").check()
        a.locator("[data-omat-ehdokas='1']").check()
        check("ilman PIN-koodia ei 'Lisää yksityisinä' -valintaa", a.locator("[data-omat-yksityisina]").count() == 0)
        a.locator("[data-omat-lisaa-valitut]").click()
        expect(a.locator("[data-omat-kanava]")).to_have_count(2, timeout=15000)
        yks = a.locator("[data-omat-yksityisyys]")
        check("yksityisyys listojen yläreunassa (heti Listat-otsikon jälkeen)",
              a.evaluate("() => document.querySelector('[data-omat-yksityisyys]').previousElementSibling.textContent") == "Listat")
        check("ei PIN-koodia: 'Aseta PIN'", yks.get_attribute("data-omat-yksityisyys") == "ei" and a.locator("[data-omat-aseta-pin]").is_visible())
        check("kanavissa ei yksityiseksi-nappia ennen PIN-koodia", a.locator("[data-omat-yksityiseksi]").count() == 0)
        shot(a, "yks_1_aseta_pin")
        a.locator("[data-omat-aseta-pin]").click()
        dlg = a.locator("dialog[data-yksityinen-pin='aseta']")
        expect(dlg).to_be_visible()
        expect(dlg.get_by_text("Aseta yksityinen PIN-koodi")).to_be_visible()
        shot(a, "yks_2_pin_ikkuna")
        enter_pin(a, PIN)
        expect(dlg.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(a, PIN)
        expect(a.locator("[data-omat-ilmoitus]")).to_contain_text("Yksityinen PIN tallennettu", timeout=10000)
        expect(yks).to_have_attribute("data-omat-yksityisyys", "auki")
        check("auki-teksti kellonajalla", "Auki tällä laitteella klo" in yks.inner_text(), yks.inner_text())

        print("S2. Kanava yksityiseksi")
        uutiset = a.locator("[data-omat-kanava]").filter(has_text="Testi Uutiset")
        uutiset.locator("[data-omat-yksityiseksi]").click()
        expect(uutiset.locator("[data-omat-yksityinen]")).to_be_visible(timeout=10000)
        check("nappi vaihtui: Näytä kaikille", uutiset.locator("[data-omat-yksityiseksi]").inner_text().strip() == "Näytä kaikille")
        shot(a, "yks_3_yksityinen")
        nyt(a)
        rivi = a.locator("a.band").filter(has_text="Testi Uutiset")
        expect(rivi).to_be_visible()
        check("Nyt-näkymässä lukko-merkki", rivi.locator(".yks").count() == 1)
        check("Nyt-näkymässä Lukitse-rivi", a.locator("[data-yksityiset='auki'] [data-yksityiset-lukitse]").is_visible())
        shot(a, "yks_4_nyt_auki")

        print("S3. Lukitse")
        a.locator("[data-yksityiset-lukitse]").click()
        expect(a.locator("[data-yksityiset='lukossa']")).to_be_visible(timeout=10000)
        check("yksityinen kanava katosi, tavallinen näkyy", a.locator("a.band").filter(has_text="Testi Uutiset").count() == 0
              and a.locator("a.band").filter(has_text="Testi Urheilu").count() == 1)
        check("rivi: Avaa PIN-koodilla", "Avaa PIN-koodilla" in a.locator("[data-yksityiset-avaa]").inner_text())
        shot(a, "yks_5_nyt_lukossa")
        omat_nakyma(a)
        expect(a.locator("[data-omat-lukossa]")).to_be_visible(timeout=10000)
        check("hallinta lukossa: ei listoja eikä lisäyslomaketta", a.locator("[data-omat-lahde]").count() == 0
              and a.locator("[data-omat-nimi]").count() == 0 and a.locator("[data-omat-kanava]").count() == 0)
        shot(a, "yks_6_hallinta_lukossa")

        print("S4. Avaus")
        nyt(a)
        a.locator("[data-yksityiset-avaa]").click()
        dlg = a.locator("dialog[data-yksityinen-pin='avaa']")
        expect(dlg).to_be_visible()
        enter_pin(a, "9999")
        expect(dlg.get_by_text("Yrityksiä jäljellä 4")).to_be_visible(timeout=10000)
        enter_pin(a, PIN)
        expect(a.locator("[data-yksityiset='auki']")).to_be_visible(timeout=10000)
        check("kanava takaisin Nyt-näkymään", a.locator("a.band").filter(has_text="Testi Uutiset").count() == 1)
        omat_nakyma(a)
        expect(a.locator("[data-omat-kanava]")).to_have_count(2, timeout=10000)
        check("hallinta auki samalla avauksella", a.locator("[data-omat-yksityisyys='auki']").is_visible())

        print("S5. Lisää yksityisinä")
        a.locator("[data-omat-avaa]").first.click()
        expect(a.locator("[data-omat-valinta]")).to_be_visible(timeout=10000)
        valinta = a.locator("[data-omat-yksityisina]")
        check("'Lisää yksityisinä' oletuksena päällä", valinta.is_checked())
        a.locator("[data-omat-ehdokas='2']").check()
        a.locator("[data-omat-lisaa-valitut]").click()
        expect(a.locator("[data-omat-kanava]")).to_have_count(3, timeout=15000)
        check("uusi kanava yksityinen", a.locator("[data-omat-yksityinen]").count() == 2)
        shot(a, "yks_7_yksityisina")

        print("S6. Unohtunut PIN")
        a.locator("[data-omat-lukitse]").click()
        expect(a.locator("[data-omat-lukossa]")).to_be_visible(timeout=10000)
        a.locator("[data-omat-avaa-pin]").click()
        a.locator("[data-yksityinen-unohtui]").click()
        expect(a.get_by_text("Kirjaudu uudelleen, niin voit asettaa uuden yksityisen PIN-koodin")).to_be_visible()
        oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "email": "testi-sub-aino@example.test",
                                          "groups": ["role-admin"], "matrix_localpart": None}, "reset_sso": True})
        a.get_by_role("button", name="Kirjaudu uudelleen").click()
        # Uusi istunto: pääprofiili PIN-koodilla ensin, sitten paluu Omat kanavat -välilehdelle uuden PIN-koodin ikkunaan.
        profiili = a.locator("main.picker ul button").first
        expect(profiili).to_be_visible(timeout=15000)
        profiili.click()
        expect(a.get_by_text("Syötä PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(a, "2468")
        dlg = a.locator("dialog[data-yksityinen-pin='unohtui']")
        expect(dlg).to_be_visible(timeout=15000)
        check("osoitteesta poistettu paluumerkintä", "yksityinenpin" not in a.url, a.url)
        enter_pin(a, "8642")
        enter_pin(a, "8642")
        expect(a.locator("[data-omat-ilmoitus]")).to_contain_text("Yksityinen PIN tallennettu", timeout=10000)
        check("yksityiset säilyivät", a.locator("[data-omat-yksityinen]").count() == 2)
        shot(a, "yks_8_uusi_pin")

        print("S7. Poista PIN")
        a.locator("[data-omat-poista-pin]").click()
        dlg = a.locator("dialog[data-yksityinen-pin='poista']")
        expect(dlg.get_by_text("muuttuvat tavallisiksi")).to_be_visible()
        enter_pin(a, "8642")
        expect(a.locator("[data-omat-ilmoitus]")).to_contain_text("Yksityinen PIN poistettu", timeout=10000)
        check("kanavat tavallisiksi, Aseta PIN takaisin", a.locator("[data-omat-yksityinen]").count() == 0
              and a.locator("[data-omat-aseta-pin]").is_visible())
        nyt(a)
        check("ei avausriviä ilman PIN-koodia", a.locator("[data-yksityiset]").count() == 0)

        print("S8. Puhelin")
        a.request.post(BASE + "/api/livetv/omat/yksityisyys/pin", data={"pin": PIN},
                       headers={"X-CSRF-Token": a.evaluate("() => fetch('/api/me').then(r => r.json()).then(j => j.csrf)")})
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + "/tv")
        expect(ph.locator("[data-yksityiset='auki']")).to_be_visible(timeout=10000)
        ph.locator("[data-yksityiset-lukitse]").click()
        expect(ph.locator("[data-yksityiset='lukossa']")).to_be_visible(timeout=10000)
        ph.goto(BASE + "/tv?nakyma=omat")
        expect(ph.locator("[data-omat-lukossa]")).to_be_visible(timeout=10000)
        leveys = ph.evaluate("document.documentElement.scrollWidth")
        check("lukittu näkymä mahtuu puhelimeen", leveys <= 390, leveys)
        shot(ph, "yks_9_puhelin_lukossa")
        ph.locator("[data-omat-avaa-pin]").click()
        expect(ph.locator("dialog[data-yksityinen-pin='avaa']")).to_be_visible()
        box = ph.locator("dialog[data-yksityinen-pin='avaa']").bounding_box()
        check("PIN-ikkuna mahtuu puhelimeen", box and box["x"] >= 0 and box["x"] + box["width"] <= 390, box)
        shot(ph, "yks_10_puhelin_pin")

        virheet = [e for e in errors if "media-tv" not in e and "hls" not in e.lower() and "mediaerror" not in e.lower()
                   and "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki yksityisten kanavien selaintestit läpi.")


if __name__ == "__main__":
    main()
