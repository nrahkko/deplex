#!/usr/bin/env python3
"""Mainosten ja alkutunnusten ohitus soittimessa (beta.46, päätös 7.11.2026, P-MAINOS A).

  S1. Tallenne, jonka mainoskatko on 2–9,5 s: aikajanalla merkintä; katkon alkaessa Ohita mainos -painike,
      painallus siirtää katkon loppuun
  S2. Asetukset → Mediasoitin → Mainokset: Ohita itsestään → katko ohitetaan itsestään, ilmoitus "Mainos ohitettu"
      ja Peru palaa katkon alkuun eikä ohita samaa uudelleen
  S3. Elokuvan alkutunnus (Jellyfinin segmentti 0–6 s): Ohita alkutunnus -painike; asetus Ei mitään → ei painiketta
  S4. Ei JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import json
import os
import sys
import urllib.request

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
JF = "http://127.0.0.1:9200"
KANSIO = os.environ.get("DEPLEX_MAINOKSET") or os.path.join(os.environ.get("LOKI", "/tmp/media-testi"), "mainokset")
T = 10_000_000


def jf_post(path, body):
    req = urllib.request.Request(JF + path, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"}, method="POST")
    return json.loads(urllib.request.urlopen(req, timeout=5).read() or b"{}")


def aika(page):
    return page.evaluate("() => document.querySelector('video')?.currentTime ?? -1")


def soitin(page, **muutos):
    page.evaluate("""async (m) => {
        const p = await (await fetch('/api/me/soitin')).json();
        const me = await (await fetch('/api/me')).json();
        delete p.options; delete p.subtitleSize;
        await fetch('/api/me/soitin', { method: 'PUT', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': me.csrf },
                                        body: JSON.stringify({ ...p, ...m }) });
    }""", muutos)


def main():
    os.makedirs(KANSIO, exist_ok=True)
    rel = "Other/Mainoselokuva/Mainoselokuva 2026_11_07_21_00_00.ts"
    rid = jf_post("/_test/livetv/recording", {"name": "Mainoselokuva", "path": f"/tallenteet/{rel}"})["Id"]
    with open(os.path.join(KANSIO, hashlib.sha256(f"{rel}\n200000".encode()).hexdigest()[:32] + ".edl"), "w") as f:
        f.write("2.00\t9.50\t3\n")
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-segmentit-e2e", "Segmentit Selain", ["role-admin"])

        print("S1. Ohita mainos -painike")
        page.goto(BASE + f"/katso/{rid}?alusta=1")
        nappi = page.locator("button[data-ohita='mainos']")
        expect(nappi).to_be_visible(timeout=20000)
        check("painikkeen teksti", nappi.inner_text().strip() == "Ohita mainos", nappi.inner_text())
        check("aikajanalla katkon merkintä", page.locator(".segmentit .seg-mainos").count() == 1)
        t0 = aika(page)
        check("katko on käynnissä", 2.0 <= t0 < 9.5, t0)
        shot(page, "segmentit_ohita_mainos")
        nappi.click()
        page.wait_for_timeout(600)
        t1 = aika(page)
        check("painallus siirtää katkon loppuun", t1 >= 9.4, t1)
        expect(nappi).to_have_count(0)

        print("S2. Ohita itsestään")
        page.goto(BASE + "/asetukset?osio=soitin")
        page.locator("[data-ohita-mainokset] [data-arvo='skip']").click()
        expect(page.locator("[data-ohita-mainokset] [data-arvo='skip']")).to_have_attribute("aria-checked", "true")
        page.wait_for_load_state("networkidle")
        shot(page, "segmentit_asetukset")
        page.goto(BASE + f"/katso/{rid}?alusta=1")
        ilmo = page.locator("[data-ohitettu='mainos']")
        expect(ilmo).to_be_visible(timeout=20000)
        t2 = aika(page)
        check("ohitettiin itsestään, ilmoitus näkyy", t2 >= 9.4 and "Mainos ohitettu" in ilmo.inner_text(), (t2, ilmo.inner_text()))
        check("automaattitilassa ei painiketta", page.locator("button[data-ohita]").count() == 0)
        shot(page, "segmentit_ohitettu")
        page.locator("[data-peru-ohitus]").click()
        page.wait_for_timeout(1500)
        t3 = aika(page)
        check("Peru palaa katkon alkuun eikä ohita uudelleen", 1.5 <= t3 < 9.0, t3)

        print("S3. Alkutunnus")
        items = page.evaluate("async () => (await (await fetch('/api/items?type=movie&limit=50')).json()).items")
        mid = next(i["id"] for i in items if i["name"] == "Aikuisten elokuva")
        jf_post("/_test/segmentit", {"id": mid, "items": [{"Type": "Intro", "StartTicks": 0, "EndTicks": 6 * T}]})
        page.goto(BASE + f"/katso/{mid}?alusta=1")
        intro = page.locator("button[data-ohita='alkutunnus']")
        expect(intro).to_be_visible(timeout=20000)
        check("Ohita alkutunnus", intro.inner_text().strip() == "Ohita alkutunnus", intro.inner_text())
        intro.click()
        page.wait_for_timeout(600)
        check("alkutunnus ohitettu", aika(page) >= 5.9, aika(page))
        soitin(page, skipIntros="off")
        page.goto(BASE + f"/katso/{mid}?alusta=1")
        expect(page.locator("video")).to_be_attached(timeout=20000)
        page.wait_for_function("() => (document.querySelector('video')?.currentTime ?? 0) > 1.5", timeout=20000)
        check("asetus Ei mitään → ei painiketta", page.locator("button[data-ohita]").count() == 0)

        print("S4. Virheet")
        virheet = [e for e in errors if "favicon" not in e and "401 (Unauthorized)" not in e]
        check("ei JS-virheitä", not virheet, virheet[:3])
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Ohitukset soittimessa toimivat.")


if __name__ == "__main__":
    main()
