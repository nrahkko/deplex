"""0.23.0: Sailfish-sovellus testiydintä vasten.

Ajetaan puhtaaseen tietokantaan (aja_testit.sh) testi-OIDC:tä ja testi-Jellyfiniä vasten.

  S1–S26  rajapintakerros (sailfish/qml/js/api.js) Nodella: pariliitetyn puhelimen tunnisteella koti, kirjastot,
          kohteet, toisto ja raportit, sarjat, haku, musiikki, merkinnät, tekstitysjäsennin, käännökset
  C1–C4   C++-osa (sailfish/src) Qt5:llä käännettynä, jos Qt5:n kehityspaketit ovat koneella: asetukset
          sovelluksen omaan hakemistoon, tunniste vain omalle palvelimelle, ei muille osoitteille
  K1–K3   käyttöliittymä samalla ohjelmalla Silica-tyngän päällä (sailfish_tynka/): oikea pääikkuna, käynnistys
          pariliitetyllä tunnisteella kotisivulle asti, jokainen sivu avataan oikealla datalla; QML-virheitä ei saa tulla
"""
import http.server
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, Browser, check, oidc_ctl  # noqa: E402
from laite_testi import OWNER_PIN, poll, start, tv  # noqa: E402

JUURI = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
PALVELIN = f"http://{CORE[0]}:{CORE[1]}"


def paritettu(b, csrf, nimi):
    st, js, _ = start(nimi)
    st, js2, _ = b.api("POST", "/api/laite/hyvaksy", {"code": js["code"], "approve": True, "name": nimi}, csrf=csrf)
    assert st == 200, (st, js2)
    st, js3, _ = poll(js["poll"])
    return js3["token"], js3["deviceId"]


def node_testi(tunniste):
    env = dict(os.environ, DEPLEX_PALVELIN=PALVELIN, DEPLEX_TUNNISTE=tunniste)
    out = subprocess.run(["node", os.path.join(JUURI, "tools", "testi", "sailfish_api.js")], capture_output=True, text=True, env=env, timeout=120)
    for rivi in out.stdout.splitlines():
        if rivi.startswith("OK "):
            check(rivi[3:], True)
        elif rivi.startswith("VIRHE "):
            check(rivi[6:].split(":")[0], False, rivi)
    check("Node-testi päättyi", out.returncode == 0, out.stdout[-800:] + out.stderr[-800:])


class Kirjaaja(http.server.BaseHTTPRequestHandler):
    otsakkeet = []

    def do_GET(self):  # noqa: N802
        Kirjaaja.otsakkeet.append(dict(self.headers))
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b"{}")

    def log_message(self, *a):
        pass


def qt_saatavilla():
    return shutil.which("pkg-config") and subprocess.run(["pkg-config", "--exists", "Qt5Quick", "Qt5Network"]).returncode == 0 and \
        any(os.path.exists(p) for p in ("/usr/lib/qt5/bin/moc", "/usr/lib/x86_64-linux-gnu/qt5/bin/moc"))


def cpp_testi(tunniste):
    if not qt_saatavilla():
        print("  (Qt5-kehityspaketteja ei ole: C++-osan testi ohitetaan)")
        return
    tyo = tempfile.mkdtemp(prefix="sfos-")
    src = os.path.join(JUURI, "sailfish", "src")
    moc = "/usr/lib/qt5/bin/moc" if os.path.exists("/usr/lib/qt5/bin/moc") else "/usr/lib/x86_64-linux-gnu/qt5/bin/moc"
    liput = subprocess.run(["pkg-config", "--cflags", "--libs", "Qt5Quick", "Qt5Qml", "Qt5Network", "Qt5Gui", "Qt5Core"],
                           capture_output=True, text=True).stdout.split()
    subprocess.run([moc, os.path.join(src, "asetukset.h"), "-o", os.path.join(tyo, "moc.cpp")], check=True)
    # 0.30.0: lataaja.h (offline-lataukset) ja paivitys.h (päivitysilmoitus) ovat myös QObjecteja.
    subprocess.run([moc, os.path.join(src, "lataaja.h"), "-o", os.path.join(tyo, "moc_lataaja.cpp")], check=True)
    subprocess.run([moc, os.path.join(src, "paivitys.h"), "-o", os.path.join(tyo, "moc_paivitys.cpp")], check=True)
    k = subprocess.run(["g++", "-std=c++14", "-fPIC", "-DDEPLEX_EI_SAILFISHAPP", '-DDEPLEX_VERSIO="0.0.0-testi"', "-I", src,
                        os.path.join(src, "harbour-deplex.cpp"), os.path.join(tyo, "moc.cpp"), os.path.join(tyo, "moc_lataaja.cpp"),
                        os.path.join(tyo, "moc_paivitys.cpp"), "-o", os.path.join(tyo, "deplex")] + liput,
                       capture_output=True, text=True)
    check("C1 C++-osa kääntyy (Qt5)", k.returncode == 0, k.stderr[-1500:])
    if k.returncode != 0:
        return

    vieras = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Kirjaaja)
    threading.Thread(target=vieras.serve_forever, daemon=True).start()
    vieras_osoite = f"http://127.0.0.1:{vieras.server_address[1]}"

    # Testi-QML: XHR omalle palvelimelle (vaatii tunnisteen) ja vieraalle osoitteelle (ei saa tunnistetta).
    os.makedirs(os.path.join(tyo, "qml"))
    with open(os.path.join(tyo, "qml", "harbour-deplex.qml"), "w") as f:
        f.write("""import QtQuick 2.6
Item {
    property int valmiit: 0
    function tulos(n, x) { console.log("TULOS " + n + " " + x); valmiit++; if (valmiit === 2) Qt.quit() }
    function hae(osoite, n) {
        var x = new XMLHttpRequest()
        x.onreadystatechange = function () { if (x.readyState === 4) tulos(n, x.status + " " + x.responseText.substring(0, 200)) }
        x.open("GET", osoite); x.send()
    }
    Component.onCompleted: { hae(asetukset.palvelin + "/api/me", "oma"); hae("%s/vieras", "vieras") }
}
""" % vieras_osoite)
    asetuskoti = os.path.join(tyo, "config")
    hakemisto = os.path.join(asetuskoti, "io.github.nrahkko", "harbour-deplex")
    os.makedirs(hakemisto)
    with open(os.path.join(hakemisto, "asetukset.ini"), "w") as f:
        f.write(f"[General]\npalvelin={PALVELIN}\ntunniste={tunniste}\nlaiteId=x\n")
    env = dict(os.environ, QT_QPA_PLATFORM="offscreen", XDG_CONFIG_HOME=asetuskoti, QT_QUICK_BACKEND="software")
    try:
        ajo = subprocess.run([os.path.join(tyo, "deplex")], cwd=tyo, capture_output=True, text=True, env=env, timeout=60)
        loki = ajo.stdout + ajo.stderr
    except subprocess.TimeoutExpired as e:
        loki = "AIKAKATKAISU " + str(e.stdout or b"")[-800:] + str(e.stderr or b"")[-800:]
    vieras.shutdown()
    oma = next((r for r in loki.splitlines() if "TULOS oma " in r), "")
    check("C2 omalle palvelimelle tunnisteella (asetukset luettu sovelluksen hakemistosta)", " 200 " in oma and '"account"' in oma, loki[-1500:])
    check("C3 vieraalle osoitteelle ei tunnistetta", len(Kirjaaja.otsakkeet) == 1 and "Authorization" not in Kirjaaja.otsakkeet[0], Kirjaaja.otsakkeet)
    check("C4 User-Agent kertoo sovelluksen ja version", Kirjaaja.otsakkeet and Kirjaaja.otsakkeet[0].get("User-Agent") == "DeplexSailfish/0.0.0-testi",
          Kirjaaja.otsakkeet)
    kayttoliittyma_testi(tyo, tunniste, asetuskoti)
    shutil.rmtree(tyo, ignore_errors=True)


def kayttoliittyma_testi(tyo, tunniste, asetuskoti):
    """Sovelluksen oma QML Silica-tyngän päällä. EnterKey on Silican C++-liiteominaisuus, jota tynkä ei voi tarjota:
    ne rivit poistetaan kopiosta."""
    ui = os.path.join(tyo, "ui")
    shutil.copytree(os.path.join(JUURI, "sailfish", "qml"), os.path.join(ui, "qml"))
    for kansio, _, tiedostot in os.walk(os.path.join(ui, "qml")):
        for t in tiedostot:
            if t.endswith(".qml"):
                p = os.path.join(kansio, t)
                rivit = [r for r in open(p, encoding="utf-8") if "EnterKey." not in r]
                open(p, "w", encoding="utf-8").writelines(rivit)

    def hae(polku):
        st, js, _ = tv("GET", polku, token=tunniste)
        assert st == 200, (polku, st, js)
        return js

    kirjastot = hae("/api/libraries")["libraries"]
    elokuvat = next(k for k in kirjastot if k["type"] == "movies")
    sarjat = next(k for k in kirjastot if k["type"] == "tvshows")
    elokuva = hae(f"/api/items?parentId={elokuvat['id']}&type=movie&start=0&limit=5")["items"][0]
    sarja = hae(f"/api/items?parentId={sarjat['id']}&type=series&start=0&limit=5")["items"][0]
    albumi = hae("/api/music/albums?start=0&limit=5")["items"][0]
    sivut = "file://" + os.path.join(ui, "qml", "pages") + "/"
    ohjelma = [
        {"sivu": sivut + "Kirjastot.qml"},
        {"sivu": sivut + "Kirjasto.qml", "ominaisuudet": {"kirjasto": elokuvat}},
        {"sivu": sivut + "Haku.qml"},
        {"sivu": sivut + "Kohde.qml", "ominaisuudet": {"kohdeId": elokuva["id"]}},
        {"sivu": sivut + "Kohde.qml", "ominaisuudet": {"kohdeId": sarja["id"]}},
        {"sivu": sivut + "Soitin.qml", "ominaisuudet": {"kohdeId": elokuva["id"], "alkuTicks": 0}},
        {"toiminto": "valitseTeksti", "argumentit": [None]},
        {"sivu": sivut + "SuoraTv.qml"},
        {"sivu": sivut + "Musiikki.qml"},
        {"sivu": sivut + "Albumi.qml", "ominaisuudet": {"albumiId": albumi["id"], "nimi": albumi["name"]}},
        {"sivu": sivut + "Asetukset.qml"},
        {"sivu": sivut + "Profiilit.qml"},
        # 0.30.0: lataukset ja päivitysilmoitus (palvelin 0.x > sovellus 0.0.0-testi: julkaisutiedot näkyvät).
        {"sivu": sivut + "Lataukset.qml"},
        {"sivu": sivut + "Paivitys.qml"},
    ]
    env = dict(os.environ, QT_QPA_PLATFORM="offscreen", XDG_CONFIG_HOME=asetuskoti, QT_QUICK_BACKEND="software",
               QML2_IMPORT_PATH=os.path.join(JUURI, "tools", "testi", "sailfish_tynka"))
    try:
        ajo = subprocess.run([os.path.join(tyo, "deplex"), "--sivut", json.dumps(ohjelma)], cwd=ui, capture_output=True,
                             text=True, env=env, timeout=120)
        loki = ajo.stdout + ajo.stderr
    except subprocess.TimeoutExpired as e:
        loki = "AIKAKATKAISU " + str(e.stdout or b"")[-1500:] + str(e.stderr or b"")[-1500:]
    rivit = loki.splitlines()
    avatut = [r.split("TYNKÄ sivu ", 1)[1] for r in rivit if "TYNKÄ sivu " in r]
    check("K1 käynnistys pariliitetyllä tunnisteella kotisivulle", any(a.endswith("Koti.qml") for a in avatut), avatut)
    check("K2 kaikki sivut avautuivat", "TYNKÄ valmis" in loki and len([a for a in avatut if a.startswith(sivut)]) >= 13, rivit[-30:])
    virheet = [r for r in rivit if "TYNKÄ-VIRHE" in r or (("/qml/" in r or "qml:" in r) and any(
        x in r for x in ("Error", "error", "Cannot", "Unable", "non-existent", "is not", "undefined", "null", "Invalid")))]
    check("K3 ei QML-virheitä", not virheet, virheet[:25])


def main():
    print("S0. Puhelin liitetään ja profiili valitaan")
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-sailfish", "name": "Sailfish Testi", "groups": ["role-admin"]}, "reset_sso": True})
    b = Browser()
    b.login(reauth=True)
    st, me, _ = b.api("GET", "/api/me")
    csrf, owner = me["csrf"], me["ownerId"]
    b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    b.api("POST", f"/api/profiles/{owner}/pin", {"pin": OWNER_PIN}, csrf=csrf)
    st, me, _ = b.api("GET", "/api/me")
    tunniste, _ = paritettu(b, me["csrf"], "Jolla")
    st, js, _ = tv("POST", "/api/session/profile", {"profileId": owner, "pin": OWNER_PIN}, token=tunniste)
    check("puhelin valitsee profiilin PIN-koodilla", st == 200, (st, js))

    print("S. Rajapintakerros (api.js)")
    node_testi(tunniste)
    print("C. C++-osa")
    cpp_testi(tunniste)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Sailfish: kaikki OK")


if __name__ == "__main__":
    main()
