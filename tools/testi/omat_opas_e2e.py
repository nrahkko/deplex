#!/usr/bin/env python3
"""Omien kanavien ohjelmaopas selaimessa (beta.35, 2.11.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  E1. Onni: lista, kaksi kanavaa, Aino hyväksyy palvelimen (pohja rajapinnalla)
  E2. Omat kanavat: Ohjelmaopas-nappi → ikkuna; ehdotus Uutisille (tvg-id); haku "nhl" → nhl.com ensin; Käytä
      → ilmoitus ja rivillä "Opas: NHL Network · nhl.com · odottaa hakua"
  E3. Nyt-näkymä: oman kanavan rivillä ohjelman nimi ja seuraava; ohjelman tiedot ilman tallennusnappia
  E4. Opas-välilehti: oma kanava ruudukossa ohjelmineen
  E5. Käsin syötetty lähde ja oppaan poisto; Ainon Kanavalähteet → Oppaat
  E6. Puhelimen leveys: opasikkuna mahtuu
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys
import time

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import request  # noqa: E402
from omat_e2e import BASE, LISTA, check, kirjaudu, shot  # noqa: E402
from omat_e2e import FAILS  # noqa: E402
from omat_testi import login  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def main():
    request(("127.0.0.1", 9700), "POST", "/_test/reset", {}, {})
    print("E1. Pohja rajapinnalla")
    j0, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    st, js, _ = j0.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Testilista", "osoite": LISTA}, csrf=jme["csrf"])
    lid = js["id"]
    st, js, _ = j0.api("PUT", f"/api/livetv/omat/lahteet/{lid}/valinnat", {"lisaa": [0, 1]}, csrf=jme["csrf"])
    k = {x["nimi"]: x for x in js["kanavat"]}
    uutiset = k["Testi Uutiset"]["id"]
    a0, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    st, _, _ = a0.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ame["csrf"])
    check("pohja: kaksi kanavaa, palvelin hyväksytty", st == 204, st)

    with sync_playwright() as p:
        browser = p.chromium.launch()

        print("E2. Opasvalinta ikkunassa")
        jctx, j, jerr = kirjaudu(browser, "testi-sub-onni", "Onni Testi", ["role-user"])
        j.goto(BASE + "/tv?nakyma=omat")
        expect(j.locator("[data-omat-kanava]")).to_have_count(2, timeout=10000)
        rivi = j.locator(f"[data-omat-kanava='{uutiset}']")
        check("Ohjelmaopas-nappi kanavan rivillä", rivi.locator("[data-omat-opas-nappi]").count() == 1)
        rivi.locator("[data-omat-opas-nappi]").click()
        ikkuna = j.locator(f"[data-opas-valinta='{uutiset}']")
        expect(ikkuna).to_be_visible(timeout=10000)
        expect(ikkuna.locator("[data-opas-ei]")).to_be_visible(timeout=10000)
        check("ehdotus tvg-id:n perusteella (testi.example)", ikkuna.locator("[data-opas-ehdotukset] li").count() == 1
              and "testi.example" in ikkuna.locator("[data-opas-ehdotukset]").inner_text())
        ikkuna.locator("[data-opas-haku]").fill("nhl")
        expect(ikkuna.locator("[data-opas-osumat]")).to_be_visible(timeout=10000)
        osumat = ikkuna.locator("[data-opas-osumat] li").all_inner_texts()
        check("haku: kolme osumaa, nhl.com ensin", len(osumat) == 3 and "nhl.com" in osumat[0], osumat)
        shot(j, "opas_1_valinta")
        ikkuna.locator("[data-opas-valitse='nhl.com|network']").click()
        expect(j.locator("[data-omat-ilmoitus]")).to_contain_text("Opas valittu", timeout=10000)
        teksti = rivi.locator("[data-omat-opas='nhl.com']").inner_text()
        check("rivillä opas ja 'odottaa hakua'", "NHL Network" in teksti and "odottaa hakua" in teksti, teksti)

        print("E3. Nyt-näkymä")
        end = time.time() + 15
        while time.time() < end:
            ch = j.request.get(BASE + "/api/livetv/channels").json()["channels"]
            if any(c.get("own") and c.get("now") for c in ch):
                break
            time.sleep(0.5)
        j.goto(BASE + "/tv")
        expect(j.locator("[data-omat-ryhma]")).to_be_visible(timeout=10000)
        kortti = j.locator("li", has=j.get_by_text("Testi Uutiset", exact=True)).first
        expect(kortti).to_contain_text("NHL Network ohjelma", timeout=15000)
        check("oman kanavan rivillä nyt-ohjelma", "NHL Network ohjelma" in kortti.inner_text(), kortti.inner_text())
        shot(j, "opas_2_nyt")
        info = kortti.locator("button.info")
        if info.count():
            info.first.click()
            sheet = j.locator("dialog[open]")
            expect(sheet).to_be_visible(timeout=5000)
            check("ohjelman tiedot ilman tallennusnappia", "Tallenna" not in sheet.inner_text() and "NHL Network ohjelma" in sheet.inner_text(), sheet.inner_text()[:200])
            shot(j, "opas_3_tiedot")
            j.keyboard.press("Escape")
        else:
            check("ohjelman tietonappi", False, "button.info puuttuu")

        print("E4. Opas-välilehti")
        j.goto(BASE + "/tv?nakyma=opas")
        j.wait_for_timeout(1500)
        g = j.request.get(BASE + "/api/livetv/guide?hours=6").json()
        check("oppaassa oma kanava ja ohjelmat", any(c.get("own") for c in g["channels"]) and any(p.get("own") for p in g["programs"]), len(g["programs"]))
        check("oman kanavan ohjelma ruudukossa", j.get_by_text("NHL Network ohjelma").count() >= 1)
        shot(j, "opas_4_opas")

        print("E5. Käsin syötetty lähde, poisto ja ylläpito")
        j.goto(BASE + "/tv?nakyma=omat")
        urheilu = j.locator("[data-omat-kanava]").nth(1)
        urheilu.locator("[data-omat-opas-nappi]").click()
        ikkuna = j.locator("dialog[open][data-opas-valinta]")
        expect(ikkuna.locator("[data-opas-kasin]")).to_be_visible(timeout=10000)
        ikkuna.locator("[data-opas-kasin]").click()
        ikkuna.locator("[data-opas-site]").fill("pluto.tv")
        ikkuna.locator("[data-opas-site-id]").fill("abc")
        ikkuna.locator("[data-opas-lang]").fill("fi")
        ikkuna.locator("[data-opas-tallenna]").click()
        expect(j.locator("[data-omat-ilmoitus]")).to_contain_text("Opas valittu", timeout=10000)
        check("käsin syötetty: rivillä pluto.tv", "pluto.tv" in urheilu.inner_text(), urheilu.inner_text())
        urheilu.locator("[data-omat-opas-nappi]").click()
        ikkuna = j.locator("dialog[open][data-opas-valinta]")
        expect(ikkuna.locator("[data-opas-poista]")).to_be_visible(timeout=10000)
        ikkuna.locator("[data-opas-poista]").click()
        expect(j.locator("[data-omat-ilmoitus]")).to_contain_text("Opas poistettu", timeout=10000)
        check("poiston jälkeen rivillä ei opasta", urheilu.locator("[data-omat-opas]").count() == 0)
        actx, a, aerr = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        a.goto(BASE + "/asetukset#kanavalahteet")
        oppaat = a.locator("[data-oppaat='on']")
        expect(oppaat).to_be_visible(timeout=10000)
        teksti = oppaat.inner_text()
        check("Oppaat: tila, luettelo ja Onnin valinta", "Viimeisin haku" in teksti and "Luettelo" in teksti and "Onni Testi" in teksti
              and "nhl.com" in teksti, teksti)
        shot(a, "opas_5_yllapito")

        print("E6. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=jctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + "/tv?nakyma=omat")
        expect(ph.locator("[data-omat-kanava]")).to_have_count(2, timeout=10000)
        ph.locator("[data-omat-opas-nappi]").first.click()
        ikkuna = ph.locator("dialog[open][data-opas-valinta]")
        expect(ikkuna).to_be_visible(timeout=10000)
        box = ikkuna.bounding_box()
        check("opasikkuna mahtuu puhelimeen", box is not None and box["x"] >= 0 and box["x"] + box["width"] <= 390, box)
        shot(ph, "opas_6_puhelin")

        virheet = [e for e in jerr + aerr if "media-tv" not in e and "hls" not in e.lower() and "mediaerror" not in e.lower()
                   and "404" not in e and "401 (Unauthorized)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki omien kanavien opastestit selaimessa läpi.")


if __name__ == "__main__":
    main()
