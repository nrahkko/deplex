#!/usr/bin/env python3
"""Kohteen sivun toiminnot (Deplex 0.33.0; media-alustan 1.18.0:n kohteen sivu ja lataukset).

  M2. Toiminnot riveillä: katselu, (ääni ja tekstitys), pienet toiminnot; puhelimella pienet yhdellä rivillä
  M1. Yksi Lataa-painike: valinta "Katsottavaksi ilman verkkoa" / "Alkuperäinen tiedosto"; Esc sulkee viemättä sivulta
  M10. Arvioi-painike avaa kolme peukkua; painike näyttää annetun arvion; arviokysely toiston lopussa elokuvalle,
       ei jo arvioidulle
  M3. Jakson painikkeet yhtenä ryhmänä (lataus, katsottu)
  P4. Jakso katsotuksi ja takaisin jaksolistasta; tila säilyy
  P3. Lataa kausi lisää kauden jaksot latauksiin
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def laatikot(page, sel):
    return page.evaluate("(s) => [...document.querySelectorAll(s)].map(e => { const b = e.getBoundingClientRect();"
                         " return [Math.round(b.left), Math.round(b.top), Math.round(b.right), Math.round(b.bottom)]; })", sel)


def ei_vieritysta(page):
    return page.evaluate("document.documentElement.scrollWidth <= window.innerWidth + 1")


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, a, errors = kirjaudu(browser, "testi-sub-kohde-aino", "Aino Testi", ["role-admin"], viewport=(1280, 800))
        libs = a.evaluate("async () => (await (await fetch('/api/libraries')).json()).libraries")
        elokuvat = next(x["id"] for x in libs if x["name"] == "Elokuvat")
        sarjat = next(x["id"] for x in libs if x["name"] == "Sarjat")
        leffat = a.evaluate(f"async () => (await (await fetch('/api/items?parentId={elokuvat}&type=movie&limit=200')).json()).items")
        sarjalista = a.evaluate(f"async () => (await (await fetch('/api/items?parentId={sarjat}&type=series')).json()).items")
        elokuva, elokuva2 = leffat[0]["id"], leffat[1]["id"]
        sarja = next(x["id"] for x in sarjalista if x["name"] == "Tunturin tarinat")

        for nimi, vp in (("puhelin", (390, 844)), ("kone", (1280, 800))):
            a.set_viewport_size({"width": vp[0], "height": vp[1]})
            print(f"M2. Rivit ({nimi})")
            a.goto(BASE + f"/kohde/{elokuva}")
            expect(a.locator("[data-toiminnot] [data-pienet]")).to_be_visible(timeout=10000)
            a.wait_for_timeout(500)
            rivit = laatikot(a, "[data-toiminnot] > .rivi")
            pienet = laatikot(a, "[data-pienet] > *")
            check(f"{nimi}: toiminnot riveinä allekkain", len(rivit) in (2, 3) and all(rivit[i][3] <= rivit[i + 1][1] + 1 for i in range(len(rivit) - 1)), rivit)
            check(f"{nimi}: neljä pientä toimintoa samalla rivillä", len(pienet) == 4 and len({r[1] for r in pienet}) == 1, pienet)
            check(f"{nimi}: pienet eivät mene päällekkäin", all(pienet[i][2] <= pienet[i + 1][0] + 1 for i in range(len(pienet) - 1)), pienet)
            check(f"{nimi}: ei vaakavieritystä", ei_vieritysta(a))
            fav = a.locator("[data-favorite]")
            check(f"{nimi}: Oma lista ja Katsottu lyhyillä nimillä", fav.inner_text().strip() == "Oma lista" and a.locator("[data-katsottu]").inner_text().strip() == "Katsottu",
                  (fav.inner_text(), a.locator("[data-katsottu]").inner_text()))
            a.screenshot(path=os.path.join(OUT, f"kohde-{nimi}-elokuva.png"))

            print(f"M1. Lataa ({nimi})")
            v = a.locator("[data-pudotus-nappi='lataa']")
            check(f"{nimi}: yksi Lataa-painike", v.count() == 1 and v.inner_text().strip() == "Lataa" and a.locator("[data-toiminnot] [data-matka-nappi]").count() == 0, v.inner_text() if v.count() else "ei")
            v.click()
            expect(a.locator("[data-pudotus='lataa'] .tapa")).to_have_count(2, timeout=5000)
            tavat = [x.replace("\n", " / ") for x in a.locator("[data-pudotus='lataa'] .tapa").all_inner_texts()]
            check(f"{nimi}: kaksi tapaa selityksineen", "Katsottavaksi ilman verkkoa" in tavat[0] and "Deplexissä" in tavat[0] and "Alkuperäinen tiedosto" in tavat[1], tavat)
            paneeli = laatikot(a, "[data-pudotus='lataa'] .paneeli")[0]
            check(f"{nimi}: valinta mahtuu ruutuun", paneeli[0] >= 0 and paneeli[2] <= vp[0] and ei_vieritysta(a), paneeli)
            a.screenshot(path=os.path.join(OUT, f"kohde-{nimi}-lataa.png"))
            a.keyboard.press("Escape")
            a.wait_for_timeout(300)
            check(f"{nimi}: Esc sulkee eikä vie sivulta", a.locator("[data-pudotus='lataa'] .tapa").count() == 0 and f"/kohde/{elokuva}" in a.url, a.url)

            print(f"M10. Arvioi ({nimi})")
            a.locator("[data-pudotus-nappi='arvio']").click()
            expect(a.locator("[data-arviointi] button")).to_have_count(3, timeout=5000)
            paneeli = laatikot(a, "[data-pudotus='arvio'] .paneeli")[0]
            check(f"{nimi}: peukut mahtuvat ruutuun", paneeli[0] >= 0 and paneeli[2] <= vp[0] and ei_vieritysta(a), paneeli)
            a.screenshot(path=os.path.join(OUT, f"kohde-{nimi}-arvio.png"))
            a.keyboard.press("Escape")

            print(f"M3. Jakson painikkeet ({nimi})")
            a.goto(BASE + f"/kohde/{sarja}")
            expect(a.locator(".eps li [data-jakso-napit]").first).to_be_visible(timeout=10000)
            a.wait_for_timeout(500)
            n = laatikot(a, ".eps li:first-child [data-jakso-napit] > *")
            check(f"{nimi}: lataus ja katsottu vierekkäin", len(n) == 2 and n[0][1] == n[1][1] and n[0][2] <= n[1][0], n)
            check(f"{nimi}: ei vaakavieritystä sarjan sivulla", ei_vieritysta(a))
            a.screenshot(path=os.path.join(OUT, f"kohde-{nimi}-sarja.png"))

        print("P4. Jakso katsotuksi listasta")
        k = a.locator(".eps li:first-child [data-jakso-katsottu]")
        ennen = k.get_attribute("data-jakso-katsottu")
        k.click()
        expect(a.locator(f".eps li:first-child [data-jakso-katsottu='{'0' if ennen == '1' else '1'}']")).to_be_visible(timeout=5000)
        jalkeen = k.get_attribute("data-jakso-katsottu")
        check("merkintä vaihtui", ennen != jalkeen, (ennen, jalkeen))
        check("katsottu-merkki nimen vieressä vastaa tilaa", (a.locator(".eps li:first-child .seen").count() == 1) == (jalkeen == "1"))
        a.reload()
        expect(a.locator(".eps li:first-child [data-jakso-katsottu]")).to_be_visible(timeout=10000)
        check("tila säilyy latauksen yli", a.locator(".eps li:first-child [data-jakso-katsottu]").get_attribute("data-jakso-katsottu") == jalkeen)
        a.locator(".eps li:first-child [data-jakso-katsottu]").click()
        expect(a.locator(f".eps li:first-child [data-jakso-katsottu='{ennen}']")).to_be_visible(timeout=5000)
        check("ja takaisin", True)
        a.locator(".eps li:first-child [data-pudotus-nappi='lataa-jakso']").click()
        expect(a.locator(".eps li:first-child .tapa")).to_have_count(2, timeout=5000)
        check("jakson Lataa avaa kaksi tapaa", True)
        a.screenshot(path=os.path.join(OUT, "kohde-jakso-lataa.png"))
        a.keyboard.press("Escape")

        print("P3. Lataa kausi")
        jaksoja = a.locator(".eps li [data-jakso-napit]").count()
        a.locator("[data-lataa-kausi]").click()
        expect(a.locator("[data-kausi-tila]")).to_be_visible(timeout=60000)
        tx = a.locator("[data-kausi-tila]").inner_text()
        check("kauden jaksot lisätty latauksiin", "lisätty latauksiin" in tx and str(jaksoja) in tx, (tx, jaksoja))
        a.locator("[data-lataa-kausi]").click()
        expect(a.locator("[data-kausi-tila]")).to_contain_text("jo latauksissa", timeout=20000)
        check("toinen painallus: jo latauksissa", True)
        a.goto(BASE + "/lataukset")
        expect(a.locator("[data-lataus]").first).to_be_visible(timeout=10000)
        check("Lataukset-sivulla kauden jaksot", a.locator("[data-lataus]").count() == jaksoja, a.locator("[data-lataus]").count())

        print("M10. Arviokysely toiston lopussa")
        a.goto(BASE + f"/katso/{elokuva2}")
        a.wait_for_selector("video", timeout=15000, state="attached")
        a.wait_for_timeout(3000)
        a.evaluate("() => { const v = document.querySelector('video'); v.pause(); v.dispatchEvent(new Event('ended')); }")
        q = a.locator("[data-arvio-kysely]")
        expect(q).to_be_visible(timeout=8000)
        check("kysely elokuvan lopussa", "Mitä pidit?" in q.inner_text(), q.inner_text())
        a.screenshot(path=os.path.join(OUT, "kohde-arviokysely.png"))
        q.locator("[data-arvo='1']").click()
        expect(q).to_contain_text("Kiitos!", timeout=5000)
        expect(a.locator("[data-arvio-kysely]")).to_have_count(0, timeout=6000)
        check("kiitos ja kysely sulkeutuu", True)
        r = a.evaluate("async (id) => (await (await fetch('/api/items/' + id)).json()).omaArvio", elokuva2)
        check("arvio tallentui", r == 1, r)
        a.goto(BASE + f"/katso/{elokuva2}")
        a.wait_for_selector("video", timeout=15000, state="attached")
        a.wait_for_timeout(3000)
        a.evaluate("() => { const v = document.querySelector('video'); v.pause(); v.dispatchEvent(new Event('ended')); }")
        a.wait_for_timeout(1500)
        check("jo arvioitua ei kysytä", a.locator("[data-arvio-kysely]").count() == 0)
        a.goto(BASE + f"/kohde/{elokuva2}")
        expect(a.locator("[data-arvio-tila='1']")).to_be_visible(timeout=10000)
        check("kohteen sivun painike näyttää arvion", "Arvioi" not in a.locator("[data-pudotus-nappi='arvio']").inner_text(), a.locator("[data-pudotus-nappi='arvio']").inner_text())

        vakavat = [e for e in errors if "401" not in e and "Failed to load resource" not in e]
        check("ei JS-virheitä", not vakavat, vakavat[:3])
        browser.close()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kohteen sivun toiminnot toimivat.")


if __name__ == "__main__":
    main()
