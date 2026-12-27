"""0.22.0: työpöytäsovelluksen (desktop/, Tauri + mpv) päästä päähän -testi oikealla WebKitGTK-ikkunalla.

Ajetaan testiympäristöä vasten (tools/testi/kaynnista.sh) Xvfb:ssä tauri-driverin (WebDriver) kautta. mpv on
jäljitelmä (mock_mpv.py), joka kirjaa komentorivinsä ja vastaa JSON-IPC-kyselyihin.

Tarvitsee: Xvfb, WebKitWebDriver (webkit2gtk-driver), tauri-driver (cargo install tauri-driver) ja käännetyn
sovelluksen: DESKTOP_BIN (oletus desktop/target/debug/deplex-desktop).

  T1 palvelimen sivu saa tunnisteen (window.deplexTyopoyta, mpv: true)
  T2 palvelimen sivu ei saa paikallisen aloitussivun komentoja (palvelin_hae)
  T3 kirjautuminen palvelimen omalla kirjautumisella
  T4 elokuva avautuu mpv:hen: suora toisto, oman palvelimen osoite, otsikko, aloituskohta
  T5 kohta raportoidaan ytimelle mpv:n mukaan (Jellyfinin Playing/Progress)
  T6 Lopeta toisto sulkee mpv:n ja raportoi lopetuksen
  T7 mpv_toista kieltäytyy toisen palvelimen osoitteesta
  T8 (0.34.0) ensimmäinen toisto kysyy soittimen kerran; valinta muistetaan
  T9 (0.42.3) kohdesivulla valittu tekstitys menee mpv:lle (`--sid`)

Upotettu mpv (libmpv ikkunassa) on pois päältä (DEPLEX_EI_UPOTUSTA): se testataan erikseen (upotus_e2e.py).
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request

sys.path.insert(0, os.path.dirname(__file__))
from api_testi import oidc_ctl, request  # noqa: E402

BASE = "http://localhost:8080"
JF = ("127.0.0.1", 9200)
JUURI = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
BIN = os.environ.get("DESKTOP_BIN", os.path.join(JUURI, "desktop", "target", "debug", "deplex-desktop"))
WD = "http://127.0.0.1:4444"
ELEM = "element-6066-11e4-a52e-4f735466cecf"
FAILS = []


def check(cond, name, info=""):
    print(("  OK  " if cond else "  VIRHE ") + name + ("" if cond else f" — {info}"))
    if not cond:
        FAILS.append(name)


def wd(method, path, body=None, timeout=60):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(WD + path, data=data, method=method, headers={"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return json.loads(r.read() or b"{}").get("value")
    except urllib.error.HTTPError as e:
        raise RuntimeError(f"{method} {path}: {e.code} {e.read()[:400]!r}") from None


class Ikkuna:
    def __init__(self):
        v = wd("POST", "/session", {"capabilities": {"alwaysMatch": {"tauri:options": {"application": BIN}}}}, timeout=120)
        self.s = "/session/" + v["sessionId"]

    def js(self, script, *args):
        return wd("POST", self.s + "/execute/sync", {"script": script, "args": list(args)})

    def js_async(self, script, *args):
        return wd("POST", self.s + "/execute/async", {"script": script, "args": list(args)})

    def mene(self, url):
        wd("POST", self.s + "/url", {"url": url})

    def odota(self, script, aika=15.0, *args):
        loppu = time.time() + aika
        viimeisin = None
        while time.time() < loppu:
            try:
                viimeisin = self.js(script, *args)
                if viimeisin:
                    return viimeisin
            except RuntimeError as e:
                viimeisin = str(e)
            time.sleep(0.3)
        return viimeisin if viimeisin else False

    def nappaile(self, teksti):
        acts = []
        for ch in teksti:
            k = "" if ch == "\n" else ch
            acts += [{"type": "keyDown", "value": k}, {"type": "keyUp", "value": k}]
        wd("POST", self.s + "/actions", {"actions": [{"type": "key", "id": "nappaimisto", "actions": acts}]})

    def klikkaa(self, css):
        e = wd("POST", self.s + "/element", {"using": "css selector", "value": css})
        wd("POST", self.s + f"/element/{e[ELEM]}/click", {})

    def sulje(self):
        try:
            wd("DELETE", self.s)
        except Exception:  # noqa: BLE001
            pass


def jf_tila():
    _, _, raw = request(JF, "GET", "/_test/state", {}, None)
    return json.loads(raw)


def main():
    tmp = tempfile.mkdtemp(prefix="deplex-tyopoyta-")
    asetukset = os.path.join(tmp, "config", "io.github.nrahkko.deplex.desktop")
    os.makedirs(asetukset)
    with open(os.path.join(asetukset, "asetukset.json"), "w") as f:
        json.dump({"palvelin": BASE + "/"}, f)
    polku = os.path.join(tmp, "bin")
    os.makedirs(polku)
    mpv_loki = os.path.join(tmp, "mpv.json")
    with open(os.path.join(polku, "mpv"), "w") as f:
        f.write(f"#!/bin/sh\nexec python3 {os.path.join(JUURI, 'tools', 'testi', 'mock_mpv.py')} \"$@\"\n")
    os.chmod(os.path.join(polku, "mpv"), 0o755)
    env = dict(os.environ, DISPLAY=":97", XDG_CONFIG_HOME=os.path.join(tmp, "config"), XDG_DATA_HOME=os.path.join(tmp, "data"),
               XDG_CACHE_HOME=os.path.join(tmp, "cache"), PATH=polku + os.pathsep + os.environ["PATH"], MOCK_MPV_LOKI=mpv_loki,
               LANG="fi_FI.UTF-8", WEBKIT_DISABLE_COMPOSITING_MODE="1",
               DEPLEX_EI_UPOTUSTA="1")
    xvfb = subprocess.Popen(["Xvfb", ":97", "-screen", "0", "1440x900x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    ajuri = subprocess.Popen([shutil.which("tauri-driver") or os.path.expanduser("~/.cargo/bin/tauri-driver")], env=env,
                             stdout=open(os.path.join(tmp, "ajuri.log"), "w"), stderr=subprocess.STDOUT)
    time.sleep(2)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-tyopoyta", "name": "Työpöytä Testi", "email": "tp@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    w = None
    try:
        w = Ikkuna()
        print("T1. Palvelimen sivu ja tunniste")
        check(w.odota("return location.origin === arguments[0]", 30, BASE), "ikkuna avaa palvelimen sivun", w.js("return location.href"))
        tunniste = w.js("return window.deplexTyopoyta || null")
        check(isinstance(tunniste, dict) and tunniste.get("mpv") is True and tunniste.get("versio")
              and tunniste.get("upotus") is False, "window.deplexTyopoyta (mpv: true, upotus: false)", tunniste)

        print("T2. Palvelimen sivu ei saa aloitussivun komentoja")
        r = w.js_async("const d=arguments[arguments.length-1];window.__TAURI_INTERNALS__.invoke('palvelin_hae').then(v=>d('sallittu:'+v),e=>d('kielletty:'+e))")
        check(str(r).startswith("kielletty"), "palvelin_hae kielletty palvelimen sivulta", r)

        print("T3. Kirjautuminen")
        w.mene(BASE + "/auth/login")
        # Uusi kanta: PIN-koodin asetus ja vahvistus; olemassa oleva tili: profiilin valinta ja PIN-koodi.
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
        check(vaiheet and vaiheet[-1] == "etusivu", "etusivu näkyy kirjautuneena", vaiheet)
        check(w.js("return location.origin") == BASE, "kirjautumisen jälkeen yhä palvelimen sivulla")

        print("T4. Elokuva mpv:hen")
        elokuvat = w.js_async("const d=arguments[arguments.length-1];fetch('/api/items?type=movie&limit=10').then(r=>r.json()).then(j=>d(j.items.map(m=>[m.name,m.id])))")
        nimi, mid = elokuvat[0]
        alku_rap = len(jf_tila()["reports"])
        w.mene(BASE + f"/katso/{mid}")
        check(w.odota("return !!document.querySelector('[data-soitin-valinta]')", 20), "ensimmäinen toisto kysyy soittimen",
              w.js("return document.body.innerText.slice(0,300)"))
        check(not os.path.exists(mpv_loki), "mpv ei käynnisty ennen valintaa")
        w.klikkaa("[data-valitse-soitin=mpv]")
        check(w.odota("return !!document.querySelector('[data-mpv]')", 20), "sivu kertoo toistosta mpv-ikkunassa", w.js("return document.body.innerText.slice(0,300)"))
        for _ in range(50):
            if os.path.exists(mpv_loki):
                break
            time.sleep(0.2)
        args = json.load(open(mpv_loki))["args"] if os.path.exists(mpv_loki) else []
        url = args[-1] if args else ""
        check(len(args) > 2 and args[-2] == "--" and url.startswith(BASE + "/"), "mpv saa oman palvelimen osoitteen viimeisenä", args)
        check("static=true" in url or "/stream" in url, "suora toisto (ei muunnosta)", url)
        check(any(a.startswith("--force-media-title=") and nimi in a for a in args), "otsikko mpv:lle", args)
        check(any(a.startswith("--input-ipc-server=") for a in args) and "--ytdl=no" in args, "IPC-pistoke ja ytdl pois", args)
        info = [e for e in jf_tila()["playback_infos"] if e.get("id") == mid and e.get("body")]
        prof = (info[-1].get("body") or {}).get("DeviceProfile", {}) if info else {}
        check(prof.get("Name") == "Deplex natiivi", "ydin pyysi natiiviprofiilia", prof.get("Name"))

        print("T5. Kohta raportoidaan mpv:n mukaan")
        time.sleep(13)
        progress = [e for e in jf_tila()["reports"][alku_rap:] if e["p"] == "/sessions/playing/progress"]
        tikit = [(e.get("body") or {}).get("PositionTicks", 0) for e in progress]
        check(any(t > 5 * 10_000_000 for t in tikit), "Playing/Progress mpv:n kohdalla (> 5 s)", tikit)

        print("T6. Lopeta toisto")
        pid = json.load(open(mpv_loki))["pid"]
        w.klikkaa("[data-mpv] .btn.primary")
        time.sleep(1.5)
        try:
            os.kill(pid, 0)
            elossa = True
        except OSError:
            elossa = False
        check(not elossa, "mpv suljettiin")
        stopped = [e for e in jf_tila()["reports"][alku_rap:] if e["p"] == "/sessions/playing/stopped"]
        check(len(stopped) >= 1, "lopetus raportoitiin", len(stopped))
        check(w.odota("return !document.querySelector('[data-mpv]')", 10), "soitinnäkymä suljettiin")

        print("T8. Valinta muistetaan")
        os.remove(mpv_loki)
        w.mene(BASE + f"/katso/{mid}")
        check(w.odota("return !!document.querySelector('[data-mpv]')", 20), "toinen toisto menee suoraan mpv:hen")
        check(not w.js("return !!document.querySelector('[data-soitin-valinta]')"), "valintaa ei kysytä uudelleen")
        for _ in range(50):
            if os.path.exists(mpv_loki):
                break
            time.sleep(0.2)
        check(os.path.exists(mpv_loki), "mpv käynnistyi")
        w.klikkaa("[data-mpv] .btn.primary")
        check(w.odota("return !document.querySelector('[data-mpv]')", 10), "soitinnäkymä suljettiin taas")

        print("T9. Kohdesivun tekstitysvalinta mpv:lle")
        for teksti, odotus in (("-1", "--sid=no"), ("3", "--sid=1"), ("4", "--sid=2")):
            if os.path.exists(mpv_loki):
                os.remove(mpv_loki)
            w.mene(BASE + f"/katso/{mid}?teksti={teksti}")
            for _ in range(100):
                if os.path.exists(mpv_loki):
                    break
                time.sleep(0.2)
            time.sleep(0.3)
            a = json.load(open(mpv_loki))["args"] if os.path.exists(mpv_loki) else []
            check([x for x in a if x.startswith("--sid=")] == [odotus], f"teksti={teksti} → {odotus}", a)
            if os.path.exists(mpv_loki):
                w.klikkaa("[data-mpv] .btn.primary")
                w.odota("return !document.querySelector('[data-mpv]')", 10)

        print("T7. Vieras osoite hylätään")
        r = w.js_async("const d=arguments[arguments.length-1];window.__TAURI_INTERNALS__.invoke('mpv_toista',{toisto:{url:'https://evil.example.com/x.mkv',otsikko:'x',alku:0,tekstitykset:[]}}).then(()=>d('ok'),e=>d('virhe:'+e))")
        check(str(r).startswith("virhe:") and "palvelimen" in str(r), "mpv_toista hylkää toisen palvelimen osoitteen", r)
    finally:
        if w:
            w.sulje()
        ajuri.terminate()
        xvfb.terminate()
        subprocess.run(["pkill", "-f", "mock_mpv.py"], check=False)
        shutil.rmtree(tmp, ignore_errors=True)
    print(f"\n{'Työpöytäsovellus toimii.' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
