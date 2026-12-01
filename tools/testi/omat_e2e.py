#!/usr/bin/env python3
"""Omat kanavat selaimessa (beta.27, 1.11.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  E1. Onni (role-user, pääprofiili): Suora TV → Omat kanavat -välilehti, listan lisäys, kanavien valinta,
      tila "Odottaa ylläpitäjän hyväksyntää" ja toistokokeen tulos; Nyt-näkymässä ei vielä omia kanavia
  E2. Aino (ylläpitäjä): Asetukset → Kanavalähteet, odottava palvelin pyytäjineen ja listoineen, hyväksyntä
  E3. Onni: Nyt-näkymässä Omat kanavat -otsikko ja kanavat; kanavan avaus toistaa läpivientinä
  E4. Puhelimen leveys: lisäyslomake ja listat yhdessä sarakkeessa
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import oidc_ctl, request  # noqa: E402

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []
LISTA = "http://localhost:9700/lista.m3u"


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"), full_page=True)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def kirjaudu(browser, sub, name, groups, matrix=None, viewport=(1440, 900)):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "email": f"{sub}@example.test", "groups": groups,
                                      "matrix_localpart": matrix}, "reset_sso": True})
    ctx = browser.new_context(viewport={"width": viewport[0], "height": viewport[1]}, locale="fi-FI",
                              extra_http_headers={"X-Real-Ip": "10.20.1.12"})
    page = ctx.new_page()
    errors = []
    page.on("console", lambda m: m.type == "error" and errors.append(m.text))
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(BASE + "/")
    page.goto(BASE + "/auth/login")  # J3: suoraan OIDC-kirjautumiseen (etusivu ohjaa asennukseen tai kirjautumissivulle)
    expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
    enter_pin(page, "2468")
    expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
    enter_pin(page, "2468")
    expect(page.locator("section.hero")).to_be_visible(timeout=10000)
    return ctx, page, errors


def main():
    request(("127.0.0.1", 9700), "POST", "/_test/reset", {}, {})
    with sync_playwright() as p:
        browser = p.chromium.launch()

        print("E1. Onni lisää listan ja valitsee kanavat")
        jctx, j, jerr = kirjaudu(browser, "testi-sub-onni", "Onni Testi", ["role-user"])
        j.goto(BASE + "/tv")
        tab = j.locator("[data-omat-valilehti]")
        expect(tab).to_be_visible(timeout=10000)
        check("Omat kanavat -välilehti pääprofiilille", tab.is_visible())
        tab.click()
        expect(j.locator("[data-omat]")).to_be_visible()
        j.locator("[data-omat-nimi]").fill("Testilista")
        j.locator("[data-omat-osoite]").fill(LISTA)
        j.locator("[data-omat-lisaa]").click()
        expect(j.locator("[data-omat-ilmoitus]")).to_contain_text("5 kanavaa, 3 ohitettu", timeout=10000)
        expect(j.locator("[data-omat-valinta]")).to_be_visible()
        check("valintalista avautui (5 kanavaa)", j.locator("[data-omat-ehdokas]").count() == 5)
        j.locator("[data-omat-ehdokas='0']").check()
        j.locator("[data-omat-ehdokas='1']").check()
        nappi = j.locator("[data-omat-lisaa-valitut]")
        check("nappi kertoo valittujen määrän", "(2)" in nappi.inner_text(), nappi.inner_text())
        nappi.click()
        expect(j.locator("[data-omat-kanava]")).to_have_count(2, timeout=15000)
        tilat = j.locator("[data-omat-tila]").all_inner_texts()
        check("tila: odottaa ylläpitäjän hyväksyntää", all("Odottaa" in x for x in tilat), tilat)
        check("toistokoe näkyy (Toistuu)", j.locator("[data-omat-kanava]").first.inner_text().count("Toistuu") == 1)
        j.locator("[data-omat-haku]").fill("urh")
        j.wait_for_timeout(500)
        check("haku rajaa valintalistan", j.locator("[data-omat-ehdokas]").count() == 1)
        shot(j, "omat_1_onni_odottaa")
        j.goto(BASE + "/tv")
        j.wait_for_timeout(800)
        check("Nyt-näkymässä ei vielä omia kanavia", j.locator("[data-omat-ryhma]").count() == 0)

        print("E2. Aino hyväksyy palvelimen")
        actx, a, aerr = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        a.goto(BASE + "/asetukset#kanavalahteet")
        osio = a.locator("[data-kanavalahteet]")
        expect(osio).to_be_visible(timeout=10000)
        kortti = a.locator("[data-lahde-palvelin='localhost']")
        expect(kortti).to_be_visible(timeout=10000)
        teksti = kortti.inner_text()
        check("odottava palvelin pyytäjineen, kanavineen ja listoineen", "Onni Testi" in teksti and "Testi Uutiset" in teksti
              and LISTA in teksti and "Odottaa" in teksti, teksti)
        shot(a, "omat_2_aino_kanavalahteet")
        kortti.locator("[data-lahde-hyvaksy]").click()
        expect(a.get_by_text("Palvelin hyväksytty.")).to_be_visible(timeout=10000)
        check("Ainolla ei ole omia kanavia (eri tili)", a.request.get(BASE + "/api/livetv/channels").json()["channels"][-1].get("own") is not True)

        print("E3. Onni katsoo omaa kanavaa")
        j.goto(BASE + "/tv")
        expect(j.locator("[data-omat-ryhma]")).to_be_visible(timeout=10000)
        check("Omat kanavat -otsikko ja kanavat Nyt-näkymässä", j.get_by_text("Testi Uutiset").count() >= 1
              and j.get_by_text("Testi Urheilu").count() >= 1)
        shot(j, "omat_3_onni_nyt")
        with j.expect_response(lambda r: "/api/livetv/play/" in r.url, timeout=15000) as resp:
            j.get_by_text("Testi Uutiset").first.click()
        js = resp.value.json()
        check("kanavan avaus toistaa läpivientinä", resp.value.status == 200 and js.get("mode") == "passthrough", js)
        j.wait_for_timeout(1500)
        shot(j, "omat_4_onni_toisto")
        j.goto(BASE + "/tv?nakyma=omat")
        expect(j.locator("[data-omat-tila='hyvaksytty']")).to_have_count(2, timeout=10000)

        print("E4. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=jctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + "/tv?nakyma=omat")
        expect(ph.locator("[data-omat]")).to_be_visible(timeout=10000)
        leveys = ph.evaluate("document.documentElement.scrollWidth")
        check("ei vaakavieritystä puhelimessa", leveys <= 390, leveys)
        shot(ph, "omat_5_puhelin")

        virheet = [e for e in jerr + aerr if "media-tv" not in e and "hls" not in e.lower() and "mediaerror" not in e.lower()
                   and "404" not in e and "401 (Unauthorized)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki omien kanavien selaintestit läpi.")


if __name__ == "__main__":
    main()
