#!/usr/bin/env python3
"""Oma lista, jatko-osat ja seuraava jakso rajapinnassa (beta.17, 31.10.2026).

  L1. Oma lista: suosikki päälle ja pois, etusivun rivi "Oma lista" (myös `title` vanhoille sovelluksille)
  L2. Lista on profiilikohtainen: lapsiprofiili ei näe pääprofiilin listaa, ja sillä on oma
  L3. Samassa sarjassa: TMDb-kokoelman muut elokuvat vuoden mukaan, ei samankaltaisissa; lapselle
      vain ikärajan sallimat
  L4. Seuraava jakso: jakso 1 → jakso 2, viimeinen ja elokuva → null
  L5. Virheellinen tunniste → 400
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import hashlib
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, Browser, check, jf_ctl, jf_state, oidc_ctl, ydin_log_count  # noqa: E402
from toisto_testi import restart_core  # noqa: E402


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def log_has(text):
    """Ytimen loki ilman ANSI-värikoodeja (kenttä=arvo erotetaan väreillä)."""
    with open("/tmp/media-testi/ydin.log", encoding="utf-8", errors="replace") as f:
        return text in re.sub(r"\x1b\[[0-9;]*m", "", f.read())


def fav_row(home):
    return next((r for r in home.get("rows", []) if r.get("kind") == "favorites"), None)


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    oidc_ctl("/_test/user", {"user": {"sub": "testi-sub-aino", "name": "Aino Testi", "groups": ["role-admin"]}, "reset_sso": True})
    b = Browser()
    b.login()
    st, me, _ = b.api("GET", "/api/me")
    csrf = me["csrf"]
    st, _, _ = b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    check("pääprofiili valittu", st == 200, st)
    m1, m2, m3, e1, e2 = gid("m1"), gid("m2"), gid("m3"), gid("e1"), gid("e2")

    print("L1. Oma lista")
    st, home, _ = b.api("GET", "/api/home")
    check("aluksi ei Oma lista -riviä", st == 200 and fav_row(home) is None, [r["kind"] for r in home.get("rows", [])])
    st, js, _ = b.api("POST", f"/api/items/{m2}/favorite", csrf=csrf)
    check("suosikki päälle: 200 ja favorite=true", st == 200 and js["userData"]["favorite"] is True, (st, js))
    st, home, _ = b.api("GET", "/api/home")
    row = fav_row(home)
    check("etusivulla rivi Oma lista (kind favorites, title vanhoille sovelluksille)",
          row is not None and row["title"] == "Oma lista" and [i["id"] for i in row["items"]] == [m2], row)
    kinds = [r["kind"] for r in home["rows"]]
    check("Oma lista heti Jatka katselua- ja Seuraavaksi-rivien jälkeen, ennen uusimpia",
          kinds.index("favorites") < min([i for i, k in enumerate(kinds) if k == "latest"] or [99]), kinds)
    st, d, _ = b.api("GET", f"/api/items/{m2}")
    check("kohteen userData.favorite = true", d["userData"]["favorite"] is True, d.get("userData"))
    st, _, _ = b.api("POST", f"/api/items/{m2}/favorite")
    check("ilman CSRF-tunnistetta 403", st == 403, st)
    st, js, _ = b.api("DELETE", f"/api/items/{m2}/favorite", csrf=csrf)
    check("suosikki pois: favorite=false", st == 200 and js["userData"]["favorite"] is False, (st, js))
    st, home, _ = b.api("GET", "/api/home")
    check("tyhjä Oma lista ei näy etusivulla", fav_row(home) is None, [r["kind"] for r in home["rows"]])

    print("L2. Lista on profiilikohtainen")
    b.api("POST", f"/api/items/{m1}/favorite", csrf=csrf)
    st, libs, _ = b.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, child, _ = b.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                   "allowedLibraries": [lib["Elokuvat"], lib["Sarjat"]], "avatarColor": "#4caf50"}, csrf=csrf)
    check("lapsiprofiili luotu", st in (200, 201) and child.get("id"), (st, child))
    st, me2, _ = b.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("lapsiprofiili valittu", st == 200 and me2["profile"]["kind"] == "child", st)
    st, home, _ = b.api("GET", "/api/home")
    check("lapsi ei näe pääprofiilin listaa", fav_row(home) is None, fav_row(home))
    st, js, _ = b.api("POST", f"/api/items/{m1}/favorite", csrf=csrf)
    st, home, _ = b.api("GET", "/api/home")
    check("lapsen oma lista", fav_row(home) is not None and [i["id"] for i in fav_row(home)["items"]] == [m1], fav_row(home))
    log = jf_state()["fav_log"]
    check("Jellyfinissä eri käyttäjät (profiilikohtaiset tunnukset)", len({x["uid"] for x in log if x["on"]}) >= 2, log)
    st, js, _ = b.api("POST", f"/api/items/{m3}/favorite", csrf=csrf)
    check("lapsi ei voi lisätä ikärajan ylittävää (K-18) listalle", st == 404, (st, js))

    print("L3. Samassa sarjassa (TMDb-kokoelma)")
    jf_ctl("/_test/collection", {"ids": [m1, m2, m3], "collection": "777"})
    before = ydin_log_count("elokuvien versiot koottu")
    check("ydin käynnistyy uudelleen", restart_core())
    end = time.time() + 20
    while ydin_log_count("elokuvien versiot koottu") <= before and time.time() < end:
        time.sleep(0.3)
    check("loki: kokoelmia 1", log_has("kokoelmia=1"))
    st, me3, _ = b.api("GET", "/api/me")
    csrf = me3["csrf"]
    b.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    st, d, _ = b.api("GET", f"/api/items/{m2}")
    names = [i["name"] for i in d.get("collection", [])]
    check("Vanha elokuva: muut kokoelman elokuvat vuoden mukaan", names == ["Aikuisten elokuva", "Revontulten yö"], names)
    sim = [i["id"] for i in d.get("similar", [])]
    check("kokoelman elokuvat eivät toistu samankaltaisissa", not ({m1, m3} & set(sim)), sim)
    st, d, _ = b.api("GET", f"/api/items/{gid('m4')}")
    check("kokoelmaan kuulumattomalla tyhjä rivi", d.get("collection") == [], d.get("collection"))
    b.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, d, _ = b.api("GET", f"/api/items/{m1}")
    check("lapselle vain ikärajan sallimat (K-12 ja K-18 pois)", st == 200 and d.get("collection") == [], (st, d.get("collection")))

    print("L4. Seuraava jakso")
    st, n, _ = b.api("GET", f"/api/items/{e1}/next")
    check("jakso 1 → jakso 2", st == 200 and (n.get("next") or {}).get("id") == e2, (st, n))
    check("seuraavassa kuvaus ja jaksonumero", (n.get("next") or {}).get("overview") == "Jakso 2 kuvaus." and n["next"].get("indexNumber") == 2, n)
    st, n, _ = b.api("GET", f"/api/items/{e2}/next")
    check("viimeisen jakson jälkeen null", st == 200 and n.get("next") is None, n)
    st, n, _ = b.api("GET", f"/api/items/{m1}/next")
    check("elokuvalle null", st == 200 and n.get("next") is None, n)

    print("L5. Virheellinen tunniste")
    st, _, _ = b.api("POST", "/api/items/ei-tunniste/favorite", csrf=csrf)
    check("virheellinen tunniste 400", st == 400, st)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Oma lista, jatko-osat ja seuraava jakso: kaikki läpi.")


if __name__ == "__main__":
    main()
