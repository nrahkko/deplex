#!/usr/bin/env python3
"""Radiopaja-osio selaimessa (1.9, päätös 6.12.2026: P-RADIO6–9).

Ajetaan puhtaaseen tietokantaan Radiopaja-kirjaston kanssa (aja_testit.sh, TESTI_RADIO=1). Käy läpi:
  S1. Valikon Radiopaja vie Radiopaja-sivulle; Kappaleet-osio: toivelomake ja Radiopajan levyt; Musiikissa sama levy
  S2. Live-radio: ohjelmaopas (nyt soi, äsken soineet), Kuuntele → soitin alareunassa, musiikki pysäyttää radion
  S3. Kanavan lisäys: uusi palvelin odottaa, haku, omat lisäykset
  S4. Podcastit: lisäys (ylläpitäjä: heti), jaksot, toisto jatka-kohdasta, soitin kelauksineen
  S5. Ylläpito → Tehtävät → Radiopajan kanavat ja podcastit: hyväksyntä
  S6. Lapsiprofiili: ei Radiopajaa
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


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"), full_page=False)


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
    ctl(9970, "POST", "/_test/reset", {})
    ctl(9200, "POST", "/_test/lisaa", {"avain": "e2e-rp-album", "kentat": {"Name": "Radiolevy", "Type": "MusicAlbum", "Library": "Radiopaja",
                                                                           "AlbumArtist": "Radioyhtye", "ProductionYear": 2026}})
    ctl(9200, "POST", "/_test/lisaa", {"avain": "e2e-rp-kappale", "kentat": {
        "Name": "Radiokappale", "Type": "Audio", "MediaType": "Audio", "Library": "Radiopaja", "Artists": ["Radioyhtye"],
        "AlbumArtist": "Radioyhtye", "Album": "Radiolevy", "AlbumId": gid("e2e-rp-album"), "Container": "mp3", "Media": "mp3",
        "RunTimeTicks": 1800000000}})
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")  # Deplex J3: suoraan OIDC-kirjautumiseen
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        me = page.request.get(BASE + "/api/me").json()
        hdr = {"X-CSRF-Token": me["csrf"], "Origin": BASE}
        owner = me["ownerId"]
        libs = {l["name"]: l["id"] for l in page.request.get(BASE + "/api/libraries").json()["libraries"]}
        child = page.request.post(BASE + "/api/profiles", headers=hdr, data={
            "name": "Lapsi", "kind": "child", "maxRating": "7", "allowedLibraries": [libs["Musiikki"]], "avatarColor": "#4caf50"}).json()

        print("S1. Valikko ja Kappaleet")
        # 0.20.0: Radiopaja on Musiikki-ryhmän alavalikossa (musiikki, Radiopaja, live-radio, podcastit).
        page.locator("header nav button[data-nav=musiikki]").click()
        nav = page.locator("[data-alavalikko=musiikki] [data-alalinkki=radiopaja]")
        expect(nav).to_be_visible(timeout=10000)
        check("valikossa Radiopaja → /radiopaja", nav.get_attribute("href") == "/radiopaja", nav.get_attribute("href"))
        nav.click()
        expect(page.locator("[data-radiopaja=kappaleet]")).to_be_visible(timeout=10000)
        expect(page.locator("[data-song-wish]")).to_be_visible()
        expect(page.get_by_text("Radiolevy").first).to_be_visible(timeout=10000)
        check("kolme osiota", page.locator("[data-radiopaja-tab]").count() == 3, page.locator("[data-radiopaja-tab]").count())
        shot(page, "v190-radiopaja-kappaleet")
        page.goto(BASE + f"/kirjasto/{libs['Radiopaja']}")
        expect(page).to_have_url(BASE + "/radiopaja", timeout=10000)
        check("Radiopajan kirjastolinkki ohjautuu Radiopaja-sivulle", True)
        page.goto(BASE + f"/kirjasto/{libs['Musiikki']}")
        expect(page.get_by_text("Radiolevy").first).to_be_visible(timeout=10000)
        check("Musiikissa myös Radiopajan levy", True)

        print("S2. Live-radio")
        page.goto(BASE + "/radiopaja?osio=live")
        guide = page.locator("[data-radio-guide=ready]")
        expect(guide).to_be_visible(timeout=10000)
        expect(guide.locator("[data-radio-channel]")).to_have_count(2)
        c1 = guide.locator("[data-radio-channel='1']")
        check("nyt soi", c1.locator("[data-radio-now]").inner_text() == "Testiyhtye – Testikappale", c1.locator("[data-radio-now]").inner_text())
        c1.get_by_role("button", name="Äsken soineet (2)").click()
        expect(c1.locator("[data-radio-history] li")).to_have_count(2)
        shot(page, "v190-radiopaja-live")
        c1.locator("[data-radio-listen='1']").click()
        bar = page.locator("[data-radiobar=live]")
        expect(bar).to_be_visible(timeout=10000)
        check("soitin: kanava ja nyt soi", "Testi FM" in bar.inner_text() and "Testikappale" in bar.inner_text(), bar.inner_text())
        page.wait_for_timeout(800)
        check("Radiopajasta kuunneltiin", ctl(9970, "GET", "/_test/state")["kuuntelut"] >= 1, ctl(9970, "GET", "/_test/state")["kuuntelut"])
        shot(page, "v190-radiopaja-soitin-live")
        page.locator("header").get_by_role("link", name="Haku").click()
        expect(page).to_have_url(BASE + "/haku", timeout=10000)
        expect(page.locator("[data-radiobar=live]")).to_be_visible(timeout=10000)
        check("soitin säilyy sivulta toiselle", True)
        page.evaluate("window.dispatchEvent(new CustomEvent('media-soitto', { detail: 'music' }))")
        expect(page.locator("[data-radiobar]")).to_have_count(0, timeout=5000)
        check("musiikin aloitus pysäyttää radion", True)

        print("S3. Kanavan lisäys")
        page.goto(BASE + "/radiopaja?osio=live")
        add = page.locator("[data-radio-add-channel]")
        expect(add).to_be_visible(timeout=10000)
        add.locator("[data-radio-search]").fill("Testi")
        add.get_by_role("button", name="Hae").click()
        hits = add.locator("[data-radio-hits] li")
        expect(hits).to_have_count(2, timeout=10000)
        check("haussa uuden palvelimen merkintä", "vaatii hyväksynnän" in hits.nth(1).inner_text(), hits.nth(1).inner_text())
        # Ylläpitäjän pääprofiili lisää suoraan: kokeillaan aikuisen profiililla (uusi palvelin odottaa).
        adult = page.request.post(BASE + "/api/profiles", headers=hdr, data={"name": "Liisa", "kind": "adult", "avatarColor": "#2196f3"}).json()
        page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": adult["id"]})
        page.goto(BASE + "/radiopaja?osio=live")
        add = page.locator("[data-radio-add-channel]")
        expect(add).to_be_visible(timeout=10000)
        add.locator("[data-radio-url]").fill("https://uusi.example.org/live")
        add.locator("[data-radio-name]").fill("Uusi asema")
        add.locator("[data-radio-add]").click()
        expect(page.locator("[data-radio-add-state=odottaa]")).to_be_visible(timeout=10000)
        req = page.locator("[data-radio-requests=kanava] li")
        expect(req).to_have_count(1, timeout=10000)
        check("omat lisäykset: odottaa hyväksyntää", "Odottaa hyväksyntää" in req.first.inner_text(), req.first.inner_text())
        add.locator("[data-radio-url]").fill("http://radio.esimerkki.fi/kolmas.mp3")
        add.locator("[data-radio-add]").click()
        expect(page.locator("[data-radio-add-state=lisatty]")).to_be_visible(timeout=10000)
        expect(page.locator("[data-radio-guide] [data-radio-channel]")).to_have_count(3, timeout=10000)
        check("tunnettu palvelin: opas päivittyi", True)
        shot(page, "v190-radiopaja-lisays")

        print("S4. Podcastit (ylläpitäjä)")
        page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": owner, "pin": "2468"})
        page.goto(BASE + "/radiopaja?osio=podcastit")
        expect(page.locator("[data-podcasts=ready]")).to_be_visible(timeout=10000)
        page.locator("[data-podcast-url]").fill("https://pod.example.fi/feed.xml")
        page.locator("[data-podcast-add]").click()
        expect(page.locator("[data-podcast-add-state=lisatty]")).to_be_visible(timeout=10000)
        expect(page.locator("[data-podcast-open]")).to_have_count(1, timeout=10000)
        shot(page, "v190-radiopaja-podcastit")
        page.locator("[data-podcast-open]").first.click()
        eps = page.locator("[data-episode]")
        expect(eps).to_have_count(3, timeout=10000)
        check("lataamaton jakso: Ladataan", "Ladataan" in eps.nth(2).inner_text() and eps.nth(2).locator("button").is_disabled(), eps.nth(2).inner_text())
        e1 = eps.first.get_attribute("data-episode")
        page.request.put(BASE + f"/api/radio/jaksot/{e1}/kohta", headers=hdr, data={"position": 600, "duration": 1800})
        page.locator("[data-podcast-open]").count()
        page.goto(BASE + "/radiopaja?osio=podcastit")
        page.locator("[data-podcast-open]").first.click()
        expect(page.locator("[data-episode]").first).to_contain_text("Jatka 10:00", timeout=10000)
        check("jatka-kohta näkyy", True)
        shot(page, "v190-radiopaja-jaksot")
        page.locator(f"[data-episode-play='{e1}']").click()
        bar = page.locator("[data-radiobar=podcast]")
        expect(bar).to_be_visible(timeout=10000)
        check("soitin: jakso ja podcast", "Jakso 1" in bar.inner_text() and "Testipodcast 1" in bar.inner_text(), bar.inner_text())
        check("kelauspainikkeet", bar.get_by_role("button", name="Taaksepäin 15 s").count() == 1
              and bar.get_by_role("button", name="Eteenpäin 30 s").count() == 1, None)
        shot(page, "v190-radiopaja-soitin-podcast")
        bar.locator("[data-radio-close]").click()
        expect(page.locator("[data-radiobar]")).to_have_count(0)

        print("S5. Ylläpito")
        page.goto(BASE + "/yllapito?osio=tehtavat")
        sec = page.locator("section[data-radio-sources-admin]")
        expect(sec).to_be_visible(timeout=10000)
        expect(sec.locator("li[data-radio-source-row]")).to_have_count(1, timeout=10000)
        check("odottaa: 1 otsikossa", sec.locator("[data-radio-sources-waiting]").inner_text() == "1", None)
        row = sec.locator("li[data-radio-source-row]").first
        check("kortissa kanava, osoite ja lisääjä", "Uusi asema" in row.inner_text() and "https://uusi.example.org/live" in row.inner_text()
              and "Liisa (Aino Testi)" in row.inner_text(), row.inner_text())
        shot(page, "v190-radiopaja-yllapito")
        row.locator("[data-radio-source-approve]").click()
        expect(sec.locator("li[data-radio-source-row]")).to_have_count(0, timeout=10000)
        check("hyväksytty Radiopajaan", any(c["url"] == "https://uusi.example.org/live" for c in ctl(9970, "GET", "/_test/state")["channels"]), None)

        print("S6. Lapsiprofiili")
        page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": child["id"]})
        page.goto(BASE + "/")
        expect(page.locator("section.hero, main")).to_be_visible(timeout=10000)
        page.wait_for_timeout(500)
        check("lapsen valikossa ei Radiopajaa", page.locator("[data-nav-radiopaja]").count() == 0 and page.locator("header nav button[data-nav=musiikki]").count() == 0)
        page.goto(BASE + "/radiopaja")
        expect(page.get_by_text("Radiopaja on käytössä aikuisten profiileissa.")).to_be_visible(timeout=10000)
        check("suora osoite: ilmoitus, ei osioita", page.locator("[data-radiopaja-tab]").count() == 0)

        real = [e for e in errors if "401" not in e and "favicon" not in e and "403" not in e]
        check("ei konsolivirheitä", not real, real[:3])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Radiopaja-osio selaimessa: kaikki läpi.")


if __name__ == "__main__":
    main()
