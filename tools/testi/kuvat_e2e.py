#!/usr/bin/env python3
"""Kuvat selaimessa (1.10, päätös 6.12.2026: B) testi-Immichiä vasten (TESTI_IMMICH=1).

  E1. Ilman avainta: ei Kuvat-linkkiä yläpalkissa; Asetukset → Perhe: ohje, oikeudet ja avainkenttä; väärä avain
      → selkokielinen virhe; hyvä avain → "Liitetty", Kuvat-linkki ilmestyy
  E2. Etusivu: kuvarivi "Muistoja tältä päivältä"; kortti avaa katselimen; Esc sulkee
  E3. Kuvat-osio: muistot, aikajana kuukausittain, katselin (seuraava, diaesitys, video), albumit (Perhe),
      henkilöt (Onni)
  E4. Muu profiili: albumin valinta asetuksissa; lapsen Kuvat-osiossa vain Perheen kuvat, ei Henkilöt-välilehteä
  E5. Puhelinnäkymä: ruudukko kolmessa sarakkeessa, ei vaakavieritystä; ei JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, enter_pin, kirjaudu, shot  # noqa: E402


def uid(n):
    return f"00000000-0000-4000-8000-{n:012d}"


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-kuvat-e2e", "Kuvat Selain", ["role-admin"])

        print("E1. Avaimen liitto")
        page.goto(BASE + "/")
        page.wait_for_timeout(600)
        check("ei Kuvat-linkkiä ennen avainta", page.locator("[data-nav-kuvat]").count() == 0)
        page.goto(BASE + "/asetukset?osio=perhe")
        osio = page.locator("[data-kuvat-asetukset]")
        expect(osio).to_be_visible(timeout=10000)
        check("Immichin kotisivulinkki (0.21.1)", osio.locator("[data-immich-koti]").get_attribute("href") == "https://immich.app")
        check("ohjeessa vaaditut oikeudet", osio.locator("code").all_inner_texts() == ["user.read", "asset.read", "asset.view", "album.read", "memory.read", "person.read"],
              osio.locator("code").all_inner_texts())
        osio.locator("[data-kuvat-avain]").fill("testi-immich-kaikki-avain-001")
        osio.locator("[data-kuvat-liita]").click()
        expect(osio.locator("[data-kuvat-virhe]")).to_contain_text("kaikki oikeudet", timeout=8000)
        shot(page, "kuvat_asetukset_virhe")
        osio.locator("[data-kuvat-avain]").fill("testi-immich-aino-avain-0001")
        osio.locator("[data-kuvat-liita]").click()
        expect(osio.locator("[data-kuvat-liitetty]")).to_contain_text("Aino Immich", timeout=8000)
        check("avainkenttä tyhjeni eikä avainta näy sivulla", "testi-immich-aino" not in page.content())
        expect(page.locator("[data-nav-kuvat]")).to_be_visible()
        shot(page, "kuvat_asetukset_liitetty")

        print("E2. Etusivu")
        page.goto(BASE + "/")
        rivi = page.locator("main section.row", has=page.locator("header h2", has_text="Muistoja tältä päivältä"))
        expect(rivi.locator("[data-kuvarivi-kuva]").first).to_be_visible(timeout=10000)
        page.wait_for_function("""() => { const i = document.querySelector('[data-kuvarivi-kuva] img'); return i && i.complete && i.naturalWidth > 0; }""", timeout=8000)
        rivi.scroll_into_view_if_needed()
        shot(page, "kuvat_etusivu")
        rivi.locator("[data-kuvarivi-kuva]").first.click()
        expect(page.locator("[data-katselin]")).to_be_visible()
        expect(page.locator(f"[data-katselin-kuva='{uid(9)}']")).to_be_visible()
        page.keyboard.press("Escape")
        expect(page.locator("[data-katselin]")).to_have_count(0)

        print("E3. Kuvat-osio")
        page.locator("[data-nav-kuvat]").click()
        expect(page.locator("[data-muistot]")).to_be_visible(timeout=10000)
        expect(page.locator("[data-kuukausi='2026-12-01'] [data-kuva]").first).to_be_visible(timeout=10000)
        kk = page.evaluate("() => [...document.querySelectorAll('[data-kuukausi]')].map(e => e.dataset.kuukausi)")
        check("kuukaudet uusin ensin", kk == ["2026-12-01", "2026-11-01", "2023-12-01"], kk)
        expect(page.locator("[data-kuukausi='2026-11-01'] [data-kuva]").first).to_be_visible(timeout=10000)
        check("lukittu ja roskakorin kuva eivät näy", page.locator(f"[data-kuva='{uid(7)}'], [data-kuva='{uid(8)}']").count() == 0)
        check("videossa kesto", "0:12" in page.locator(f"[data-kuva='{uid(3)}']").inner_text(), page.locator(f"[data-kuva='{uid(3)}']").inner_text())
        shot(page, "kuvat_aikajana")
        page.locator(f"[data-kuva='{uid(1)}']").click()
        expect(page.locator(f"[data-katselin-kuva='{uid(1)}']")).to_be_visible()
        page.wait_for_function(f"""() => {{ const i = document.querySelector("[data-katselin-kuva='{uid(1)}']"); return i && i.complete && i.naturalWidth > 0; }}""", timeout=8000)
        shot(page, "kuvat_katselin")
        page.keyboard.press("ArrowRight")
        expect(page.locator(f"[data-katselin-kuva='{uid(2)}']")).to_be_visible()
        page.keyboard.press("ArrowRight")
        expect(page.locator(f"[data-katselin-video='{uid(3)}']")).to_be_visible()
        check("video ytimen kautta", page.locator("video").get_attribute("src") == f"/api/kuvat/video/{uid(3)}")
        page.keyboard.press("ArrowLeft")
        page.locator("[data-diaesitys]").click()
        check("diaesitys päällä", page.locator("[data-diaesitys]").get_attribute("aria-pressed") == "true")
        page.wait_for_timeout(5600)
        check("diaesitys siirtyi seuraavaan", page.locator(f"[data-katselin-video='{uid(3)}']").count() == 1)
        page.locator("[data-katselin-sulje]").click()
        page.locator("[data-kuvat-tab='albumit']").click()
        expect(page.locator(f"[data-albumi='{uid(102)}']")).to_be_visible(timeout=8000)
        nimet = page.locator("[data-albumi] .animi").all_inner_texts()
        check("albumit", sorted(nimet) == ["Mökki 2026", "Perhe", "Yksityinen"], nimet)
        shot(page, "kuvat_albumit")
        page.locator(f"[data-albumi='{uid(102)}']").click()
        expect(page.locator("h1")).to_have_text("Perhe")
        expect(page.locator(f"[data-kuva='{uid(20)}']")).to_be_visible(timeout=8000)
        page.go_back()
        page.locator("[data-kuvat-tab='henkilot']").click()
        expect(page.locator(f"[data-henkilo='{uid(201)}']")).to_be_visible(timeout=8000)
        check("henkilöt: vain Onni", page.locator("[data-henkilo]").count() == 1)
        page.locator(f"[data-henkilo='{uid(201)}']").click()
        expect(page.locator(f"[data-kuva='{uid(1)}']")).to_be_visible(timeout=8000)

        print("E3b. Puhelin, pääprofiili (muistorivi ei levitä sivua, 1.10.1)")
        request_immich = __import__("api_testi").request
        request_immich(("127.0.0.1", 9980), "POST", "/_test/immich", {"Content-Type": "application/json"}, {"muistoja": 6})
        page.set_viewport_size({"width": 390, "height": 844})
        page.goto(BASE + "/kuvat")
        expect(page.locator("[data-muisto]")).to_have_count(6, timeout=10000)
        expect(page.locator("[data-kuva]").first).to_be_visible(timeout=10000)
        leveys = page.evaluate("() => document.documentElement.scrollWidth - window.innerWidth")
        check("pääprofiili puhelimella: ei vaakavieritystä muistorivin kanssa", leveys <= 1, leveys)
        rivi_lev = page.evaluate("() => document.querySelector('.muistorivi').getBoundingClientRect().width")
        check("muistorivi mahtuu näytölle", rivi_lev <= 390, rivi_lev)
        shot(page, "kuvat_puhelin_paaprofiili")
        page.set_viewport_size({"width": 1280, "height": 900})

        print("E4. Muu profiili")
        page.goto(BASE + "/asetukset?osio=perhe")
        page.get_by_role("button", name="Lisää profiili").click()
        dialog = page.locator("dialog[open]")
        expect(dialog).to_be_visible()
        dialog.locator("input.input").fill("Biret")
        dialog.get_by_text("Lapsi", exact=True).click()
        dialog.locator(".libs label", has_text="Elokuvat").first.locator("input").check()
        dialog.locator("button[type=submit]").click()
        expect(page.locator("ul.profiles li", has_text="Biret")).to_be_visible(timeout=8000)
        page.reload()
        prof = page.locator("[data-kuvat-profiili]").first
        expect(prof).to_be_visible(timeout=10000)
        prof.locator(f"[data-kuvat-albumi='{uid(102)}']").check()
        prof.locator("[data-kuvat-tallenna]").click()
        expect(prof.locator("[data-kuvat-tallenna]")).to_be_disabled(timeout=8000)
        shot(page, "kuvat_profiilit")
        page.goto(BASE + "/")
        page.locator("header .who").click()
        page.get_by_role("menuitem", name="Vaihda profiilia").click()
        page.locator(".picker li button", has_text="Biret").click()
        expect(page.locator("[data-nav-kuvat]")).to_be_visible(timeout=10000)
        page.locator("[data-nav-kuvat]").click()
        expect(page.locator(f"[data-kuva='{uid(20)}']")).to_be_visible(timeout=10000)
        nakyvat = sorted(page.evaluate("() => [...document.querySelectorAll('[data-kuva]')].map(e => e.dataset.kuva)"))
        check("lapsi: vain Perheen kuvat", nakyvat == sorted([uid(4), uid(20)]), nakyvat)
        check("lapsi: ei Henkilöt-välilehteä eikä muistoja", page.locator("[data-kuvat-tab='henkilot']").count() == 0 and page.locator("[data-muistot]").count() == 0)
        shot(page, "kuvat_lapsi")

        print("E5. Puhelinnäkymä (lapsen profiili)")
        page.set_viewport_size({"width": 390, "height": 844})
        page.goto(BASE + "/kuvat")
        expect(page.locator("[data-kuva]").first).to_be_visible(timeout=10000)
        leveys = page.evaluate("() => document.documentElement.scrollWidth - window.innerWidth")
        check("ei vaakavieritystä", leveys <= 1, leveys)
        sarakkeet = page.evaluate("() => getComputedStyle(document.querySelector('.ruudukko')).gridTemplateColumns.split(' ').length")
        check("ruudukko kolmessa sarakkeessa", sarakkeet == 3, sarakkeet)
        shot(page, "kuvat_puhelin")
        page.locator("[data-kuva]").first.click()
        expect(page.locator("[data-katselin]")).to_be_visible()
        shot(page, "kuvat_puhelin_katselin")
        # E1:n tahallinen väärä avain tuottaa yhden 400-vastauksen.
        kaikki_virheet = [e for e in errors if "favicon" not in e and "401 (Unauthorized)" not in e]
        kaikki_virheet = [e for e in kaikki_virheet if "400 (Bad Request)" not in e] if sum("400 (Bad Request)" in e for e in kaikki_virheet) <= 1 else kaikki_virheet
        check("ei JS-virheitä", not kaikki_virheet, kaikki_virheet[:3])
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kuvat selaimessa toimivat.")


if __name__ == "__main__":
    main()
