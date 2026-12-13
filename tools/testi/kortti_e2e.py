#!/usr/bin/env python3
"""Leveän kortin kuva ja nimi erikseen (beta.51, 8.11.2026) selaimessa.

  K1. Jatka katselua -kortissa kaksi linkkiä: kuva → /katso/<id>, nimi → /kohde/<id>
  K2. Nimen klikkaus avaa tietonäkymän, jossa on Lataa-painike
  K3. Kuvan klikkaus avaa soittimen
Ajetaan puhtaalla kannalla testipinoa vasten: python3 tools/testi/kortti_e2e.py [kuvakansio]
"""
import hashlib
import json
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import JF, request  # noqa: E402
from omat_e2e import kirjaudu  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def main():
    m1 = hashlib.md5(b"m1").hexdigest()
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-kortti", "Kortti Testi", ["role-admin"])
        # Elokuva kesken kaikille profiilin Jellyfin-käyttäjille → Jatka katselua -rivi.
        _, _, raw = request(JF, "GET", "/_test/state")
        for uid in json.loads(raw)["users"]:
            request(JF, "POST", "/_test/userdata", {}, {"user": uid, "id": m1, "fields": {"PlaybackPositionTicks": 600_000_000}})
        page.reload()
        kortti = page.locator(".thumb").filter(has=page.locator(f'a[href="/katso/{m1}"]')).first
        expect(kortti).to_be_visible(timeout=10000)

        print("K1. Linkit")
        kuva = kortti.locator("[data-kortti-kuva]")
        nimi = kortti.locator("[data-kortti-nimi]")
        check("kuva → soitin", kuva.get_attribute("href") == f"/katso/{m1}", kuva.get_attribute("href"))
        check("nimi → tietonäkymä", nimi.get_attribute("href") == f"/kohde/{m1}", nimi.get_attribute("href"))
        page.screenshot(path=os.path.join(OUT, "kortti_1_rivi.png"))

        print("K2. Nimi avaa tietonäkymän")
        nimi.click()
        page.wait_for_url(f"**/kohde/{m1}", timeout=10000)
        check("tietonäkymä auki", page.url.endswith(f"/kohde/{m1}"), page.url)
        # 0.33.0: yksi Lataa-painike (valinta aukeaa painikkeesta, kun matkaversiot ovat käytössä).
        lataa = page.locator("[data-pudotus-nappi='lataa'], [data-toiminnot] > .rivi [data-lataa]")
        expect(lataa.first).to_be_visible(timeout=10000)
        check("Lataa-painike näkyy", lataa.count() == 1 and lataa.first.inner_text().strip() == "Lataa", lataa.first.inner_text())

        print("K3. Kuva avaa soittimen")
        page.go_back()
        kortti = page.locator(".thumb").filter(has=page.locator(f'a[href="/katso/{m1}"]')).first
        kortti.locator("[data-kortti-kuva]").click()
        page.wait_for_url(f"**/katso/{m1}**", timeout=10000)
        check("soitin auki", f"/katso/{m1}" in page.url, page.url)
        check("ei JS-virheitä", not [e for e in errors if "ERR_CONNECTION_REFUSED" not in e], errors)
        ctx.close()
        browser.close()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kortin linkit toimivat.")


if __name__ == "__main__":
    main()
