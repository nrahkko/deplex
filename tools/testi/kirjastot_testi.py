#!/usr/bin/env python3
"""Kirjastojen yhdistäminen (päätös 20.10.2026: "elokuvat vain Elokuvat").

Käynnistää pinon kolmella elokuvakirjastolla, luo lapsiprofiilit, joiden kirjastot
osuvat yhdistettäviin, ja käynnistää ytimen uudelleen yhdistetyillä asetuksilla.
Tarkistaa: vanhat kirjastot poistuivat ja kansiot siirtyivät, profiilien
kirjastovalinnat siirtyivät (ilman kaksoiskappaleita), Jellyfinin politiikat
päivittyivät, ja kirjasto, jonka kansio ei siirtynyt minnekään, säilyi.
Testipalvelin jäljittelee Jellyfin 12.2:n välimuistia: poistettu kirjasto näkyy
käyttäjälle, kunnes ylätason tarkistus on ajettu kahdesti (tuotannon löydös 20.10.).
Ajo: python3 tools/testi/kirjastot_testi.py (tyhjä tietokanta, aja_testit.sh hoitaa).
"""
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import Browser, FAILS, check, jf_log, jf_state  # noqa: E402

JUURI = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
ENNEN = ("Elokuvat|movies|/media/elokuvat;Elokuvat suomeksi|movies|/media/elokuvat-suomeksi;"
         "Elokuvat saameksi|movies|/media/elokuvat-saameksi;Sarjat|tvshows|/media/sarjat;"
         "Kotivideot|homevideos|/media/koti;Musiikki|music|/media/musiikki")
JALKEEN = ("Elokuvat|movies|/media/elokuvat,/media/elokuvat-suomeksi,/media/elokuvat-saameksi;"
           "Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki")


def kaynnista(kirjastot, tila="kaikki"):
    env = dict(os.environ, TESTI_KIRJASTOT=kirjastot)
    subprocess.run(["sh", "tools/testi/kaynnista.sh", tila], cwd=JUURI, env=env, check=True, stdout=subprocess.DEVNULL)
    time.sleep(1.5)  # alustus ja profiilien politiikat taustalla


def politiikka(nimi_alku):
    for u in jf_state()["users"].values():
        if u["Name"].startswith(nimi_alku):
            return u["Policy"]
    return None


def main():
    print("1. Lähtötilanne: kolme elokuvakirjastoa")
    kaynnista(ENNEN)
    b = Browser()
    st, _ = b.login()
    st, me, _ = b.api("GET", "/api/me")
    csrf, owner = me["csrf"], me["ownerId"]
    b.api("POST", "/api/session/profile", {"profileId": owner}, csrf=csrf)
    b.api("POST", f"/api/profiles/{owner}/pin", {"pin": "2468"}, csrf=csrf)
    st, libs, _ = b.api("GET", "/api/libraries")
    lib = {x["name"]: x["id"] for x in libs["libraries"]}
    check("lähtötilanteessa kolme elokuvakirjastoa ja kotivideot",
          {"Elokuvat", "Elokuvat suomeksi", "Elokuvat saameksi", "Kotivideot"} <= set(lib), sorted(lib))
    st, lapsi, _ = b.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat suomeksi"], lib["Elokuvat saameksi"], lib["Musiikki"]]}, csrf=csrf)
    st2, toinen, _ = b.api("POST", "/api/profiles", {"name": "Toinen", "kind": "child", "maxRating": "12",
                                                     "allowedLibraries": [lib["Elokuvat"], lib["Elokuvat suomeksi"], lib["Kotivideot"]]}, csrf=csrf)
    check("lapsiprofiilit luotu", st == 200 and st2 == 200, (st, st2))
    # Jellyfin-käyttäjä syntyy profiilin ensimmäisellä avauksella.
    for p in (lapsi, toinen):
        b.api("POST", "/api/session/profile", {"profileId": p["id"]}, csrf=csrf)
    b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)

    print("2. Ydin uudelleen: elokuvat yhdeksi kirjastoksi")
    s0 = jf_state()
    refreshes, ops_alku = s0["refreshes"], len(s0["lib_ops"])
    kaynnista(JALKEEN, "vain-ydin")
    s = jf_state()
    ops = s["lib_ops"][ops_alku:]
    polut = [i for i, o in enumerate(ops) if o["op"] == "polku"]
    poistot_ops = [i for i, o in enumerate(ops) if o["op"] == "poisto"]
    check("kansiot lisättiin Elokuviin ennen vanhojen kirjastojen poistoa",
          len(polut) == 2 and len(poistot_ops) == 2 and max(polut) < min(poistot_ops), ops)
    check("viimeinen poisto päivittää Jellyfinin näkymät (refreshLibrary=true)",
          [ops[i]["refresh"] for i in poistot_ops] == [False, True], ops)
    check("poistetut kirjastot eivät jää Jellyfinin näkymiin", s["stale_views"] == [], s["stale_views"])
    folders = s["folders"]
    check("vain yksi elokuvakirjasto, kotivideot säilyivät (kansio ei siirtynyt minnekään)",
          sorted(folders) == ["Elokuvat", "Kotivideot", "Musiikki", "Sarjat"], sorted(folders))
    check("kaikki kolme kansiota Elokuvissa", sorted(folders["Elokuvat"]["Locations"]) ==
          ["/media/elokuvat", "/media/elokuvat-saameksi", "/media/elokuvat-suomeksi"], folders["Elokuvat"]["Locations"])
    check("kirjastot skannataan uudelleen", s["refreshes"] > refreshes, (refreshes, s["refreshes"]))
    poistot = [e for e in jf_log() if e["m"] == "DELETE" and e["p"].lower() == "/library/virtualfolders"]
    check("vain yhdistetyt kirjastot poistettiin", len(poistot) == 2, poistot)
    elokuvat = folders["Elokuvat"]["ItemId"]

    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    csrf = me["csrf"]
    b.api("POST", "/api/session/profile", {"profileId": owner, "pin": "2468"}, csrf=csrf)
    st, profs, _ = b.api("GET", "/api/profiles")
    by = {p["name"]: p for p in profs["profiles"]}
    check("lapsen kirjastovalinnat siirtyivät Elokuviin", sorted(by["Lapsi"]["allowedLibraries"]) == sorted([elokuvat, lib["Musiikki"]]),
          by["Lapsi"]["allowedLibraries"])
    check("kaksoiskappale poistui, muut valinnat säilyivät", sorted(by["Toinen"]["allowedLibraries"]) == sorted([elokuvat, lib["Kotivideot"]]),
          by["Toinen"]["allowedLibraries"])
    pol = [u["Policy"] for u in jf_state()["users"].values() if u["Policy"].get("MaxParentalRating") == 7]
    check("lapsen Jellyfin-politiikka päivittyi", pol and sorted(pol[0]["EnabledFolders"]) == sorted([elokuvat, lib["Musiikki"]]),
          pol and pol[0].get("EnabledFolders"))
    st, libs, _ = b.api("GET", "/api/libraries")
    names = [x["name"] for x in libs["libraries"]]
    check("käyttöliittymässä yksi Elokuvat", names.count("Elokuvat") == 1 and not any(n.startswith("Elokuvat ") for n in names), names)

    print("3. Uusi käynnistys ilman muutoksia: ei poistoja")
    kaynnista(JALKEEN, "vain-ydin")
    poistot2 = [e for e in jf_log() if e["m"] == "DELETE" and e["p"].lower() == "/library/virtualfolders"]
    check("toinen käynnistys ei poista mitään", len(poistot2) == 2, len(poistot2))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kirjastotestit läpi.")


if __name__ == "__main__":
    main()
