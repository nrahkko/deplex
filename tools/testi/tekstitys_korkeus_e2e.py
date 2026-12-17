#!/usr/bin/env python3
"""Tekstityksen korkeus selaimessa (beta.42, pyyntö 4.11.2026: "mahdollisuus säätää tekstitysten korkeutta/sijaintia ruudulla").

Ajetaan puhtaaseen tietokantaan. Käy läpi:
  K1. Asetukset → Mediasoitin: neljä valintaa (Normaali, Hieman ylemmäs, Ylemmäs, Paljon ylemmäs), oletus Normaali;
      esikatselun teksti nousee valitun verran; valinta tallentuu ja säilyy uudelleenlatauksessa; rajapinta antaa arvon ja valintalistan
  K2. Soitin: nosto 0 → tekstitysrivit koskemattomat ja teksti selaimen oletuspaikassa; nosto 16 ja 24 → rivit asetettu
      (snapToLines false, lineAlign end, line = 95 − nosto) ja teksti näkyy mitatusti ylempänä (kuvasta: tekstitys näkyvissä vs. piilotettuna)
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import io
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def valitse_nosto(page, arvo):
    with page.expect_response(lambda r: r.url.endswith("/api/me/soitin") and r.request.method == "PUT") as r:
        page.locator(f"[data-tekstinosto] [data-arvo='{arvo}']").click()
    expect(page.locator(f"[data-tekstinosto] [data-arvo='{arvo}']")).to_have_attribute("aria-checked", "true")
    return r.value


def esikatselun_nosto(page):
    """Esikatselun tekstin alareunan etäisyys ruudun alareunasta, osuutena ruudun korkeudesta."""
    return page.evaluate("""() => {
        const p = document.querySelector('[data-testid=tekstitys-esikatselu]').getBoundingClientRect();
        const s = document.querySelector('.cue-sample').getBoundingClientRect();
        return (p.bottom - s.bottom) / p.height;
    }""")


def teksti_alin(nakyvilla, piilossa):
    """Kahden samasta pysäytetystä ruudusta otetun kuvan (tekstitys näkyvissä / piilotettu) erotuksesta: tekstin alareunan
    pikselirivi osuutena kuvan korkeudesta (None = eroa ei löytynyt). Näin testivideon kirjava kuvio ei sekoita mittausta."""
    from PIL import Image, ImageChops
    a = Image.open(io.BytesIO(nakyvilla)).convert("L")
    b = Image.open(io.BytesIO(piilossa)).convert("L")
    d = ImageChops.difference(a, b).point(lambda v: 255 if v > 40 else 0)
    w, h = d.size
    px = d.load()
    rivit = [y for y in range(h) if sum(1 for x in range(0, w, 2) if px[x, y]) >= 12]
    return (max(rivit) / h) if rivit else None


def soittimen_tekstitys(page, m1):
    """Avaa soittimen, valitsee tekstityksen, pysäyttää kohtaan, jossa rivi näkyy. Palauttaa (rivien ominaisuudet, kuva)."""
    page.goto(BASE + f"/katso/{m1}")
    page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentTime > 1.2; }", timeout=20000)
    page.mouse.move(700, 450)
    page.locator("button[data-menu='subs']").click()
    expect(page.locator(".menu")).to_be_visible()
    texts = page.locator(".menu button").all_inner_texts()
    pick = next(i for i, x in enumerate(texts) if "Ei tekstitystä" not in x and "poltetaan" not in x and "Hae lisää" not in x)
    page.locator(".menu button").nth(pick).click()
    page.wait_for_function("() => Array.from(document.querySelector('video').textTracks).some(t => t.mode === 'showing' && t.cues && t.cues.length > 0)", timeout=10000)
    page.evaluate("() => { const v = document.querySelector('video'); v.pause(); v.currentTime = 2.0; }")
    page.wait_for_timeout(900)
    props = page.evaluate("""() => Array.from(document.querySelector('video').textTracks)
        .filter(t => t.mode === 'showing').flatMap(t => Array.from(t.cues).map(c => ({snap: c.snapToLines, line: c.line, align: c.lineAlign, ct: c.constructor.name, tr: t.label || t.language, t0: c.startTime, txt: (c.text || '').slice(0, 20)})))""")
    kuva = page.locator("video").screenshot()
    # Sama pysäytetty ruutu ilman tekstitystä (raita piilotettu), jotta tekstin paikka voidaan mitata erotuksesta.
    page.evaluate("() => Array.from(document.querySelector('video').textTracks).forEach(t => { if (t.mode === 'showing') t.mode = 'hidden'; })")
    page.wait_for_timeout(500)
    ilman = page.locator("video").screenshot()
    page.evaluate("() => Array.from(document.querySelector('video').textTracks).forEach(t => { if (t.mode === 'hidden') t.mode = 'showing'; })")
    return props, kuva, ilman


def tallenna(nimi, kuva):
    with open(os.path.join(OUT, f"{nimi}.png"), "wb") as f:
        f.write(kuva)


def main():
    m1 = gid("m1")
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])

        print("K1. Asetukset")
        a.goto(BASE + "/asetukset?osio=soitin")
        expect(a.locator("[data-tekstinosto]")).to_be_visible(timeout=10000)
        chips = a.locator("[data-tekstinosto] [role=radio]")
        nimet = chips.all_inner_texts()
        check("neljä valintaa suomeksi", nimet == ["Normaali", "Hieman ylemmäs", "Ylemmäs", "Paljon ylemmäs"], nimet)
        check("oletus Normaali", a.locator("[data-tekstinosto] [data-arvo='0']").get_attribute("aria-checked") == "true")
        o0 = esikatselun_nosto(a)
        check("esikatselu: teksti alhaalla (noin 4 %)", 0.02 < o0 < 0.08, o0)
        r = valitse_nosto(a, 16)
        check("tallennus 200 ja arvo vastauksessa", r.status == 200 and r.json()["subtitleLift"] == 16 and r.json()["options"]["lifts"] == [0, 8, 16, 24], r.status)
        a.wait_for_timeout(400)
        o16 = esikatselun_nosto(a)
        check("esikatselu: teksti nousi noin 16 prosenttiyksikköä", 0.12 < o16 - o0 < 0.20, (o0, o16))
        shot(a, "korkeus-1-asetukset")
        a.reload()
        expect(a.locator("[data-tekstinosto]")).to_be_visible(timeout=10000)
        a.wait_for_timeout(500)
        check("säilyy uudelleenlatauksessa", a.locator("[data-tekstinosto] [data-arvo='16']").get_attribute("aria-checked") == "true")
        js = a.evaluate("fetch('/api/me/soitin').then(r => r.json())")
        check("rajapinta: subtitleLift 16, muut kentät ennallaan", js["subtitleLift"] == 16 and js["subtitleColor"] == "white" and js["subtitleBackground"] == "box", js)

        print("K2. Soitin")
        valitse_nosto(a, 0)
        props0, kuva0, ilman0 = soittimen_tekstitys(a, m1)
        check("nosto 0: rivit koskemattomat (snapToLines true, line auto)", props0 and all(x["snap"] is True and x["line"] == "auto" for x in props0), props0[:2])
        tallenna("korkeus-kuva-0", kuva0)
        y0 = teksti_alin(kuva0, ilman0)
        check("nosto 0: teksti näkyy kuvassa", y0 is not None, y0)
        a.goto(BASE + "/asetukset?osio=soitin")
        expect(a.locator("[data-tekstinosto]")).to_be_visible(timeout=10000)
        valitse_nosto(a, 16)
        props16, kuva16, ilman16 = soittimen_tekstitys(a, m1)
        check("nosto 16: rivit asetettu (snapToLines false, line 79, lineAlign end)",
              props16 and all(x["snap"] is False and x["line"] == 79 and x["align"] == "end" for x in props16), props16)
        tallenna("korkeus-kuva-16", kuva16)
        y16 = teksti_alin(kuva16, ilman16)
        check("nosto 16: teksti näkyy kuvassa", y16 is not None, y16)
        shot(a, "korkeus-2-soitin-16")
        a.goto(BASE + "/asetukset?osio=soitin")
        expect(a.locator("[data-tekstinosto]")).to_be_visible(timeout=10000)
        valitse_nosto(a, 24)
        props24, kuva24, ilman24 = soittimen_tekstitys(a, m1)
        check("nosto 24: rivit asetettu (line 71)", props24 and all(x["snap"] is False and x["line"] == 71 for x in props24), props24[:2])
        tallenna("korkeus-kuva-24", kuva24)
        y24 = teksti_alin(kuva24, ilman24)
        if y0 is not None and y16 is not None and y24 is not None:
            check("mitattu: nosto 16 siirsi tekstiä ylös noin 16 % videon korkeudesta", 0.12 < y0 - y16 < 0.22, (y0, y16))
            check("mitattu: nosto 24 siirsi tekstiä ylös noin 24 % videon korkeudesta", 0.20 < y0 - y24 < 0.30, (y0, y24))
        else:
            check("mitattu: teksti löytyi kaikista kuvista", False, (y0, y16, y24))
        check("selaimen konsolissa ei odottamattomia virheitä", not [e for e in errors if "favicon" not in e and "401" not in e], errors[:3])
        browser.close()
    if FAILS:
        print(f"\n{len(FAILS)} tarkistusta epäonnistui")
        sys.exit(1)
    print("\nKaikki tekstityksen korkeuden selaintestit läpi.")


if __name__ == "__main__":
    main()
