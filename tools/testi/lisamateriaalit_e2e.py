#!/usr/bin/env python3
"""Lisämateriaalit ja kohtaukset selaimessa (1.5, päätös 3.12.2026, suunnitelma 4.5, P3 = B).

  S1. Elokuvan sivu: Lisämateriaalit-rivi (kirjasto ensin, YouTube perässä), YouTube-merkintä, pikkukuvat ytimen
      kautta: sivun avaus ei tee yhtään pyyntöä YouTubeen
  S2. YouTube-video: ikkuna videon nimellä, youtube-nocookie-upotus vasta avattaessa, huomautus YouTubesta; sulku
      poistaa upotuksen
  S3. Kirjaston lisämateriaali avautuu Median soittimeen
  S4. Kohtaukset soittimessa: nappi, luvut nimineen ja rooleineen, kuva esikatselukuvista, nykyinen merkitty,
      valinta kelaa ja sulkee valikon; Esc sulkee
  S5. Automaattiset kohtaukset (viiden minuutin välein) ja ilman lukuja ja kuvia ei nappia
  S6. Lapsiprofiili: kirjasto kyllä, YouTube ei
  S7. Puhelin: rivi ja kohtausvalikko mahtuvat ruutuun; ei konsolivirheitä
Ajetaan puhtaaseen tietokantaan. Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

TICKS = 10_000_000
INFO = {"Width": 160, "Height": 90, "TileWidth": 5, "TileHeight": 2, "ThumbnailCount": 20, "Interval": 1000, "Bandwidth": 9000}


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def lisaa(avain, **kentat):
    jf_ctl("/_test/lisaa", {"avain": avain, "kentat": kentat})
    return gid(avain)


def elokuva(avain, nimi, sekunnit, **muut):
    return lisaa(avain, Name=nimi, Type="Movie", Library="Elokuvat", ProductionYear=2021, OfficialRating="K-7",
                 RunTimeTicks=sekunnit * TICKS, Container="webm", Media="webm", DateCreated="2026-12-01T10:00:00Z", **muut)


def extra(avain, nimi, omistaja, laji):
    return lisaa(avain, Name=nimi, Type="Video", Library="Elokuvat", OwnerId=omistaja, ExtraType=laji, OfficialRating="K-7",
                 RunTimeTicks=20 * TICKS, Container="webm", Media="webm", DateCreated="2026-12-01T10:00:00Z")


def api(page, method, path, body=None):
    return page.evaluate(
        """async ([method, path, body]) => {
            const me = await (await fetch('/api/me')).json();
            const r = await fetch(path, { method, headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': me.csrf },
                                          body: body === null ? undefined : JSON.stringify(body) });
            return { status: r.status, json: await r.json().catch(() => null) };
        }""",
        [method, path, body],
    )


def avaa_soitin(page, iid):
    page.goto(BASE + f"/katso/{iid}?alusta=1")
    expect(page.locator("input.seek")).to_be_enabled(timeout=15000)
    page.wait_for_function("() => { const v = document.querySelector('.player > video'); return v && v.readyState >= 1; }", timeout=15000)


def main():
    kuvat = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
    e1 = elokuva("se-e1", "Lisämateriaalien elokuva", 20, ProviderIds={"Tmdb": "4242"})
    x1 = extra("se-x1", "Kuvauksissa", e1, "BehindTheScenes")
    x2 = extra("se-x2", "Poistettu kohtaus", e1, "DeletedScene")
    jf_ctl("/_test/luvut", {"id": e1, "luvut": [[0, "Intro"], [5, "Kappale 2"], [10, "Off to the Hamptons"], [15, "End Credits"]]})
    jf_ctl("/_test/trickplay", {"id": e1, "info": INFO, "leveys": "160"})
    e2 = elokuva("se-e2", "Automaattiset kohtaukset", 20 * 60)
    jf_ctl("/_test/trickplay", {"id": e2, "info": INFO, "leveys": "160"})
    e3 = elokuva("se-e3", "Ei kohtauksia", 20)

    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, a, errors = kirjaudu(browser, "testi-sub-lisat-e2e", "Lisät Selain", ["role-admin"])
        yt = []

        def fake_youtube(route):
            yt.append(route.request.url)
            route.fulfill(status=200, content_type="text/html", body="<html><body style='background:#111;color:#eee'>video</body></html>")

        ctx.route("https://www.youtube-nocookie.com/**", fake_youtube)
        ulkoiset = []
        a.on("request", lambda r: ("youtube" in r.url or "ytimg" in r.url) and ulkoiset.append(r.url))

        print("S1. Elokuvan sivu")
        a.goto(BASE + f"/kohde/{e1}")
        rivi = a.locator("[data-lisamateriaalit]")
        expect(rivi).to_be_visible(timeout=10000)
        kirjasto = rivi.locator("[data-lisa-kirjasto]")
        youtube = rivi.locator("[data-lisa-youtube]")
        check("kirjasto ensin, YouTube perässä", kirjasto.count() == 2 and youtube.count() == 4
              and rivi.locator("[data-lisa-kirjasto], [data-lisa-youtube]").first.get_attribute("data-lisa-kirjasto") is not None,
              (kirjasto.count(), youtube.count()))
        check("otsikko ja lajit", "Lisämateriaalit" in rivi.inner_text() and "Kulissien takaa" in rivi.inner_text()
              and "Poistettu kohtaus" in rivi.inner_text() and "Featurette" in rivi.inner_text(), rivi.inner_text()[:300])
        check("YouTube-merkintä korteissa", youtube.first.locator(".yt").inner_text() == "YouTube")
        a.wait_for_timeout(500)
        kuva = youtube.first.locator("img").get_attribute("src")
        check("pikkukuva ytimen kautta", kuva == "/api/lisamateriaalit/kuva/eeeeeeeeeee", kuva)
        check("ei pyyntöjä YouTubeen sivua avattaessa", not ulkoiset and not yt, ulkoiset + yt)
        rivi.scroll_into_view_if_needed()
        shot(a, "v150_lisamateriaalit")

        print("S2. YouTube-video")
        youtube.nth(1).click()
        dlg = a.locator("dialog[data-trailer-dialog][open]")
        expect(dlg).to_be_visible(timeout=5000)
        check("ikkuna videon nimellä", dlg.locator("h2").inner_text() == "Revontulten tekeminen", dlg.locator("h2").inner_text())
        src = dlg.locator("iframe").get_attribute("src") or ""
        check("upotus youtube-nocookie avattaessa", src.startswith("https://www.youtube-nocookie.com/embed/ddddddddddd?") and len(yt) == 1, (src, yt))
        check("huomautus YouTubesta", dlg.locator("[data-youtube-huomio]").inner_text() == "Video toistetaan YouTubesta.")
        shot(a, "v150_youtube_ikkuna")
        a.keyboard.press("Escape")
        expect(a.locator("dialog[data-trailer-dialog][open]")).to_have_count(0)
        check("sulku poistaa upotuksen", a.locator("iframe[data-trailer-frame]").count() == 0)

        print("S3. Kirjaston lisämateriaali")
        kirjasto.first.click()
        a.wait_for_url(f"**/katso/{x1}*", timeout=10000)
        expect(a.locator("input.seek")).to_be_enabled(timeout=15000)
        check("soitin avautui lisämateriaalille", "Kuvauksissa" in a.locator(".player").inner_text(), a.locator(".player").inner_text()[:200])

        print("S4. Kohtaukset")
        avaa_soitin(a, e1)
        nappi = a.locator("[data-menu='kohtaukset']")
        expect(nappi).to_be_visible(timeout=5000)
        nappi.click()
        valikko = a.locator("[data-valikko='kohtaukset']")
        expect(valikko).to_be_visible()
        rivit = valikko.locator("button.kohtaus")
        nimet = rivit.locator(".kohtaus-nimi").all_inner_texts()
        check("luvut nimineen ja rooleineen", nimet == ["Alkutunnus", "Kohtaus 2", "Off to the Hamptons", "Lopputekstit"], nimet)
        check("ajat", rivit.locator(".kohtaus-aika").all_inner_texts() == ["0:00", "0:05", "0:10", "0:15"])
        tausta = rivit.nth(2).locator(".kuva").evaluate("e => [e.style.backgroundImage, e.style.backgroundPosition]")
        check("kuva esikatselukuvista (12 s: arkki 1, ruutu 2)", f"/trickplay/160/1.jpg?lahde={e1}" in tausta[0] and tausta[1] == "-320px 0px", tausta)
        check("nykyinen kohtaus merkitty", rivit.nth(0).get_attribute("aria-checked") == "true")
        shot(a, "v150_kohtaukset")
        rivit.nth(2).click()
        expect(valikko).to_have_count(0)
        aika = a.evaluate("document.querySelector('.player > video').currentTime")
        check("valinta kelasi kohtaukseen", 9.5 <= aika <= 12.5, aika)
        a.wait_for_timeout(300)
        nappi.click()
        expect(valikko).to_be_visible()
        check("nykyinen päivittyi", a.locator("[data-valikko='kohtaukset'] button.kohtaus").nth(2).get_attribute("aria-checked") == "true")
        a.keyboard.press("Escape")
        expect(a.locator("[data-valikko='kohtaukset']")).to_have_count(0)
        # 0.41.0: luvut aikajanalla ja edellinen/seuraava luku -napit.
        check("lukumerkit aikajanalla (3, ei alkua)", a.locator("[data-luvut] span").count() == 3, a.locator("[data-luvut] span").count())
        a.locator(".player").hover()
        a.locator("[data-seuraava-luku]").click()
        a.wait_for_timeout(300)
        aika = a.evaluate("document.querySelector('.player > video').currentTime")
        check("seuraava luku", 14.5 <= aika <= 16.5, aika)
        a.evaluate("document.querySelector('.player > video').currentTime = 16.5")
        a.wait_for_timeout(300)
        a.locator(".player").hover()
        a.locator("[data-edellinen-luku]").click()
        a.wait_for_timeout(300)
        aika = a.evaluate("document.querySelector('.player > video').currentTime")
        check("edellinen luku: yli 3 s sisällä → luvun alkuun", 14.5 <= aika <= 15.8, aika)
        a.locator(".player").hover()
        a.locator("[data-edellinen-luku]").click()
        a.wait_for_timeout(300)
        aika = a.evaluate("document.querySelector('.player > video').currentTime")
        check("edellinen luku: heti alussa → edelliseen", 9.5 <= aika <= 11, aika)

        print("S5. Automaattiset ja ei kohtauksia")
        avaa_soitin(a, e2)
        a.locator("[data-menu='kohtaukset']").click()
        valikko = a.locator("[data-valikko='kohtaukset']")
        expect(valikko).to_be_visible()
        check("viiden minuutin välein", valikko.locator(".menu-note").inner_text() == "Viiden minuutin välein"
              and valikko.locator(".kohtaus-nimi").all_inner_texts() == ["Kohtaus 1", "Kohtaus 2", "Kohtaus 3", "Kohtaus 4"]
              and valikko.locator(".kohtaus-aika").all_inner_texts() == ["0:00", "5:00", "10:00", "15:00"],
              valikko.inner_text())
        a.keyboard.press("Escape")
        avaa_soitin(a, e3)
        a.wait_for_timeout(800)
        check("ilman lukuja ja kuvia ei nappia", a.locator("[data-menu='kohtaukset']").count() == 0)

        print("S6. Lapsiprofiili")
        kirjastot = {l["name"]: l["id"] for l in api(a, "GET", "/api/libraries")["json"]["libraries"]}
        r = api(a, "POST", "/api/profiles", {"name": "Pikku", "kind": "child", "maxRating": "12", "avatarColor": "#4caf50",
                                              "allowedLibraries": [kirjastot["Elokuvat"]]})
        r = api(a, "POST", "/api/session/profile", {"profileId": r["json"]["id"]})
        a.goto(BASE + f"/kohde/{e1}")
        expect(a.locator("[data-lisamateriaalit]")).to_be_visible(timeout=10000)
        check("lapsi: kirjasto kyllä, YouTube ei", a.locator("[data-lisa-kirjasto]").count() == 2 and a.locator("[data-lisa-youtube]").count() == 0)
        api(a, "POST", "/api/session/profile", {"profileId": api(a, "GET", "/api/me")["json"]["ownerId"]})

        print("S7. Puhelin")
        a.set_viewport_size({"width": 390, "height": 844})
        a.goto(BASE + f"/kohde/{e1}")
        expect(a.locator("[data-lisamateriaalit]")).to_be_visible(timeout=10000)
        a.locator("[data-lisamateriaalit]").scroll_into_view_if_needed()
        check("rivi ei leveennä sivua", a.evaluate("document.documentElement.scrollWidth") <= 390)
        a.screenshot(path=os.path.join(kuvat, "v150_puhelin_lisat.png"))
        avaa_soitin(a, e1)
        a.locator(".player").click(position={"x": 200, "y": 200})
        a.locator("[data-menu='kohtaukset']").click()
        expect(a.locator("[data-valikko='kohtaukset']")).to_be_visible()
        b = a.locator("[data-valikko='kohtaukset']").bounding_box()
        check("kohtausvalikko ruudun sisällä", b and b["x"] >= 0 and b["x"] + b["width"] <= 390 and b["y"] >= 0, b)
        a.screenshot(path=os.path.join(kuvat, "v150_puhelin_kohtaukset.png"))

        virheet = [e for e in errors if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Lisämateriaalit ja kohtaukset selaimessa OK")


if __name__ == "__main__":
    main()
