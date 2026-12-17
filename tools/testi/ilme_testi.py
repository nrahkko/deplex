#!/usr/bin/env python3
"""Profiilin ulkoasu (beta.45, päätös 7.11.2026, P-ILME A) rajapinnassa.

  U1. Oletus: /api/me → profiili.appearance = #e0bc68 / dark / normal / comfortable, teema yo
  U2. Oma teema ja ulkoasu yhdellä pyynnöllä; vain annetut kentät muuttuvat; isot kirjaimet → pienet; säilyy uudessa istunnossa
  U3. Virheet 400 (väri, pohja, koko, tiheys, tuntematon kenttä, tuntematon teema) eivätkä muuta mitään (ei teemaa eikä ulkoasua)
  U4. Profiilikohtainen: lapsiprofiilin ulkoasu on oletus, lapsi voi muuttaa omansa ilman PIN-koodia, pääprofiilin säilyy
  U5. Koko ja tiheys toimivat muissakin teemoissa; teeman vaihto pois Omasta säilyttää korostuksen seuraavaa kertaa varten
  U6. Profiilin poisto poistaa ulkoasurivin (cascade)
Ajetaan puhtaalla kannalla testipinoa vasten: python3 tools/testi/ilme_testi.py
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check  # noqa: E402
from omat_testi import login  # noqa: E402
from ydin import psql  # noqa: E402

# 0.37.0: ulkoasu (skin) kuuluu ilmeeseen; oletus "deplex".
OLETUS = {"accent": "#e0bc68", "base": "dark", "textSize": "normal", "density": "comfortable", "skin": "deplex"}


def ilme(b):
    st, me, _ = b.api("GET", "/api/me")
    assert st == 200, (st, me)
    return me["profile"]["theme"], me["profile"].get("appearance")


def main():
    print("U1. Oletus")
    b, me = login("testi-sub-ilme", "Ilme Testi", ["role-admin"])
    csrf = me["csrf"]
    th, a = ilme(b)
    check("oletus: Yö ja oletusulkoasu", th == "yo" and a == OLETUS, (th, a))

    print("U2. Oma teema")
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"theme": "oma", "appearance": {"accent": "#2C6FB5", "base": "system"}}, csrf=csrf)
    check("tallennus 200, vastauksessa uusi tila", st == 200 and js["profile"]["theme"] == "oma"
          and js["profile"]["appearance"] == {**OLETUS, "accent": "#2c6fb5", "base": "system"}, (st, js.get("profile") if isinstance(js, dict) else js))
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"appearance": {"textSize": "larger"}}, csrf=csrf)
    th, a = ilme(b)
    check("vain annettu kenttä muuttui", th == "oma" and a == {"accent": "#2c6fb5", "base": "system", "textSize": "larger", "density": "comfortable", "skin": "deplex"}, (th, a))
    c, _ = login("testi-sub-ilme", "Ilme Testi", ["role-admin"])
    check("säilyy uudessa istunnossa", ilme(c) == (th, a), ilme(c))
    check("kannassa yksi rivi", psql("select korostus || '|' || pohja || '|' || koko || '|' || tiheys from profile_ilme")[1] == "#2c6fb5|jarjestelma|suurin|valja",
          psql("select * from profile_ilme"))

    print("U3. Virheet")
    ennen = ilme(b)
    for body, mika in [
        ({"appearance": {"accent": "blue"}}, "väri"),
        ({"appearance": {"accent": "#12345"}}, "lyhyt väri"),
        ({"appearance": {"base": "tumma"}}, "pohja"),
        ({"appearance": {"textSize": "huge"}}, "koko"),
        ({"appearance": {"density": "dense"}}, "tiheys"),
        ({"theme": "valo", "appearance": {"accent": "x"}}, "teema + virheellinen väri"),
        ({"theme": "neon"}, "teema"),
    ]:
        st, js, _ = b.api("PATCH", "/api/me/prefs", body, csrf=csrf)
        check(f"400: {mika}", st == 400, (st, js))
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"appearance": {"fontFamily": "Comic"}}, csrf=csrf)
    check("tuntematon kenttä hylätään", st in (400, 422), (st, js))
    check("virheet eivät muuttaneet teemaa eikä ulkoasua", ilme(b) == ennen, (ilme(b), ennen))

    print("U4. Profiilikohtainen")
    st, libs, _ = b.api("GET", "/api/libraries")
    lib = [l["id"] for l in libs.get("libraries", [])][:1]
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi Ilme", "kind": "child", "maxRating": "7", "allowedLibraries": lib,
                                                   "avatarColor": "#4caf50"}, csrf=csrf)
    check("lapsiprofiili luotu", st == 200, (st, child))
    k, kme = login("testi-sub-ilme", "Ilme Testi", ["role-admin"])
    st, _, _ = k.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=kme["csrf"])
    check("lapsella oletus", ilme(k) == ("yo", OLETUS), ilme(k))
    st, js, _ = k.api("PATCH", "/api/me/prefs", {"theme": "oma", "appearance": {"accent": "#3fc7a0", "base": "light", "density": "compact"}}, csrf=kme["csrf"])
    check("lapsi muuttaa omansa ilman PIN-koodia", st == 200 and ilme(k) == ("oma", {"accent": "#3fc7a0", "base": "light", "textSize": "normal", "density": "compact", "skin": "deplex"}), (st, ilme(k)))
    check("pääprofiilin ulkoasu ennallaan", ilme(b) == ennen, ilme(b))

    print("U5. Muut teemat")
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"theme": "ruska", "appearance": {"density": "compact"}}, csrf=csrf)
    th, a = ilme(b)
    check("Ruska + tiivis, korostus säilyy", st == 200 and th == "ruska" and a["density"] == "compact" and a["accent"] == "#2c6fb5" and a["textSize"] == "larger", (th, a))
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"theme": "oma"}, csrf=csrf)
    check("takaisin Omaan: aiempi korostus käytössä", ilme(b)[1]["accent"] == "#2c6fb5", ilme(b))
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"subtitleSize": "l"}, csrf=csrf)
    check("tekstityksen koko ei koske ulkoasuun", st == 200 and js["profile"]["subtitleSize"] == "l" and ilme(b)[1]["density"] == "compact", js.get("profile"))

    print("U6. Poisto")
    check("ennen poistoa kaksi riviä", psql("select count(*) from profile_ilme")[1] == "2", psql("select count(*) from profile_ilme"))
    psql(f"delete from profile where id = '{child['id']}'")
    check("lapsen rivi poistui profiilin mukana", psql("select count(*) from profile_ilme")[1] == "1", psql("select count(*) from profile_ilme"))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Ulkoasu toimii.")


if __name__ == "__main__":
    main()
