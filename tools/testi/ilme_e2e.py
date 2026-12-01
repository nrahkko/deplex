#!/usr/bin/env python3
"""Profiilin ulkoasu selaimessa (beta.45, päätös 7.11.2026, P-ILME A).

  I1. Asetukset → Yleiset: teemoissa Oma; Omaa valittaessa korostus- ja taustavalinnat tulevat näkyviin
  I2. Korostus Gákti: --sun asettuu, kontrasti tummaa taustaa vasten ≥ 4,5; valinnat ja etusivun painikkeet käyttävät sitä
  I3. Tausta Vaalea: data-savy=vaalea, sivun tausta vaalea, korostus tummennettu (≥ 4,5); Laitteen mukaan seuraa
      järjestelmän tummaa/vaaleaa tilaa ilman uudelleenlatausta
  I4. Oma väri (värivalitsin): vaalea keltainen tummennetaan vaalealla pohjalla luettavaksi
  I5. Tekstin koko Suurin: juurikoko × 1,25; Tiivis: julistekortit kapeampia; säilyy uudelleenlatauksessa
  I6. Teema Valo: omat muuttujat pois, data-savy=vaalea (pienoissoitin ja albumisivu käyttävät tätä)
  I7. Puhelin + Suurin: ei vaakavieritystä etusivulla eikä asetuksissa; ei JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)

TILA = """() => {
  const r = document.documentElement, cs = getComputedStyle(r);
  const hex = (h) => { const n = parseInt(h.replace('#',''), 16); return [(n>>16)&255, (n>>8)&255, n&255]; };
  const lum = ([a,b,c]) => { const k = (x) => { x /= 255; return x <= 0.04045 ? x/12.92 : ((x+0.055)/1.055)**2.4; };
                             return 0.2126*k(a) + 0.7152*k(b) + 0.0722*k(c); };
  const sun = cs.getPropertyValue('--sun').trim(), bg = cs.getPropertyValue('--night-0').trim();
  const [x, y] = [lum(hex(sun)), lum(hex(bg))].sort((p, q) => q - p);
  return { theme: r.dataset.theme, savy: r.dataset.savy, koko: r.dataset.ilmeKoko, tiheys: r.dataset.ilmeTiheys,
           sun, inline: r.style.getPropertyValue('--sun'), bg, kontrasti: (x + 0.05) / (y + 0.05),
           fs: parseFloat(cs.fontSize), poster: cs.getPropertyValue('--poster-w').trim(),
           body: getComputedStyle(document.body).backgroundColor };
}"""


def tila(page):
    return page.evaluate(TILA)


def odota_tallennus(page):
    page.wait_for_load_state("networkidle")
    page.wait_for_timeout(250)


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-ilme-e2e", "Ilme Selain", ["role-admin"])

        print("I1. Oma teema")
        page.goto(BASE + "/asetukset?osio=profiili")  # beta.59: ulkoasu Profiili ja ulkoasu -osiossa
        teemat = page.locator(".themes:not([data-kuvateemat]) [role=radio]")
        expect(teemat.last).to_be_visible(timeout=10000)
        check("viisi teemaa, viimeisenä Oma", teemat.count() == 5 and teemat.last.inner_text().strip() == "Oma", teemat.all_inner_texts())
        check("ennen Omaa ei korostusvalintoja", page.locator("[data-oma-teema]").count() == 0)
        t0 = tila(page)
        check("oletus: Yö, tumma, normaali, väljä", (t0["theme"], t0["savy"], t0["koko"], t0["tiheys"]) == ("yo", "tumma", "normal", "comfortable"), t0)
        fs0, poster0 = t0["fs"], t0["poster"]
        page.locator("[data-preview='oma']").click()
        expect(page.locator("[data-oma-teema]")).to_be_visible()
        odota_tallennus(page)
        check("Oma valittu: korostusvalinnat ja taustavalinnat näkyvät", page.locator("[data-korostus]").count() == 8 and page.locator("[data-pohja]").count() == 3)

        print("I2. Korostus Gákti")
        page.locator("[data-korostus='gakti']").click()
        odota_tallennus(page)
        t = tila(page)
        check("korostus asettui ja on luettava tummalla", t["theme"] == "oma" and t["savy"] == "tumma" and t["inline"] and t["kontrasti"] >= 4.5, t)
        check("valittu kohta merkitty", page.locator("[data-korostus='gakti']").get_attribute("aria-checked") == "true")
        valittu = page.evaluate("() => getComputedStyle(document.querySelector('[data-tekstikoko][aria-checked=true]')).backgroundColor")
        check("valintasirut käyttävät korostusta", valittu != "rgba(0, 0, 0, 0)", valittu)
        shot(page, "ilme_oma_tumma")

        print("I3. Tausta")
        page.locator("[data-pohja='light']").click()
        odota_tallennus(page)
        t = tila(page)
        check("vaalea: data-savy, vaalea tausta, tummennettu korostus", t["savy"] == "vaalea" and t["bg"] == "#eef2f6" and t["kontrasti"] >= 4.5, t)
        shot(page, "ilme_oma_vaalea")
        page.emulate_media(color_scheme="dark")
        page.locator("[data-pohja='system']").click()
        odota_tallennus(page)
        check("laitteen mukaan (tumma järjestelmä) → tumma", tila(page)["savy"] == "tumma", tila(page))
        page.emulate_media(color_scheme="light")
        page.wait_for_timeout(200)
        t = tila(page)
        check("järjestelmä vaihtuu vaaleaksi → vaihtuu heti", t["savy"] == "vaalea" and t["kontrasti"] >= 4.5, t)
        page.emulate_media(color_scheme="dark")
        page.wait_for_timeout(200)
        check("ja takaisin tummaksi", tila(page)["savy"] == "tumma", tila(page))

        print("I4. Oma väri")
        page.locator("[data-pohja='light']").click()
        odota_tallennus(page)
        vari = page.locator("[data-oma-vari]")
        vari.evaluate("(e) => { e.value = '#ffe066'; e.dispatchEvent(new Event('change', { bubbles: true })); }")
        odota_tallennus(page)
        t = tila(page)
        me = page.evaluate("async () => (await (await fetch('/api/me')).json()).profile.appearance")
        check("oma väri tallentui sellaisenaan", me["accent"] == "#ffe066", me)
        check("vaalealla pohjalla tummennettu luettavaksi", t["sun"] != "#ffe066" and t["kontrasti"] >= 4.5, t)
        check("oma väri merkitty valituksi", "checked" in (page.locator("label.accent.custom").get_attribute("class") or ""))

        print("I5. Koko ja tiheys")
        page.locator("[data-tekstikoko='larger']").click()
        page.locator("[data-tiheys-valinta='compact']").click()
        odota_tallennus(page)
        t = tila(page)
        check("juurikoko × 1,25", abs(t["fs"] / fs0 - 1.25) < 0.02, (t["fs"], fs0))
        check("tiivis: julisteleveys muuttui", t["poster"] != poster0 and t["tiheys"] == "compact", (t["poster"], poster0))
        shot(page, "ilme_suurin_tiivis")
        page.goto(BASE + "/")
        expect(page.locator("main section.row").first).to_be_visible(timeout=10000)
        t = tila(page)
        check("säilyy uudelleenlatauksessa", (t["theme"], t["savy"], t["koko"], t["tiheys"]) == ("oma", "vaalea", "larger", "compact"), t)
        leveys = page.evaluate("() => document.querySelector('main a.poster, main .poster')?.getBoundingClientRect().width || 0")
        check("julistekortti näkyy", leveys > 50, leveys)
        shot(page, "ilme_etusivu_vaalea")

        print("I6. Valo")
        page.goto(BASE + "/asetukset?osio=profiili")  # beta.59: ulkoasu Profiili ja ulkoasu -osiossa
        page.locator("[data-preview='valo']").click()
        odota_tallennus(page)
        t = tila(page)
        check("Valo: omat muuttujat pois, sävy vaalea, Valon korostus", t["theme"] == "valo" and not t["inline"] and t["savy"] == "vaalea" and t["sun"] == "#8a5b0a", t)
        check("Omaa ei valittu → korostusvalinnat piiloon", page.locator("[data-oma-teema]").count() == 0)
        page.locator("[data-preview='yo']").click()
        odota_tallennus(page)
        check("Yö: sävy tumma, koko yhä Suurin", tila(page)["savy"] == "tumma" and tila(page)["koko"] == "larger", tila(page))
        ctx.close()

        print("I7. Puhelin")
        ctx, page, errors2 = kirjaudu(browser, "testi-sub-ilme-mobiili", "Ilme Puhelin", ["role-admin"], viewport=(390, 844))
        page.goto(BASE + "/asetukset?osio=profiili")  # beta.59: ulkoasu Profiili ja ulkoasu -osiossa
        expect(page.locator(".themes [role=radio]").last).to_be_visible(timeout=10000)
        page.locator("[data-preview='oma']").click()
        odota_tallennus(page)
        page.locator("[data-tekstikoko='larger']").click()
        odota_tallennus(page)
        yli = page.evaluate("() => document.documentElement.scrollWidth - window.innerWidth")
        check("asetukset: ei vaakavieritystä (Suurin)", yli <= 1, yli)
        page.locator("[data-oma-teema]").scroll_into_view_if_needed()
        shot(page, "ilme_puhelin_asetukset")
        page.goto(BASE + "/")
        expect(page.locator("main section.row").first).to_be_visible(timeout=10000)
        yli = page.evaluate("() => document.documentElement.scrollWidth - window.innerWidth")
        check("etusivu: ei vaakavieritystä (Suurin)", yli <= 1, yli)
        virheet = [e for e in errors + errors2 if "favicon" not in e and "401 (Unauthorized)" not in e]
        check("ei JS-virheitä", not virheet, virheet[:3])
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Ulkoasu selaimessa toimii.")


if __name__ == "__main__":
    main()
