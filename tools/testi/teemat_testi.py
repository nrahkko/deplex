#!/usr/bin/env python3
"""Maisemateemat rajapinnassa (beta.47, päätös 8.11.2026: Deplexin demojulisteiden teemat).

  T1. Kaikki 13 teemaa tallentuvat ja näkyvät /api/me:ssä; ulkoasu (korostus ym.) säilyy teeman vaihdossa
  T2. Maisemateemassa muun asetuksen (tekstityksen koko, ulkoasu) tallennus toimii (teema tarkistetaan aina)
  T3. Tuntematon teema 400 eikä muuta mitään; kirjainkoko ratkaisee ('Revontulet' hylätään)
  T4. Lapsiprofiili voi valita maisemateeman ilman PIN-koodia; pääprofiilin teema ennallaan
  T5. Peruutus-SQL (deploy/beta47_teemat_peruutus.sql) palauttaa maisemateemat Yöksi ja jättää muut ennalleen
Ajetaan puhtaalla kannalla testipinoa vasten: python3 tools/testi/teemat_testi.py
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check  # noqa: E402
from omat_testi import login  # noqa: E402
from peruutus_testi import psql  # noqa: E402

PERUSTEEMAT = ["yo", "kaamos", "ruska", "valo", "oma"]
MAISEMAT = ["pitkayo", "porotie", "lasisatama", "juhannus", "kupari", "revontulet", "yojuna", "tundra"]
HERE = os.path.dirname(os.path.abspath(__file__))
PERUUTUS = os.path.abspath(os.path.join(HERE, "..", "..", "deploy", "beta47_teemat_peruutus.sql"))


def profiili(b):
    st, me, _ = b.api("GET", "/api/me")
    assert st == 200, (st, me)
    return me["profile"]


def main():
    b, me = login("testi-sub-teemat", "Teemat Testi", ["role-admin"])
    csrf = me["csrf"]

    print("T1. Kaikki teemat")
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"theme": "oma", "appearance": {"accent": "#2c6fb5", "density": "compact"}}, csrf=csrf)
    check("lähtö: Oma + korostus", st == 200, (st, js))
    for th in PERUSTEEMAT + MAISEMAT:
        st, js, _ = b.api("PATCH", "/api/me/prefs", {"theme": th}, csrf=csrf)
        check(f"{th}: tallentuu", st == 200 and js["profile"]["theme"] == th and profiili(b)["theme"] == th, (st, js))
    p = profiili(b)
    check("ulkoasu säilyi teemojen vaihdossa", p["appearance"]["accent"] == "#2c6fb5" and p["appearance"]["density"] == "compact", p["appearance"])

    print("T2. Muut asetukset maisemateemassa")
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"theme": "revontulet"}, csrf=csrf)
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"subtitleSize": "xl"}, csrf=csrf)
    check("tekstityksen koko tallentuu, teema säilyy", st == 200 and js["profile"]["subtitleSize"] == "xl" and js["profile"]["theme"] == "revontulet", (st, js))
    st, js, _ = b.api("PATCH", "/api/me/prefs", {"appearance": {"textSize": "large"}}, csrf=csrf)
    check("ulkoasu tallentuu, teema säilyy", st == 200 and profiili(b)["theme"] == "revontulet" and profiili(b)["appearance"]["textSize"] == "large", (st, profiili(b)))

    print("T3. Virheet")
    ennen = profiili(b)
    for th in ("Revontulet", "deplex", "aurora", "", "porotie "):
        st, js, _ = b.api("PATCH", "/api/me/prefs", {"theme": th}, csrf=csrf)
        check(f"400: {th!r}", st == 400, (st, js))
    check("virheet eivät muuttaneet mitään", profiili(b) == ennen, (profiili(b), ennen))

    print("T4. Lapsiprofiili")
    st, libs, _ = b.api("GET", "/api/libraries")
    lib = [l["id"] for l in libs.get("libraries", [])][:1]
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi Teema", "kind": "child", "maxRating": "7", "allowedLibraries": lib,
                                                   "avatarColor": "#4caf50"}, csrf=csrf)
    check("lapsiprofiili luotu", st == 200, (st, child))
    k, kme = login("testi-sub-teemat", "Teemat Testi", ["role-admin"])
    k.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=kme["csrf"])
    st, js, _ = k.api("PATCH", "/api/me/prefs", {"theme": "porotie"}, csrf=kme["csrf"])
    check("lapsi valitsee Porotien ilman PIN-koodia", st == 200 and profiili(k)["theme"] == "porotie", (st, js))
    check("pääprofiilin teema ennallaan", profiili(b)["theme"] == "revontulet", profiili(b)["theme"])

    print("T5. Peruutus-SQL")
    st, c2, _ = b.api("POST", "/api/profiles", {"name": "Ruska Teema", "kind": "child", "maxRating": "7", "allowedLibraries": lib,
                                                "avatarColor": "#f08a4b"}, csrf=csrf)
    psql(f"update profile set theme = 'ruska' where id = '{c2['id']}'")
    rc, out = psql(file=PERUUTUS)
    check("peruutus ajettu, ei jäljelle tuntemattomia teemoja", rc == 0 and out.strip().splitlines()[-1] == "peruutettu|0", out)
    teemat = dict(l.split("|") for l in psql("select name || '|' || theme from profile order by name")[1].splitlines())
    check("maisemateemat → Yö, muut ennallaan", teemat.get("Lapsi Teema") == "yo" and teemat.get("Ruska Teema") == "ruska"
          and all(v in PERUSTEEMAT for v in teemat.values()), teemat)
    check("pääprofiili Yö", profiili(b)["theme"] == "yo", profiili(b)["theme"])

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Maisemateemat rajapinnassa toimivat.")


if __name__ == "__main__":
    main()
