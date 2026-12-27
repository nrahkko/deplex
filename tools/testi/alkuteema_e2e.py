#!/usr/bin/env python3
"""Alkuteema selaimessa (beta.48, päätös 7.11.2026; suunnitelma osa 4, P-SKRIPTI A, P-TOISTO A).

  E1. Asetukset → Ylläpito → Alkuteemat: oletus aikuisille Deplex-tunnus; esikatselu toistuu
  E2. Elokuva alusta: tunnus peittää soittimen, Ohita kohdistettu, pääkohde odottaa (tauolla, kohdassa 0);
      tunnuksen loputtua pääkohde alkaa itsestään
  E3. Ohita-painike: pääkohde alkaa heti
  E4. Tiedotekortti ylläpidosta: tunnuksen jälkeen kortti (otsikko, teksti); Enter ohittaa tunnuksen ja kortin
  E5. Ei alkuteemaa: itsestään alkanut seuraava jakso (?jatko=1) eikä kesken jääneen jatkaminen (ei edes kysytä)
  E6. Oma video ylläpidosta (MP4) ja profiilin valinta Mediasoittimen asetuksista → soitin toistaa sen;
      valinta "Ei alkuteemaa" ja tiedotteet pois → suoraan pääkohteeseen
  E7. Puhelin: kortti mahtuu ruutuun; ei JS-virheitä
Ajetaan katselukerta lyhyenä (DEPLEX_ALKUTEEMA_IKKUNA_S=3). Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import subprocess
import sys
import tempfile

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
IKKUNA_MS = int(os.environ.get("DEPLEX_ALKUTEEMA_IKKUNA_S", "3")) * 1000 + 600

PAA = "() => { const v = document.querySelector('.player > video'); return { paused: v.paused, t: v.currentTime }; }"
ALKU = "() => { const v = document.querySelector('.alkuteema video'); return v ? { src: v.currentSrc, t: v.currentTime, paused: v.paused, muted: v.muted } : null; }"


def kuva(page, nimi):
    page.screenshot(path=os.path.join(OUT, f"{nimi}.png"))


def elokuvat(page):
    js = page.evaluate("async () => (await (await fetch('/api/items?type=movie&limit=10')).json()).items")
    return [m["id"] for m in js]


def odota_paa_kaynnissa(page, timeout=15000):
    page.wait_for_function("() => { const v = document.querySelector('.player > video'); return v && !v.paused && v.currentTime > 0.3; }", timeout=timeout)


def main():
    tmp = tempfile.mkdtemp(prefix="alkuteema-e2e-")
    oma = os.path.join(tmp, "oma.mp4")
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=25:duration=4",
                    "-f", "lavfi", "-i", "sine=frequency=330:duration=4", "-c:v", "libx264", "-pix_fmt", "yuv420p",
                    "-c:a", "aac", "-shortest", "-movflags", "+faststart", oma], check=True)
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, page, errors = kirjaudu(browser, "testi-sub-alkuteema-e2e", "Alkuteema Selain", ["role-admin"])
        kysyt = []
        page.on("request", lambda r: "/alkuteema?" in r.url and kysyt.append(r.url))
        m1, m2 = elokuvat(page)[:2]

        print("E1. Ylläpito: oletus")
        page.goto(BASE + "/yllapito?osio=sisalto")
        osio = page.locator("[data-alkuteema-admin]")
        expect(osio).to_be_visible(timeout=10000)
        page.locator("[data-alkuteema-oletus='aikuiset']").select_option("valmis")
        page.wait_for_load_state("networkidle")
        o = page.evaluate("async () => (await (await fetch('/api/admin/alkuteemat')).json()).oletus")
        check("oletus aikuisille Deplex-tunnus, lapsille pois", o == {"aikuiset": "valmis", "lapset": "pois"}, o)
        page.locator("[data-esikatsele='valmis']").click()
        page.wait_for_function("() => { const v = document.querySelector('[data-esikatselu-video]'); return v && v.currentTime > 0.5; }", timeout=10000)
        check("esikatselu toistuu", True)
        osio.scroll_into_view_if_needed()
        shot(page, "alkuteema_yllapito")

        print("E2. Tunnus ennen elokuvaa")
        page.goto(BASE + f"/katso/{m1}?alusta=1")
        expect(page.locator("[data-alkuteema='video']")).to_be_visible(timeout=10000)
        page.wait_for_function("() => (document.querySelector('.alkuteema video')?.currentTime ?? 0) > 1.2", timeout=10000)
        a = page.evaluate(ALKU)
        paa = page.evaluate(PAA)
        check("tunnus toistuu", a and a["src"].endswith("/alkuteema/tunnus.mp4") and not a["paused"], a)
        check("pääkohde odottaa tauolla alussa", paa["paused"] and paa["t"] < 0.1, paa)
        check("Ohita kohdistettu", page.evaluate("() => document.activeElement?.hasAttribute('data-alku-ohita')"))
        check("Ohita-painike näkyy", page.locator("[data-alku-ohita]").is_visible())
        kuva(page, "alkuteema_tunnus")
        expect(page.locator(".alkuteema")).to_have_count(0, timeout=10000)
        odota_paa_kaynnissa(page)
        check("tunnuksen jälkeen pääkohde alkoi itsestään", True)
        page.wait_for_timeout(1500)

        print("E3. Ohita")
        page.goto(BASE + f"/katso/{m2}?alusta=1")
        expect(page.locator("[data-alkuteema='video']")).to_be_visible(timeout=10000)
        page.wait_for_timeout(700)
        page.locator("[data-alku-ohita]").click()
        expect(page.locator(".alkuteema")).to_have_count(0, timeout=2000)
        odota_paa_kaynnissa(page, 8000)
        check("Ohita: pääkohde alkoi heti", page.evaluate(PAA)["t"] < 4, page.evaluate(PAA))

        print("E4. Tiedotekortti")
        page.goto(BASE + "/yllapito?osio=sisalto")
        page.locator("[data-uusi-kortti]").click()
        page.locator("[data-kortti-otsikko]").fill("Perheen leffailta")
        page.locator("[data-kortti-teksti]").fill("Perjantaina klo 19 olohuoneessa.")
        page.locator("[data-kortti-tallenna]").click()
        expect(page.locator("[data-alkuteema-kortti]")).to_have_count(1, timeout=5000)
        page.wait_for_timeout(IKKUNA_MS)
        page.goto(BASE + f"/katso/{m1}?alusta=1")
        expect(page.locator("[data-alkuteema='video']")).to_be_visible(timeout=10000)
        page.wait_for_timeout(500)
        page.keyboard.press("Enter")
        kortti = page.locator("[data-alkuteema='kortti']")
        expect(kortti).to_be_visible(timeout=3000)
        check("kortin otsikko ja teksti", kortti.locator("h1").inner_text() == "Perheen leffailta"
              and "Perjantaina klo 19" in kortti.inner_text(), kortti.inner_text())
        check("Ohita kohdistettu kortissa", page.evaluate("() => document.activeElement?.hasAttribute('data-alku-ohita')"))
        check("pääkohde yhä tauolla", page.evaluate(PAA)["paused"])
        kuva(page, "alkuteema_kortti")
        page.keyboard.press("Enter")
        expect(page.locator(".alkuteema")).to_have_count(0, timeout=2000)
        odota_paa_kaynnissa(page, 8000)
        check("Enter ohitti kortin: pääkohde alkoi", True)
        # Jatkokohta talteen toiston aikana (raportti 10 s välein). Pelkkä sivunvaihto hukkasi Chromiumissa joskus
        # lopetusraportin (keepalive), ja E5 epäonnistui satunnaisesti (28.12.2026).
        page.wait_for_event("request", predicate=lambda r: "/api/playback/report" in r.url and '"progress"' in (r.post_data or ""), timeout=15000)
        page.wait_for_timeout(500)

        print("E5. Ei alkuteemaa jatkettaessa")
        page.goto(BASE + "/")
        page.wait_for_timeout(IKKUNA_MS)
        ennen = len(kysyt)
        page.goto(BASE + f"/katso/{m2}?jatko=1")
        odota_paa_kaynnissa(page, 15000)
        check("itsestään alkanut seuraava (jatko=1): ei kysytä, ei peitettä", len(kysyt) == ennen and page.locator(".alkuteema").count() == 0, kysyt[ennen:])
        page.wait_for_timeout(2500)
        page.goto(BASE + "/")
        page.wait_for_timeout(IKKUNA_MS)
        ennen = len(kysyt)
        page.goto(BASE + f"/katso/{m1}")
        odota_paa_kaynnissa(page, 15000)
        alku_t = page.evaluate(PAA)["t"]
        check("kesken jääneen jatkaminen: ei kysytä, toisto jatkuu kohdasta", len(kysyt) == ennen and page.locator(".alkuteema").count() == 0
              and alku_t > 1.5, (kysyt[ennen:], alku_t))

        print("E6. Oma video ja profiilin valinta")
        page.goto(BASE + "/yllapito?osio=sisalto")
        page.locator("[data-alkuteema-tiedosto]").set_input_files(oma)
        page.locator("[data-alkuteema-nimi]").fill("Testisarja")
        page.locator("[data-alkuteema-lataa]").click()
        expect(page.locator("[data-alkuteema-video]")).to_have_count(1, timeout=15000)
        check("ladattu video listassa nimellä", "Testisarja" in page.locator("[data-alkuteema-video]").inner_text())
        page.goto(BASE + "/asetukset?osio=toisto")
        valinta = page.locator("[data-alkuteema]")
        expect(valinta).to_be_visible(timeout=10000)
        check("oletuksen kuvaus näyttää ylläpitäjän valinnan", "Deplex-tunnus" in valinta.locator("option[value='oletus']").inner_text(),
              valinta.locator("option[value='oletus']").inner_text())
        vid = page.evaluate("async () => (await (await fetch('/api/me/soitin')).json()).options.alkuteemat[0].id")
        valinta.select_option(f"video:{vid}")
        page.wait_for_load_state("networkidle")
        page.locator("[data-alkuteema-asetus]").scroll_into_view_if_needed()
        shot(page, "alkuteema_asetus")
        page.wait_for_timeout(IKKUNA_MS)
        page.goto(BASE + f"/katso/{m2}?alusta=1")
        expect(page.locator("[data-alkuteema='video']")).to_be_visible(timeout=10000)
        page.wait_for_function("() => (document.querySelector('.alkuteema video')?.currentTime ?? 0) > 0.5", timeout=10000)
        a = page.evaluate(ALKU)
        check("profiilin oma video toistuu", a and f"/api/alkuteemat/{vid}/video" in a["src"], a)
        page.locator("[data-alku-ohita]").click()
        page.locator("[data-alku-ohita]").click(timeout=3000)
        expect(page.locator(".alkuteema")).to_have_count(0, timeout=3000)
        page.goto(BASE + "/asetukset?osio=toisto")
        page.locator("[data-alkuteema]").select_option("pois")
        page.wait_for_load_state("networkidle")
        page.locator("[data-tiedotteet]").uncheck()
        page.wait_for_load_state("networkidle")
        s = page.evaluate("async () => { const p = await (await fetch('/api/me/soitin')).json(); return [p.alkuteema, p.tiedotteet]; }")
        check("asetukset tallentuivat (pois, ei tiedotteita)", s == ["pois", False], s)
        page.wait_for_timeout(IKKUNA_MS)
        page.goto(BASE + f"/katso/{m1}?alusta=1")
        odota_paa_kaynnissa(page, 15000)
        check("ei alkuteemaa eikä korttia", page.locator(".alkuteema").count() == 0)
        ctx.close()

        print("E7. Puhelin")
        ctx, page, errors2 = kirjaudu(browser, "testi-sub-alkuteema-puhelin", "Alkuteema Puhelin", ["role-admin"], viewport=(390, 844))
        page.evaluate("""async () => { const me = await (await fetch('/api/me')).json();
            await fetch('/api/admin/alkuteemat/oletus', { method: 'PUT', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': me.csrf },
                body: JSON.stringify({ aikuiset: 'pois', lapset: 'pois' }) }); }""")
        m = elokuvat(page)[2]
        page.goto(BASE + f"/katso/{m}?alusta=1")
        kortti = page.locator("[data-alkuteema='kortti']")
        expect(kortti).to_be_visible(timeout=10000)
        leveys = page.evaluate("() => document.querySelector('.kortti').getBoundingClientRect().width")
        check("kortti mahtuu puhelimen ruutuun", 0 < leveys <= 390, leveys)
        kuva(page, "alkuteema_kortti_puhelin")
        expect(page.locator(".alkuteema")).to_have_count(0, timeout=9000)
        odota_paa_kaynnissa(page, 8000)
        check("kortin ajan jälkeen pääkohde alkoi itsestään", True)
        virheet = [e for e in errors + errors2 if "favicon" not in e and "401 (Unauthorized)" not in e]
        check("ei JS-virheitä", not virheet, virheet[:3])
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Alkuteema selaimessa toimii.")


if __name__ == "__main__":
    main()
