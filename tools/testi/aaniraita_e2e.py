"""Ääniraidat selaimessa (beta.43.3, päätös 7.11.2026: Foundationin kuvailutulkkaus).

  E1. Kuvailutulkattu oletus + tavallinen + kommenttiraita: soitin aloittaa tavallisella raidalla, valikossa
      "englanti – kuvailutulkkaus" ja "englanti – kommenttiraita"; kuvailutulkkauksen valinta näyttää merkinnän
  E2. Vain kuvailutulkattu raita: soittimen yläpalkissa "Vain kuvailutulkattu ääni"; kohdesivun tiedoissa merkintä
  E3. Ei suomea eikä englantia (beta.43.4): ilmoitus ja tekstityshaku. E4. Asetukset: kaksi kieltä.
  E5. Mykistetty toiston alussa (beta.43.5, Siilo-ilmoitus): vihje + Palauta ääni; E6. lähes nollavoimakkuus;
  E7. tavallinen äänenvoimakkuus ja käyttäjän oma mykistys toiston aikana: ei vihjettä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import json
import os
import sys
import urllib.request

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

JF = "http://127.0.0.1:9200"


def patch(item, audio):
    req = urllib.request.Request(JF + "/_test/patch", data=json.dumps({"id": item, "fields": {"AudioOverride": audio}}).encode(),
                                 headers={"Content-Type": "application/json"}, method="POST")
    urllib.request.urlopen(req, timeout=5).read()


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        libs = page.evaluate("async () => (await (await fetch('/api/libraries')).json()).libraries")
        elokuvat = next(l["id"] for l in libs if l["name"] == "Elokuvat")
        items = page.evaluate(f"async () => (await (await fetch('/api/items?parentId={elokuvat}&type=movie&sort=name')).json()).items")
        mid = next(i["id"] for i in items if i["name"] == "Aikuisten elokuva")

        print("E1. Kolme raitaa, oletuksena kuvailutulkkaus")
        patch(mid, [
            {"Codec": "eac3", "Language": "eng", "Title": "Descriptive", "DisplayTitle": "Descriptive - English - EAC3 - 5.1", "IsDefault": True, "Channels": 6},
            {"Codec": "eac3", "Language": "eng", "DisplayTitle": "English - EAC3 - 5.1", "IsDefault": False, "Channels": 6},
            {"Codec": "aac", "Language": "eng", "Title": "Commentary", "DisplayTitle": "Commentary - English - AAC - Stereo", "IsDefault": False, "Channels": 2},
        ])
        page.goto(BASE + f"/katso/{mid}")
        nappi = page.locator('button[data-menu="audio"]')
        expect(nappi).to_be_visible(timeout=15000)
        check("ei kuvailutulkkausmerkintää tavallisella raidalla", page.locator("[data-kuvailu]").count() == 0)
        nappi.click()
        valikko = page.locator('.menu[role="menu"] button[role="menuitemradio"]')
        expect(valikko.first).to_be_visible(timeout=5000)
        nimet = [x.strip() for x in valikko.all_text_contents()]
        valittu = page.locator('.menu[role="menu"] button[aria-checked="true"]').text_content().strip()
        check("valikossa kuvailutulkkaus ja kommenttiraita", any("kuvailutulkkaus" in n for n in nimet) and any("kommenttiraita" in n for n in nimet), nimet)
        check("valittuna tavallinen raita", "kuvailutulkkaus" not in valittu and "kommenttiraita" not in valittu, valittu)
        shot(page, "aaniraita_valikko")
        valikko.filter(has_text="kuvailutulkkaus").click()
        expect(page.locator("[data-kuvailu]")).to_be_visible(timeout=15000)
        check("merkintä: kuvailutulkkaus", "kuvailutulkkaus" in page.locator("[data-kuvailu]").text_content(), page.locator("[data-kuvailu]").text_content())

        print("E2. Vain kuvailutulkattu raita")
        patch(mid, [{"Codec": "eac3", "Language": "eng", "Title": "Descriptive", "DisplayTitle": "Descriptive - English - EAC3 - 5.1", "IsDefault": True, "Channels": 6}])
        page.goto(BASE + f"/katso/{mid}")
        expect(page.locator("[data-kuvailu]")).to_have_text("Vain kuvailutulkattu ääni", timeout=15000)
        check("ääniraitavalikkoa ei ole yhdellä raidalla", page.locator('button[data-menu="audio"]').count() == 0)
        shot(page, "aaniraita_vain_kuvailu")
        page.goto(BASE + f"/kohde/{mid}")
        expect(page.locator('.track[data-laji="descriptive"]')).to_be_visible(timeout=10000)
        check("kohdesivu: englanti – kuvailutulkkaus", "kuvailutulkkaus" in page.locator('.track[data-laji="descriptive"]').text_content())

        print("E3. Ei suomea eikä englantia (beta.43.4): ilmoitus ja tekstityshaku")
        # 0.41.0: oletus on tiedoston oma raita; ilmoitus tulee, kun profiili toivoo kieliä (suomi → englanti).
        page.evaluate("""async () => {
            const me = await (await fetch('/api/me')).json();
            const s = await (await fetch('/api/me/soitin')).json();
            const r = await fetch('/api/me/soitin', { method: 'PUT', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': me.csrf },
                body: JSON.stringify({ ...s, audioLanguage: 'fin', audioLanguage2: 'eng' }) });
            if (!r.ok) throw new Error('soitin ' + r.status);
        }""")
        patch(mid, [{"Codec": "eac3", "Language": "por", "DisplayTitle": "Portuguese - EAC3 - 5.1", "IsDefault": True, "Channels": 6},
                    {"Codec": "aac", "Language": "spa", "DisplayTitle": "Spanish - AAC", "IsDefault": False, "Channels": 2}])
        page.goto(BASE + f"/katso/{mid}")
        ilmo = page.locator("[data-aani-ilmoitus]")
        expect(ilmo).to_be_visible(timeout=15000)
        check("ilmoitus kertoo kielen ja toivotut kielet", "portugali" in ilmo.text_content() and "suomi" in ilmo.text_content().lower(), ilmo.text_content())
        nappi = page.locator("[data-hae-tekstitys]")
        check("Hae tekstitys -painike (ei suomenkielistä tekstitystä)", nappi.count() == 1, ilmo.text_content())
        shot(page, "aaniraita_ilmoitus")
        if nappi.count():
            nappi.click()
            expect(page.locator("dialog[open]")).to_be_visible(timeout=8000)
            check("tekstityshaku avautui", True)
            shot(page, "aaniraita_tekstityshaku")

        print("E5. Mykistetty toiston alussa (beta.43.5): vihje ja Palauta ääni")
        patch(mid, None)
        toistuu = "() => { const v = document.querySelector('video'); return v && v.currentTime > 0.5 && !v.paused; }"
        page.evaluate("localStorage.setItem('media.aani', JSON.stringify({ volume: 0.7, muted: true }))")
        page.goto(BASE + f"/katso/{mid}")
        vihje = page.locator("[data-mykistys-vihje]")
        expect(vihje).to_be_visible(timeout=20000)
        check("vihje: mykistetty", vihje.get_attribute("data-mykistys-vihje") == "muted" and "mykistetty" in vihje.text_content(), vihje.text_content())
        check("video on mykistetty", page.evaluate("document.querySelector('video').muted") is True)
        shot(page, "aani_mykistys_vihje")
        page.locator("[data-palauta-aani]").click()
        expect(vihje).to_have_count(0, timeout=3000)
        tila = page.evaluate("(() => { const v = document.querySelector('video'); return { m: v.muted, vol: v.volume, tallennus: JSON.parse(localStorage.getItem('media.aani')) }; })()")
        check("Palauta ääni: mykistys pois, voimakkuus ennallaan, tallennettu", tila["m"] is False and abs(tila["vol"] - 0.7) < 0.01 and tila["tallennus"]["muted"] is False, tila)

        print("E6. Lähes nollavoimakkuus")
        # J7: soitin tallentaa äänenvoimakkuuden poistuessaan; ensin pois soittimesta, sitten asetus (muuten kilpatilanne).
        page.goto(BASE + "/asetukset")
        page.wait_for_load_state("networkidle")
        page.evaluate("localStorage.setItem('media.aani', JSON.stringify({ volume: 0.01, muted: false }))")
        page.goto(BASE + f"/katso/{mid}")
        expect(vihje).to_be_visible(timeout=20000)
        check("vihje: lähes nollassa", vihje.get_attribute("data-mykistys-vihje") == "low" and "lähes nollassa" in vihje.text_content(), vihje.text_content())
        page.locator("[data-palauta-aani]").click()
        expect(vihje).to_have_count(0, timeout=3000)
        vol = page.evaluate("document.querySelector('video').volume")
        check("Palauta ääni nostaa voimakkuuden 80 %:iin", abs(vol - 0.8) < 0.01, vol)

        print("E7. Tavallinen voimakkuus ja oma mykistys toiston aikana: ei vihjettä")
        # J7: soitin tallentaa äänenvoimakkuuden poistuessaan; ensin pois soittimesta, sitten asetus (muuten kilpatilanne).
        page.goto(BASE + "/asetukset")
        page.wait_for_load_state("networkidle")
        page.evaluate("localStorage.setItem('media.aani', JSON.stringify({ volume: 0.8, muted: false }))")
        page.goto(BASE + f"/katso/{mid}")
        page.wait_for_function(toistuu, timeout=20000)
        page.wait_for_timeout(500)
        check("ei vihjettä tavallisella voimakkuudella", vihje.count() == 0)
        page.evaluate("document.querySelector('video').muted = true")
        page.wait_for_timeout(1000)
        check("ei vihjettä käyttäjän omasta mykistyksestä", vihje.count() == 0)
        page.evaluate("localStorage.removeItem('media.aani')")

        print("E4. Asetukset: kaksi kieltä")
        page.goto(BASE + "/asetukset?osio=soitin")
        expect(page.locator("[data-aani2]")).to_be_visible(timeout=10000)
        check("asetettu suomi → englanti", page.locator("[data-aani]").input_value() == "fin" and page.locator("[data-aani2]").input_value() == "eng",
              (page.locator("[data-aani]").input_value(), page.locator("[data-aani2]").input_value()))
        shot(page, "aaniraita_asetukset")

        patch(mid, None)
        check("ei JS-virheitä", not [e for e in errors if "favicon" not in e and "401 (Unauthorized)" not in e], errors[:3])
        browser.close()
    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Ääniraidat selaimessa toimivat.")


if __name__ == "__main__":
    main()
