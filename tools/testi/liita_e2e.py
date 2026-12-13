#!/usr/bin/env python3
"""Hyväksyntäsivu /liita ja Laitteet-asetukset selaimessa (beta.10).

Puhelimen koko näytöllä: QR-osoite → kirjautuminen → koodi valmiina → Hyväksy → televisio
noutaa tunnisteen; asetuksissa laite näkyy ja sen voi poistaa. Lisäksi väärä koodi ja
vanha kirjautuminen (Hyväksy-nappi ohjaa uudelleenkirjautumiseen ja takaisin).
"""
import json
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, ohita_velho, oidc_ctl, request  # noqa: E402

BASE = "http://localhost:8080"
KUVAT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"


def tv_start(name):
    st, _, raw = request(CORE, "POST", "/api/laite/pariliitos", {"Accept": "application/json", "X-Real-Ip": "203.0.113.20"}, {"name": name})
    return json.loads(raw)


def tv_poll(p):
    st, _, raw = request(CORE, "POST", "/api/laite/pariliitos/tila", {"Accept": "application/json"}, {"poll": p})
    return st, json.loads(raw)


def main():
    os.makedirs(KUVAT, exist_ok=True)
    ohita_velho()  # J6: QR-osoite kirjautumattomana näyttää kirjautumissivun, ei asennusvelhoa
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "groups": ["role-admin"]}, "reset_sso": True})
    errors = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch()
        ctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", device_scale_factor=2, is_mobile=True, has_touch=True)
        page = ctx.new_page()
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))

        print("E1. QR-osoite kirjautumattomana")
        p = tv_start("Olohuoneen TV")
        url = p["url"]
        page.goto(url)
        expect(page.get_by_role("button", name="Kirjaudu sisään")).to_be_visible()
        page.get_by_role("button", name="Kirjaudu sisään").click()  # J6: painike säilyttää paluuosoitteen (koodi)
        expect(page.get_by_role("heading", name="Hyväksytäänkö laite?")).to_be_visible(timeout=10000)
        check("kirjautumisen jälkeen hyväksyntäsivu ilman profiilivalintaa", "/liita?koodi=" in page.url, page.url)
        check("laitteen nimi esitäytetty", page.get_by_label("Laitteen nimi").input_value() == "Olohuoneen TV")
        page.screenshot(path=f"{KUVAT}/liita-01-hyvaksynta.png")
        page.get_by_label("Laitteen nimi").fill("Olohuone")
        page.get_by_role("button", name="Hyväksy", exact=True).click()
        expect(page.get_by_text("Olohuone on liitetty")).to_be_visible()
        check("koodi poistui osoiteriviltä", page.url.endswith("/liita"), page.url)
        page.screenshot(path=f"{KUVAT}/liita-02-valmis.png")
        st, js = tv_poll(p["poll"])
        check("televisio sai tunnisteen", st == 200 and js["name"] == "Olohuone", (st, js))

        print("E2. Väärä koodi")
        page.goto(BASE + "/liita")
        page.get_by_label("Koodi").fill("ABCD-EFGH")
        page.get_by_role("button", name="Jatka").click()
        expect(page.get_by_role("alert")).to_contain_text("Koodia ei löytynyt")
        page.screenshot(path=f"{KUVAT}/liita-03-vaara-koodi.png")

        print("E3. Vanha kirjautuminen → uudelleenkirjautuminen ja takaisin")
        oidc_ctl("/_test/user", {"age_sso": 3600})
        ctx2 = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", is_mobile=True, has_touch=True)
        page2 = ctx2.new_page()
        p2 = tv_start("Keittiön TV")
        page2.goto(p2["url"])
        page2.get_by_role("button", name="Kirjaudu sisään").click()  # J6: painike säilyttää paluuosoitteen (koodi)
        expect(page2.get_by_role("button", name="Kirjaudu ja hyväksy")).to_be_visible(timeout=10000)
        page2.screenshot(path=f"{KUVAT}/liita-04-uudelleenkirjautuminen.png")
        page2.get_by_role("button", name="Kirjaudu ja hyväksy").click()
        expect(page2.get_by_role("button", name="Hyväksy", exact=True)).to_be_visible(timeout=10000)
        page2.get_by_role("button", name="Hyväksy", exact=True).click()
        expect(page2.get_by_text("on liitetty")).to_be_visible()
        st, js = tv_poll(p2["poll"])
        check("uudelleenkirjautumisen jälkeen hyväksytty", st == 200, (st, js))

        print("E4. Laitteet asetuksissa")
        # Pääprofiili ja sen PIN rajapinnan kautta (profiilivalinnan käyttöliittymä on testattu e2e_testi.py:ssä).
        me = page.request.get(BASE + "/api/me").json()
        h = {"X-CSRF-Token": me["csrf"], "Origin": BASE}
        r = page.request.post(BASE + "/api/session/profile", data={"profileId": me["ownerId"]}, headers=h)
        r2 = page.request.post(BASE + f"/api/profiles/{me['ownerId']}/pin", data={"pin": "2468"}, headers=h)
        check("pääprofiili auki ja PIN asetettu", r.ok and r2.ok, (r.status, r2.status))
        page.goto(BASE + "/asetukset?osio=profiilit")  # beta.33: Profiilit ja laitteet -välilehti
        expect(page.get_by_role("heading", name="Omat laitteet", exact=True)).to_be_visible(timeout=10000)
        expect(page.locator("ul.devices strong")).to_have_count(2)
        names = page.locator("ul.devices strong").all_inner_texts()
        check("asetuksissa molemmat laitteet", sorted(names) == ["Keittiön TV", "Olohuone"], names)
        page.locator("section[aria-labelledby=laitteet]").screenshot(path=f"{KUVAT}/liita-05-laitteet.png")
        page.once("dialog", lambda d: d.accept())
        page.locator("ul.devices li", has_text="Keittiön TV").get_by_role("button", name="Poista").click()
        expect(page.locator("ul.devices strong")).to_have_count(1)
        check("laite poistettu asetuksista", page.locator("ul.devices strong").all_inner_texts() == ["Olohuone"])
        browser.close()

    # Odotetut: 401 ennen kirjautumista ja 404 tahallaan väärästä koodista.
    errors = [e for e in errors if not ("Failed to load resource" in e and ("401" in e or "404" in e))]
    check("ei selainvirheitä", not errors, errors[:3])
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Hyväksyntäsivu toimii.")


if __name__ == "__main__":
    main()
