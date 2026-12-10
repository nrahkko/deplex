#!/usr/bin/env python3
"""0.23.0: verkkokäyttöliittymä Android-hybridin sisällä (lib/android.ts).

Sovelluksen WebView lisää sivulle `window.deplexAndroid`-olion. Testi jäljittelee sitä (kirjaa viestit) ja tarkistaa,
että sivu ohjaa natiiviin näkymään sen, minkä sovellus hoitaa itse:

  A1 ilman siltaa kaikki toimii kuten selaimessa (sivulla ei puhelinsovelluksen korttia)
  A2 asetuksissa Puhelinsovellus-kortti: Sovelluksen asetukset ja Ladatut
  A3 elokuvan toisto → toista {id, alku}, sivu palaa edelliseen näkymään, video ei ala sivulla
  A4 lataus kohteen sivulta → lataa {id}
  A5 albumin soitto → musiikki {kappaleet, alku}, sivun oma soitin ei käynnisty
  A6 profiilin vaihto → profiilit; uloskirjautuminen → ulos (sivun istunto jää ennalleen)
  A7 istunnolla ei profiilia → sivu odottaa ja pyytää profiilia sovellukselta (kerran)
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import check, FAILS, kirjaudu  # noqa: E402

BASE = "http://localhost:8080"
SILTA = """
window.__viestit = [];
window.deplexAndroid = { postMessage: (s) => window.__viestit.push(JSON.parse(s)) };
"""


def viestit(page):
    return page.evaluate("() => window.__viestit || []")


def main():
    with sync_playwright() as pw:
        browser = pw.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-android", "Android Testi", ["role-admin"], viewport=(412, 915))

        print("A1. Selain ilman siltaa")
        page.goto(BASE + "/asetukset?osio=laite")
        expect(page.locator("h1, h2").first).to_be_visible()
        check("ei puhelinsovelluksen korttia selaimessa", page.locator("[data-puhelinsovellus]").count() == 0)

        ctx.add_init_script(SILTA)
        page.reload()

        print("A2. Puhelinsovellus-kortti")
        page.goto(BASE + "/asetukset?osio=laite")
        kortti = page.locator("[data-puhelinsovellus]")
        expect(kortti).to_be_visible(timeout=10000)
        page.locator("[data-sovelluksen-asetukset]").click()
        page.locator("[data-sovelluksen-lataukset]").click()
        v = viestit(page)
        check("asetukset ja lataukset sovellukselle", [m["t"] for m in v] == ["asetukset", "lataukset"], v)

        print("A3. Elokuvan toisto natiiviin soittimeen")
        elokuvat = page.evaluate("async () => (await (await fetch('/api/items?type=movie&limit=10')).json()).items")
        mid = elokuvat[0]["id"]
        page.goto(BASE + f"/kohde/{mid}")
        expect(page.locator(".actions .btn.primary")).to_be_visible(timeout=10000)
        page.locator(".actions .btn.primary").click()
        page.wait_for_function("() => (window.__viestit||[]).some(m => m.t === 'toista')", timeout=10000)
        v = [m for m in viestit(page) if m["t"] == "toista"]
        check("toista: kohde ja aloituskohta", v and v[0]["id"] == mid and isinstance(v[0]["alku"], (int, float)), v)
        page.wait_for_url(f"**/kohde/{mid}", timeout=10000)
        check("sivu palasi kohteen sivulle", f"/kohde/{mid}" in page.url, page.url)
        check("sivulla ei videota toistossa", page.evaluate("() => [...document.querySelectorAll('video')].every(v => v.paused)"))

        print("A4. Lataus sovellukseen")
        lataa = page.locator("[data-lataa]")
        try:
            expect(lataa).to_be_visible(timeout=10000)
        except AssertionError:
            pass
        if lataa.count():
            lataa.click()
            v = [m for m in viestit(page) if m["t"] == "lataa"]
            check("lataa: kohde", v and v[0]["id"] == mid, v)
            expect(page.locator("[data-lataus-viesti]")).to_be_visible()
        else:
            check("latausnappi näkyy (lataus sallittu testiprofiilille)", False, "ei nappia")

        print("A5. Musiikki sovelluksen soittimeen")
        albumit = page.evaluate("async () => (await (await fetch('/api/music/albums?limit=5')).json())")
        lista = albumit.get("items") or albumit.get("albums") or []
        if lista:
            aid = lista[0]["id"]
            page.goto(BASE + f"/albumi/{aid}")
            nappi = page.locator(".btn.primary[data-autofocus]")
            expect(nappi).to_be_enabled(timeout=10000)
            nappi.click()
            page.wait_for_function("() => (window.__viestit||[]).some(m => m.t === 'musiikki')", timeout=5000)
            v = [m for m in viestit(page) if m["t"] == "musiikki"][-1]
            check("musiikki: kappaleet ja alku", len(v["kappaleet"]) >= 1 and v["alku"] == 0 and all(k.get("type") == "track" for k in v["kappaleet"]), v)
            check("sivun oma soitin ei käynnistynyt", page.locator(".miniplayer, [data-minisoitin]").count() == 0
                  or page.evaluate("() => [...document.querySelectorAll('audio')].every(a => a.paused)"))
        else:
            check("testikirjastossa albumi", False, albumit)

        print("A6. Profiilin vaihto ja uloskirjautuminen sovellukselle")
        page.goto(BASE + "/")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        page.evaluate("() => { window.__viestit = []; }")
        page.locator("header .profile button.who").click()
        vaihda = page.get_by_role("menuitem", name="Vaihda profiilia").or_(page.get_by_role("button", name="Vaihda profiilia"))
        vaihda.first.click()
        v = viestit(page)
        check("profiilin vaihto → profiilit", [m["t"] for m in v] == ["profiilit"], v)
        me = page.evaluate("async () => (await (await fetch('/api/me')).json())")
        check("sivun istunto ja profiili ennallaan", (me.get("profile") or {}).get("id") is not None, me.get("profile"))
        page.evaluate("() => { window.__viestit = []; }")
        page.locator("header .profile button.who").click()
        ulos = page.get_by_role("menuitem", name="Kirjaudu ulos").or_(page.get_by_role("button", name="Kirjaudu ulos"))
        ulos.first.click()
        v = viestit(page)
        check("uloskirjautuminen → ulos", [m["t"] for m in v] == ["ulos"], v)
        me = page.evaluate("async () => (await fetch('/api/me')).status")
        check("sivun istunto ennallaan (sovellus päättää istunnot)", me == 200, me)

        print("A7. Ei profiilia → sovellus valitsee")
        page.evaluate("async () => { const me = await (await fetch('/api/me')).json(); await fetch('/api/session/profile', {method:'DELETE', headers:{'X-CSRF-Token': me.csrf}}); }")
        page.goto(BASE + "/")
        expect(page.locator("[data-android-odottaa]")).to_be_attached(timeout=10000)
        page.wait_for_timeout(800)
        v = [m["t"] for m in viestit(page)]
        check("profiilit pyydetty kerran", v.count("profiilit") == 1 and "istunto" not in v, v)
        check("profiilivalintaa ei näytetä sivulla", page.locator(".picker, [data-profiilivalinta]").count() == 0)

        vakavat = [e for e in errors if "favicon" not in e]
        check("ei konsolivirheitä", not vakavat, vakavat[:3])
        browser.close()
    print(f"\n{'Android-silta toimii.' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
