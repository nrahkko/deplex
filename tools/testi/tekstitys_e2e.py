#!/usr/bin/env python3
"""Tekstitysten haku ja lisäys selaimessa (beta.39, 4.11.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  W1. kohdesivun Tiedot: "Hae tekstitys" -painike, ikkuna aukeaa (ei lisättyjä, kieli Suomi)
  W2. haku: tulokset luotettu ensin, lisäys, lisätty näkyy listassa, sama uudelleen = jo lisätty
  W3. oma tiedosto: lisäys, virheellinen tiedosto ilmoitetaan, poisto
  W4. ikkunan sulkeminen päivittää kohdesivun tekstityslistan (ei koko sivun latausta)
  W5. soitin: tekstitysvalikossa "Hae lisää…" (myös kohteella, jolla ei ole tekstityksiä), ikkuna aukeaa,
      lisäyksen jälkeen soitin hakee raitalistan uudelleen ja valikossa on uusi tekstitys
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import http.client
import json
import os
import sys

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []

SRT = "1\n00:00:01,000 --> 00:00:02,000\nOma tiedosto, äiti\n\n2\n00:00:03,000 --> 00:00:04,000\nToinen vihje\n\n".encode("utf-8")


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


FILE_SIZE = 200_000


def oshash(iid):
    """Testi-Jellyfinin tekoaineiston OpenSubtitles-tiiviste (sama kaava kuin mock_jellyfin.video_bytes)."""
    seed = int(iid[:4], 16)

    def vb(a, b):
        return bytes(((i * 131 + seed) & 0xFF) for i in range(a, b + 1))
    h = FILE_SIZE
    for buf in (vb(0, 65535), vb(FILE_SIZE - 65536, FILE_SIZE - 1)):
        for i in range(0, len(buf), 8):
            h = (h + int.from_bytes(buf[i:i + 8], "little")) & (2 ** 64 - 1)
    return "%016x" % h


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"))


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def ctl(port, method, path, body=None):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    c.request(method, path, body=json.dumps(body or {}).encode() if method == "POST" else None,
              headers={"Content-Type": "application/json"})
    r = c.getresponse()
    return json.loads(r.read() or b"null")


def main():
    errors = []
    bad = []
    m1, m2 = gid("m1"), gid("m2")
    ctl(9900, "POST", "/_test/set", {"reset": True})
    # beta.40: 1001 (luotettu 720p) täsmää tiedostoon; muut eivät.
    ctl(9900, "POST", "/_test/set", {"hash_map": {oshash(m1): [[1001, 800, True, False]]}})
    ctl(9200, "POST", "/_test/subtitles", {"reset": True})
    ctl(9200, "POST", "/_test/patch", {"id": m1, "fields": {"ProviderIds": {"Tmdb": "9001"},
                                                              "Path": "/media/elokuvat/Revontulten.yo.2024.720p.BluRay.x264-RYHMÄ.mkv"}})
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI")
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("response", lambda r: r.status >= 400 and bad.append((r.status, r.request.method, r.url.replace(BASE, ""))))
        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")  # J3: suoraan OIDC-kirjautumiseen (etusivu ohjaa asennukseen tai kirjautumissivulle)
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)

        print("W1. Kohdesivu ja ikkuna")
        page.goto(BASE + f"/kohde/{m1}")
        btn = page.locator("[data-testid=tekstitys-nappi]")
        expect(btn).to_be_visible(timeout=10000)
        check("painike 'Hae tekstitys'", btn.inner_text().strip() == "Hae tekstitys", btn.inner_text())
        # 0.26.0: tekstitykset näkyvät Katso-napin vieressä olevassa valikossa (Oletus, Ei tekstitystä + raidat).
        rows = page.locator('select[data-raitavalinta="teksti"] option:not([value=""]):not([value="-1"])')
        before = rows.count()
        shot(page, "beta39-kohdesivu")
        btn.click()
        dlg = page.locator("dialog[data-testid=tekstitys-ikkuna]")
        expect(dlg).to_be_visible()
        check("otsikko ja kohteen nimi", "Lisää tekstitys" in dlg.locator("h2").inner_text() and "Revontulten yö" in dlg.inner_text(), dlg.inner_text()[:200])
        expect(dlg.get_by_text("Ei lisättyjä tekstityksiä.")).to_be_visible(timeout=10000)
        check("hakukieli oletuksena Suomi", dlg.locator("[data-testid=tekstitys-kieli] option:checked").inner_text() == "Suomi",
              dlg.locator("[data-testid=tekstitys-kieli] option:checked").inner_text())
        check("kiintiörivi (4 ja 6)", "Voit lisätä tänään vielä 4 (palvelimella 6)." in dlg.inner_text(), dlg.inner_text()[-200:])

        print("W2. Haku ja lisäys")
        dlg.locator("[data-testid=tekstitys-hae]").click()
        res = dlg.locator("[data-testid=tekstitys-tulokset] li")
        expect(res).to_have_count(5, timeout=10000)
        first = res.first
        check("ensimmäisenä luotettu lähde", "Luotettu lähde" in first.inner_text() and "720p" in first.inner_text(), first.inner_text())
        check("latausmäärä näkyy", "800 latausta" in first.inner_text(), first.inner_text())
        check("beta.40: ensimmäisellä merkintä 'Täsmää tiedostoon', muilla ei", "Täsmää tiedostoon" in first.inner_text()
              and dlg.locator("[data-testid=tekstitys-tasmaa]").count() == 1, dlg.locator("[data-testid=tekstitys-tasmaa]").count())
        # beta.41: tiedoston nimi näkyy tulosten yläpuolella; julkaisunimistä korostetaan tiedoston nimessä olevat sanat.
        fname = dlg.locator("[data-testid=tekstitys-tiedostonimi]")
        check("beta.41: tiedoston nimi näkyy (vain nimi, ei kansiota)", "Revontulten.yo.2024.720p.BluRay.x264-RYHMÄ.mkv" in fname.inner_text()
              and "/media" not in dlg.inner_text(), fname.inner_text() if fname.count() else "ei elementtiä")
        marks = lambda li: [m.inner_text() for m in li.locator("mark").all()]
        check("beta.41: 720p.BluRay – kaikki viisi sanaa korostettu", marks(first) == ["Revontulten", "yo", "2024", "720p", "BluRay"], marks(first))
        second = res.nth(1)
        check("beta.41: 1080p.WEB – vain yhteiset sanat korostettu", "1080p" in second.inner_text() and marks(second) == ["Revontulten", "yo", "2024"], (second.inner_text(), marks(second)))
        check("beta.41: korostus ei muuta julkaisunimen tekstiä", "Revontulten.yo.2024.720p.BluRay" in first.locator(".release").inner_text(), first.locator(".release").inner_text())
        shot(page, "beta39-haku")
        first.locator("[data-testid=tekstitys-lisaa]").click()
        expect(dlg.locator("[data-testid=tekstitys-viesti]")).to_have_text("Tekstitys lisätty.", timeout=20000)
        added = dlg.locator("[data-testid=tekstitys-lisatyt] li")
        expect(added).to_have_count(1)
        check("lisätty näkyy listassa: kieli, julkaisu ja lisääjä", "Suomi" in added.first.inner_text() and "720p" in added.first.inner_text()
              and "Lisännyt" in added.first.inner_text(), added.first.inner_text())
        first.locator("[data-testid=tekstitys-lisaa]").click()
        expect(dlg.locator("[data-testid=tekstitys-viesti]")).to_have_text("Tämä tekstitys on jo lisätty.", timeout=10000)
        check("sama uudelleen: ei toista riviä", added.count() == 1, added.count())
        shot(page, "beta39-lisatty")

        print("W3. Oma tiedosto ja poisto")
        dlg.locator("[data-testid=tekstitys-tiedosto]").set_input_files({"name": "oma.srt", "mimeType": "text/plain", "buffer": SRT})
        dlg.locator("[data-testid=tekstitys-lataa]").click()
        expect(added).to_have_count(2, timeout=20000)
        check("oma tiedosto lisätty (viesti)", dlg.locator("[data-testid=tekstitys-viesti]").inner_text() == "Tekstitys lisätty.", dlg.locator("[data-testid=tekstitys-viesti]").inner_text())
        dlg.locator("[data-testid=tekstitys-tiedosto]").set_input_files({"name": "roska.srt", "mimeType": "text/plain", "buffer": b"ei ole tekstitys"})
        dlg.locator("[data-testid=tekstitys-lataa]").click()
        expect(dlg.locator("[data-testid=tekstitys-virhe]")).to_contain_text("Tiedosto ei kelvannut", timeout=10000)
        check("virheellinen tiedosto: ei uutta riviä", added.count() == 2, added.count())
        added.nth(1).get_by_role("button", name="Poista").click()
        expect(added).to_have_count(1, timeout=10000)
        check("poiston viesti", dlg.locator("[data-testid=tekstitys-viesti]").inner_text() == "Tekstitys poistettu.", dlg.locator("[data-testid=tekstitys-viesti]").inner_text())
        # Lisätään oma tiedosto uudelleen: sulkemisen jälkeen kohdesivulla pitää olla kaksi uutta tekstitystä.
        dlg.locator("[data-testid=tekstitys-tiedosto]").set_input_files({"name": "oma.srt", "mimeType": "text/plain", "buffer": SRT.replace(b"Toinen", b"Kolmas")})
        dlg.locator("[data-testid=tekstitys-lataa]").click()
        expect(added).to_have_count(2, timeout=20000)

        print("W4. Sulkeminen päivittää kohdesivun")
        page.keyboard.press("Escape")
        expect(dlg).to_be_hidden()
        expect(rows).to_have_count(before + 2, timeout=10000)
        check("tekstitysvalikossa kaksi uutta", rows.count() == before + 2, (before, rows.count()))
        shot(page, "beta39-paivittynyt")

        print("W5. Soitin")
        page.goto(BASE + f"/katso/{m1}")
        page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentTime > 1.2 && !v.paused; }", timeout=20000)
        page.mouse.move(700, 450)
        subs = page.locator("button[data-menu=subs]")
        expect(subs).to_be_visible()
        subs.click()
        items0 = page.locator(".menu [role=menuitemradio]").count()
        more = page.locator("[data-testid=tekstitys-valikko]")
        expect(more).to_be_visible()
        check("valikossa 'Hae lisää…'", "Hae lisää" in more.inner_text(), more.inner_text())
        more.click()
        dlg = page.locator("dialog[data-testid=tekstitys-ikkuna]")
        expect(dlg).to_be_visible()
        expect(dlg.locator("[data-testid=tekstitys-lisatyt] li")).to_have_count(2, timeout=10000)
        check("soittimen ikkunassa samat lisätyt", dlg.locator("[data-testid=tekstitys-lisatyt] li").count() == 2)
        check("toisto pysäytetty ikkunan ajaksi", page.evaluate("document.querySelector('video').paused") is True)
        dlg.locator("[data-testid=tekstitys-tiedosto]").set_input_files({"name": "oma.srt", "mimeType": "text/plain", "buffer": SRT.replace(b"Toinen", "Neljäs".encode("utf-8"))})
        dlg.locator("[data-testid=tekstitys-lataa]").click()
        expect(dlg.locator("[data-testid=tekstitys-lisatyt] li")).to_have_count(3, timeout=20000)
        shot(page, "beta39-soitin-ikkuna")
        page.keyboard.press("Escape")
        expect(dlg).to_be_hidden()
        check("Escape sulki vain ikkunan: soitin ei poistunut", "/katso/" in page.url and page.locator("video").count() == 1, page.url)
        page.wait_for_function("() => { const v = document.querySelector('video'); return v && !v.paused && v.currentTime > 0.5; }", timeout=20000)
        page.mouse.move(700, 450)
        page.locator("button[data-menu=subs]").click()
        items1 = page.locator(".menu [role=menuitemradio]").count()
        check("soitin haki raitalistan uudelleen: valikossa yksi tekstitys lisää", items1 == items0 + 1, (items0, items1))
        checked = page.locator(".menu [role=menuitemradio][aria-checked=true]").inner_text()
        check("uusi tekstitys valittu heti", "suomi" in checked.lower() or "fin" in checked.lower(), checked)
        shot(page, "beta39-soitin-valikko")

        print("W6. Kohde ilman omia tekstityksiä: soittimen tekstityspainike silti näkyvissä")
        page.goto(BASE + f"/katso/{m2}")
        page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentTime > 1.0; }", timeout=20000)
        page.mouse.move(700, 450)
        expect(page.locator("button[data-menu=subs]")).to_be_visible(timeout=10000)
        check("tekstityspainike näkyy, vaikka tiedostossa ei ole tekstityksiä", page.locator("button[data-menu=subs]").count() == 1)

        # Odotetut: istuntotarkistus ennen kirjautumista (401) ja tahallisesti virheellinen tiedosto (400).
        odottamattomat = [b for b in bad if not (b[0] == 401 and b[2] == "/api/me") and not (b[0] == 400 and "/tekstitykset/tiedosto" in b[2])]
        js_virheet = [e for e in errors if not e.startswith("Failed to load resource")]
        check("selaimen konsolissa ei odottamattomia virheitä", not odottamattomat and not js_virheet, (js_virheet[:5], odottamattomat))
        browser.close()
    if FAILS:
        print(f"\n{len(FAILS)} virhettä:")
        for f in FAILS:
            print("  -", f)
        sys.exit(1)
    print("\nKaikki kunnossa.")


if __name__ == "__main__":
    main()
