#!/usr/bin/env python3
"""Tekoäly selaimessa (0.38.0): TESTI_AI=1 sh tools/testi/kaynnista.sh && python3 tools/testi/tekoaly_e2e.py

  E1. Ylläpito → Palvelimen asetukset → Tekoäly: asennettu, vastaa, hakemisto valmis, poistokomento kopioitavissa
  E2. Haku: Merkityksen mukaan -osio (ei tavallisten tulosten kaksoiskappaleita), puhelimella ilman vaakavieritystä
  E3. Asetukset → Yksityisyys: profiilin valinta pois → osio katoaa haulta; takaisin päälle
  E4. Ylläpito: haku pois kaikilta → osio katoaa; takaisin
  E5. Ilman tekoälyä (ydin ilman DEPLEX_AI_URL:ää): ei osiota, ei valintaa asetuksissa, ylläpito näyttää lisäyskomennon
  E6. Ei JavaScript-virheitä
"""
import os
import subprocess
import sys

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def hae(page, q):
    page.goto(BASE + "/haku?q=" + q)
    expect(page.locator("input[type=search]")).to_be_visible(timeout=8000)
    page.wait_for_timeout(1800)


def main():
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1280, "height": 900}, locale="fi-FI", extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        merkitys_vastaukset = []
        page.on("response", lambda r: "/api/haku/merkitys" in r.url and merkitys_vastaukset.append((r.status, r.text()[:200])))
        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=15000)
        errors.clear()

        print("E1. Ylläpito")
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=tekoaly")
        expect(page.locator("[data-testid=tekoaly-admin]")).to_be_visible(timeout=8000)
        expect(page.locator("[data-ai-tila=kylla]")).to_be_visible(timeout=8000)
        for _ in range(40):
            t = page.locator("[data-ai-hakemisto]").inner_text()
            osat = t.replace("nimikettä", "").split("/")
            if len(osat) == 2 and osat[0].strip() == osat[1].strip() and int(osat[1].split()[0]) > 0 and "Päivitetään" not in t:
                break
            page.wait_for_timeout(500)
        check("mallipalvelin vastaa", page.locator("[data-ai-vastaa='1']").count() == 1)
        check("hakemisto valmis", "nimikettä" in page.locator("[data-ai-hakemisto]").inner_text(), page.locator("[data-ai-hakemisto]").inner_text())
        check("poistokomento näkyy", "--ai off" in page.locator(".komento pre").first.inner_text())
        check("haku päällä", page.locator("[data-ai-haku]").is_checked())
        page.screenshot(path=os.path.join(OUT, "E1-yllapito.png"), full_page=True)

        print("E2. Haku")
        hae(page, "revontulet%20lapissa")
        osio = page.locator("[data-haku-merkitys]")
        check("Merkityksen mukaan -osio", osio.count() == 1 and "Merkityksen mukaan" in osio.inner_text(), (osio.count(), merkitys_vastaukset[-2:]))
        tavalliset = page.locator("section:not([data-haku-merkitys]) [data-osa=kortti]").evaluate_all("els => els.map(e => e.getAttribute('href'))")
        merkitys = osio.locator("[data-osa=kortti]").evaluate_all("els => els.map(e => e.getAttribute('href'))") if osio.count() else []
        check("ei kaksoiskappaleita tavallisten tulosten kanssa", not set(tavalliset) & set(merkitys), (tavalliset, merkitys))
        hae(page, "aikuisten")
        check("ylläpitäjä: osumia", page.locator("[data-haku-merkitys] [data-osa=kortti]").count() + page.locator("[data-osa=kortti]").count() > 0)
        page.screenshot(path=os.path.join(OUT, "E2-haku.png"), full_page=True)
        page.set_viewport_size({"width": 390, "height": 844})
        hae(page, "revontulet%20lapissa")
        check("puhelimella ei vaakavieritystä", not page.evaluate("document.documentElement.scrollWidth > window.innerWidth + 1"))
        page.screenshot(path=os.path.join(OUT, "E2-haku-puhelin.png"), full_page=True)
        page.set_viewport_size({"width": 1280, "height": 900})

        print("E3. Profiilin valinta")
        page.goto(BASE + "/asetukset?osio=yksityisyys")
        expect(page.locator("[data-tekoaly-profiili]")).to_be_visible(timeout=8000)
        check("valinta päällä", page.locator("[data-tekoaly-profiili]").is_checked())
        page.locator("[data-tekoaly-profiili]").uncheck()
        page.wait_for_timeout(800)
        hae(page, "revontulet%20lapissa")
        check("pois: ei osiota", page.locator("[data-haku-merkitys]").count() == 0)
        page.goto(BASE + "/asetukset?osio=yksityisyys")
        expect(page.locator("[data-tekoaly-profiili]")).to_be_visible(timeout=8000)
        page.locator("[data-tekoaly-profiili]").check()
        page.wait_for_timeout(800)
        hae(page, "revontulet%20lapissa")
        check("päälle: osio palaa", page.locator("[data-haku-merkitys]").count() == 1)

        print("E4. Ylläpito: pois kaikilta")
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=tekoaly")
        expect(page.locator("[data-ai-haku]")).to_be_visible(timeout=8000)
        page.locator("[data-ai-haku]").uncheck()
        page.wait_for_timeout(800)
        hae(page, "revontulet%20lapissa")
        check("pois kaikilta: ei osiota", page.locator("[data-haku-merkitys]").count() == 0)
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=tekoaly")
        expect(page.locator("[data-ai-haku]")).to_be_visible(timeout=8000)
        page.locator("[data-ai-haku]").check()
        page.wait_for_timeout(800)

        print("E5. Ilman tekoälyä")
        env = {k: v for k, v in os.environ.items() if k not in ("TESTI_AI", "DEPLEX_AI_URL", "DEPLEX_AI_INDEX_S")}
        page.goto(BASE + "/")
        subprocess.run(["sh", "tools/testi/kaynnista.sh", "vain-ydin"], env=env, capture_output=True, check=False)
        page.goto(BASE + "/")
        page.wait_for_timeout(1500)
        # Ytimen uudelleenkäynnistyksen aikana katkenneet pyynnöt ovat odotettuja.
        errors[:] = [e for e in errors if "ERR_CONNECTION_REFUSED" not in e]
        hae(page, "revontulet%20lapissa")
        check("ei osiota", page.locator("[data-haku-merkitys]").count() == 0)
        page.goto(BASE + "/asetukset?osio=yksityisyys")
        expect(page.locator("[data-yksityisyys]")).to_be_visible(timeout=8000)
        page.wait_for_timeout(500)
        check("ei valintaa asetuksissa", page.locator("[data-tekoaly-profiili]").count() == 0)
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=tekoaly")
        expect(page.locator("[data-ai-tila=ei]")).to_be_visible(timeout=8000)
        check("lisäyskomento", "--ai on" in page.locator(".komento pre").first.inner_text())
        page.screenshot(path=os.path.join(OUT, "E5-ei-tekoalya.png"), full_page=True)

        print("E6. Konsoli")
        check("ei JavaScript-virheitä", not errors, errors)
        browser.close()
    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: " + ", ".join(FAILS))
        sys.exit(1)
    print("KAIKKI OK")


if __name__ == "__main__":
    main()
