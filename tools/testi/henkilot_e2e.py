#!/usr/bin/env python3
"""Henkilösivut, suodattimet ja kokoelmat selaimessa (1.2).

  E1. Kohdesivu: ohjaaja ja näyttelijä linkkeinä → henkilösivu (tiedot, tehtävät ryhmiteltyinä, roolit)
  E2. Haku: Henkilöt-osio, kortista henkilösivulle
  E3. Kirjasto: suodatinpaneeli, lajityyppisirut, ikäraja, sirun poisto ja tyhjennys
  E4. Kokoelmat-näkymä ja kokoelman sivu
  E5. Puhelin: paneeli mahtuu; ei konsolivirheitä
"""
import hashlib
import os
import subprocess
import sys
import time

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl, ydin_log_count  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def main():
    m1, m2, m3, m4 = gid("m1"), gid("m2"), gid("m3"), gid("m4")
    p1, p2 = gid("p1"), gid("p2")
    # Kokoelmat ennen ytimen uudelleenkäynnistystä: versiot ja nimet kootaan käynnistyksessä.
    jf_ctl("/_test/collection", {"ids": [m1, m2], "collection": "4242"})
    jf_ctl("/_test/collection", {"ids": [m3, m4], "collection": "777"})
    ennen = ydin_log_count("kokoelmien tiedot haettu")
    subprocess.run(["sh", os.path.join(HERE, "kaynnista.sh"), "vain-ydin"], check=True, capture_output=True)
    end = time.time() + 40
    while ydin_log_count("kokoelmien tiedot haettu") <= ennen and time.time() < end:
        time.sleep(0.5)
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])

        print("E1. Kohdesivu ja henkilösivu")
        a.goto(BASE + f"/kohde/{m1}")
        expect(a.locator("h1#otsikko")).to_have_text("Revontulten yö", timeout=10000)
        check("ohjaaja ja näyttelijä linkkeinä", a.locator(f"a[data-henkilo-linkki='{p2}']").inner_text() == "Testi Ohjaaja"
              and a.locator(f"a[data-henkilo-linkki='{p1}']").inner_text() == "Testi Näyttelijä")
        a.locator(f"a[data-henkilo-linkki='{p2}']").click()
        expect(a.locator("h1")).to_have_text("Testi Ohjaaja", timeout=10000)
        check("elinvuodet", "1955–2020" in a.locator("[data-henkilo-tiedot]").inner_text(), a.locator("[data-henkilo-tiedot]").inner_text())
        check("tehtävät ryhmiteltyinä", a.locator("[data-henkilo-ryhma='ohjaajana'] h2").inner_text() == "Ohjaajana"
              and "Revontulten yö" in a.locator("[data-henkilo-ryhma='ohjaajana']").inner_text()
              and "Vanha elokuva" in a.locator("[data-henkilo-ryhma='kasikirjoittajana']").inner_text()
              and a.locator("[data-henkilo-ryhma='nayttelijana']").count() == 0)
        a.goto(BASE + f"/henkilo/{p1}")
        expect(a.locator("h1")).to_have_text("Testi Näyttelijä", timeout=10000)
        n = a.locator("[data-henkilo-ryhma='nayttelijana']")
        check("näyttelijän roolit ja tiedot", "Kertoja" in n.inner_text() and "Cameo" in n.inner_text() and "Pääosa" in n.inner_text()
              and "Syntynyt 1970 · Inari, Suomi" in a.locator("[data-henkilo-tiedot]").inner_text()
              and "Testinäyttelijän esittely." in a.locator("main").inner_text(), n.inner_text())
        shot(a, "v12_henkilo")

        print("E2. Haku")
        a.goto(BASE + "/haku?q=testi")
        h = a.locator("[data-haku-henkilot]")
        expect(h.locator("[data-henkilo-kortti]")).to_have_count(2, timeout=10000)
        check("Henkilöt-otsikko", "Henkilöt" in h.inner_text())
        h.locator(f"[data-henkilo-kortti='{p2}']").click()
        expect(a.locator("h1")).to_have_text("Testi Ohjaaja", timeout=10000)

        print("E3. Kirjaston suodattimet")
        libs = a.evaluate("fetch('/api/libraries').then(r => r.json())")
        elokuvat = next(l["id"] for l in libs["libraries"] if l["name"] == "Elokuvat")
        a.goto(BASE + f"/kirjasto/{elokuvat}")
        expect(a.locator("main .grid > *")).to_have_count(4, timeout=10000)
        a.locator("[data-suodattimet-avaa]").click()
        expect(a.locator("[data-suodatinpaneeli]")).to_be_visible(timeout=5000)
        a.locator("label.chip:has([data-suodatin-genre='Komedia'])").click()
        expect(a.locator("main .grid > *")).to_have_count(1, timeout=8000)
        check("lajityyppi: vain komedia", "Vanha elokuva" in a.locator("main .grid").inner_text())
        a.locator("label.chip:has([data-suodatin-genre='Draama'])").click()
        expect(a.locator("main .grid > *")).to_have_count(2, timeout=8000)
        check("useampi lajityyppi (jokin niistä) ja laskuri", "Suodattimet (2)" in a.locator("[data-suodattimet-avaa]").inner_text()
              and ("genre=Komedia%7CDraama" in a.url or "genre=Komedia|Draama" in a.url), a.url)
        shot(a, "v12_suodattimet")
        a.locator("[data-suodatin-siru='g:Komedia']").click()
        expect(a.locator("main .grid > *")).to_have_count(1, timeout=8000)
        a.locator("[data-suodatin='ikaraja']").select_option("7")
        expect(a.locator("main .grid > *")).to_have_count(1, timeout=8000)
        check("ikäraja sirussa", a.locator("[data-suodatin-siru='ika']").inner_text().strip() == "Enintään K-7")
        a.locator("[data-suodattimet-tyhjenna]").click()
        expect(a.locator("main .grid > *")).to_have_count(4, timeout=8000)
        check("tyhjennys poistaa sirut", a.locator("[data-suodatin-siru]").count() == 0)

        print("E4. Kokoelmat")
        a.locator("[data-nakyma-kokoelmat]").click()
        expect(a.locator("[data-kokoelma-kortti]")).to_have_count(2, timeout=10000)
        check("kortit nimineen ja määrineen", "Testikokoelma 4242" in a.locator("[data-kokoelmat]").inner_text()
              and "2 elokuvaa · 1999–2024" in a.locator("[data-kokoelma-kortti='4242']").inner_text())
        shot(a, "v12_kokoelmat")
        a.locator("[data-kokoelma-kortti='4242']").click()
        expect(a.locator("h1")).to_have_text("Testikokoelma 4242", timeout=10000)
        txt = a.locator("main").inner_text()
        check("kokoelman sivu: kuvaus ja elokuvat järjestyksessä", "Kokoelman kuvaus." in txt and txt.index("Vanha elokuva") < txt.index("Revontulten yö"))
        shot(a, "v12_kokoelma")

        print("E5. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + f"/kirjasto/{elokuvat}")
        expect(ph.locator("[data-suodattimet-avaa]")).to_be_visible(timeout=10000)
        ph.locator("[data-suodattimet-avaa]").click()
        expect(ph.locator("[data-suodatinpaneeli]")).to_be_visible(timeout=5000)
        leveys = ph.evaluate("document.documentElement.scrollWidth")
        check("ei vaakavieritystä puhelimessa", leveys <= 390, leveys)
        shot(ph, "v12_suodattimet_puhelin")
        ph.goto(BASE + f"/henkilo/{p1}")
        expect(ph.locator("h1")).to_have_text("Testi Näyttelijä", timeout=10000)
        check("henkilösivu mahtuu", ph.evaluate("document.documentElement.scrollWidth") <= 390)

        virheet = [e for e in errors if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Henkilöt, suodattimet ja kokoelmat selaimessa OK")


if __name__ == "__main__":
    main()
