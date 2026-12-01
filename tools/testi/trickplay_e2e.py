#!/usr/bin/env python3
"""Aikajanan esikatselukuvat selaimessa (beta.49, päätös 8.11.2026, P-TRICKPLAY A).

  E1. Hiiri aikajanan päällä: kohtaa vastaava kuva oikeasta arkista ja ruudusta sekä aika; arkki vaihtuu
      kohdan mukaan; hiiri pois → kurkistus pois
  E2. Nuolinäppäin: kelattu kohta näkyy hetken ja katoaa itsestään
  E3. Ilman kuvia: pelkkä aika
  E4. Puhelin: veto aikajanalla näyttää kuvan, kuva pienenee ja pysyy ruudussa
  E5. Asetukset → Jellyfin: yöajon ajastus näkyy, Tee nyt ja Pysäytä toimivat; ei JS-virheitä
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import os
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import JF, jf_state, request  # noqa: E402
from omat_e2e import BASE, FAILS, check, kirjaudu, shot  # noqa: E402

INFO = {"Width": 160, "Height": 90, "TileWidth": 5, "TileHeight": 2, "ThumbnailCount": 20, "Interval": 1000, "Bandwidth": 9000}
KURKISTUS = """() => { const k = document.querySelector('[data-esikatselu]'); if (!k) return null;
  const kuva = k.querySelector('.kuva'); const r = k.getBoundingClientRect();
  return { aika: Number(k.dataset.aika), teksti: k.querySelector('.aika').textContent, arkki: kuva ? Number(kuva.dataset.arkki) : null,
           kuva: kuva ? kuva.style.backgroundImage : null, paikka: kuva ? kuva.style.backgroundPosition : null,
           leveys: kuva ? kuva.parentElement.getBoundingClientRect().width : null, vasen: r.left, oikea: r.right }; }"""


def jf(path, body):
    st, _, _ = request(JF, "POST", path, {"Content-Type": "application/json"}, body)
    assert st == 200, (path, st)


def elokuvat(page):
    js = page.evaluate("async () => (await (await fetch('/api/items?type=movie&limit=10')).json()).items")
    return {m["name"]: m["id"] for m in js}


def avaa(page, iid):
    page.goto(BASE + f"/katso/{iid}?alusta=1")
    expect(page.locator("input.seek")).to_be_enabled(timeout=15000)
    page.wait_for_function("() => { const v = document.querySelector('.player > video'); return v && v.readyState >= 1; }", timeout=15000)


def hiiri(page, osuus):
    b = page.locator("input.seek").bounding_box()
    page.mouse.move(b["x"] + 7 + osuus * (b["width"] - 14), b["y"] + b["height"] / 2)


def main():
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required"])
        ctx, page, errors = kirjaudu(browser, "testi-sub-trickplay-e2e", "Kurkistus Selain", ["role-admin"])
        arkit = []
        page.on("response", lambda r: "/trickplay/" in r.url and ".jpg" in r.url and arkit.append((r.url.split("/trickplay/")[1], r.status)))
        nimet = elokuvat(page)
        m1, m4 = nimet["Revontulten yö"], nimet["Luokittelematon dokumentti"]
        jf("/_test/trickplay", {"id": m1, "info": INFO, "leveys": "160"})

        print("E1. Hiiri aikajanalla")
        avaa(page, m1)
        hiiri(page, 0.25)
        expect(page.locator("[data-esikatselu] .kuva")).to_be_visible(timeout=5000)
        k = page.evaluate(KURKISTUS)
        check("25 %: 5 s, arkki 0, ruutu 5 (rivi 2, sarake 1)",
              k and k["aika"] == 5 and k["arkki"] == 0 and k["paikka"] == "0px -90px" and f"/trickplay/160/0.jpg?lahde={m1}" in k["kuva"]
              and k["teksti"] == "0:05", k)
        shot(page, "trickplay_1_hiiri")
        hiiri(page, 0.62)
        page.wait_for_function("() => document.querySelector('[data-esikatselu]')?.dataset.aika === '12'", timeout=3000)
        k = page.evaluate(KURKISTUS)
        check("62 %: 12 s, arkki 1, ruutu 2 (rivi 1, sarake 3)", k["arkki"] == 1 and k["paikka"] == "-320px 0px" and "/trickplay/160/1.jpg" in k["kuva"], k)
        page.wait_for_timeout(400)
        check("arkit haettu (200), ei olemattomia", ("160/0.jpg?lahde=" + m1, 200) in arkit and ("160/1.jpg?lahde=" + m1, 200) in arkit
              and all(s == 200 for _, s in arkit), arkit)
        b = page.locator("input.seek").bounding_box()
        k = page.evaluate(KURKISTUS)
        check("kurkistus aikajanan sisällä", k["vasen"] >= b["x"] - 1 and k["oikea"] <= b["x"] + b["width"] + 1, (k, b))
        hiiri(page, 1.0)
        k = page.evaluate(KURKISTUS)
        check("loppu: viimeinen kuva (19 s), oikeassa reunassa", k["aika"] == 20 and k["arkki"] == 1 and k["paikka"] == "-640px -90px"
              and k["oikea"] <= b["x"] + b["width"] + 1, k)
        page.mouse.move(b["x"] + b["width"] / 2, b["y"] - 250)
        expect(page.locator("[data-esikatselu]")).to_have_count(0, timeout=3000)
        check("hiiri pois → kurkistus pois", True)

        print("E2. Nuolinäppäin")
        page.evaluate("() => { const v = document.querySelector('.player > video'); v.pause(); v.currentTime = 2; }")
        page.wait_for_timeout(300)
        page.locator(".player > video").focus()
        page.keyboard.press("ArrowRight")
        expect(page.locator("[data-esikatselu] .kuva")).to_be_visible(timeout=3000)
        k = page.evaluate(KURKISTUS)
        check("kelattu kohta (12 s) näkyy", k and 11 <= k["aika"] <= 12, k)
        shot(page, "trickplay_2_nappain")
        expect(page.locator("[data-esikatselu]")).to_have_count(0, timeout=4000)
        check("katoaa itsestään", True)

        print("E3. Ilman kuvia")
        avaa(page, m4)
        hiiri(page, 0.5)
        expect(page.locator("[data-esikatselu]")).to_be_visible(timeout=5000)
        k = page.evaluate(KURKISTUS)
        check("pelkkä aika", k["kuva"] is None and k["teksti"] == "0:10", k)
        check("ei arkkipyyntöjä kuvattomalle", not any(m4 in u for u, _ in arkit), arkit)

        print("E4. Puhelin")
        pctx, puh, perr = kirjaudu(browser, "testi-sub-trickplay-puh", "Kurkistus Puhelin", ["role-admin"], viewport=(390, 844))
        avaa(puh, m1)
        puh.evaluate("""() => { const s = document.querySelector('input.seek'); s.value = '15';
            s.dispatchEvent(new Event('input', { bubbles: true })); }""")
        expect(puh.locator("[data-esikatselu] .kuva")).to_be_visible(timeout=3000)
        k = puh.evaluate(KURKISTUS)
        tl = puh.locator(".timeline").bounding_box()
        check("veto: 15 s, arkki 1", k["aika"] == 15 and k["arkki"] == 1, k)
        check("puhelimella kuva enintään 40 % aikajanasta (vähintään 120 px)", 119 <= k["leveys"] <= max(120, tl["width"] * 0.4) + 1, (k["leveys"], tl["width"]))
        check("pysyy ruudussa", k["vasen"] >= 0 and k["oikea"] <= 390, k)
        mitat = puh.evaluate("""() => { const r = (s) => document.querySelector(s).getBoundingClientRect();
            const nap = [...document.querySelectorAll('.buttons > *')].filter((e) => e.getBoundingClientRect().width > 0);
            return { tl: r('.timeline').right, nappi: Math.max(...nap.map((e) => e.getBoundingClientRect().right)), aika: r('.times span:last-child').right }; }""")
        check("puhelin 390 px: aikajana, loppuaika ja painikkeet ruudussa (ennen 413 px)", mitat["tl"] <= 390 and mitat["nappi"] <= 390 and mitat["aika"] <= 390, mitat)
        shot(puh, "trickplay_3_puhelin")
        puh.evaluate("() => { const s = document.querySelector('input.seek'); s.dispatchEvent(new Event('change', { bubbles: true })); }")
        expect(puh.locator("[data-esikatselu]")).to_have_count(0, timeout=3000)
        check("vedon jälkeen pois", True)
        check("puhelin: ei JS-virheitä", not [e for e in perr if "401 (Unauthorized)" not in e], perr)
        pctx.close()

        print("E5. Asetukset → Jellyfin")
        page.goto(BASE + "/asetukset?osio=jellyfin")
        rivi = page.locator("[data-tehtava=RefreshTrickplayImages]")
        expect(rivi).to_be_visible(timeout=10000)
        check("ajastus näkyy", rivi.locator("[data-ajastus]").inner_text() == "päivittäin klo 02:00, enintään 5 h", rivi.inner_text())
        check("muilla tehtävillä ei painikkeita", page.locator("[data-tehtava=RefreshLibrary] button").count() == 0)
        rivi.locator("[data-kaynnista]").click()
        expect(rivi.get_by_text("Käynnistetty.")).to_be_visible(timeout=5000)
        expect(rivi.locator("[data-pysayta]")).to_be_visible(timeout=5000)
        check("käynnissä: Pysäytä näkyy ja tila päivittyy", "käynnissä" in rivi.inner_text() and jf_state()["task_runs"][-1] == "RefreshTrickplayImages", rivi.inner_text())
        rivi.scroll_into_view_if_needed()
        shot(page, "trickplay_4_tehtavat")
        rivi.locator("[data-pysayta]").click()
        expect(rivi.get_by_text("Pysäytetty. Valmiit kuvat säilyvät.")).to_be_visible(timeout=5000)
        expect(rivi.locator("[data-kaynnista]")).to_be_visible(timeout=5000)
        check("pysäytetty: Jellyfin sai pysäytyksen", jf_state()["task_stops"][-1:] == ["RefreshTrickplayImages"], jf_state()["task_stops"])
        check("ei JS-virheitä", not [e for e in errors if "favicon" not in e and "401 (Unauthorized)" not in e], errors)
        ctx.close()
        browser.close()

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Kaikki esikatselukuvien selaintestit läpi.")


if __name__ == "__main__":
    main()
