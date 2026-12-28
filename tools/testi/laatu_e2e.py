#!/usr/bin/env python3
"""Laatuvalinta selaimessa (beta.14): Playwright + Chromium paikallista testipinoa vastaan.

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  L1. kotona: laatupainike (HD) ääniraita/tekstityspainikkeiden jälkeen, ötökkä yhä heti
      tekstitysvalinnan vasemmalla puolella (beta.12:n vaatimus), valikossa neljä vaihtoehtoa
  L2. valinta 720p: toisto alkaa uudelleen samasta kohdasta, ydin pyytää 4 Mbit/s ja
      1280×720, merkki 720, valinta säilyy sivun uudelleenlatauksessa (laitekohtainen)
  L3. kodin ulkopuolelta (toinen selainkonteksti): automaattinen = 1080p, valikossa selite
  L4. kuvakkeet sivun otsakkeessa ja selaimen välilehdellä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import json
import os
import sys
import urllib.request

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"))


def jf_infos():
    with urllib.request.urlopen("http://127.0.0.1:9200/_test/state") as r:
        return json.load(r)["playback_infos"]


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def playing(page, timeout=15000):
    page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentTime > 1.2 && !v.paused; }", timeout=timeout)


def open_movie(page, name):
    page.locator("header nav a", has_text="Elokuvat").click()
    expect(page.locator("h1", has_text="Elokuvat")).to_be_visible()
    page.wait_for_timeout(400)
    page.locator(".grid a.poster", has_text=name).click()
    expect(page.locator("h1#otsikko")).to_be_visible()
    page.get_by_role("link", name="Katso").first.click()
    playing(page)


def controls(page):
    page.mouse.move(700, 450)
    page.wait_for_timeout(300)
    return page.evaluate("(() => [...document.querySelectorAll('.controls button, .bar button, button.icon')]"
                         ".filter(b => b.offsetParent).map(b => b.dataset.menu || b.getAttribute('aria-label') || '')"
                         ")()")


def main():
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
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

        print("L4. Kuvakkeet")
        links = page.evaluate("[...document.querySelectorAll('link[rel~=icon], link[rel=apple-touch-icon], link[rel=manifest]')].map(l => new URL(l.href).pathname)")
        check("otsakkeessa favicon.ico, favicon.svg, apple-touch-icon ja manifesti",
              set(links) >= {"/favicon.ico", "/favicon.svg", "/apple-touch-icon.png", "/manifest.webmanifest"}, links)
        man = page.evaluate("fetch('/manifest.webmanifest').then(r => r.json())")
        check("manifestissa 192, 512 ja maskattava kuvake", {i["src"] for i in man["icons"]} >= {"/icon-192.png", "/icon-512.png", "/icon-maskable-512.png"}, man)

        print("L1. Laatupainike kotona")
        open_movie(page, "Vanha elokuva")
        order = controls(page)
        check("laatupainike näkyy", "quality" in order, order)
        bug_ok = page.evaluate("(() => { const s = document.querySelector('button[data-menu=subs]'); const p = s && s.previousElementSibling;"
                               " return !s || (!!p && p.getAttribute('aria-label') === 'Ilmoita bugi'); })()")
        check("ötökkä yhä heti tekstitysvalinnan vasemmalla puolella", bug_ok)
        mark = page.locator("button[data-menu=quality] .quality-mark").inner_text()
        check("kotona merkki HD (alkuperäinen)", mark == "HD", mark)
        page.locator("button[data-menu=quality]").click()
        opts = [x.strip() for x in page.locator(".menu [role=menuitemradio]").all_inner_texts()]
        check("valikossa viisi vaihtoehtoa, automaattinen valittuna, 480p viimeisenä",
              len(opts) == 5 and opts[-1].startswith("480p") and opts[0].startswith("Automaattinen") and "kotona alkuperäinen" in opts[0]
              and page.locator(".menu [role=menuitemradio][aria-checked=true]").inner_text().startswith("Automaattinen"), opts)
        shot(page, "L1_laatuvalikko_kotona")

        print("L2. Valinta 720p")
        at = page.evaluate("document.querySelector('video').currentTime")
        before = len(jf_infos())
        page.locator(".menu [role=menuitemradio]", has_text="720p").click()
        # Vanha video soi vielä hetken valinnan jälkeen, joten pelkkä soittimen tila täyttyisi heti
        # (ensimmäinen ajo luki pyynnöt liian aikaisin). Odotetaan ensin uutta toistopyyntöä.
        for _ in range(100):
            if len(jf_infos()) > before:
                break
            page.wait_for_timeout(100)
        page.wait_for_function(f"() => {{ const v = document.querySelector('video'); return v && v.currentTime >= {max(at - 1, 0.5)} && !v.paused; }}", timeout=15000)
        # 8.11.2026: vanha video voi täyttää ehdon juuri ennen kuin uusi lähde kiinnittyy (hetkellisesti 0 s);
        # odotetaan vaihto ja tarkistetaan ehto uudelleen uudesta lähteestä.
        page.wait_for_timeout(1500)
        page.wait_for_function(f"() => {{ const v = document.querySelector('video'); return v && v.currentTime >= {max(at - 1, 0.5)} && !v.paused; }}", timeout=15000)
        infos = jf_infos()[before:]
        check("toisto jatkui samasta kohdasta", page.evaluate("document.querySelector('video').currentTime") >= max(at - 1, 0.5))
        check("toisto pyysi 4 Mbit/s", any(i["body"] and i["body"].get("MaxStreamingBitrate") == 4_000_000 for i in infos),
              [i["body"].get("MaxStreamingBitrate") for i in infos if i["body"]])
        src = page.evaluate("(() => { const v = document.querySelector('video'); return v.currentSrc || ''; })()")
        page.mouse.move(700, 450)
        page.wait_for_timeout(300)
        mark = page.locator("button[data-menu=quality] .quality-mark").inner_text()
        check("merkki 720", mark == "720", mark)
        stored = page.evaluate("[localStorage.getItem('media.laatu.koti'), localStorage.getItem('media.laatu.ulkona')]")
        check("valinta tallessa tällä laitteella kotona (beta.33: paikkakohtainen)", stored == ["720p", None], stored)
        page.reload()
        playing(page)
        page.mouse.move(700, 450)
        page.wait_for_timeout(300)
        check("valinta säilyy uudelleenlatauksessa", page.locator("button[data-menu=quality] .quality-mark").inner_text() == "720")
        # 0.43.0: 480p hyvin hitaalle yhteydelle.
        before = len(jf_infos())
        page.locator("button[data-menu=quality]").click()
        page.locator(".menu [role=menuitemradio]", has_text="480p").click()
        for _ in range(100):
            if len(jf_infos()) > before:
                break
            page.wait_for_timeout(100)
        playing(page)
        page.mouse.move(700, 450)
        page.wait_for_timeout(1500)
        check("480p: pyyntö 1,5 Mbit/s", any(i["body"] and i["body"].get("MaxStreamingBitrate") == 1_500_000 for i in jf_infos()[before:]),
              [i["body"].get("MaxStreamingBitrate") for i in jf_infos()[before:] if i["body"]])
        check("merkki 480", page.locator("button[data-menu=quality] .quality-mark").inner_text() == "480")
        page.locator("button[data-menu=quality]").click()
        page.locator(".menu [role=menuitemradio]", has_text="Automaattinen").click()
        playing(page)
        check("automaattinen poistaa tallennetun valinnan", page.evaluate("localStorage.getItem('media.laatu') ?? localStorage.getItem('media.laatu.koti')") is None)
        # beta.33: vanha yhteinen valinta ei saa jäädä "automaattisen" alle
        page.evaluate("localStorage.setItem('media.laatu', '720p')")
        page.reload()
        playing(page)
        page.mouse.move(700, 450)
        page.wait_for_timeout(300)
        check("vanha yhteinen valinta on oletus", page.locator("button[data-menu=quality] .quality-mark").inner_text() == "720")
        page.locator("button[data-menu=quality]").click()
        page.locator(".menu [role=menuitemradio]", has_text="Automaattinen").click()
        playing(page)
        tila = page.evaluate("['media.laatu', 'media.laatu.koti', 'media.laatu.ulkona'].map(k => localStorage.getItem(k))")
        check("automaattinen kotona: vanha valinta siirtyy kodin ulkopuolelle", tila == [None, None, "720p"], tila)
        page.evaluate("localStorage.removeItem('media.laatu.ulkona')")

        print("L3. Kodin ulkopuolelta")
        ctx2 = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", is_mobile=True, has_touch=True,
                                   extra_http_headers={"X-Real-Ip": "203.0.113.7"}, storage_state=ctx.storage_state())
        page2 = ctx2.new_page()
        page2.on("pageerror", lambda e: errors.append(str(e)))
        page2.goto(BASE + "/katso/" + page.evaluate("location.pathname").rsplit("/", 1)[-1])
        playing(page2)
        page2.locator("video").tap()
        page2.wait_for_timeout(300)
        mark = page2.locator("button[data-menu=quality] .quality-mark").inner_text()
        check("puhelimessa kodin ulkopuolella merkki 1080", mark == "1080", mark)
        page2.locator("button[data-menu=quality]").tap()
        opts = [x.strip() for x in page2.locator(".menu [role=menuitemradio]").all_inner_texts()]
        check("automaattinen: kodin ulkopuolella 1080p", opts and "kodin ulkopuolella 1080p" in opts[0], opts)
        check("selite rajasta näkyy", page2.locator(".menu .menu-note").is_visible())
        width = page2.evaluate("document.documentElement.scrollWidth")
        check("ei vaakavieritystä puhelimen leveydellä", width <= 390, width)
        # Ylivuoto kiinteän soitinkerroksen sisällä ei näy scrollWidthissä: tarkistetaan, että
        # otsikko, valikko ja painikkeet ovat kokonaan ruudulla (ensimmäinen versio siirsi näkymää).
        box = page2.evaluate("""(() => { const r = (s) => { const e = document.querySelector(s); if (!e) return null;
            const b = e.getBoundingClientRect(); return [Math.round(b.left), Math.round(b.right)]; };
            return { h1: r('h1'), menu: r('.menu'), quality: r('button[data-menu=quality]'), sx: window.scrollX, vw: window.innerWidth }; })()""")
        inside = all(v is None or (v[0] >= 0 and v[1] <= box["vw"]) for k, v in box.items() if k in ("h1", "menu", "quality"))
        check("otsikko, valikko ja laatupainike ruudulla, näkymä ei siirry", inside and box["sx"] == 0, box)
        shot(page2, "L3_laatuvalikko_puhelin")
        ctx2.close()

        # Kirjautumista edeltävä /api/me = 401 on odotettu (kuten muissa selaintesteissä). Toisin
        # kuin niissä, favicon-virheitä ei suodateta: kuvakkeiden pitää nyt löytyä.
        serious = [e for e in errors if "401" not in e]
        check("ei virheitä selaimen konsolissa (myös kuvakkeet löytyvät)", not serious, serious[:5])
        browser.close()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki laatuvalinnan selaintestit läpi.")


if __name__ == "__main__":
    main()
