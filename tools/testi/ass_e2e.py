#!/usr/bin/env python3
"""ASS/SSA-tekstitykset selaimessa (0.17.0, palaute 6.12.2026: 4K-anime jumitti ja valikko näytti "English" kahdesti).

Ennen: laiteprofiilissa ei ollut ASS:ää, joten Jellyfin poltti tekstityksen kuvaan ja koko video muunnettiin palvelimella
(4K HEVC → jumi). Nyt ASS on ulkoinen: selain piirtää sen itse (JASSUB), WebVTT-versio on varalla.

  S1. Laiteprofiili hyväksyy ASS:n ja SSA:n ulkoisena; ASS-raidat eivät ole poltettavia; url = WebVTT-muunnos,
      assUrl = alkuperäinen; fonttiliite mukana, tekstiliite ei
  S2. Valikko: kieli, raidan nimi (Signs / Full Subtitle), pakotettu/oletus ja muoto; ei suomenkielistä "(pakotettu)"
      kovakoodattuna; englanniksi "forced"/"default"
  S3. Signs valittuna: JASSUB piirtää (canvas), ASS ja fontti haetaan, WebVTT-raita ei näy päällekkäin, kyltti näkyy
      kuvan yläosassa (sijainti säilyy), ei konsolivirheitä
  S4. Varapiirto: kun WebAssembly ei lataudu, sama raita näkyy WebVTT:nä
  S5. Sivun CSP sallii WebAssemblyn ('wasm-unsafe-eval') mutta ei evalia
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import io
import os
import sys
import urllib.request

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def avaa(page, m1):
    with page.expect_response(lambda r: f"/api/playback/{m1}" in r.url and r.request.method == "POST") as r:
        page.goto(BASE + f"/katso/{m1}")
    page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentTime > 1.0; }", timeout=20000)
    return r.value.json()


def valikko(page):
    page.mouse.move(700, 450)
    page.locator("button[data-menu='subs']").click()
    expect(page.locator(".menu")).to_be_visible()
    return page.locator(".menu button").all_inner_texts()


def valitse(page, osa):
    texts = valikko(page)
    page.locator(".menu button").nth(next(i for i, x in enumerate(texts) if osa in x)).click()


def ero_ylaosassa(page):
    """Pysäytetty ruutu kyltin kanssa ja ilman (JASSUBin canvas piilotettu): erottuvien pikselirivien sijainti osuutena."""
    from PIL import Image, ImageChops
    page.evaluate("() => { const v = document.querySelector('video'); v.pause(); v.currentTime = 2.0; }")
    page.wait_for_timeout(1500)
    alue = page.locator("video").bounding_box()
    clip = {"x": alue["x"], "y": alue["y"], "width": alue["width"], "height": alue["height"]}
    kanssa = page.screenshot(clip=clip)
    page.evaluate("() => document.querySelectorAll('canvas.JASSUB').forEach(c => c.style.visibility = 'hidden')")
    page.wait_for_timeout(300)
    ilman = page.screenshot(clip=clip)
    page.evaluate("() => document.querySelectorAll('canvas.JASSUB').forEach(c => c.style.visibility = '')")
    with open(os.path.join(OUT, "ass-kyltti.png"), "wb") as f:
        f.write(kanssa)
    a = Image.open(io.BytesIO(kanssa)).convert("L")
    b = Image.open(io.BytesIO(ilman)).convert("L")
    d = ImageChops.difference(a, b).point(lambda v: 255 if v > 40 else 0)
    w, h = d.size
    px = d.load()
    rivit = [y for y in range(h) if sum(1 for x in range(0, w, 2) if px[x, y]) >= 8]
    return (min(rivit) / h, max(rivit) / h) if rivit else None


def main():
    m1 = gid("m1")
    jf_ctl("/_test/ass", {"id": m1, "on": True})
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])

        print("S1. Toiston tiedot")
        pb = avaa(a, m1)
        tila = jf_ctl("/_test/ass", {"id": m1, "on": True})
        formats = {(x["Format"], x["Method"]) for x in tila["profiles"]}
        check("laiteprofiili: ASS ja SSA ulkoisena", {("ass", "External"), ("ssa", "External")} <= formats, tila["profiles"])
        ass = [s for s in pb["subtitles"] if s.get("format") == "ass"]
        check("kaksi ASS-raitaa, ei poltettavia", len(ass) == 2 and all(s["kind"] == "text" for s in ass), ass)
        check("url = WebVTT-muunnos, assUrl = alkuperäinen",
              all(s["url"] and "Stream.vtt" in s["url"] and s["assUrl"] and "Stream.ass" in s["assUrl"] for s in ass), ass)
        check("raidan nimi, pakotettu ja oletus mukana",
              [(s["name"], s["isForced"], s["isDefault"]) for s in ass] == [("Signs", True, False), ("Full Subtitle", False, True)], ass)
        check("fonttiliite mukana, tekstiliite ei", len(pb.get("fonts") or []) == 1 and "/Attachments/" in pb["fonts"][0], pb.get("fonts"))
        check("muut raidat ennallaan (PGS poltettava, SRT teksti, ei assUrlia)",
              any(s["kind"] == "burn" for s in pb["subtitles"]) and all(not s.get("assUrl") for s in pb["subtitles"] if s.get("format") != "ass"))

        print("S2. Valikko")
        texts = valikko(a)
        shot(a, "ass-1-valikko")
        signs = next((x for x in texts if "Signs" in x), "")
        full = next((x for x in texts if "Full Subtitle" in x), "")
        check("Signs: kieli, nimi, pakotettu, ASS", "englanti" in signs.lower() and "pakotettu" in signs and "ASS" in signs, signs)
        check("Full Subtitle: oletus, ASS", "oletus" in full and "ASS" in full, full)
        check("ei kovakoodattua '(pakotettu)'", not any("(pakotettu)" in x for x in texts), texts)
        check("PGS edelleen 'poltetaan kuvaan'", any("poltetaan kuvaan" in x for x in texts), texts)
        a.keyboard.press("Escape")

        print("S3. ASS-piirto")
        n_fonts = len(jf_ctl("/_test/ass", {"id": m1, "on": True})["fonts"])
        valitse(a, "Signs")
        expect(a.locator("canvas.JASSUB")).to_have_count(1, timeout=15000)
        a.wait_for_timeout(1500)
        tila = jf_ctl("/_test/ass", {"id": m1, "on": True})
        check("ASS haettu", "Signs.ass" in tila["fetches"], tila["fetches"])
        check("fontti haettu", len(tila["fonts"]) > n_fonts, tila["fonts"])
        showing = a.evaluate("() => Array.from(document.querySelector('video').textTracks).filter(t => t.mode === 'showing').map(t => t.id)")
        check("WebVTT-versio ei näy päällekkäin", showing == [], showing)
        y = ero_ylaosassa(a)
        check("kyltti näkyy kuvan yläosassa (sijainti säilyi, ei alareunan rivi)", y is not None and y[1] < 0.4, y)
        shot(a, "ass-2-kyltti")
        valitse(a, "Full Subtitle")
        a.wait_for_timeout(1500)
        tila = jf_ctl("/_test/ass", {"id": m1, "on": True})
        check("raidan vaihto: Full haettu, yksi canvas", "Full Subtitle.ass" in tila["fetches"] and a.locator("canvas.JASSUB").count() == 1, tila["fetches"])
        valitse(a, "Ei tekstitystä")
        expect(a.locator("canvas.JASSUB")).to_have_count(0, timeout=10000)
        check("ei tekstitystä: piirto poistettu", True)
        vakavat = [e for e in errors if "favicon" not in e]
        check("ei konsolivirheitä", not vakavat, vakavat[:3])

        print("S4. Varapiirto WebVTT:nä")
        # 0.28.0: service worker (matkalataukset) palvelisi käännetyt tiedostot välimuistista ohi page.routen, joten
        # varapiirron koe ajetaan omassa kontekstissa ilman service workeria (sama istunto).
        ctx_b = browser.new_context(storage_state=ctx.storage_state(), service_workers="block", locale="fi-FI",
                                    viewport={"width": 1440, "height": 900}, extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        b = ctx_b.new_page()
        b.route("**/*.wasm", lambda r: r.abort())
        avaa(b, m1)
        valitse(b, "Signs")
        b.wait_for_function("() => Array.from(document.querySelector('video').textTracks).some(t => t.mode === 'showing' && t.cues && t.cues.length > 0)", timeout=20000)
        cue = b.evaluate("() => Array.from(document.querySelector('video').textTracks).find(t => t.mode === 'showing').cues[0].text")
        check("WebVTT-raita näkyy, kun ASS-piirto ei käynnisty", "KYLTTI" in cue, cue)
        expect(b.locator("canvas.JASSUB")).to_have_count(0, timeout=15000)
        showing = b.evaluate("() => Array.from(document.querySelector('video').textTracks).filter(t => t.mode === 'showing').length")
        check("aikarajan jälkeen: ei piirtoalustaa, WebVTT näkyy yhä", b.locator("canvas.JASSUB").count() == 0 and showing == 1, showing)
        b.close()
        ctx_b.close()

        print("S5. CSP")
        with urllib.request.urlopen(BASE + "/") as r:
            csp = r.headers.get("Content-Security-Policy", "")
        check("'wasm-unsafe-eval' sallittu, 'unsafe-eval' ei", "'wasm-unsafe-eval'" in csp and "'unsafe-eval'" not in csp, csp[:120])

        print("S6. Englanniksi")
        a.evaluate("() => localStorage.setItem('media-kieli', 'en')")
        avaa(a, m1)
        texts = valikko(a)
        signs = next((x for x in texts if "Signs" in x), "")
        check("English – Signs · forced · ASS", signs.startswith("English") and "forced" in signs and "pakotettu" not in signs, signs)
        a.evaluate("() => localStorage.removeItem('media-kieli')")
        browser.close()
    jf_ctl("/_test/ass", {"id": m1, "on": False})
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + ", ".join(FAILS))
        sys.exit(1)
    print("ASS-tekstitykset OK")


if __name__ == "__main__":
    main()
