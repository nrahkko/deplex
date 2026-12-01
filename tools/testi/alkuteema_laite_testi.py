#!/usr/bin/env python3
"""Alkuteema television istunnolle (ydin beta.53, päätös 9.11.2026: A).

  L1. Ylläpitäjän oletus Media-tunnus aikuisille; television aikuisprofiili saa tunnuksen Bearer-tunnisteella,
      sama elokuva heti uudelleen → katselukerta, sarjan jakso → tunnus; tunnus jaetaan ilman istuntoa (staattinen)
  L2. Television lapsiprofiili: oletus pois → ei alkuteemaa
  L3. Oma video -polku Bearerilla: tuntematon 404 (ei 401: tunnistus kelpaa)
  L4. Kioskiin kytketty televisio: alkuteemapolku 403 (kioskissa vain suora TV)
  L5. Siivous: ylläpitäjän oletus takaisin pois (alkuteema_testi.py olettaa puhtaan tilan)
Ajetaan testipinoa vasten: python3 tools/testi/alkuteema_laite_testi.py
"""
import os
import secrets
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check  # noqa: E402
from kioski_testi import kirjaudu, liita, tv  # noqa: E402

UA45 = "MediaTV/0.1.0-beta.45 (Android 9; testi)"
VALMIS = "/alkuteema/media-tunnus.mp4"


def uusi_id():
    return secrets.token_hex(16)


def main():
    print("L1. Television aikuisprofiili saa Media-tunnuksen")
    a, me = kirjaudu("testi-sub-alkulaite", "Alku Laite", ["role-admin"])
    c = me["csrf"]
    st, t, _ = a.api("PUT", "/api/admin/alkuteemat/oletus", {"aikuiset": "valmis", "lapset": "pois"}, csrf=c)
    assert st == 200, (st, t)
    st, aik, _ = a.api("POST", "/api/profiles", {"name": "Olohuone", "kind": "adult", "avatarColor": "#2196f3"}, csrf=c)
    assert st == 200, (st, aik)
    st, lap, _ = a.api("POST", "/api/profiles", {"name": "Pieni", "kind": "child", "avatarColor": "#4caf50"}, csrf=c)
    assert st == 200, (st, lap)
    d = liita(a, me, "Olohuoneen TV", ua=UA45)
    tok = d["token"]
    st, js = tv("POST", "/api/session/profile", {"profileId": aik["id"]}, token=tok, ua=UA45)
    check("television aikuisprofiili valittu", st == 200, (st, js))
    elokuva = uusi_id()
    st, js = tv("GET", f"/api/items/{elokuva}/alkuteema?laji=movie", token=tok, ua=UA45)
    check("televisio: elokuvalle Media-tunnus (ei enää syy 'laite')",
          st == 200 and js["video"] and js["video"]["url"] == VALMIS and js["syy"] == "", (st, js))
    st, js = tv("GET", f"/api/items/{elokuva}/alkuteema?laji=movie", token=tok, ua=UA45)
    check("sama elokuva heti uudelleen: katselukerta", st == 200 and js["video"] is None and js["syy"] == "katselukerta", (st, js))
    st, js = tv("GET", f"/api/items/{uusi_id()}/alkuteema?laji=episode&sarja={uusi_id()}", token=tok, ua=UA45)
    check("sarjan jakso: tunnus", st == 200 and js["video"] is not None, (st, js))
    st, js = tv("GET", f"/api/items/{uusi_id()}/alkuteema?laji=movie", ua=UA45)
    check("ilman tunnistetta 401", st == 401, st)
    st, _ = tv("GET", VALMIS, ua=UA45)
    check("tunnus jaetaan televisiolle ilman istuntoa (staattinen tiedosto)", st == 200, st)

    print("L2. Television lapsiprofiili")
    st, js = tv("POST", "/api/session/profile", {"profileId": lap["id"]}, token=tok, ua=UA45)
    check("lapsiprofiili valittu", st == 200, (st, js))
    st, js = tv("GET", f"/api/items/{uusi_id()}/alkuteema?laji=movie", token=tok, ua=UA45)
    check("lapselle oletus pois: ei alkuteemaa", st == 200 and js["video"] is None and js["syy"] == "pois", (st, js))

    print("L3. Oma video Bearerilla")
    tv("POST", "/api/session/profile", {"profileId": aik["id"]}, token=tok, ua=UA45)
    st, js = tv("GET", f"/api/alkuteemat/{'00000000-0000-4000-8000-000000000000'}/video", token=tok, ua=UA45)
    check("tuntematon video 404 (tunnistus kelpaa)", st == 404, (st, js))

    print("L4. Kioskissa ei alkuteemaa")
    k = liita(a, me, "Mökin TV", ua=UA45)
    st, js, _ = a.api("POST", f"/api/laitteet/{k['deviceId']}/kioski", {"paalla": True}, csrf=c)
    check("kioski päälle", st == 200 and js["kioski"] is True, (st, js))
    st, js = tv("GET", f"/api/items/{uusi_id()}/alkuteema?laji=movie", token=k["token"], ua=UA45)
    check("kioskin tunnisteella alkuteema 403", st == 403, (st, js))

    print("L5. Siivous")
    st, t, _ = a.api("PUT", "/api/admin/alkuteemat/oletus", {"aikuiset": "pois", "lapset": "pois"}, csrf=c)
    check("ylläpitäjän oletus takaisin pois", st == 200 and t["oletus"] == {"aikuiset": "pois", "lapset": "pois"}, (st, t))
    a.api("POST", f"/api/laitteet/{k['deviceId']}/kioski", {"paalla": False}, csrf=c)

    if FAILS:
        print(f"\n{len(FAILS)} VIRHETTÄ")
        sys.exit(1)
    print("\nalkuteema_laite_testi: kaikki OK")


if __name__ == "__main__":
    main()
