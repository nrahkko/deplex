#!/usr/bin/env python3
"""Omien kanavien tallennus selaimessa (1.11.0, päätös 7.12.2026: A).

Ympäristössä DEPLEX_LIVETV_OMAT_TALLENNUS=2 (aja_testit.sh). Käy läpi:
  T1. Pohja rajapinnalla: lista, kaksi kanavaa oppaineen, palvelin hyväksytty, Jellyfin lukee tallennuskanavat
  T2. Opas: oman kanavan tuleva ohjelma → tiedot-ikkunassa Tallenna (ja Tallenna sarja) → Tallennus ajastettu; ruudussa merkki;
      peruutus palauttaa Tallenna-napin
  T2b. Sarjan tallennus (1.12.0): Tallenna sarja → Peru sarjan tallennus; Tallenteet-näkymässä sarja ja sen peruutus
  T3. Toinen tili: ei omia kanavia oppaassa (ei tallennettavaa)
  T4. Puhelimen leveys: tiedot-ikkuna nappeineen mahtuu
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import re
import sys
import time
from datetime import datetime

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl, request  # noqa: E402
from omat_e2e import BASE, LISTA, check, kirjaudu, shot  # noqa: E402
from omat_e2e import FAILS  # noqa: E402
from omat_testi import login  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def main():
    request(("127.0.0.1", 9700), "POST", "/_test/reset", {}, {})
    request(("127.0.0.1", 9800), "POST", "/_test/reset", {}, {})
    print("T1. Pohja rajapinnalla")
    j0, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    jc = jme["csrf"]
    st, js, _ = j0.api("POST", "/api/livetv/omat/lahteet", {"nimi": "Testilista", "osoite": LISTA}, csrf=jc)
    st, js, _ = j0.api("PUT", f"/api/livetv/omat/lahteet/{js['id']}/valinnat", {"lisaa": [0, 1]}, csrf=jc)
    k = {x["nimi"]: x for x in js["kanavat"]}
    uutiset, urheilu = k["Testi Uutiset"]["id"], k["Testi Urheilu"]["id"]
    a0, ame = login("testi-sub-aino", "Aino Testi", ["role-admin"], matrix="aino")
    a0.api("POST", "/api/admin/kanavalahteet/localhost/hyvaksy", {}, csrf=ame["csrf"])
    j0.api("PUT", f"/api/livetv/omat/kanavat/{uutiset}/opas", {"site": "testi.example", "siteId": "uutiset"}, csrf=jc)
    j0.api("PUT", f"/api/livetv/omat/kanavat/{urheilu}/opas", {"site": "testi.example", "siteId": "urheilu"}, csrf=jc)
    end = time.time() + 30
    g = None
    while time.time() < end:
        st, g, _ = j0.api("GET", "/api/livetv/guide?hours=6")
        if st == 200 and any(p.get("own") for p in g["programs"]):
            break
        time.sleep(0.5)
    js = jf_ctl("/_test/lue_virittimet", {})
    check("pohja: opas haettu, Jellyfinissä kaksi tallennuskanavaa", len(js["kanavat"]) == 2 and any(p.get("own") for p in (g or {}).get("programs", [])), js)

    with sync_playwright() as p:
        browser = p.chromium.launch()

        print("T2. Opas ja tallennus")
        jctx, j, jerr = kirjaudu(browser, "testi-sub-onni", "Onni Testi", ["role-user"])
        j.goto(BASE + "/tv?nakyma=opas")
        g = j.request.get(BASE + "/api/livetv/guide?hours=6").json()
        nyt = time.time()
        tulevat = [x for x in g["programs"] if x.get("own") and x["channelId"] == uutiset and x.get("recordable")
                   and datetime.fromisoformat(x["start"].replace("Z", "+00:00")).timestamp() > nyt + 60]
        check("oppaassa tallennettavia omia ohjelmia", len(tulevat) >= 1, [x["name"] for x in g["programs"] if x.get("own")][:4])
        nimi = tulevat[0]["name"]
        solu = j.locator("button.prog", has_text=nimi).first
        expect(solu).to_be_visible(timeout=10000)
        solu.click()
        sheet = j.locator("dialog[open]")
        expect(sheet).to_be_visible(timeout=5000)
        nappi = sheet.get_by_role("button", name="Tallenna", exact=True)
        check("tiedoissa Tallenna ja Tallenna sarja (1.12.0)", nappi.count() == 1 and sheet.get_by_role("button", name="Tallenna sarja").count() == 1, sheet.inner_text()[:300])
        shot(j, "tallennus_1_tiedot")
        nappi.click()
        expect(sheet).to_contain_text("Tallennus ajastettu", timeout=10000)
        check("Peru tallennus -nappi", sheet.get_by_role("button", name="Peru tallennus", exact=True).count() == 1, sheet.inner_text()[:300])
        shot(j, "tallennus_2_ajastettu")
        j.keyboard.press("Escape")
        expect(j.locator("button.prog.rec", has_text=nimi).first).to_be_visible(timeout=5000)
        shot(j, "tallennus_3_ruudukko")
        t = j.request.get(BASE + "/api/livetv/timers").json()["timers"]
        check("ajastuslistassa oma kanava", any(x["channelId"] == uutiset.replace("-", "") and x["own"] for x in t), t)
        j.locator("button.prog.rec", has_text=nimi).first.click()
        sheet.get_by_role("button", name="Peru tallennus", exact=True).click()
        expect(sheet.get_by_role("button", name="Tallenna", exact=True)).to_be_visible(timeout=10000)
        check("peruutettu", j.request.get(BASE + "/api/livetv/timers").json()["timers"] == [])
        j.keyboard.press("Escape")

        print("T2b. Sarjan tallennus (1.12.0)")
        j.locator("button.prog", has_text=nimi).first.click()
        sheet = j.locator("dialog[open]")
        expect(sheet).to_be_visible(timeout=5000)
        sarja = sheet.get_by_role("button", name="Tallenna sarja")
        check("omalla ohjelmalla Tallenna sarja", sarja.count() == 1, sheet.inner_text()[:300])
        sarja.click()
        expect(sheet.get_by_role("button", name="Peru sarjan tallennus")).to_be_visible(timeout=10000)
        shot(j, "tallennus_5_sarja")
        st = j.request.get(BASE + "/api/livetv/timers").json()
        check("ajastuslistassa sarja", any(x.get("own") and x["name"] == nimi for x in st["seriesTimers"]), st["seriesTimers"])
        j.keyboard.press("Escape")
        j.goto(BASE + "/tv?nakyma=tallenteet")
        expect(j.get_by_text("Tallennettavat sarjat")).to_be_visible(timeout=10000)
        shot(j, "tallennus_6_sarjat_listassa")
        j.locator("ul.timers li", has_text=nimi).get_by_role("button", name="Peru sarjan tallennus").click()
        j.wait_for_timeout(1500)
        check("sarja peruttu listasta", j.request.get(BASE + "/api/livetv/timers").json()["seriesTimers"] == [])

        print("T3. Toinen tili")
        actx, a, aerr = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        a.goto(BASE + "/tv?nakyma=opas")
        a.wait_for_timeout(1500)
        check("toisen tilin oppaassa ei Onnin ohjelmia", a.locator("button.prog", has_text=nimi).count() == 0)

        print("T4. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, device_scale_factor=2, is_mobile=True, has_touch=True,
                                   storage_state=jctx.storage_state())
        ph = pctx.new_page()
        ph.goto(BASE + "/tv?nakyma=opas")
        solu = ph.locator("button.prog", has_text=nimi).first
        expect(solu).to_be_attached(timeout=10000)
        solu.scroll_into_view_if_needed()
        solu.click()
        sheet = ph.locator("dialog[open]")
        expect(sheet).to_be_visible(timeout=5000)
        ph.wait_for_timeout(500)
        ph.screenshot(path=os.path.join(OUT, "tallennus_4_puhelin.png"))
        nappi = sheet.get_by_role("button", name=re.compile("^(Tallenna|Record)$"))
        bb = nappi.bounding_box(timeout=5000) if nappi.count() else None
        check("Tallenna-nappi näkyy puhelimessa", bb is not None and bb["x"] >= 0 and bb["x"] + bb["width"] <= 390, (bb, sheet.inner_text()[:300]))
        # Kirjautumisen ensimmäinen /api/me ennen istuntoa = 401 (kaikissa e2e-testeissä).
        virheet = [e for e in jerr + aerr if "401" not in e]
        check("ei selainvirheitä", not virheet, virheet)
        browser.close()

    print("OK" if not FAILS else f"VIRHEITÄ: {len(FAILS)}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
