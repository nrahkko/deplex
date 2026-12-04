#!/usr/bin/env python3
"""Vikailmoitukset selaimessa (beta.12): Playwright + Chromium paikallista testipinoa vastaan.

Ajetaan puhtaaseen tietokantaan (aja_testit.sh). Käy läpi käyttäjälle näkyvän osan, jota
rajapintatesti (ilmoitus_testi.py) ei näe:

  B1. käyttäjävalikon ylin kohta "Ilmoita bugi", tyhjän lomakkeen esto, "Näytä mitä liitetään",
      lähetys ja kiitosnäkymä; rivi tietokannassa (lähde valikko, sivu /)
  B2. elokuvasoitin: ötökkä heti tekstitysvalinnan vasemmalla puolella, vihje hiiren alla,
      painallus pysäyttää videon ja sulkee kokoruututilan, soittimen näppäimet eivät ohjaa
      videota lomakkeessa kirjoitettaessa, soittimen tila mukana ilmoituksessa
  B3. suora TV: sama painike ja sama käytös, kanava ja lähde mukana ilmoituksessa
  B4. ylläpito: Asetukset → Vikailmoitukset, avointen määrä, tilan muutos ja muistiinpano
  B5. ei JavaScript-virheitä konsolissa

beta.13: valmiit valinnat avauspaikan mukaan (valikko, elokuva, suora TV), nuolinäppäimet
valintojen välillä, pelkkä valinta riittää (viestiksi valinnan nimi), valinta näkyy
ylläpitolistassa; soittimen tilannekuvassa puskurointikatkot ja pudonneet kuvat.

Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import json
import os
import re
import subprocess
import sys

from playwright.sync_api import expect, sync_playwright

# Ytimen versio Cargo.toml:sta (ei kovakoodattuna: beta.14 kaatoi testin, joka odotti beta.13:a).
VERSION = re.search(r'^version = "([^"]+)"', open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "Cargo.toml"), encoding="utf-8").read(), re.M).group(1)

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []
NOTES = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"))


def psql(sql):
    out = subprocess.run(["su", "postgres", "-c", f"psql -d media -At -c \"{sql}\""], capture_output=True, text=True)
    return out.stdout.strip()


def last_report():
    raw = psql("select row_to_json(r) from (select client_kind, page, item_id, app_version, message, context, category "
               "from bug_report order by created_at desc limit 1) r")
    return json.loads(raw) if raw else {}


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def video_state(page):
    return page.evaluate("(() => { const v = document.querySelector('video');"
                         " return { t: v ? v.currentTime : -1, paused: v ? v.paused : null, fs: !!document.fullscreenElement }; })()")


def bug_button_beside_subs(page):
    """Ötökkä on tekstitysvalinnan välittömästi edeltävä painike."""
    return page.evaluate("(() => { const s = document.querySelector('button[data-menu=subs]');"
                         " const p = s && s.previousElementSibling;"
                         " return !!p && p.matches('button.tipped') && p.getAttribute('aria-label') === 'Ilmoita bugi'; })()")


def tip_opacity(page):
    return page.evaluate("getComputedStyle(document.querySelector('button.tipped'), '::after').opacity")


def player_flow(page, kind, shot_prefix, expected_first, category_label, text=None):
    """Yhteinen soitinosuus: painikkeen paikka, vihje, kokoruutu, pysäytys, näppäimet, valinta, lähetys."""
    page.mouse.move(700, 450)
    page.wait_for_timeout(300)
    check(f"{kind}: ötökkä heti tekstitysvalinnan vasemmalla puolella", bug_button_beside_subs(page))
    bug = page.locator("button.tipped[aria-label='Ilmoita bugi']")
    check(f"{kind}: vihje piilossa ennen hiirtä", tip_opacity(page) == "0", tip_opacity(page))
    bug.hover()
    page.wait_for_timeout(350)
    check(f"{kind}: vihje \"Ilmoita bugi\" näkyy hiiren alla", tip_opacity(page) == "1", tip_opacity(page))
    shot(page, f"{shot_prefix}-vihje")

    # Kokoruutu, jos testiselain sallii sen (Chromium headless yleensä sallii).
    page.keyboard.press("f")
    page.wait_for_timeout(500)
    fs_before = video_state(page)["fs"]
    if not fs_before:
        NOTES.append(f"{kind}: kokoruututila ei avautunut testiselaimessa, sulkeutumista ei todennettu")
    page.mouse.move(700, 450)
    page.wait_for_timeout(300)
    before = video_state(page)
    check(f"{kind}: video toistuu ennen painallusta", before["paused"] is False, before)
    bug.click()
    dlg = page.locator("dialog[open]")
    expect(dlg).to_be_visible(timeout=3000)
    page.wait_for_timeout(400)
    after = video_state(page)
    check(f"{kind}: painallus pysäyttää videon ja avaa lomakkeen", after["paused"] is True, after)
    if fs_before:
        check(f"{kind}: painallus sulkee kokoruututilan", after["fs"] is False, after)
    focused = page.evaluate("document.activeElement?.getAttribute('role') + '|' + document.activeElement?.textContent")
    check(f"{kind}: kohdistus ensimmäisessä valinnassa", focused == f"radio|{expected_first}", focused)
    chips = [c.strip() for c in dlg.locator("[role=radio]").all_inner_texts()]
    check(f"{kind}: valinnat soittimelle", category_label in chips and chips[0] == expected_first and chips[-1] == "Jokin muu", chips)

    # Soittimen pikanäppäimet (välilyönti, j, k, f, nuolet) eivät saa ohjata videota.
    dlg.locator("textarea").click()
    t0 = video_state(page)["t"]
    page.keyboard.type(" jkf ")
    page.keyboard.press("ArrowRight")
    page.keyboard.press("ArrowLeft")
    page.wait_for_timeout(600)
    st = video_state(page)
    check(f"{kind}: kirjoittaminen ei ohjaa videota", st["paused"] is True and abs(st["t"] - t0) < 0.5 and not st["fs"], (t0, st))
    field = dlg.locator("textarea")
    check(f"{kind}: kirjoitetut merkit tekstikentässä", field.input_value() == " jkf ", repr(field.input_value()))
    field.fill(text or "")
    dlg.get_by_role("radio", name=category_label).click()
    check(f"{kind}: valinta merkitty", dlg.get_by_role("radio", name=category_label).get_attribute("aria-checked") == "true")
    shot(page, f"{shot_prefix}-lomake")
    dlg.get_by_role("button", name="Lähetä").click()
    expect(dlg.get_by_text("Kiitos! Ilmoitus on vastaanotettu.")).to_be_visible(timeout=5000)
    dlg.get_by_role("button", name="Sulje").click()
    expect(page.locator("dialog[open]")).to_have_count(0)
    return last_report()


def main():
    console_errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx = browser.new_context(viewport={"width": 1440, "height": 900}, locale="fi-FI", device_scale_factor=1,
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and console_errors.append(f"{m.text} @ {(m.location or {}).get('url', '')}"))
        page.on("pageerror", lambda e: console_errors.append(str(e)))

        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")  # J3: suoraan OIDC-kirjautumiseen (etusivu ohjaa asennukseen tai kirjautumissivulle)
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        page.wait_for_timeout(600)

        print("B1. Käyttäjävalikko")
        page.locator("header button.who").click()
        items = [x.strip() for x in page.locator(".profile .menu [role=menuitem]").all_inner_texts()]
        check("\"Ilmoita bugi\" on käyttäjävalikon ylin kohta", bool(items) and items[0] == "Ilmoita bugi", items)
        icon = page.locator(".profile .menu button.bug svg").count()
        check("kohdassa ötökkäkuvake", icon == 1, icon)
        shot(page, "B1-valikko")
        page.locator(".profile .menu button.bug").click()
        dlg = page.locator("dialog[open]")
        expect(dlg).to_be_visible(timeout=3000)
        check("lomakkeen otsikko", dlg.locator("h2").inner_text() == "Ilmoita bugista tai viasta", dlg.locator("h2").inner_text())
        check("tekniset tiedot liitetään oletuksena", dlg.locator("input[type=checkbox]").is_checked())
        chips = [c.strip() for c in dlg.locator("[role=radio]").all_inner_texts()]
        check("valikon valinnat", chips == ["Sivu kaatuu tai jumittuu", "Hidas tai ei reagoi", "Jotain puuttuu",
                                            "Kirjautuminen, profiili tai PIN", "Jokin muu"], chips)
        focused = page.evaluate("document.activeElement?.textContent")
        check("kohdistus ensimmäisessä valinnassa", focused == "Sivu kaatuu tai jumittuu", focused)
        page.keyboard.press("ArrowRight")
        page.keyboard.press("ArrowRight")
        focused = page.evaluate("document.activeElement?.textContent")
        check("nuolet siirtävät valinnasta toiseen", focused == "Jotain puuttuu", focused)
        n0 = psql("select count(*) from bug_report")
        dlg.get_by_role("button", name="Lähetä").click()
        expect(dlg.get_by_role("alert")).to_have_text("Valitse vaihtoehto tai kirjoita, mitä tapahtui.")
        check("tyhjää ilmoitusta ei lähetetä", psql("select count(*) from bug_report") == n0, n0)
        focused = page.evaluate("document.activeElement?.textContent")
        check("virheen jälkeen kohdistus valintoihin", focused == "Sivu kaatuu tai jumittuu", focused)
        page.keyboard.press("ArrowRight")
        page.keyboard.press("ArrowRight")
        page.keyboard.press("Enter")
        check("Enter valitsee", dlg.get_by_role("radio", name="Jotain puuttuu").get_attribute("aria-checked") == "true")
        check("valinnan selite ja valinnainen lisäkenttä", dlg.locator(".pick .hint").inner_text().startswith("Elokuva, jakso")
              and dlg.locator("label.field > span").inner_text() == "Kerro lisää (valinnainen)",
              (dlg.locator(".pick .hint").inner_text(), dlg.locator("label.field > span").inner_text()))
        dlg.locator("textarea").fill("Kotinäkymän rivi ei latautunut.")
        check("merkkilaskuri", dlg.locator(".counter").inner_text() == "31 / 2000", dlg.locator(".counter").inner_text())
        dlg.get_by_text("Näytä mitä liitetään").click()
        # Esikatselu täyttyy details-elementin toggle-tapahtumassa, eli heti klikkauksen jälkeen.
        page.wait_for_function("() => (document.querySelector('dialog[open] pre')?.textContent || '').trim().startsWith('{')", timeout=3000)
        pre = json.loads(dlg.locator("pre").inner_text())
        ctxd = pre.get("context", {})
        check("esikatselu: valinta, sivu, lähde, versio ja laite", pre.get("category") == "puuttuu" and pre.get("page") == "/"
              and ctxd.get("lahde") == "valikko" and ctxd.get("versio") == VERSION and "varisyvyys" in (ctxd.get("laite") or {}), pre)
        leaks = [k for k in ("csrf", "password", "salasana", "cookie", "token") if k in json.dumps(pre).lower()]
        check("esikatselussa ei salaisuuksia", not leaks, leaks)
        shot(page, "B1-lomake")
        dlg.get_by_role("button", name="Lähetä").click()
        expect(dlg.get_by_text("Kiitos! Ilmoitus on vastaanotettu.")).to_be_visible(timeout=5000)
        shot(page, "B1-kiitos")
        page.keyboard.press("Escape")
        expect(page.locator("dialog[open]")).to_have_count(0)
        r = last_report()
        check("rivi tietokannassa: selain, valinta, oma teksti, sivu /, lähde valikko, versio, palvelinkuva",
              r.get("client_kind") == "selain" and r.get("category") == "puuttuu" and r.get("message") == "Kotinäkymän rivi ei latautunut."
              and r.get("page") == "/" and r.get("context", {}).get("lahde") == "valikko" and r.get("app_version") == VERSION
              and len((r.get("context", {}).get("palvelin") or {}).get("kuorma") or []) == 3, r)

        print("B2. Elokuvasoitin")
        page.locator("header nav a", has_text="Elokuvat").click()
        expect(page.locator("h1", has_text="Elokuvat")).to_be_visible()
        page.wait_for_timeout(500)
        page.locator(".grid a.poster", has_text="Revontulten yö").click()
        expect(page.locator("h1#otsikko")).to_be_visible()
        page.get_by_role("link", name="Katso").first.click()
        page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentTime > 1.2 && !v.paused; }", timeout=15000)
        movie_path = page.evaluate("location.pathname")
        r = player_flow(page, "elokuva", "B2", "Toisto ei käynnisty", "Pätkii tai jää lataamaan")
        soitin = r.get("context", {}).get("soitin") or {}
        check("pelkkä valinta riittää: viestinä valinnan nimi", r.get("category") == "patkii" and r.get("message") == "Pätkii tai jää lataamaan", r)
        check("soittimen mittarit: puskurointikatkot ja pudonneet kuvat", soitin.get("katkoja") == 0 and "katkot_yht_s" in soitin
              and isinstance(soitin.get("pudonneet_kuvat"), int) and soitin.get("kuvia", 0) > 0, soitin)
        check("ilmoituksessa sivu ja kohde", r.get("page") == movie_path and r.get("item_id") and movie_path.endswith(r["item_id"]),
              (movie_path, r.get("page"), r.get("item_id")))
        check("soittimen tila mukana (toistossa, kohta, tapa)", r.get("context", {}).get("lahde") == "elokuva"
              and soitin.get("toistossa") is True and soitin.get("kohta_s", 0) >= 1 and soitin.get("tapa"), soitin)
        check("äänen tila mukana (beta.43.5): ei mykistetty, voimakkuus prosentteina", soitin.get("mykistetty") is False
              and isinstance(soitin.get("aanenvoimakkuus_pros"), int) and 0 <= soitin["aanenvoimakkuus_pros"] <= 100, soitin)
        page.keyboard.press("Escape")
        page.wait_for_url(BASE + "/kohde/**", timeout=5000)

        print("B3. Suora TV")
        page.locator("header nav a", has_text="Suora TV").click()
        expect(page.locator("h1", has_text="Suora TV")).to_be_visible()
        page.wait_for_timeout(900)
        page.locator("ol.channels a.band").first.click()
        page.wait_for_url(BASE + "/tv/**", timeout=5000)
        page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentTime > 1 && !v.paused; }", timeout=30000)
        tv_path = page.evaluate("location.pathname")
        r = player_flow(page, "suora TV", "B3", "Toisto ei käynnisty", "Kanava tai ohjelmaopas", text="Testi: suora TV pysähtyi.")
        soitin = r.get("context", {}).get("soitin") or {}
        check("suora TV: valinta ja oma teksti", r.get("category") == "kanava" and r.get("message") == "Testi: suora TV pysähtyi.", r)
        check("ilmoituksessa kanava ja lähde", r.get("page") == tv_path and r.get("context", {}).get("lahde") == "suora"
              and (soitin.get("kanava") or {}).get("nimi") == "Yle TV1" and soitin.get("lahde"), (r.get("page"), soitin))
        check("suora TV: äänen tila mukana", soitin.get("mykistetty") is False and isinstance(soitin.get("aanenvoimakkuus_pros"), int), soitin)
        page.keyboard.press("Escape")
        page.wait_for_url(BASE + "/tv**", timeout=5000)

        print("B4. Ylläpito")
        page.goto(BASE + "/yllapito?osio=tehtavat")  # beta.59: Ylläpito → Tehtävät
        sec = page.locator("section[aria-labelledby=vikailmoitukset]")
        expect(sec).to_be_visible(timeout=5000)
        page.wait_for_timeout(600)
        check("avoimia 3", sec.locator("h2 .count").inner_text() == "3", sec.locator("h2 .count").inner_text())
        check("lista: 3 ilmoitusta, uusin ensin", sec.locator("li.report").count() == 3
              and "suora TV" in sec.locator("li.report .message").first.inner_text(), sec.locator("li.report .message").all_inner_texts())
        tags = sec.locator("li.report .cat").all_inner_texts()
        check("lista: valinnat näkyvät", tags == ["Kanava tai ohjelmaopas", "Pätkii tai jää lataamaan", "Jotain puuttuu"], tags)
        sec.scroll_into_view_if_needed()
        shot(page, "B4-yllapito")
        first = sec.locator("li.report").first
        first.locator("input").fill("Toistettu, korjaus tulossa.")
        first.get_by_role("button", name="Korjattu").click()
        page.wait_for_timeout(800)
        check("Korjattu poistuu avoimista", sec.locator("li.report").count() == 2 and sec.locator("h2 .count").inner_text() == "2",
              (sec.locator("li.report").count(), sec.locator("h2 .count").inner_text()))
        row = psql("select status || '|' || note from bug_report where status <> 'uusi'")
        check("tila ja muistiinpano tietokannassa", row == "korjattu|Toistettu, korjaus tulossa.", row)
        sec.get_by_role("radio", name="Kaikki").click()
        page.wait_for_timeout(600)
        check("Kaikki näyttää myös korjatun", sec.locator("li.report").count() == 3 and sec.locator("li.report.st-korjattu").count() == 1)
        shot(page, "B4-kaikki")

        print("B6. Kehitysidea (0.10.0)")
        page.goto(BASE + "/")
        page.locator("header button.who").click()
        page.locator("[data-valikko-idea]").click()
        lomake = page.locator("form[data-lomake=idea]")
        expect(lomake).to_be_visible()
        check("idealomakkeessa ei teknisiä tietoja", lomake.locator(".attach").count() == 0)
        lomake.locator("button[type=submit]").click()
        check("tyhjä idea: virhe", page.get_by_text("Kirjoita ensin ideasi").is_visible())
        lomake.locator("[data-valinta=suora_tv]").click()
        lomake.locator("textarea").fill("Kanaville oma järjestys")
        shot(page, "B6-idea")
        lomake.locator("button[type=submit]").click()
        expect(page.get_by_text("Kiitos ideasta!")).to_be_visible()
        page.keyboard.press("Escape")
        row = psql("select kind, category, message from bug_report order by created_at desc limit 1")
        check("idea tallessa", row == "idea|suora_tv|Kanaville oma järjestys", row)

        print("B7. Ideat ylläpidossa ja välitys kehittäjille")
        page.goto(BASE + "/yllapito?osio=tehtavat")
        page.locator("[data-laji=idea]").click()
        idea = page.locator("li[data-ilmoitus=idea]")
        expect(idea).to_have_count(1)
        # GitHubia ei avata testissä: window.open talteen.
        page.evaluate("window.__avattu = []; window.open = (u) => { window.__avattu.push(u); return null; }")
        idea.locator("[data-valita]").click()
        dlg = page.locator("dialog[data-valitys]")
        expect(dlg).to_be_visible()
        check("esikatselussa otsikko ja aihe", "[Idea] Kanaville oma järjestys" in dlg.inner_text() and "Live TV" in dlg.inner_text(), dlg.inner_text())
        shot(page, "B7-valitys")
        dlg.locator("[data-avaa-github]").click()
        avattu = [u for u in page.evaluate("window.__avattu") if isinstance(u, str)]
        check("GitHub-lomake avattiin", len(avattu) == 1 and avattu[0].startswith("https://github.com/nrahkko/deplex/issues/new?template=idea.yml"), avattu)
        expect(idea.locator("[data-valitetty]")).to_be_visible()
        check("merkitty lähetetyksi", True)

        browser.close()

    serious = [e for e in console_errors if "favicon" not in e and "401" not in e and "403" not in e and "409" not in e]
    check("B5. ei JavaScript-virheitä konsolissa", not serious, serious[:5])
    print()
    for n in NOTES:
        print("  HUOM " + n)
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Vikailmoitusten selaintestit läpi.")


if __name__ == "__main__":
    main()
