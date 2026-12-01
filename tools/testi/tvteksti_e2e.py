#!/usr/bin/env python3
"""Antennikanavan tekstitysvalinta selaimessa (beta.64, päätös 11.11.2026, A2).

  E1. MTV3: tekstitys pyydetään oletuksena; valikossa "Ei tekstitystä" ja "Suomi" (valittuna) sekä huomautus
  E2. "Ei tekstitystä": lähetys avataan uudelleen ilman tekstitystä, valinta jää muistiin profiilille
  E3. Sivun lataus uudelleen: muistettu valinta (ei tekstitystä) pyydetään suoraan
  E4. "Suomi": lähetys avataan uudelleen tekstityksellä
  E5. Nelonen (ei tekstityskanavaa): ei tekstityspainiketta; Ylen kanavalla Ylen omat raidat ilman huomautusta
  E6. Tekstitetty lähetys ei aukea: kanava toistuu ilman tekstitystä ja valikko kertoo syyn
  E7. Puhelimen leveys; ei konsolivirheitä
"""
import json
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import channel_gid, jf_ctl  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
TOISTUU = "() => { const v = document.querySelector('video'); return v && v.currentTime > 1 && !v.paused; }"


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, a, virheet = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        profiili = a.evaluate("fetch('/api/me').then(r => r.json()).then(m => m.profile.id)")
        pyynnot = []

        def kirjaa(req):
            if req.method == "POST" and "/api/livetv/play/" in req.url:
                pyynnot.append(json.loads(req.post_data or "{}").get("subtitles"))

        a.on("request", kirjaa)
        muisti = f"localStorage.getItem('media.tvteksti.{profiili}')"

        def avaa(kanava):
            a.goto(BASE + f"/tv/{channel_gid(kanava)}")
            a.wait_for_function(TOISTUU, timeout=30000)
            a.mouse.move(600, 400)

        def valikko():
            a.mouse.move(610, 410)
            nappi = a.locator("[data-menu=subs]")
            expect(nappi).to_be_visible(timeout=8000)
            nappi.click()
            m = a.locator(".menu[role=menu]")
            expect(m).to_be_visible(timeout=5000)
            return m

        print("E1. Oletus ja valikko")
        avaa("mtv3")
        check("tekstitys pyydetään oletuksena", pyynnot[-1] is True, pyynnot)
        expect(a.locator("[data-menu=subs]")).to_be_visible(timeout=8000)
        check("tekstityspainike näyttää tekstityksen olevan päällä", "on" in (a.locator("[data-menu=subs]").get_attribute("class") or ""))
        m = valikko()
        rivit = [r.inner_text().strip() for r in m.locator("button").all()]
        check("valikossa Ei tekstitystä ja Suomi", rivit == ["Ei tekstitystä", "Suomi"], rivit)
        check("Suomi valittuna", m.locator("button[aria-checked=true]").inner_text().strip() == "Suomi")
        check("huomautus: vaihto avaa lähetyksen uudelleen", "uudelleen" in m.locator("[data-teksti-huomio]").inner_text())
        shot(a, "beta64_tekstitysvalikko")

        print("E2. Ei tekstitystä")
        n = len(pyynnot)
        m.locator("button", has_text="Ei tekstitystä").click()
        a.wait_for_function(f"() => {muisti} === '0'", timeout=5000)
        a.wait_for_function(TOISTUU, timeout=30000)
        check("lähetys avattiin uudelleen ilman tekstitystä", len(pyynnot) == n + 1 and pyynnot[-1] is False, pyynnot)
        a.mouse.move(600, 420)
        check("painike ei enää korostettu", "on" not in (a.locator("[data-menu=subs]").get_attribute("class") or "").split())
        m = valikko()
        check("Ei tekstitystä valittuna", m.locator("button[aria-checked=true]").inner_text().strip() == "Ei tekstitystä")
        n = len(pyynnot)
        m.locator("button", has_text="Ei tekstitystä").click()
        a.wait_for_timeout(600)
        check("sama valinta ei avaa lähetystä uudelleen", len(pyynnot) == n, pyynnot)

        print("E3. Muistettu valinta")
        avaa("mtv3")
        check("muistettu valinta pyydetään suoraan", pyynnot[-1] is False, pyynnot)

        print("E4. Suomi")
        m = valikko()
        n = len(pyynnot)
        m.locator("button", has_text="Suomi").click()
        a.wait_for_function(f"() => {muisti} === '1'", timeout=5000)
        a.wait_for_function(TOISTUU, timeout=30000)
        check("lähetys avattiin uudelleen tekstityksellä", len(pyynnot) == n + 1 and pyynnot[-1] is True, pyynnot)

        print("E5. Muut kanavat")
        avaa("nelonen")
        a.wait_for_timeout(500)
        check("Nelosella ei tekstityspainiketta", a.locator("[data-menu=subs]").count() == 0)
        avaa("tv1")
        m = valikko()
        check("Ylen kanavalla Ylen omat raidat ilman huomautusta", m.locator("button").count() >= 2 and m.locator("[data-teksti-huomio]").count() == 0,
              [r.inner_text() for r in m.locator("button").all()])

        print("E6. Tekstitetty lähetys ei aukea")
        jf_ctl("/_test/livetv/teksti-rikki", {"on": True})
        avaa("mtv3")
        m = valikko()
        check("kanava toistuu, Ei tekstitystä valittuna", m.locator("button[aria-checked=true]").inner_text().strip() == "Ei tekstitystä")
        check("valikko kertoo, ettei tekstitys ole saatavilla", "ei ole juuri nyt saatavilla" in m.locator("[data-teksti-huomio]").inner_text(), m.locator("[data-teksti-huomio]").inner_text())
        check("muistettu valinta ei muuttunut", a.evaluate(muisti) == "1")
        jf_ctl("/_test/livetv/teksti-rikki", {"on": False})

        print("E7. Puhelimen leveys")
        a.set_viewport_size({"width": 390, "height": 780})
        avaa("mtv3")
        a.mouse.move(200, 300)
        m = valikko()
        laatikko = m.bounding_box()
        check("valikko mahtuu ruutuun", laatikko and laatikko["x"] >= 0 and laatikko["x"] + laatikko["width"] <= 390, laatikko)
        shot(a, "beta64_tekstitysvalikko_puhelin")
        # Kirjautumista edeltävä 401 (/api/me) kuuluu asiaan, kuten muissakin selaintesteissä.
        oikeat = [e for e in virheet if "401 (Unauthorized)" not in e]
        check("ei konsolivirheitä", not oikeat, oikeat[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Antennikanavan tekstitysvalinta OK")


if __name__ == "__main__":
    main()
