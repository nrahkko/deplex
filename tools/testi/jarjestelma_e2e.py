"""0.40.0: työpöytäsovelluksen työpöytäpalvelut (Linux) päästä päähän oikealla D-Bus-istunnolla.

Ajetaan omassa D-Bus-istunnossa (skripti käynnistää itsensä `dbus-run-session`-komennolla) testiympäristöä vasten
Xvfb:ssä tauri-driverin kautta, oikealla libmpv:llä. Työpöydän palvelut ovat jäljitelmiä (mock_tyopoyta_dbus.py):
näytönsäästäjä, ilmoitukset ja ilmoitusalueen näyttäjä. Ohitetaan, jos libmpv puuttuu.

  J1 tunniste kertoo työpöytäpalveluista (jarjestelma: true); asetukset sovelluksesta
  J2 ilmoitus palvelimen sivulta: sovellus "Deplex", tahti rajattu, asetuksesta pois
  J3 ikkunatoisto julkaisee soitinpaneelin (MPRIS): nimi, kansikuva, tila, pituus
  J4 näytönsäästäjä estetään toiston ajaksi ja vapautetaan tauolla
  J5 paneelista tauko, jatko ja kelaus ohjaavat mpv:tä
  J6 paneelin Stop lopettaa toiston sivun kautta (lopetus raportoidaan), ja paneeli katoaa
  J7 selaimen soitin pyytää näytön eston sivulta (nayton_esto)
  J8 Asetukset → Tämä laite näyttää työpöydän valinnat
  J9 toinen käynnistys ei avaa toista ikkunaa
  J10 sulkeminen ilmoitusalueelle (valinta päällä): ikkuna piiloon, ilmoitus, toinen käynnistys tuo takaisin
  J12 ei valikkoriviä (Linux): toiminnot Asetukset → Tämä laite -sivulla ja näppäimissä; ikkunan nimi (WM_CLASS)
      Deplex, jotta työpöytä löytää kuvakkeen
  (Latausilmoitus: tyopoyta_lataus_e2e.py D1b, kun se ajetaan D-Bus-istunnossa jäljitelmän kanssa.)

`dbus-run-session -- python3 tools/testi/jarjestelma_e2e.py` (tarvitsee lisäksi python-xlibin ja python3.12:n gi:n).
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
from api_testi import oidc_ctl  # noqa: E402
from tyopoyta_e2e import BASE, BIN, FAILS, Ikkuna, check, jf_tila  # noqa: E402

TESTIT = os.path.dirname(os.path.abspath(__file__))


def gdbus(*args):
    r = subprocess.run(["gdbus", "call", "--session", *args], capture_output=True, text=True, timeout=10)
    return r.stdout.strip() or r.stderr.strip()


def mpris_nimi():
    nimet = gdbus("--dest", "org.freedesktop.DBus", "--object-path", "/org/freedesktop/DBus", "--method", "org.freedesktop.DBus.ListNames")
    for osa in nimet.replace("[", "").replace("]", "").replace("(", "").replace(")", "").split(","):
        n = osa.strip().strip("'")
        if n.startswith("org.mpris.MediaPlayer2.deplex."):
            return n
    return None


def mpris(nimi, ominaisuus):
    return gdbus("--dest", nimi, "--object-path", "/org/mpris/MediaPlayer2", "--method", "org.freedesktop.DBus.Properties.Get",
                 "org.mpris.MediaPlayer2.Player", ominaisuus)


def mpris_kutsu(nimi, metodi, *args):
    return gdbus("--dest", nimi, "--object-path", "/org/mpris/MediaPlayer2", "--method", f"org.mpris.MediaPlayer2.Player.{metodi}", *args)


def sulje_ikkuna(env):
    """Ikkunan sulkupainike: WM_DELETE_WINDOW-viesti (Xvfb:ssä ei ole ikkunamanageria)."""
    from Xlib import X, display, protocol
    d = display.Display(env["DISPLAY"])
    wm_delete, wm_protocols = d.intern_atom("WM_DELETE_WINDOW"), d.intern_atom("WM_PROTOCOLS")
    idt = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^Deplex$"], env=env, capture_output=True, text=True).stdout.split()
    lahetetty = []
    for wid in idt:
        ikkuna = d.create_resource_object("window", int(wid))
        # Vain ylätason ikkuna, joka ottaa sulkuviestin vastaan (GTK:lla voi olla useampi samanniminen X-ikkuna).
        if wm_delete not in (ikkuna.get_wm_protocols() or []):
            continue
        lahetetty.append(wid)
        ev = protocol.event.ClientMessage(window=ikkuna, client_type=wm_protocols, data=(32, [wm_delete, X.CurrentTime, 0, 0, 0]))
        ikkuna.send_event(ev, event_mask=X.NoEventMask)
    d.flush()
    d.close()
    return idt, lahetetty


def odota(ehto, aika=15.0):
    loppu = time.time() + aika
    while time.time() < loppu:
        v = ehto()
        if v:
            return v
        time.sleep(0.3)
    return None


def main():
    if not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        os.execvp("dbus-run-session", ["dbus-run-session", "--", sys.executable, *sys.argv])
    if not ctypes.util.find_library("mpv"):
        print("libmpv puuttuu: työpöytäpalvelujen testi ohitetaan.")
        return
    tmp = tempfile.mkdtemp(prefix="deplex-jarjestelma-")
    asetukset = os.path.join(tmp, "config", "io.github.nrahkko.deplex.desktop")
    os.makedirs(asetukset)
    with open(os.path.join(asetukset, "asetukset.json"), "w") as f:
        json.dump({"palvelin": BASE + "/"}, f)
    loki = os.path.join(tmp, "dbus.json")
    env = dict(os.environ, DISPLAY=":97", XDG_CONFIG_HOME=os.path.join(tmp, "config"), XDG_DATA_HOME=os.path.join(tmp, "data"),
               XDG_CACHE_HOME=os.path.join(tmp, "cache"), LANG="fi_FI.UTF-8", MOCK_DBUS_LOKI=loki)
    for pois in ("WEBKIT_DISABLE_COMPOSITING_MODE", "DEPLEX_EI_UPOTUSTA", "DEPLEX_EI_JARJESTELMAA"):
        env.pop(pois, None)
    palvelut = subprocess.Popen(["/usr/bin/python3.12", os.path.join(TESTIT, "mock_tyopoyta_dbus.py")], env=env, stdout=subprocess.PIPE, text=True)
    palvelut.stdout.readline()

    def dbus_loki():
        try:
            with open(loki) as f:
                return json.load(f)
        except (OSError, ValueError):
            return {"inhibit": [], "uninhibit": [], "notify": [], "sni": []}

    xvfb = subprocess.Popen(["Xvfb", ":97", "-screen", "0", "1280x800x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    ajuri = subprocess.Popen([shutil.which("tauri-driver") or os.path.expanduser("~/.cargo/bin/tauri-driver")], env=env,
                             stdout=open(os.path.join(tmp, "ajuri.log"), "w"), stderr=subprocess.STDOUT)
    time.sleep(2)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-jarjestelma", "name": "Järjestelmä Testi", "email": "jt@example.test",
                                      "groups": ["role-admin"]}, "reset_sso": True})
    w = None

    def kutsu(komento, args=None):
        return w.js_async("const d=arguments[arguments.length-1];window.__TAURI_INTERNALS__.invoke(arguments[0],arguments[1]||{})"
                          ".then(v=>d({ok:v===undefined?null:v}),e=>d({virhe:String(e)}))", komento, args or {})

    try:
        w = Ikkuna()
        print("J1. Tunniste ja asetukset")
        check(w.odota("return location.origin === arguments[0]", 30, BASE), "ikkuna avaa palvelimen sivun", w.js("return location.href"))
        tunniste = w.js("return window.deplexTyopoyta || null")
        check(isinstance(tunniste, dict) and tunniste.get("jarjestelma") is True and tunniste.get("valikko") is False,
              "window.deplexTyopoyta (jarjestelma: true, valikko: false)", tunniste)
        a = kutsu("tyopoyta_asetukset")
        check(a.get("ok") == {"ilmoitukset": True, "taustalle": False, "ilmoitusalue": True}, "oletusasetukset, ilmoitusalue näkyy", a)
        check(len(dbus_loki()["sni"]) >= 1, "kuvake rekisteröityi ilmoitusalueelle", dbus_loki()["sni"])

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

        print("J2. Ilmoitukset")
        r = kutsu("ilmoita", {"otsikko": "Tallenne valmis", "teksti": "Uutiset <b>klo 21</b>"})
        n = odota(lambda: dbus_loki()["notify"], 5)
        check(r.get("ok", "x") is None and n and n[0]["app"] == "Deplex" and n[0]["otsikko"] == "Tallenne valmis", "ilmoitus näkyy työpöydällä", (r, n))
        check(n and "<" not in n[0]["teksti"] and "Deplex" in n[0]["vihjeet"].get("desktop-entry", ""), "teksti siistitty, työpöytätiedosto mukana", n and n[0])
        tulokset = [kutsu("ilmoita", {"otsikko": f"Testi {i}", "teksti": ""}) for i in range(7)]
        check(any("liikaa" in str(t.get("virhe", "")) for t in tulokset), "tahti rajattu (6 minuutissa)", tulokset)
        kutsu("tyopoyta_asetukset_aseta", {"asetukset": {"ilmoitukset": False, "taustalle": False, "ilmoitusalue": True}})
        ennen = len(dbus_loki()["notify"])
        time.sleep(61)
        kutsu("ilmoita", {"otsikko": "Ei pidä näkyä", "teksti": ""})
        time.sleep(1.5)
        check(len(dbus_loki()["notify"]) == ennen, "ilmoitukset pois asetuksesta", dbus_loki()["notify"][ennen:])
        kutsu("tyopoyta_asetukset_aseta", {"asetukset": {"ilmoitukset": True, "taustalle": False, "ilmoitusalue": True}})

        print("J3. Soitinpaneeli (MPRIS)")
        check(mpris_nimi() is None, "ei paneelia ennen toistoa")
        elokuvat = w.js_async("const d=arguments[arguments.length-1];fetch('/api/items?type=movie&limit=50').then(r=>r.json()).then(j=>d(j.items.map(m=>[m.name,m.id])))")
        nimi, mid = next((e for e in elokuvat if e[0] == "Revontulten yö"), elokuvat[0])
        w.mene(BASE + f"/katso/{mid}")
        check(w.odota("return !!document.querySelector('[data-upotettu]')", 25), "ikkunatoisto alkaa")
        pn = odota(mpris_nimi, 10)
        check(pn is not None, "paneeli julkaistu (org.mpris.MediaPlayer2.deplex.*)", pn)
        if pn:
            check(odota(lambda: "Playing" in mpris(pn, "PlaybackStatus"), 8), "tila Playing", mpris(pn, "PlaybackStatus"))
            meta = odota(lambda: (lambda m: m if "mpris:length" in m else None)(mpris(pn, "Metadata")), 8) or mpris(pn, "Metadata")
            check(nimi in meta, "nimi paneelissa", meta[:300])
            check(f"'mpris:artUrl': <'{BASE}/" in meta, "kansikuva oman palvelimen osoitteena", meta[:400])
            check("mpris:length" in meta, "pituus tiedossa", meta[:300])
            ident = gdbus("--dest", pn, "--object-path", "/org/mpris/MediaPlayer2", "--method", "org.freedesktop.DBus.Properties.Get", "org.mpris.MediaPlayer2", "Identity")
            check("Deplex" in ident, "Identity = Deplex", ident)

            print("J4. Näytönsäästäjän esto")
            check(odota(lambda: len(dbus_loki()["inhibit"]) >= 1, 5), "esto toiston aikana", dbus_loki())
            check(dbus_loki()["inhibit"] and dbus_loki()["inhibit"][-1][0] == "Deplex", "esto sovelluksen nimellä", dbus_loki()["inhibit"])

            print("J5. Ohjaus paneelista")
            seuranta = subprocess.Popen(["gdbus", "monitor", "--session", "--dest", pn], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            time.sleep(0.5)
            mpris_kutsu(pn, "Pause")
            check(odota(lambda: (kutsu("upotus_tila").get("ok") or {}).get("tauko") is True, 5), "Pause → mpv tauolla")
            time.sleep(2)
            seuranta.terminate()
            tapahtumat = seuranta.communicate(timeout=5)[0]
            check("PropertiesChanged ('org.mpris.MediaPlayer2.Player'" in tapahtumat and "'PlaybackStatus': <'Paused'>" in tapahtumat,
                  "paneelille kerrotaan muutos (PropertiesChanged)", tapahtumat[-600:])
            check(odota(lambda: "Paused" in mpris(pn, "PlaybackStatus"), 5), "tila Paused")
            check(odota(lambda: len(dbus_loki()["uninhibit"]) >= 1, 5), "esto vapautettu tauolla", dbus_loki())
            mpris_kutsu(pn, "PlayPause")
            check(odota(lambda: (kutsu("upotus_tila").get("ok") or {}).get("tauko") is False, 5), "PlayPause → toisto jatkuu")
            ennen = (kutsu("upotus_tila").get("ok") or {}).get("aika", 0)
            kesto = (kutsu("upotus_tila").get("ok") or {}).get("kesto", 0)
            mpris_kutsu(pn, "Seek", "3000000")
            check(odota(lambda: (kutsu("upotus_tila").get("ok") or {}).get("aika", 0) >= ennen + 2.5, 6), "Seek +3 s",
                  (ennen, kesto, kutsu("upotus_tila").get("ok", {}).get("aika")))
            check(odota(lambda: len(dbus_loki()["inhibit"]) >= 2, 5), "esto uudelleen jatkettaessa", dbus_loki())

            print("J6. Stop paneelista")
            alku_rap = len(jf_tila()["reports"])
            mpris_kutsu(pn, "Stop")
            check(w.odota("return !location.pathname.startsWith('/katso/')", 10), "toistosivulta palattiin", w.js("return location.pathname"))
            check(odota(lambda: mpris_nimi() is None, 6), "paneeli poistui", mpris_nimi())
            stopped = [e for e in jf_tila()["reports"][alku_rap:] if e["p"] == "/sessions/playing/stopped"]
            check(len(stopped) >= 1, "lopetus raportoitiin", jf_tila()["reports"][alku_rap:])
            check(odota(lambda: len(dbus_loki()["uninhibit"]) >= 2, 5), "esto vapautettu lopetuksessa", dbus_loki())

        print("J7. Selaimen soittimen esto")
        ennen = len(dbus_loki()["inhibit"])
        kutsu("nayton_esto", {"paalla": True})
        check(odota(lambda: len(dbus_loki()["inhibit"]) > ennen, 5), "nayton_esto(true) estää", dbus_loki())
        ennen_v = len(dbus_loki()["uninhibit"])
        kutsu("nayton_esto", {"paalla": False})
        check(odota(lambda: len(dbus_loki()["uninhibit"]) > ennen_v, 5), "nayton_esto(false) vapauttaa", dbus_loki())

        print("J8. Asetukset")
        w.mene(BASE + "/asetukset?osio=laite")
        check(w.odota("return !!document.querySelector('[data-tyopoyta-jarjestelma]')", 15), "Tämä laite: työpöydän valinnat",
              w.js("return document.body.innerText.slice(0,400)"))
        check(w.js("return document.querySelector('[data-tyopoyta-ilmoitukset]').checked") is True, "ilmoitukset päällä")
        check(w.js("return document.querySelector('[data-tyopoyta-taustalle]').disabled") is False, "ilmoitusaluevalinta käytettävissä")

        print("J12. Ei valikkoriviä, ikkunan nimi")
        check(w.js("return document.querySelectorAll('[data-tyopoyta-toiminnot] [data-toiminto]').length") == 3, "Vaihda palvelin, Lataukset, Televisioon")
        r = kutsu("sovellus_toiminto", {"toiminto": "rm -rf"})
        check("tuntematon" in str(r.get("virhe", "")), "tuntematon toiminto hylätään", r)
        w.klikkaa("[data-toiminto='lataukset']")
        check(w.odota("return /lataukset\\.html$/.test(location.pathname)", 10), "Lataukset-painike avaa sovelluksen lataukset", w.js("return location.href"))
        w.mene(BASE + "/")
        w.odota("return location.origin === arguments[0]", 15, BASE)
        idt = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^Deplex$"], env=env, capture_output=True, text=True).stdout.split()
        luokka = subprocess.run(["xprop", "-id", idt[0], "WM_CLASS"], env=env, capture_output=True, text=True).stdout if idt else ""
        check('"Deplex"' in luokka, "WM_CLASS = Deplex (sama kuin .desktop-tiedoston StartupWMClass)", luokka)
        korkeus = w.js("return [window.innerHeight, window.outerHeight]")
        check(korkeus and abs(korkeus[0] - korkeus[1]) < 4, "sivu täyttää ikkunan (ei valikkoriviä)", korkeus)

        print("J9. Toinen käynnistys")
        toinen = subprocess.run([BIN], env=env, capture_output=True, timeout=30)
        check(toinen.returncode == 0, "toinen käynnistys loppuu heti", toinen.returncode)
        ikkunat = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^Deplex$"], env=env, capture_output=True, text=True).stdout.split()
        check(len(ikkunat) == 1, "yksi ikkuna", ikkunat)

        print("J10. Sulkeminen ilmoitusalueelle")
        kutsu("tyopoyta_asetukset_aseta", {"asetukset": {"ilmoitukset": True, "taustalle": True, "ilmoitusalue": True}})
        time.sleep(61)
        ennen = len(dbus_loki()["notify"])
        nakyvat = lambda: subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^Deplex$"], env=env, capture_output=True, text=True).stdout.strip()
        # Ilman ikkunamanageria GTK ei aina käsittele ensimmäistä sulkuviestiä: yritetään muutaman kerran.
        for _ in range(4):
            sulje_ikkuna(env)
            if odota(lambda: not nakyvat(), 3):
                break
        check(odota(lambda: not nakyvat(), 3),
              "ikkuna piilossa", (subprocess.run(["xdotool", "search", "--name", "Deplex"], env=env, capture_output=True, text=True).stdout,
                                  kutsu("tyopoyta_asetukset"), open(os.path.join(asetukset, "asetukset.json")).read()))
        check(odota(lambda: any("auki" in x["otsikko"] for x in dbus_loki()["notify"][ennen:]), 5), "ilmoitus: Deplex on yhä auki", dbus_loki()["notify"][ennen:])
        check(w.js("return location.origin") == BASE, "sovellus yhä käynnissä")
        subprocess.run([BIN], env=env, capture_output=True, timeout=30)
        check(odota(lambda: subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^Deplex$"], env=env, capture_output=True, text=True).stdout.strip(), 6),
              "toinen käynnistys tuo ikkunan takaisin")
    finally:
        if w:
            try:
                from tyopoyta_e2e import wd
                wd("DELETE", w.s)
            except Exception:
                pass
        ajuri.terminate()
        xvfb.terminate()
        palvelut.terminate()
    print()
    if FAILS:
        print(f"VIRHEITÄ {len(FAILS)}: " + ", ".join(FAILS))
        sys.exit(1)
    print("KAIKKI OK")


if __name__ == "__main__":
    main()
