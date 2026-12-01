#!/usr/bin/env python3
"""Etätoiston lupakysely selaimessa (beta.55, A-vaihe 1).

  P1. Hannu (toinen tili) näkee Ainon Media-television valintaikkunassa samassa verkossa
  P2. Aloita toisto → "Odotetaan televisiota…" ; televisio hylkää → ilmoitus "Toistoa ei hyväksytty televisiossa."
  P3. Ei vastausta (DEPLEX_TV_LUPA_S=2) → "Televisiossa ei vastattu ajoissa."
  P4. Salli aina → toisto alkaa, kaukosäädin näkyy
  P5. Ainon Asetukset → Laitteet: "Saa toistaa kysymättä: Hannu Testi" → Peru → rivi poistuu
Ajetaan ympäristössä DEPLEX_TV_PRESENT_S=3, DEPLEX_TV_LUPA_S=2. Kuvakaappaukset ensimmäisen argumentin hakemistoon.
"""
import hashlib
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import oidc_ctl  # noqa: E402
from etatoisto_testi import HOME_TV, TestiTv, tv  # noqa: E402

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"), full_page=False)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def kirjaudu(browser, sub, name, groups, pin, errors):
    oidc_ctl("/_test/user", {"user": {"sub": sub, "name": name, "groups": groups}, "reset_sso": True})
    ctx = browser.new_context(viewport={"width": 1280, "height": 860}, locale="fi-FI", extra_http_headers={"X-Real-Ip": "10.20.1.12"})
    page = ctx.new_page()
    page.on("console", lambda m: m.type == "error" and "Failed to load resource" not in m.text and errors.append(m.text))
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on("dialog", lambda d: d.accept())
    page.goto(BASE + "/auth/login?provider=oidc")  # Deplex: suoraan OIDC-kirjautumiseen
    expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
    enter_pin(page, pin)
    enter_pin(page, pin)
    expect(page.locator("section.hero")).to_be_visible(timeout=15000)
    return ctx, page


def lupa(tvapp, timeout=8):
    for _ in range(10):
        c = tvapp.next(timeout=timeout)
        if c is None or c.get("tyyppi") == "lupa":
            return c
    return None


def main():
    errors = []
    m1 = gid("m1")
    with sync_playwright() as p:
        browser = p.chromium.launch()
        nctx, n = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"], "2468", errors)
        me = n.request.get(BASE + "/api/me").json()
        hdr = {"X-CSRF-Token": me["csrf"], "Origin": BASE}
        st, js = tv("POST", "/api/laite/pariliitos", {"name": "Olohuoneen TV"})
        r = n.request.post(BASE + "/api/laite/hyvaksy", headers=hdr, data={"code": js["code"], "approve": True})
        st, tok = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]})
        token, dev = tok["token"], tok["deviceId"]
        check("Ainon televisio liitetty", r.status == 200 and token, r.status)
        tvapp = TestiTv(token, ip=HOME_TV)
        tvapp.start()

        hctx, h = kirjaudu(browser, "testi-sub-hannu", "Hannu Testi", ["role-user"], "1357", errors)

        print("P1. Hannu näkee television")
        h.goto(BASE + f"/kohde/{m1}")
        expect(h.locator("h1#otsikko")).to_be_visible(timeout=10000)
        h.get_by_role("button", name="Telkkariin").first.click()
        picker = h.locator("dialog.picker[open]")
        row = picker.locator("li", has_text="Olohuoneen TV")
        expect(row).to_be_visible(timeout=8000)
        check("Ainon Media-televisio Hannun listalla", "Deplex-sovellus televisiossa" in row.inner_text(), row.inner_text())

        print("P2. Hylkää")
        row.get_by_role("button", name="Aloita toisto").click()
        odottaa = row.locator("[data-odottaa]")
        expect(odottaa).to_be_visible(timeout=5000)
        check("odotusteksti", "Jos televisio kysyy lupaa" in odottaa.inner_text(), odottaa.inner_text())
        shot(h, "beta55-odottaa")
        c = lupa(tvapp)
        check("lupakysely televisioon Hannun nimellä", c and c["pyytaja"] == "Hannu Testi" and c["aina"] is True, c)
        tv("POST", "/api/laite/lupa", {"id": c["id"], "vastaus": "hylkaa"}, token=token)
        virhe = picker.locator("[data-cast-virhe]")
        expect(virhe).to_be_visible(timeout=8000)
        check("ilmoitus: hylätty", virhe.inner_text().strip() == "Toistoa ei hyväksytty televisiossa.", virhe.inner_text())
        shot(h, "beta55-hylatty")

        print("P3. Ei vastausta")
        row.get_by_role("button", name="Aloita toisto").click()
        c = lupa(tvapp)
        expect(picker.locator("[data-cast-virhe='noAnswer']")).to_be_visible(timeout=10000)
        check("ilmoitus: ei vastattu", "ei vastattu ajoissa" in picker.locator("[data-cast-virhe]").inner_text(),
              picker.locator("[data-cast-virhe]").inner_text())

        print("P4. Salli aina")
        row.get_by_role("button", name="Aloita toisto").click()
        c = lupa(tvapp)
        tv("POST", "/api/laite/lupa", {"id": c["id"], "vastaus": "aina"}, token=token)
        cmd = tvapp.next(timeout=8)
        while cmd and cmd.get("tyyppi") != "toista":
            cmd = tvapp.next(timeout=8)
        check("toistokomento televisioon", cmd and cmd["itemId"] == m1 and cmd["pyytaja"] == "Hannu Testi", cmd)
        expect(h.locator("dialog.picker[open]")).to_have_count(0, timeout=8000)
        check("valintaikkuna sulkeutui", True)
        shot(h, "beta55-hyvaksytty")

        print("P5. Luvan peruminen")
        n.goto(BASE + "/asetukset?osio=profiilit")
        rivi = n.locator(f"li[data-laite='{dev}']")
        expect(rivi).to_be_visible(timeout=10000)
        luparivi = rivi.locator("[data-lupa]")
        expect(luparivi).to_be_visible(timeout=5000)
        check("Laitteet: Saa toistaa kysymättä: Hannu Testi", "Saa toistaa kysymättä: Hannu Testi" in luparivi.inner_text(), luparivi.inner_text())
        shot(n, "beta55-luvat")
        luparivi.locator("[data-peru-lupa]").click()
        expect(rivi.locator("[data-lupa]")).to_have_count(0, timeout=8000)
        check("lupa peruttu", True)

        tvapp.stop()
        real = [e for e in errors if "401" not in e and "favicon" not in e and "403" not in e]
        check("ei JavaScript-virheitä", not real, real)
        browser.close()

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Lupakysely selaimessa OK")


if __name__ == "__main__":
    main()
