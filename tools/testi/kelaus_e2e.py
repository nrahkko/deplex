#!/usr/bin/env python3
"""Aikajanan klikkaus ja veto kelaavat (beta.69, vikailmoitus 7bbd2bf7).

Chrome antaa pointerupin ennen change-tapahtumaa. Ennen beta.69:ää nosto nollasi vedon kohdan, jolloin Svelte
palautti liukusäätimen arvon vanhaan kohtaan ennen kuin selain vertasi arvoja, eikä change-tapahtumaa tullut:
klikkaus tai veto aikajanalla ei kelannut. Nyt nosto kelaa itse, ja perässä tuleva change ei kelaa toista kertaa.

  K1. Klikkaus aikajanalle kelaa kohtaan (täsmälleen yksi kelaus)
  K2. Veto ja nosto kelaa vedon loppukohtaan (yksi kelaus, ei kelausta vedon aikana)
  K3. Veto, joka palaa samaan kohtaan, ei kelaa
  K4. Nuolinäppäin aikajanalla kelaa edelleen 10 s
  K5. Ei JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import math
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

VIDEO = "document.querySelector('.player > video')"


def elokuvat(page):
    js = page.evaluate("async () => (await (await fetch('/api/items?type=movie&limit=10')).json()).items")
    return {m["name"]: m["id"] for m in js}


def kohta(page, osuus):
    """Aikajanan kohta: nupin keskikohta kulkee 7 px reunoista (nuppi 14 px), kuten selaimen arvo."""
    b = page.locator("input.seek").bounding_box()
    return b["x"] + 7 + osuus * (b["width"] - 14), b["y"] + b["height"] / 2


def aika(page):
    return page.evaluate(f"() => {VIDEO}.currentTime")


def kelaukset(page):
    return page.evaluate("() => window.__kelaukset")


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, page, errors = kirjaudu(browser, "testi-sub-kelaus-e2e", "Kelaus Selain", ["role-admin"])
        m1 = elokuvat(page)["Revontulten yö"]
        page.goto(BASE + f"/katso/{m1}?alusta=1")
        expect(page.locator("input.seek")).to_be_enabled(timeout=15000)
        page.wait_for_function(f"() => {{ const v = {VIDEO}; return v && v.readyState >= 1 && v.duration > 5; }}", timeout=15000)
        page.evaluate(f"() => {{ const v = {VIDEO}; v.pause(); window.__kelaukset = 0; v.addEventListener('seeking', () => window.__kelaukset++); }}")
        maksimi = math.floor(page.evaluate(f"() => {VIDEO}.duration"))
        expect(page.locator("input.seek")).to_be_visible(timeout=5000)

        print("K1. Klikkaus aikajanalle")
        x, y = kohta(page, 0.75)
        page.mouse.click(x, y)
        page.wait_for_timeout(700)
        odotettu = round(0.75 * maksimi)
        check("klikkaus kelaa kohtaan", abs(aika(page) - odotettu) <= 1.2, (aika(page), odotettu))
        check("täsmälleen yksi kelaus", kelaukset(page) == 1, kelaukset(page))
        shot(page, "kelaus_1_klikkaus")

        print("K2. Veto ja nosto")
        page.evaluate("() => window.__kelaukset = 0")
        x0, y = kohta(page, 0.2)
        x1, _ = kohta(page, 0.5)
        page.mouse.move(x0, y)
        page.mouse.down()
        page.mouse.move(x1, y, steps=8)
        check("vedon aikana ei kelata", kelaukset(page) == 0, kelaukset(page))
        page.mouse.up()
        page.wait_for_timeout(700)
        odotettu = round(0.5 * maksimi)
        check("nosto kelaa vedon loppukohtaan", abs(aika(page) - odotettu) <= 1.2, (aika(page), odotettu))
        check("yksi kelaus", kelaukset(page) == 1, kelaukset(page))

        print("K3. Veto takaisin samaan kohtaan")
        ennen = aika(page)
        page.evaluate("() => window.__kelaukset = 0")
        xs, y = kohta(page, math.floor(ennen) / maksimi)
        x2, _ = kohta(page, 0.85)
        page.mouse.move(xs, y)
        page.mouse.down()
        page.mouse.move(x2, y, steps=6)
        page.mouse.move(xs, y, steps=6)
        page.mouse.up()
        page.wait_for_timeout(700)
        check("ei kelausta", kelaukset(page) == 0 and abs(aika(page) - ennen) < 0.6, (kelaukset(page), aika(page), ennen))

        print("K4. Nuolinäppäin")
        ennen = aika(page)
        page.locator("input.seek").focus()
        page.keyboard.press("ArrowLeft")
        page.wait_for_timeout(500)
        check("vasen nuoli kelaa 10 s taaksepäin", abs(aika(page) - max(0, ennen - 10)) <= 1.2, (ennen, aika(page)))

        print("K5. Virheet")
        virheet = [e for e in errors if "favicon" not in e and "401 (Unauthorized)" not in e]
        check("ei JS-virheitä", not virheet, virheet[:3])
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki kelaustarkistukset OK")


if __name__ == "__main__":
    main()
