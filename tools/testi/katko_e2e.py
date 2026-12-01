#!/usr/bin/env python3
"""Mainoskatkon näkymä suorassa lähetyksessä (beta.62, päätös 11.11.2026, valinta A).

  K1. Painike vain antennikanavalla (ei Ylen nettilähetyksessä); avaus sumentaa ja mykistää lähetyksen
  K2. Taustat: takka piirtyy (kangas ei ole musta), vaihto revontuliin ja avaruuteen, sumennettu lähetys ilman kangasta
  K3. Kurkistus poistaa sumennuksen hetkeksi, ääni pysyy mykistettynä
  K4. Muista valintani: tallentuu profiilille, seuraava katko avautuu samalla taustalla; poisto unohtaa
  K5. Paluu: painike ja Esc; ääni palaa ennalleen, lähetys ei katkennut; kanavanvaihto päättää katkon
  K6. Puhelimen leveys: näkymä mahtuu; ei konsolivirheitä
  K7. Paluu itsestään (beta.63): malli oppii kanavan logon; katkon aikana ilman logoa ei palata; logon palatessa
      katko päättyy itsestään, ääni palaa ja ilmoitus näkyy. Ilman valmista mallia valinta ei ole käytössä.
      Kuvan lähde korvataan testissä (kohinaa ja kiinteä logo), ja sekunnin ajastin nopeutetaan.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import channel_gid  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
TOISTUU = "() => { const v = document.querySelector('video'); return v && v.currentTime > 1 && !v.paused; }"
KIRKKAUS = """() => { const c = document.querySelector('[data-katko-kangas]'); if (!c) return -1;
  const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data; let s = 0;
  for (let i = 0; i < d.length; i += 4 * 97) s += d[i] + d[i + 1] + d[i + 2]; return s; }"""


# K7: soittimen näyte (videon kulma 144×60-kankaalle) korvataan kohinalla, jonka päälle piirretään kiinteä logo,
# kun window.__logo on tosi. Sekunnin välein käyvä seuranta nopeutetaan (1000 ms → 40 ms).
LOGOTESTI = """
(() => {
  window.__logo = true;
  const alkup = CanvasRenderingContext2D.prototype.drawImage;
  CanvasRenderingContext2D.prototype.drawImage = function (src, ...a) {
    if (!(src instanceof HTMLVideoElement) || this.canvas.width !== 144 || this.canvas.height !== 60) return alkup.call(this, src, ...a);
    const pohja = 30 + Math.random() * 170;
    for (let y = 0; y < 60; y += 6) for (let x = 0; x < 144; x += 6) {
      const v = Math.floor(pohja + (Math.random() - 0.5) * 50); this.fillStyle = `rgb(${v},${v},${v})`; this.fillRect(x, y, 6, 6);
    }
    if (window.__logo && a[0] > 0) {
      this.fillStyle = '#000'; this.fillRect(96, 10, 36, 24);
      this.strokeStyle = '#fff'; this.lineWidth = 2; this.strokeRect(100, 13, 28, 18);
      this.beginPath(); this.moveTo(102, 29); this.lineTo(126, 15); this.stroke();
    }
  };
  const si = window.setInterval;
  window.setInterval = (f, ms, ...r) => si(f, ms === 1000 ? 40 : ms, ...r);
})();
"""


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, a, errors = kirjaudu(browser, "testi-sub-aino", "Aino Testi", ["role-admin"])
        profiili = a.evaluate("fetch('/api/me').then(r => r.json()).then(m => m.profile.id)")

        print("K1. Painike ja avaus")
        a.goto(BASE + f"/tv/{channel_gid('tv1')}")
        a.wait_for_function(TOISTUU, timeout=30000)
        a.mouse.move(600, 400)
        check("Ylen nettilähetyksessä ei Mainoskatko-painiketta", a.locator("[data-katko-avaa]").count() == 0)
        a.goto(BASE + f"/tv/{channel_gid('mtv3')}")
        a.wait_for_function(TOISTUU, timeout=30000)
        a.mouse.move(600, 400)
        nappi = a.locator("[data-katko-avaa]")
        expect(nappi).to_be_visible(timeout=8000)
        check("painikkeen teksti", nappi.inner_text().strip() == "Mainoskatko", nappi.inner_text())
        nappi.click()
        k = a.locator("[data-mainoskatko]")
        expect(k).to_be_visible(timeout=5000)
        tila = a.evaluate("() => { const v = document.querySelector('video'); return [v.muted, v.classList.contains('sumea'), v.paused, getComputedStyle(v).filter]; }")
        check("lähetys mykistetty ja sumennettu, toisto jatkuu", tila[0] is True and tila[1] is True and tila[2] is False and "blur" in tila[3], tila)
        check("ohjaimet piilossa katkon ajan", not a.locator(".chrome").is_visible())
        check("oletustausta takka, kohdistus Palaa-painikkeessa", k.get_attribute("data-mainoskatko") == "takka"
              and a.evaluate("document.activeElement?.hasAttribute('data-katko-lopeta')"))

        print("K2. Taustat")
        a.wait_for_function(f"({KIRKKAUS})() > 2000", timeout=8000)
        check("takka piirtyy", True)
        a.wait_for_timeout(1200)
        shot(a, "beta62_katko_takka")
        for teema in ("revontulet", "avaruus"):
            a.locator(f"[data-katko-teema={teema}]").click()
            expect(k).to_have_attribute("data-mainoskatko", teema)
            a.wait_for_function(f"({KIRKKAUS})() > 500", timeout=8000)
            a.wait_for_timeout(600)
            shot(a, f"beta62_katko_{teema}")
        check("revontulet ja avaruus piirtyvät", True)
        a.locator("[data-katko-teema=sumu]").click()
        check("sumennettu lähetys: ei kangasta", a.locator("[data-katko-kangas]").count() == 0)
        t1 = a.evaluate("document.querySelector('video').currentTime")
        a.wait_for_timeout(1500)
        t2 = a.evaluate("document.querySelector('video').currentTime")
        check("lähetys etenee taustalla", t2 > t1, (t1, t2))
        check("kello käy", a.locator("[data-katko-tila] .kello").inner_text() != "0.00", a.locator("[data-katko-tila]").inner_text())

        print("K3. Kurkistus")
        a.locator("[data-katko-kurkista]").click()
        a.wait_for_timeout(700)
        tila = a.evaluate("() => { const v = document.querySelector('video'); return [v.muted, v.classList.contains('sumea')]; }")
        check("kurkistus: sumennus pois, yhä mykistetty", tila == [True, False], tila)
        a.wait_for_function("() => document.querySelector('video').classList.contains('sumea')", timeout=8000)
        check("sumennus palaa itsestään", True)

        print("K4. Muista valintani")
        a.mouse.move(500, 300)
        a.locator("[data-katko-teema=revontulet]").click()
        a.locator("[data-katko-aani]").uncheck()
        a.locator("[data-katko-muista]").check()
        tallessa = a.evaluate(f"localStorage.getItem('media.katko.{profiili}')")
        check("valinta tallessa profiilille", tallessa == '{"teema":"revontulet","aani":false,"paluu":true}', tallessa)

        print("K5. Paluu")
        a.locator("[data-katko-lopeta]").click()
        expect(k).to_have_count(0, timeout=5000)
        tila = a.evaluate("() => { const v = document.querySelector('video'); return [v.muted, v.classList.contains('sumea'), v.paused]; }")
        check("paluu: ääni ennalleen, ei sumennusta, toisto jatkuu", tila == [False, False, False], tila)
        a.mouse.move(620, 420)
        a.locator("[data-katko-avaa]").click()
        expect(k).to_have_attribute("data-mainoskatko", "revontulet", timeout=5000)
        check("seuraava katko avautuu muistetulla taustalla ja ilman ääntä", not a.locator("[data-katko-aani]").is_checked())
        a.keyboard.press("Escape")
        expect(k).to_have_count(0, timeout=5000)
        check("Esc palaa lähetykseen (ei poistu soittimesta)", "/tv/" in a.url and a.evaluate("!document.querySelector('video').muted"))
        a.mouse.move(640, 440)
        a.locator("[data-katko-avaa]").click()
        expect(k).to_be_visible(timeout=5000)
        a.locator("[data-katko-muista]").uncheck()
        check("valinnan poisto unohtaa", a.evaluate(f"localStorage.getItem('media.katko.{profiili}')") is None)
        a.goto(BASE + f"/tv/{channel_gid('nelonen')}")
        a.wait_for_function(TOISTUU, timeout=30000)
        check("kanavanvaihto päättää katkon ja ääni on päällä", a.locator("[data-mainoskatko]").count() == 0
              and a.evaluate("!document.querySelector('video').muted"))

        print("K6. Puhelin")
        pctx = browser.new_context(viewport={"width": 390, "height": 844}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"}, has_touch=True, is_mobile=True)
        ph = pctx.new_page()
        ph.goto(BASE + f"/tv/{channel_gid('mtv3')}")
        ph.wait_for_function("() => { const v = document.querySelector('video'); return v && v.readyState >= 2; }", timeout=30000)
        ph.touchscreen.tap(200, 300)
        expect(ph.locator("[data-katko-avaa]")).to_be_visible(timeout=8000)
        ph.locator("[data-katko-avaa]").tap()
        expect(ph.locator("[data-mainoskatko]")).to_be_visible(timeout=5000)
        ph.wait_for_timeout(800)
        check("puhelimessa ei vaakavieritystä", ph.evaluate("document.documentElement.scrollWidth") <= 390)
        ala = ph.evaluate("() => document.querySelector('[data-katko-lopeta]').getBoundingClientRect().bottom")
        check("Palaa-painike mahtuu ruudulle", ala <= 844, ala)
        shot(ph, "beta62_katko_puhelin")

        print("K7. Paluu itsestään")
        check("ilman valmista mallia: ei automaattia, valinta ei käytössä", ph.locator("[data-katko-automaatti]").get_attribute("data-katko-automaatti") != "valmis"
              and ph.locator("[data-katko-paluu]").is_disabled())
        lctx = browser.new_context(viewport={"width": 1280, "height": 800}, locale="fi-FI", storage_state=ctx.storage_state(),
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        lctx.add_init_script(LOGOTESTI)
        lp = lctx.new_page()
        lvirheet = []
        lp.on("pageerror", lambda e: lvirheet.append(str(e)))
        kanava = channel_gid("mtv3")
        lp.goto(BASE + f"/tv/{kanava}")
        lp.wait_for_function(TOISTUU, timeout=30000)
        # 60 näytettä joka toisella kierroksella = 120 kierrosta × 40 ms; malli tallentuu 30 näytteen välein.
        lp.wait_for_function(f"() => (localStorage.getItem('media.logo.{kanava}') || '').length > 20000", timeout=20000)
        lp.wait_for_timeout(3500)
        lp.mouse.move(600, 400)
        lp.evaluate("window.__logo = false")
        lp.locator("[data-katko-avaa]").click()
        lk = lp.locator("[data-mainoskatko]")
        expect(lk).to_be_visible(timeout=5000)
        check("malli valmis: paluu itsestään käytössä", lp.locator("[data-katko-automaatti]").get_attribute("data-katko-automaatti") == "valmis"
              and lp.locator("[data-katko-paluu]").is_checked() and "itsestään" in lp.locator("[data-katko-automaatti]").inner_text(),
              lp.locator("[data-katko-automaatti]").inner_text())
        lp.wait_for_timeout(2500)  # noin 60 tarkistusta ilman logoa
        check("mainosten aikana (ei logoa) katko jatkuu", lk.count() == 1 and lp.evaluate("document.querySelector('video').muted"))
        lp.evaluate("window.__logo = true")
        expect(lk).to_have_count(0, timeout=4000)
        check("logon palatessa katko päättyy itsestään ja ääni palaa", lp.evaluate("!document.querySelector('video').muted"))
        check("ilmoitus: Ohjelma jatkuu", lp.locator("[data-katko-ilmoitus]").inner_text().strip() == "Ohjelma jatkuu")
        # Valinta pois: katko ei pääty itsestään, vaikka logo näkyy.
        lp.evaluate("window.__logo = false")
        lp.mouse.move(620, 420)
        lp.locator("[data-katko-avaa]").click()
        expect(lk).to_be_visible(timeout=5000)
        lp.mouse.move(500, 300)
        lp.locator("[data-katko-paluu]").uncheck()
        lp.evaluate("window.__logo = true")
        lp.wait_for_timeout(1500)
        check("Palaa itsestään pois: katko jatkuu logosta huolimatta", lk.count() == 1)
        lp.locator("[data-katko-lopeta]").click()

        print("K8. Katko alkaa itsestään (beta.66, vain asetetuilla kanavilla)")
        kl = lp.evaluate("fetch('/api/livetv/channels').then(r => r.json())")
        auto = {c["number"]: c.get("autoBreak") for c in kl["channels"]}
        check("vain Nelosella on automaattinen alku (10 s)", auto.get("4") == 10 and auto.get("3") is None and auto.get("1") is None, auto)
        check("MTV3:lla (ei asetettu) katko ei alkanut itsestään, vaikka logo oli poissa", lk.count() == 0)
        nelonen = channel_gid("nelonen")
        lp.evaluate("window.__logo = true")
        lp.goto(BASE + f"/tv/{nelonen}")
        lp.wait_for_function(TOISTUU, timeout=30000)
        lp.wait_for_function(f"() => (localStorage.getItem('media.logo.{nelonen}') || '').length > 20000", timeout=20000)
        lp.wait_for_timeout(3500)
        check("logon näkyessä katko ei ala", lk.count() == 0)
        lp.evaluate("window.__logo = false")
        expect(lk).to_be_visible(timeout=5000)
        check("logon kadottua katko alkaa itsestään, ääni mykistyy", lp.evaluate("document.querySelector('video').muted"))
        check("ilmoitus: Mainoskatko alkoi", lp.locator("[data-katko-ilmoitus]").inner_text().strip() == "Mainoskatko alkoi")
        check("valinta Aloita itsestään näkyy ja on päällä", lp.locator("[data-katko-alku]").is_checked())
        lp.evaluate("window.__logo = true")
        expect(lk).to_have_count(0, timeout=4000)
        check("logon palatessa katko päättyy itsestään", lp.evaluate("!document.querySelector('video').muted"))
        lp.wait_for_timeout(800)
        lp.evaluate("window.__logo = false")
        expect(lk).to_be_visible(timeout=5000)
        check("seuraava katko alkaa taas itsestään", True)
        # Katsoja palaa itse kesken katkon: uutta katkoa ei aloiteta ennen kuin logo on nähty uudelleen.
        lp.locator("[data-katko-lopeta]").click()
        lp.wait_for_timeout(2000)
        check("käsin lopetetun katkon jälkeen ei uutta katkoa ennen kuin logo on näkynyt", lk.count() == 0)
        lp.evaluate("window.__logo = true")
        lp.wait_for_timeout(800)
        lp.evaluate("window.__logo = false")
        expect(lk).to_be_visible(timeout=5000)
        lp.mouse.move(500, 300)
        lp.locator("[data-katko-alku]").uncheck()
        lp.locator("[data-katko-lopeta]").click()
        lp.evaluate("window.__logo = true")
        lp.wait_for_timeout(800)
        lp.evaluate("window.__logo = false")
        lp.wait_for_timeout(2500)
        check("Aloita itsestään pois: katko ei ala", lk.count() == 0)
        lp.reload()
        lp.wait_for_function(TOISTUU, timeout=30000)
        lp.wait_for_timeout(3000)
        check("valinta muistetaan uudelleenlatauksen yli", lk.count() == 0 and lp.evaluate("Object.keys(localStorage).some(k => k.startsWith('media.katko.alku.') && localStorage.getItem(k) === '0')"))
        check("ei virheitä logon seurannassa", not lvirheet, lvirheet[:3])

        virheet = [e for e in errors if "404" not in e and "401 (Unauthorized)" not in e and "403 (Forbidden)" not in e]
        check("ei konsolivirheitä", not virheet, virheet[:5])
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Mainoskatkon näkymä OK")


if __name__ == "__main__":
    main()
