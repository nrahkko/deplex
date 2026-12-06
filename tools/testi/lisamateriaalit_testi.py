#!/usr/bin/env python3
"""Lisämateriaalit ja kohtaukset rajapinnassa (1.5, päätös 3.12.2026, suunnitelma 4.5, P3 = B).

  L1. Elokuva: kirjaston lisämateriaalit (näyte pois), YouTube-videot lajeittain ilman Traileri-napin videota,
      Seerr kysytään kerran (sama välimuisti kuin trailerilla); Jellyfinin traileri → TMDb-traileri listalle
  L2. Sarja: sarjan ja kausien lisämateriaalit kausijärjestyksessä; kausia ilman lisämateriaalia ei kysytä
  L3. Lapsiprofiili: kirjasto kyllä, YouTube ei; ikärajan ylittävä 404
  L4. Pikkukuvat ytimen kautta: istunto vaaditaan, tunniste tarkistetaan, väärä tyyppi ja puuttuva kuva
  L5. Kohtaukset: luvut nimineen ja rooleineen, yksi luku → automaattiset (vain esikatselukuvien kanssa),
      lyhyt kohde, toisen kohteen versio ei kelpaa, virheellinen tunniste, lapsi ja ikäraja, istunto
"""
import hashlib
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import FAILS, CORE, check, jf_ctl, jf_state, request, ydin_log_count  # noqa: E402
from etatoisto_testi import login_owner, user  # noqa: E402

SEERR = ("127.0.0.1", 9400)
TICKS = 10_000_000
INFO = {"Width": 320, "Height": 180, "TileWidth": 10, "TileHeight": 10, "ThumbnailCount": 120, "Interval": 10000, "Bandwidth": 9000}


def gid(key):
    return hashlib.md5(key.encode()).hexdigest()


def seerr_state():
    st, _, raw = request(SEERR, "GET", "/_test/state")
    return json.loads(raw)


def lisaa(avain, **kentat):
    jf_ctl("/_test/lisaa", {"avain": avain, "kentat": kentat})
    return gid(avain)


def elokuva(avain, nimi, minuutit=20, ika="K-7", **muut):
    return lisaa(avain, Name=nimi, Type="Movie", Library="Elokuvat", ProductionYear=2020, OfficialRating=ika,
                 RunTimeTicks=minuutit * 60 * TICKS, Container="webm", Media="webm", DateCreated="2026-12-01T10:00:00Z", **muut)


def extra(avain, nimi, omistaja, laji, kirjasto="Elokuvat", ika="K-7"):
    return lisaa(avain, Name=nimi, Type="Video", Library=kirjasto, OwnerId=omistaja, ExtraType=laji, OfficialRating=ika,
                 RunTimeTicks=4 * 60 * TICKS, Container="webm", Media="webm", DateCreated="2026-12-01T10:00:00Z")


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    user("testi-sub-aino", "Aino Testi", ["role-admin"])
    a, me = login_owner()
    csrf = me["csrf"]
    _, libs, _ = a.api("GET", "/api/libraries")
    lib = {l["name"]: l["id"] for l in libs["libraries"]}

    def valitse(profiili):
        st, js, _ = a.api("POST", "/api/session/profile", {"profileId": profiili}, csrf=csrf)
        assert st == 200, (st, js)

    print("L1. Elokuva")
    e1 = elokuva("lm-e1", "Lisämateriaalielokuva", ProviderIds={"Tmdb": "4242"})
    x1 = extra("lm-x1", "Kuvauksissa", e1, "BehindTheScenes")
    x2 = extra("lm-x2", "Poistettu kohtaus", e1, "DeletedScene")
    x3 = extra("lm-x3", "Muu materiaali", e1, "Unknown")
    extra("lm-x4", "Näyte", e1, "Sample")
    st, js, _ = a.api("GET", f"/api/items/{e1}/lisamateriaalit")
    k = {x["id"]: x for x in (js or {}).get("kirjasto", [])}
    check("kirjaston lisämateriaalit ilman näytettä", st == 200 and set(k) == {x1, x2, x3}, (st, js))
    check("lajit ja tiedot", k.get(x1, {}).get("laji") == "kulissit" and k.get(x2, {}).get("laji") == "poistettu"
          and k.get(x3, {}).get("laji") == "muu" and k.get(x1, {}).get("type") == "video" and k.get(x1, {}).get("name") == "Kuvauksissa"
          and k.get(x1, {}).get("runtimeTicks") == 4 * 60 * TICKS and k.get(x1, {}).get("kausi") is None, k.get(x1))
    yt = [(v["youtubeId"], v["laji"]) for v in js["youtube"]]
    check("YouTube lajeittain ilman Traileri-napin videota", yt == [("eeeeeeeeeee", "kulissit"), ("ddddddddddd", "featurette"),
                                                                  ("fffffffffff", "klippi"), ("aaaaaaaaaaa", "teaser")], yt)
    check("pikkukuvan osoite ytimen kautta", js["youtube"][0]["kuva"] == "/api/lisamateriaalit/kuva/eeeeeeeeeee"
          and js["youtube"][0]["name"] == "Kuvauksissa Inarissa", js["youtube"][0])
    st, tr, _ = a.api("GET", f"/api/items/{e1}/trailer")
    check("traileri samasta välimuistista (Seerr kerran)", st == 200 and tr["trailer"]["youtubeId"] == "bbbbbbbbbbb"
          and seerr_state()["movie_calls"].get("4242") == 1, (tr, seerr_state()["movie_calls"]))
    a.api("GET", f"/api/items/{e1}/lisamateriaalit")
    check("toinen haku muistista", seerr_state()["movie_calls"].get("4242") == 1, seerr_state()["movie_calls"])
    e2 = elokuva("lm-e2", "Jellyfin-trailerin elokuva", ProviderIds={"Tmdb": "4242"},
                 RemoteTrailers=[{"Url": "https://www.youtube.com/watch?v=n9xhJrPXop4", "Name": "Jellyfinin traileri"}])
    st, js2, _ = a.api("GET", f"/api/items/{e2}/lisamateriaalit")
    yt2 = [v["youtubeId"] for v in js2["youtube"]]
    check("Jellyfinin traileri napissa: TMDb-traileri listalla", st == 200 and "bbbbbbbbbbb" in yt2 and yt2[-1] == "bbbbbbbbbbb"
          and "n9xhJrPXop4" not in yt2 and js2["kirjasto"] == [], (st, js2))
    e3 = elokuva("lm-e3", "Ilman TMDb-tunnistetta")
    st, js3, _ = a.api("GET", f"/api/items/{e3}/lisamateriaalit")
    check("ilman lisämateriaaleja tyhjät listat", st == 200 and js3 == {"kirjasto": [], "youtube": []}, js3)
    kysytyt = jf_state()["specialfeature_reqs"]
    check("ilman lisämateriaaleja Jellyfiniltä ei kysytä", e3 not in kysytyt and e1 in kysytyt, kysytyt)
    st, _, _ = a.api("GET", "/api/items/eiole/lisamateriaalit")
    check("virheellinen tunniste 400", st == 400, st)

    print("L2. Sarja")
    s = lisaa("lm-s", Name="Lisämateriaalisarja", Type="Series", Library="Sarjat", ProductionYear=2001, OfficialRating="K-7",
              IsFolder=True, ChildCount=3, DateCreated="2026-12-01T10:00:00Z", ProviderIds={"Tmdb": "5151"})
    kaudet = []
    for n in (1, 2, 3):
        kaudet.append(lisaa(f"lm-s-k{n}", Name=f"Kausi {n}", Type="Season", Library="Sarjat", SeriesId=s, SeriesName="Lisämateriaalisarja",
                            IndexNumber=n, IsFolder=True, ChildCount=0, OfficialRating="K-7", DateCreated="2026-12-01T10:00:00Z"))
    sx = extra("lm-sx", "Sarjan esittely", s, "Featurette", kirjasto="Sarjat")
    k2a = extra("lm-k2a", "Kauden 2 mokat", kaudet[1], "Unknown", kirjasto="Sarjat")
    k1a = extra("lm-k1a", "A: kauden 1 haastattelu", kaudet[0], "Interview", kirjasto="Sarjat")
    k1b = extra("lm-k1b", "B: kauden 1 kulissit", kaudet[0], "BehindTheScenes", kirjasto="Sarjat")
    ennen = len(jf_state()["specialfeature_reqs"])
    st, js, _ = a.api("GET", f"/api/items/{s}/lisamateriaalit")
    jarj = [(x["id"], x["kausi"]) for x in (js or {}).get("kirjasto", [])]
    check("sarja ja kaudet järjestyksessä", st == 200 and jarj == [(sx, None), (k1a, 1), (k1b, 1), (k2a, 2)], (st, jarj))
    kysytyt = jf_state()["specialfeature_reqs"][ennen:]
    check("kautta ilman lisämateriaalia ei kysytä", kaudet[2] not in kysytyt and set(kysytyt) == {s, kaudet[0], kaudet[1]}, kysytyt)
    check("sarjan YouTube: vain Traileri-napin video, joten tyhjä", js["youtube"] == [], js["youtube"])

    print("L3. Lapsiprofiili")
    _, lapsi, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "12", "avatarColor": "#4caf50",
                                                   "allowedLibraries": [lib["Elokuvat"]]}, csrf=csrf)
    e18 = elokuva("lm-e18", "Aikuisten lisämateriaalit", ika="K-18", ProviderIds={"Tmdb": "4242"})
    extra("lm-x18", "Aikuisten kulissit", e18, "BehindTheScenes", ika="K-18")
    jf_ctl("/_test/luvut", {"id": e18, "luvut": [[0, "Alku"], [300, "Loppu"]]})
    valitse(lapsi["id"])
    st, js, _ = a.api("GET", f"/api/items/{e1}/lisamateriaalit")
    check("lapsi: kirjasto kyllä, YouTube ei", st == 200 and {x["id"] for x in js["kirjasto"]} == {x1, x2, x3} and js["youtube"] == [], js)
    st, _, _ = a.api("GET", f"/api/items/{e18}/lisamateriaalit")
    check("lapsi: ikärajan ylittävä 404", st == 404, st)
    st, _, _ = a.api("GET", f"/api/items/{e18}/kohtaukset")
    check("lapsi: ikärajan ylittävän kohtaukset 404", st == 404, st)
    st, _, _ = a.api("GET", f"/api/items/{s}/lisamateriaalit")
    check("lapsi: kirjasto, jota ei ole sallittu, 404", st == 404, st)
    valitse(me["ownerId"])

    print("L4. Pikkukuvat")
    st, hd, raw = a.req("GET", "/api/lisamateriaalit/kuva/ddddddddddd")
    check("pikkukuva ytimen kautta", st == 200 and hd.get("content-type") == "image/jpeg" and raw[:2] == b"\xff\xd8"
          and "private" in hd.get("cache-control", "") and hd.get("x-content-type-options") == "nosniff", (st, hd))
    st, _, _ = request(CORE, "GET", "/api/lisamateriaalit/kuva/ddddddddddd")
    check("ilman istuntoa 401", st == 401, st)
    st, _, _ = a.req("GET", "/api/lisamateriaalit/kuva/lyhyt")
    st2, _, _ = a.req("GET", "/api/lisamateriaalit/kuva/a.b.c.d.e.f")
    check("virheellinen tunniste 404", st == 404 and st2 == 404, (st, st2))
    st, _, _ = a.req("GET", "/api/lisamateriaalit/kuva/puuttuu____")
    check("puuttuva kuva 404", st == 404, st)
    st, _, _ = a.req("GET", "/api/lisamateriaalit/kuva/htmlsivu___")
    check("väärä sisältötyyppi 502", st == 502, st)
    check("kuvat haettiin tunnisteella", seerr_state().get("kuvahaut", [])[:1] == ["ddddddddddd"], seerr_state().get("kuvahaut"))

    print("L5. Kohtaukset")
    jf_ctl("/_test/luvut", {"id": e1, "luvut": [[0, "Intro"], [300, "Kappale 2"], [600, "Off to the Hamptons"], [900, "www.exyusubs.com"],
                                                [1150, "End Credits"], [1300, "Lopun jälkeen"]]})
    st, js, _ = a.api("GET", f"/api/items/{e1}/kohtaukset?lahde={e1}")
    check("luvut nimineen ja rooleineen", st == 200 and js == {"laji": "luvut", "kohtaukset": [
        {"alku": 0.0, "nimi": None, "rooli": "alkutunnus"}, {"alku": 300.0, "nimi": None, "rooli": None},
        {"alku": 600.0, "nimi": "Off to the Hamptons", "rooli": None}, {"alku": 900.0, "nimi": None, "rooli": None},
        {"alku": 1150.0, "nimi": None, "rooli": "lopputekstit"}]}, (st, js))
    st, js_ilman, _ = a.api("GET", f"/api/items/{e1}/kohtaukset")
    check("ilman lahdetta sama", st == 200 and js_ilman == js, js_ilman)
    e4 = elokuva("lm-e4", "Yksi luku", minuutit=20)
    jf_ctl("/_test/luvut", {"id": e4, "luvut": [[0, "Chapter 1"]]})
    st, js, _ = a.api("GET", f"/api/items/{e4}/kohtaukset?lahde={e4}")
    check("yksi luku ilman esikatselukuvia: ei kohtauksia", st == 200 and js == {"laji": None, "kohtaukset": []}, js)
    jf_ctl("/_test/trickplay", {"id": e4, "info": INFO})
    st, js, _ = a.api("GET", f"/api/items/{e4}/kohtaukset?lahde={e4}")
    check("esikatselukuvien kanssa automaattiset 5 min välein", st == 200 and js["laji"] == "automaattinen"
          and [x["alku"] for x in js["kohtaukset"]] == [0.0, 300.0, 600.0, 900.0]
          and all(x["nimi"] is None and x["rooli"] is None for x in js["kohtaukset"]), js)
    e5 = elokuva("lm-e5", "Lyhyt", minuutit=8)
    jf_ctl("/_test/trickplay", {"id": e5, "info": INFO})
    st, js, _ = a.api("GET", f"/api/items/{e5}/kohtaukset")
    check("alle 10 min: ei automaattisia", st == 200 and js == {"laji": None, "kohtaukset": []}, js)
    st, js, _ = a.api("GET", f"/api/items/{e1}/kohtaukset?lahde={e4}")
    check("toisen kohteen versio ei kelpaa", st == 200 and js == {"laji": None, "kohtaukset": []}, js)
    st, _, _ = a.api("GET", f"/api/items/{e1}/kohtaukset?lahde=x")
    check("virheellinen versio 400", st == 400, st)
    st, _, _ = request(CORE, "GET", f"/api/items/{e1}/kohtaukset")
    check("ilman istuntoa 401", st == 401, st)

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: {FAILS}")
        sys.exit(1)
    print("Lisämateriaalit ja kohtaukset rajapinnassa OK")


if __name__ == "__main__":
    main()
