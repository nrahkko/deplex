#!/usr/bin/env python3
"""Ylläpito kodin ulkopuolelta (beta.28): Playwright + Chromium paikallista testipinoa vastaan.

Tausta (1.11.2026): ylläpitorajapinnat /api/admin/* toimivat vain kotiverkossa ja meshissä
(Traefikin reititin media-sisainen). Kodin ulkopuolelta Traefik vastaa 403 ilman JSONia.
Asetukset-sivu kutsui kuutta ylläpitorajapintaa yhtä aikaa, ja CrowdSecin skenaario
http-admin-interface-probing (3 eri polkua 403/404, kapasiteetti 2) esti ylläpitäjän
puhelimen osoitteen 4 tunniksi. beta.28: ensin yksi koetus (/api/admin/status), muut
ylläpitonäkymät vasta kun se onnistuu.

  Y1. kotiverkko: kaikki ylläpitonäkymät latautuvat (koetus onnistuu)
  Y2. kodin ulkopuolelta (Traefikin 403 jäljitelty): vain yksi ylläpitopolku, ei ylläpitonäkymiä,
      ilmoitus "Ylläpito toimii vain kotiverkossa", muut asetukset näkyvät, 40 s aikana ei toistoa
  Y3. takaisin kotiverkkoon: sivun uudelleenlataus näyttää ylläpidon taas
  Y4. ei JavaScript-virheitä (paitsi jäljitellyn 403:n latausvirhe)
  Y6. Loki (0.35.0): Deplexin rivit, tasosuodatin, haku, Jellyfinin tiedostot (uusin palvelinloki oletuksena,
      3000 viimeistä riviä, salaisuudet peitetty, pinot kuuluvat merkintään), lataus tiedostona
  Y7. Linkkikortit (0.36.0): lisäys kuvakkeella ja värillä, näkyy Palvelut-osiossa, virheellinen osoite, näkyvyys,
      järjestys ja poisto
  Y5. välilehdet (beta.30, päätös 2.11.2026, vikailmoitus b6fbb738; beta.33 uusi jako): Yleiset | Mediasoitin |
      Profiilit ja laitteet | Suora TV ja tallenteet | Liitännäiset | Jellyfin | Tilastot | Ylläpito; välilehti
      osoitteessa (?osio=, vanha ?osio=palvelin → Jellyfin), #kanavalahteet avaa Suora TV:n, Yleiset ei sisällä ylläpitoa
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []
ADMIN_SECTIONS = ["vikailmoitukset"]


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def main():
    console_errors = []
    admin_calls = []  # (polku, tila)
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and console_errors.append(m.text))
        page.on("pageerror", lambda e: console_errors.append(str(e)))
        page.on("response", lambda r: "/api/admin/" in r.url and admin_calls.append((r.url.split("localhost:8080")[1].split("?")[0], r.status)))

        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")  # J3: suoraan OIDC-kirjautumiseen (etusivu ohjaa asennukseen tai kirjautumissivulle)
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        console_errors.clear()  # ennen kirjautumista /api/me → 401 on odotettu

        print("Y1. Kotiverkko")
        admin_calls.clear()
        page.goto(BASE + "/yllapito?osio=tehtavat")  # beta.59: ylläpito omalla sivullaan
        expect(page.locator("section[aria-labelledby=vikailmoitukset]")).to_be_visible(timeout=8000)
        page.wait_for_timeout(1500)
        paths = sorted({c[0] for c in admin_calls})
        check("ylläpitonäkymät latautuivat (useita polkuja, kaikki 200)",
              len(paths) >= 3 and all(s == 200 for _, s in admin_calls), admin_calls)  # beta.59: Tehtävät-osio = status, ilmoitukset, toiveet
        page.goto(BASE + "/yllapito?osio=tila")
        expect(page.locator("section[aria-labelledby=palvelin]").get_by_text("Mediamoottori", exact=True).first).to_be_visible(timeout=8000)
        check("Palvelimen tila -osio näyttää mediamoottorin", True)
        check("ei ilmoitusta sisäverkosta", page.locator("[data-testid=yllapito-sisaverkko]").count() == 0)
        page.screenshot(path=os.path.join(OUT, "Y1-kotiverkko.png"))
        # beta.49: Jellyfin-tehtävälista latautuu vielä; sen vastaus ei saa osua Y2:n laskentaan.
        page.wait_for_load_state("networkidle")

        print("Y2. Kodin ulkopuolelta (Traefikin 403 jäljitelty)")
        page.route("**/api/admin/**", lambda route: route.fulfill(status=403, content_type="text/plain", body="Forbidden"))
        admin_calls.clear()
        errors_before = len(console_errors)
        page.goto(BASE + "/asetukset")
        expect(page.locator("[data-testid=yllapito-sisaverkko]")).to_be_visible(timeout=8000)
        page.wait_for_timeout(1500)
        paths = sorted({c[0] for c in admin_calls})
        check("vain yksi ylläpitopolku (/api/admin/status)", paths == ["/api/admin/status"], admin_calls)
        check("ylläpitokutsuja enintään 1", len(admin_calls) <= 1, admin_calls)
        check("teksti: vain kotiverkossa",
              "vain kotiverkossa" in page.locator("[data-testid=yllapito-sisaverkko]").inner_text())
        for s in ADMIN_SECTIONS:
            check(f"ei ylläpito-osiota {s}", page.locator(f"section[aria-labelledby={s}]").count() == 0)
        check("ei Ylläpito-linkkiä", page.locator("[data-avaa-yllapito]").count() == 0)
        check("muut asetukset näkyvät (yleiskuva)", page.locator("[data-yleiskuva-osio=profiili]").count() == 1)
        page.screenshot(path=os.path.join(OUT, "Y2-ulkopuolelta.png"), full_page=True)
        page.wait_for_timeout(40_000)
        check("40 s aikana ei uusia ylläpitokutsuja (ei 15 s toistoa)", len(admin_calls) <= 1, admin_calls)
        page.goto(BASE + "/yllapito?osio=tehtavat")
        expect(page.locator("[data-testid=yllapito-sisaverkko]")).to_be_visible(timeout=8000)
        check("suora ylläpito-osoite ulkona: vain ilmoitus", page.locator("section[aria-labelledby=vikailmoitukset]").count() == 0)
        unexpected = [e for e in console_errors[errors_before:] if "403" not in e]
        check("ei odottamattomia virheitä konsolissa", not unexpected, unexpected)

        print("Y3. Takaisin kotiverkkoon")
        page.goto(BASE + "/asetukset")
        expect(page.locator("[data-yleiskuva]")).to_be_visible(timeout=8000)
        osiot_out = page.locator(".sivupalkki nav a").evaluate_all("els => els.map(e => e.dataset.osio)")
        check("kodin ulkopuolella vain omat osiot", osiot_out == ["profiili", "toisto", "ilmoitukset", "yksityisyys", "laite", "turvallisuus", "perhe"], osiot_out)
        page.unroute("**/api/admin/**")
        admin_calls.clear()
        page.goto(BASE + "/yllapito?osio=tehtavat")
        expect(page.locator("section[aria-labelledby=vikailmoitukset]")).to_be_visible(timeout=8000)
        check("ilmoitus sisäverkosta poistui", page.locator("[data-testid=yllapito-sisaverkko]").count() == 0)
        check("ylläpitokutsut taas 200", bool(admin_calls) and all(s == 200 for _, s in admin_calls), admin_calls)

        print("Y5. Osiot ja vanhat osoitteet (beta.59)")
        page.goto(BASE + "/asetukset")
        expect(page.locator("[data-avaa-yllapito]").first).to_be_visible(timeout=8000)
        check("Asetukset: yleiskuva ilman ylläpito-osioita",
              page.locator("section[aria-labelledby=vikailmoitukset], section[data-stats], section[aria-labelledby=palvelin]").count() == 0)
        page.goto(BASE + "/yllapito")
        expect(page.locator("[data-yleiskuva]")).to_be_visible(timeout=8000)
        y = page.locator(".sivupalkki nav a").evaluate_all("els => els.map(e => e.dataset.osio)")
        check("ylläpidon osiot", y == ["live", "tila", "palvelinasetukset", "kirjastot", "tehtavat", "sisalto", "laitteet", "tilastot"], y)
        # 1.10.2: yleiskuvasta suoraan asetuksiin myös puhelimella (sivupalkki piilossa kapealla näytöllä).
        page.set_viewport_size({"width": 390, "height": 844})
        expect(page.locator("[data-yleiskuva] ~ ul [data-avaa-asetukset], .sisalto [data-avaa-asetukset]").first).to_be_visible(timeout=5000)
        check("puhelimella sivupalkki piilossa", not page.locator(".sivupalkki").is_visible())
        page.locator(".sisalto [data-avaa-asetukset]").click()
        page.wait_for_url("**/asetukset", timeout=5000)
        check("Asetukset-linkki vie asetuksiin", page.locator("[data-yleiskuva-osio=profiili]").count() == 1)
        page.screenshot(path=os.path.join(OUT, "Y5-puhelin-asetukset.png"))
        page.go_back()
        expect(page.locator("[data-yleiskuva]")).to_be_visible(timeout=8000)
        page.set_viewport_size({"width": 1280, "height": 900})
        page.locator(".sivupalkki a[data-osio=tilastot]").click()
        page.wait_for_url("**/yllapito?osio=tilastot", timeout=5000)
        expect(page.locator("section[data-stats]")).to_be_visible(timeout=8000)
        check("Tilastot-osio: osoite ja sisältö", page.locator("section[data-osa=ulkoasu]").count() == 0)
        page.screenshot(path=os.path.join(OUT, "Y5-tilastot.png"))
        page.goto(BASE + "/asetukset#kanavalahteet")
        expect(page.locator("[data-kanavalahteet]")).to_be_visible(timeout=8000)
        check("#kanavalahteet avaa Sisältö-osion", page.url.endswith("/yllapito?osio=sisalto&kohta=kanavalahteet#kanavalahteet"), page.url)  # 0.20.0: osa
        page.set_viewport_size({"width": 390, "height": 844})
        page.goto(BASE + "/asetukset?osio=palvelin")
        expect(page.locator("section[aria-labelledby=palvelin]")).to_be_visible(timeout=8000)
        check("vanha ?osio=palvelin avaa Palvelimen tila -osion", "/yllapito?osio=tila" in page.url, page.url)
        check("puhelimessa takaisin-linkki näkyy", page.locator("a.takaisin").is_visible())
        page.wait_for_timeout(400)
        wide = page.evaluate("""() => { const w = window.innerWidth; const l = [...document.querySelectorAll('[data-testid=linkkikortit] *')]
            .filter(e => e.getBoundingClientRect().right > w + 1).map(e => e.tagName + '.' + e.className).slice(0, 6);
            return document.documentElement.scrollWidth > w + 1 ? (l.length ? l : ['sivu ' + document.documentElement.scrollWidth]) : null }""")
        check("puhelimen leveydellä ei vaakavieritystä", not wide)
        page.screenshot(path=os.path.join(OUT, "Y5-puhelin-palvelin.png"))

        print("Y6. Loki (0.35.0)")
        page.set_viewport_size({"width": 1280, "height": 900})
        page.goto(BASE + "/yllapito?osio=tila&kohta=loki")
        expect(page.locator("[data-testid=loki]")).to_be_visible(timeout=8000)
        expect(page.locator("[data-testid=loki-rivit] .rivi").first).to_be_visible(timeout=8000)
        kaikki = page.locator("[data-testid=loki-rivit] .rivi").count()
        check("Deplexin rivejä näkyy", kaikki > 3, kaikki)
        check("Tila-alivalikossa Loki", page.locator("a[href*='kohta=loki']").count() >= 1)
        check("oletuksena ilman pyyntörivejä", not any(" vastaus tila=" in t for t in page.locator("[data-testid=loki-rivit] .viesti").all_inner_texts()))
        page.select_option("[data-testid=loki-taso]", "all")
        check("Kaikki näyttää myös pyynnöt", page.locator("[data-testid=loki-rivit] .rivi").count() > kaikki)
        page.select_option("[data-testid=loki-taso]", "events")
        page.select_option("[data-testid=loki-taso]", "warn")
        varoitukset = page.locator("[data-testid=loki-rivit] .rivi").count()
        tasot = page.locator("[data-testid=loki-rivit] .rivi").evaluate_all("els => [...new Set(els.map(e => e.dataset.taso))]")
        check("tasosuodatin: vain varoitukset ja virheet", varoitukset < kaikki and set(tasot) <= {"WARN", "ERROR"}, (varoitukset, kaikki, tasot))
        page.select_option("[data-testid=loki-taso]", "all")
        page.fill("[data-testid=loki-haku]", "jellyfin valmiina")
        haetut = page.locator("[data-testid=loki-rivit] .rivi").all_inner_texts()
        check("haku suodattaa", 0 < len(haetut) < kaikki and all("jellyfin valmiina" in h.lower() for h in haetut), len(haetut))
        page.fill("[data-testid=loki-haku]", "")
        with page.expect_download(timeout=5000) as dl:
            page.click("[data-testid=loki-lataa]")
        check("lataus tiedostona", dl.value.suggested_filename.startswith("deplex-loki-") and dl.value.suggested_filename.endswith(".txt"), dl.value.suggested_filename)
        page.screenshot(path=os.path.join(OUT, "Y6-loki-deplex.png"))

        page.click("[data-testid=loki-lahde-jellyfin]")
        expect(page.locator("[data-testid=loki-tiedosto]")).to_be_visible(timeout=8000)
        valittu = page.locator("[data-testid=loki-tiedosto]").input_value()
        check("Jellyfin: uusin palvelinloki oletuksena", valittu == "log_20261215.log", valittu)
        teksti = page.locator("[data-testid=loki-rivit]").inner_text()
        check("Jellyfin: api_key peitetty", "mocksalainen123" not in teksti and "api_key=***" in teksti)
        check("Jellyfin: vain lopun 3000 riviä", "rivi 499 " not in teksti and "rivi 3499 " in teksti and "3000" in page.locator(".loki").inner_text())
        page.select_option("[data-testid=loki-taso]", "error")
        virheet = page.locator("[data-testid=loki-rivit] .rivi").all_inner_texts()
        check("Jellyfin: virhe ja sen pino yhtenä merkintänä", len(virheet) == 1 and "FFmpeg exited" in virheet[0] and "Jotain.Metodi" in virheet[0], virheet)
        page.select_option("[data-testid=loki-taso]", "all")
        page.select_option("[data-testid=loki-tiedosto]", "FFmpeg.Transcode-2026-12-15_08-00-00_abc.log")
        expect(page.locator("[data-testid=loki-rivit]")).to_contain_text("FFmpeg.Transcode-2026-12-15", timeout=8000)
        check("Jellyfin: muunnosloki valittavissa", True)
        page.screenshot(path=os.path.join(OUT, "Y6-loki-jellyfin.png"))
        page.set_viewport_size({"width": 390, "height": 844})
        page.wait_for_timeout(400)
        wide = page.evaluate("""() => { const w = window.innerWidth; const l = [...document.querySelectorAll('[data-testid=linkkikortit] *')]
            .filter(e => e.getBoundingClientRect().right > w + 1).map(e => e.tagName + '.' + e.className).slice(0, 6);
            return document.documentElement.scrollWidth > w + 1 ? (l.length ? l : ['sivu ' + document.documentElement.scrollWidth]) : null }""")
        check("Loki: puhelimella ei vaakavieritystä", not wide)
        page.screenshot(path=os.path.join(OUT, "Y6-loki-puhelin.png"))

        print("Y7. Linkkikortit (0.36.0)")
        page.set_viewport_size({"width": 1280, "height": 900})
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=linkkikortit")
        expect(page.locator("[data-testid=linkkikortit]")).to_be_visible(timeout=8000)
        expect(page.locator(".lukitut li").first).to_be_visible(timeout=8000)  # luettelo latautuu osion jälkeen
        lukittuja = page.locator(".lukitut li").count()
        page.click("[data-kortti-uusi]")
        page.fill("[data-kortti-nimi]", "Kotiautomaatio")
        page.fill("[data-kortti-osoite]", "javascript:alert(1)")
        page.fill("[data-kortti-kuvaus]", "Valot ja lämmitys")
        page.click("[data-kuvake=home]")
        page.click("[data-vari='#82c99a']")
        page.click("[data-kortti-tallenna]")
        page.wait_for_timeout(700)
        check("virheellinen osoite: lomake ei mene läpi", page.locator("[data-testid=kortti-lomake]").count() == 1)
        page.fill("[data-kortti-osoite]", "http://192.168.1.50:8123/")
        page.click("[data-kortti-tallenna]")
        expect(page.locator("[data-kortti]")).to_have_count(1, timeout=8000)
        rivi = page.locator("[data-kortti]").first.inner_text()
        check("kortti listassa", "Kotiautomaatio" in rivi and "Valot ja lämmitys" in rivi and "Kaikki profiilit" in rivi, rivi)
        mods = page.evaluate("fetch('/api/modules').then(r => r.json())")["modules"]
        m = next((x for x in mods if x["label"] == "Kotiautomaatio"), None)
        check("näkyy /api/modules: kuvake, väri, kuvaus, aina saatavilla", m is not None and m["icon"] == "home" and m["color"] == "#82c99a"
              and m["description"] == "Valot ja lämmitys" and m["available"] is True and m["editable"] is True, m)
        page.screenshot(path=os.path.join(OUT, "Y7-linkkikortit.png"), full_page=True)
        # Toinen kortti, järjestys ja näkyvyys
        page.click("[data-kortti-uusi]")
        page.fill("[data-kortti-nimi]", "Toinen")
        page.fill("[data-kortti-osoite]", "https://toinen.example/")
        page.click("[data-kortti-tallenna]")
        expect(page.locator("[data-kortti]")).to_have_count(2, timeout=8000)
        page.locator("[data-kortti]").nth(1).get_by_role("button", name="Siirrä ylös").click()
        page.wait_for_timeout(800)
        check("järjestys vaihtui", "Toinen" in page.locator("[data-kortti]").first.inner_text())
        page.locator("[data-kortti]").first.locator("[data-kortti-muokkaa]").click()
        page.click("[data-nakyvyys=valitut]")
        page.click("[data-kortti-tallenna]")
        page.wait_for_timeout(600)
        check("valitut ilman profiilia: virhe", page.locator("[data-kortti-virhe]").count() == 1)
        # Odotetut 400-vastaukset (virheellinen osoite, valitut ilman profiilia) eivät ole konsolivirheitä.
        console_errors[:] = [e for e in console_errors if "400 (Bad Request)" not in str(e)]
        page.click("[data-nakyvyys=aikuiset]")
        page.click("[data-kortti-tallenna]")
        page.wait_for_timeout(800)
        check("näkyvyys aikuiset tallentui", "Aikuiset" in page.locator("[data-kortti]").first.inner_text())
        page.goto(BASE + "/")
        expect(page.locator("section.services")).to_be_visible(timeout=8000)
        palvelut = page.locator("section.services").inner_text()
        check("etusivun Palvelut: molemmat kortit", "Kotiautomaatio" in palvelut and "Toinen" in palvelut, palvelut[:200])
        vari = page.locator("section.services a.card", has_text="Kotiautomaatio").get_attribute("style") or ""
        check("kortin väri etusivulla", "#82c99a" in vari, vari)
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=linkkikortit")
        for jaljella in (1, 0):
            expect(page.locator("[data-kortti-poista]").first).to_be_visible(timeout=8000)
            page.locator("[data-kortti-poista]").first.click()
            page.locator("[data-kortti-vahvista]").first.click()
            expect(page.locator("[data-kortti]")).to_have_count(jaljella, timeout=8000)
        expect(page.locator(".lukitut li")).to_have_count(lukittuja, timeout=8000)
        check("kortit poistettu", page.locator("[data-kortti]").count() == 0 and page.locator(".lukitut li").count() == lukittuja)
        page.set_viewport_size({"width": 390, "height": 844})
        page.click("[data-kortti-uusi]")
        page.wait_for_timeout(400)
        wide = page.evaluate("""() => { const w = window.innerWidth; const l = [...document.querySelectorAll('[data-testid=linkkikortit] *')]
            .filter(e => e.getBoundingClientRect().right > w + 1).map(e => e.tagName + '.' + e.className).slice(0, 6);
            return document.documentElement.scrollWidth > w + 1 ? (l.length ? l : ['sivu ' + document.documentElement.scrollWidth]) : null }""")
        check("linkkikorttilomake puhelimella ilman vaakavieritystä", not wide, wide)
        page.screenshot(path=os.path.join(OUT, "Y7-linkkikortit-puhelin.png"), full_page=True)
        page.set_viewport_size({"width": 1280, "height": 900})

        print("Y4. Konsoli")
        unexpected = [e for e in console_errors if "403" not in e]
        check("ei JavaScript-virheitä", not unexpected, unexpected)
        browser.close()

    print(f"\n{'KAIKKI OK' if not FAILS else f'VIRHEITÄ {len(FAILS)}: ' + ', '.join(FAILS)}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
