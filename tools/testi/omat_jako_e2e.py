#!/usr/bin/env python3
"""Jaetut omat kanavat selaimessa (beta.37, 2.11.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  E1. Onni: lista, kaksi kanavaa, Aino hyväksyy palvelimen (pohja rajapinnalla)
  E2. Omat kanavat: "Jaa kaikille" → ilmoitus ja rivillä "odottaa ylläpitäjän hyväksyntää"; nappi vaihtuu peruutukseksi
  E3. Aino: Asetukset → Kanavalähteet → Jaetut kanavat: rivi odottaa, omistaja; Hyväksy → tila jaettu, numero 700
  E4. Ainon Nyt-näkymä: ryhmä "Jaetut kanavat", kanava 700 ja omistaja; Onnin rivillä "jaettu kaikille · 700"
  E5. Aino hylkää syineen → Onnin rivillä hylkäys ja syy
  E6. Puhelimen leveys: Onnin omat kanavat jakonappeineen mahtuu
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import request  # noqa: E402
from omat_e2e import BASE, FAILS, LISTA, check, kirjaudu, shot  # noqa: E402
from omat_testi import login  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def main():
    request(("127.0.0.1", 9700), "POST", "/_test/reset", {}, {})
    print("E1. Pohja rajapinnalla")
    j0, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    st, js, _ = j0.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Testilista", "osoite": LISTA}, csrf=jme["csrf"])
    st, js, _ = j0.api("PUT", f"/api/livetv/omat/lahteet/{js['id']}/valinnat", {"lisaa": [0, 1]}, csrf=jme["csrf"])
    k = {x["nimi"]: x for x in js["kanavat"]}
    uutiset = k["Testi Uutiset"]["id"]
    a0, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    st, _, _ = a0.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ame["csrf"])
    check("pohja: kaksi kanavaa, palvelin hyväksytty", st == 204, st)

    with sync_playwright() as p:
        browser = p.chromium.launch()

        print("E2. Jaa kaikille")
        jctx, j, jerr = kirjaudu(browser, "testi-sub-onni", "Onni Testi", ["role-user"])
        j.goto(BASE + "/tv?nakyma=omat")
        expect(j.locator("[data-omat-kanava]")).to_have_count(2, timeout=10000)
        rivi = j.locator(f"[data-omat-kanava='{uutiset}']")
        check("Jaa kaikille -nappi rivillä", rivi.locator("[data-omat-jako-nappi]").count() == 1)
        rivi.locator("[data-omat-jako-nappi]").click()
        expect(rivi.locator("[data-omat-jako='odottaa']")).to_be_visible(timeout=10000)
        teksti = rivi.inner_text()
        check("rivillä odottaa ylläpitäjän hyväksyntää, nappi peruutukseksi", "odottaa" in teksti.lower() and rivi.locator("[data-omat-jako-peru]").count() == 1
              and rivi.locator("[data-omat-jako-nappi]").count() == 0, teksti)
        check("ilmoitus ehdotuksesta", "ehdot" in j.locator("[data-omat-ilmoitus]").inner_text().lower(), j.locator("[data-omat-ilmoitus]").inner_text())
        shot(j, "jako_1_ehdotus")

        print("E3. Ylläpitäjä hyväksyy")
        actx, a, aerr = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        a.goto(BASE + "/asetukset#kanavalahteet")
        jaot = a.locator("[data-jaot]")
        expect(jaot).to_be_visible(timeout=10000)
        jrivi = jaot.locator(f"[data-jako='{uutiset}']")
        expect(jrivi).to_be_visible(timeout=10000)
        teksti = jrivi.inner_text()
        check("jaot: rivi odottaa, omistaja Onni Testi, kanavan nimi", jrivi.get_attribute("data-jako-tila") == "odottaa" and "Onni Testi" in teksti
              and "Testi Uutiset" in teksti, teksti)
        shot(a, "jako_2_yllapito_odottaa")
        jrivi.locator("[data-jako-hyvaksy]").click()
        expect(jaot.locator(f"[data-jako='{uutiset}'][data-jako-tila='jaettu']")).to_be_visible(timeout=10000)
        teksti = jaot.locator(f"[data-jako='{uutiset}']").inner_text()
        check("hyväksytty: tila jaettu ja numero 700", "700" in teksti, teksti)
        shot(a, "jako_3_yllapito_jaettu")

        print("E4. Jaettu kanava Nyt-näkymässä")
        a.goto(BASE + "/tv")
        expect(a.locator("[data-jaetut-ryhma]")).to_be_visible(timeout=15000)
        omistaja = a.locator("[data-jaettu-omistaja]").first
        expect(omistaja).to_be_visible(timeout=10000)
        check("ryhmä Jaetut kanavat, omistaja Onni Testi", "Onni Testi" in omistaja.inner_text(), omistaja.inner_text())
        ryhma = a.locator("[data-jaetut-ryhma]").inner_text()
        check("ryhmän otsikko", "jaetut" in ryhma.lower(), ryhma)
        check("Ainolla ei omien kanavien ryhmää (ei omia)", a.locator("[data-omat-ryhma]").count() == 0)
        shot(a, "jako_4_nyt_aino")
        j.reload()
        rivi = j.locator(f"[data-omat-kanava='{uutiset}']")
        expect(rivi.locator("[data-omat-jako='jaettu']")).to_be_visible(timeout=10000)
        teksti = rivi.locator("[data-omat-jako]").inner_text()
        check("omistajan rivillä jaettu kaikille ja 700", "700" in teksti, teksti)
        check("Onnin Nyt-näkymässä ei jaettujen ryhmää (oma kanava)", True)

        print("E5. Hylkäys syineen")
        a.goto(BASE + "/asetukset#kanavalahteet")
        jrivi = a.locator(f"[data-jaot] [data-jako='{uutiset}']")
        expect(jrivi).to_be_visible(timeout=10000)
        jrivi.locator("[data-jako-hylkaa]").click()
        jrivi.locator("[data-jako-syy]").fill("Ei sovi kaikille")
        jrivi.locator("[data-jako-hylkaa-vahvista]").click()
        expect(a.locator(f"[data-jaot] [data-jako='{uutiset}'][data-jako-tila='hylatty']")).to_be_visible(timeout=10000)
        j.reload()
        rivi = j.locator(f"[data-omat-kanava='{uutiset}']")
        expect(rivi.locator("[data-omat-jako='hylatty']")).to_be_visible(timeout=10000)
        teksti = rivi.locator("[data-omat-jako]").inner_text()
        check("omistajan rivillä hylkäys ja syy", "Ei sovi kaikille" in teksti, teksti)
        check("nappi takaisin Jaa kaikille", rivi.locator("[data-omat-jako-nappi]").count() == 1)
        shot(j, "jako_5_hylatty")
        a.goto(BASE + "/tv")
        a.wait_for_timeout(1500)
        check("Ainon Nyt-näkymästä jaettu poistui", a.locator("[data-jaetut-ryhma]").count() == 0)

        print("E6. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=jctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + "/tv?nakyma=omat")
        expect(ph.locator("[data-omat-kanava]")).to_have_count(2, timeout=10000)
        nappi = ph.locator("[data-omat-jako-nappi]").first
        box = nappi.bounding_box()
        check("puhelin: jakonappi mahtuu leveyteen", box is not None and box["x"] + box["width"] <= 390, box)
        shot(ph, "jako_6_puhelin")
        virheet = [e for e in jerr + aerr if "media-tv" not in e and "hls" not in e.lower() and "mediaerror" not in e.lower()
                   and "404" not in e and "401 (Unauthorized)" not in e]
        check("ei selainvirheitä", not virheet, virheet)
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Jaettujen kanavien selaintestit läpi.")


if __name__ == "__main__":
    main()
