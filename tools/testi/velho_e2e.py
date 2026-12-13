#!/usr/bin/env python3
"""Asennusvelho selaimessa alusta loppuun (Deplex 0.3), ilman ympäristön integraatioita (TESTI_VAPAA=1).

  V1. Tunniste → kieli → nimi → tunnus → moottori → kansiot (elokuvat/sarjat/musiikki valittavissa)
  V2. Palvelut: Sonarr ja RomM yhdistyvät avaimella, Seerr ohitetaan (valinnainen)
  V3. Osoite: varoitus porttiohjauksesta ja kolme käyttötasoa (koti esivalittu, VPN-ohje, ohjelinkit);
      oletuksena nykyinen osoite ilman verkkotunnusohjetta; verkkotunnus näyttää ohjeen (Traefik, CrowdSec,
      Let's Encrypt, portit, OIDC) ja http-varoituksen; tallennus palaa nykyiseen osoitteeseen
  V4. Valmis → avaa → pääprofiilin PIN-koodi kysytään
  V5. Ylläpito: Ylläpito → Tila näyttää palvelimen asetukset (Sonarr yhdistetty, osoite); esimerkkikanava rivinä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import http.server
import json
import os
import re
import sys
import threading

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
LOKI = os.environ.get("LOKI", "/tmp/media-testi")
os.makedirs(OUT, exist_ok=True)
FAILS = []
ARR_PORT = 9962
KEY = "velho-sonarr-avain-123"


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"), flush=True)
    if not cond:
        FAILS.append(name)


class Arr(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        ok = self.headers.get("X-Api-Key") == KEY
        self.send_response(200 if ok else 401)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(json.dumps({"version": "4.0.20.3014", "appName": "Sonarr"} if ok else {}).encode())


def nxt(page):
    """Jatka-painike. Ruudun vaihdon aikana edellinen ruutu häivytetään, joten odotetaan ja otetaan uusin."""
    page.wait_for_timeout(450)
    page.get_by_role("button", name=re.compile("^(Jatka|Continue)$")).last.click()


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"velho_{name}.png"), full_page=True)


def main():
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", ARR_PORT), Arr)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    token = re.findall(r"asennustunniste: (\S+)", open(os.path.join(LOKI, "ydin.log"), encoding="utf-8", errors="replace").read())[-1]
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 430, "height": 900}, locale="fi-FI")
        page = ctx.new_page()
        page.on("pageerror", lambda e: errors.append(str(e)))

        print("V1. Alku")
        page.goto(BASE + "/")
        page.wait_for_url("**/setup", timeout=10000)
        page.get_by_role("button", name=re.compile("Aloita|Get started|Aloitetaan")).click()
        page.wait_for_timeout(450)
        page.locator("input.big").last.fill(token)
        nxt(page)
        nxt(page)  # kieli
        page.wait_for_timeout(450)
        page.locator("input.big").last.fill("Aino")
        nxt(page)
        page.wait_for_timeout(450)
        page.locator("input[autocomplete=username]").fill("aino")
        page.locator("input[autocomplete=new-password]").nth(0).fill("velhosalasana-123")
        page.locator("input[autocomplete=new-password]").nth(1).fill("velhosalasana-123")
        page.locator("[data-paa]").click()  # 0.3.1: pääpainike ikkunan alapalkissa
        expect(page.get_by_role("button", name=re.compile("^(Jatka|Continue)$")).last).to_be_visible(timeout=10000)
        nxt(page)  # moottori
        expect(page.locator("select.type").first).to_be_visible(timeout=10000)
        tyypit = page.locator("select.type").evaluate_all("els => els.map(e => [...e.options].map(o => o.value))")
        check("kansiolle valittavissa elokuvat, sarjat, musiikki ja kotivideot (0.10.1)", tyypit and all(sorted(t) == ["homevideos", "movies", "music", "tvshows"] for t in tyypit), tyypit)
        alku = page.locator("select.type").first.input_value()
        page.locator("select.type").first.select_option("homevideos")
        check("kotivideoista ohje (ei verkkohakuja)", "internet" in page.locator("#sisalto").inner_text().lower())
        page.locator("select.type").first.select_option(alku)
        shot(page, "1_kansiot")
        nxt(page)

        print("V2. Palvelut")
        expect(page.locator("[data-yhteys=sonarr]")).to_be_visible(timeout=10000)
        check("Sonarr, Radarr, Seerr ja RomM tarjolla", page.locator("[data-yhteys]").count() == 4)
        son = page.locator("[data-yhteys=sonarr]")
        # 0.21.1: aloitusohje uudelle käyttäjälle (Servarr-wiki, Seerrin ohje), RomM:llä ei.
        ohjeet = {r: page.locator(f"[data-yhteys={r}] [data-ohjelinkki]") for r in ("sonarr", "radarr", "seerr", "romm")}
        check("aloitusohjeet Sonarrille, Radarrille ja Seerrille",
              ohjeet["sonarr"].get_attribute("href") == "https://wiki.servarr.com/sonarr/quick-start-guide"
              and ohjeet["radarr"].get_attribute("href") == "https://wiki.servarr.com/radarr/quick-start-guide"
              and ohjeet["seerr"].get_attribute("href") == "https://docs.seerr.dev/getting-started/"
              and ohjeet["romm"].count() == 0
              and ohjeet["sonarr"].get_attribute("rel") == "noopener noreferrer"
              and ohjeet["sonarr"].get_attribute("target") == "_blank")
        son.locator("input[type=url]").first.fill(f"http://127.0.0.1:{ARR_PORT}")
        son.locator("[data-avain]").fill(KEY)
        son.locator("button[type=submit]").click()
        expect(son.locator(".good")).to_be_visible(timeout=10000)
        check("Sonarr yhdistetty", "4.0.20" in son.locator(".good").inner_text(), son.locator(".good").inner_text())
        rom = page.locator("[data-yhteys=romm]")
        rom.locator("input[type=url]").first.fill("http://127.0.0.1:9950")
        rom.locator("[data-julkinen]").fill("https://pelit.example.test")
        rom.locator("[data-avain]").fill("testi-romm-avain")
        rom.locator("button[type=submit]").click()
        expect(rom.locator(".good")).to_be_visible(timeout=10000)
        teksti = rom.locator(".good").inner_text()
        check("RomM yhdistetty, pelit luettu", any(c.isdigit() for c in teksti) and ("peliä" in teksti or "games" in teksti), teksti)
        shot(page, "2_palvelut")
        nxt(page)

        print("V2b. Suora TV (0.6.0)")
        esim = page.locator("[data-tv-esimerkki]")
        expect(esim).to_be_visible(timeout=10000)
        check("esimerkkikanava valmiiksi valittuna", esim.is_checked())
        rivi = page.locator("[data-tv-rivi]")
        expect(rivi).to_be_visible()
        rt = rivi.inner_text()
        check("esimerkki näytetään tavallisena rivinä: nimi, M3U ja opas", all(x in rt for x in ("EbS", "/api/livetv/esimerkki.m3u", "/api/livetv/esimerkki.xml")), rt)
        esim.uncheck()
        check("rivin selitys piiloon, kun esimerkki ei ole valittuna", page.locator("[data-tv-rivi]").count() == 0)
        esim.check()
        check("oman listan oppaan kenttä vasta listan jälkeen", page.locator("[data-tv-oma-opas]").count() == 0)
        page.locator("[data-tv-oma]").fill("https://example.org/kanavat.m3u")
        expect(page.locator("[data-tv-oma-opas]")).to_be_visible()
        page.locator("[data-tv-oma]").fill("")
        tv_teksti = page.locator("[data-tv]").inner_text()
        check("esimerkin selite: komissio, internet, lisenssi, poistettavissa",
              all(x in tv_teksti for x in ("EbS", "CC BY 4.0")) and ("komission" in tv_teksti or "Commission" in tv_teksti), tv_teksti[:300])
        check("oma M3U-kenttä tarjolla", page.locator("[data-tv-oma]").count() == 1)
        shot(page, "2b_suora_tv")
        # Testipino ei käynnistä ydintä uudelleen, joten esimerkki ohitetaan tässä (rajapinta: jarjestelma_testi A7b).
        esim.uncheck()
        page.locator("[data-paa]").click()

        print("V3. Osoite")
        osoite = page.locator("[data-osoite]")
        expect(osoite).to_be_visible(timeout=10000)
        check("oletuksena nykyinen osoite", osoite.input_value() == BASE, osoite.input_value())
        check("IP/localhost: ei verkkotunnusohjetta", page.locator("[data-osoite-ohje]").count() == 0)
        check("localhost: varoitus, ettei toimi muilla laitteilla (0.10.1)", page.locator("[data-osoite-localhost]").count() == 1)
        varoitus = page.locator("[data-varoitus]").inner_text()
        check("varoitus porttiohjauksesta näkyy", "8080" in varoitus and ("internet" in varoitus.lower()), varoitus)
        check("kolme käyttötasoa", page.locator("[data-taso]").count() == 3)
        check("koti esivalittuna", page.locator("[data-taso=home]").get_attribute("aria-checked") == "true")
        check("ohjelinkki kotitasolle", "remote-access.md#level-1-at-home" in (page.locator("[data-taso-ohje]").get_attribute("href") or ""))
        page.locator("[data-taso=vpn]").click()
        expect(page.locator("[data-vpn-ohje]")).to_be_visible()
        vpn = page.locator("[data-vpn-ohje]").inner_text()
        check("VPN-ohjeessa vaihtoehdot ja kotiverkko", all(x in vpn for x in ("Tailscale", "WireGuard", "DEPLEX_HOME_NETWORKS", "100.64.0.0/10")), vpn[:300])
        check("ohjelinkki VPN-tasolle", "#level-2-vpn" in (page.locator("[data-taso-ohje]").get_attribute("href") or ""))
        shot(page, "3_osoite_vpn")
        page.locator("[data-taso=domain]").click()
        osoite.fill("http://media.example.org")
        expect(page.locator("[data-osoite-ohje]")).to_be_visible()
        ohje = page.locator("[data-osoite-ohje]").inner_text()
        check("ohjeessa välityspalvelin, varmenne, CrowdSec ja portit", all(x in ohje for x in ("Traefik", "Let’s Encrypt", "CrowdSec", "443")), ohje[:300])
        check("ohjeessa kertakirjautuminen ilman forward-authia", "OpenID Connect" in ohje and "forward-auth" in ohje, ohje[-300:])
        check("http-verkkotunnuksesta varoitus", page.locator(".err").count() >= 1)
        shot(page, "3_osoite_ohje")
        osoite.fill(BASE)
        page.locator("[data-paa]").click()  # 0.3.1: pääpainike ikkunan alapalkissa

        print("V4. Valmis ja PIN")
        expect(page.locator("a.cta")).to_be_visible(timeout=15000)
        shot(page, "4_valmis")
        page.locator("a.cta").click()
        expect(page.get_by_text(re.compile("PIN")).first).to_be_visible(timeout=15000)
        check("pääprofiilin PIN kysytään", True)
        shot(page, "5_pin")
        # J6: odotetaan kumpikin vaihe (asetus → vahvistus → profiili auki), ettei näppäilyt mene ohi.
        pin_ryhma = page.get_by_role("group", name="Aseta pääprofiilin PIN-koodi")
        expect(pin_ryhma).to_be_visible(timeout=10000)
        for d in "2468":
            page.get_by_role("button", name=f"Numero {d}").click()
        page.get_by_role("button", name="Vahvista").click()
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible(timeout=10000)
        for d in "2468":
            page.get_by_role("button", name=f"Numero {d}").click()
        page.get_by_role("button", name="Vahvista").click()
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_have_count(0, timeout=10000)

        print("V5. Ylläpito")
        # pre.4 (media beta.59): palvelimen asetukset ovat ylläpidon Tila-osiossa.
        # 0.19.0: Tila on jaettu osiin (?kohta=).
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=palvelut")
        expect(page.locator("[data-jarjestelma]")).to_be_visible(timeout=10000)
        jar = page.locator("[data-jarjestelma]")
        try:
            expect(jar.locator("[data-yhteys=sonarr] .ok")).to_have_count(1, timeout=10000)
            check("Sonarr näkyy yhdistettynä", True)
        except AssertionError as e:
            check("Sonarr näkyy yhdistettynä", False, str(e)[:200])
        shot(page, "6_yllapito")
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=osoite")
        expect(jar.locator("[data-ryhma=osoite] input")).to_be_visible(timeout=10000)
        check("osoite näkyy", jar.locator("[data-ryhma=osoite] input").input_value() == BASE, jar.locator("[data-ryhma=osoite] input").input_value())
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=ominaisuudet")
        expect(jar.locator("[data-ryhma=ominaisuudet]")).to_be_visible(timeout=10000)
        check("kytkimet näkyvät", jar.locator("[data-kytkin]").count() == 4)
        page.goto(BASE + "/yllapito?osio=palvelinasetukset&kohta=suoratv")
        expect(jar.locator("[data-ryhma=viritin]")).to_be_visible(timeout=10000)
        # 0.8.0: esimerkkikanava lisätään tavallisena, muokattavana rivinä (ei tallenneta tässä: A7b).
        vir = jar.locator("[data-ryhma=viritin]")
        vir.scroll_into_view_if_needed()
        check("ei esimerkkiriviä ennen lisäystä", vir.locator("[data-lahde=esimerkki]").count() == 0)
        vir.locator("[data-lisaa-esimerkki]").click()
        r = vir.locator("[data-lahde=esimerkki]")
        expect(r).to_have_count(1)
        arvot = [r.locator("input").nth(i).input_value() for i in range(3)]
        check("rivin kentät täytetty ja muokattavissa", arvot == ["EbS", "http://deplex:8080/api/livetv/esimerkki.m3u", "2"], arvot)
        check("rivin opas näkyy omassa kentässään", r.locator("[data-lahde-opas]").input_value().endswith("/api/livetv/esimerkki.xml"))
        selitys = r.locator("[data-esimerkki-selitys]").inner_text()
        check("selitys: M3U ja XMLTV, avattavat tiedostot, lisenssi", "M3U" in selitys and "XMLTV" in selitys and "CC BY 4.0" in selitys
              and r.locator("a[href='/api/livetv/esimerkki.m3u']").count() == 1, selitys[:300])
        check("lisäysnappi piiloon, kun rivi on jo", vir.locator("[data-lisaa-esimerkki]").count() == 0)
        r.locator("[data-poista-lahde]").click()
        check("rivin voi poistaa kuten muut", vir.locator("[data-lahde=esimerkki]").count() == 0 and vir.locator("[data-lisaa-esimerkki]").count() == 1)
        vir.locator("[data-lisaa-esimerkki]").click()
        # 0.19.0: esimerkkirivi ei saa levittää lomaketta kortin yli (palaute 7.12.2026).
        koko = page.viewport_size
        for leveys in (1440, 1100, 390):
            page.set_viewport_size({"width": leveys, "height": 900})
            page.wait_for_timeout(300)
            yli = page.evaluate("""() => { const a = document.querySelector('[data-ryhma=viritin]'); const raja = a.getBoundingClientRect().right + 1;
                return Array.from(a.querySelectorAll('*')).filter(e => e.getBoundingClientRect().width > 0 && e.getBoundingClientRect().right > raja)
                    .map(e => e.tagName + ' ' + Math.round(e.getBoundingClientRect().right - raja)); }""")
            check(f"kanavalähteet kortin sisällä ({leveys} px)", not yli, yli[:4])
        page.set_viewport_size(koko)
        vir.screenshot(path=os.path.join(OUT, "velho_5b_kanavalahteet.png"))
        # 0.8.1: versio profiilivalikon alareunassa, linkki julkaisun muutoksiin.
        page.evaluate("window.scrollTo(0, 0)")
        page.locator(".profile > button").first.click()
        versio = page.locator("[data-valikko-versio]")
        expect(versio).to_be_visible()
        vt = versio.inner_text()
        check("versio näkyy profiilivalikossa", re.search(r"Deplex \d+\.\d+\.\d+", vt) is not None and ("Mitä uutta" in vt or "What's new" in vt), vt)
        check("linkki julkaisuun", re.search(r"/releases/tag/v\d+\.\d+\.\d+$", versio.get_attribute("href") or "") is not None, versio.get_attribute("href"))
        page.locator(".profile .menu").screenshot(path=os.path.join(OUT, "velho_7_valikko.png"))
        check("ei JS-virheitä", not errors, errors)
        browser.close()
    srv.shutdown()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Velho toimii.")


if __name__ == "__main__":
    main()
