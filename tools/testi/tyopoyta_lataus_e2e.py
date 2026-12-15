"""0.29.0: työpöytäsovelluksen offline-lataukset (desktop/src/lataukset.rs) oikealla WebKitGTK-ikkunalla.

Kuten tyopoyta_e2e.py (Xvfb, tauri-driver, mpv-jäljitelmä), lisäksi oikea matkaversioiden tekijä (deplex-matka) ja
oikea mediatiedosto. Ytimen asetukset kuten matka_testi.py (DEPLEX_MATKA, DEPLEX_MATKA_VALI_S=1).

  D1 Lataa matkalle: palvelin valmistelee, sovellus lataa allekirjoitetuilla osoitteilla omaan kansioonsa, "Ladattu"
  D2 Lataukset-sivu (palvelimen): valmis, Toista → mpv saa tiedoston sovelluksen kansiosta (ei palvelimen osoitetta)
  D3 Katselukohta: talteen sovellukseen ja palvelimelle (Jellyfin: pysäytys kohdassa), synkronoitava pois
  D4 Sovelluksen oma Lataukset-sivu (myös ilman verkkoa): lista, toisto mpv:llä, ei palvelimen komentoja
  D5 Rajat: lataus_lisaa hylkää toisen palvelimen osoitteen ja väärän avaimen; palvelimen sivu ei saa palvelin_avaa
  D6 Poisto vie tiedostot kansiosta
  D7 Ilman allekirjoitusta tai väärällä luvalla tiedostoa ei saa
  D0 Lepotila (0.34.3): etusivu ei kutsu sovellusta silmukassa (lataukset_lista vain 1,5 s välein)
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, jf_ctl, oidc_ctl, request, ydin_log_count  # noqa: E402
from matka_testi import FFMPEG, KANSIO, LOKI, MEDIA, tiedostot  # noqa: E402
from tyopoyta_e2e import BASE, BIN, FAILS, JUURI, Ikkuna, check, jf_tila  # noqa: E402

TUNNISTE = "io.github.nrahkko.deplex.desktop"


def kirjaudu(w):
    w.mene(BASE + "/auth/login")
    vaiheet = []
    for _ in range(8):
        tila = w.odota("if(document.querySelector('section.hero'))return 'etusivu';"
                       "const b=[...document.querySelectorAll('button')].find(b=>/Pääprofiili|Main profile/.test(b.textContent));"
                       "if(b&&!/PIN/.test(document.body.innerText)){b.click();return 'valinta';}"
                       "return /PIN/.test(document.body.innerText)?'pin':'';", 15)
        vaiheet.append(tila)
        if tila == "etusivu" or not tila:
            break
        if tila == "pin":
            time.sleep(0.5)
            w.nappaile("2468\n")
        time.sleep(1)
    return vaiheet


def invoke(w, cmd, args=None):
    return w.js_async("const d=arguments[arguments.length-1];window.__TAURI_INTERNALS__.invoke(arguments[0],arguments[1]||{})"
                      ".then(v=>d({ok:v===undefined?null:v}),e=>d({virhe:String(e)}))", cmd, args)


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    kopio, _ = tiedostot()
    iid = jf_ctl("/_test/lisaa", {"avain": "matka-tyopoyta", "kentat": {
        "Name": "Työpöytäelokuva", "Type": "Movie", "Library": "Elokuvat", "ProductionYear": 2025, "OfficialRating": "K-7",
        "RunTimeTicks": 8 * 10_000_000, "Container": "mkv", "Media": "mkv", "Path": kopio, "DateCreated": "2026-12-12T10:00:00Z"}})["Id"]
    env_t = dict(os.environ, MATKA_KANSIO=KANSIO, MATKA_JUURET=MEDIA, MATKA_FFMPEG=FFMPEG, MATKA_KOODERI="libx264")
    tekija = subprocess.Popen([os.environ.get("MATKA_BIN", os.path.join(JUURI, "target", "debug", "deplex-matka"))], env=env_t,
                              stdout=open(os.path.join(LOKI, "matka-tekija-tyopoyta.log"), "w"), stderr=subprocess.STDOUT)

    tmp = tempfile.mkdtemp(prefix="deplex-tyopoyta-lataus-")
    asetukset = os.path.join(tmp, "config", TUNNISTE)
    os.makedirs(asetukset)
    with open(os.path.join(asetukset, "asetukset.json"), "w") as f:
        json.dump({"palvelin": BASE + "/"}, f)
    kansio = os.path.join(tmp, "data", TUNNISTE, "lataukset")
    polku = os.path.join(tmp, "bin")
    os.makedirs(polku)
    mpv_loki = os.path.join(tmp, "mpv.json")
    with open(os.path.join(polku, "mpv"), "w") as f:
        f.write(f"#!/bin/sh\nexec python3 {os.path.join(JUURI, 'tools', 'testi', 'mock_mpv.py')} \"$@\"\n")
    os.chmod(os.path.join(polku, "mpv"), 0o755)
    env = dict(os.environ, DISPLAY=":96", XDG_CONFIG_HOME=os.path.join(tmp, "config"), XDG_DATA_HOME=os.path.join(tmp, "data"),
               XDG_CACHE_HOME=os.path.join(tmp, "cache"), PATH=polku + os.pathsep + os.environ["PATH"], MOCK_MPV_LOKI=mpv_loki,
               MOCK_MPV_KESTO="12", LANG="fi_FI.UTF-8", WEBKIT_DISABLE_COMPOSITING_MODE="1")
    xvfb = subprocess.Popen(["Xvfb", ":96", "-screen", "0", "1440x900x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    ajuri = subprocess.Popen([shutil.which("tauri-driver") or os.path.expanduser("~/.cargo/bin/tauri-driver")], env=env,
                             stdout=open(os.path.join(tmp, "ajuri.log"), "w"), stderr=subprocess.STDOUT)
    time.sleep(2)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-tyopoyta-lataus", "name": "Työpöytä Lataus", "email": "tpl@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    w = None
    try:
        w = Ikkuna()
        check(w.odota("return location.origin === arguments[0]", 30, BASE), "ikkuna avaa palvelimen sivun")
        tunniste = w.js("return window.deplexTyopoyta || null")
        check(isinstance(tunniste, dict) and tunniste.get("lataukset") is True, "tunniste kertoo latauksista", tunniste)
        vaiheet = kirjaudu(w)
        check(vaiheet and vaiheet[-1] == "etusivu", "kirjautunut", vaiheet)

        print("D0. Lepotila (0.34.3)")
        time.sleep(3)
        kutsut = w.js_async("""const d=arguments[arguments.length-1];const h=window.webkit.messageHandlers.ipc;const o=h.postMessage;let n=0;
h.postMessage=function(m){try{if(JSON.parse(m).cmd==='lataukset_lista')n++}catch(e){};return o.call(h,m)};
setTimeout(()=>{h.postMessage=o;d(n)},6000)""")
        # Ennen korjausta reaktiivinen efekti kutsui listaa tuhansia kertoja sekunnissa; nyt 1,5 s välein (≈4 / 6 s).
        check(isinstance(kutsut, int) and kutsut <= 8, "lataukset_lista ei pyöri silmukassa (6 s)", kutsut)

        print("D1. Lataa matkalle")
        w.mene(BASE + f"/kohde/{iid}")
        # 0.33.0: yksi Lataa-painike. Jos tapoja on kaksi, painike avaa valinnan ja matkaversio on sen ensimmäinen kohta.
        check(w.odota("return !!document.querySelector(\"[data-pudotus-nappi='lataa'], [data-toiminnot] [data-matka-nappi]\")", 20), "painike näkyy työpöydällä")
        if w.js("return !!document.querySelector(\"[data-pudotus-nappi='lataa']\")"):
            w.klikkaa("[data-pudotus-nappi='lataa']")
            check(w.odota("return !!document.querySelector('[data-matka-nappi]')", 5), "valinta aukeaa")
        w.klikkaa("[data-matka-nappi]")
        check(w.odota("return !!document.querySelector(\"[data-toiminnot] [data-lataus-tila='valmis'], [data-toiminnot] [data-matka-nappi='valmis']\")", 120),
              "painike: Ladattu", w.js("const b=document.querySelector('[data-toiminnot] [data-pienet]');return b&&b.textContent"))
        # 0.40.0 (D1b): työpöytäilmoitus, kun testi ajetaan D-Bus-istunnossa ilmoitusjäljitelmän kanssa
        # (`MOCK_DBUS_LOKI`, ks. mock_tyopoyta_dbus.py).
        if os.environ.get("MOCK_DBUS_LOKI") and os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
            ilm = []
            for _ in range(20):
                try:
                    with open(os.environ["MOCK_DBUS_LOKI"]) as f:
                        ilm = [x for x in json.load(f)["notify"] if x["otsikko"] == "Lataus valmis"]
                except (OSError, ValueError):
                    pass
                if ilm:
                    break
                time.sleep(0.5)
            check(bool(ilm) and "Työpöytäelokuva" in ilm[0]["teksti"], "D1b työpöytäilmoitus: Lataus valmis", ilm)
        lista = invoke(w, "lataukset_lista")["ok"]
        l = lista["lataukset"][0] if lista and lista["lataukset"] else {}
        avain = l.get("avain", "")
        video = os.path.join(kansio, f"{avain}.mp4")
        check(l.get("tila") == "valmis" and os.path.isfile(video) and os.path.getsize(video) == l.get("koko"), "video sovelluksen kansiossa", (l, os.listdir(kansio) if os.path.isdir(kansio) else None))
        palvelimen = os.path.join(KANSIO, "valmis", f"{avain}.mp4")
        check(os.path.isfile(palvelimen) and open(video, "rb").read() == open(palvelimen, "rb").read(), "sama tiedosto kuin palvelimella")
        check(not any(n.endswith(".osa") for n in os.listdir(kansio)), "ei keskeneräisiä osia")

        print("D2. Lataukset-sivu ja toisto")
        w.mene(BASE + "/lataukset")
        check(w.odota("return !!document.querySelector(\"[data-lataus='valmis']\")", 15), "lataus näkyy valmiina")
        w.klikkaa("[data-lataus-toista]")
        check(w.odota("return !!document.querySelector('[data-matka-mpv]')", 10), "näkymä kertoo mpv-toistosta")
        for _ in range(50):
            if os.path.exists(mpv_loki):
                break
            time.sleep(0.2)
        args = json.load(open(mpv_loki))["args"] if os.path.exists(mpv_loki) else []
        check(args[-2:] == ["--", video], "mpv saa tiedoston sovelluksen kansiosta", args)
        check(not any(BASE in a for a in args), "ei palvelimen osoitetta", args)

        print("D3. Katselukohta")
        time.sleep(7)
        w.klikkaa("[data-matka-sulje]")
        time.sleep(1)
        tallennettu = json.load(open(os.path.join(kansio, "lataukset.json")))[0]
        ok = False
        loppu = time.time() + 15
        while time.time() < loppu and not ok:
            raportit = [r for r in jf_tila()["reports"] if r["p"].endswith("stopped") and (r["body"] or {}).get("ItemId", "").replace("-", "") == iid.replace("-", "")]
            ok = len(raportit) > 0 and (raportit[-1]["body"].get("PositionTicks") or 0) >= 3 * 10_000_000
            time.sleep(0.5)
        check(tallennettu["kohta"] >= 3 or ok, "kohta talteen sovellukseen", tallennettu.get("kohta"))
        check(ok, "kohta palvelimelle (pysäytys)")
        check(w.odota("return true", 1) and not json.load(open(os.path.join(kansio, "lataukset.json")))[0]["synkronoitava"], "synkronoitava pois")

        print("D4. Sovelluksen oma Lataukset-sivu")
        os.remove(mpv_loki)
        r = invoke(w, "lataukset_avaa")
        check(w.odota("return /lataukset\\.html$/.test(location.pathname) && document.querySelectorAll('[data-lataus=\"valmis\"]').length === 1", 15),
              "oma sivu listaa latauksen", w.js("return location.href"))
        check(w.js("return !!document.querySelector('[data-lataukset-paikallinen]')"), "sivu on sovelluksen oma")
        w.klikkaa("[data-lataukset='toista']")
        for _ in range(50):
            if os.path.exists(mpv_loki):
                break
            time.sleep(0.2)
        args = json.load(open(mpv_loki))["args"] if os.path.exists(mpv_loki) else []
        check(args[-2:] == ["--", video] and any(a.startswith("--start=") for a in args), "toisto omalta sivulta jatkokohdasta", args)
        r = invoke(w, "lataus_lisaa", {"lataus": {"avain": avain, "itemId": "x", "lahdeId": "x", "nimi": "x", "tyyppi": "movie", "video": "/api/x"}})
        check("virhe" in r, "oma sivu ei saa lataus_lisaa-komentoa", r)
        invoke(w, "mpv_lopeta")
        invoke(w, "palvelin_avaa")
        check(w.odota("return location.origin === arguments[0]", 20, BASE), "Yhdistä palvelimeen palaa palvelimen sivulle")

        print("D5. Rajat")
        r = invoke(w, "lataus_lisaa", {"lataus": {"avain": "0" * 24, "itemId": "x", "lahdeId": "x", "nimi": "x", "tyyppi": "movie",
                                                  "video": "https://evil.example.com/x.mp4", "tekstit": []}})
        check("virhe" in r and "palvelimen" in r["virhe"], "toisen palvelimen osoite hylätään", r)
        r = invoke(w, "lataus_lisaa", {"lataus": {"avain": "../../x", "itemId": "x", "lahdeId": "x", "nimi": "x", "tyyppi": "movie", "video": "/api/x", "tekstit": []}})
        check("virhe" in r, "väärä avain hylätään", r)
        r = invoke(w, "palvelin_avaa")
        check("virhe" in r, "palvelimen sivu ei saa palvelin_avaa-komentoa", r)

        print("D7. Luvat")
        st = request(CORE, "GET", f"/api/matka/{avain}/video", {}, None)[0]
        check(st == 401, "ilman istuntoa ja lupaa 401", st)
        st = request(CORE, "GET", f"/api/matka/{avain}/video?lupa=matka1.{avain}.9999999999.00000000-0000-0000-0000-000000000000.AAAA", {}, None)[0]
        check(st == 404, "väärennetty lupa 404", st)
        linkit = w.js_async("const d=arguments[arguments.length-1];fetch('/api/matka/'+arguments[0]+'/linkit').then(r=>r.json()).then(d)", avain)
        st, hd, raw = request(CORE, "GET", linkit["video"], {"Range": "bytes=0-9"}, None)
        check(st == 206 and len(raw) == 10, "aito lupa toimii ilman evästettä (Range)", st)
        toinen = request(CORE, "GET", linkit["video"].replace(avain, "f" * 24), {}, None)[0]
        check(toinen == 404, "lupa ei käy toiseen versioon", toinen)

        print("D6. Poisto")
        w.mene(BASE + "/lataukset")
        check(w.odota("return !!document.querySelector('[data-lataus-poista]')", 15), "poistonappi")
        w.klikkaa("[data-lataus-poista]")
        check(w.odota("return !!document.querySelector('[data-lataukset-tyhja]')", 15), "lista tyhjä")
        time.sleep(0.5)
        check(not any(n.startswith(avain) for n in os.listdir(kansio)), "tiedostot pois kansiosta", os.listdir(kansio))
    finally:
        if w:
            w.sulje()
        ajuri.terminate()
        xvfb.terminate()
        tekija.terminate()
        tekija.wait(10)
        subprocess.run(["pkill", "-f", "mock_mpv.py"], check=False)
        shutil.rmtree(tmp, ignore_errors=True)
    print(f"\n{'Työpöydän lataukset toimivat.' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
