#!/usr/bin/env python3
"""Profiilin avaus pääsyavaimella selaimessa (beta.58; päätös 10.11.2026, valinta B).

Chromiumin virtuaalinen todentaja (CDP WebAuthn, käyttäjä vahvistettu = biometria) jäljittelee Face ID:tä.
  E1. Asetukset → Profiili: "Face ID ja sormenjälki" -kohta, ei avaimia; Lisää tälle laitteelle → avain listalla
  E2. Profiilivalinta: PIN-ikkunassa "Avaa Face ID:llä tai sormenjäljellä" → profiili aukeaa ilman PIN-koodia
  E3. Perutus (todentaja ei vahvista): PIN-näppäimistö jää käyttöön, PIN avaa
  E4. Avaimen poisto → painike katoaa profiilivalinnasta
  E5. Ei JavaScript-virheitä
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def picker(page):
    page.locator("header button.who").click()
    page.get_by_role("menuitem", name="Vaihda profiilia").click()
    expect(page.get_by_role("heading", name="Valitse profiili")).to_be_visible(timeout=8000)


def main():
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        cdp = ctx.new_cdp_session(page)
        cdp.send("WebAuthn.enable")
        auth = cdp.send("WebAuthn.addVirtualAuthenticator", {"options": {
            "protocol": "ctap2", "transport": "internal", "hasResidentKey": True,
            "hasUserVerification": True, "isUserVerified": True, "automaticPresenceSimulation": True}})["authenticatorId"]

        page.goto(BASE + "/")
        page.get_by_role("button", name="Kirjaudu sisään").click()
        errors.clear()  # ennen kirjautumista /api/me → 401 on odotettu
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)

        print("E1. Avaimen lisäys asetuksista")
        page.goto(BASE + "/asetukset?osio=turvallisuus")  # beta.59: Kirjautuminen ja turvallisuus
        page.wait_for_load_state("networkidle")
        osio = page.locator("[data-avaimet]")
        expect(osio).to_be_visible(timeout=8000)
        check("osio näkyy, ei avaimia", "Ei vielä pääsyavaimia" in osio.inner_text())
        page.wait_for_timeout(500)  # haaste valmiiksi (Safari-malli)
        osio.locator("[data-lisaa-avain]").click()
        expect(osio.locator("li[data-avain]")).to_have_count(1, timeout=8000)
        check("avain listalla (laitteen nimi)", osio.locator("li[data-avain]").first.inner_text().startswith(("Linux", "Mac", "Windows", "Pääsyavain")),
              osio.locator("li[data-avain]").first.inner_text())
        creds = cdp.send("WebAuthn.getCredentials", {"authenticatorId": auth})["credentials"]
        check("todentajalla yksi avain, rpId localhost", len(creds) == 1 and creds[0].get("rpId") == "localhost", creds)
        osio.screenshot(path=os.path.join(OUT, "E1-avain-lisatty.png"))

        print("E2. Avaus profiilivalinnassa")
        page.goto(BASE + "/")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        picker(page)
        page.locator("main.picker li button").first.click()
        nappi = page.locator("[data-avaa-avaimella]")
        expect(nappi).to_be_visible(timeout=8000)
        page.wait_for_timeout(500)
        page.screenshot(path=os.path.join(OUT, "E2-avaa-avaimella.png"))
        nappi.click()
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        check("profiili aukesi pääsyavaimella", True)
        me = page.evaluate("fetch('/api/me').then(r => r.json())")
        check("PIN tuore avauksen jälkeen", me.get("pinFresh") is True, me)

        print("E3. Perutus ja PIN varalla")
        cdp.send("WebAuthn.setUserVerified", {"authenticatorId": auth, "isUserVerified": False})
        picker(page)
        page.locator("main.picker li button").first.click()
        expect(page.locator("[data-avaa-avaimella]")).to_be_visible(timeout=8000)
        page.wait_for_timeout(500)
        page.locator("[data-avaa-avaimella]").click()
        page.wait_for_timeout(1500)
        check("ilman vahvistusta profiili ei aukea", page.locator("section.hero").count() == 0)
        # Vahvistamaton kysely = selaimen peruutus (NotAllowedError): ei virheilmoitusta, PIN-näppäimistö käytössä.
        check("perutus ei näytä virhettä", page.get_by_text("Avaus ei onnistunut").count() == 0)
        page.screenshot(path=os.path.join(OUT, "E3-avaus-ei-onnistunut.png"))
        for d in "2468":
            page.get_by_role("button", name=f"Numero {d}").click()
        page.get_by_role("button", name="Vahvista").click()
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        check("PIN avaa edelleen", True)
        cdp.send("WebAuthn.setUserVerified", {"authenticatorId": auth, "isUserVerified": True})

        print("E4. Poisto")
        page.goto(BASE + "/asetukset?osio=turvallisuus")  # beta.59: Kirjautuminen ja turvallisuus
        page.wait_for_load_state("networkidle")
        osio = page.locator("[data-avaimet]")
        osio.locator("li[data-avain] button").first.click()
        expect(osio.locator("li[data-avain]")).to_have_count(0, timeout=8000)
        page.goto(BASE + "/")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        picker(page)
        page.locator("main.picker li button").first.click()
        expect(page.get_by_text("Syötä PIN-koodi").first).to_be_visible(timeout=8000)
        check("painike poistui avaimen mukana", page.locator("[data-avaa-avaimella]").count() == 0)

        print("E5. Virheet")
        # Peruttu WebAuthn-kysely ei ole sivun virhe; muut konsolivirheet ovat.
        muut = [e for e in errors if "NotAllowedError" not in e]
        check("ei JavaScript-virheitä", not muut, muut)
        browser.close()

    print(f"\nTulos: {'kaikki OK' if not FAILS else str(len(FAILS)) + ' virhettä: ' + ', '.join(FAILS)}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
