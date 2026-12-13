"""0.27.0: Asetukset → Tämä laite → Sovellukset: laitteen tunnistus ja latausehdotus (kuten Media 1.16.0).

  L1. Jokaiselle laitetyypille oikea ehdotus saman version julkaisusta (selaintunniste vaihdetaan)
  L2. Aina linkki julkaisusivulle, jolla ovat kaikki sovellukset
  L3. iPhone ja tuntematon laite: ei latausnappia, selitys
  L4. Asetusten haku löytää osion sanalla "windows"
"""
import os
import re
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu  # noqa: E402

UA = {
    "windows": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36",
    "mac": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15",
    "linux": "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36",
    "android": "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36",
    "android-tv": "Mozilla/5.0 (Linux; Android 12; BRAVIA 4K VH2 Build/STT1.211025.001) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36",
    "samsung-tv": "Mozilla/5.0 (SMART-TV; LINUX; Tizen 6.0) AppleWebKit/537.36 (KHTML, like Gecko) 76.0 TV Safari/537.36",
    "sailfish": "Mozilla/5.0 (Linux; Sailfish 5.0; Mobile; rv:91.0) Gecko/91.0 Firefox/91.0",
    "ios": "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1",
    "tuntematon": "Mozilla/5.0 (X11; CrOS x86_64 15000.0.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36",
}


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        versio = page.evaluate("async () => (await (await fetch('/api/config')).json()).version")
        tila = ctx.storage_state()
        odotus = {
            "windows": [f"deplex-desktop-{versio}-windows-x64-setup.exe"],
            "mac": [f"deplex-desktop-{versio}-macos-"],
            "linux": [f"deplex-desktop-{versio}-amd64.deb", f"deplex-desktop-{versio}-x86_64.AppImage"],
            "android": [f"deplex-mobile-{versio}.apk"],
            "android-tv": [f"deplex-tv-{versio}.apk"],
            "samsung-tv": [f"deplex-tv-samsung-{versio}.wgt"],
            "sailfish": [f"harbour-deplex-{versio}.aarch64.rpm", f"harbour-deplex-{versio}.armv7hl.rpm"],
        }
        print(f"L1–L3. Laitteet (palvelimen versio {versio})")
        for laite, ua in UA.items():
            c = browser.new_context(user_agent=ua, storage_state=tila, locale="fi-FI", extra_http_headers={"X-Real-Ip": "10.20.1.12"},
                                    viewport={"width": 1280, "height": 900}, has_touch=laite in ("ios", "android"))
            s = c.new_page()
            osio = s.locator("[data-sovelluslataus]")
            s.goto(BASE + "/asetukset?osio=laite&kohta=sovellukset")
            expect(osio).to_be_visible(timeout=15000)
            expect(osio).to_have_attribute("data-laite", laite if laite != "mac" else re.compile("^mac"), timeout=10000)
            linkit = osio.locator("[data-lataa]").evaluate_all("a => a.map(x => x.href)")
            if laite in odotus:
                ok = len(linkit) >= len(odotus[laite]) and all(any(o in l for l in linkit) for o in odotus[laite]) and \
                    all(l.startswith(f"https://github.com/nrahkko/deplex/releases/download/v{versio}/") for l in linkit)
                check(f"{laite}: ehdotus", ok, linkit)
            else:
                check(f"{laite}: ei latausnappia, selitys näkyy", not linkit and osio.locator("[data-ei-sovellusta]").is_visible(), linkit)
            kaikki = osio.locator("[data-kaikki-sovellukset]").get_attribute("href")
            check(f"{laite}: linkki kaikkiin sovelluksiin", kaikki == f"https://github.com/nrahkko/deplex/releases/tag/v{versio}", kaikki)
            c.close()

        print("L5. Yksi Sovellukset-kortti (0.33.1)")
        page.goto(BASE + "/asetukset?osio=laite&kohta=sovellukset")
        kortti = page.locator("[data-sovelluslataus]")
        expect(kortti).to_be_visible(timeout=15000)
        expect(kortti).not_to_have_attribute("data-laite", "", timeout=10000)
        otsikot = page.locator("main h2:visible").all_inner_texts()
        check("osassa yksi kortti nimeltä Sovellukset", otsikot == ["Sovellukset"], otsikot)
        ali = kortti.locator("h3").all_inner_texts()
        check("kortissa Tälle laitteelle ja Muut laitteet", len(ali) == 2 and ali[0].startswith("Tälle laitteelle") and ali[1] == "Muut laitteet", ali)
        check("selaimen asennus on kortin sisällä (tietokoneen Chromium)", kortti.locator("[data-asenna]").count() == 1
              and "Ilman latausta" in kortti.locator("[data-asenna]").inner_text(), kortti.inner_text()[:300])
        jarj = kortti.evaluate("""k => { const y = s => { const e = k.querySelector(s); return e ? e.getBoundingClientRect().top : -1; };
            return [y('[data-talle]'), y('[data-asenna]'), y('[data-muut]'), y('[data-kaikki-sovellukset]')]; }""")
        check("järjestys: tämä laite, selaimen asennus, muut laitteet, kaikki sovellukset", all(v >= 0 for v in jarj) and jarj == sorted(jarj), jarj)
        page.set_viewport_size({"width": 390, "height": 844})
        page.wait_for_timeout(300)
        check("ei vaakavieritystä puhelimen leveydellä", not page.evaluate("document.documentElement.scrollWidth > window.innerWidth + 1"))
        page.set_viewport_size({"width": 1280, "height": 900})
        page.goto(BASE + "/asetukset?osio=turvallisuus")
        expect(page.locator("section[aria-labelledby=tili]").last).to_be_visible(timeout=10000)
        tietoja = page.locator("main").inner_text()
        check("versiorivillä ei sanaa beta", f"Versio {versio}" in tietoja and f"Versio {versio}, beta" not in tietoja, [r for r in tietoja.splitlines() if "Versio" in r])

        print("L4. Haku")
        page.goto(BASE + "/asetukset")
        page.locator("[data-asetushaku]:visible").first.fill("windows")
        tulokset = page.locator("[data-hakutulokset]:visible li")
        expect(tulokset.first).to_be_visible(timeout=5000)
        check("haku löytää sovellukset sanalla windows", tulokset.count() >= 1, tulokset.all_inner_texts())
        odottamattomat = [e for e in errors if "favicon" not in e]
        check("ei konsolivirheitä", not odottamattomat, odottamattomat[:5])
        browser.close()
    print(f"\n{'Sovellusten lataus toimii.' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
