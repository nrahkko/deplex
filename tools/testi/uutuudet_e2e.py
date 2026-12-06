#!/usr/bin/env python3
"""Uutuudet selaimessa (1.3).

  E1. Etusivu: Uutta sinulle -rivi (uusi elokuva, seuratun sarjan uudet jaksot) merkintöineen
  E2. Asetukset → Ilmoitukset: valinnat tallentuvat, hiljainen aika, puhelimen poisto
  E3. Etusivun muokkaus: Uutta sinulle -rivi listalla
  E4. Puhelin: osio mahtuu; ei konsolivirheitä
Ajetaan nopealla havainnoinnilla (aja_v130_osajoukko.sh): DEPLEX_UUTUUS_ALKU_S=1 DEPLEX_UUTUUS_KIERROS_S=1
DEPLEX_UUTUUS_ASETTUMINEN_S=0.
"""
import hashlib
import os
import sys
import time

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl  # noqa: E402
from etatoisto_testi import HOME_PHONE, login_owner, psql, tv  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

UA_MOB = "MediaMobiili/0.1.0-alpha.9 (Android 14; testi)"


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def mob(method, path, token, body=None):
    return tv(method, path, body, token=token, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})


def odota(ehto, timeout=15):
    end = time.time() + timeout
    while time.time() < end:
        if ehto():
            return True
        time.sleep(0.3)
    return False


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        check("alustus", odota(lambda: psql("select value ? 'jellyfin' from kv where key = 'uutuus-alustus'") == "t"))

        # Puhelin liitetään ja tilaa ilmoitukset (kuten puhelinsovellus).
        b, me = login_owner()
        st, _, _ = b.api("POST", "/api/session/profile", {"profileId": me["ownerId"], "pin": "2468"}, csrf=me["csrf"])
        check("toinen selain: pääprofiili PIN-koodilla", st == 200, st)
        st, js = tv("POST", "/api/laite/pariliitos", {"name": "Ainon puhelin"}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
        b.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True}, csrf=me["csrf"])
        st, t = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]}, ip=HOME_PHONE, extra={"User-Agent": UA_MOB})
        token = t["token"]
        mob("POST", "/api/session/profile", token, {"profileId": me["ownerId"], "pin": "2468"})
        st, js = mob("PUT", "/api/me/uutuudet/laite", token)
        check("puhelin tilasi", st == 200 and js["tamaLaite"] is True, (st, js))

        # Uutuudet: elokuva ja seuratun sarjan kaksi jaksoa.
        st, _, _ = b.api("POST", f"/api/items/{gid('e1')}/played", csrf=me["csrf"])
        check("jakso 1 katsottu", st in (200, 204), st)
        jf_ctl("/_test/lisaa", {"avain": "m9", "kentat": {
            "Name": "Uusi testielokuva", "Type": "Movie", "Library": "Elokuvat", "ProductionYear": 2026, "OfficialRating": "K-7",
            "RunTimeTicks": 12_000_000_000, "Container": "webm", "Media": "webm", "DateCreated": "2026-12-04T10:00:00Z", "ProviderIds": {"Tmdb": "7777"}}})
        for n in (3, 4):
            jf_ctl("/_test/lisaa", {"avain": f"e{n}", "kentat": {
                "Name": f"Jakso {n}", "Type": "Episode", "Library": "Sarjat", "SeriesId": gid("s1"), "SeriesName": "Tunturin tarinat",
                "ParentIndexNumber": 1, "IndexNumber": n, "OfficialRating": "K-7", "RunTimeTicks": 14_400_000_000, "Container": "mkv",
                "Media": "mkv", "DateCreated": "2026-12-04T10:00:00Z"}})
        check("havaittu", odota(lambda: psql(f"select count(*) from uutuus where item_id in ('{gid('m9')}', '{gid('e3')}', '{gid('e4')}') and avain is not null") == "3"))

        print("E1. Etusivu")
        a.goto(BASE + "/")
        rivi = a.locator("section.row", has=a.locator("h2", has_text="Uutta sinulle"))
        expect(rivi).to_be_visible(timeout=10000)
        check("uusi elokuva merkinnällä", rivi.locator("a.poster", has_text="Uusi testielokuva").locator("[data-uutuus='elokuva']").inner_text() == "Uusi elokuva")
        check("sarjan uudet jaksot", rivi.locator("a.poster", has_text="Tunturin tarinat").locator("[data-uutuus='jaksot']").inner_text() == "2 uutta jaksoa")
        otsikot = a.locator("section.row h2").all_inner_texts()
        check("rivi Seuraavaksi-rivin jälkeen", "Uutta sinulle" in otsikot and (otsikot.index("Uutta sinulle") > otsikot.index("Seuraavaksi")
                                                                                if "Seuraavaksi" in otsikot else True), otsikot)
        shot(a, "v13_etusivu_uutta_sinulle")

        print("E2. Asetukset → Ilmoitukset")
        a.goto(BASE + "/asetukset")
        osio = a.locator("[data-yleiskuva-osio='ilmoitukset']")
        expect(osio).to_be_visible(timeout=10000)
        check("yleiskuvassa", "Ilmoitukset" in osio.inner_text() and "Uutuudet puhelimeen ja etusivulle" in osio.inner_text(), osio.inner_text())
        osio.click()
        expect(a.locator("[data-uutuusasetukset]")).to_be_visible(timeout=10000)
        expect(a.locator("[data-uutuus-laite]")).to_have_count(1, timeout=10000)
        check("puhelin listalla", "Ainon puhelin" in a.locator("[data-uutuus-laite]").inner_text())
        check("oletukset", a.locator("[data-uutuus-elokuvat]").is_checked() and a.locator("[data-uutuus-jaksot] [data-arvo='seuratut']").get_attribute("aria-checked") == "true"
              and a.locator("[data-hiljainen-kaytossa]").is_checked() and a.locator("[data-hiljaa-alku]").input_value() == "22")
        shot(a, "v13_asetukset_ilmoitukset")
        a.locator("[data-uutuus-elokuvat]").uncheck()
        expect(a.locator("[data-uutuus-elokuvat]")).not_to_be_checked(timeout=5000)
        a.locator("[data-uutuus-jaksot] [data-arvo='kaikki']").click()
        expect(a.locator("[data-uutuus-jaksot] [data-arvo='kaikki']")).to_have_attribute("aria-checked", "true", timeout=5000)
        a.locator("[data-hiljaa-alku]").select_option("21")
        expect(a.locator("[data-hiljaa-alku]")).to_have_value("21", timeout=5000)
        time.sleep(0.5)
        st, js = mob("GET", "/api/me/uutuudet", token)
        check("tallentui profiilille", js["asetukset"]["elokuvat"] is False and js["asetukset"]["jaksot"] == "kaikki" and js["asetukset"]["hiljaaAlku"] == 21, js["asetukset"])
        a.locator("[data-hiljainen-kaytossa]").uncheck()
        expect(a.locator("[data-hiljaa-alku]")).to_have_count(0, timeout=5000)
        a.locator("[data-uutuus-poista]").click()
        expect(a.locator("[data-uutuus-ei-puhelimia]")).to_be_visible(timeout=5000)
        st, js = mob("GET", "/api/laite/uutuudet", token)
        check("puhelin poistui", js["profiilit"] == [], js)
        a.goto(BASE + "/asetukset")
        a.locator("input[type='search']").first.fill("hiljainen")
        check("haku löytää", a.locator("text=Hiljainen aika").count() >= 1)

        print("E3. Etusivun muokkaus")
        a.goto(BASE + "/etusivu")
        expect(a.locator("[data-etusivu-rivi='uutuudet']")).to_have_count(1, timeout=10000)
        check("rivi nimellä", "Uutta sinulle" in a.locator("[data-etusivu-rivi='uutuudet']").inner_text())

        print("E4. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + "/asetukset?osio=ilmoitukset")
        expect(ph.locator("[data-uutuusasetukset]")).to_be_visible(timeout=10000)
        check("ei vaakavieritystä", ph.evaluate("document.documentElement.scrollWidth") <= 390)
        shot(ph, "v13_ilmoitukset_puhelin")

        virheet = [e for e in errors if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Uutuudet selaimessa OK")


if __name__ == "__main__":
    main()
