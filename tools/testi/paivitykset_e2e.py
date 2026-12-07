#!/usr/bin/env python3
"""Päivitysten tarkistus ylläpidossa (0.18.0, Niilan valinta C 6.12.2026): Deplex ei päivitä itseään.

  P1. Sivun avaus ei hae mitään (ei taustatarkistusta); haku vasta painikkeesta
  P2. Uudempi versio: nykyinen ja uusin, tyyppi ja koko (varoitus välissä → suuri), varoitukset ja muutokset,
      linkit, komennot (asennustapa ensin ja merkitty, kansio lainattuna, --version)
  P3. Pieni päivitys (vain huomioita): "pieni päivitys"
  P4. Ajan tasalla: ei komentoja
  P5. Virheet: julkaisutiedot puuttuvat / väärä muoto → selkeä viesti, ei kaatumista
  P6. Vain ylläpitäjälle (muut 403)
  P7. Englanniksi
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import json
import os
import re
import sys
import tomllib
import urllib.request

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
JUURI = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
NYT = tomllib.load(open(os.path.join(JUURI, "Cargo.toml"), "rb"))["workspace"]["package"]["version"]
MA, MI, PA = (int(x) for x in NYT.split("."))


def v(a, b, c):
    return f"{a}.{b}.{c}"


def julkaisut(*rivit):
    return {"schema": 1, "releases": [
        {"version": ver, "date": "2026-12-24", "summary": {"en": f"Summary {ver}", "fi": f"Yhteenveto {ver}"}, "warnings": w}
        for ver, w in rivit
    ]}


KANTA = {"kind": "database", "level": "warning", "en": "Database changes (0040).", "fi": "Tietokantamuutoksia (0040)."}
HUOM = {"kind": "changed", "level": "notice", "en": "A default changes.", "fi": "Oletus muuttuu."}


def tarkista(page, uudelleen=False):
    nappi = page.get_by_role("button", name=re.compile("Tarkista uudelleen|Check again" if uudelleen else "Tarkista päivitykset|Check for updates"))
    with page.expect_response(lambda r: "/api/admin/paivitykset" in r.url) as r:
        nappi.click()
    return r.value.json()


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, a, errors = kirjaudu(browser, "testi-paiv-aino", "Aino Testi", ["role-admin"])
        ctx.grant_permissions(["clipboard-read", "clipboard-write"])

        print("P1. Ei taustahakua")
        jf_ctl("/_test/julkaisut", {"data": julkaisut((v(MA, MI + 2, 0), []), (v(MA, MI + 1, 1), [HUOM]), (v(MA, MI + 1, 0), [KANTA]), (NYT, [])), "status": 200})
        haut0 = jf_ctl("/_test/julkaisut", {})["haut"]
        a.goto(BASE + "/yllapito?osio=tila&kohta=paivitykset")
        expect(a.locator("#paivitykset")).to_be_visible()
        a.wait_for_timeout(1500)
        check("sivun avaus ei hae julkaisutietoja", jf_ctl("/_test/julkaisut", {})["haut"] == haut0)

        print("P2. Suuri päivitys")
        t = tarkista(a)
        check("haku painikkeesta", jf_ctl("/_test/julkaisut", {})["haut"] == haut0 + 1)
        uusin = v(MA, MI + 2, 0)
        expect(a.get_by_test_id("paivitys-uusin")).to_have_text(uusin)
        check("nykyinen versio", a.get_by_test_id("paivitys-nykyinen").inner_text() == NYT)
        luokka = a.get_by_test_id("paivitys-luokka").inner_text()
        check("tyyppi ja koko: uusia ominaisuuksia · suuri", "Uusia ominaisuuksia" in luokka and "suuri päivitys" in luokka, luokka)
        varo = a.get_by_test_id("paivitys-varoitukset").inner_text()
        check("tietokantavaroitus versioineen", "Tietokanta" in varo and v(MA, MI + 1, 0) in varo and "Tietokantamuutoksia" in varo, varo)
        sivu = a.locator("#paivitykset").locator("..").inner_text()
        check("välissä olevat versiot ja huomio", all(f"Yhteenveto {x}" in sivu for x in (uusin, v(MA, MI + 1, 1), v(MA, MI + 1, 0))) and "Oletus muuttuu" in sivu
              and f"Yhteenveto {NYT}" not in sivu)
        linkit = a.locator(".paivitykset .linkit a").evaluate_all("l => l.map(x => x.href)")
        check("linkit julkaisuun, muutoslokiin ja varmuuskopioihin",
              any(f"/releases/tag/v{uusin}" in x for x in linkit) and any("CHANGELOG.md" in x for x in linkit) and any("#backups" in x for x in linkit), linkit)
        komennot = a.locator(".komento").evaluate_all("l => l.map(x => [x.dataset.method, x.querySelector('code').textContent, x.innerText])")
        check("asennustapa (sh) ensin ja merkitty", komennot[0][0] == "sh" and "asennuksesi" in komennot[0][2], komennot[0][:1])
        check("komento: versio ja kansio lainattuna",
              komennot[0][1] == f"curl -fsSL https://github.com/nrahkko/deplex/releases/download/v{uusin}/install.sh | sh -s -- --version v{uusin} --dir '/srv/deplex kotona'",
              komennot[0][1])
        check("myös Windows ja Compose", [k[0] for k in komennot] == ["sh", "ps1", "compose"], [k[0] for k in komennot])
        check("varmuuskopio mainittu (asentaja ottaa)", "varmuuskopion ennen version vaihtoa" in sivu)
        a.locator(".komento[data-method=sh] button").click()
        expect(a.locator(".komento[data-method=sh] button")).to_have_text("Kopioitu")
        leike = a.evaluate("() => navigator.clipboard.readText()")
        check("kopioi leikepöydälle", leike == komennot[0][1], leike)
        shot(a, "paivitys-1-suuri")

        print("P3. Pieni päivitys")
        jf_ctl("/_test/julkaisut", {"data": julkaisut((v(MA, MI, PA + 1), [HUOM]), (NYT, []))})
        a.wait_for_timeout(5200)
        t = tarkista(a, uudelleen=True)
        check("korjaus · pieni", t.get("type") == "fix" and t.get("size") == "small", {k: t.get(k) for k in ("type", "size", "latest")})
        luokka = a.get_by_test_id("paivitys-luokka").inner_text()
        check("näkyy: Korjaus · pieni päivitys", "Korjaus" in luokka and "pieni päivitys" in luokka, luokka)

        print("P4. Ajan tasalla")
        jf_ctl("/_test/julkaisut", {"data": julkaisut((NYT, []))})
        a.wait_for_timeout(5200)
        tarkista(a, uudelleen=True)
        expect(a.get_by_test_id("paivitys-ajan-tasalla")).to_be_visible()
        check("ei komentoja", a.locator(".komento").count() == 0)
        shot(a, "paivitys-2-ajan-tasalla")

        print("P5. Virheet")
        jf_ctl("/_test/julkaisut", {"status": 404})
        a.wait_for_timeout(5200)
        t = tarkista(a, uudelleen=True)
        check("puuttuva tiedosto: bad_response", t.get("error") == "bad_response", t)
        expect(a.locator("#paivitykset ~ p[role=alert], .paivitykset [role=alert]").first).to_contain_text("Julkaisutietoja ei voitu lukea")
        jf_ctl("/_test/julkaisut", {"status": 200, "data": {"schema": 7, "releases": []}})
        a.wait_for_timeout(5200)
        t = tarkista(a)
        check("väärä muoto: bad_response", t.get("error") == "bad_response", t)
        vakavat = [e for e in errors if "favicon" not in e and "502" not in e and "404" not in e]
        check("ei konsolivirheitä", not vakavat, vakavat[:3])

        print("P6. Vain ylläpitäjälle")
        ctx2, b, _ = kirjaudu(browser, "testi-paiv-eino", "Eino Testi", ["role-user"])
        tila = b.evaluate("() => fetch('/api/admin/paivitykset').then(r => r.status)")
        check("muu kuin ylläpitäjä: 403", tila == 403, tila)
        ctx2.close()

        print("P7. Englanniksi")
        jf_ctl("/_test/julkaisut", {"status": 200, "data": julkaisut((v(MA + 1, 0, 0), []), (NYT, []))})
        a.evaluate("() => localStorage.setItem('media-kieli', 'en')")
        a.goto(BASE + "/yllapito?osio=tila&kohta=paivitykset")
        a.wait_for_timeout(5200)
        tarkista(a)
        luokka = a.get_by_test_id("paivitys-luokka").inner_text()
        check("New major version · big update", "New major version" in luokka and "big update" in luokka, luokka)
        a.evaluate("() => localStorage.removeItem('media-kieli')")
        browser.close()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + ", ".join(FAILS))
        sys.exit(1)
    print("Päivitysten tarkistus OK")


if __name__ == "__main__":
    main()
