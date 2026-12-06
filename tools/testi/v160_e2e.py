#!/usr/bin/env python3
"""Puuttuvat jaksot ja tekstityksen ajoitus selaimessa (1.6, päätös 5.12.2026: U1 ja U2).

  S1. Sarjan sivu: "2 jaksoa puuttuu" ja pyyntöpainike; puuttuvat jaksot omalla paikallaan jaksolistassa
      (1x3 jaksojen 2 ja 4 välissä), latautuva merkitty; tulevat jaksot omalla rivillään
  S2. Pyyntö: painike → "Pyydetty", Sonarrin haku vain puuttuville; sivun uusi avaus näyttää saman tilan
  S3. Sarja, jota Sonarrissa ei ole: ei osiota
  S4. Soitin: tekstitysvalikossa ajoitus, kun tekstimuotoinen tekstitys on valittu; + ja − siirtävät repliikkejä
      (ytimen siirto=<ms>), Nollaa palauttaa; ilman tekstitystä ei säädintä
  S5. Ajoitus säilyy samalle kohteelle tällä laitteella, ei siirry toiselle kohteelle
  S6. Puhelin: osio ja valikko mahtuvat ruutuun; ei konsolivirheitä
Ajetaan puhtaaseen tietokantaan. Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402
from puuttuvat_testi import gid, jakso, kausi, lisaa, sarja, sj, so  # noqa: E402

TICKS = 10_000_000


def elokuva(avain, nimi):
    return lisaa(avain, Name=nimi, Type="Movie", Library="Elokuvat", ProductionYear=2021, OfficialRating="K-7",
                 RunTimeTicks=20 * TICKS, Container="webm", Media="webm", DateCreated="2026-12-01T10:00:00Z")


def avaa_soitin(page, iid):
    page.goto(BASE + f"/katso/{iid}?alusta=1")
    expect(page.locator("input.seek")).to_be_enabled(timeout=15000)
    page.wait_for_function("() => { const v = document.querySelector('.player > video'); return v && v.readyState >= 1; }", timeout=15000)


def tekstivalikko(page):
    if page.locator("[data-valikko='subs']").count() == 0:
        page.locator(".player").hover()
        page.mouse.move(300, 300)
        page.locator("[data-menu='subs']").click()
    expect(page.locator("[data-valikko='subs']")).to_be_visible()
    return page.locator("[data-valikko='subs']")


def eka_repliikki(page):
    """Näkyvän tekstitysraidan ensimmäisen repliikin alku sekunteina (null = ei ladattu)."""
    return page.evaluate("""() => {
        const v = document.querySelector('.player > video');
        const t = Array.from(v.textTracks).find((x) => x.mode === 'showing');
        return t && t.cues && t.cues.length ? t.cues[0].startTime : null;
    }""")


def odota_repliikki(page, alku):
    page.wait_for_function(
        """(alku) => {
            const v = document.querySelector('.player > video');
            const t = Array.from(v.textTracks).find((x) => x.mode === 'showing');
            return !!t && !!t.cues && t.cues.length > 0 && Math.abs(t.cues[0].startTime - alku) < 0.01;
        }""", arg=alku, timeout=8000)


def main():
    kuvat = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
    s1 = sarja("v16-s1", "Aukkosarja", 7777)
    k1 = kausi("v16-k1", s1, "Aukkosarja", 1, 3)
    for n in (1, 2, 4):
        jakso(f"v16-j{n}", s1, "Aukkosarja", k1, 1, n)
    so("/_test/reset", {})
    so("/_test/aseta", {
        "sarjat": [{"id": 12, "tvdbId": 7777, "title": "Aukkosarja"}],
        "jaksot": {"12": [sj(101, 1, 1, True, True, "2022-09-02T01:00:00Z"), sj(102, 1, 2, True, True, "2022-09-09T01:00:00Z"),
                          sj(103, 1, 3, False, True, "2022-09-16T01:00:00Z"), sj(104, 1, 4, True, True, "2022-09-23T01:00:00Z"),
                          sj(105, 1, 5, False, True, "2022-09-30T01:00:00Z"), sj(106, 1, 6, False, True, "2022-10-07T01:00:00Z"),
                          sj(107, 2, 1, False, True, "2099-01-10T01:00:00Z")]},
        "jono": {"12": [105]},
    })
    e1 = elokuva("v16-e1", "Tekstitetty elokuva")
    e2 = elokuva("v16-e2", "Toinen tekstitetty elokuva")

    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, a, errors = kirjaudu(browser, "testi-sub-v160-e2e", "Kuusi Selain", ["role-admin"])

        print("S1. Sarjan sivu")
        a.goto(BASE + f"/kohde/{s1}")
        osio = a.locator("[data-puuttuvat]")
        expect(osio).to_be_visible(timeout=10000)
        check("otsikko: 3 jaksoa puuttuu (latautuva mukana)", "3 jaksoa puuttuu" in osio.inner_text() and osio.get_attribute("data-puuttuvat") == "3", osio.inner_text())
        check("pyyntöpainike", osio.locator("[data-pyyda-puuttuvat]").inner_text().strip() == "Pyydä puuttuvat jaksot", osio.inner_text())
        check("tulevat jaksot: 1, seuraava 10.1.2099", "Tulossa 1 jakso, seuraava 10.1.2099" in osio.locator("[data-puuttuvat-tulossa]").inner_text(),
              osio.inner_text())
        rivit = a.locator("ol.eps > li")
        jarj = [r.get_attribute("data-puuttuva-jakso") or "jakso" for r in rivit.all()]
        check("puuttuvat omalla paikallaan: 1, 2, [3], 4, [5], [6]", jarj == ["jakso", "jakso", "1x3", "jakso", "1x5", "1x6"], jarj)
        p3 = a.locator("[data-puuttuva-jakso='1x3']")
        check("puuttuva jakso: nimi, merkki ja esityspäivä", "Sonarrin jakso 1x3" in p3.inner_text() and "Puuttuu" in p3.inner_text()
              and "Esitetty 16.9.2022" in p3.inner_text(), p3.inner_text())
        check("latautuva jakso merkitty", "Latautuu" in a.locator("[data-puuttuva-jakso='1x5']").inner_text(), a.locator("[data-puuttuva-jakso='1x5']").inner_text())
        check("puuttuva jakso ei ole linkki", p3.locator("a").count() == 0)
        osio.scroll_into_view_if_needed()
        shot(a, "v160_puuttuvat")

        print("S2. Pyyntö")
        osio.locator("[data-pyyda-puuttuvat]").click()
        expect(osio.locator("[data-puuttuvat-pyydetty]")).to_be_visible(timeout=5000)
        check("pyynnön jälkeen tila, ei painiketta", osio.locator("[data-pyyda-puuttuvat]").count() == 0
              and "Pyydetty" in osio.locator("[data-puuttuvat-pyydetty]").inner_text(), osio.inner_text())
        check("Sonarrin haku puuttuville (ei latautuvalle)", so("/_test/state")["komennot"] == [[103, 106]], so("/_test/state")["komennot"])
        shot(a, "v160_puuttuvat_pyydetty")
        a.reload()
        expect(a.locator("[data-puuttuvat-pyydetty]")).to_be_visible(timeout=10000)
        check("uusi avaus: yhä pyydetty, ei painiketta", a.locator("[data-pyyda-puuttuvat]").count() == 0)

        print("S3. Sarja, jota Sonarrissa ei ole")
        a.goto(BASE + f"/kohde/{gid('s1')}")
        expect(a.locator("ol.eps > li").first).to_be_visible(timeout=10000)
        a.wait_for_timeout(500)
        check("ei puuttuvien osiota", a.locator("[data-puuttuvat]").count() == 0)

        print("S4. Tekstityksen ajoitus")
        avaa_soitin(a, e1)
        v = tekstivalikko(a)
        if v.locator("[data-tekstisiirto]").count() == 0:
            # Oletuksena ei tekstitystä: säädintä ei ole ennen valintaa.
            check("ilman tekstitystä ei säädintä", True)
            v.get_by_role("menuitemradio", name="Suomi").first.click()
            v = tekstivalikko(a)
        else:
            a.locator("[data-valikko='subs']").get_by_role("menuitemradio", name="Ei tekstitystä").click()
            v = tekstivalikko(a)
            check("ilman tekstitystä ei säädintä", v.locator("[data-tekstisiirto]").count() == 0)
            v.get_by_role("menuitemradio", name="Suomi").first.click()
            v = tekstivalikko(a)
        saadin = v.locator("[data-tekstisiirto]")
        expect(saadin).to_be_visible()
        odota_repliikki(a, 1.0)
        check("alussa 0,00 s ja Nollaa pois käytöstä", saadin.locator("output").inner_text() == "0,00 s" and saadin.locator("[data-siirto='nollaa']").is_disabled(),
              saadin.inner_text())
        saadin.locator("[data-siirto='myohemmin']").click()
        saadin.locator("[data-siirto='myohemmin']").click()
        expect(saadin.locator("output")).to_have_text("+0,50 s")
        odota_repliikki(a, 1.5)
        src = a.evaluate("() => Array.from(document.querySelectorAll('.player > video > track')).map((t) => t.getAttribute('src'))")
        check("+0,50 s: raita ladattu siirrettynä (siirto=500), repliikki 1,5 s", any("siirto=500" in (s or "") for s in src) and abs(eka_repliikki(a) - 1.5) < 0.01,
              (src, eka_repliikki(a)))
        check("valikko pysyy auki säädön aikana", a.locator("[data-valikko='subs']").is_visible())
        shot(a, "v160_ajoitus")
        for _ in range(3):
            saadin.locator("[data-siirto='aiemmin']").click()
        expect(saadin.locator("output")).to_have_text("−0,25 s")
        odota_repliikki(a, 0.75)
        check("−0,25 s: repliikki 0,75 s", abs(eka_repliikki(a) - 0.75) < 0.01, eka_repliikki(a))
        saadin.locator("[data-siirto='nollaa']").click()
        expect(saadin.locator("output")).to_have_text("0,00 s")
        odota_repliikki(a, 1.0)
        src = a.evaluate("() => Array.from(document.querySelectorAll('.player > video > track')).map((t) => t.getAttribute('src'))")
        check("Nollaa: alkuperäinen raita ilman siirtoa", not any("siirto=" in (s or "") for s in src) and abs(eka_repliikki(a) - 1.0) < 0.01, src)

        print("S5. Ajoitus säilyy kohteelle")
        saadin.locator("[data-siirto='myohemmin']").click()
        expect(saadin.locator("output")).to_have_text("+0,25 s")
        avaa_soitin(a, e2)
        v = tekstivalikko(a)
        v.get_by_role("menuitemradio", name="Suomi").first.click()
        v = tekstivalikko(a)
        check("toinen kohde: 0,00 s", v.locator("[data-tekstisiirto] output").inner_text() == "0,00 s", v.inner_text())
        avaa_soitin(a, e1)
        v = tekstivalikko(a)
        v.get_by_role("menuitemradio", name="Suomi").first.click()
        v = tekstivalikko(a)
        expect(v.locator("[data-tekstisiirto] output")).to_have_text("+0,25 s")
        odota_repliikki(a, 1.25)
        check("sama kohde uudelleen: +0,25 s ja repliikki 1,25 s", abs(eka_repliikki(a) - 1.25) < 0.01, eka_repliikki(a))

        print("S6. Puhelin")
        a.set_viewport_size({"width": 390, "height": 844})
        a.goto(BASE + f"/kohde/{s1}")
        expect(a.locator("[data-puuttuvat]")).to_be_visible(timeout=10000)
        a.locator("[data-puuttuvat]").scroll_into_view_if_needed()
        check("osio ei leveennä sivua", a.evaluate("document.documentElement.scrollWidth") <= 390, a.evaluate("document.documentElement.scrollWidth"))
        a.screenshot(path=os.path.join(kuvat, "v160_puhelin_puuttuvat.png"))
        avaa_soitin(a, e1)
        a.locator(".player").click(position={"x": 200, "y": 200})
        a.locator("[data-menu='subs']").click()
        expect(a.locator("[data-valikko='subs']")).to_be_visible()
        if a.locator("[data-tekstisiirto]").count() == 0:
            a.locator("[data-valikko='subs']").get_by_role("menuitemradio", name="Suomi").first.click()
            a.locator("[data-menu='subs']").click()
        expect(a.locator("[data-tekstisiirto]")).to_be_visible()
        b = a.locator("[data-valikko='subs']").bounding_box()
        check("tekstitysvalikko ruudun sisällä", b and b["x"] >= 0 and b["x"] + b["width"] <= 390 and b["y"] >= 0, b)
        a.screenshot(path=os.path.join(kuvat, "v160_puhelin_ajoitus.png"))

        virheet = [e for e in errors if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Puuttuvat jaksot ja tekstityksen ajoitus selaimessa OK")


if __name__ == "__main__":
    main()
