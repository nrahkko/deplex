#!/usr/bin/env python3
"""Ulkoasut (0.37.0): Playwright + Chromium paikallista testipinoa vastaan (tuore tietokanta).

  U1. Asetukset → Profiili: viisi ulkoasua, Deplex valittuna; valinta vaihtaa juuren data-ulkoasu-attribuutin
  U2. Teatteri: värit muuttujissa, rivien kortit vaakakuvina (16:9), kuvakaappaus
  U3. Meripihka: sivupalkki leveällä näytöllä, sisältö sen vieressä; puhelimella yläpalkki, ei vaakavieritystä
  U4. Keskiyö: kirjastoruudut etusivulla; Turkoosi: musta yläpalkki; valinta säilyy uudelleenlatauksessa
  U5. Ylläpito: pakotus kaikille (asetuksissa ilmoitus), pakotuksen poisto palauttaa profiilin oman valinnan
  U6. Ulkoasupaketti: lisäys tiedostoista, CSS ja kuva tarjoillaan oikein (nosniff), valinta lataa CSS:n,
      vaarallinen CSS (@import, ulkoinen url) hylätään, poisto palauttaa profiilin Deplex-ulkoasuun
  U7. Ei JavaScript-virheitä (paitsi odotetut 400-vastaukset)
"""
import base64
import os
import sys
import tempfile

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []

PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
)


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def root(page, attr):
    return page.evaluate(f"document.documentElement.dataset.{attr}")


def var(page, name):
    return page.evaluate(f"getComputedStyle(document.documentElement).getPropertyValue('{name}').trim()")


def valitse(page, skin):
    page.goto(BASE + "/asetukset?osio=profiili")
    expect(page.locator(f"[data-ulkoasu-valinta={skin}]")).to_be_visible(timeout=8000)
    page.click(f"[data-ulkoasu-valinta={skin}]")
    odota(page, skin)


def odota(page, skin, ms=8000):
    for _ in range(ms // 100):
        if root(page, "ulkoasu") == skin:
            return
        page.wait_for_timeout(100)


def etusivu(page):
    page.goto(BASE + "/")
    expect(page.locator("[data-osa='rivi']").first).to_be_visible(timeout=15000)
    page.wait_for_timeout(900)


def leveys_yli(page):
    return page.evaluate("document.documentElement.scrollWidth > window.innerWidth + 1")


def main():
    console_errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI", extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and console_errors.append(m.text))
        page.on("pageerror", lambda e: console_errors.append(str(e)))

        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=15000)
        console_errors.clear()

        print("U1. Valinta asetuksissa")
        page.goto(BASE + "/asetukset?osio=profiili")
        expect(page.locator("[data-ulkoasut]")).to_be_visible(timeout=8000)
        ids = page.locator("[data-ulkoasu-valinta]").evaluate_all("els => els.map(e => e.dataset.ulkoasuValinta)")
        check("viisi ulkoasua", ids == ["deplex", "teatteri", "meripihka", "keskiyo", "turkoosi"], ids)
        check("Deplex valittuna", page.locator("[data-ulkoasu-valinta=deplex]").get_attribute("aria-checked") == "true")
        check("juuressa deplex", root(page, "ulkoasu") == "deplex")
        check("teemavalinta näkyy Deplex-ulkoasussa", page.locator("[data-kuvateemat]").count() == 1)
        page.screenshot(path=os.path.join(OUT, "U1-valinta.png"), full_page=True)

        print("U2. Teatteri")
        valitse(page, "teatteri")
        check("teemavalinta piilossa, värit ulkoasusta", page.locator("[data-kuvateemat]").count() == 0 and page.locator("[data-ulkoasu-varit]").count() == 1)
        check("tausta #141414", var(page, "--night-0") == "#141414", var(page, "--night-0"))
        check("korostus punainen", var(page, "--sun") == "#e50914", var(page, "--sun"))
        etusivu(page)
        kortti = page.locator("[data-osa='rivi'] [data-osa='kortti'] .art").first
        box = kortti.bounding_box()
        check("rivin kortti vaakakuva (16:9)", box and 1.6 < box["width"] / box["height"] < 1.9, box)
        page.screenshot(path=os.path.join(OUT, "U2-teatteri.png"))

        print("U3. Meripihka")
        valitse(page, "meripihka")
        etusivu(page)
        ylapalkki = page.locator("[data-osa='ylapalkki']").bounding_box()
        check("sivupalkki vasemmalla", ylapalkki and ylapalkki["x"] == 0 and ylapalkki["height"] > 800 and ylapalkki["width"] < 260, ylapalkki)
        sisalto = page.locator("#sisalto").bounding_box()
        check("sisältö sivupalkin vieressä", sisalto and sisalto["x"] >= ylapalkki["width"] - 1, sisalto)
        check("rivin kortti pystyjuliste", (lambda b: b and b["height"] > b["width"])(page.locator("[data-osa='rivi'] [data-osa='kortti'] .art").first.bounding_box()))
        page.screenshot(path=os.path.join(OUT, "U3-meripihka.png"))
        page.set_viewport_size({"width": 390, "height": 844})
        page.wait_for_timeout(400)
        check("puhelimella yläpalkki", page.locator("[data-osa='ylapalkki']").bounding_box()["height"] < 120)
        check("puhelimella ei vaakavieritystä", not leveys_yli(page))
        page.screenshot(path=os.path.join(OUT, "U3-meripihka-puhelin.png"))
        page.goto(BASE + "/asetukset?osio=profiili")
        page.wait_for_timeout(500)
        check("asetukset puhelimella ilman vaakavieritystä", not leveys_yli(page))
        page.screenshot(path=os.path.join(OUT, "U3-asetukset-puhelin.png"), full_page=True)
        page.set_viewport_size({"width": 1440, "height": 900})

        print("U4. Keskiyö ja Turkoosi")
        valitse(page, "keskiyo")
        etusivu(page)
        check("kirjastoruudut näkyvät", page.locator("[data-osa='kirjastoruudut'] a").count() >= 2, page.locator("[data-osa='kirjastoruudut'] a").count())
        check("nostokuva kehyksessä", page.evaluate("getComputedStyle(document.querySelector('[data-osa=nosto]')).borderRadius") != "0px")
        page.screenshot(path=os.path.join(OUT, "U4-keskiyo.png"))
        valitse(page, "turkoosi")
        etusivu(page)
        check("musta yläpalkki", page.evaluate("getComputedStyle(document.querySelector('[data-osa=ylapalkki]')).backgroundColor") == "rgb(0, 0, 0)")
        page.screenshot(path=os.path.join(OUT, "U4-turkoosi.png"))
        page.reload()
        odota(page, "turkoosi")
        check("valinta säilyy uudelleenlatauksessa", root(page, "ulkoasu") == "turkoosi")
        valitse(page, "keskiyo")

        print("U5. Pakotus")
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=ulkoasut")
        expect(page.locator("[data-testid=ulkoasut-admin]")).to_be_visible(timeout=8000)
        page.check("[data-pakotus=teatteri]")
        odota(page, "teatteri")
        check("pakotus vaihtaa ulkoasun heti", root(page, "ulkoasu") == "teatteri")
        page.goto(BASE + "/asetukset?osio=profiili")
        expect(page.locator("[data-ulkoasu-pakotettu]")).to_be_visible(timeout=8000)
        check("asetuksissa ilmoitus, ei valintoja", page.locator("[data-ulkoasu-valinta]").count() == 0)
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=ulkoasut")
        expect(page.locator("[data-testid=ulkoasut-admin]")).to_be_visible(timeout=8000)
        page.screenshot(path=os.path.join(OUT, "U5-yllapito.png"), full_page=True)
        page.check("[data-pakotus='']")
        odota(page, "keskiyo")
        check("pakotuksen poisto palauttaa oman valinnan", root(page, "ulkoasu") == "keskiyo")

        print("U6. Ulkoasupaketti")
        d = tempfile.mkdtemp()
        with open(os.path.join(d, "manifest.json"), "w") as f:
            f.write('{"id": "koeasu", "nimi": {"fi": "Koeasu", "en": "Test look"}, "versio": "1.0", "tekija": "Testi",'
                    ' "varit": {"tausta": "#102030", "korostus": "#ff8800"}, "asettelu": {"kortit": "vaaka", "pyoristys": 12},'
                    ' "css": "ulkoasu.css"}')
        with open(os.path.join(d, "ulkoasu.css"), "w") as f:
            f.write(":root[data-ulkoasu='koeasu'] body { background: url(tausta.png) repeat; } [data-osa='rivi'] h2 { letter-spacing: 0.2em; }")
        with open(os.path.join(d, "tausta.png"), "wb") as f:
            f.write(PNG)
        page.set_input_files("[data-ulkoasu-tiedostot]", [os.path.join(d, n) for n in ("manifest.json", "ulkoasu.css", "tausta.png")])
        page.click("[data-ulkoasu-asenna]")
        expect(page.locator("[data-ulkoasu-paketti=koeasu]")).to_be_visible(timeout=8000)
        check("paketti listassa", "Koeasu" in page.locator("[data-ulkoasu-paketti=koeasu]").inner_text())
        r = page.request.get(BASE + "/ulkoasut/koeasu/ulkoasu.css")
        check("CSS tarjoillaan", r.status == 200 and r.headers.get("content-type", "").startswith("text/css") and r.headers.get("x-content-type-options") == "nosniff", (r.status, r.headers))
        r = page.request.get(BASE + "/ulkoasut/koeasu/tausta.png")
        check("kuva tarjoillaan", r.status == 200 and r.headers.get("content-type") == "image/png")
        check("tuntematon tiedosto 404", page.request.get(BASE + "/ulkoasut/koeasu/manifest.json").status == 404)
        # Vaarallinen CSS
        with open(os.path.join(d, "ulkoasu.css"), "w") as f:
            f.write("@import url(https://evil.example/x.css); body{background:url(https://evil.example/p.png)}")
        page.set_input_files("[data-ulkoasu-tiedostot]", [os.path.join(d, n) for n in ("manifest.json", "ulkoasu.css")])
        page.click("[data-ulkoasu-asenna]")
        expect(page.locator("[data-ulkoasu-virhe]")).to_be_visible(timeout=8000)
        check("vaarallinen CSS hylätään", "@import" in page.locator("[data-ulkoasu-virhe]").inner_text())
        console_errors[:] = [e for e in console_errors if "400 (Bad Request)" not in str(e)]
        check("hylätty päivitys ei rikkonut vanhaa", page.request.get(BASE + "/ulkoasut/koeasu/tausta.png").status == 200)
        valitse(page, "koeasu")
        check("paketin värit", var(page, "--night-0") == "#102030" and var(page, "--radius") == "12px", (var(page, "--night-0"), var(page, "--radius")))
        check("paketin CSS ladattu", page.evaluate("document.getElementById('ulkoasu-css')?.getAttribute('href')") == "/ulkoasut/koeasu/ulkoasu.css")
        etusivu(page)
        check("paketin CSS vaikuttaa", page.evaluate("getComputedStyle(document.querySelector('[data-osa=rivi] h2')).letterSpacing") not in ("normal", "0px"))
        page.screenshot(path=os.path.join(OUT, "U6-koeasu.png"))
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=ulkoasut")
        expect(page.locator("[data-ulkoasu-paketti=koeasu]")).to_be_visible(timeout=8000)
        check("käyttömäärä näkyy", "1 profiili" in page.locator("[data-ulkoasu-paketti=koeasu]").inner_text())
        page.click("[data-ulkoasu-poista]")
        page.click("[data-ulkoasu-vahvista]")
        expect(page.locator("[data-ulkoasu-paketti=koeasu]")).to_have_count(0, timeout=8000)
        odota(page, "deplex")
        check("poisto palauttaa Deplex-ulkoasun", root(page, "ulkoasu") == "deplex" and page.evaluate("!document.getElementById('ulkoasu-css')"))
        check("poistettu CSS 404", page.request.get(BASE + "/ulkoasut/koeasu/ulkoasu.css").status == 404)
        check("Deplex-värit palasivat", var(page, "--night-0") == "#070c16", var(page, "--night-0"))

        print("U7. Konsoli")
        check("ei JavaScript-virheitä", not console_errors, console_errors)
        browser.close()

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: " + ", ".join(FAILS))
        sys.exit(1)
    print("KAIKKI OK")


if __name__ == "__main__":
    main()
