#!/usr/bin/env python3
"""Oma lista, jatko-osat ja seuraavan jakson laskuri selaimessa (beta.17, 31.10.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  J1. kohdesivun ♡-painike: Omalle listalle → Omalla listalla (aria-pressed), etusivulla rivi Oma lista
  J2. jakson lopussa Seuraavaksi-ruutu: kuva, jakso, kuvaus, laskuri 15 → pienenee, kohdistus "Jatka heti",
      nuolinäppäin vaihtaa painiketta; laskurin lopussa seuraava jakso alkaa (?jatko=1)
  J3. kolmen itsestään alkaneen jälkeen (?jatko=3) "Katsotko vielä?": ei laskuria eikä automaattista
      siirtymää; "Jatka katselua" nollaa ketjun
  J4. Escape Seuraavaksi-ruudussa ja "Paluu päävalikkoon" vievät etusivulle
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import os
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


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"))


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def playing(page, timeout=20000):
    page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentTime > 0.5 && !v.paused; }", timeout=timeout)


def to_end(page):
    """Kelaa jakson loppuun, jolloin video-elementti laukaisee ended-tapahtuman."""
    page.wait_for_function("() => { const v = document.querySelector('video'); return v && isFinite(v.duration) && v.duration > 2; }", timeout=15000)
    page.evaluate("(() => { const v = document.querySelector('video'); v.currentTime = Math.max(0, v.duration - 0.4); v.play(); })()")
    expect(page.locator(".ending")).to_be_visible(timeout=15000)


def main():
    errors = []
    e1, e2 = gid("e1"), gid("e2")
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

        print("J1. Oma lista")
        page.goto(BASE + f"/kohde/{gid('m2')}")
        fav = page.locator("button[data-favorite]")
        expect(fav).to_be_visible(timeout=10000)
        # 1.18: painikkeen nimi on lyhyt "Oma lista"; tila näkyy aria-pressed-arvosta ja vihjetekstistä.
        check("painike: Oma lista, ei painettuna", fav.get_attribute("aria-pressed") == "false" and fav.inner_text().strip() == "Oma lista" and fav.get_attribute("title") == "Omalle listalle", (fav.inner_text(), fav.get_attribute("title")))
        fav.click()
        expect(fav).to_have_attribute("aria-pressed", "true")
        check("painalluksen jälkeen: Omalla listalla", fav.get_attribute("title") == "Omalla listalla", fav.get_attribute("title"))
        shot(page, "J1_oma_lista_kohde")
        page.goto(BASE + "/")
        row = page.locator("section", has=page.locator("h2", has_text="Oma lista"))
        expect(row).to_be_visible(timeout=10000)
        check("etusivulla rivi Oma lista ja siinä Vanha elokuva", "Vanha elokuva" in row.inner_text(), row.inner_text()[:200])
        shot(page, "J1_oma_lista_koti")

        print("J2. Seuraavaksi-ruutu ja laskuri")
        page.goto(BASE + f"/katso/{e1}")
        playing(page)
        to_end(page)
        ov = page.locator(".ending")
        check("otsikko Seuraavaksi", ov.locator(".ending-kicker").inner_text() == "Seuraavaksi", ov.locator(".ending-kicker").inner_text())
        name = ov.locator(".ending-name").inner_text()
        check("seuraavan jakson nimi ja numero", "Jakso 2" in name, name)
        check("kuvaus näkyy", ov.locator(".ending-overview").inner_text() == "Jakso 2 kuvaus.", ov.locator(".ending-overview").inner_text())
        check("kuva näkyy", ov.locator("img.ending-img").count() == 1)
        c0 = int(ov.locator(".ending-in").get_attribute("data-countdown"))
        check("laskuri alkaa 15:stä", c0 >= 14 and "Alkaa" in ov.locator(".ending-in").inner_text(), (c0, ov.locator(".ending-in").inner_text()))
        focused = page.evaluate("document.activeElement && document.activeElement.dataset.endingAction")
        check("kohdistus 'Jatka heti' -painikkeessa", focused == "jatka", focused)
        page.keyboard.press("ArrowRight")
        focused = page.evaluate("document.activeElement && document.activeElement.dataset.endingAction")
        check("nuolinäppäin vie 'Paluu päävalikkoon' -painikkeeseen", focused == "paluu", focused)
        page.keyboard.press("ArrowLeft")
        shot(page, "J2_seuraavaksi")
        page.wait_for_timeout(2200)
        c1 = int(ov.locator(".ending-in").get_attribute("data-countdown"))
        check("laskuri pienenee", c1 <= c0 - 2, (c0, c1))
        page.wait_for_url(f"**/katso/{e2}?jatko=1", timeout=20000)
        check("laskurin lopussa seuraava jakso alkoi (ketju 1)", True)
        playing(page)
        check("seuraava jakso toistuu, ruutu poissa", page.locator(".ending").count() == 0)

        print("J3. Katsotko vielä?")
        page.goto(BASE + f"/katso/{e1}?jatko=3")
        playing(page)
        to_end(page)
        ov = page.locator(".ending")
        check("kysymys Katsotko vielä?", ov.get_attribute("data-ending") == "ask" and ov.locator(".ending-kicker").inner_text() == "Katsotko vielä?",
              ov.locator(".ending-kicker").inner_text())
        check("ei laskuria", ov.locator(".ending-in").count() == 0)
        shot(page, "J3_katsotko_viela")
        page.wait_for_timeout(3000)
        check("ei automaattista siirtymää", f"/katso/{e1}" in page.url, page.url)
        check("painike 'Jatka katselua'", "Jatka katselua" in ov.locator("[data-ending-action=jatka]").inner_text())
        ov.locator("[data-ending-action=jatka]").click()
        page.wait_for_url(f"**/katso/{e2}", timeout=10000)
        check("painallus nollaa ketjun (ei jatko-parametria)", "jatko=" not in page.url, page.url)

        print("J4. Paluu päävalikkoon")
        page.goto(BASE + f"/katso/{e1}")
        playing(page)
        to_end(page)
        page.keyboard.press("Escape")
        page.wait_for_url(BASE + "/", timeout=10000)
        check("Escape vie etusivulle", page.url.rstrip("/") == BASE, page.url)
        page.goto(BASE + f"/katso/{e1}")
        playing(page)
        to_end(page)
        page.locator("[data-ending-action=paluu]").click()
        page.wait_for_url(BASE + "/", timeout=10000)
        check("'Paluu päävalikkoon' vie etusivulle", page.url.rstrip("/") == BASE, page.url)

        # 401 = kirjautumista edeltävä /api/me (kuten muissa selaintesteissä).
        real = [e for e in errors if "401" not in e and "favicon" not in e]
        check("ei konsolivirheitä", not real, real[:3])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Oma lista ja seuraavan jakson laskuri selaimessa: kaikki läpi.")


if __name__ == "__main__":
    main()
