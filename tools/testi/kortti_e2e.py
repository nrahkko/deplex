#!/usr/bin/env python3
"""Leveä kortti etusivulla (beta.51, päätös 8.11.2026): kuvan klikkaus avaa soittimen, nimen klikkaus tietonäkymän.

  K1. "Jatka katselua" -rivin kortissa kuvalinkki vie osoitteeseen /katso/<id> ja nimilinkki osoitteeseen /kohde/<id>
  K2. Nimen klikkaus avaa tietonäkymän, jossa on "Lataa tiedostona" -nappi (aikuisprofiili)
  K3. Kuvan klikkaus avaa soittimen ja video soi
Aja puhtaalla kannalla: python3 tools/testi/kortti_e2e.py [kuvakaappaushakemisto]
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from playwright.sync_api import expect, sync_playwright  # noqa: E402
from jatko_e2e import BASE, FAILS, check, enter_pin, gid, playing, shot  # noqa: E402


def main():
    errors = []
    e1 = gid("e1")
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI", extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(BASE + "/")
        page.get_by_role("button", name="Kirjaudu sisään").click()
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)

        # Katselu käyntiin, jotta jakso tulee Jatka katselua -riville.
        page.goto(BASE + f"/katso/{e1}")
        playing(page)
        page.wait_for_timeout(3000)
        page.goto(BASE + "/")
        row = page.locator("section", has=page.locator("h2", has_text="Jatka katselua"))
        expect(row).to_be_visible(timeout=15000)

        print("K1. Linkit")
        card = row.locator(".thumb").first
        art, txt = card.locator("a.art"), card.locator("a.text-link")
        check("kuvalinkki vie soittimeen", (art.get_attribute("href") or "").startswith("/katso/"), art.get_attribute("href"))
        check("nimilinkki vie tietonäkymään", (txt.get_attribute("href") or "").startswith("/kohde/"), txt.get_attribute("href"))
        check("kuvalinkillä on nimi ruudunlukijalle", (art.get_attribute("aria-label") or "").startswith("Katso") or bool(art.get_attribute("aria-label")), art.get_attribute("aria-label"))
        shot(page, "K1_kortti")

        print("K2. Nimi → tietonäkymä")
        txt.click()
        page.wait_for_url("**/kohde/**", timeout=10000)
        check("tietonäkymä avautui", "/kohde/" in page.url, page.url)
        expect(page.locator("button[data-lataa]")).to_be_visible(timeout=10000)
        check("Lataa tiedostona -nappi näkyy", "Lataa tiedostona" in page.locator("button[data-lataa]").inner_text())
        shot(page, "K2_tietonakyma")

        print("K3. Kuva → soitin")
        page.goto(BASE + "/")
        row = page.locator("section", has=page.locator("h2", has_text="Jatka katselua"))
        expect(row).to_be_visible(timeout=15000)
        row.locator(".thumb a.art").first.click()
        page.wait_for_url("**/katso/**", timeout=10000)
        playing(page)
        check("soitin avautui ja video soi", "/katso/" in page.url, page.url)

        real = [e for e in errors if "401" not in e and "favicon" not in e]
        check("ei konsolivirheitä", not real, real[:3])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kortin kuva- ja nimilinkit: kaikki läpi.")


if __name__ == "__main__":
    main()
