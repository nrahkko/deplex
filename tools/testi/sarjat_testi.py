#!/usr/bin/env python3
"""Sama sarja useassa kirjastokansiossa yhdeksi (1.5.2, vikailmoitus 4.12.2026: "Rings of power is missing
a bunch of episodes"; päätös 5.12. valitsi A).

Ajetaan ytimellä, jonka DEPLEX_VERSIOT_VALI_S on pieni (aja_testit.sh), jotta uudet kopiot ryhmittyvät heti.

  S1. Listat: kirjastossa ja haussa vain eniten jaksoja sisältävä kopio
  S2. Kaudet kummastakin kopiosta: sama kausi kerran (täydempi edustaa), järjestys kausinumeron mukaan
  S3. Jaksot: valitun kauden jaksot kaikista kopioista, sama jakso kerran; katsottu kopio voittaa
  S4. Seuraava jakso kopioiden yli (myös pudotetusta kopiosta)
  S5. Tavallinen sarja ennallaan
"""
import hashlib
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check, jf_ctl, ydin_log_count  # noqa: E402
from etatoisto_testi import login_owner, user  # noqa: E402

TICKS = 10_000_000


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def lisaa(avain, **kentat):
    jf_ctl("/_test/lisaa", {"avain": avain, "kentat": kentat})
    return gid(avain)


def sarja(avain, nimi="Kaksoissarja"):
    return lisaa(avain, Name=nimi, Type="Series", Library="Sarjat", ProductionYear=2022, OfficialRating="K-7",
                 Overview="Testi.", Genres=["Draama"], DateCreated="2026-11-01T10:00:00Z", IsFolder=True,
                 ProviderIds={"Tmdb": "5151", "Tvdb": "9191"})


def kausi(avain, s, n, jaksoja):
    return lisaa(avain, Name=f"Kausi {n}", Type="Season", Library="Sarjat", SeriesId=s, SeriesName="Kaksoissarja",
                 IndexNumber=n, IsFolder=True, ChildCount=jaksoja, OfficialRating="K-7", DateCreated="2026-11-01T10:00:00Z")


def jakso(avain, s, k, kn, n):
    return lisaa(avain, Name=f"Jakso {kn}x{n}", Type="Episode", Library="Sarjat", SeriesId=s, SeriesName="Kaksoissarja",
                 SeasonId=k, ParentIndexNumber=kn, IndexNumber=n, OfficialRating="K-7", RunTimeTicks=24 * TICKS,
                 Container="mkv", Media="mkv", DateCreated="2026-11-01T10:00:00Z")


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()

    # Kopio A (Sonarrin kansio): kausi 1 (3 jaksoa) ja kausi 2 (jaksot 1 ja 8). Kopio B: kausi 2 (jaksot 1–4).
    sa = sarja("ks-a")
    ka1, ka2 = kausi("ks-a1", sa, 1, 3), kausi("ks-a2", sa, 2, 2)
    a11, a12, a13 = (jakso(f"ks-a1{n}", sa, ka1, 1, n) for n in (1, 2, 3))
    a21, a28 = jakso("ks-a21", sa, ka2, 2, 1), jakso("ks-a28", sa, ka2, 2, 8)
    sb = sarja("ks-b")
    kb2 = kausi("ks-b2", sb, 2, 4)
    b21, b22, b23, b24 = (jakso(f"ks-b2{n}", sb, kb2, 2, n) for n in (1, 2, 3, 4))

    # Ryhmät kootaan uudelleen DEPLEX_VERSIOT_VALI_S välein.
    end = time.time() + 40
    kaudet = []
    while time.time() < end:
        st, js, _ = a.api("GET", f"/api/shows/{sa}/seasons")
        kaudet = [k["id"] for k in (js or {}).get("items", [])]
        if len(kaudet) == 2 and kb2 in kaudet:
            break
        time.sleep(1)

    print("S1. Listat")
    _, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, js, _ = a.api("GET", f"/api/items?parentId={lib['Sarjat']}&limit=200")
    ids = {i["id"] for i in (js or {}).get("items", [])}
    check("kirjastossa vain ensisijainen kopio (eniten jaksoja)", sa in ids and sb not in ids, (st, sa in ids, sb in ids))
    st, js, _ = a.api("GET", "/api/search?q=Kaksoissarja")
    ids = [i["id"] for i in (js or {}).get("items", []) if i.get("type") == "series"]
    check("haussa yksi sarja", ids == [sa], ids)

    print("S2. Kaudet")
    check("kaudet kummastakin kopiosta, täydempi kausi 2 edustaa", kaudet == [ka1, kb2], kaudet)
    st, js, _ = a.api("GET", f"/api/shows/{sb}/seasons")
    check("sama näkymä toisen kopion kautta", [k["id"] for k in (js or {}).get("items", [])] == [ka1, kb2], js)

    print("S3. Jaksot")
    st, js, _ = a.api("GET", f"/api/shows/{sa}/episodes?seasonId={kb2}")
    jaksot = [j["id"] for j in (js or {}).get("items", [])]
    check("kauden 2 jaksot kummastakin kopiosta, sama jakso kerran", jaksot == [a21, b22, b23, b24, a28], jaksot)
    st, js, _ = a.api("GET", f"/api/shows/{sa}/episodes?seasonId={ka1}")
    check("kausi 1 vain kopiosta A", [j["id"] for j in (js or {}).get("items", [])] == [a11, a12, a13], js)
    st, js, _ = a.api("GET", f"/api/shows/{sa}/episodes")
    check("kaikki jaksot ilman kautta", len((js or {}).get("items", [])) == 8, len((js or {}).get("items", [])))
    st, _, _ = a.api("POST", f"/api/items/{b21}/played", csrf=me["csrf"])
    st2, js, _ = a.api("GET", f"/api/shows/{sa}/episodes?seasonId={ka2}")
    jaksot = [j["id"] for j in (js or {}).get("items", [])]
    check("katsottu kopio voittaa (B:n jakso 2x1)", st in (200, 204) and jaksot[:1] == [b21] and len(jaksot) == 5, (st, jaksot))

    print("S4. Seuraava jakso")
    for nyt, odotus, selite in ((a13, b21, "kauden 1 lopusta kauteen 2"), (b21, b22, "kopiosta toiseen"),
                                (b24, a28, "takaisin ensisijaiseen"), (a21, b22, "pudotetusta kopiosta")):
        st, js, _ = a.api("GET", f"/api/items/{nyt}/next")
        check(f"seuraava: {selite}", ((js or {}).get("next") or {}).get("id") == odotus, (st, js))
    st, js, _ = a.api("GET", f"/api/items/{a28}/next")
    check("viimeisen jälkeen ei mitään", st == 200 and js.get("next") is None, js)
    # 0.41.0: edellinen jakso samasta jaksolistasta.
    for nyt, odotus, selite in ((b21, a13, "kauden 2 alusta kauden 1 loppuun"), (b22, b21, "kopion sisällä"), (a28, b24, "ensisijaiseen palatessa")):
        st, js, _ = a.api("GET", f"/api/items/{nyt}/next")
        check(f"edellinen: {selite}", ((js or {}).get("previous") or {}).get("id") == odotus, (st, js))
    st, js, _ = a.api("GET", f"/api/items/{a11}/next")
    check("ensimmäisellä ei edellistä", st == 200 and js.get("previous") is None, js)

    print("S5. Tavallinen sarja")
    s1 = gid("s1")
    st, js, _ = a.api("GET", f"/api/shows/{s1}/seasons")
    check("yksittäinen sarja ennallaan", st == 200 and [k["id"] for k in js["items"]] == [gid("se1")], js)
    st, js, _ = a.api("GET", f"/api/items/{gid('e1')}/next")
    check("seuraava jakso ennallaan", (js.get("next") or {}).get("id") == gid("e2"), js)

    print()
    if FAILS:
        print(f"{len(FAILS)} VIRHETTÄ")
        sys.exit(1)
    print("Kaikki sarjojen yhdistämisen tarkistukset läpäisty.")


if __name__ == "__main__":
    main()
