"""0.34.0: työpöytäsovelluksen upotettu toisto (Linux, libmpv sovelluksen omassa ikkunassa) päästä päähän.

Ajetaan kuten tyopoyta_e2e.py (Xvfb + tauri-driver + testiympäristö), mutta oikealla libmpv:llä: video
puretaan ja piirretään sovellusikkunaan, ja sivun omat ohjaimet ovat sen päällä. Ohitetaan, jos libmpv puuttuu.
0.34.2: WebKitin kiihdytetty koostaminen on päällä (testi ei aseta WEBKIT_DISABLE_COMPOSITING_MODE-muuttujaa).

  U1 tunniste kertoo upotuksesta (upotus: true)
  U2 ensimmäinen toisto alkaa ikkunassa ilman soitinkyselyä
  U3 mpv toistaa (aika etenee, kesto tiedossa)
  U3b raidoilla on samat nimet kuin toistosivulla (0.34.2)
  U4 kuva näkyy ikkunassa (ruutukaappauksen keskikohta ei ole musta)
  U5 kohta raportoidaan ytimelle
  U6 tauko painikkeesta ja välilyönnistä
  U7 lopetus palaa sivulle, pysäyttää mpv:n ja raportoi lopetuksen
  U8 upotus_toista kieltäytyy toisen palvelimen osoitteesta
  U9 kohdesivulla valittu tekstitys on valittuna mpv:ssä: ei tekstitystä, tiedoston oma raita, erillinen tiedosto (0.42.3)
"""
import ctypes.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(__file__))
from api_testi import jf_ctl, oidc_ctl  # noqa: E402
from tyopoyta_e2e import BASE, FAILS, Ikkuna, check, jf_tila  # noqa: E402


def keskikohdan_kirkkaus(polku):
    """Ruutukaappauksen keskialueen keskikirkkaus 0–1 (ImageMagick). None, jos kaappausta ei saatu."""
    try:
        r = subprocess.run(["convert", polku, "-gravity", "center", "-crop", "40%x40%+0+0", "-format", "%[fx:mean]", "info:"],
                           capture_output=True, text=True, timeout=30)
        return float(r.stdout.strip())
    except (OSError, ValueError, subprocess.SubprocessError):
        return None


def elokuva_tekstityksilla(tmp):
    """Testielokuva, jossa on tiedoston omat suomen- ja englanninkieliset tekstitykset (testi-Jellyfinin raidat 3 ja 4)."""
    media = os.path.join(os.path.dirname(os.path.abspath(__file__)), "media")
    kohde = os.path.join(tmp, "elokuva_tekstit.webm")
    vtt = os.path.join(media, "tekstitys.vtt")
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", os.path.join(media, "elokuva.webm"), "-i", vtt, "-i", vtt,
                    "-map", "0", "-map", "1", "-map", "2", "-c", "copy", "-metadata:s:s:0", "language=fin", "-metadata:s:s:1", "language=eng", kohde],
                   check=True, timeout=60)
    return kohde


def main():
    if not ctypes.util.find_library("mpv"):
        print("libmpv puuttuu: upotetun toiston testi ohitetaan.")
        return
    tmp = tempfile.mkdtemp(prefix="deplex-upotus-")
    jf_ctl("/_test/elokuvatiedosto", {"polku": elokuva_tekstityksilla(tmp)})
    asetukset = os.path.join(tmp, "config", "io.github.nrahkko.deplex.desktop")
    os.makedirs(asetukset)
    with open(os.path.join(asetukset, "asetukset.json"), "w") as f:
        json.dump({"palvelin": BASE + "/"}, f)
    env = dict(os.environ, DISPLAY=":97", XDG_CONFIG_HOME=os.path.join(tmp, "config"), XDG_DATA_HOME=os.path.join(tmp, "data"),
               XDG_CACHE_HOME=os.path.join(tmp, "cache"), LANG="fi_FI.UTF-8")
    for pois in ("WEBKIT_DISABLE_COMPOSITING_MODE", "DEPLEX_EI_UPOTUSTA"):
        env.pop(pois, None)
    xvfb = subprocess.Popen(["Xvfb", ":97", "-screen", "0", "1280x800x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    ajuri = subprocess.Popen([shutil.which("tauri-driver") or os.path.expanduser("~/.cargo/bin/tauri-driver")], env=env,
                             stdout=open(os.path.join(tmp, "ajuri.log"), "w"), stderr=subprocess.STDOUT)
    time.sleep(2)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-upotus", "name": "Upotus Testi", "email": "up@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    w = None

    def kutsu(komento, args=None):
        return w.js_async("const d=arguments[arguments.length-1];window.__TAURI_INTERNALS__.invoke(arguments[0],arguments[1]||{})"
                          ".then(v=>d({ok:v}),e=>d({virhe:String(e)}))", komento, args or {})

    try:
        w = Ikkuna()
        print("U1. Tunniste")
        check(w.odota("return location.origin === arguments[0]", 30, BASE), "ikkuna avaa palvelimen sivun", w.js("return location.href"))
        tunniste = w.js("return window.deplexTyopoyta || null")
        check(isinstance(tunniste, dict) and tunniste.get("upotus") is True, "window.deplexTyopoyta (upotus: true)", tunniste)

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
        check(vaiheet and vaiheet[-1] == "etusivu", "kirjautuminen", vaiheet)

        print("U2. Toisto ikkunassa")
        elokuvat = w.js_async("const d=arguments[arguments.length-1];fetch('/api/items?type=movie&limit=50').then(r=>r.json()).then(j=>d(j.items.map(m=>[m.name,m.id])))")
        # Testikirjaston värikuvioelokuva (osa muista on tarkoituksella mustia).
        nimi, mid = next((e for e in elokuvat if e[0] == "Revontulten yö"), elokuvat[0])
        alku_rap = len(jf_tila()["reports"])
        w.mene(BASE + f"/katso/{mid}")
        check(w.odota("return !!document.querySelector('[data-upotettu]')", 25), "upotettu soitin avautuu",
              w.js("return document.body.innerText.slice(0,300)"))
        check(not w.js("return !!document.querySelector('[data-soitin-valinta]')"), "soitinta ei kysytä, kun upotus on saatavilla")
        check("upotettu-toisto" in (w.js("return document.documentElement.className") or ""), "sivu on läpinäkyvä videon kohdalta")
        check(nimi in (w.js("return document.querySelector('[data-upotettu]').innerText") or ""), "otsikko näkyy", nimi)

        print("U3. mpv toistaa")
        tila = {}
        for _ in range(40):
            tila = kutsu("upotus_tila").get("ok") or {}
            if tila.get("aika", 0) > 3:
                break
            time.sleep(0.5)
        check(tila.get("kaynnissa") is True and tila.get("aika", 0) > 3, "aika etenee", tila)
        check(tila.get("kesto", 0) > 10, "kesto tiedossa", tila.get("kesto"))

        print("U3b. Raitojen nimet (0.34.2)")
        w.js("document.querySelector('[data-upotettu]').dispatchEvent(new MouseEvent('mousemove',{bubbles:true}))")
        nimet = w.js("return [...document.querySelectorAll('[data-upotettu-teksti] option, [data-upotettu-aani] option')].map(o=>o.textContent.trim())")
        check(nimet and not any(n.startswith("#") or ".vtt" in n.lower() for n in nimet), "raidoilla on luettavat nimet, ei tiedostonimeä", nimet)

        print("U4. Kuva ikkunassa")
        kuva = os.path.join(tmp, "ruutu.png")
        subprocess.run(["import", "-display", ":97", "-window", "root", kuva], check=False, timeout=30)
        kirkkaus = keskikohdan_kirkkaus(kuva)
        if kirkkaus is None:
            print("  (ImageMagick puuttuu: kuvan tarkistus ohitetaan)")
        else:
            check(kirkkaus > 0.15, "videokuva näkyy (keskikohta ei ole musta)", kirkkaus)

        print("U5. Kohta raportoidaan")
        time.sleep(11)
        tikit = [(e.get("body") or {}).get("PositionTicks", 0) for e in jf_tila()["reports"][alku_rap:]
                 if e["p"] == "/sessions/playing/progress"]
        check(any(t > 3 * 10_000_000 for t in tikit), "Playing/Progress upotetun soittimen kohdalla", tikit)

        print("U6. Tauko")
        w.js("document.querySelector('[data-upotettu]').dispatchEvent(new MouseEvent('mousemove',{bubbles:true}))")
        time.sleep(0.5)
        w.klikkaa("[data-upotettu-tauko]")
        time.sleep(1.2)
        check((kutsu("upotus_tila").get("ok") or {}).get("tauko") is True, "painike pysäyttää")
        w.nappaile(" ")
        time.sleep(1.2)
        check((kutsu("upotus_tila").get("ok") or {}).get("tauko") is False, "välilyönti jatkaa")

        print("U6b. Äänenvoimakkuus (0.41.0)")
        w.js("document.querySelector('[data-upotettu]').dispatchEvent(new MouseEvent('mousemove',{bubbles:true}))")
        check(w.js("return !!document.querySelector('[data-upotettu-voimakkuus]')"), "voimakkuuden liukusäädin näkyy")
        w.js("const e=document.querySelector('[data-upotettu-voimakkuus]');e.value='40';e.dispatchEvent(new Event('input',{bubbles:true}))")
        time.sleep(1.2)
        check(abs(((kutsu("upotus_tila").get("ok") or {}).get("voimakkuus") or 0) - 40) < 1, "liukusäädin muuttaa mpv:n voimakkuutta",
              (kutsu("upotus_tila").get("ok") or {}).get("voimakkuus"))

        print("U7. Lopetus")
        w.js("document.querySelector('[data-upotettu]').dispatchEvent(new MouseEvent('mousemove',{bubbles:true}))")
        time.sleep(0.5)
        w.klikkaa("[data-upotettu-lopeta]")
        check(w.odota("return !document.querySelector('[data-upotettu]')", 10), "soitin suljettiin")
        check("upotettu-toisto" not in (w.js("return document.documentElement.className") or ""), "sivu ei ole enää läpinäkyvä")
        time.sleep(1)
        check((kutsu("upotus_tila").get("ok") or {}).get("kaynnissa") is False, "mpv pysähtyi")
        stopped = [e for e in jf_tila()["reports"][alku_rap:] if e["p"] == "/sessions/playing/stopped"]
        check(len(stopped) >= 1, "lopetus raportoitiin", len(stopped))

        print("U8. Vieras osoite hylätään")
        r = kutsu("upotus_toista", {"toisto": {"url": "https://evil.example.com/x.mkv", "otsikko": "x", "alku": 0, "tekstitykset": []}})
        check("virhe" in r and "palvelimen" in r["virhe"], "upotus_toista hylkää toisen palvelimen osoitteen", r)

        print("U9. Kohdesivun tekstitysvalinta (0.42.3)")
        # Kaksi erillistä tiedostoa, joista ensimmäinen ei avaudu: valinta osuu silti oikeaan.
        for tiedosto in ("puuttuu", "en"):
            jf_ctl("/_test/subtitles", {"sidecar": {"id": mid, "name": f"{nimi}.{tiedosto}.srt"}})
        for teksti, odotus in (("-1", []), ("3", [(1, False)]), ("4", [(2, False)]), ("6", [(3, True)])):
            w.mene(BASE + f"/katso/{mid}?alusta=1&teksti={teksti}")
            tila = {}
            for _ in range(40):
                tila = kutsu("upotus_tila").get("ok") or {}
                if tila.get("kaynnissa") and tila.get("aika", 0) > 1 and len(tila.get("tekstit") or []) == 3:
                    break
                time.sleep(0.5)
            valitut = [(r["id"], r["ulkoinen"]) for r in tila.get("tekstit") or [] if r["valittu"]]
            check(len(tila.get("tekstit") or []) == 3 and valitut == odotus, f"teksti={teksti} → {odotus or 'ei tekstitystä'}", tila)
            w.js("document.querySelector('[data-upotettu]')?.dispatchEvent(new MouseEvent('mousemove',{bubbles:true}))")
            time.sleep(0.5)
            w.klikkaa("[data-upotettu-lopeta]")
            w.odota("return !document.querySelector('[data-upotettu]')", 10)
            time.sleep(1)
            check((kutsu("upotus_tila").get("ok") or {}).get("kaynnissa") is False, "mpv pysähtyi", kutsu("upotus_tila"))
    finally:
        jf_ctl("/_test/elokuvatiedosto", {"polku": None})
        jf_ctl("/_test/subtitles", {"reset": True})
        if w:
            w.sulje()
        ajuri.terminate()
        xvfb.terminate()
        shutil.rmtree(tmp, ignore_errors=True)
    print(f"\n{'Upotettu toisto toimii.' if not FAILS else 'VIRHEITÄ: ' + str(len(FAILS))}")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
