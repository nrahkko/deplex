"""0.29.0: päivitysilmoitus ja työpöytäsovelluksen päivitys (desktop/src/paivitys.rs, web/src/lib/paivitys.svelte.ts).

Kuten tyopoyta_e2e.py (Xvfb, tauri-driver). Sovellus esittää vanhempaa versiota (DEPLEX_TESTI_VERSIO, vain
debug-käännös), julkaisut tulevat paikalliselta palvelimelta (DEPLEX_TESTI_JULKAISUT), ja asennus jätetään tekemättä
(DEPLEX_TESTI_PAIVITYS_EI_ASENNETA): ladattu ja tarkistettu tiedosto jää välimuistiin.

  U1 rajapinta: /api/julkaisutiedot ilman istuntoa, oikeat julkaisut ja osiot
  U2 ilmoitus: uusi versio, oma versio, ei pakotettu
  U3 Mitä uutta: julkaisut uusimmasta, osiot (myös Poistettu) ja varoitukset
  U4 Myöhemmin piilottaa (myös uudelleenlatauksen jälkeen)
  U5 Päivitä: väärä tiiviste → virhe, ei asennusta
  U6 Päivitä: oikea tiiviste → ladattu ja tarkistettu, järjestelmän asennin (Linux .deb)
  U7 rajat: vanhempi tai kelvoton versio hylätään; sovelluksen oma sivu ei saa päivityskomentoa
  U8 selain: palvelin uudempi kuin sivu → Lataa uudelleen
"""
import hashlib
import http.server
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, oidc_ctl, request  # noqa: E402
from tyopoyta_e2e import BASE, FAILS, Ikkuna, check  # noqa: E402
from tyopoyta_lataus_e2e import TUNNISTE, invoke, kirjaudu  # noqa: E402

VANHA = "0.1.0"


def julkaisupalvelin(hakemisto):
    class K(http.server.SimpleHTTPRequestHandler):
        def __init__(self, *a, **k):
            super().__init__(*a, directory=hakemisto, **k)

        def log_message(self, *a):
            pass
    p = http.server.ThreadingHTTPServer(("127.0.0.1", 0), K)
    threading.Thread(target=p.serve_forever, daemon=True).start()
    return p


def main():
    st, _, raw = request(CORE, "GET", f"/api/julkaisutiedot?alkaen={VANHA}", {}, None)
    js = json.loads(raw) if st == 200 else {}
    palvelin = js.get("versio", "")
    print("U1. Rajapinta")
    check(st == 200 and palvelin and js["julkaisut"] and js["julkaisut"][0]["versio"] == palvelin, "julkaisutiedot ilman istuntoa, uusin ensin", (st, palvelin))
    check(all(j["osiot"] for j in js.get("julkaisut", [])[:3]), "osiot mukana", [list(j["osiot"]) for j in js.get("julkaisut", [])[:3]])
    check(len(js.get("julkaisut", [])) <= 30, "enintään 30 julkaisua")
    check(js.get("sovellusUudempi") is False, "sovellus ei ole uudempi")
    st, _, raw = request(CORE, "GET", "/api/julkaisutiedot?alkaen=99.0.0", {}, None)
    check(json.loads(raw).get("sovellusUudempi") is True and json.loads(raw)["julkaisut"] == [], "uudempi sovellus: ei julkaisuja")

    tmp = tempfile.mkdtemp(prefix="deplex-tyopoyta-paivitys-")
    nimi = f"deplex-desktop-{palvelin}-amd64.deb"
    jul = os.path.join(tmp, "julkaisut", f"v{palvelin}")
    os.makedirs(jul)
    data = b"deplex-testipaketti " * 5000
    open(os.path.join(jul, nimi), "wb").write(data)
    sums = os.path.join(jul, "SHA256SUMS")
    open(sums, "w").write(f"{'0' * 64}  {nimi}\n")
    jp = julkaisupalvelin(os.path.join(tmp, "julkaisut"))
    asetukset = os.path.join(tmp, "config", TUNNISTE)
    os.makedirs(asetukset)
    with open(os.path.join(asetukset, "asetukset.json"), "w") as f:
        json.dump({"palvelin": BASE + "/"}, f)
    env = dict(os.environ, DISPLAY=":95", XDG_CONFIG_HOME=os.path.join(tmp, "config"), XDG_DATA_HOME=os.path.join(tmp, "data"),
               XDG_CACHE_HOME=os.path.join(tmp, "cache"), LANG="fi_FI.UTF-8", WEBKIT_DISABLE_COMPOSITING_MODE="1",
               DEPLEX_TESTI_VERSIO=VANHA, DEPLEX_TESTI_JULKAISUT=f"http://127.0.0.1:{jp.server_address[1]}",
               DEPLEX_TESTI_PAIVITYS_EI_ASENNETA="1")
    env.pop("APPIMAGE", None)
    xvfb = subprocess.Popen(["Xvfb", ":95", "-screen", "0", "1440x900x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    ajuri = subprocess.Popen([shutil.which("tauri-driver") or os.path.expanduser("~/.cargo/bin/tauri-driver")], env=env,
                             stdout=open(os.path.join(tmp, "ajuri.log"), "w"), stderr=subprocess.STDOUT)
    time.sleep(2)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-tyopoyta-paivitys", "name": "Työpöytä Päivitys", "email": "tpp@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    w = None
    try:
        w = Ikkuna()
        check(w.odota("return location.origin === arguments[0]", 30, BASE), "ikkuna avaa palvelimen sivun")
        tunniste = w.js("return window.deplexTyopoyta || null")
        check(isinstance(tunniste, dict) and tunniste.get("paivitys") is True and tunniste.get("versio") == VANHA, "tunniste: päivitys ja testiversio", tunniste)
        vaiheet = kirjaudu(w)
        check(vaiheet and vaiheet[-1] == "etusivu", "kirjautunut", vaiheet)

        print("U2. Ilmoitus")
        ilm = "[data-paivitys-ilmoitus='sovellus']"
        check(w.odota(f"return !!document.querySelector(\"{ilm}\")", 15), "ilmoitus näkyy")
        teksti = w.js(f"return document.querySelector(\"{ilm}\").innerText")
        check(palvelin in teksti and VANHA in teksti and ("vapaaehtoinen" in teksti or "up to you" in teksti), "uusi ja oma versio, vapaaehtoinen", teksti)

        print("U3. Mitä uutta")
        w.klikkaa("[data-paivitys-uutta]")
        check(w.odota(f"return !!document.querySelector('[data-julkaisu=\"{palvelin}\"]')", 15), "uusin julkaisu listassa")
        jarj = w.js("return [...document.querySelectorAll('[data-julkaisu]')].map(e => e.dataset.julkaisu)")
        check(jarj and jarj[0] == palvelin and len(jarj) == len(js["julkaisut"]), "julkaisut uusimmasta", jarj[:5])
        osioita = sum(len(j["osiot"]) for j in js["julkaisut"])
        check(w.odota("return document.querySelectorAll('[data-osio]').length === arguments[0]", 10, osioita), "kaikki osiot näkyvät",
              (osioita, w.js("return document.querySelectorAll('[data-osio]').length")))
        poistoja = sum(1 for j in js["julkaisut"] if "removed" in j["osiot"])
        check(w.js("return document.querySelectorAll('[data-osio=\"removed\"]').length") == poistoja, "Poistettu-osiot kuten rajapinnassa", poistoja)
        check(w.js("return document.querySelectorAll('[data-julkaisu-varoitukset]').length") >= 1, "varoitukset näkyvät")
        check(w.js("return [...document.querySelectorAll('[data-osio]')].some(e => ['Uutta', 'New'].includes(e.textContent.trim()))"), "osion nimi käännetty")
        w.js("document.querySelector('[data-paivitys-muutokset] header button').click()")

        print("U4. Myöhemmin")
        w.klikkaa("[data-paivitys-myohemmin]")
        check(w.odota(f"return !document.querySelector(\"{ilm}\")", 5), "ilmoitus piiloon")
        w.mene(BASE + "/")
        time.sleep(3)
        check(not w.js(f"return !!document.querySelector(\"{ilm}\")"), "pysyy piilossa uudelleen avattaessa")
        w.js("localStorage.removeItem('deplex.paivitys.myohemmin')")
        w.mene(BASE + "/")
        check(w.odota(f"return !!document.querySelector(\"{ilm}\")", 15), "ilmoitus palaa, kun ohitus poistetaan")

        print("U5. Väärä tiiviste")
        w.klikkaa("[data-paivitys-paivita]")
        check(w.odota("return document.querySelector('[data-paivitys-vaihe=\"virhe\"]')?.innerText || ''", 30), "virhe näkyy",
              w.js("return document.querySelector('[data-paivitys-ilmoitus]')?.innerText"))
        check("tiiviste" in (w.js("return document.querySelector('[data-paivitys-vaihe]').innerText") or ""), "syy: tiiviste ei täsmää")
        valimuisti = os.path.join(tmp, "cache", TUNNISTE, "paivitys")
        check(not os.path.exists(os.path.join(valimuisti, nimi)), "väärä tiedosto poistettu")

        print("U6. Oikea tiiviste")
        open(sums, "w").write(f"{hashlib.sha256(data).hexdigest()}  {nimi}\n")
        w.klikkaa("[data-paivitys-paivita]")
        check(w.odota("return !!document.querySelector('[data-paivitys-vaihe=\"jarjestelma\"]')", 30), "järjestelmän asennin (Linux .deb)",
              w.js("return document.querySelector('[data-paivitys-ilmoitus]')?.innerText"))
        tiedosto = os.path.join(valimuisti, nimi)
        check(os.path.isfile(tiedosto) and open(tiedosto, "rb").read() == data, "tiedosto ladattu ja tarkistettu")

        print("U7. Rajat")
        r = invoke(w, "paivitys_asenna", {"versio": "0.0.1"})
        check("virhe" in r and "uudempi" in r["virhe"], "vanhempaan ei palata", r)
        r = invoke(w, "paivitys_asenna", {"versio": "../../1.0.0"})
        check("virhe" in r and "versio" in r["virhe"], "kelvoton versio hylätään", r)
        invoke(w, "lataukset_avaa")
        check(w.odota("return /lataukset\\.html$/.test(location.pathname)", 15), "oma sivu auki")
        r = invoke(w, "paivitys_asenna", {"versio": palvelin})
        check("virhe" in r and "not allowed" in r["virhe"].lower(), "oma sivu ei saa päivityskomentoa", r)
    finally:
        if w:
            w.sulje()
        ajuri.terminate()
        xvfb.terminate()
        jp.shutdown()
        shutil.rmtree(tmp, ignore_errors=True)

    print("U8. Selain: palvelin uudempi kuin sivu")
    from playwright.sync_api import sync_playwright
    from omat_e2e import kirjaudu as kirjaudu_selain
    with sync_playwright() as p:
        selain = p.chromium.launch()
        ctx, s, _ = kirjaudu_selain(selain, "testi-sub-paivitys-selain", "Päivitys Selain", ["role-admin"])

        def muuta_config(route):
            r = route.fetch()
            j = r.json()
            j["version"] = "99.0.0"
            route.fulfill(response=r, json=j)
        ctx.route("**/api/config", muuta_config)
        s.goto(BASE + "/")
        il = s.locator("[data-paivitys-ilmoitus='sivu']")
        il.wait_for(timeout=15000)
        check("99.0.0" in il.inner_text() and "Lataa uudelleen" in il.inner_text(), "selain: päivitetty, Lataa uudelleen", il.inner_text())
        ctx.unroute("**/api/config")
        s.locator("[data-paivitys-paivita]").click()
        s.wait_for_load_state()
        time.sleep(2)
        check(s.locator("[data-paivitys-ilmoitus]").count() == 0, "uudelleenlatauksen jälkeen ei ilmoitusta (sama versio)")
        selain.close()
    print(f"\n{'Päivitysilmoitus toimii.' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
