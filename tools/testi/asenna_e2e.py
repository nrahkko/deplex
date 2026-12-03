#!/usr/bin/env python3
"""0.4: Asenna sovellukseksi (Asetukset → Tämä laite) eri selaimilla.

  Chrome tietokoneella: ohje, ja selaimen asennuskehotteella painike, joka kutsuu kehotetta; asennuksen jälkeen piiloon
  Safari tietokoneella: Arkisto → Lisää Dockiin
  Linux (Chromium): sama ohje kuin Chromella; Linuxin Firefox: ei osiota
  Firefox ja Android: ei osiota (Firefox ei asenna verkkosovelluksia, Androidille on oma sovellus)
"""
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import ohita_velho
from playwright.sync_api import expect, sync_playwright
BASE = "http://localhost:8080"
KUVAT = sys.argv[1] if len(sys.argv) > 1 else "/tmp"
os.makedirs(KUVAT, exist_ok=True)
ohita_velho()
def pin(page, p):
    for d in p: page.keyboard.press(d)
    page.keyboard.press("Enter")
ok = True
with sync_playwright() as p:
    b = p.chromium.launch()
    ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36"
    c = b.new_context(viewport={"width": 1280, "height": 900}, locale="fi-FI", user_agent=ua, extra_http_headers={"X-Real-Ip": "10.20.1.12"})
    page = c.new_page()
    page.goto(BASE + "/auth/login")
    expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
    pin(page, "2468"); expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible(); pin(page, "2468")
    expect(page.locator("section.hero")).to_be_visible(timeout=10000)
    page.goto(BASE + "/asetukset?osio=laite")
    sec = page.locator("[data-asenna]")
    expect(sec).to_be_visible(timeout=10000)
    t = page.locator("[data-asenna-ohje]").inner_text(); print("Chrome-ohje:", t); ok &= "Chrome, Chromium ja Edge" in t
    sec.scroll_into_view_if_needed(); page.screenshot(path="/tmp/asenna_chrome.png")
    page.evaluate("""() => { const e = new Event('beforeinstallprompt'); e.prompt = async () => { window.__kehotettu = true }; e.userChoice = Promise.resolve({ outcome: 'accepted' }); window.dispatchEvent(e); }""")
    nappi = page.locator("[data-asenna-nappi]"); expect(nappi).to_be_visible()
    sec.scroll_into_view_if_needed(); page.screenshot(path=os.path.join(KUVAT, "asenna-painike.png"))
    nappi.click(); page.wait_for_timeout(300)
    k = page.evaluate("window.__kehotettu === true"); print("kehote kutsuttu:", k); ok &= k
    print("osio piiloon asennuksen jälkeen:", sec.count() == 0); ok &= sec.count() == 0
    st = c.storage_state(); c.close()
    for nimi, ua2, odotus in [("Safari", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Safari/605.1.15", "Arkisto"),
                              ("Linux-Chromium", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36", "Chromium"),
                              ("Linux-Firefox", "Mozilla/5.0 (X11; Linux x86_64; rv:145.0) Gecko/20100101 Firefox/145.0", None),
                              ("Firefox", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:145.0) Gecko/20100101 Firefox/145.0", None),
                              ("Android", "Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Mobile Safari/537.36", None)]:
        c2 = b.new_context(viewport={"width": 1280, "height": 900}, locale="fi-FI", user_agent=ua2, storage_state=st, extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        pg = c2.new_page(); pg.goto(BASE + "/asetukset?osio=laite"); pg.wait_for_timeout(1500)
        n = pg.locator("[data-asenna]").count()
        if odotus:
            t = pg.locator("[data-asenna-ohje]").inner_text() if n else ""
            r = n == 1 and odotus in t
        else:
            r = n == 0
        print(nimi, "OK" if r else "VIRHE", n); ok &= r
        c2.close()
    b.close()
print("asenna_e2e: kaikki OK" if ok else "asenna_e2e: VIRHEITÄ")
sys.exit(0 if ok else 1)
