#!/usr/bin/env python3
"""Asetukset-sivun uudistus selaimessa (beta.33, päätös 2.11.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  S1. Aino (ylläpitäjä, kotiverkko): välilehdet Yleiset · Mediasoitin · Profiilit ja laitteet · Suora TV ja
      tallenteet · Liitännäiset · Jellyfin · Tilastot · Ylläpito; Yleiset: profiili, teema, kieli, tili
  S2. Mediasoitin: ääniraidan kieli, tekstitys aina + kieli, tausta varjo, väri keltainen (esikatselu),
      seuraava jakso pois (laskuri estetty), laatu kotona 720p (laite); säilyy uudelleenlatauksessa;
      tekstityksen tyyli koko sivulle (subs-bg-shadow, subs-c-yellow)
  S3. Profiilit ja laitteet: profiililista ja laitteet
  S4. Suora TV ja tallenteet: Omat kanavat -linkki, virittimet, opas ("Päivitä opas nyt"), tallenteet,
      varakanavat, kanavalähteet
  S5. Liitännäiset: Kuvat toimii, Pilvi ei vastaa, Seerr, Matrix, telkkarit ("Tarkista telkkarit")
  S6. Jellyfin: mediamoottori ja ajastetut tehtävät
  S7. Onni (tavallinen käyttäjä): ei ylläpidon välilehtiä
  S8. Puhelin: Mediasoitin ilman vaakavieritystä; ei JavaScript-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def tabs(page):
    """beta.59: sivupalkin osiot (tietokoneen leveydellä)."""
    return page.locator(".sivupalkki nav a").evaluate_all("els => els.map(e => e.dataset.osio)")


def osio(page, nimi, alue="asetukset"):
    page.goto(BASE + f"/{alue}?osio={nimi}")
    expect(page.locator(f".sivupalkki a[data-osio={nimi}][aria-current=page]")).to_be_visible(timeout=10000)


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()

        print("S1. Yleiskuva, osiot ja haku (beta.59)")
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        a.goto(BASE + "/asetukset")
        expect(a.locator("[data-avaa-yllapito]").first).to_be_visible(timeout=10000)
        t = tabs(a)
        check("osiot järjestyksessä (1.3 ilmoitukset, 1.4 yksityisyys)", t == ["profiili", "toisto", "ilmoitukset", "yksityisyys", "laite", "turvallisuus", "perhe"], t)
        nimet = [n.strip() for n in a.locator(".sivupalkki nav a").all_inner_texts()]
        check("nimet suomeksi", nimet == ["Profiili ja ulkoasu", "Toisto", "Ilmoitukset", "Suositukset ja yksityisyys", "Tämä laite", "Kirjautuminen ja turvallisuus", "Perhe"], nimet)
        yk = a.locator("[data-yleiskuva] li").all_inner_texts()
        check("yleiskuvassa osiot nykyisine arvoineen", len(yk) == 7 and "PIN" in yk[5], yk)
        check("yleiskuvassa ei ylläpito-osioita", a.locator("section[data-stats], section[aria-labelledby=palvelin]").count() == 0)
        shot(a, "as_0_yleiskuva")
        a.locator("[data-asetushaku]").first.fill("tekstity")
        expect(a.locator("[data-hakutulokset] a").first).to_be_visible(timeout=5000)
        osumat = a.locator("[data-hakutulokset] a").evaluate_all("els => els.map(e => e.getAttribute('href'))")
        check("haku löytää tekstityksen Toisto-osiosta", any("osio=toisto" in h for h in osumat), osumat)
        shot(a, "as_0_haku")
        a.locator("[data-asetushaku]").first.fill("face id")
        expect(a.locator("[data-hakutulokset] a").first).to_be_visible(timeout=5000)
        osumat = a.locator("[data-hakutulokset] a").evaluate_all("els => els.map(e => e.getAttribute('href'))")
        check("haku: Face ID → turvallisuus", any("osio=turvallisuus" in h for h in osumat), osumat)
        a.locator("[data-asetushaku]").first.fill("")
        osio(a, "profiili")
        check("Profiili ja ulkoasu: kuva, teema", a.locator("section[data-osa=ulkoasu]").count() == 1
              and a.get_by_role("radio", name="Ruska", exact=True).count() == 1)
        check("laajuusmerkintä", "kaikilla laitteilla" in a.locator("[data-laajuus]").inner_text())
        check("ei tekstityksen kokoa eikä profiililistaa", a.locator("[data-koko]").count() == 0 and a.locator(".profiles").count() == 0)
        check("Etusivun rivit -linkki", a.locator("[data-etusivu-linkki]").get_attribute("href") == "/etusivu")
        shot(a, "as_1_profiili")
        osio(a, "laite")
        check("Tämä laite: kieli ja kuvanlaatu", a.locator("section[aria-labelledby=kieli]").count() == 1 and a.locator("[data-laatu=koti]").count() == 1)
        check("laajuus: vain tämä laite", "vain tätä laitetta" in a.locator("[data-laajuus]").inner_text())
        osio(a, "turvallisuus")
        check("turvallisuus: avaimet, PIN, tili, uloskirjautuminen", a.locator("[data-avaimet]").count() == 1
              and a.locator("[data-vaihda-pin]").count() == 1 and a.locator("section[aria-labelledby=tili]").count() == 1
              and a.locator("[data-kirjaudu-ulos]").count() == 1)
        shot(a, "as_1_turvallisuus")

        print("S2. Toisto")
        a.locator(".sivupalkki a[data-osio=toisto]").click()
        a.wait_for_url("**/asetukset?osio=toisto", timeout=5000)
        expect(a.locator("[data-soitin] [data-aani]")).to_be_visible(timeout=10000)
        # beta.43.4: oletus suomi → englanti (ennen: alkuperäinen).
        check("oletus: tiedoston ääni, toinen englanti", a.locator("[data-aani]").input_value() == "orig" and a.locator("[data-aani2]").input_value() == "eng")
        with a.expect_response(lambda r: r.url.endswith("/api/me/soitin") and r.request.method == "PUT") as r1:
            a.locator("[data-aani]").select_option("eng")
        check("ääniraidan kieli tallentui", r1.value.status == 200 and r1.value.json()["audioLanguage"] == "eng", r1.value.status)
        for sel, arvo in (("[data-tekstitys-tila]", "always"), ("[data-tausta]", "shadow"), ("[data-vari]", "yellow")):
            with a.expect_response(lambda r: r.url.endswith("/api/me/soitin") and r.request.method == "PUT"):
                a.locator(f"{sel} [data-arvo={arvo}]").click()
            expect(a.locator(f"{sel} [data-arvo={arvo}]")).to_have_attribute("aria-checked", "true")
        with a.expect_response(lambda r: r.url.endswith("/api/me/soitin") and r.request.method == "PUT"):
            a.locator("[data-tekstitys-kieli]").select_option("sme")
        esik = a.locator(".preview")
        check("esikatselu: varjo ja keltainen", "subs-bg-shadow" in esik.get_attribute("class") and "subs-c-yellow" in esik.get_attribute("class"),
              esik.get_attribute("class"))
        vari = a.evaluate("getComputedStyle(document.querySelector('.cue-sample')).color")
        check("esikatselun teksti keltainen", vari == "rgb(255, 216, 74)", vari)
        with a.expect_response(lambda r: r.url.endswith("/api/me/soitin") and r.request.method == "PUT"):
            a.locator("[data-autoplay]").uncheck()
        check("laskuri estetty, kun automaattinen toisto pois", a.locator("[data-laskuri] [data-arvo='15']").is_disabled())
        with a.expect_response(lambda r: "/api/me/prefs" in r.url):
            a.locator("[data-koko] [data-arvo=l]").click()
        check("Toisto-osiossa ei kuvanlaatua (laitekohtainen)", a.locator("[data-laatu]").count() == 0)
        shot(a, "as_2_toisto")
        osio(a, "laite")
        a.locator("[data-laatu=koti]").select_option("720p")
        check("laatu kotona tälle laitteelle", a.evaluate("localStorage.getItem('media.laatu.koti')") == "720p")
        osio(a, "laite")
        check("säilyy: laatu 720p", a.locator("[data-laatu=koti]").input_value() == "720p")
        osio(a, "toisto")
        expect(a.locator("[data-aani]")).to_be_visible(timeout=10000)
        a.wait_for_timeout(500)
        check("säilyy: ääni eng, tekstitys sme, aina", a.locator("[data-aani]").input_value() == "eng"
              and a.locator("[data-tekstitys-kieli]").input_value() == "sme"
              and a.locator("[data-tekstitys-tila] [data-arvo=always]").get_attribute("aria-checked") == "true")
        check("säilyy: automaattinen pois, koko l", not a.locator("[data-autoplay]").is_checked()
              and a.locator("[data-koko] [data-arvo=l]").get_attribute("aria-checked") == "true")
        shell = a.locator("div.shell").get_attribute("class")
        check("tekstitystyyli koko sivulle (soitin)", "subs-bg-shadow" in shell and "subs-c-yellow" in shell and "subs-l" in shell, shell)

        print("S3. Perhe")
        osio(a, "perhe")
        expect(a.locator(".profiles")).to_be_visible(timeout=10000)
        check("profiilit ja laitteet samassa osiossa", a.locator("section[aria-labelledby=profiilit]").count() == 1
              and a.locator("section[aria-labelledby=laitteet]").count() == 1)
        check("PIN-vaihto ei enää Perhe-osiossa", a.locator("[data-vaihda-pin]").count() == 0)

        print("S4. Ylläpito → Palvelimen tila (Suora TV)")
        osio(a, "palvelinasetukset", "yllapito")  # 0.33.0: säädöt omassa osiossaan (ennen Tilan osia)
        a.locator("[data-osat=palvelinasetukset] a[data-kohta=suoratv]").click()
        expect(a.locator("[data-suoratv-admin] [data-virittimet]")).to_be_visible(timeout=10000)
        txt = a.locator("[data-suoratv-admin]").inner_text()
        check("virittimet, tallenteet ja varakanavat", "Yle (netti)" in txt and "Antenni" in txt and "tallennetta" in txt and "1 → 901" in txt, txt)
        a.locator("[data-opas-paivita]").click()
        expect(a.get_by_text("Oppaan päivitys käynnistyi.")).to_be_visible(timeout=8000)
        shot(a, "as_3_tila")
        osio(a, "sisalto", "yllapito")
        expect(a.locator("[data-kanavalahteet]")).to_be_visible(timeout=10000)
        check("kanavalähteiden hyväksyntä Sisältö-osiossa", a.locator("[data-kanavalahteet]").count() == 1)

        print("S5. Liitännäiset (Palvelimen tila)")
        a.goto(BASE + "/yllapito?osio=tila&kohta=liitannaiset")  # 0.19.0: Tila on jaettu osiin
        expect(a.locator("[data-moduuli=kuvat]")).to_be_visible(timeout=10000)
        check("Kuvat toimii, Pilvi ei vastaa", "Toimii" in a.locator("[data-moduuli=kuvat]").inner_text()
              and "Ei vastaa" in a.locator("[data-moduuli=pilvi]").inner_text())
        check("Seerr ja Matrix", "versio 2.7.3" in a.locator("[data-seerr]").inner_text() and "@media:" in a.locator("[data-matrix]").inner_text())
        a.locator("[data-tarkista-telkkarit]").click()
        expect(a.locator("[data-telkkari=keittio]")).to_contain_text("Televisio ei vastaa", timeout=15000)
        check("olohuoneen telkkari vastaa", "Toimii" in a.locator("[data-telkkari=olohuone]").inner_text(), a.locator("[data-telkkari=olohuone]").inner_text())
        shot(a, "as_4_liitannaiset")

        print("S6. Jellyfin (Palvelimen tila)")
        a.goto(BASE + "/yllapito?osio=tila&kohta=palvelin")
        expect(a.locator("section[aria-labelledby=palvelin]")).to_be_visible(timeout=10000)
        check("mediamoottori näkyy", a.get_by_text("Mediamoottori").count() >= 1)
        a.goto(BASE + "/yllapito?osio=tila&kohta=jftehtavat")
        expect(a.locator("[data-tehtava=RefreshGuide]")).to_be_visible(timeout=10000)
        check("moottorin tehtävät", a.locator("[data-tehtava]").count() >= 2)
        shot(a, "as_5_jellyfin")

        print("S7. Tavallinen käyttäjä")
        jctx, j, jerr = kirjaudu(browser, "testi-sub-onni", "Onni Testi", ["role-user"])
        j.goto(BASE + "/asetukset")
        expect(j.locator("[data-yleiskuva]")).to_be_visible(timeout=10000)
        j.wait_for_timeout(800)
        tj = tabs(j)
        check("omat osiot, ei ylläpitoa", tj == ["profiili", "toisto", "ilmoitukset", "yksityisyys", "laite", "turvallisuus", "perhe"]
              and j.locator("[data-avaa-yllapito]").count() == 0, tj)
        j.goto(BASE + "/asetukset?osio=liitannaiset")
        j.wait_for_timeout(1200)
        check("vanha ylläpito-osoite → asetusten yleiskuva", j.url.endswith("/asetukset") and j.locator("[data-yleiskuva]").count() == 1, j.url)
        j.goto(BASE + "/yllapito?osio=tila")
        j.wait_for_timeout(800)
        check("suora ylläpito-osoite: ei ylläpitoa", j.locator("section[aria-labelledby=palvelin]").count() == 0)
        osio(j, "toisto")
        expect(j.locator("[data-aani]")).to_be_visible(timeout=10000)
        check("toisen tilin asetukset oletuksina", j.locator("[data-aani]").input_value() == "orig"
              and j.locator("[data-tausta] [data-arvo=box]").get_attribute("aria-checked") == "true")

        print("S8. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + "/asetukset")
        expect(ph.locator("[data-yleiskuva]")).to_be_visible(timeout=10000)
        check("puhelimessa ei sivupalkkia", not ph.locator(".sivupalkki").is_visible())
        shot(ph, "as_6_puhelin_yleiskuva")
        ph.locator("[data-yleiskuva-osio=toisto]").click()
        expect(ph.locator("[data-aani]")).to_be_visible(timeout=10000)
        check("takaisin-linkki näkyy", ph.locator("a.takaisin").is_visible())
        leveys = ph.evaluate("document.documentElement.scrollWidth")
        check("ei vaakavieritystä puhelimessa", leveys <= 390, leveys)
        shot(ph, "as_6_puhelin")

        virheet = [e for e in errors + jerr if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki asetusten selaintestit läpi.")


if __name__ == "__main__":
    main()
