#!/usr/bin/env python3
"""Kioskitila selaimessa (beta.52, päätös 9.11.2026): Asetukset → Profiilit ja laitteet.

  E1. Liitä televisio koodilla -kenttä vie hyväksyntäsivulle koodi valmiina; hyväksyntä liittää television
  E2. Kioskitilaan-nappi (vahvistus) → merkki "Kioski" ja profiilin nimi; vanha TV-versio ei saa nappia
  E3. Pääkäyttäjän Liitetyt laitteet: kaikkien tilien televisiot, viritintila, Pois kioskista toimii
  E4. Puhelimen leveys: ei vaakavieritystä; ei JS-virheitä
Aja puhtaalla kannalla: python3 tools/testi/kioski_e2e.py [kuvakaappaushakemisto]
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from playwright.sync_api import expect, sync_playwright  # noqa: E402
from api_testi import CORE, oidc_ctl, request  # noqa: E402
from jatko_e2e import BASE, FAILS, check, enter_pin, shot  # noqa: E402

UA44 = "MediaTV/0.1.0-beta.44 (Android 9; testi)"
UA43 = "MediaTV/0.1.0-beta.43 (Android 9; testi)"


def tv(path, body, ua=UA44):
    h = {"Accept": "application/json", "X-Real-Ip": "203.0.113.9", "User-Agent": ua}
    st, _, raw = request(CORE, "POST", path, h, body)
    return st, json.loads(raw) if raw else None


def hyvaksy(page, koodi):
    """Liitä televisio koodilla -kentästä hyväksyntään."""
    page.goto(BASE + "/asetukset?osio=profiilit")
    form = page.locator("form[data-liita-koodilla]")
    expect(form).to_be_visible(timeout=10000)
    form.locator("input").fill(koodi)
    form.get_by_role("button").click()
    page.wait_for_url("**/liita**", timeout=10000)
    expect(page.get_by_role("button", name="Hyväksy")).to_be_visible(timeout=10000)
    page.get_by_role("button", name="Hyväksy").click()
    page.wait_for_timeout(800)


def main():
    errors = []
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "groups": ["role-admin"]}, "reset_sso": True})
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1280, "height": 900}, locale="fi-FI", extra_http_headers={"X-Real-Ip": "203.0.113.20"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and "Failed to load resource" not in m.text and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("dialog", lambda d: d.accept())
        page.goto(BASE + "/auth/login?provider=oidc")  # Deplex: suoraan OIDC-kirjautumiseen
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=15000)

        # 0.33.1: kioskin selitys ei näy ennen kuin listassa on televisio, johon kioskin voi kytkeä.
        page.goto(BASE + "/asetukset?osio=perhe&kohta=laitteet")
        expect(page.get_by_role("heading", name="Omat laitteet", exact=True)).to_be_visible(timeout=10000)
        check("ilman laitteita ei kioskin selitystä", page.locator("[data-kioski-selitys]").count() == 0)
        check("pääylläpitäjän kortti: Kaikkien tilien laitteet", page.get_by_role("heading", name="Kaikkien tilien laitteet", exact=True).count() == 1)

        print("E1. Liitä koodilla")
        st, pa = tv("/api/laite/pariliitos", {"name": "Mökin TV"})
        hyvaksy(page, pa["code"])
        st, ta = tv("/api/laite/pariliitos/tila", {"poll": pa["poll"]})
        check("koodi asetuksista → hyväksyntä → televisio liitetty", st == 200 and ta.get("token"), (st, ta))
        st, pv = tv("/api/laite/pariliitos", {"name": "Vanha TV"}, ua=UA43)
        hyvaksy(page, pv["code"])
        tv("/api/laite/pariliitos/tila", {"poll": pv["poll"]}, ua=UA43)

        print("E2. Kioskitilaan")
        page.goto(BASE + "/asetukset?osio=profiilit")
        rivi = page.locator(f"li[data-laite='{ta['deviceId']}']")
        expect(rivi).to_be_visible(timeout=10000)
        check("TV-versio näkyy", "TV beta.44" in rivi.inner_text(), rivi.inner_text())
        check("kioskin selitys näkyy, kun listassa on kioskiin kelpaava televisio", page.locator("[data-kioski-selitys]").count() == 1)
        vanha = page.locator("ul.devices li", has_text="Vanha TV")
        check("vanhalla TV:llä ei kioskinappia, ohje päivityksestä",
              vanha.locator("[data-kioski-paalle]").count() == 0 and "beta.44" in vanha.inner_text(), vanha.inner_text())
        rivi.locator("[data-kioski-paalle]").click()
        expect(rivi.locator("[data-kioski]")).to_be_visible(timeout=10000)
        check("merkki Kioski ja profiili", "Kioski" in rivi.inner_text() and "Suora TV profiililla" in rivi.inner_text(), rivi.inner_text())
        check("Pois kioskista -nappi", rivi.locator("[data-kioski-pois]").count() == 1)
        shot(page, "E2_laitteet")

        print("E3. Liitetyt laitteet (pääkäyttäjä)")
        lt = page.locator("section[data-liitetyt]")
        expect(lt).to_be_visible(timeout=10000)
        l1 = lt.locator(f"li[data-liitetty='{ta['deviceId']}']")
        expect(l1.locator(".badge")).to_have_text("Kioski", timeout=10000)
        check("Mökin TV ja tili; lista päivittyi omasta kytkennästä", "Aino Testi" in l1.inner_text() and l1.locator(".badge").count() == 1, l1.inner_text())
        check("viritintila 0/2", "0/2" in lt.locator("[data-virittimet]").inner_text(), lt.locator("[data-virittimet]").inner_text())
        l1.get_by_role("button", name="Pois kioskista").click()
        expect(lt.get_by_role("status")).to_contain_text("ei ole enää kioskitilassa", timeout=10000)
        rivi = page.locator(f"li[data-laite='{ta['deviceId']}']")
        expect(rivi.locator("[data-kioski]")).to_have_count(0, timeout=10000)
        check("oma lista päivittyi ilman sivun latausta", rivi.locator("[data-kioski-paalle]").count() == 1, rivi.inner_text())
        shot(page, "E3_liitetyt")

        print("E4. Puhelin")
        mob = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                  extra_http_headers={"X-Real-Ip": "203.0.113.20"})
        mp = mob.new_page()
        mp.on("pageerror", lambda e: errors.append(str(e)))
        mp.goto(BASE + "/asetukset?osio=profiilit")
        expect(mp.locator("section[data-liitetyt]")).to_be_visible(timeout=15000)
        leveys = mp.evaluate("document.documentElement.scrollWidth")
        check("ei vaakavieritystä 390 px:llä", leveys <= 390, leveys)
        shot(mp, "E4_puhelin")
        check("ei JS-virheitä", not errors, errors)
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kioskitila selaimessa toimii.")


if __name__ == "__main__":
    main()
