#!/usr/bin/env python3
"""Televisiot ja TV-sovelluksen jakelu selaimessa (beta.25, 1.11.2026).

Ajetaan puhtaaseen tietokantaan, DEPLEX_TV_JAKELU = TESTI_TV_JAKELU (aja_testit.sh). Käy läpi:
  W1. Asetukset → Televisiot tilastojen alla: paketti, "vain testitelevisioille", televisio versioineen
  W2. Testitelevisio-valinta tallentuu; Julkaise kaikille → jaossa kaikille, nappi poistuu
  W3. Pysäytä / jatka jakelua; puhelimen leveys
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import json
import os
import subprocess
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from etatoisto_testi import tv  # noqa: E402

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
DIR = os.environ.get("TESTI_TV_JAKELU", "/tmp/media-testi/tv-jakelu")
os.makedirs(OUT, exist_ok=True)
FAILS = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def kv():
    out = subprocess.run(["su", "postgres", "-c", "psql -d media -At -c \"select value from kv where key = 'tv_jakelu'\""],
                         capture_output=True, text=True).stdout.strip()
    return json.loads(out) if out else {}


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"), full_page=False)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def main():
    os.makedirs(DIR, exist_ok=True)
    apk = os.urandom(40_000)
    with open(os.path.join(DIR, "media-tv.apk"), "wb") as f:
        f.write(apk)
    with open(os.path.join(DIR, "media-tv.json"), "w", encoding="utf-8") as f:
        json.dump({"versionCode": 12, "versionName": "0.1.0-beta.23", "sha256": hashlib.sha256(apk).hexdigest()}, f)

    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")  # J3: suoraan OIDC-kirjautumiseen (etusivu ohjaa asennukseen tai kirjautumissivulle)
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)

        me = page.request.get(BASE + "/api/me").json()
        hdr = {"X-CSRF-Token": me["csrf"], "Origin": BASE}
        st, js = tv("POST", "/api/laite/pariliitos", {"name": "Olohuoneen TV"})
        page.request.post(BASE + "/api/laite/hyvaksy", headers=hdr, data={"code": js["code"], "approve": True})
        st, tok = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]})
        token, dev = tok["token"], tok["deviceId"]
        tv("GET", "/api/laite/paivitys?versio=11", token=token)

        print("W1. Asetukset → Televisiot")
        page.goto(BASE + "/yllapito?osio=laitteet")  # beta.59: Ylläpito → Laitteet ja sovellukset
        sec = page.locator("[data-tv-admin=tv]")
        expect(sec).to_be_visible(timeout=10000)
        check("otsikko Televisiot", sec.get_by_role("heading", name="Televisiot").is_visible())
        # Ylläpidon tiedot haetaan sivun avauduttua asynkronisesti: odota ne, älä kysy näkyvyyttä heti (kisa).
        try:
            expect(sec.get_by_text("Saatavilla: Deplex TV 0.1.0-beta.23")).to_be_visible(timeout=10000)
            expect(sec.locator(f"[data-tv-laite='{dev}']")).to_be_visible(timeout=10000)
        except AssertionError:
            pass
        check("paketti", sec.get_by_text("Saatavilla: Deplex TV 0.1.0-beta.23").is_visible())
        check("vain testitelevisioille", sec.get_by_text("Jaossa vain testitelevisioille.").is_visible())
        row = sec.locator(f"[data-tv-laite='{dev}']")
        check("televisio listalla", row.get_by_text("Olohuoneen TV").is_visible())
        check("versio ja tila", row.get_by_text("0.1.0-beta.21").is_visible() and row.get_by_text("vanhempi versio").is_visible(),
              row.inner_text())
        check("omassa osiossaan (ei tilastoja samalla sivulla)", page.locator("section[data-stats]").count() == 0)
        sec.scroll_into_view_if_needed()
        shot(page, "beta25_televisiot")

        print("W2. Testitelevisio ja julkaisu")
        row.get_by_label("Testitelevisio").check()
        expect(page.get_by_role("status")).to_have_text("Tallennettu.", timeout=5000)
        check("testitelevisio kannassa", kv().get("testilaitteet") == [dev], kv())
        sec.locator("[data-tv-julkaise]").click()
        expect(page.get_by_role("status")).to_have_text("Julkaistu kaikille televisioille.", timeout=5000)
        expect(sec.get_by_text("Jaossa kaikille televisioille.")).to_be_visible()
        check("julkaisunappi poistui", sec.locator("[data-tv-julkaise]").count() == 0)
        check("vakaa 12 kannassa", kv().get("vakaa") == 12, kv())

        print("W3. Pysäytys ja puhelin")
        sec.locator("[data-tv-pysayta]").click()
        expect(sec.get_by_text("Jakelu on pysäytetty.")).to_be_visible(timeout=5000)
        check("nappi: Jatka jakelua", sec.locator("[data-tv-pysayta]").inner_text().strip() == "Jatka jakelua")
        check("pysäytetty kannassa", kv().get("pysaytetty") is True, kv())
        sec.locator("[data-tv-pysayta]").click()
        expect(sec.get_by_text("Jaossa kaikille televisioille.")).to_be_visible(timeout=5000)
        page.set_viewport_size({"width": 390, "height": 844})
        sec.scroll_into_view_if_needed()
        shot(page, "beta25_televisiot_puhelin")
        overflow = page.evaluate("() => document.documentElement.scrollWidth > window.innerWidth")
        check("ei vaakavieritystä puhelimessa", not overflow)
        print("W4. Puhelinsovelluksen lataus asetuksista (beta.60)")
        page.set_viewport_size({"width": 1440, "height": 900})
        page.goto(BASE + "/asetukset?osio=laite")
        expect(page.locator("section[aria-labelledby=kieli]")).to_be_visible(timeout=10000)
        page.wait_for_load_state("networkidle")
        check("ilman puhelinpakettia ei latausosiota", page.locator("[data-mobiilisovellus]").count() == 0)
        mob = os.urandom(30_000)
        with open(os.path.join(DIR, "media-mobiili.apk"), "wb") as f:
            f.write(mob)
        with open(os.path.join(DIR, "media-mobiili.json"), "w", encoding="utf-8") as f:
            json.dump({"versionCode": 8, "versionName": "0.1.0-alpha.8", "sha256": hashlib.sha256(mob).hexdigest()}, f)
        page.goto(BASE + "/asetukset#sovellus")
        osa = page.locator("[data-mobiilisovellus]")
        expect(osa).to_be_visible(timeout=10000)
        check("#sovellus ohjaa Tämä laite -osioon", "/asetukset?osio=laite" in page.url, page.url)
        check("tietokoneella ohje, ei latauspainiketta", osa.locator("[data-sovellus-muu]").count() == 1 and osa.locator("[data-lataa-sovellus]").count() == 0)
        actx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"},
                                   user_agent="Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Mobile Safari/537.36")
        ap = actx.new_page()
        ap.on("pageerror", lambda e: errors.append(str(e)))
        ap.goto(BASE + "/asetukset?osio=laite")
        nappi = ap.locator("[data-lataa-sovellus]")
        expect(nappi).to_be_visible(timeout=10000)
        check("Android: versio ja koko näkyvät", "0.1.0-alpha.8" in ap.locator("[data-mobiilisovellus]").inner_text(), ap.locator("[data-mobiilisovellus]").inner_text())
        nappi.scroll_into_view_if_needed()
        shot(ap, "beta60_lataa_sovellus")
        with ap.expect_download(timeout=15000) as dl:
            nappi.click()
        polku = dl.value.path()
        with open(polku, "rb") as f:
            saatu = f.read()
        check("lataus: oikea tiedosto ja nimi", saatu == mob and dl.value.suggested_filename == "media-0.1.0-alpha.8.apk", dl.value.suggested_filename)
        check("ei vaakavieritystä (Android)", not ap.evaluate("() => document.documentElement.scrollWidth > window.innerWidth"))
        ap.goto(BASE + "/asetukset")
        ap.locator("[data-asetushaku]:visible").first.fill("android")
        expect(ap.locator("[data-hakutulokset] a").first).to_be_visible(timeout=5000)
        check("haku 'android' → Tämä laite", "osio=laite" in ap.locator("[data-hakutulokset] a").first.get_attribute("href"))

        # Kirjautumista edeltävä /api/me 401 on odotettu (kuten muissa selaintesteissä).
        real = [e for e in errors if "401" not in e and "favicon" not in e]
        check("ei konsolivirheitä", not real, real)
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Televisiot selaimessa OK")


if __name__ == "__main__":
    main()
