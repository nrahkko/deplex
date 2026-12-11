"""0.26.0: ääni- ja tekstitysvalikot kohdesivulla Katso-napin vieressä (kuten Media 1.16.2).

  K1. Elokuva, jossa kaksi ääniraitaa ja kaksi tekstitystä: valikot näkyvät (Oletus + raidat; tekstityksessä myös
      Ei tekstitystä), Tiedot-osiossa määrät
  K2. Valinta välittyy toistolle: Katso-linkki ?aani=2&teksti=-1 → toistopyynnössä audioIndex 2, subtitleIndex -1
  K3. Oletus: ei parametreja → toistopyynnössä ei raitavalintaa
  K4. Sarjan sivu: valikoissa katsottavaksi valitun jakson raidat, linkki jaksoon valintoineen
  K5. Virheellinen parametri ohitetaan (oletus)
  K6. Yksi ääniraita: äänivalikkoa ei näytetä
"""
import json
import os
import sys
import urllib.request

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402


def kaksi_aanta(item):
    """Testi-Jellyfin: jaksolle kaksi ääniraitaa (indeksit 1 ja 2)."""
    audio = [{"Codec": "aac", "Language": "fin", "DisplayTitle": "Suomi - AAC", "IsDefault": True, "Channels": 2},
             {"Codec": "aac", "Language": "sme", "DisplayTitle": "Pohjoissaame - AAC", "IsDefault": False, "Channels": 2}]
    req = urllib.request.Request("http://127.0.0.1:9200/_test/patch", data=json.dumps({"id": item, "fields": {"AudioOverride": audio}}).encode(),
                                 headers={"Content-Type": "application/json"}, method="POST")
    urllib.request.urlopen(req, timeout=5).read()


def toistopyynto(page, osoite):
    """Avaa toistosivun ja palauttaa ensimmäisen /api/playback/<id> -pyynnön rungon."""
    with page.expect_request(lambda r: r.method == "POST" and "/api/playback/" in r.url and "/report" not in r.url, timeout=20000) as req:
        page.goto(BASE + osoite)
    return req.value.post_data_json or {}


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        libs = page.evaluate("async () => (await (await fetch('/api/libraries')).json()).libraries")
        elokuvat = next(l["id"] for l in libs if l["name"] == "Elokuvat")
        sarjat = next(l["id"] for l in libs if l["name"] == "Sarjat")
        kohteet = page.evaluate(f"async () => (await (await fetch('/api/items?parentId={elokuvat}&type=movie&limit=200')).json()).items")
        tiedot = page.evaluate("async (ids) => Promise.all(ids.map(async i => (await fetch('/api/items/' + i)).json()))", [k["id"] for k in kohteet])
        moni = next(d for d in tiedot if d.get("media") and len(d["media"]["audio"]) >= 2 and len(d["media"]["subtitles"]) >= 2)
        yksi = next((d for d in tiedot if d.get("media") and len(d["media"]["audio"]) == 1), None)

        print("K1. Valikot elokuvan sivulla")
        page.goto(BASE + f"/kohde/{moni['id']}")
        aani = page.locator('select[data-raitavalinta="aani"]')
        teksti = page.locator('select[data-raitavalinta="teksti"]')
        expect(aani).to_be_visible(timeout=15000)
        a_vaihtoehdot = aani.locator("option").all_text_contents()
        t_vaihtoehdot = teksti.locator("option").all_text_contents()
        check("äänivalikossa Oletus + kaksi raitaa", len(a_vaihtoehdot) == 3 and a_vaihtoehdot[0] == "Oletus", a_vaihtoehdot)
        check("tekstitysvalikossa Oletus, Ei tekstitystä + kaksi", len(t_vaihtoehdot) == 4 and t_vaihtoehdot[1] == "Ei tekstitystä", t_vaihtoehdot)
        check("raitojen arvot ovat Jellyfin-indeksejä", aani.locator("option").evaluate_all("o => o.map(x => x.value)") == ["", "1", "2"])
        maara = page.locator('[data-raitamaara="aani"]').text_content().strip()
        check("Tiedot: ääniraitojen määrä", maara == "2 raitaa", maara)
        check("Tiedot: tekstitysten määrä", page.locator('[data-raitamaara="teksti"]').text_content().strip() == "2 tekstitystä")
        shot(page, "kohdevalinta_valikot")

        print("K2. Valinta toistolle")
        aani.select_option("2")
        teksti.select_option("-1")
        href = page.locator(".actions a.btn.primary").get_attribute("href")
        check("Katso-linkissä valinnat", href == f"/katso/{moni['id']}?aani=2&teksti=-1", href)
        with page.expect_request(lambda r: r.method == "POST" and f"/api/playback/{moni['id']}" in r.url, timeout=20000) as req:
            page.locator(".actions a.btn.primary").click()
        body = req.value.post_data_json
        check("toistopyynnössä audioIndex 2 ja subtitleIndex -1", body.get("audioIndex") == 2 and body.get("subtitleIndex") == -1, body)

        print("K3. Oletus")
        body = toistopyynto(page, f"/katso/{moni['id']}")
        check("ilman valintaa ei raitoja pyynnössä", "audioIndex" not in body and "subtitleIndex" not in body, body)

        print("K4. Sarjan sivu")
        sarjalista = page.evaluate(f"async () => (await (await fetch('/api/items?parentId={sarjat}&type=series')).json()).items")
        sid = next(s["id"] for s in sarjalista if s["name"] == "Tunturin tarinat")
        page.goto(BASE + f"/kohde/{sid}")
        expect(page.locator(".actions a.btn.primary")).to_be_visible(timeout=15000)
        katso = page.locator(".actions a.btn.primary").get_attribute("href")
        jakso = katso.split("/katso/")[1].split("?")[0]
        page.wait_for_timeout(1000)
        check("jakson yksi ääniraita: ei äänivalikkoa", page.locator('select[data-raitavalinta="aani"]').count() == 0)
        kaksi_aanta(jakso)
        page.reload()
        jtiedot = page.evaluate("async (i) => (await fetch('/api/items/' + i)).json()", jakso)
        if len(jtiedot["media"]["audio"]) >= 2:
            expect(page.locator('select[data-raitavalinta="aani"]')).to_be_visible(timeout=10000)
            page.locator('select[data-raitavalinta="aani"]').select_option("1")
            href = page.locator(".actions a.btn.primary").get_attribute("href")
            check("sarjan Katso-linkki jaksoon äänivalinnalla", href == f"/katso/{jakso}?aani=1", href)
        else:
            page.wait_for_timeout(1500)
            check("jakson yksi ääniraita: ei äänivalikkoa", page.locator('select[data-raitavalinta="aani"]').count() == 0)
        n_teksti = len(jtiedot["media"]["subtitles"])
        page.wait_for_timeout(500)
        check("tekstitysvalikko jakson raitojen mukaan", (page.locator('select[data-raitavalinta="teksti"]').count() == 1) == (n_teksti >= 1), n_teksti)

        print("K5. Virheellinen parametri")
        body = toistopyynto(page, f"/katso/{moni['id']}?aani=abc&teksti=99999")
        check("virheelliset parametrit ohitetaan", "audioIndex" not in body and "subtitleIndex" not in body, body)

        if yksi:
            print("K6. Yksi ääniraita")
            page.goto(BASE + f"/kohde/{yksi['id']}")
            expect(page.locator(".actions a.btn.primary")).to_be_visible(timeout=15000)
            page.wait_for_timeout(500)
            check("ei äänivalikkoa yhdellä raidalla", page.locator('select[data-raitavalinta="aani"]').count() == 0)

        odottamattomat = [e for e in errors if "favicon" not in e]
        check("ei konsolivirheitä", not odottamattomat, odottamattomat[:5])
        browser.close()
    print(f"\n{'Kohdesivun raitavalinta toimii.' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
