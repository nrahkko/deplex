#!/usr/bin/env python3
"""Trailerit ja toiveet selaimessa (beta.18, 31.10.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  W1. kohdesivun Traileri-painike: upotus ladataan vasta avattaessa (youtube-nocookie, autoplay,
      referrer-käytäntö), Escape sulkee ja poistaa upotuksen; ilman traileria ei painiketta
  W2. hakusivun "Toivo katsottavaa": kortit julisteineen, tilat (osittain, jo toivottu, kirjastossa →
      linkki), Toivo-painike lähettää toiveen ja näyttää tuloksen
  W3. lapsiprofiili: ei traileripainiketta, kirjastossa olevat eivät näy toiveissa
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
    m1, m2, m4 = gid("m1"), gid("m2"), gid("m4")
    ctl(9400, "POST", "/_test/reset", {"library_item": m1})
    ctl(9200, "POST", "/_test/patch", {"id": m4, "fields": {"ProviderIds": {"Tmdb": "4242"}}})
    ctl(9200, "POST", "/_test/patch", {"id": m1, "fields": {"RemoteTrailers": [{"Url": "https://www.youtube.com/watch?v=n9xhJrPXop4"}]}})
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        yt = []

        def fake_youtube(route):
            yt.append(route.request)
            route.fulfill(status=200, content_type="text/html", body="<html><body style='background:#111;color:#eee'>traileri</body></html>")

        ctx.route("https://www.youtube-nocookie.com/**", fake_youtube)
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")  # J3: suoraan OIDC-kirjautumiseen (etusivu ohjaa asennukseen tai kirjautumissivulle)
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)

        print("W1. Traileri")
        page.goto(BASE + f"/kohde/{m4}")
        btn = page.locator("button[data-trailer]")
        expect(btn).to_be_visible(timeout=10000)
        check("painike 'Traileri'", "Traileri" in btn.inner_text(), btn.inner_text())
        check("upotusta ei ladata ennen avaamista", page.locator("iframe").count() == 0 and not yt, (page.locator("iframe").count(), len(yt)))
        btn.click()
        dlg = page.locator("dialog[data-trailer-dialog]")
        expect(dlg).to_be_visible()
        frame = page.locator("iframe[data-trailer-frame]")
        expect(frame).to_have_count(1)
        src = frame.get_attribute("src") or ""
        check("upotus: youtube-nocookie, Seerrin traileri, autoplay",
              src.startswith("https://www.youtube-nocookie.com/embed/bbbbbbbbbbb?") and "autoplay=1" in src and "rel=0" in src, src)
        check("upotuksen referrer-käytäntö (YouTube vaatii lähettäjän)",
              frame.get_attribute("referrerpolicy") == "strict-origin-when-cross-origin", frame.get_attribute("referrerpolicy"))
        page.wait_for_timeout(600)
        check("upotus haettiin (ja vain YouTuben evästeettömästä osoitteesta)", len(yt) >= 1, len(yt))
        check("otsikossa elokuvan nimi", "Luokittelematon dokumentti" in dlg.locator("h2").inner_text(), dlg.locator("h2").inner_text())
        shot(page, "beta18-traileri")
        page.keyboard.press("Escape")
        expect(dlg).to_be_hidden()
        expect(page.locator("iframe")).to_have_count(0, timeout=3000)
        check("sulkeminen poistaa upotuksen (toisto loppuu)", page.locator("iframe").count() == 0, page.locator("iframe").count())
        btn.click()
        expect(page.locator("iframe[data-trailer-frame]")).to_have_count(1)
        page.locator("dialog[data-trailer-dialog] button[aria-label='Sulje traileri']").click()
        expect(dlg).to_be_hidden()
        expect(page.locator("iframe")).to_have_count(0, timeout=3000)
        check("Sulje-painike sulkee", page.locator("iframe").count() == 0)
        page.goto(BASE + f"/kohde/{m2}")
        expect(page.locator("button[data-favorite]")).to_be_visible(timeout=10000)
        page.wait_for_load_state("networkidle")
        check("ilman traileria ei painiketta", page.locator("button[data-trailer]").count() == 0)

        print("W2. Toiveet hakusivulla")
        page.goto(BASE + "/haku?q=Pohjoinen")
        sec = page.locator("section[data-wishes]")
        expect(sec).to_be_visible(timeout=10000)
        expect(sec.locator("li[data-wish]")).to_have_count(4, timeout=10000)
        check("otsikko 'Toivo katsottavaa'", "Toivo katsottavaa" in sec.locator("h2").inner_text(), sec.locator("h2").inner_text())
        c1001 = sec.locator("li[data-wish='movie:1001']")
        check("kortissa nimi, tyyppi, vuosi ja alkuperäinen nimi",
              "Toivottu elokuva" in c1001.inner_text() and "Elokuva · 2023 · Wished Film" in c1001.inner_text(), c1001.inner_text())
        page.wait_for_function("() => { const i = document.querySelector(\"li[data-wish='movie:1001'] img\"); return i && i.complete && i.naturalWidth > 0; }", timeout=10000)
        check("juliste latautui ytimen kautta", c1001.locator("img").get_attribute("src") == "/api/toiveet/kuva/w342/abcDEF123.jpg")
        c2002 = sec.locator("li[data-wish='series:2002']")
        check("osittain kirjastossa oleva sarja: merkintä ja Toivo-painike",
              "Osa jaksoista kirjastossa" in c2002.inner_text() and c2002.locator("[data-wish-button]").count() == 1, c2002.inner_text())
        c1003 = sec.locator("li[data-wish='movie:1003']")
        check("jo toivottu: ei painiketta", "Jo toivottu" in c1003.inner_text() and c1003.locator("[data-wish-button]").count() == 0, c1003.inner_text())
        c1004 = sec.locator("li[data-wish='movie:1004']")
        link = c1004.locator(f"a[href='/kohde/{m1}']")
        check("kirjastossa oleva: linkki kohteeseen", link.count() == 1 and "Kirjastossa" in link.inner_text(), c1004.inner_text())
        shot(page, "beta18-toiveet")
        c1001.locator("[data-wish-button]").click()
        expect(c1001.locator("[data-wish-state]")).to_have_text("Toivottu – lataus alkaa", timeout=10000)
        check("toivon jälkeen painike pois", c1001.locator("[data-wish-button]").count() == 0)
        reqs = ctl(9400, "GET", "/_test/state")["requests"]
        check("Seerr sai toiveen pääprofiilin käyttäjältä", reqs and reqs[-1]["user"] == "1" and reqs[-1]["body"]["mediaId"] == 1001, reqs[-1:])
        c2002.locator("[data-wish-button]").click()
        expect(c2002.locator("[data-wish-state]")).to_have_text("Toivottu – lataus alkaa", timeout=10000)
        check("sarjasta kaikki kaudet", ctl(9400, "GET", "/_test/state")["requests"][-1]["body"].get("seasons") == "all")
        shot(page, "beta18-toive-lahetetty")

        print("W3. Lapsiprofiili")
        me = page.request.get(BASE + "/api/me").json()
        hdr = {"X-CSRF-Token": me["csrf"], "Origin": BASE}
        libs = {l["name"]: l["id"] for l in page.request.get(BASE + "/api/libraries").json()["libraries"]}
        child = page.request.post(BASE + "/api/profiles", headers=hdr, data={
            "name": "Lapsi", "kind": "child", "maxRating": "7", "allowedLibraries": [libs["Elokuvat"]], "avatarColor": "#4caf50"}).json()
        r = page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": child["id"]})
        check("lapsiprofiili valittu", r.status == 200, r.status)
        page.goto(BASE + f"/kohde/{m1}")
        expect(page.locator("button[data-favorite]")).to_be_visible(timeout=10000)
        page.wait_for_load_state("networkidle")
        check("lapselle ei traileripainiketta (vaikka elokuvalla on traileri)", page.locator("button[data-trailer]").count() == 0)
        page.goto(BASE + "/haku?q=Pohjoinen")
        sec = page.locator("section[data-wishes]")
        expect(sec.locator("li[data-wish]")).to_have_count(3, timeout=10000)
        check("lapselle ei kirjastossa olevaa", sec.locator("li[data-wish='movie:1004']").count() == 0)

        # 401 = kirjautumista edeltävä /api/me (kuten muissa selaintesteissä).
        real = [e for e in errors if "401" not in e and "favicon" not in e]
        check("ei konsolivirheitä", not real, real[:3])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Trailerit ja toiveet selaimessa: kaikki läpi.")


if __name__ == "__main__":
    main()
