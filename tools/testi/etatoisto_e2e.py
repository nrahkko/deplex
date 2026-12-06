#!/usr/bin/env python3
"""Etätoisto Media TV -sovellukseen selaimessa (beta.23, cast vaihe 1).

  V1. Tilillä on televisio, mutta Media ei ole auki: valintaikkuna kehottaa avaamaan Median (C3 = a)
  V2. Media auki televisiossa: televisio listalla Chromecastien rinnalla merkinnällä "Media-sovellus televisiossa"
  V3. Toisto: komento televisioon, kaukosäädin näyttää elokuvan; vaiheessa 1 vain lopetus (ei taukoa eikä ääntä)
  V4. Lopetus kaukosäätimestä: komento televisioon, kaukosäädin poistuu kun televisio lopettaa
  V5. Puhelin: rasti sulkee valintaikkunan, vaikka soittimen ohjaimet ovat piiloutuneet (beta.23.1)
Kuvakaappaukset hakemistoon, joka annetaan ensimmäisenä argumenttina.
"""
import hashlib
import os
import re
import sys

from playwright.sync_api import expect, sync_playwright

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from etatoisto_testi import HDR, HOME_TV, TestiTv, tv  # noqa: E402

BASE = "http://localhost:8080"
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/media-kuvat"
os.makedirs(OUT, exist_ok=True)
FAILS = []


def check(name, cond, detail=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f"  [{detail}]"))
    if not cond:
        FAILS.append(name)


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def shot(page, name):
    page.screenshot(path=os.path.join(OUT, f"{name}.png"), full_page=False)


def enter_pin(page, pin):
    for d in pin:
        page.keyboard.press(d)
    page.keyboard.press("Enter")


def main():
    errors = []
    m1 = gid("m1")
    with sync_playwright() as p:
        browser = p.chromium.launch()
        ctx = browser.new_context(viewport={"width": 1280, "height": 860}, locale="fi-FI",
                                  extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        page = ctx.new_page()
        page.on("console", lambda m: m.type == "error" and errors.append(m.text))
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(BASE + "/")
        page.goto(BASE + "/auth/login")  # J3: suoraan OIDC-kirjautumiseen (etusivu ohjaa asennukseen tai kirjautumissivulle)
        expect(page.get_by_text("Aseta pääprofiilin PIN-koodi")).to_be_visible(timeout=10000)
        enter_pin(page, "2468")
        expect(page.get_by_text("Syötä sama PIN-koodi uudelleen")).to_be_visible()
        enter_pin(page, "2468")
        expect(page.locator("section.hero")).to_be_visible(timeout=10000)
        me = page.request.get(BASE + "/api/me").json()
        hdr = {"X-CSRF-Token": me["csrf"], "Origin": BASE}

        st, js = tv("POST", "/api/laite/pariliitos", {"name": "Olohuoneen TV"})
        r = page.request.post(BASE + "/api/laite/hyvaksy", headers=hdr, data={"code": js["code"], "approve": True})
        check("televisio liitetty", r.status == 200, r.status)
        st, tok = tv("POST", "/api/laite/pariliitos/tila", {"poll": js["poll"]})
        token = tok["token"]

        print("V1. Media ei auki televisiossa")
        page.goto(BASE + f"/kohde/{m1}")
        expect(page.locator("h1#otsikko")).to_be_visible(timeout=10000)
        page.get_by_role("button", name="Telkkariin").first.click()
        picker = page.locator("dialog.picker[open]")
        expect(picker.get_by_text("Olohuoneen telkkari")).to_be_visible(timeout=8000)
        hint = picker.locator("[data-tv-hint]")
        expect(hint).to_be_visible()
        check("kehotus avata Media", hint.inner_text() == "Avaa Deplex televisiossa, niin se näkyy tässä.", hint.inner_text())
        check("ei Media-televisiota listalla", picker.locator("[data-mediatv]").count() == 0)
        shot(page, "beta23-ei-auki")
        page.keyboard.press("Escape")

        print("V2. Media auki televisiossa")
        tvapp = TestiTv(token, ip=HOME_TV)
        tvapp.start()
        page.get_by_role("button", name="Telkkariin").first.click()
        picker = page.locator("dialog.picker[open]")
        row = picker.locator("li", has_text="Olohuoneen TV")
        expect(row).to_be_visible(timeout=8000)
        check("merkintä Media-sovellus", "Deplex-sovellus televisiossa" in row.inner_text(), row.inner_text())
        check("Chromecast edelleen listalla", picker.locator("li", has_text="Olohuoneen telkkari").count() == 1)
        check("vihje Media-televisiosta", picker.locator("[data-tv-hint]").inner_text()
              == "Deplex-televisio näkyy tässä, kun Deplex on auki televisiossa.", picker.locator("[data-tv-hint]").inner_text())
        shot(page, "beta23-cast-valinta")

        print("V3. Toisto")
        row.get_by_role("button", name="Aloita toisto").click()
        cmd = tvapp.next(timeout=8)
        check("komento televisioon", cmd and cmd["tyyppi"] == "toista" and cmd["itemId"] == m1 and cmd["nimi"] == "Revontulten yö", cmd)
        st, pb = tv("POST", f"/api/playback/{m1}", {"caps": {}, "startTicks": 0}, token=token, extra={HDR: cmd["tunniste"]})
        check("televisio aloittaa toiston", st == 200, (st, pb))
        rep = {"itemId": m1, "mediaSourceId": pb["mediaSourceId"], "playSessionId": pb["playSessionId"], "playMethod": pb["playMethod"]}
        tv("POST", "/api/playback/report", {**rep, "event": "start", "positionTicks": 0}, token=token, extra={HDR: cmd["tunniste"]})
        tv("POST", "/api/playback/report", {**rep, "event": "progress", "positionTicks": 30_000_000}, token=token, extra={HDR: cmd["tunniste"]})
        remote = page.locator("section.remote")
        expect(remote).to_be_visible(timeout=10000)
        page.wait_for_timeout(3500)
        text = remote.inner_text()
        check("kaukosäädin: televisio ja elokuva", "Olohuoneen TV" in text and "Revontulten yö" in text, text)
        check("vaihe 1: ei taukoa eikä ääntä", remote.get_by_role("button", name="Tauko").count() == 0
              and remote.get_by_role("button", name="Äänekkäämmin").count() == 0, text)
        check("lopetus ja jatka tässä", remote.get_by_role("button", name="Lopeta").count() == 1
              and remote.get_by_role("button", name="Jatka tässä").count() == 1)
        shot(page, "beta23-kaukosaadin")

        print("V4. Lopetus")
        remote.get_by_role("button", name="Lopeta").click()
        stop = tvapp.next(timeout=8)
        check("lopetuskomento televisioon", stop and stop["tyyppi"] == "lopeta" and stop["id"] == cmd["id"], stop)
        st, _ = tv("POST", "/api/playback/report", {**rep, "event": "stop", "positionTicks": 40_000_000}, token=token,
                   extra={HDR: cmd["tunniste"]})
        expect(remote).to_have_count(0, timeout=10000)
        check("kaukosäädin poistui", True)
        tvapp.stop()

        print("V5. Puhelin: rasti toimii, kun soittimen ohjaimet ovat piiloutuneet (beta.23.1)")
        dev = p.devices["iPhone 13"]
        mctx = browser.new_context(**{k: v for k, v in dev.items() if k != "default_browser_type"}, locale="fi-FI",
                                   extra_http_headers={"X-Real-Ip": "10.20.1.12"})
        mp = mctx.new_page()
        mp.on("pageerror", lambda e: errors.append(str(e)))
        mp.goto(BASE + "/")
        mp.goto(BASE + "/auth/login")  # J3: suoraan OIDC-kirjautumiseen (etusivu ohjaa asennukseen tai kirjautumissivulle)
        mp.get_by_role("button", name=re.compile("Pääprofiili")).click()
        mp.wait_for_timeout(500)
        enter_pin(mp, "2468")
        expect(mp.locator("section.hero")).to_be_visible(timeout=10000)
        mp.goto(BASE + f"/katso/{m1}")
        mp.wait_for_timeout(2500)
        mp.locator("video").tap()
        mp.wait_for_timeout(300)
        mp.locator(".chrome .cast button").first.tap()
        mpicker = mp.locator("dialog.picker[open]")
        expect(mpicker.get_by_text("Olohuoneen telkkari")).to_be_visible(timeout=10000)
        mp.wait_for_timeout(4500)
        check("ohjaimet piiloutuivat", mp.locator(".chrome.shown").count() == 0)
        check("ikkuna ottaa kosketukset vastaan", mp.evaluate("getComputedStyle(document.querySelector('dialog.picker[open]')).pointerEvents") == "auto")
        mpicker.get_by_role("button", name="Peruuta").tap(timeout=5000)
        mp.wait_for_timeout(500)
        check("rasti sulki ikkunan, elokuva näkyy", mp.locator("dialog.picker[open]").count() == 0)
        shot(mp, "beta231-rasti-puhelin")
        mctx.close()
        print("V6. Kaukosäädin (1.7, cast vaihe 2): sovellus, joka osaa ohjauksen")
        from kaukosaadin_testi import OhjausTv  # noqa: PLC0415
        tv2 = OhjausTv(token, ip=HOME_TV)
        tv2.start()
        page.goto(BASE + f"/kohde/{m1}")
        expect(page.locator("h1#otsikko")).to_be_visible(timeout=10000)
        page.get_by_role("button", name="Telkkariin").first.click()
        row = page.locator("dialog.picker[open]").locator("li", has_text="Olohuoneen TV")
        expect(row).to_be_visible(timeout=8000)
        row.get_by_role("button", name="Aloita toisto").click()
        cmd = tv2.next(timeout=8)
        st, pb = tv("POST", f"/api/playback/{m1}", {"caps": {}, "startTicks": 0}, token=token, extra={HDR: cmd["tunniste"]})
        rep = {"itemId": m1, "mediaSourceId": pb["mediaSourceId"], "playSessionId": pb["playSessionId"], "playMethod": pb["playMethod"]}
        tv("POST", "/api/playback/report", {**rep, "event": "start", "positionTicks": 0}, token=token, extra={HDR: cmd["tunniste"]})
        remote = page.locator("section.remote")
        expect(remote.get_by_role("button", name="Tauko")).to_be_visible(timeout=12000)
        check("tauko, kelaus ja aikajana näkyvät; äänenvoimakkuutta ei", remote.get_by_role("button", name="Tauko").count() == 1
              and remote.locator("input.line").count() == 1 and remote.get_by_role("button", name="Äänekkäämmin").count() == 0, remote.inner_text())
        tekstitys = remote.locator("[data-cast-tekstitys] select")
        aani = remote.locator("[data-cast-aani] select")
        check("tekstitys- ja ääniraitavalinnat", tekstitys.count() == 1 and aani.count() == 1
              and tekstitys.locator("option").all_inner_texts()[0] == "Ei tekstitystä" and len(aani.locator("option").all_inner_texts()) == 2,
              (tekstitys.locator("option").all_inner_texts() if tekstitys.count() else None, aani.locator("option").all_inner_texts() if aani.count() else None))
        shot(page, "v170-kaukosaadin")
        remote.get_by_role("button", name="Tauko").click()
        k = tv2.next(timeout=8)
        check("tauko: komento televisioon", k and k["tyyppi"] == "ohjaus" and k["toiminto"] == "tauko", k)
        expect(remote.get_by_role("button", name="Toista")).to_be_visible(timeout=5000)
        check("tauon jälkeen painike on Toista", True)
        remote.get_by_role("button", name="Toista").click()
        k = tv2.next(timeout=8)
        check("jatko: komento televisioon", k and k["toiminto"] == "jatka", k)
        remote.get_by_role("button", name="Kelaa 30 sekuntia eteenpäin").click()
        k = tv2.next(timeout=8)
        check("kelaus eteenpäin: komento televisioon", k and k["toiminto"] == "siirry" and k["kohta"] > 0, k)
        tekstitys.select_option(index=1)
        k = tv2.next(timeout=8)
        check("tekstityksen valinta: komento televisioon", k and k["toiminto"] == "tekstitys" and k["indeksi"] >= 0, k)
        aani.select_option(index=1)
        k = tv2.next(timeout=8)
        check("ääniraidan valinta: komento televisioon", k and k["toiminto"] == "aani", k)
        remote.get_by_role("button", name="Lopeta").click()
        k = tv2.next(timeout=8)
        check("lopetus: komento televisioon", k and k["tyyppi"] == "lopeta", k)
        tv("POST", "/api/playback/report", {**rep, "event": "stop", "positionTicks": 10_000_000}, token=token, extra={HDR: cmd["tunniste"]})
        expect(remote).to_have_count(0, timeout=10000)
        tv2.stop()

        # Ennen kirjautumista /api/me vastaa 401 (odotettu), kuten muissa selaintesteissä.
        real = [e for e in errors if "401" not in e and "favicon" not in e]
        check("ei JavaScript-virheitä", not real, real)
        browser.close()

    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Etätoisto selaimessa OK")


if __name__ == "__main__":
    main()
