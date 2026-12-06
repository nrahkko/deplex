#!/usr/bin/env python3
"""Pitkä kuvaus kohdesivulla (1.9.1, päätös 6.12.2026): kolme riviä ja "Lue lisää".

  D1. Pitkä kuvaus: rajattu kolmeen riviin, Lue lisää avaa koko tekstin ja Näytä vähemmän sulkee (puhelin ja kone)
  D2. Lyhyt kuvaus: ei painiketta
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import http.client
import json
import os
import sys

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []
PITKA = " ".join(["Saavutettuaan jälleen kerran mahtavan voiton taistelukentällä kenraali kutsutaan keisarin luo."] * 8)


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def ctl(port, method, path, body=None):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    c.request(method, path, body=json.dumps(body or {}).encode() if method == "POST" else None, headers={"Content-Type": "application/json"})
    r = c.getresponse()
    return json.loads(r.read() or b"null")


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def main():
    ctl(9200, "POST", "/_test/lisaa", {"avain": "kuvaus-pitka", "kentat": {"Name": "Pitkä kuvaus", "Type": "Movie", "Library": "Elokuvat",
                                                                          "ProductionYear": 2000, "Overview": PITKA}})
    ctl(9200, "POST", "/_test/lisaa", {"avain": "kuvaus-lyhyt", "kentat": {"Name": "Lyhyt kuvaus", "Type": "Movie", "Library": "Elokuvat",
                                                                          "ProductionYear": 2001, "Overview": "Lyhyt teksti."}})
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        for nimi, vp in (("kone", {"width": 1440, "height": 900}), ("puhelin", {"width": 390, "height": 844})):
            ctx = browser.new_context(viewport=vp, locale="fi-FI", extra_http_headers={"X-Real-Ip": "10.20.1.12"})
            page = ctx.new_page()
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.goto(BASE + "/")
            if nimi == "kone":
                page.goto(BASE + "/auth/login")  # Deplex J3: suoraan OIDC-kirjautumiseen
                expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
                enter_pin(page, "2468")
                expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
                enter_pin(page, "2468")
                expect(page.locator("section.hero")).to_be_visible(timeout=10000)
                state = ctx.storage_state()
            else:
                ctx.close()
                ctx = browser.new_context(viewport=vp, locale="fi-FI", storage_state=state, extra_http_headers={"X-Real-Ip": "10.20.1.12"})
                page = ctx.new_page()
                page.on("pageerror", lambda e: errors.append(str(e)))
            print(f"D1. Pitkä kuvaus ({nimi})")
            page.goto(BASE + f"/kohde/{gid('kuvaus-pitka')}")
            kuvaus = page.locator("[data-kuvaus]")
            expect(kuvaus).to_be_visible(timeout=15000)
            lue = page.locator("[data-kuvaus-lue]")
            expect(lue).to_be_visible(timeout=5000)
            rivit = page.evaluate("(() => { const e = document.querySelector('[data-kuvaus]'); return Math.round(e.clientHeight / parseFloat(getComputedStyle(e).lineHeight)); })()")
            check("kiinni: kolme riviä", rivit == 3, rivit)
            check("painike: Lue lisää", lue.inner_text() == "Lue lisää" and lue.get_attribute("aria-expanded") == "false", lue.inner_text())
            page.screenshot(path=os.path.join(OUT, f"v191-kuvaus-kiinni-{nimi}.png"))
            lue.click()
            expect(kuvaus).to_have_attribute("data-kuvaus", "auki")
            rivit2 = page.evaluate("(() => { const e = document.querySelector('[data-kuvaus]'); return Math.round(e.clientHeight / parseFloat(getComputedStyle(e).lineHeight)); })()")
            check("auki: koko teksti", rivit2 > 3 and lue.inner_text() == "Näytä vähemmän", (rivit2, lue.inner_text()))
            page.screenshot(path=os.path.join(OUT, f"v191-kuvaus-auki-{nimi}.png"))
            lue.click()
            expect(kuvaus).to_have_attribute("data-kuvaus", "kiinni")
            check("Näytä vähemmän sulkee", lue.inner_text() == "Lue lisää", lue.inner_text())
            print(f"D2. Lyhyt kuvaus ({nimi})")
            page.goto(BASE + f"/kohde/{gid('kuvaus-lyhyt')}")
            expect(page.locator("[data-kuvaus]")).to_contain_text("Lyhyt teksti.", timeout=15000)
            page.wait_for_timeout(300)
            check("ei painiketta", page.locator("[data-kuvaus-lue]").count() == 0)
        check("ei JS-virheitä", not errors, errors[:3])
        browser.close()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Pitkä kuvaus selaimessa: kaikki läpi.")


if __name__ == "__main__":
    main()
