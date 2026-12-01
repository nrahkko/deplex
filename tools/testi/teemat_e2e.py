#!/usr/bin/env python3
"""Maisemateemat selaimessa (beta.47, päätös 8.11.2026: Deplexin demojulisteiden teemat).

  M1. Asetukset → Yleiset: perusteemat (5) ennallaan, otsikon "Maisemateemat" alla 8 teemaa; jokaisen
      näytteessä pienoismaisema (SVG) ja korostusviiva
  M2. Jokainen maisemateema: data-theme asettuu, sävy oikein (Porotie ja Tundra vaaleita, muut tummia), sivun
      taustassa maisemakuva, kontrastit (--snow, --mist, --sun pohjaa vasten ≥ 4,5; --sun-ink korostuksella ≥ 4,5),
      meta theme-color = --night-0
  M3. Etusivu Revontulet- ja Porotie-teemoissa: julisterivit näkyvät maiseman päällä, maisema kiinteä (ei vieritä);
      pelikorttien himmeä teksti on luettava (beta.44:n GameCard käytti määrittelemätöntä --text-muted-muuttujaa,
      jonka vaalea varaväri ei näkynyt vaaleissa teemoissa)
  M4. Soittimessa (immersive) maisema ei näy; perusteemoissa (Yö) maisemaa ei ole
  M5. Puhelin: asetukset ja etusivu ilman vaakavieritystä; ei JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)

MAISEMAT = ["pitkayo", "porotie", "lasisatama", "juhannus", "kupari", "revontulet", "yojuna", "tundra"]
VAALEAT = {"porotie", "tundra"}

TILA = """() => {
  const r = document.documentElement, cs = getComputedStyle(r);
  const hex = (h) => { const n = parseInt(h.replace('#',''), 16); return [(n>>16)&255, (n>>8)&255, n&255]; };
  const lum = ([a,b,c]) => { const k = (x) => { x /= 255; return x <= 0.04045 ? x/12.92 : ((x+0.055)/1.055)**2.4; };
                             return 0.2126*k(a) + 0.7152*k(b) + 0.0722*k(c); };
  const k = (p, q) => { const [x, y] = [lum(hex(p)), lum(hex(q))].sort((s, t) => t - s); return (x + 0.05) / (y + 0.05); };
  const v = (n) => cs.getPropertyValue(n).trim();
  const bg = v('--night-0');
  const body = getComputedStyle(document.body);
  return { theme: r.dataset.theme, savy: r.dataset.savy, bg,
           snow: k(v('--snow'), bg), mist: k(v('--mist'), bg), mist1: k(v('--mist'), v('--night-1')),
           sun: k(v('--sun'), bg), sun2: k(v('--sun'), v('--night-2')), ink: k(v('--sun-ink'), v('--sun')),
           kuva: body.backgroundImage, kiinteä: body.backgroundAttachment,
           meta: document.querySelector('meta[name="theme-color"]')?.getAttribute('content'),
           scheme: cs.colorScheme };
}"""


def tila(page):
    return page.evaluate(TILA)


def odota(page):
    page.wait_for_load_state("networkidle")
    page.wait_for_timeout(250)


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx, page, errors = kirjaudu(browser, "testi-sub-teemat-e2e", "Teemat Selain", ["role-admin"])

        print("M1. Teemavalinta")
        page.goto(BASE + "/asetukset?osio=profiili")  # beta.59: ulkoasu Profiili ja ulkoasu -osiossa
        maisemat = page.locator("[data-kuvateemat] [role=radio]")
        expect(maisemat.last).to_be_visible(timeout=10000)
        perus = page.locator(".themes:not([data-kuvateemat]) [role=radio]")
        check("perusteemat ennallaan (5, viimeisenä Oma)", perus.count() == 5 and perus.last.inner_text().strip() == "Oma", perus.all_inner_texts())
        check("Maisemateemat-otsikko", page.locator("#kuvateemat-otsikko").inner_text().strip() == "Maisemateemat")
        nimet = [t.strip() for t in maisemat.all_inner_texts()]
        check("8 maisemateemaa nimineen", nimet == ["Pitkä yö", "Porotie", "Lasisatama", "Juhannus", "Kuparilaakso", "Revontulet", "Yöjuna", "Tundra"], nimet)
        naytteet = page.evaluate("""() => [...document.querySelectorAll('[data-kuvateemat] .sample')].map((s) => {
            const cs = getComputedStyle(s), l = getComputedStyle(s.querySelector('.line'));
            return { kuva: cs.backgroundImage.includes('data:image/svg+xml'), viiva: l.backgroundColor }; })""")
        check("jokaisessa näytteessä pienoismaisema", len(naytteet) == 8 and all(n["kuva"] for n in naytteet), naytteet)
        check("korostusviivat erivärisiä", len({n["viiva"] for n in naytteet}) == 8, naytteet)
        page.locator("[data-kuvateemat]").scroll_into_view_if_needed()
        shot(page, "teemat_valinta")

        print("M2. Jokainen maisemateema")
        for th in MAISEMAT:
            page.locator(f"[data-preview='{th}']").click()
            odota(page)
            t = tila(page)
            savy = "vaalea" if th in VAALEAT else "tumma"
            check(f"{th}: teema ja sävy {savy}", t["theme"] == th and t["savy"] == savy and t["scheme"] == ("light" if th in VAALEAT else "dark"), t)
            check(f"{th}: maisema taustassa", "data:image/svg+xml" in t["kuva"] and "linear-gradient" in t["kuva"], t["kuva"][:80])
            check(f"{th}: kontrastit ≥ 4,5", min(t["snow"], t["mist"], t["mist1"], t["sun"], t["sun2"], t["ink"]) >= 4.5,
                  {k: round(t[k], 2) for k in ("snow", "mist", "mist1", "sun", "sun2", "ink")})
            check(f"{th}: theme-color = --night-0", (t["meta"] or "").lower() == t["bg"].lower(), (t["meta"], t["bg"]))
            check(f"{th}: valittu merkitty", page.locator(f"[data-preview='{th}']").get_attribute("aria-checked") == "true")
            me = page.evaluate("async () => (await (await fetch('/api/me')).json()).profile.theme")
            check(f"{th}: tallentui", me == th, me)

        print("M3. Etusivu")
        for th in ("revontulet", "porotie"):
            page.goto(BASE + "/asetukset?osio=profiili")  # beta.59: ulkoasu Profiili ja ulkoasu -osiossa
            page.locator(f"[data-preview='{th}']").click()
            odota(page)
            page.goto(BASE + "/")
            expect(page.locator("main section.row").first).to_be_visible(timeout=10000)
            t = tila(page)
            check(f"{th}: säilyy uudelleenlatauksessa, maisema kiinteä", t["theme"] == th and "data:image/svg+xml" in t["kuva"] and t["kiinteä"].startswith("fixed"), t)
            page.wait_for_timeout(600)
            # Kiinteä tausta näkyy oikein vain näkymän kokoisessa kuvassa (koko sivun kuva venyttää näkymää).
            page.screenshot(path=os.path.join(OUT, f"teemat_etusivu_{th}.png"))
            page.evaluate("() => window.scrollTo(0, document.body.scrollHeight)")
            page.wait_for_timeout(400)
            page.screenshot(path=os.path.join(OUT, f"teemat_etusivu_{th}_alas.png"))
            pelit = page.evaluate("""() => {
              const hex = (c) => c.match(/\\d+/g).slice(0, 3).map(Number);
              const lum = ([a,b,c]) => { const k = (x) => { x /= 255; return x <= 0.04045 ? x/12.92 : ((x+0.055)/1.055)**2.4; };
                                         return 0.2126*k(a) + 0.7152*k(b) + 0.0722*k(c); };
              const bg = getComputedStyle(document.documentElement).getPropertyValue('--night-0').trim();
              const b = [parseInt(bg.slice(1,3),16), parseInt(bg.slice(3,5),16), parseInt(bg.slice(5,7),16)];
              return [...document.querySelectorAll('.game .line')].slice(0, 3).map((e) => {
                const [x, y] = [lum(hex(getComputedStyle(e).color)), lum(b)].sort((p, q) => q - p);
                return (x + 0.05) / (y + 0.05); }); }""")
            check(f"{th}: pelikorttien alarivi luettava (≥ 4,5)", pelit and min(pelit) >= 4.5, pelit)

        print("M4. Soitin ja perusteemat")
        st, items = page.evaluate("async () => { const r = await fetch('/api/items?type=movie&limit=1'); return [r.status, await r.json()]; }")
        mid = items["items"][0]["id"]
        page.goto(BASE + f"/katso/{mid}")
        page.wait_for_timeout(1500)
        peitetty = page.evaluate("""() => { const e = document.elementFromPoint(innerWidth / 2, innerHeight - 5);
            return e && e !== document.body && e !== document.documentElement; }""")
        check("soittimessa maiseman päällä on soitin", peitetty)
        page.goto(BASE + "/asetukset?osio=profiili")  # beta.59: ulkoasu Profiili ja ulkoasu -osiossa
        page.locator("[data-preview='yo']").click()
        odota(page)
        t = tila(page)
        check("Yö: ei maisemaa, tumma", t["theme"] == "yo" and "svg" not in t["kuva"] and t["savy"] == "tumma", t)
        ctx.close()

        print("M5. Puhelin")
        ctx, page, errors2 = kirjaudu(browser, "testi-sub-teemat-mobiili", "Teemat Puhelin", ["role-admin"], viewport=(390, 844))
        page.goto(BASE + "/asetukset?osio=profiili")  # beta.59: ulkoasu Profiili ja ulkoasu -osiossa
        expect(page.locator("[data-kuvateemat] [role=radio]").last).to_be_visible(timeout=10000)
        page.locator("[data-preview='juhannus']").click()
        odota(page)
        yli = page.evaluate("() => document.documentElement.scrollWidth - window.innerWidth")
        check("asetukset: ei vaakavieritystä", yli <= 1, yli)
        page.locator("[data-kuvateemat]").scroll_into_view_if_needed()
        shot(page, "teemat_puhelin_asetukset")
        page.goto(BASE + "/")
        expect(page.locator("main section.row").first).to_be_visible(timeout=10000)
        yli = page.evaluate("() => document.documentElement.scrollWidth - window.innerWidth")
        check("etusivu: ei vaakavieritystä", yli <= 1, yli)
        page.wait_for_timeout(600)
        page.screenshot(path=os.path.join(OUT, "teemat_puhelin_etusivu_juhannus.png"))
        virheet = [e for e in errors + errors2 if "favicon" not in e and "401 (Unauthorized)" not in e]
        check("ei JS-virheitä", not virheet, virheet[:3])
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Maisemateemat selaimessa toimivat.")


if __name__ == "__main__":
    main()
