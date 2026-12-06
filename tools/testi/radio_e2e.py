#!/usr/bin/env python3
"""Kappaletoiveet selaimessa (1.8, päätös 5.12.2026: P-RADIO1–5).

Ajetaan puhtaaseen tietokantaan Radiopaja-kirjaston kanssa (aja_testit.sh, TESTI_RADIO=1). Käy läpi:
  K1. Haku: hakusana "Esittäjä - Kappale" täyttää lomakkeen, Toivo lähettää, Omat kappaletoiveet näyttää vaiheen
  K2. Lapsiprofiili: ei lomaketta
  K3. Ylläpito → Tehtävät → Kappaletoiveet: odottavien määrä, ei nettihakua (Deplex), Hylkää syyllä
  K4. Kirjastoon tulo: etusivun ilmoitus ja Kuuntele-linkki albumiin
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
    with sync_playwright() as p:
        browser = p.chromium.launch()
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
            "name": "Lapsi", "kind": "child", "maxRating": "7", "allowedLibraries": [libs["Musiikki"]],
            "avatarColor": "#4caf50"}).json()
        adult = page.request.post(BASE + "/api/profiles", headers=hdr, data={
            "name": "Liisa", "kind": "adult", "avatarColor": "#2196f3"}).json()

        print("K1. Hakusivun lomake (aikuisen profiili)")
        r = page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": adult["id"]})
        check("aikuisen profiili", r.status == 200, r.status)
        page.goto(BASE + "/haku?q=Foster%20the%20People%20-%20Don%27t%20Stop")
        form = page.locator("section[data-song-wish]")
        expect(form).to_be_visible(timeout=10000)
        expect(page.locator("[data-song-artist]")).to_have_value("Foster the People", timeout=10000)
        check("hakusana täytti esittäjän ja kappaleen", page.locator("[data-song-artist]").input_value() == "Foster the People"
              and page.locator("[data-song-title]").input_value() == "Don't Stop",
              (page.locator("[data-song-artist]").input_value(), page.locator("[data-song-title]").input_value()))
        shot(page, "v180-kappaletoive-lomake")
        page.locator("[data-song-send]").click()
        expect(page.locator("[data-song-state=sent]")).to_be_visible(timeout=10000)
        check("ilmoitus: odottaa radiosta", "odottaa radiosta" in page.locator("[data-song-state]").inner_text(), page.locator("[data-song-state]").inner_text())
        rw = ctl(9970, "GET", "/_test/state")["wishes"]
        check("Radiopajaan ilman lupaa (ei ylläpitäjän pääprofiili)", len(rw) == 1 and rw[0]["allow_download"] == 0, rw)
        page.locator("[data-song-artist]").fill("Elton John")
        page.locator("[data-song-title]").fill("Your Song")
        page.locator("[data-song-send]").click()
        expect(page.locator("[data-song-state=sent]")).to_be_visible(timeout=10000)
        page.goto(BASE + "/haku")
        own = page.locator("section[data-own-songs]")
        expect(own.locator("li")).to_have_count(2, timeout=10000)
        expect(own).to_be_visible(timeout=10000)
        texts = own.locator("li").all_inner_texts()
        check("omat kappaletoiveet: 2, vaihe näkyy", len(texts) == 2 and texts[0].startswith("Elton John – Your Song")
              and "Odottaa radiosta" in texts[0] and texts[1].startswith("Foster the People – Don't Stop"), texts)
        rw = ctl(9970, "GET", "/_test/state")["wishes"]
        check("toinen toive Radiopajaan oikein (ei hakusanan jäänteitä)", [(w["artist"], w["title"]) for w in rw]
              == [("Foster the People", "Don't Stop"), ("Elton John", "Your Song")], rw)
        shot(page, "v180-omat-kappaletoiveet")

        print("K2. Lapsiprofiili")
        page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": child["id"]})
        page.goto(BASE + "/haku")
        expect(page.locator("input[type=search]")).to_be_visible(timeout=10000)
        page.wait_for_timeout(600)
        check("lapsella ei kappaletoivelomaketta", page.locator("section[data-song-wish]").count() == 0)

        print("K3. Ylläpito")
        r = page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": owner, "pin": "2468"})
        check("takaisin pääprofiiliin", r.status == 200, r.status)
        page.goto(BASE + "/yllapito?osio=tehtavat")
        sec = page.locator("section[data-songs-admin]")
        expect(sec).to_be_visible(timeout=10000)
        expect(sec.locator("li[data-song-row]")).to_have_count(2, timeout=10000)
        check("odottaa radiosta: 2 otsikossa", sec.locator("[data-songs-waiting]").inner_text() == "2", sec.locator("[data-songs-waiting]").inner_text())
        row = sec.locator("li[data-song-row]").filter(has_text="Don't Stop")
        check("kortissa kappale ja toivoja, ei lupatietoa", "Liisa (Aino Testi)" in row.inner_text() and "vain radio" not in row.inner_text()
              and "nettihaku" not in row.inner_text(), row.inner_text())
        # Deplex: ei nettihakua, joten Salli nettihaku -painiketta eikä Odottaa lupaa -suodatinta ole.
        check("ei nettihaun lupapainiketta", sec.locator("[data-song-allow]").count() == 0)
        shot(page, "v180-kappaletoiveet-yllapito")
        row = sec.locator("li[data-song-row]").filter(has_text="Your Song")
        row.locator("[data-song-decline]").click()
        row.get_by_role("button", name="Löytyy jo musiikkikirjastosta").click()
        row.locator("[data-song-decline-confirm]").click()
        expect(sec.locator("li[data-song-row]")).to_have_count(1, timeout=10000)
        check("hylätty poistettu Radiopajasta", all(w["title"] != "Your Song" for w in ctl(9970, "GET", "/_test/state")["wishes"]))

        print("K4. Kirjastoon tulo")
        ctl(9200, "POST", "/_test/lisaa", {"avain": "e2e-ft", "kentat": {
            "Name": "Don't Stop", "Type": "Audio", "MediaType": "Audio", "Library": "Radiopaja", "Artists": ["Foster the People"],
            "AlbumArtist": "Foster the People", "Album": "Torches", "AlbumId": gid("rp-e2e-album"), "Container": "m4a", "Media": "aac",
            "RunTimeTicks": 1750000000}})
        allowed = next(w for w in ctl(9970, "GET", "/_test/state")["wishes"] if w["title"] == "Don't Stop")
        ctl(9970, "POST", "/_test/aseta", {"id": allowed["id"], "state": "done"})
        page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": adult["id"]})
        card = page.locator("[data-wish-notice=kirjastossa]")
        for _ in range(20):
            page.goto(BASE + "/")
            if card.count():
                break
            page.wait_for_timeout(800)
        expect(card).to_be_visible(timeout=10000)
        link = card.get_by_role("link", name="Kuuntele")
        check("ilmoitus ja Kuuntele-linkki albumiin", "”Foster the People – Don't Stop” on nyt kirjastossa." in card.inner_text()
              and (link.get_attribute("href") or "").replace("-", "") == f"/albumi/{gid('rp-e2e-album')}",
              (card.inner_text(), link.get_attribute("href")))
        shot(page, "v180-ilmoitus-kappale")

        real = [e for e in errors if "401" not in e and "favicon" not in e]
        check("ei konsolivirheitä", not real, real[:3])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kappaletoiveet selaimessa: kaikki läpi.")


if __name__ == "__main__":
    main()
