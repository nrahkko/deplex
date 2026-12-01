#!/usr/bin/env python3
"""Toiveiden hallinta selaimessa (beta.19, 31.10.2026).

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi:
  V1. Asetukset → Toiveet: odottavien määrä, kortti (juliste, nimi, kuka), Tarkastele-linkki Seerriin
      uuteen välilehteen, Hyväksy poistaa odottavista
  V2. Hylkää: valmis syy tai oma teksti, Hylkää toive → poistuu odottavista, näkyy Hylätyissä syineen
  V3. Toivojan etusivu: ilmoitus hylkäyksestä syineen, Selvä kuittaa (ei näy uudelleen ladattaessa);
      hakusivun Omat toiveet tiloineen
  V4. Kirjastoon tulo: ilmoitus ja Katso-linkki kohteeseen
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
    m1 = gid("m1")
    ctl(9400, "POST", "/_test/reset", {})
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
            "name": "Lapsi", "kind": "child", "maxRating": "7", "allowedLibraries": [libs["Elokuvat"], libs["Sarjat"]],
            "avatarColor": "#4caf50"}).json()
        page.request.post(BASE + "/api/toiveet", headers=hdr, data={"type": "movie", "tmdbId": 1001})  # oma: heti
        page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": child["id"]})
        for body in ({"type": "series", "tmdbId": 2002}, {"type": "movie", "tmdbId": 3001}):
            r = page.request.post(BASE + "/api/toiveet", headers=hdr, data=body)
            check(f"lapsen toive {body['tmdbId']}", r.status == 200 and r.json()["status"] == "pending", r.status)
        r = page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": owner, "pin": "2468"})
        check("takaisin pääprofiiliin", r.status == 200, r.status)

        print("V1. Asetukset → Toiveet")
        page.goto(BASE + "/yllapito?osio=tehtavat")  # beta.59: Ylläpito → Tehtävät
        sec = page.locator("section[data-wishes-admin]")
        expect(sec).to_be_visible(timeout=10000)
        expect(sec.locator("li[data-wish-row]")).to_have_count(2, timeout=10000)
        check("odottavia 2 otsikossa", sec.locator("[data-wishes-waiting]").inner_text() == "2", sec.locator("[data-wishes-waiting]").inner_text())
        row = sec.locator("li[data-wish-row]").filter(has_text="Pohjoinen sarja")
        check("kortissa nimi, tyyppi, vuosi ja kuka toivoi", "Sarja · 2019" in row.inner_text() and "Lapsi (Aino Testi)" in row.inner_text(), row.inner_text())
        view = row.locator("a[data-wish-view]")
        check("Tarkastele avaa Seerrin uuteen välilehteen", view.get_attribute("href") == "https://seerr.example.test/tv/2002"
              and view.get_attribute("target") == "_blank" and "noopener" in (view.get_attribute("rel") or ""), view.get_attribute("href"))
        shot(page, "beta19-toiveet-yllapito")
        row.locator("[data-wish-approve]").click()
        expect(sec.locator("li[data-wish-row]")).to_have_count(1, timeout=10000)
        check("hyväksytty poistui odottavista", sec.locator("li[data-wish-row]").filter(has_text="Pohjoinen sarja").count() == 0)
        dec = ctl(9400, "GET", "/_test/state")["decisions"]
        check("Seerr sai hyväksynnän", dec and dec[-1]["what"] == "approve", dec)

        print("V2. Hylkää syyllä")
        row = sec.locator("li[data-wish-row]").first
        row.locator("[data-wish-decline]").click()
        row.get_by_role("button", name="Ei sovi ikärajaan").click()
        reason = row.locator("[data-decline-reason]")
        check("valmis syy tekstikenttään", reason.input_value() == "Ei sovi ikärajaan", reason.input_value())
        reason.fill("Ei sovi ikärajaan. Katsotaan yhdessä myöhemmin.")
        shot(page, "beta19-hylkays")
        row.locator("[data-decline-confirm]").click()
        expect(sec.locator("li[data-wish-row]")).to_have_count(0, timeout=10000)
        check("ei enää odottavia (Ei toiveita)", "Ei toiveita tässä tilassa." in sec.inner_text())
        sec.get_by_role("radio", name="Hylätyt").click()
        expect(sec.locator("li[data-wish-row]")).to_have_count(1, timeout=10000)
        check("hylätyissä syy ja päättäjä", "Syy: Ei sovi ikärajaan. Katsotaan yhdessä myöhemmin." in sec.inner_text()
              and "Aino Testi" in sec.inner_text(), sec.inner_text())

        print("V3. Toivojan ilmoitus ja omat toiveet")
        page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": child["id"]})
        page.goto(BASE + "/asetukset")
        expect(page.locator("[data-yleiskuva]")).to_be_visible(timeout=10000)  # beta.59: yleiskuva
        page.wait_for_timeout(500)
        check("lapsiprofiilin asetuksissa ei toiveiden eikä vikailmoitusten ylläpitoa (beta.20)",
              page.locator("section[data-wishes-admin]").count() == 0
              and page.locator("section[aria-labelledby=vikailmoitukset]").count() == 0)
        page.goto(BASE + "/")
        card = page.locator("[data-wish-notice=hylatty]")
        expect(card).to_be_visible(timeout=10000)
        check("ilmoitus: nimi ja syy", "Toiveesi ”TMDb 3001” hylättiin." in card.inner_text()
              and "Syy: Ei sovi ikärajaan. Katsotaan yhdessä myöhemmin." in card.inner_text(), card.inner_text())
        shot(page, "beta19-ilmoitus-hylatty")
        card.locator("[data-wish-notice-ok]").click()
        expect(card).to_have_count(0)
        page.reload()
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        page.wait_for_timeout(800)
        check("kuitattu ilmoitus ei palaa", page.locator("[data-wish-notice]").count() == 0)
        page.goto(BASE + "/haku")
        own = page.locator("section[data-own-wishes]")
        expect(own).to_be_visible(timeout=10000)
        texts = own.locator("li").all_inner_texts()
        check("omat toiveet: hylätty syineen ja hyväksytty", len(texts) == 2 and "Hylätty" in texts[0] and "Syy: Ei sovi" in texts[0]
              and "Hyväksytty – latautuu" in texts[1], texts)
        shot(page, "beta19-omat-toiveet")

        print("V4. Kirjastoon tulo")
        ctl(9200, "POST", "/_test/patch", {"id": m1, "fields": {"ProviderIds": {"Tmdb": "1001"}}})
        ctl(9400, "POST", "/_test/media", {"key": "movie:1001", "status": 5})
        # Lapsiprofiilista pääprofiiliin vaaditaan PIN.
        r = page.request.post(BASE + "/api/session/profile", headers=hdr, data={"profileId": owner, "pin": "2468"})
        check("takaisin pääprofiiliin PIN-koodilla", r.status == 200, r.status)
        page.request.get(BASE + "/api/admin/toiveet")  # synkronointi heti (muuten 10 min välein)
        page.goto(BASE + "/")
        card = page.locator("[data-wish-notice=kirjastossa]")
        expect(card).to_be_visible(timeout=10000)
        link = card.get_by_role("link", name="Katso")
        check("ilmoitus kirjastoon tulosta, Katso-linkki kohteeseen", "”Toivottu elokuva” on nyt kirjastossa." in card.inner_text()
              and (link.get_attribute("href") or "").replace("-", "") == f"/kohde/{m1}", (card.inner_text(), link.get_attribute("href")))
        shot(page, "beta19-ilmoitus-kirjastossa")
        link.click()
        page.wait_for_url(f"**/kohde/**", timeout=10000)
        page.goto(BASE + "/")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        page.wait_for_timeout(800)
        check("Katso kuittasi ilmoituksen", page.locator("[data-wish-notice]").count() == 0)

        real = [e for e in errors if "401" not in e and "favicon" not in e]
        check("ei konsolivirheitä", not real, real[:3])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Toiveiden hallinta selaimessa: kaikki läpi.")


if __name__ == "__main__":
    main()
