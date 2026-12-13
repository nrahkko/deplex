#!/usr/bin/env python3
"""Matkalataukset selaimessa (Deplex 0.28.0, Median 1.15.0:sta). Chrome (H.264/AAC-toisto).

Ytimen asetukset kuten matka_testi.py (DEPLEX_MATKA, DEPLEX_MATKA_VALI_S=1); testi käynnistää oikean tekijän.

  A1. Kohteen sivu: "Lataa matkalle" → palvelin valmistelee → lataus → "Ladattu"; jaksolistan pieni painike ei näy elokuvalle
  A2. Lataukset-sivu: "Valmis matkalle: 1 lataus", juliste muistista, valikossa Lataukset
  A3. Ilman verkkoa: sovellus aukeaa (service worker), näyttää lataukset, toisto muistista (H.264 + AAC) ja siirto
  A4. Katselukohta: suljettaessa talteen, verkon palattua palvelimelle (Jellyfin: pysäytys kohdassa)
  A5. Eheys: muistista kadonnut video → "Kadonnut muistista" ja varoitus; Lataa uudelleen palauttaa; poisto siivoaa muistin
  A6. Lapsiprofiili: ei painiketta; ei konsolivirheitä
"""
import os
import subprocess
import sys
import time

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl, jf_state, ydin_log_count  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402
from matka_testi import FFMPEG, JUURI, KANSIO, LOKI, MEDIA, tiedostot  # noqa: E402

CHROME = "/usr/bin/google-chrome"


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    kopio, _ = tiedostot()
    iid = jf_ctl("/_test/lisaa", {"avain": "matka-sovellus", "kentat": {
        "Name": "Matkaelokuva", "Type": "Movie", "Library": "Elokuvat", "ProductionYear": 2024, "OfficialRating": "K-7",
        "RunTimeTicks": 8 * 10_000_000, "Container": "mkv", "Media": "mkv", "Path": kopio, "DateCreated": "2026-12-09T10:00:00Z"}})["Id"]
    env = dict(os.environ, MATKA_KANSIO=KANSIO, MATKA_JUURET=MEDIA, MATKA_FFMPEG=FFMPEG, MATKA_KOODERI="libx264")
    tekija = subprocess.Popen([os.environ.get("MATKA_BIN", os.path.join(JUURI, "target", "debug", "deplex-matka"))], env=env,
                              stdout=open(os.path.join(LOKI, "matka-tekija-sovellus.log"), "w"), stderr=subprocess.STDOUT)
    try:
        with sync_playwright() as p:
            selain = p.chromium.launch(executable_path=CHROME if os.path.exists(CHROME) else None, args=["--autoplay-policy=no-user-gesture-required"])
            aja(selain, iid)
            selain.close()
    finally:
        tekija.terminate()
        tekija.wait(10)
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki matkalataustestit läpi.")


def odota_js(page, fn, timeout=15):
    """Kuten wait_for_function, mutta funktiona (sovelluksen CSP estää merkkijonon arvioinnin)."""
    end = time.time() + timeout
    while time.time() < end:
        if page.evaluate(fn):
            return True
        time.sleep(0.3)
    return False


def opfs_nimet(page):
    return page.evaluate("""async () => { const r = await navigator.storage.getDirectory(); const n = [];
        for await (const k of r.keys()) n.push(k); return n.sort(); }""")


def aja(selain, iid):
    ctx, a, virheet = kirjaudu(selain, "testi-sub-matka-sov", "Matka Sovellus", ["role-admin"], viewport=(390, 844))

    print("A1. Lataa matkalle")
    a.goto(f"{BASE}/kohde/{iid}")
    # 1.18: yksi Lataa-painike, joka avaa valinnan (ilman verkkoa / alkuperäinen tiedosto).
    valikko = a.locator("[data-pudotus-nappi='lataa']")
    expect(valikko).to_be_visible(timeout=10000)
    check("painike näkyy", valikko.inner_text().strip() == "Lataa", valikko.inner_text())
    valikko.click()
    nappi = a.locator("[data-matka-nappi]")
    expect(nappi).to_be_visible(timeout=5000)
    check("valinnassa kaksi tapaa", "Katsottavaksi ilman verkkoa" in nappi.inner_text() and a.locator("[data-lataa]").count() == 1, nappi.inner_text())
    nappi.click()
    expect(valikko).to_contain_text("Ladattu", timeout=120000)
    check("painike: Ladattu", "Ladattu" in valikko.inner_text())
    nimet = opfs_nimet(a)
    check("muistissa video ja juliste", any(n.endswith(".mp4") for n in nimet) and any(n.endswith(".jpg") for n in nimet), nimet)
    shot(a, "matka-kohde")

    print("A2. Lataukset-sivu")
    valikko.click()
    a.locator("[data-matka-nappi]").click()
    a.wait_for_url(f"{BASE}/lataukset")
    expect(a.locator("[data-valmis-matkalle]")).to_contain_text("Valmis matkalle: 1 lataus", timeout=10000)
    check("juliste muistista", a.locator("[data-lataus='valmis'] img").count() == 1)
    check("service worker hallitsee sivua", odota_js(a, "() => !!(navigator.serviceWorker && navigator.serviceWorker.controller)"))
    check("tietokoneella ohje Dockiin (ei Koti-valikko)", "Dockiin" in a.locator("[data-kotivalikko-ohje]").inner_text(), a.locator("[data-kotivalikko-ohje]").inner_text())
    shot(a, "matka-lataukset")

    print("A3. Ilman verkkoa")
    ctx.set_offline(True)
    a.goto(f"{BASE}/")
    expect(a.locator("[data-lataukset]")).to_contain_text("Ei verkkoyhteyttä", timeout=15000)
    a.locator("[data-lataus-toista]").click()
    expect(a.locator("[data-matka-soitin]")).to_be_visible()
    check("toisto muistista käynnissä", odota_js(a, "() => { const v = document.querySelector('[data-matka-video]'); return !!v && v.readyState >= 2 && v.currentTime > 0.5; }", 20),
          a.evaluate("() => { const v = document.querySelector('[data-matka-video]'); return v && [v.readyState, v.currentTime, v.error && v.error.message]; }"))
    a.evaluate("() => { document.querySelector('[data-matka-video]').currentTime = 5; }")
    check("siirto ilman verkkoa", odota_js(a, "() => { const v = document.querySelector('[data-matka-video]'); return v.currentTime >= 5 && !v.seeking; }", 10))
    shot(a, "matka-soitin-offline")

    print("A4. Katselukohta")
    a.evaluate("() => document.querySelector('[data-matka-video]').pause()")
    a.locator("[data-matka-sulje]").click()
    kohta = a.evaluate("() => JSON.parse(localStorage.getItem('deplex-lataukset-v1'))[0]")
    check("kohta talteen puhelimeen", kohta["kohta"] >= 5 and kohta["synkronoitava"] is True, {k: kohta[k] for k in ("kohta", "synkronoitava")})
    ennen = len([r for r in jf_state()["reports"] if r["p"].endswith("stopped")])
    ctx.set_offline(False)
    a.goto(f"{BASE}/lataukset")
    ok = False
    end = time.time() + 15
    while time.time() < end and not ok:
        raportit = [r for r in jf_state()["reports"] if r["p"].endswith("stopped") and (r["body"] or {}).get("ItemId", "").replace("-", "") == iid.replace("-", "")]
        ok = len(raportit) > 0 and (raportit[-1]["body"].get("PositionTicks") or 0) >= 5 * 10_000_000
        time.sleep(0.5)
    check("katselukohta palvelimelle verkon palattua", ok, ennen)
    check("ei enää synkronoitavaa", odota_js(a, "() => !JSON.parse(localStorage.getItem('deplex-lataukset-v1'))[0].synkronoitava", 10))

    print("A5. Eheys ja poisto")
    a.evaluate("""async () => { const r = await navigator.storage.getDirectory();
        for await (const k of r.keys()) if (k.endsWith('.mp4')) await r.removeEntry(k); }""")
    a.reload()
    expect(a.locator("[data-lataus='puuttuu']")).to_be_visible(timeout=10000)
    check("varoitus kadonneesta", "kadonnut" in a.locator("[data-valmis-matkalle]").inner_text())
    a.locator("[data-lataus-jatka]").click()
    expect(a.locator("[data-lataus='valmis']")).to_be_visible(timeout=60000)
    check("lataa uudelleen palauttaa", True)
    a.locator("[data-lataus-poista]").click()
    expect(a.locator("[data-lataukset-tyhja]")).to_be_visible(timeout=10000)
    a.wait_for_timeout(800)
    check("muisti siivottu", not any(n.startswith("dl-") for n in opfs_nimet(a)), opfs_nimet(a))

    print("A6. Lapsiprofiili")
    me = a.evaluate("async () => (await fetch('/api/me')).json()")
    libs = a.evaluate("async () => (await fetch('/api/libraries')).json()")
    lapsi = a.evaluate("""async ([csrf, libs]) => (await fetch('/api/profiles', { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': csrf },
        body: JSON.stringify({ name: 'Lapsi Matka', kind: 'child', maxRating: '7', allowedLibraries: libs, avatarColor: '#4caf50' }) })).json()""",
                       [me["csrf"], [x["id"] for x in libs.get("libraries", [])]])
    a.evaluate("async ([csrf, id]) => fetch('/api/session/profile', { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': csrf }, body: JSON.stringify({ profileId: id }) })",
               [me["csrf"], lapsi["id"]])
    a.goto(f"{BASE}/kohde/{iid}")
    expect(a.locator("[data-favorite]")).to_be_visible(timeout=10000)
    check("lapsella ei painiketta", a.locator("[data-matka-nappi]").count() == 0)
    # Kirjautumista edeltävä /api/me (401) kuuluu kirjautumiseen, kuten muissa selaintesteissä.
    oikeat = [v for v in virheet if "ERR_INTERNET_DISCONNECTED" not in v and "Failed to fetch" not in v and "net::" not in v and "401 (Unauthorized)" not in v]
    check("ei konsolivirheitä", not oikeat, oikeat)
    ctx.close()


if __name__ == "__main__":
    main()
