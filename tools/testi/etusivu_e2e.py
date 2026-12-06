#!/usr/bin/env python3
"""Etusivun rivit selaimessa (beta.43, päätös 7.11.2026, vikailmoitus 7.11. klo 9.44).

Ajetaan puhtaaseen tietokantaan. Käy läpi:
  S1. Etusivu oletuksena: Palvelut ennen rivejä, kirjastorivit; Asetukset → Yleiset → Etusivu näyttää
      oletusjärjestyksen ja listan (Palvelut, Jatka katselua, Seuraavaksi, Oma lista, kirjastot)
  S2. Muokkaus: lisätään lajityyppirivi (Draama, elokuvat) ja Suora TV -rivi (kaksi kanavaa), siirretään
      lajityyppirivi ylimmäksi, Palvelut poistetaan; sama rivi toista kertaa estetään; Tallenna → "Etusivu tallennettu."
  S3. Etusivu muokattuna: ensimmäinen rivi on "Draama" elokuvajulisteineen, Suora TV -rivi näyttää valitut kanavat
      nyt menossa -ohjelmineen ja kortti vie kanavalle; Palvelut-korttia ei ole; "Näytä kaikki" vie kirjastoon rajauksin
  S4. Palauta oletus → etusivu kuten S1; puhelinnäkymässä ei vaakavieritystä; ei JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def rivit(page):
    """Etusivun rivien otsikot järjestyksessä (Palvelut-osio mukaan lukien)."""
    return page.evaluate("""() => [...document.querySelectorAll('main section.row header h2, main section.services h2')].map(h => h.textContent.trim())""")


def asetusrivit(page):
    # beta.43.5: vain rivin nimi — "tyhjä nyt" -merkintä (beta.43.1) tulee asynkronisesti saman elementin sisään,
    # ja sen mukaan ottaminen teki tarkistuksesta ajoituksesta riippuvan.
    return page.evaluate("""() => [...document.querySelectorAll('[data-etusivu-asetukset] .rows li .lbl')].map(e => {
        const c = e.cloneNode(true); c.querySelectorAll('.hidden-badge').forEach(b => b.remove()); return c.textContent.trim(); })""")


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])

        print("S1. Oletus")
        page.goto(BASE + "/")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        expect(page.locator("main section.row").first).to_be_visible(timeout=10000)
        # beta.57: Palvelut-osio latautuu erikseen; luetaan rivit vasta, kun se on sivulla (ajoitus).
        expect(page.locator("main section.services h2").first).to_be_visible(timeout=10000)
        r = rivit(page)
        check("oletus: Palvelut ensin, sitten kirjastorivit", r and r[0] == "Palvelut" and "Elokuvat" in r and "Sarjat" in r, r)
        shot(page, "etusivu_oletus")
        page.goto(BASE + "/etusivu")  # beta.59: etusivun rivit omalla sivullaan
        expect(page.locator("[data-etusivu-asetukset] .rows li").first).to_be_visible(timeout=10000)
        expect(page.locator("[data-etusivu-tila]")).to_have_text("Oletusjärjestys käytössä.")
        a = asetusrivit(page)
        # 1.3: Uutta sinulle Seuraavaksi-rivin perään. 1.4: Sinulle ja Koska tykkäsit … (Oma listan perään).
        check("asetukset: oletuslista", a[:7] == ["Palvelut", "Jatka katselua", "Seuraavaksi", "Uutta sinulle", "Sinulle", "Oma lista", "Koska tykkäsit …"]
              and any("Elokuvat" in x for x in a[7:]), a)
        expect(page.locator("[data-tallenna]")).to_be_disabled()
        expect(page.locator("[data-palauta]")).to_be_disabled()
        shot(page, "etusivu_asetukset_oletus")

        print("S2. Muokkaus")
        page.locator("[data-laji='genre']").click()
        page.locator("[data-tyyppi='movie']").click()
        page.locator("[data-lajityyppi]").select_option("Draama")
        page.locator("[data-lisaa]").click()
        a = asetusrivit(page)
        check("lajityyppirivi lisätty loppuun", a[-1] == "Lajityyppi: Draama (Elokuvat)", a)
        expect(page.locator("[data-lisaa]")).to_be_disabled()
        check("sama rivi toista kertaa estetään", page.get_by_text("Tämä rivi on jo listalla.").is_visible())
        page.locator("[data-laji='livetv']").click()
        kanavat = page.locator("[data-kanavat] [data-kanava]")
        expect(kanavat.first).to_be_visible(timeout=10000)
        kanavat.nth(0).click()
        kanavat.nth(1).click()
        page.locator("[data-lisaa]").click()
        a = asetusrivit(page)
        check("Suora TV -rivi lisätty kahdella kanavalla", a[-1].startswith("Suora TV: nyt menossa: ") and a[-1].count(",") == 1, a[-1])
        # Lajityyppirivi (toiseksi viimeinen) ylimmäksi nuolella.
        idx = len(a) - 2
        while idx > 0:
            page.locator("[data-etusivu-asetukset] .rows li").nth(idx).get_by_role("button", name="Siirrä ylös").click()
            idx -= 1
        a = asetusrivit(page)
        check("lajityyppirivi siirretty ylimmäksi", a[0] == "Lajityyppi: Draama (Elokuvat)", a)
        page.locator("[data-etusivu-asetukset] .rows li").nth(1).get_by_role("button", name="Poista rivi").click()
        a = asetusrivit(page)
        check("Palvelut poistettu", "Palvelut" not in a, a)
        expect(page.locator("[data-etusivu-tila]")).to_have_text("Muutoksia ei ole vielä tallennettu.")
        with page.expect_response(lambda r: r.url.endswith("/api/me/etusivu") and r.request.method == "PUT") as resp:
            page.locator("[data-tallenna]").click()
        check("tallennus 200", resp.value.status == 200, resp.value.status)
        expect(page.get_by_text("Etusivu tallennettu.")).to_be_visible()
        expect(page.locator("[data-etusivu-tila]")).to_have_text("Oma järjestys käytössä.")
        # beta.43.1: tyhjät rivit (testiprofiililla Oma lista ja Seuraavaksi) saavat merkinnän.
        expect(page.locator("[data-etusivu-rivi='favorites'][data-piilossa='empty']")).to_be_visible(timeout=10000)
        check("Oma lista merkitty tyhjäksi", page.locator("[data-etusivu-rivi='favorites'] .hidden-badge").inner_text().strip() == "tyhjä nyt – ei näy etusivulla")
        check("Seuraavaksi merkitty tyhjäksi", page.locator("[data-etusivu-rivi='nextup'][data-piilossa='empty']").count() == 1)
        check("lajityyppirivi ei ole merkitty", page.locator("[data-etusivu-rivi='genre'][data-piilossa]").count() == 0)
        shot(page, "etusivu_asetukset_muokattu")

        print("S3. Muokattu etusivu")
        page.goto(BASE + "/")
        expect(page.locator("main section.row").first).to_be_visible(timeout=10000)
        expect(page.locator("[data-etusivu-suoratv]")).to_be_visible(timeout=10000)
        r = rivit(page)
        check("ensimmäinen rivi Draama", r and r[0] == "Draama", r)
        check("Palvelut-korttia ei ole", "Palvelut" not in r and page.locator("section.services").count() == 0, r)
        check("Suora TV -rivi mukana", "Suora TV" in r, r)
        check("Oma lista -vinkki näkyy, koska lista on tyhjä", page.locator("[data-oma-lista-tyhja]").count() == 1)
        draama = page.locator("main section.row").first
        check("Draama-rivillä julisteita", draama.locator(".track > *").count() >= 1, draama.locator(".track > *").count())
        href = draama.locator("a.all").get_attribute("href")
        check("Näytä kaikki vie kirjastoon lajityyppirajauksella", href and "/kirjasto/" in href and "genre=Draama" in href, href)
        tv = page.locator("[data-etusivu-suoratv] a.chan")
        check("Suora TV -rivillä kaksi kanavakorttia", tv.count() == 2, tv.count())
        check("kanavakortilla ohjelma nyt menossa", tv.first.locator(".prog").inner_text().strip() != "", tv.first.inner_text())
        shot(page, "etusivu_muokattu")
        with page.expect_navigation():
            tv.first.click()
        check("kanavakortti vie kanavalle", "/tv/" in page.url, page.url)

        print("S4. Palautus ja puhelin")
        page.goto(BASE + "/etusivu")  # beta.59: etusivun rivit omalla sivullaan
        expect(page.locator("[data-palauta]")).to_be_enabled(timeout=10000)
        with page.expect_response(lambda r: r.url.endswith("/api/me/etusivu") and r.request.method == "DELETE") as resp:
            page.locator("[data-palauta]").click()
        check("palautus 200", resp.value.status == 200, resp.value.status)
        expect(page.locator("[data-etusivu-tila]")).to_have_text("Oletusjärjestys käytössä.")
        page.goto(BASE + "/")
        expect(page.locator("main section.row").first).to_be_visible(timeout=10000)
        expect(page.locator("main section.services h2").first).to_be_visible(timeout=10000)
        r = rivit(page)
        check("palautettu: Palvelut ensin", r and r[0] == "Palvelut", r)
        page.set_viewport_size({"width": 390, "height": 844})
        page.goto(BASE + "/etusivu")  # beta.59: etusivun rivit omalla sivullaan
        expect(page.locator("[data-etusivu-asetukset] .rows li").first).to_be_visible(timeout=10000)
        leveys = page.evaluate("() => document.documentElement.scrollWidth - document.documentElement.clientWidth")
        check("puhelin: ei vaakavieritystä asetuksissa", leveys <= 1, leveys)
        shot(page, "etusivu_asetukset_puhelin")
        # 401 ennen kirjautumista (/api/me) on odotettu, kuten muissa selaintesteissä.
        check("ei JS-virheitä", not [e for e in errors if "favicon" not in e and "401 (Unauthorized)" not in e], errors[:3])
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki tarkistukset läpi.")


if __name__ == "__main__":
    main()
