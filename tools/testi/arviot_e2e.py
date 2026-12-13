#!/usr/bin/env python3
"""Arviot, suositukset ja yksityisyys selaimessa (1.4).

  E1. Kohteen sivu: peukut (rakastin, pidin, ei minun juttuni), sama painike poistaa, arvio tallentuu
  E2. Etusivu: Sinulle- ja Koska tykkäsit -rivit
  E3. Asetukset → Suositukset ja yksityisyys: infoteksti, keruu pois ja takaisin, poistoikkuna määrineen
  E4. Lapsiprofiili: pääprofiilin profiilieditorissa; lapsi näkee tilan muttei muuta
  E5. Puhelin: osio ja peukut mahtuvat; ei konsolivirheitä
Ajetaan tiheällä piirteiden koostamisella (aja_v140_osajoukko.sh): DEPLEX_SUOSITUS_ALKU_S=1 DEPLEX_SUOSITUS_VALI_S=2
DEPLEX_SUOSITUS_VAIHTELU=0 DEPLEX_SUOSITUS_VALIMUISTI_S=0.
"""
import hashlib
import os
import sys
import time

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import jf_ctl, ydin_log_count  # noqa: E402
from etatoisto_testi import psql  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def odota(ehto, timeout=15):
    end = time.time() + timeout
    while time.time() < end:
        if ehto():
            return True
        time.sleep(0.3)
    return False


def elokuva(avain, nimi, tmdb, genret, ohjaaja, nayttelijat, vuosi):
    jf_ctl("/_test/lisaa", {"avain": avain, "kentat": {
        "Name": nimi, "Type": "Movie", "Library": "Elokuvat", "ProductionYear": vuosi, "OfficialRating": "K-7", "CommunityRating": 7.0,
        "RunTimeTicks": 12_000_000_000, "Container": "webm", "Media": "webm", "DateCreated": "2026-12-01T10:00:00Z", "Genres": genret,
        "ProviderIds": {"Tmdb": tmdb}, "AudioLangs": []},
        "ihmiset": [[ohjaaja, "Director", None]] + [[n, "Actor", "Rooli"] for n in nayttelijat]})
    return gid(avain)


def api(page, method, path, body=None):
    """Selaimen istunnolla (CSRF /api/me:stä)."""
    return page.evaluate(
        """async ([method, path, body]) => {
            const me = await (await fetch('/api/me')).json();
            const r = await fetch(path, { method, headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': me.csrf },
                                          body: body === null ? undefined : JSON.stringify(body) });
            return { status: r.status, json: await r.json().catch(() => null) };
        }""",
        [method, path, body],
    )


def main():
    k1 = elokuva("e-k1", "Kauhu A", "9101", ["Kauhu", "Jännitys"], "ohjaaja-k", ["nayttelija-k1", "nayttelija-k2"], 1984)
    k2 = elokuva("e-k2", "Kauhu B", "9102", ["Kauhu", "Jännitys"], "ohjaaja-k", ["nayttelija-k1"], 1986)
    k3 = elokuva("e-k3", "Kauhu C", "9103", ["Kauhu"], "ohjaaja-k2", ["nayttelija-k2"], 1987)
    alku = ydin_log_count("suositusten piirteet koottu")
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        me = a.evaluate("async () => (await fetch('/api/me')).json()")
        omistaja = me["ownerId"]
        check("piirteet koottu", odota(lambda: ydin_log_count("suositusten piirteet koottu") >= alku + 2, timeout=25))

        print("E1. Kohteen sivu")
        a.goto(BASE + f"/kohde/{k1}")
        # 1.18: peukut ovat Arvioi-painikkeen alla.
        a.locator("[data-pudotus-nappi='arvio']").click()
        ryhma = a.locator("[data-arviointi]")
        expect(ryhma).to_be_visible(timeout=10000)
        check("kolme peukkua", ryhma.locator("button").count() == 3 and ryhma.get_attribute("aria-label") == "Oma arvio")
        check("nimet", [b.get_attribute("title") for b in ryhma.locator("button").all()] == ["Ei minun juttuni", "Pidin", "Rakastin"])
        ryhma.locator("[data-arvo='2']").click()
        expect(ryhma.locator("[data-arvo='2']")).to_have_attribute("aria-pressed", "true", timeout=5000)
        check("rakastin tallentui", odota(lambda: psql(f"select arvo from arvio where item_id = '{k1}'") == "2"))
        shot(a, "v14_kohde_rakastin")
        ryhma.locator("[data-arvo='2']").click()
        expect(ryhma.locator("[data-arvo='2']")).to_have_attribute("aria-pressed", "false", timeout=5000)
        check("sama painike poistaa", odota(lambda: psql(f"select count(*) from arvio where item_id = '{k1}'") == "0"))
        ryhma.locator("[data-arvo='1']").click()
        expect(ryhma.locator("[data-arvo='1']")).to_have_attribute("aria-pressed", "true", timeout=5000)
        a.reload()
        expect(a.locator("[data-arvio-tila='1']")).to_be_visible(timeout=10000)
        a.locator("[data-pudotus-nappi='arvio']").click()
        expect(a.locator("[data-arviointi] [data-arvo='1']")).to_have_attribute("aria-pressed", "true", timeout=10000)
        check("arvio näkyy uudelleen ladattaessa", True)
        a.goto(BASE + f"/kohde/{gid('s1')}")
        a.locator("[data-pudotus-nappi='arvio']").click()
        expect(a.locator("[data-arviointi]")).to_be_visible(timeout=10000)
        check("sarjalle peukut", True)

        print("E2. Etusivu")
        a.goto(BASE + "/")
        sinulle = a.locator("section.row", has=a.locator("h2", has_text="Sinulle"))
        expect(sinulle).to_be_visible(timeout=10000)
        check("Sinulle: Kauhu B ensin", sinulle.locator("a.poster").first.inner_text().find("Kauhu B") >= 0, sinulle.locator("a.poster").first.inner_text())
        koska = a.locator("section.row", has=a.locator("h2", has_text="Koska tykkäsit: Kauhu A"))
        expect(koska).to_be_visible(timeout=10000)
        check("Koska tykkäsit -rivillä samankaltaisia", koska.locator("a.poster", has_text="Kauhu C").count() == 1)
        otsikot = a.locator("section.row h2").all_inner_texts()
        check("järjestys: Sinulle ennen Koska tykkäsit", otsikot.index("Sinulle") < otsikot.index("Koska tykkäsit: Kauhu A"), otsikot)
        shot(a, "v14_etusivu_suositukset")

        print("E3. Asetukset → Suositukset ja yksityisyys")
        a.goto(BASE + "/asetukset")
        osio = a.locator("[data-yleiskuva-osio='yksityisyys']")
        expect(osio).to_be_visible(timeout=10000)
        check("yleiskuvassa", "Suositukset ja yksityisyys" in osio.inner_text() and "Arviot, suositukset ja katseludata" in osio.inner_text(),
              osio.inner_text())
        osio.click()
        info = a.locator("[data-yksityisyys-info]")
        expect(info).to_be_visible(timeout=10000)
        teksti = info.inner_text()
        check("infoteksti", "näkyvät vain tälle profiilille" in teksti and "Ylläpitäjä näkee ylläpidon tilastoista" in teksti
              and "varmuuskopioissa" in teksti and "tekninen pääsy" in teksti, teksti[:200])
        keruu = a.locator("[data-keruu-pois]")
        check("keruu päällä oletuksena", not keruu.is_checked() and keruu.is_enabled())
        shot(a, "v14_asetukset_yksityisyys")
        keruu.check()
        expect(a.locator(".toast.shown")).to_contain_text("Katseludatan keruu on pois", timeout=5000)
        check("keruu pois tallentui", odota(lambda: psql(f"select keruu_pois from yksityisyys where profile_id = '{omistaja}'") == "t"))
        a.goto(BASE + "/")
        expect(a.locator("section.row h2").first).to_be_visible(timeout=10000)
        check("ei suosituksia keruun ollessa pois", a.locator("section.row h2", has_text="Sinulle").count() == 0)
        a.goto(BASE + "/asetukset?osio=yksityisyys")
        expect(a.locator("[data-keruu-pois]")).to_be_checked(timeout=10000)
        a.locator("[data-keruu-pois]").uncheck()
        check("keruu takaisin", odota(lambda: psql(f"select keruu_pois from yksityisyys where profile_id = '{omistaja}'") == "f"))
        a.locator("[data-poista-katseludata]").click()
        ikkuna = a.locator("dialog[data-poisto-ikkuna][open]")
        expect(ikkuna).to_be_visible(timeout=5000)
        check("ikkunassa määrät", "Omat arviot (1)" in ikkuna.inner_text() and "Ylläpidon tilastoihin tallennetut katselut (0)" in ikkuna.inner_text(),
              ikkuna.inner_text()[:300])
        check("oletuksena vain pakolliset", not ikkuna.locator("[data-poista-arviot]").is_checked() and not ikkuna.locator("[data-poista-kohdat]").is_checked())
        ikkuna.locator("[data-poista-kohdat]").check()
        check("valinnan seuraus kerrotaan", "Oma lista säilyy" in ikkuna.inner_text())
        ikkuna.locator("[data-poista-kohdat]").uncheck()
        ikkuna.locator("[data-poista-arviot]").check()
        shot(a, "v14_poistoikkuna")
        ikkuna.locator("[data-poista-vahvista]").click()
        expect(a.locator(".toast.shown")).to_contain_text("Katseludata poistettu", timeout=5000)
        check("arviot poistettu", odota(lambda: psql(f"select count(*) from arvio where profile_id = '{omistaja}'") == "0"))
        check("nollaus kirjattu", psql(f"select nollattu is not null from yksityisyys where profile_id = '{omistaja}'") == "t")
        a.goto(BASE + "/asetukset")
        a.locator("input[type='search']").first.fill("katseludata")
        check("haku löytää", a.locator("text=Poista katseludata, nollaa suositukset").count() >= 1)

        print("E4. Lapsiprofiili")
        libs = api(a, "GET", "/api/libraries")["json"]["libraries"]
        elokuvat = next(l["id"] for l in libs if l["name"] == "Elokuvat")
        r = api(a, "POST", "/api/profiles", {"name": "Pikku", "kind": "child", "maxRating": "7", "avatarColor": "#4caf50",
                                             "allowedLibraries": [elokuvat]})
        lapsi = r["json"]["id"]
        a.goto(BASE + "/asetukset?osio=perhe")
        rivi = a.locator("ul.profiles li", has_text="Pikku")
        expect(rivi).to_be_visible(timeout=10000)
        rivi.get_by_role("button", name="Muokkaa").click()
        lohko = a.locator("[data-lapsen-yksityisyys]")
        expect(lohko).to_be_visible(timeout=10000)
        expect(lohko.locator("[data-keruu-pois]")).to_be_enabled(timeout=10000)
        shot(a, "v14_lapsen_yksityisyys")
        lohko.locator("[data-keruu-pois]").check()
        check("pääprofiili kytki lapsen keruun pois", odota(lambda: psql(f"select keruu_pois from yksityisyys where profile_id = '{lapsi}'") == "t"))
        a.keyboard.press("Escape")
        r = api(a, "POST", "/api/session/profile", {"profileId": lapsi})
        check("lapsiprofiili valittu", r["status"] == 200, r)
        a.goto(BASE + "/asetukset?osio=yksityisyys")
        expect(a.locator("[data-yksityisyys-lapsi]")).to_be_visible(timeout=10000)
        check("lapsi näkee tilan muttei muuta", a.locator("[data-keruu-pois]").is_checked() and a.locator("[data-keruu-pois]").is_disabled()
              and a.locator("[data-poista-katseludata]").count() == 0)

        print("E5. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ph = pctx.new_page()
        ph.goto(BASE + "/asetukset?osio=yksityisyys")
        expect(ph.locator("[data-yksityisyys-info]")).to_be_visible(timeout=10000)
        check("osio mahtuu", ph.evaluate("document.documentElement.scrollWidth") <= 390)
        shot(ph, "v14_yksityisyys_puhelin")
        ph.goto(BASE + f"/kohde/{k3}")
        ph.locator("[data-pudotus-nappi='arvio']").click()
        expect(ph.locator("[data-arviointi]")).to_be_visible(timeout=10000)
        check("peukut mahtuvat", ph.evaluate("document.documentElement.scrollWidth") <= 390)
        shot(ph, "v14_kohde_puhelin")

        virheet = [e for e in errors if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Arviot ja yksityisyys selaimessa OK")


if __name__ == "__main__":
    main()
