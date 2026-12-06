#!/usr/bin/env python3
"""Sarjan puuttuvat jaksot ja niiden pyytäminen (1.6, vikailmoitus 4.12.2026: katsoja ei nähnyt, että jaksoja
puuttuu, eikä voinut tehdä asialle mitään).

  P1. Asetus näkyy; sarja, jota Sonarrissa ei ole = ei tuettu
  P2. Lista: esitetty + seurannassa + ei tiedostoa + ei kirjastossa; jonossa oleva = ladataan; tulevat erikseen
  P3. Pyyntö: Sonarrin jaksohaku vain puuttuville (ei latautuville); uusi pyyntö vasta tauon jälkeen
  P4. Sonarr alhaalla: 502, eikä epäonnistunut pyyntö jätä taukoa päälle
  P5. Lapsiprofiili näkee listan mutta ei voi pyytää
  P6. Väärä kohde
"""
import hashlib
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, check, jf_ctl, request, ydin_log_count  # noqa: E402
from etatoisto_testi import login_owner, user  # noqa: E402

SONARR = ("127.0.0.1", 9960)
TICKS = 10_000_000


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def so(path, body=None):
    st, _, raw = request(SONARR, "GET" if body is None else "POST", path, {}, body)
    return json.loads(raw or b"{}")


def lisaa(avain, **kentat):
    jf_ctl("/_test/lisaa", {"avain": avain, "kentat": kentat})
    return gid(avain)


def sarja(avain, nimi, tvdb):
    return lisaa(avain, Name=nimi, Type="Series", Library="Sarjat", ProductionYear=2022, OfficialRating="K-7",
                 Overview="Testi.", Genres=["Draama"], DateCreated="2026-11-01T10:00:00Z", IsFolder=True,
                 ProviderIds={"Tvdb": str(tvdb)})


def kausi(avain, s, nimi, n, jaksoja):
    return lisaa(avain, Name=f"Kausi {n}", Type="Season", Library="Sarjat", SeriesId=s, SeriesName=nimi,
                 IndexNumber=n, IsFolder=True, ChildCount=jaksoja, OfficialRating="K-7", DateCreated="2026-11-01T10:00:00Z")


def jakso(avain, s, nimi, k, kn, n):
    return lisaa(avain, Name=f"Jakso {kn}x{n}", Type="Episode", Library="Sarjat", SeriesId=s, SeriesName=nimi,
                 SeasonId=k, ParentIndexNumber=kn, IndexNumber=n, OfficialRating="K-7", RunTimeTicks=24 * TICKS,
                 Container="mkv", Media="mkv", DateCreated="2026-11-01T10:00:00Z")


def sj(i, k, n, tiedosto, seurannassa, esitys):
    return {"id": i, "seasonNumber": k, "episodeNumber": n, "title": f"Sonarrin jakso {k}x{n}", "hasFile": tiedosto,
            "monitored": seurannassa, "airDateUtc": esitys}


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    csrf = me["csrf"]

    # Kirjastossa kauden 1 jaksot 1, 2 ja 4. Sonarr: 1 ja 4 tiedostona, 2 ei (kirjastossa toista kautta),
    # 3 ja 7 puuttuvat, 5 jonossa, 6 ei seurannassa, erikoisjakso ja tuleva kausi 2.
    s1 = sarja("pj-s1", "Aukkosarja", 7777)
    k1 = kausi("pj-k1", s1, "Aukkosarja", 1, 3)
    for n in (1, 2, 4):
        jakso(f"pj-j{n}", s1, "Aukkosarja", k1, 1, n)
    s2 = sarja("pj-s2", "Toinen aukkosarja", 7778)
    k2 = kausi("pj-k2", s2, "Toinen aukkosarja", 1, 1)
    jakso("pj-t1", s2, "Toinen aukkosarja", k2, 1, 1)
    so("/_test/reset", {})
    so("/_test/aseta", {
        "sarjat": [{"id": 12, "tvdbId": 7777, "tmdbId": 0, "title": "Aukkosarja"}, {"id": 13, "tvdbId": 7778, "title": "Toinen aukkosarja"}],
        "jaksot": {
            "12": [sj(101, 1, 1, True, True, "2022-09-02T01:00:00Z"), sj(102, 1, 2, False, True, "2022-09-09T01:00:00Z"),
                   sj(103, 1, 3, False, True, "2022-09-16T01:00:00Z"), sj(104, 1, 4, True, True, "2022-09-23T01:00:00Z"),
                   sj(105, 1, 5, False, True, "2022-09-30T01:00:00Z"), sj(106, 1, 6, False, False, "2022-10-07T01:00:00Z"),
                   sj(109, 1, 7, False, True, "2022-10-14T01:00:00Z"), sj(108, 0, 1, False, True, "2022-08-01T01:00:00Z"),
                   sj(107, 2, 1, False, True, "2099-01-10T01:00:00Z"), sj(110, 2, 2, False, True, "2099-01-03T01:00:00Z"),
                   sj(111, 2, 3, False, True, None)],
            "13": [sj(201, 1, 1, True, True, "2023-01-01T01:00:00Z"), sj(202, 1, 2, False, True, "2023-01-08T01:00:00Z")],
        },
        "jono": {"12": [105]},
    })

    print("P1. Asetus ja sarja, jota Sonarrissa ei ole")
    st, cfg, _ = a.api("GET", "/api/config")
    check("asetus: puuttuvat jaksot käytössä", st == 200 and (cfg.get("features") or cfg).get("missingEpisodes") is True, cfg)
    st, js, _ = a.api("GET", f"/api/shows/{gid('s1')}/puuttuvat")
    check("sarja ei ole Sonarrissa: ei tuettu, tyhjä lista", st == 200 and js == {"tuettu": False, "puuttuvat": [], "tulossa": 0}, (st, js))

    print("P2. Lista")
    st, js, _ = a.api("GET", f"/api/shows/{s1}/puuttuvat")
    lista = [(p["kausi"], p["jakso"], p["tila"]) for p in (js or {}).get("puuttuvat", [])]
    check("puuttuvat: 1x3 ja 1x7, 1x5 latautuu", st == 200 and js.get("tuettu") is True and lista == [(1, 3, "puuttuu"), (1, 5, "ladataan"), (1, 7, "puuttuu")], (st, js))
    eka = ((js or {}).get("puuttuvat") or [{}])[0]
    check("nimi ja esityspäivä Sonarrista", eka.get("nimi") == "Sonarrin jakso 1x3" and eka.get("esitetty") == "2022-09-16", eka)
    check("tulevat: 2 jaksoa, seuraava 3.1.2099 (päivätön ei mukana)", js.get("tulossa") == 2 and js.get("seuraava") == "2099-01-03", js)
    check("voi pyytää, ei aiempaa pyyntöä", js.get("voiPyytaa") is True and js.get("pyydetty") is None, js)

    print("P3. Pyyntö")
    st, js, _ = a.api("POST", f"/api/shows/{s1}/puuttuvat", {}, csrf=csrf)
    check("pyyntö: 2 jaksoa", st == 200 and js.get("pyydetty") == 2 and js.get("aika"), (st, js))
    tila = so("/_test/state")
    check("Sonarrin haku vain puuttuville (ei latautuvalle)", tila["komennot"] == [[103, 109]], tila)
    st, js, _ = a.api("GET", f"/api/shows/{s1}/puuttuvat")
    check("pyynnön jälkeen: ei voi pyytää uudelleen, aika näkyy", st == 200 and js.get("voiPyytaa") is False and js.get("pyydetty"), js)
    st, js, _ = a.api("POST", f"/api/shows/{s1}/puuttuvat", {}, csrf=csrf)
    check("toinen pyyntö heti: 429", st == 429, (st, js))
    check("toinen pyyntö ei mennyt Sonarriin", len(so("/_test/state")["komennot"]) == 1, None)
    st, js, _ = a.api("POST", f"/api/shows/{s1}/puuttuvat", {})
    check("pyyntö ilman CSRF-tunnistetta hylätään", st in (400, 403), st)
    check("sarjalista haettu Sonarrista kerran (muistissa)", so("/_test/state")["kutsut"]["series"] == 1, so("/_test/state")["kutsut"])

    print("P4. Sonarr alhaalla")
    so("/_test/fail", {"on": True})
    st, js, _ = a.api("GET", f"/api/shows/{s2}/puuttuvat")
    check("lista: 502", st == 502, (st, js))
    st, js, _ = a.api("POST", f"/api/shows/{s2}/puuttuvat", {}, csrf=csrf)
    check("pyyntö: 502", st == 502, (st, js))
    so("/_test/fail", {"on": False})
    st, js, _ = a.api("POST", f"/api/shows/{s2}/puuttuvat", {}, csrf=csrf)
    check("epäonnistunut pyyntö ei jättänyt taukoa: pyyntö onnistuu", st == 200 and js.get("pyydetty") == 1 and so("/_test/state")["komennot"][-1] == [202], (st, js))

    print("P6. Väärä kohde")
    _, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}
    st, items, _ = a.api("GET", f"/api/items?parentId={lib['Elokuvat']}&type=movie&limit=1")
    elokuva = items["items"][0]["id"]
    st, _, _ = a.api("GET", f"/api/shows/{elokuva}/puuttuvat")
    check("elokuva: 404", st == 404, st)
    st, _, _ = a.api("GET", "/api/shows/ei-tunniste/puuttuvat")
    check("kelvoton tunniste: 400", st == 400, st)
    st, _, _ = a.api("POST", f"/api/shows/{gid('s1')}/puuttuvat", {}, csrf=csrf)
    check("pyyntö sarjalle, jota Sonarrissa ei ole: 404", st == 404, st)

    print("P5. Lapsiprofiili")
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7", "allowedLibraries": [lib["Sarjat"]]}, csrf=csrf)
    check("lapsiprofiili luotu", st == 200 and child.get("kind") == "child", (st, child))
    st, me2, _ = a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("lapsiprofiili aktiivinen", st == 200 and me2["profile"]["kind"] == "child", (st, me2))
    st, js, _ = a.api("GET", f"/api/shows/{s2}/puuttuvat")
    check("lapsi näkee listan, mutta ei voi pyytää", st == 200 and js.get("tuettu") is True and js.get("voiPyytaa") is False, (st, js))
    ennen = len(so("/_test/state")["komennot"])
    st, js, _ = a.api("POST", f"/api/shows/{s1}/puuttuvat", {}, csrf=me2.get("csrf", csrf))
    check("lapsen pyyntö: 403, ei hakua", st == 403 and len(so("/_test/state")["komennot"]) == ennen, (st, js))

    print()
    if FAILS:
        print(f"{len(FAILS)} VIRHETTÄ")
        sys.exit(1)
    print("Kaikki puuttuvien jaksojen tarkistukset läpäisty.")


if __name__ == "__main__":
    main()
