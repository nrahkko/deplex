#!/usr/bin/env python3
"""Live-näkymä selaimessa (beta.69, päätös 1.12.2026).

  V1. Ylläpidon yleiskuva: Live ensimmäisenä, arvona toistot ja paikalla olevat
  V2. Toisto toisessa välilehdessä: Toistoja nyt 1, Käyttäjiä paikalla 1, datavirta > 0, tänään tavuja
  V3. Viimeisen tunnin kaaviot: pinottu datavirta ja toistot/käyttäjät, selite, arvot hiirellä, taulukko
  V4. Historia: jaksot 24 h / 7 vrk / 30 vrk / 12 kk, yhteenveto, kolme kaaviota, pylväiden arvot hiirellä
  V5. Puhelimen leveys ja vaalea pohja: kaaviot mahtuvat, ei vaakavieritystä
  V6. Kyselyt loppuvat, kun näkymästä poistutaan; ei JS-virheitä eikä 4xx-vastauksia ylläpitopoluista
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import subprocess
import sys
import time

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402


def psql(sql):
    """SQL syötteenä (pitkät lisäykset eivät mahdu komentoriviargumenttiin)."""
    out = subprocess.run(["su", "postgres", "-c", "psql -d media -At -q -v ON_ERROR_STOP=1"], input=sql, capture_output=True, text=True)
    assert out.returncode == 0, out.stderr
    return out.stdout.strip()


def historiaa():
    """Kuvitteellinen historia kaavioihin: minuuttirivejä viikolta (10 min välein) ja päivärivejä vajaalta vuodelta."""
    nyt = int(time.time())
    arvot = []
    for k in range(1, 7 * 24 * 6):
        t = (nyt - k * 600) // 60 * 60
        tunti = (t // 3600) % 24
        toistot = 1 + max(0, 3 - abs(18 - tunti) // 2)
        arvot.append(f"(to_timestamp({t}), {toistot}, 0, {toistot // 2}, {min(4, toistot + 1)}, {toistot + 1}, "
                     f"{toistot * 40_000_000}, {toistot * 9_000_000}, {toistot * 6000}, {toistot * 60})")
    psql("insert into live_minuutti (aika, toistot, tauolla, muunnokset, kayttajat, laitteet, tavut_koti, tavut_ulos, huippu_kbps, toisto_s) values "
         + ", ".join(arvot) + " on conflict do nothing")
    paivat = []
    for d in range(1, 300):
        toistot = 1 + (d * 7) % 4
        paivat.append(f"((now() at time zone 'Europe/Helsinki')::date - {d}, {toistot}, now() - interval '{d} days', 0, {toistot // 2}, "
                      f"{toistot}, {toistot + 1}, {toistot + 2}, {toistot * 3_000_000_000}, {toistot * 400_000_000}, {toistot * 7000}, "
                      f"now() - interval '{d} days', {toistot * 5400}, 1440)")
    psql("insert into live_paiva (paiva, toistot, toistot_aika, tauolla, muunnokset, kayttajat, paivan_kayttajat, laitteet, tavut_koti, "
         "tavut_ulos, huippu_kbps, huippu_kbps_aika, toisto_s, minuutteja) values " + ", ".join(paivat) + " on conflict do nothing")


def main():
    historiaa()
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, page, errors = kirjaudu(browser, "testi-sub-live-e2e", "Live Selain", ["role-admin"])
        admin = []
        page.on("response", lambda r: "/api/admin/" in r.url and admin.append((r.url.split("/api/admin/")[1], r.status)))

        print("V1. Ylläpidon yleiskuva")
        page.goto(BASE + "/yllapito")
        expect(page.locator("[data-yleiskuva]")).to_be_visible(timeout=10000)
        osiot = page.locator(".sivupalkki nav a").evaluate_all("els => els.map(e => e.dataset.osio)")
        check("Live ensimmäisenä", osiot[:1] == ["live"], osiot)
        rivi = page.locator("[data-yleiskuva-osio=live]")
        expect(rivi).to_contain_text("paikalla", timeout=10000)
        check("arvona toistot ja paikalla olevat", "toisto" in rivi.inner_text(), rivi.inner_text())

        print("V2. Toisto toisessa välilehdessä")
        katsoja = ctx.new_page()
        m1 = page.evaluate("async () => (await (await fetch('/api/items?type=movie&limit=10')).json()).items.find(m => m.name === 'Revontulten yö').id")
        katsoja.goto(BASE + f"/katso/{m1}?alusta=1")
        katsoja.wait_for_function("() => { const v = document.querySelector('.player > video'); return v && !v.paused && v.currentTime > 0.5; }", timeout=20000)
        page.goto(BASE + "/yllapito?osio=live")
        expect(page.locator("[data-live-nyt]")).to_be_visible(timeout=10000)
        expect(page.locator("[data-live-toistot] .arvo")).to_have_text("1", timeout=25000)
        check("käyttäjiä paikalla 1", page.locator("[data-live-kayttajat] .arvo").inner_text() == "1", page.locator("[data-live-kayttajat]").inner_text())
        expect(page.locator("[data-live-tanaan] .arvo")).not_to_have_text("0 B", timeout=25000)
        check("tänään siirretty dataa", page.locator("[data-live-tanaan] .arvo").inner_text().endswith("B"), page.locator("[data-live-tanaan]").inner_text())
        check("päivittymisaika näkyy", "Päivitetty" in page.locator("[data-live-tila]").inner_text(), page.locator("[data-live-tila]").inner_text())

        print("V3. Viimeisen tunnin kaaviot")
        datavirta = page.locator("[data-live-kaavio=datavirta]")
        check("selite: kotona ja kodin ulkopuolella", datavirta.locator(".selite li").all_inner_texts() == ["Kotona", "Kodin ulkopuolella"],
              datavirta.locator(".selite li").all_inner_texts())
        check("pinottu alue ja viivat", datavirta.locator("path.pinta").count() >= 1 and datavirta.locator("path.viiva").count() == 2, "")
        b = datavirta.locator("svg").bounding_box()
        page.mouse.move(b["x"] + b["width"] - 20, b["y"] + b["height"] / 2)
        tip = datavirta.locator(".tooltip")
        expect(tip).to_be_visible(timeout=3000)
        check("arvot hiirellä: kaksi sarjaa ja yhteensä Mbit/s", tip.locator(".tip-rivi").count() == 3 and "Mbit/s" in tip.inner_text(), tip.inner_text())
        check("hiusviiva", datavirta.locator("line.hius").count() == 1)
        shot(page, "live_1_nyt")
        page.mouse.move(5, 5)
        expect(tip).to_have_count(0, timeout=3000)
        toistot = page.locator("[data-live-kaavio=toistot]")
        toistot.locator("summary").click()
        # Taulukko piirtyy vasta avauksen jälkeen: odotetaan ensimmäistä riviä ennen laskemista.
        expect(toistot.locator("tbody tr").first).to_be_visible(timeout=5000)
        check("taulukko: rivit näytteistä", toistot.locator("tbody tr").count() >= 1 and toistot.locator("thead th").count() == 3,
              toistot.locator("tbody tr").count())
        toistot.locator("summary").click()

        print("V4. Historia")
        yv = page.locator("[data-live-yhteenveto]")
        expect(yv).to_be_visible(timeout=10000)
        check("yhteenveto: viisi lukua", yv.locator(":scope > div").count() == 5, yv.inner_text())
        for nimi in ("samanaikaiset", "siirretty", "tunnit"):
            check(f"kaavio {nimi}", page.locator(f"[data-live-kaavio={nimi}] svg").count() == 1)
        siirretty = page.locator("[data-live-kaavio=siirretty]")
        check("24 h: 25 tunnin pylväät", siirretty.locator("path.pylvas").count() >= 20, siirretty.locator("path.pylvas").count())
        siirretty.locator("svg").scroll_into_view_if_needed()
        bb = siirretty.locator("svg").bounding_box()
        page.mouse.move(bb["x"] + bb["width"] - 30, bb["y"] + bb["height"] / 2)
        expect(siirretty.locator(".tooltip")).to_be_visible(timeout=3000)
        check("pylvään arvot hiirellä tavuina", "B" in siirretty.locator(".tooltip").inner_text(), siirretty.locator(".tooltip").inner_text())
        check("korostettu pylväs", siirretty.locator("rect.korostus").count() == 1)
        page.mouse.move(5, 5)
        shot(page, "live_2_historia_24h")
        for jakso, nimi in (("7d", "7 vrk"), ("30d", "30 vrk"), ("12kk", "12 kk")):
            page.locator(f"[data-live-jakso='{jakso}']").click()
            expect(page.locator(f"[data-live-jakso='{jakso}']")).to_have_attribute("aria-checked", "true")
            page.wait_for_function("() => !document.querySelector('[data-live-yhteenveto].lataa')", timeout=10000)
            n = siirretty.locator("path.pylvas").count()
            check(f"{nimi}: pylväitä", n >= {"7d": 7, "30d": 28, "12kk": 10}[jakso], n)
            shot(page, f"live_3_historia_{jakso}")
        check("ei 4xx-vastauksia ylläpitopoluista", all(s < 400 for _, s in admin), [a for a in admin if a[1] >= 400][:3])

        print("V5. Puhelin ja vaalea pohja")
        page.set_viewport_size({"width": 390, "height": 844})
        page.wait_for_timeout(600)
        leveys = page.evaluate("() => [document.documentElement.scrollWidth, window.innerWidth]")
        check("ei vaakavieritystä", leveys[0] <= leveys[1], leveys)
        svg = page.locator("[data-live-kaavio=datavirta] svg").bounding_box()
        check("kaavio mahtuu ruutuun", svg["x"] >= 0 and svg["x"] + svg["width"] <= 390, svg)
        shot(page, "live_4_puhelin")
        page.evaluate("() => { document.documentElement.dataset.theme = 'valo'; document.documentElement.dataset.savy = 'vaalea'; }")
        page.set_viewport_size({"width": 1280, "height": 900})
        page.wait_for_timeout(400)
        vari = page.evaluate("() => getComputedStyle(document.querySelector('[data-live-kaavio=datavirta] .kaavio')).getPropertyValue('--sarja-a').trim()")
        check("vaalean pohjan sävy", vari.lower() == "#c77d00", vari)
        shot(page, "live_5_vaalea")

        print("V6. Kyselyt loppuvat")
        katsoja.close()
        page.goto(BASE + "/")
        ennen = len([a for a in admin if a[0].startswith("live")])
        page.wait_for_timeout(11000)
        jalkeen = len([a for a in admin if a[0].startswith("live")])
        check("ei Live-kyselyjä näkymästä poistuttua", jalkeen == ennen, (ennen, jalkeen))
        virheet = [e for e in errors if "favicon" not in e and "401 (Unauthorized)" not in e]
        check("ei JS-virheitä", not virheet, virheet[:3])
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki Live-näkymän tarkistukset OK")


if __name__ == "__main__":
    main()
