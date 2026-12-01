#!/usr/bin/env python3
"""Karuselli, versiovalinta ja oppaan luokat selaimessa (beta.15): Playwright + Chromium.

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Testi-Jellyfiniin lisätään versiot ja ydin
käynnistetään uudelleen. Käy läpi:
  K1. karuselli: pisteitä yhtä monta kuin nostoja, vaihtuu itsestään, pysähtyy hiiren ollessa
      päällä ja taukopainikkeesta, pisteestä ja nuolesta oikea nosto, liikkeen rajoitus = ei vaihtoa
  K2. puhelimen leveys: ei vaakavieritystä, pisteet näkyvät, nuolet piilossa
  K3. versiovalinta: kolme versiota nimineen, vaihto korvaa osoitteen (ei uutta historiaa), Katso
      toistaa valitun version; tavallisella elokuvalla ei valintaa
  K4. opas: Kaikki / Elokuvat / Urheilu; luokkalista aikajärjestyksessä, vain sen luokan ohjelmia,
      ohjelmatiedot aukeavat, Kaikki palauttaa ruudukon; puhelimella ei vaakavieritystä
  K5. ei virheitä selaimen konsolissa
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import json
import os
import sys
import time
import urllib.request

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import ydin_log_count  # noqa: E402
from toisto_testi import restart_core  # noqa: E402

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


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def active(page):
    return page.evaluate("[...document.querySelectorAll('.hero .dot')].findIndex(d => d.getAttribute('aria-current') === 'true')")


def running(page):
    return page.locator(".hero .dot.run").count() == 1


def main():
    req = urllib.request.Request("http://127.0.0.1:9200/_test/versions", data=b"{}", method="POST", headers={"Content-Type": "application/json"})
    urllib.request.urlopen(req).read()
    before = ydin_log_count("elokuvien versiot koottu")
    if not restart_core():
        print("ydin ei käynnistynyt"); sys.exit(1)
    end = time.time() + 20
    while ydin_log_count("elokuvien versiot koottu") <= before and time.time() < end:
        time.sleep(0.3)

    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI", extra_http_headers={"X-Real-Ip": "10.20.1.12"})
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

        print("K1. Karuselli")
        home = page.evaluate("fetch('/api/home').then(r => r.json())")
        heroes = home["heroes"]
        page.mouse.move(1430, 890)
        dots = page.locator(".hero .dot")
        check("pisteitä yhtä monta kuin nostoja", dots.count() == len(heroes) and len(heroes) >= 2, (dots.count(), len(heroes)))
        check("ensimmäinen nosto ensin", active(page) == 0 and page.locator(".hero h1").inner_text().strip() == heroes[0]["name"])
        check("vaihto käynnissä (palkki täyttyy)", running(page))
        shot(page, "K1_karuselli")
        t0 = time.time()
        page.wait_for_function("() => [...document.querySelectorAll('.hero .dot')].findIndex(d => d.getAttribute('aria-current') === 'true') === 1", timeout=12000)
        took = time.time() - t0
        check("vaihtuu itsestään noin 8 sekunnissa", 5 < took < 10.5, round(took, 1))
        check("otsikko vaihtui toiseen nostoon", page.locator(".hero h1").inner_text().strip() == heroes[1]["name"])
        page.locator(".hero h1").hover()
        page.wait_for_timeout(200)
        check("hiiri noston päällä: vaihto pysähtyy", not running(page))
        page.mouse.move(1430, 890)
        page.wait_for_timeout(200)
        check("hiiri pois: vaihto jatkuu", running(page))
        page.locator(".hero .pause").click()
        page.mouse.move(1430, 890)
        page.locator("body").evaluate("() => document.activeElement && document.activeElement.blur()")
        page.wait_for_timeout(200)
        check("taukopainike pysäyttää", not running(page) and page.locator(".hero .pause").get_attribute("aria-pressed") == "true")
        page.locator(".hero .pause").click()
        page.locator("body").evaluate("() => document.activeElement && document.activeElement.blur()")
        page.mouse.move(1430, 890)
        page.wait_for_timeout(200)
        check("taukopainike uudelleen: jatkuu", running(page) and page.locator(".hero .pause").get_attribute("aria-pressed") == "false")
        dots.nth(2).click()
        page.wait_for_timeout(300)
        check("pisteestä kolmas nosto", active(page) == 2 and page.locator(".hero h1").inner_text().strip() == heroes[2]["name"])
        check("kohdistus nostossa: vaihto pysähtyy", not running(page))
        page.locator(".hero .arrow").nth(1).click()
        page.wait_for_timeout(300)
        check("seuraava-nuoli", active(page) == 3 % len(heroes))
        page.locator(".hero .arrow").nth(0).click()
        page.wait_for_timeout(300)
        check("edellinen-nuoli", active(page) == 2)
        href = page.locator(".hero .actions a.btn.primary").get_attribute("href")
        check("Katso-painike vie nykyiseen nostoon", href == f"/katso/{heroes[2]['id']}", href)
        state = ctx.storage_state()

        rm = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI", reduced_motion="reduce", storage_state=state,
                                 extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        pr = rm.new_page()
        pr.on("pageerror", lambda e: errors.append(str(e)))
        pr.goto(BASE + "/")
        expect(pr.locator("section.hero")).to_be_visible(timeout=10000)
        pr.mouse.move(1430, 890)
        pr.wait_for_timeout(300)
        check("liikkeen rajoitus: ei automaattista vaihtoa eikä taukopainiketta", not running(pr) and pr.locator(".hero .pause").count() == 0)
        pr.locator(".hero .dot").nth(1).click()
        check("liikkeen rajoitus: pisteillä voi silti vaihtaa", pr.locator(".hero h1").inner_text().strip() == heroes[1]["name"])
        rm.close()

        print("K2. Puhelimen leveys")
        mob = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", is_mobile=True, has_touch=True, storage_state=state,
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        pm = mob.new_page()
        pm.on("pageerror", lambda e: errors.append(str(e)))
        pm.goto(BASE + "/")
        expect(pm.locator("section.hero")).to_be_visible(timeout=10000)
        width = pm.evaluate("document.documentElement.scrollWidth")
        check("ei vaakavieritystä", width <= 390, width)
        box = pm.locator(".hero .controls").bounding_box()
        check("pisteet ja taukopainike ruudulla", box and box["x"] >= 0 and box["x"] + box["width"] <= 390, box)
        check("nuolet piilossa puhelimella", not pm.locator(".hero .arrow").first.is_visible())
        shot(pm, "K2_karuselli_puhelin")

        print("K3. Versiovalinta")
        page.goto(BASE + f"/kohde/{gid('v-lumi-en')}")
        expect(page.locator("nav.versions")).to_be_visible(timeout=10000)
        chips = page.locator("nav.versions a.vchip")
        labels = [x.strip() for x in page.locator("nav.versions .vl").all_inner_texts()]
        check("kolme versiota nimineen", labels == ["Englanti · 1080p", "Suomeksi puhuttu · 1080p", "Suomeksi puhuttu · SD"], labels)
        check("nykyinen merkitty", chips.nth(0).get_attribute("aria-current") == "true")
        shot(page, "K3_versiot")
        hist = page.evaluate("history.length")
        chips.nth(1).click()
        page.wait_for_url(f"**/kohde/{gid('v-lumi-fi')}")
        expect(chips.nth(1)).to_have_attribute("aria-current", "true")
        check("vaihto korvaa osoitteen (ei uutta historiaa)", page.evaluate("history.length") == hist, (hist, page.evaluate("history.length")))
        check("Katso toistaa valitun version", page.locator(".actions a.btn.primary").get_attribute("href") == f"/katso/{gid('v-lumi-fi')}")
        check("otsikko pysyi näkyvissä vaihdon ajan", page.locator("h1#otsikko").is_visible())
        page.goto(BASE + f"/kohde/{gid('v-osa1')}")
        expect(page.locator("nav.versions")).to_be_visible(timeout=10000)
        labels = [x.strip() for x in page.locator("nav.versions .vl").all_inner_texts()]
        check("osat näkyvät", labels == ["SD · osa 1", "SD · osa 2"], labels)
        page.goto(BASE + f"/kohde/{gid('v-tayde')}")
        expect(page.locator("nav.versions")).to_be_visible(timeout=10000)
        labels = [x.strip() for x in page.locator("nav.versions .vl").all_inner_texts()]
        check("näyte merkitty ja viimeisenä", labels == ["Englanti · 720p", "Englanti · 720p · näyte"], labels)
        page.goto(BASE + f"/kohde/{gid('m1')}")
        expect(page.locator("h1#otsikko")).to_be_visible(timeout=10000)
        check("tavallisella elokuvalla ei versiovalintaa", page.locator("nav.versions").count() == 0)
        page.goto(BASE + "/kirjasto/" + page.evaluate("fetch('/api/libraries').then(r => r.json()).then(j => j.libraries.find(l => l.name === 'Elokuvat').id)"))
        expect(page.locator(".grid a.poster").first).to_be_visible(timeout=10000)
        names = [x.strip() for x in page.locator(".grid a.poster").all_inner_texts()]
        check("kirjastossa Lumikuningatar kerran", sum("Lumikuningatar" in n for n in names) == 1, names)

        print("K4. Oppaan luokat")
        movies = {p["name"] for p in page.evaluate("fetch('/api/livetv/guide?kind=movie').then(r => r.json())")["programs"]}
        sports = {p["name"] for p in page.evaluate("fetch('/api/livetv/guide?kind=sports').then(r => r.json())")["programs"]}
        page.goto(BASE + "/tv?nakyma=opas")
        expect(page.locator(".kinds")).to_be_visible(timeout=10000)
        expect(page.locator(".grid")).to_be_visible(timeout=10000)
        check("Kaikki valittuna, ruudukko näkyy", page.locator(".kinds .chip.on").inner_text().strip() == "Kaikki")
        page.locator(".kinds .chip", has_text="Elokuvat").click()
        page.wait_for_url("**luokka=elokuvat**")
        expect(page.locator(".catlist").first).to_be_visible(timeout=10000)
        titles = [x.strip() for x in page.locator(".catrow .pt").all_inner_texts()]
        check("luokkalistalla vain elokuvia", titles and set(titles) <= movies, (set(titles) - movies, len(titles)))
        check("ruudukko ja päivävalinnat piilossa", page.locator(".grid").count() == 0 and page.locator(".days").count() == 0)
        heads = [x.strip() for x in page.locator(".catday h2").all_inner_texts()]
        # 7.11.2026: myöhään illalla testioppaassa ei ole enää tämän päivän elokuvia → ensimmäinen ryhmä on Huomenna.
        ilta = __import__("datetime").datetime.now().hour >= 20
        check("päivittäin ryhmitelty, alkaen tänään", len(heads) >= 5 and (heads[0] == "Tänään" or (ilta and heads[0] == "Huomenna")), heads)
        starts = page.evaluate("[...document.querySelectorAll('.catrow .at')].map(e => e.textContent)")
        eka = starts[: page.locator(".catday").first.locator(".catrow").count()]
        # 8.11.2026: puolenyön jälkeen ensimmäisenä voi olla eilen illalla alkanut, yhä käynnissä oleva ohjelma (esim. 22.30).
        if len(eka) > 1 and eka[0] > eka[1] and eka[0] >= "18":
            eka = eka[1:]
        check("ensimmäisen päivän ohjelmat aikajärjestyksessä", eka == sorted(eka), starts[:6])
        shot(page, "K4_opas_elokuvat")
        page.locator(".catrow").first.click()
        expect(page.locator("dialog[open]")).to_be_visible(timeout=5000)
        check("ohjelmatiedot aukeavat", page.locator("dialog[open]").inner_text().find(titles[0]) >= 0)
        page.keyboard.press("Escape")
        page.locator(".kinds .chip", has_text="Urheilu").click()
        page.wait_for_url("**luokka=urheilu**")
        expect(page.locator(".catlist").first).to_be_visible(timeout=10000)
        titles = [x.strip() for x in page.locator(".catrow .pt").all_inner_texts()]
        check("urheilulistalla vain urheilua", titles and set(titles) <= sports, set(titles) - sports)
        page.locator(".kinds .chip", has_text="Kaikki").click()
        expect(page.locator(".grid")).to_be_visible(timeout=10000)
        check("Kaikki palauttaa ruudukon", "luokka" not in page.url, page.url)
        pm.goto(BASE + "/tv?nakyma=opas&luokka=elokuvat")
        expect(pm.locator(".catlist").first).to_be_visible(timeout=10000)
        width = pm.evaluate("document.documentElement.scrollWidth")
        check("puhelimella luokkalista ilman vaakavieritystä", width <= 390, width)
        shot(pm, "K4_opas_puhelin")
        mob.close()

        serious = [e for e in errors if "401" not in e]
        check("ei virheitä selaimen konsolissa", not serious, serious[:5])
        browser.close()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki karusellin, versioiden ja oppaan selaintestit läpi.")


if __name__ == "__main__":
    main()
