#!/usr/bin/env python3
"""Varmuuskopio ylläpidossa selaimessa (Deplex 0.33.0).

  K1. Ylläpito → Tila → Varmuuskopio: aluksi ei latauksia; painike lataa tar.gz-tiedoston, jossa on tiedot.json
      ja taulut; sen jälkeen sivu kertoo viimeisimmän latauksen
  K2. Palautuksen ja ajastuksen komennot näkyvät ja kopioituvat; haku löytää osan
  K3. Puhelimen leveydellä ei vaakavieritystä; ei JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import json
import os
import sys
import tarfile

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, a, errors = kirjaudu(browser, "testi-varmuus-aino", "Aino Testi", ["role-admin"])
        a.set_viewport_size({"width": 1440, "height": 900})

        print("K1. Lataus")
        a.goto(BASE + "/yllapito?osio=tila&kohta=varmuuskopio")
        osa = a.locator("[data-varmuuskopio]")
        expect(osa.locator("[data-varmuus-viimeisin]")).to_be_visible(timeout=10000)
        check("aluksi ei latauksia", osa.locator("[data-varmuus-viimeisin]").get_attribute("data-varmuus-viimeisin") == ""
              and "ei ole vielä ladattu" in osa.inner_text(), osa.inner_text()[:200])
        check("alivalikossa Varmuuskopio valittuna", a.locator("[data-tila-kohdat] a[aria-current=page]").get_attribute("data-kohta") == "varmuuskopio")
        with a.expect_download(timeout=30000) as dl:
            osa.locator("[data-varmuus-lataa]").click()
        tiedosto = os.path.join(OUT, "varmuuskopio-testi.tar.gz")
        dl.value.save_as(tiedosto)
        nimi = dl.value.suggested_filename
        with tarfile.open(tiedosto, "r:gz") as t:
            nimet = t.getnames()
            tiedot = json.load(t.extractfile("tiedot.json"))
        check("tiedoston nimi", nimi.startswith("deplex-backup-") and nimi.endswith(".tar.gz"), nimi)
        check("tiedostossa tiedot ja taulut", "kanta/account.copy" in nimet and "kanta/profile.copy" in nimet and tiedot["muoto"] == 1, nimet[:6])
        expect(osa.locator("[data-varmuus-valmis]")).to_be_visible(timeout=10000)
        expect(osa.locator("[data-varmuus-viimeisin]")).to_contain_text("Viimeksi ladattu", timeout=10000)
        check("viimeisin lataus näkyy", osa.locator("[data-varmuus-viimeisin]").get_attribute("data-varmuus-viimeisin").startswith("20"))
        shot(a, "varmuuskopio-1")
        os.remove(tiedosto)

        print("K2. Komennot ja haku")
        teksti = osa.inner_text()
        check("palautuksen, käynnistyksen ja ajastuksen komennot", "restore-backup - --yes" in teksti and "docker restart deplex" in teksti
              and "/deplex backup >" in teksti, teksti[-500:])
        check("varoitus avaimista", "kuin salasana" in teksti)
        ctx.grant_permissions(["clipboard-read", "clipboard-write"])
        osa.locator("[data-komento=palauta] button").click()
        expect(osa.locator("[data-komento=palauta] button")).to_have_text("Kopioitu", timeout=3000)
        check("komento leikepöydällä", "restore-backup" in a.evaluate("navigator.clipboard.readText()"))
        a.locator(".sivupalkki [data-asetushaku]").fill("varmuuskopio")
        tulos = a.locator("[data-hakutulokset] a[data-osuma-kohta=varmuuskopio]")
        expect(tulos).to_be_visible(timeout=5000)
        check("haku löytää osan", "Tila › Varmuuskopio" in tulos.inner_text(), tulos.inner_text())
        a.locator(".sivupalkki [data-asetushaku]").fill("")

        print("K3. Puhelin ja virheet")
        a.set_viewport_size({"width": 390, "height": 844})
        a.goto(BASE + "/yllapito?osio=tila&kohta=varmuuskopio")
        expect(a.locator("[data-varmuuskopio]")).to_be_visible(timeout=10000)
        a.wait_for_timeout(400)
        check("ei vaakavieritystä puhelimessa", not a.evaluate("document.documentElement.scrollWidth > window.innerWidth + 1"))
        shot(a, "varmuuskopio-2-puhelin")
        check("ei JS-virheitä", not errors, errors)
        browser.close()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Varmuuskopio ylläpidossa toimii.")


if __name__ == "__main__":
    main()
