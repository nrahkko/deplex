#!/usr/bin/env python3
"""Tilastot selaimessa (beta.22, 31.10.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  W1. Asetukset → Tilastot vikailmoitusten alla (ylläpitäjän pääprofiili): yhteenveto, katsotuimmat
      linkkeineen, profiileittain, laitteittain kotona/ulkona, viimeisimmät lyhennetyllä IP:llä
  W2. Jakson vaihto ja Jellyfinin aiempi historia napista
  W3. Tietosuojarivi kaikille (myös lapsiprofiilille), lapsiprofiili ei näe tilastoja
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import os
import subprocess
import sys

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []
IPHONE = ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) "
          "Version/18.0 Mobile/15E148 Safari/604.1")


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def psql(sql):
    subprocess.run(["su", "postgres", "-c", f"psql -d media -At -c \"{sql}\""], capture_output=True, text=True)


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"), full_page=False)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def main():
    errors = []
    m1, e1 = gid("m1"), gid("e1")
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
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

        me = page.request.get(BASE + "/api/me").json()
        hdr = {"X-CSRF-Token": me["csrf"], "Origin": BASE}
        owner = me["ownerId"]
        libs = {l["name"]: l["id"] for l in page.request.get(BASE + "/api/libraries").json()["libraries"]}
        child = page.request.post(BASE + "/api/profiles", headers=hdr, data={
            "name": "Lapset", "kind": "child", "maxRating": "7", "allowedLibraries": [libs["Elokuvat"], libs["Sarjat"]],
            "avatarColor": "#4caf50"}).json()

        def rep(event, item, pos, extra=None):
            h = dict(hdr, **(extra or {}))
            page.request.post(BASE + "/api/playback/report", headers=h, data={
                "event": event, "itemId": item, "positionTicks": pos * 10_000_000, "isPaused": False, "playMethod": "DirectPlay"})
            page.wait_for_timeout(300)

        # Aino iPhonella kodin ulkopuolella, Lapset kotona.
        away = {"User-Agent": IPHONE, "X-Real-Ip": "198.51.100.34"}
        rep("start", m1, 0, away)
        psql(f"update katselu set last_at = last_at - interval '55 seconds' where item_id = '{m1}'")
        rep("progress", m1, 55, away)
        psql(f"update katselu set last_at = last_at - interval '55 seconds' where item_id = '{m1}'")
        rep("stop", m1, 110, away)
        page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": child["id"]})
        rep("start", e1, 0)
        psql(f"update katselu set last_at = last_at - interval '50 seconds' where item_id = '{e1}'")
        rep("progress", e1, 50)
        psql(f"update katselu set last_at = last_at - interval '50 seconds' where item_id = '{e1}'")
        rep("progress", e1, 100)
        r = page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": owner, "pin": "2468"})
        check("takaisin pääprofiiliin", r.status == 200, r.status)

        print("W1. Asetukset → Tilastot")
        page.goto(BASE + "/asetukset?osio=tilastot")  # beta.59: vanha osoite ohjautuu /yllapito?osio=tilastot
        sec = page.locator("section[data-stats]")
        expect(sec).to_be_visible(timeout=10000)
        # beta.30: tilastot omalla välilehdellään (beta.22:ssa vikailmoitusten alla).
        check("Tilastot-osio valittuna", page.url.endswith("/yllapito?osio=tilastot")
              and page.locator(".sivupalkki a[aria-current=page]").get_attribute("data-osio") == "tilastot", page.url)
        check("tilastovälilehdellä ei vikailmoituksia", page.locator("section[aria-labelledby=vikailmoitukset]").count() == 0)
        expect(sec.locator("[data-stats-top] li")).to_have_count(2, timeout=10000)
        summary = sec.locator("[data-stats-summary]").inner_text()
        check("yhteenveto: 2 kertaa", "Katselukertoja\n2" in summary, summary)
        top = sec.locator("[data-stats-top]").inner_text()
        check("katsotuimmat: elokuva ja sarja profiileineen", "Revontulten yö" in top and "Tunturin tarinat" in top
              and "Sarja · Lapset" in top, top)
        link = sec.locator("[data-stats-top] a", has_text="Tunturin tarinat")
        check("sarjan linkki sarjaan", link.get_attribute("href") == f"/kohde/{gid('s1')}", link.get_attribute("href"))
        profiles = sec.locator("[data-stats-profiles]").inner_text()
        check("profiileittain: Lapset (Aino Testi)", "Lapset (Aino Testi)" in profiles and "Aino Testi" in profiles, profiles)
        devices = sec.locator("[data-stats-devices]").inner_text()
        check("laitteittain: iPhone ulkona, selain kotona", "Safari, iPhone" in devices and "kotona 0, ulkona 1" in devices
              and "kotona 1, ulkona 0" in devices, devices)
        tl = sec.locator("[data-stats-timeline]")
        check("viimeisimmät: lyhennetty IP, jakso tarkenteineen, katsotaan nyt", "198.51.x.x" in tl.inner_text()
              and "12.34" not in tl.inner_text() and "K1 J1 · Jakso 1" in tl.inner_text() and "Katsotaan nyt" in tl.inner_text(), tl.inner_text())
        check("säilytys kerrottu", "IP-osoite tallennetaan lyhennettynä 90 vrk, tapahtumat 12 kk." in sec.locator("[data-stats-retention]").inner_text())
        sec.scroll_into_view_if_needed()
        shot(page, "beta22-tilastot")

        print("W2. Jakso ja aiempi historia")
        sec.locator("[data-stats-period='7']").click()
        expect(sec.locator("[data-stats-period='7']")).to_have_attribute("aria-checked", "true")
        expect(sec.locator("[data-stats-top] li")).to_have_count(2, timeout=10000)
        sec.locator("[data-stats-history-load]").click()
        hist = sec.locator("[data-stats-history]")
        expect(hist.locator("table tr")).to_have_count(2, timeout=10000)
        check("aiempi historia profiileittain", "Aino Testi" in hist.inner_text() and "Lapset (Aino Testi)" in hist.inner_text(), hist.inner_text())
        hist.scroll_into_view_if_needed()
        shot(page, "beta22-tilastot-historia")

        print("W2b. Samanniminen kanava kahdesti (vikailmoitusten e6e97b8b/fe82c210 each_key_duplicate, beta.33.1)")
        for kid in ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa2"):
            psql("insert into katselu (account_id, profile_id, profile_name, session_id, item_id, laji, title, laite_laji, laite, koti, katsottu_s) "
                 f"select account_id, profile_id, profile_name, session_id, '{kid}', 'suora', 'Yksityinen kanava', laite_laji, laite, koti, 120 "
                 "from katselu where laji <> 'suora' limit 1")
        virheita = len(errors)
        page.goto(BASE + "/asetukset?osio=tilastot")
        sec = page.locator("section[data-stats]")
        expect(sec.locator("[data-stats-top] li")).to_have_count(4, timeout=10000)
        check("kaksi samannimistä kanavaa omina riveinään", sec.locator("[data-stats-top] li", has_text="Yksityinen kanava").count() == 2)
        check("ei Svelten avainvirhettä", len(errors) == virheita, errors[virheita:][:2])

        print("W3. Tietosuojarivi ja lapsiprofiili")
        page.goto(BASE + "/asetukset?osio=turvallisuus")  # beta.59: tietosuojarivi Kirjautuminen ja turvallisuus -osiossa
        expect(page.locator("[data-privacy]")).to_be_visible(timeout=10000)
        check("tietosuojarivi ylläpitäjälle", "Ylläpitäjä näkee katseluhistorian" in page.locator("[data-privacy]").inner_text())
        # beta.43.6: vaihto sivun ohi vasta, kun ylläpitäjän asetussivu on ladannut kaiken — muuten kesken jäänyt
        # kanavalistan haku saa vaihdon jälkeen oikein 403:n (lapsella ei Suoraa TV:tä) ja näkyy konsolissa.
        page.wait_for_load_state("networkidle")
        page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": child["id"]})
        page.goto(BASE + "/asetukset")
        expect(page.locator("[data-yleiskuva]")).to_be_visible(timeout=10000)  # beta.59: yleiskuva
        page.wait_for_timeout(500)
        check("lapsiprofiili ei näe ylläpitoa", page.locator("[data-yleiskuva-osio=tilastot]").count() == 0)
        page.goto(BASE + "/asetukset?osio=turvallisuus")
        expect(page.locator("[data-privacy]")).to_be_visible(timeout=10000)
        check("lapsiprofiili ei näe tilastoja", page.locator("section[data-stats]").count() == 0)
        priv = page.locator("[data-privacy]")
        check("lapsiprofiili näkee tietosuojarivin", priv.count() == 1 and "IP-osoite tallennetaan lyhennettynä" in priv.inner_text())
        priv.scroll_into_view_if_needed()
        shot(page, "beta22-tietosuoja")

        real = [e for e in errors if "401" not in e and "favicon" not in e]
        check("ei konsolivirheitä", not real, real[:3])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Tilastot selaimessa: kaikki läpi.")


if __name__ == "__main__":
    main()
