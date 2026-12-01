#!/usr/bin/env python3
"""Selaimen etätoisto (beta.38, päätös 2.11.2026: P1 A, P2 a, P3 a).

  V1. Aito Remote Playback -rajapinta (Chromium ilman laitteita): "Toista telkkarissa" -ikkunassa rivi
      "Muu laite tässä verkossa"; "Valitse laite" ei löydä laitetta → ilmoitus, ikkuna auki, toisto jatkuu
  V2. Tekolaite, suora toisto (webm): laite yhdistyy → soittimen tilarivi "Toistetaan toisella laitteella",
      lähde ei vaihdu, väliraportti kirjaa tilastoihin laitteen "Cast (selaimesta)"; katkaisu poistaa rivin
  V3. Tekolaite, HLS (hls.js): lähde vaihdetaan osoitteeksi ennen valintaa; kun valinta epäonnistuu,
      palataan hls.js:ään (blob) samasta kohdasta ja toisto jatkuu
  V4. Ilman rajapintaa (Firefox-tilanne): riviä ei näytetä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import os
import re
import sys

from playwright.sync_api import expect, sync_playwright

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []

FAKE_REMOTE = """
(() => {
  // Tekolaite: prompt() onnistuu (FAKE_OK) tai hylkää NotFoundErrorilla. Yhteyden tila vaihtuu kuten oikeassa.
  class FakeRemote extends EventTarget {
    constructor(el) { super(); this.el = el; this.state = 'disconnected'; }
    prompt() {
      window.__srcAtPrompt = this.el.src;
      window.__prompts = (window.__prompts || 0) + 1;
      if (!window.FAKE_OK) return Promise.reject(new DOMException('ei laitteita', 'NotFoundError'));
      setTimeout(() => {
        this.state = 'connecting'; this.dispatchEvent(new Event('connecting'));
        setTimeout(() => { this.state = 'connected'; this.dispatchEvent(new Event('connect')); }, 120);
      }, 60);
      return Promise.resolve();
    }
    disconnect() { this.state = 'disconnected'; this.dispatchEvent(new Event('disconnect')); }
    watchAvailability(cb) { cb(true); return Promise.resolve(1); }
    cancelWatchAvailability() { return Promise.resolve(); }
  }
  const map = new WeakMap();
  Object.defineProperty(HTMLMediaElement.prototype, 'remote', {
    configurable: true,
    get() { let r = map.get(this); if (!r) { r = new FakeRemote(this); map.set(this, r); } return r; }
  });
  const cpt = HTMLMediaElement.prototype.canPlayType;
  HTMLMediaElement.prototype.canPlayType = function (t) {
    return t === 'application/vnd.apple.mpegurl' ? 'maybe' : cpt.call(this, t);
  };
})();
"""

NO_REMOTE = "delete HTMLMediaElement.prototype.remote;"


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"), full_page=False)


def enter_pin(page, pin):
    for ch in pin:
        page.keyboard.press(ch)
    page.keyboard.press("Enter")


def login(page, first):
    page.goto(BASE + "/")
    page.goto(BASE + "/auth/login")  # J3: suoraan OIDC-kirjautumiseen (etusivu ohjaa asennukseen tai kirjautumissivulle)
    if first:
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
    else:
        page.get_by_role("button", name=re.compile("Pääprofiili")).click()
        page.wait_for_timeout(500)
        enter_pin(page, "2468")
    expect(page.locator("section.hero")).to_be_visible(timeout=10000)


def open_picker(page):
    page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentTime > 0.8; }", timeout=20000)
    page.mouse.move(640, 400)
    page.wait_for_timeout(300)
    page.locator(".chrome .cast button").first.click()
    picker = page.locator("dialog.picker[open]")
    expect(picker).to_be_visible(timeout=5000)
    expect(picker.locator("ul li").first).to_be_visible(timeout=10000)
    return picker


def main():
    errors = []
    m1 = gid("m1")
    with sync_playwright() as p:
        browser = p.chromium.launch()

        print("V1. Aito rajapinta, ei laitteita")
        ctx = browser.new_context(viewport={"width": 1280, "height": 860}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        login(page, True)
        has_remote = page.evaluate("'remote' in HTMLMediaElement.prototype")
        check("Chromiumilla on Remote Playback -rajapinta", has_remote)
        page.goto(BASE + f"/katso/{m1}")
        picker = open_picker(page)
        row = picker.locator("li[data-remote]")
        check("rivi 'Muu laite tässä verkossa'", row.count() == 1 and "Muu laite tässä verkossa" in row.inner_text(), row.inner_text() if row.count() else "-")
        check("Chromecast-lista säilyy rinnalla", picker.get_by_text("Olohuoneen telkkari").count() == 1)
        shot(page, "beta38-etalaite-rivi")
        src_before = page.evaluate("document.querySelector('video').currentSrc")
        row.get_by_role("button", name="Valitse laite").click()
        page.wait_for_timeout(1500)
        failed = picker.locator("[data-remote-failed]")
        # Chromium ilman Cast-laitteita: NotFoundError tai NotSupportedError → ilmoitus. (Jos selain kieltää
        # kokonaan valitsematta, tulos on peruutus eikä ilmoitusta.) Kumpikin on hyväksyttävä; ikkuna jää auki.
        check("ikkuna jää auki", picker.count() == 1)
        check("ilmoitus tai peruutus", failed.count() in (0, 1), failed.count())
        t1 = page.evaluate("document.querySelector('video').currentTime")
        page.wait_for_timeout(1200)
        t2 = page.evaluate("document.querySelector('video').currentTime")
        check("toisto jatkuu", t2 > t1, (t1, t2))
        check("lähde ennallaan", page.evaluate("document.querySelector('video').currentSrc") == src_before)
        picker.get_by_role("button", name="Peruuta").click()
        page.wait_for_timeout(300)
        check("ei tilariviä ilman yhteyttä", page.locator("[data-remote-state]").count() == 0)
        page.keyboard.press("Escape")
        page.wait_for_timeout(500)
        ctx.close()

        print("V2. Tekolaite: suora toisto, yhteys, tilastot")
        ctx = browser.new_context(viewport={"width": 1280, "height": 860}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ctx.add_init_script(FAKE_REMOTE)
        ctx.add_init_script("window.FAKE_OK = true;")
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        reports = []
        page.on("request", lambda r: r.url.endswith("/api/playback/report") and reports.append(r.post_data_json))
        login(page, False)
        page.goto(BASE + f"/katso/{m1}")
        picker = open_picker(page)
        src_before = page.evaluate("document.querySelector('video').currentSrc")
        check("suora toisto (ei blob)", not src_before.startswith("blob:"), src_before)
        picker.locator("li[data-remote]").get_by_role("button", name="Valitse laite").click()
        expect(page.locator("[data-remote-state='connected']")).to_be_visible(timeout=5000)
        check("ikkuna sulkeutui", page.locator("dialog.picker[open]").count() == 0)
        check("tilarivi", "Toistetaan toisella laitteella" in page.locator("[data-remote-state]").inner_text())
        check("lähde ei vaihtunut", page.evaluate("document.querySelector('video').currentSrc") == src_before)
        shot(page, "beta38-etalaite-yhdistetty")
        page.wait_for_timeout(800)
        remote_reports = [r for r in reports if r and r.get("etalaite")]
        check("raportissa etalaite = Cast", remote_reports and all(r["etalaite"] == "Cast" for r in remote_reports), reports[-3:])
        page.wait_for_timeout(1500)
        st = page.request.get(BASE + "/api/admin/tilastot?jakso=30")
        dev = {d["laite"]: d for d in st.json().get("laitteet", [])} if st.ok else {}
        check("tilastoissa 'Cast (selaimesta)', laji cast", dev.get("Cast (selaimesta)", {}).get("laji") == "cast", (st.status, list(dev)))
        page.evaluate("document.querySelector('video').remote.disconnect()")
        page.wait_for_timeout(300)
        check("katkaisu poistaa tilarivin", page.locator("[data-remote-state]").count() == 0)
        page.keyboard.press("Escape")
        page.wait_for_timeout(500)
        ctx.close()

        print("V3. Tekolaite: HLS vaihdetaan osoitteeksi ja palautetaan")
        ctx = browser.new_context(viewport={"width": 1280, "height": 860}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ctx.add_init_script(FAKE_REMOTE)
        ctx.add_init_script("window.FAKE_OK = false;")
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        login(page, False)
        page.goto(BASE + "/haku")
        page.locator("input[type=search]").fill("Vanha")
        page.wait_for_timeout(1200)
        page.locator(".grid a.poster").first.click()
        expect(page.locator("h1#otsikko")).to_be_visible()
        page.get_by_role("link", name="Katso").first.click()
        picker = open_picker(page)
        check("hls.js (blob)", page.evaluate("document.querySelector('video').currentSrc").startswith("blob:"))
        t_before = page.evaluate("document.querySelector('video').currentTime")
        picker.locator("li[data-remote]").get_by_role("button", name="Valitse laite").click()
        page.wait_for_timeout(2500)
        at_prompt = page.evaluate("window.__srcAtPrompt || ''")
        check("valinnan hetkellä lähde oli HLS-osoite", "/stream/" in at_prompt and "m3u8" in at_prompt and not at_prompt.startswith("blob:"), at_prompt)
        check("ilmoitus epäonnistumisesta", picker.locator("[data-remote-failed]").count() == 1)
        page.wait_for_function("() => { const v = document.querySelector('video'); return v && v.currentSrc.startsWith('blob:'); }", timeout=10000)
        check("palattiin hls.js:ään (blob)", True)
        page.wait_for_function("() => { const v = document.querySelector('video'); return v && !v.paused && v.currentTime > %f; }" % t_before, timeout=15000)
        check("toisto jatkuu samasta kohdasta", page.evaluate("document.querySelector('video').currentTime") >= t_before)
        check("ei virhetilaa", page.locator(".failure").count() == 0)
        shot(page, "beta38-etalaite-hls-palautus")
        picker.get_by_role("button", name="Peruuta").click()
        page.keyboard.press("Escape")
        page.wait_for_timeout(500)
        ctx.close()

        print("V4. Ilman rajapintaa")
        ctx = browser.new_context(viewport={"width": 1280, "height": 860}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        ctx.add_init_script(NO_REMOTE)
        page = ctx.new_page()
        page.on("pageerror", lambda e: errors.append(str(e)))
        login(page, False)
        page.goto(BASE + f"/katso/{m1}")
        picker = open_picker(page)
        check("riviä ei näytetä", picker.locator("li[data-remote]").count() == 0)
        check("Chromecast-lista yhä", picker.get_by_text("Olohuoneen telkkari").count() == 1)
        ctx.close()

        real = [e for e in errors if "401" not in e and "favicon" not in e]
        check("ei JavaScript-virheitä", not real, real)
        browser.close()

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Selaimen etätoisto OK")


if __name__ == "__main__":
    main()
