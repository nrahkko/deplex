#!/usr/bin/env python3
"""Etusivun rivit profiileittain (beta.43, päätös 7.11.2026, vikailmoitus 7.11. klo 9.44).

  E1. Oletus: `GET /api/me/etusivu` → custom=false, rivit = Palvelut, Jatka katselua, Seuraavaksi, Oma lista,
      kirjastot Jellyfinin järjestyksessä; `/api/home` → custom=false, rivien järjestys sama kuin beta.42:ssa
      (sisältörivit ilman kohteita jäävät pois, `services`-rivi ilman kohteita mukana)
  E2. Kelvottomat: tyhjä lista, tuntematon tyyppi, väärä kirjaston tunniste, tyhjä lajityyppi, sama rivi kahdesti,
      yli 20 riviä, livetv ilman kanavia, kanavan tunniste roskaa
  E3. Tallennus ja järjestys: `PUT` → custom=true; `/api/home` palauttaa rivit annetussa järjestyksessä ja vain ne;
      lajityyppirivi (`genre`, `type`, `title`), satunnainen ja katsomattomat (`type`, `title` suomeksi vanhoille
      sovelluksille), `latest` vain pyydetylle kirjastolle; livetv-rivillä `channels` ja tyhjät `items`
  E4. Profiilikohtaisuus: toinen tili näkee oletuksen; lapsiprofiili ilman Suora TV -lupaa ei saa livetv-riviä (400),
      ja jos lupa viedään tallennuksen jälkeen, `/api/home` jättää rivin pois
  E5. `DELETE` palauttaa oletuksen; laitteen istunto (TV) saa `/api/home`-rivit samassa järjestyksessä
  E6. Katsomattomat: katsotuksi merkitty elokuva putoaa riviltä; lajityyppi, jota ei ole, → rivi jää pois (ei virhettä)
Ajetaan puhtaaseen tietokantaan (aja_testit.sh).
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from api_testi import CORE, FAILS, check, request, ydin_log_count  # noqa: E402
from omat_testi import login  # noqa: E402

TUNTEMATON_KIRJASTO = "0" * 32


def kinds(home):
    return [r["kind"] for r in home["rows"]]


def main():
    end = time.time() + 30
    while ydin_log_count("Jellyfin valmiina") < 1 and time.time() < end:
        time.sleep(0.3)
    a, me = login("testi-sub-aino", "Aino Testi", ["role-admin"])
    csrf = me["csrf"]

    print("E1. Oletus")
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("määritys luettavissa", st == 200 and js["custom"] is False, (st, js))
    libs = js["options"]["libraries"]
    check("kirjastot valikoimassa (elokuvat, sarjat, musiikki)", {l["type"] for l in libs} >= {"movies", "tvshows", "music"}, libs)
    oletus = [r["kind"] for r in js["rows"]]
    # beta.44: pelivirta käytössä (testi-RomM) → pelirivit kirjastojen jälkeen; ilman RomM:ää oletus = beta.42.
    pelit = ["games", "games"] if js["options"].get("games") else []
    # 1.3: Uutta sinulle Seuraavaksi-rivin perään. 1.4: Sinulle sen perään, Koska tykkäsit … Oma listan perään.
    check("oletusjärjestys = beta.42 (+ beta.44 pelirivit, 1.3 Uutta sinulle, 1.4 suositukset)",
          oletus[:7] == ["services", "resume", "nextup", "uutuudet", "sinulle", "favorites", "koska"]
          and oletus[7:] == ["latest"] * len(libs) + pelit, oletus)
    check("rajat valikoimassa", js["options"]["maxRows"] == 20 and js["options"]["maxChannels"] == 12 and js["options"]["liveTv"] is True, js["options"])
    st, home, _ = a.api("GET", "/api/home")
    check("home: custom=false", st == 200 and home.get("custom") is False, (st, home.get("custom")))
    k = kinds(home)
    check("home: services ensin, sitten kirjastot (resume/nextup/favorites tyhjinä pois)",
          k[0] == "services" and k[1:] == ["latest"] * len(libs) + pelit, k)
    check("home: services ilman kohteita", home["rows"][0]["items"] == [], home["rows"][0])
    check("home: karuselli ennallaan", isinstance(home.get("heroes"), list) and len(home["heroes"]) > 0, home.get("heroes"))
    elokuvat = next(l for l in libs if l["type"] == "movies")
    sarjat = next(l for l in libs if l["type"] == "tvshows")

    print("E2. Kelvottomat")
    for rows, nimi in [([], "tyhjä lista"), ([{"kind": "pelit"}], "tuntematon tyyppi"),
                       ([{"kind": "latest", "library": "roskaa"}], "väärä kirjaston tunniste"),
                       ([{"kind": "genre", "genre": "  ", "type": "movie"}], "tyhjä lajityyppi"),
                       ([{"kind": "genre", "genre": "Draama", "type": "kirja"}], "väärä sisältötyyppi"),
                       ([{"kind": "resume"}, {"kind": "resume"}], "sama rivi kahdesti"),
                       ([{"kind": "genre", "genre": f"g{i}", "type": "movie"} for i in range(21)], "yli 20 riviä"),
                       ([{"kind": "livetv", "channels": []}], "livetv ilman kanavia"),
                       ([{"kind": "livetv", "channels": ["a b"]}], "kanavan tunniste roskaa"),
                       ([{"kind": "livetv", "channels": [f"k{i}" for i in range(13)]}], "yli 12 kanavaa")]:
        st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": rows}, csrf=csrf)
        check(f"400: {nimi}", st in (400, 422), (st, js))
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("kelvoton ei tallentunut", st == 200 and js["custom"] is False, js)

    print("E3. Tallennus ja järjestys")
    st, ch, _ = a.api("GET", "/api/livetv/channels")
    kanavat = [c["id"] for c in ch["channels"]][:2]
    check("testikanavia on", len(kanavat) == 2, ch)
    rows = [
        {"kind": "latest", "library": sarjat["id"]},
        {"kind": "genre", "genre": "Draama", "type": "movie"},
        {"kind": "livetv", "channels": kanavat},
        {"kind": "random", "type": "movie"},
        {"kind": "unplayed", "type": "series"},
        {"kind": "services"},
        {"kind": "genre", "genre": "Draama", "type": "series"},
    ]
    st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": rows}, csrf=csrf)
    check("tallennus", st == 200 and js["custom"] is True and js["rows"] == rows, (st, js))
    check("lajityypin ylimääräiset välilyönnit siistitään", a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "genre", "genre": " Draama ", "type": "movie"}]}, csrf=csrf)[1]["rows"][0]["genre"] == "Draama")
    a.api("PUT", "/api/me/etusivu", {"rows": rows}, csrf=csrf)
    st, home, _ = a.api("GET", "/api/home")
    k = kinds(home)
    check("home: custom=true", home.get("custom") is True, home.get("custom"))
    check("home: rivit annetussa järjestyksessä", k == ["latest", "genre", "livetv", "random", "unplayed", "services", "genre"], k)
    r = home["rows"]
    check("latest vain sarjakirjastolle", r[0]["libraryId"] == sarjat["id"] and r[0]["libraryType"] == "tvshows" and r[0]["items"], r[0].get("libraryId"))
    check("genre-rivi: genre, type, title", r[1]["genre"] == "Draama" and r[1]["type"] == "movie" and r[1]["title"] == "Draama"
          and all(i["type"] == "movie" for i in r[1]["items"]) and r[1]["items"], r[1])
    check("genre-rivin tunniste turvallinen", r[1]["id"] == "genre-movie-draama", r[1]["id"])
    check("livetv-rivi: kanavat, ei kohteita", r[2]["channels"] == kanavat and r[2]["items"] == [] and r[2]["title"] == "Suora TV", r[2])
    check("random-rivi: vain elokuvia, suomenkielinen otsikko", r[3]["type"] == "movie" and r[3]["title"] == "Satunnaisia elokuvia"
          and all(i["type"] == "movie" for i in r[3]["items"]) and r[3]["items"], r[3].get("title"))
    check("unplayed-rivi: vain sarjoja", r[4]["type"] == "series" and r[4]["title"] == "Katsomattomia sarjoja"
          and all(i["type"] == "series" for i in r[4]["items"]) and r[4]["items"], r[4].get("title"))
    check("genre-rivi sarjoille", r[6]["type"] == "series" and all(i["type"] == "series" for i in r[6]["items"]) and r[6]["items"], r[6])
    check("home: karuselli ei riipu riveistä", len(home["heroes"]) > 0 and home["heroes"][0]["type"] == "movie", home.get("heroes"))

    print("E4. Profiilikohtaisuus")
    j, jme = login("testi-sub-onni", "Onni Testi", ["role-user"])
    st, js, _ = j.api("GET", "/api/me/etusivu")
    check("toinen tili: oletus", st == 200 and js["custom"] is False, js)
    st, child, _ = a.api("POST", "/api/profiles", {"name": "Lapsi", "kind": "child", "maxRating": "7",
                                                  "allowedLibraries": [elokuvat["id"], sarjat["id"]]}, csrf=csrf)
    check("lapsiprofiili luotu", st in (200, 201) and child.get("id"), (st, child))
    st, me2, _ = a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    check("lapsiprofiili valittu", st == 200 and me2["profile"]["kind"] == "child", st)
    st, js, _ = a.api("GET", "/api/me/etusivu")
    check("lapsi: oma oletus, ei Suora TV -valintaa", st == 200 and js["custom"] is False and js["options"]["liveTv"] is False
          and {l["type"] for l in js["options"]["libraries"]} == {"movies", "tvshows"}, js)
    st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "resume"}, {"kind": "livetv", "channels": kanavat}]}, csrf=csrf)
    check("lapsi ilman lupaa: livetv 400", st == 400, (st, js))
    st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "unplayed", "type": "movie"}, {"kind": "services"}]}, csrf=csrf)
    check("lapsi: muu määritys kelpaa", st == 200, (st, js))
    st, home, _ = a.api("GET", "/api/home")
    check("lapsi: rivit ikärajan mukaan", kinds(home) == ["unplayed", "services"]
          and all(i.get("officialRating") in (None, "K-7", "S") for i in home["rows"][0]["items"]), home["rows"][0]["items"][:3])
    # Lupa annetaan, livetv tallennetaan, lupa viedään → rivi jää pois etusivulta.
    # Profiileja muokkaa vain pääprofiili: vaihdetaan pääprofiiliin luvan ajaksi ja takaisin lapseen.
    lapsi = {"name": "Lapsi", "maxRating": "7", "avatarColor": child.get("avatarColor") or "#4caf50", "allowedLibraries": [elokuvat["id"], sarjat["id"]]}
    a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    st, _, _ = a.api("PATCH", f"/api/profiles/{child['id']}", {**lapsi, "liveTv": True}, csrf=csrf)
    check("lapselle Suora TV -lupa", st == 200, st)
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, js, _ = a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "livetv", "channels": kanavat}, {"kind": "services"}]}, csrf=csrf)
    check("lapsi luvalla: livetv kelpaa", st == 200, (st, js))
    a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)
    st, _, _ = a.api("PATCH", f"/api/profiles/{child['id']}", {**lapsi, "liveTv": False}, csrf=csrf)
    check("lupa viety", st == 200, st)
    a.api("POST", "/api/session/profile", {"profileId": child["id"]}, csrf=csrf)
    st, home, _ = a.api("GET", "/api/home")
    check("lupa viety: livetv-rivi jää pois, muut jäävät", kinds(home) == ["services"], kinds(home))
    a.api("POST", "/api/session/profile", {"profileId": me["ownerId"]}, csrf=csrf)

    print("E5. Palautus ja laite")
    st, js, _ = a.api("DELETE", "/api/me/etusivu", csrf=csrf)
    check("palautus oletukseen", st == 200 and js["custom"] is False and [r["kind"] for r in js["rows"]] == oletus, (st, js))
    a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "random", "type": "series"}, {"kind": "latest", "library": elokuvat["id"]}]}, csrf=csrf)
    st, home, _ = a.api("GET", "/api/home")
    check("järjestys ennen laitetta", kinds(home) == ["random", "latest"], kinds(home))
    # Televisio: pariliitos kuten TV-sovellus, aikuinen profiili, määritys Bearerilla ja etusivu samassa järjestyksessä.
    h = {"Accept": "application/json", "X-Real-Ip": "10.20.3.17", "User-Agent": "MediaTV/0.1.0-beta.42 (Android 9; testi)"}
    st, _, raw = request(CORE, "POST", "/api/laite/pariliitos", h, {"name": "Testi-TV"})
    pj = json.loads(raw)
    a.api("POST", "/api/laite/hyvaksy", {"code": pj["code"], "approve": True}, csrf=csrf)
    st, _, raw = request(CORE, "POST", "/api/laite/pariliitos/tila", h, {"poll": pj["poll"]})
    token = json.loads(raw)["token"]
    st, p, _ = a.api("POST", "/api/profiles", {"name": "Olohuone", "kind": "adult", "avatarColor": "#2196f3"}, csrf=csrf)
    ht = {**h, "Authorization": f"Bearer {token}"}
    request(CORE, "POST", "/api/session/profile", ht, {"profileId": p["id"]})
    st, _, raw = request(CORE, "PUT", "/api/me/etusivu", ht, {"rows": [{"kind": "genre", "genre": "Draama", "type": "series"}, {"kind": "services"}, {"kind": "latest", "library": elokuvat["id"]}]})
    check("laite: määritys tallentuu Bearerilla", st == 200 and json.loads(raw)["custom"] is True, (st, raw[:200]))
    st, _, raw = request(CORE, "GET", "/api/home", ht)
    home_tv = json.loads(raw)
    check("laite: samat rivit samassa järjestyksessä (services ilman kohteita mukana)", st == 200 and kinds(home_tv) == ["genre", "services", "latest"], (st, kinds(home_tv) if st == 200 else raw[:200]))
    check("laite: selaimen profiilin määritys ei muuttunut", kinds(a.api("GET", "/api/home")[1]) == ["random", "latest"])
    # beta.44: televisio ei saa pelirivejä (RomM ei aukea televisiossa; vanha sovellus näyttäisi pelit elokuvina).
    st, _, raw = request(CORE, "GET", "/api/me/etusivu", ht)
    check("laite: valikoimassa ei pelejä", st == 200 and json.loads(raw)["options"].get("games") is False, raw[:200])
    st, _, raw = request(CORE, "PUT", "/api/me/etusivu", ht, {"rows": [{"kind": "games", "list": "latest"}, {"kind": "services"}]})
    check("laite: pelirivin tallennus 400", st == 400, (st, raw[:200]))
    a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "games", "list": "latest"}, {"kind": "latest", "library": elokuvat["id"]}]}, csrf=csrf)
    check("selain: pelirivi näkyy", kinds(a.api("GET", "/api/home")[1]) == ["games", "latest"])
    a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "random", "type": "series"}, {"kind": "latest", "library": elokuvat["id"]}]}, csrf=csrf)

    print("E6. Katsomattomat ja tyhjä lajityyppi")
    a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "unplayed", "type": "movie"}, {"kind": "genre", "genre": "Olematon", "type": "movie"}, {"kind": "services"}]}, csrf=csrf)
    st, home, _ = a.api("GET", "/api/home")
    check("olematon lajityyppi: rivi jää pois ilman virhettä", st == 200 and kinds(home) == ["unplayed", "services"], kinds(home))
    ennen = [i["id"] for i in home["rows"][0]["items"]]
    check("katsomattomia on", len(ennen) >= 2, ennen)
    st, _, _ = a.api("POST", f"/api/items/{ennen[0]}/played", csrf=csrf)
    check("merkitty katsotuksi", st == 200, st)
    st, home, _ = a.api("GET", "/api/home")
    jalkeen = [i["id"] for i in home["rows"][0]["items"]]
    check("katsottu putosi katsomattomista", ennen[0] not in jalkeen and len(jalkeen) == len(ennen) - 1, (ennen, jalkeen))
    check("loki: tapahtuma=etusivu", ydin_log_count('"etusivu"') >= 5, ydin_log_count('"etusivu"'))

    print("E7. Pois jääneet rivit kerrotaan (beta.43.1)")
    a.api("PUT", "/api/me/etusivu", {"rows": [{"kind": "favorites"}, {"kind": "nextup"}, {"kind": "genre", "genre": "Olematon", "type": "movie"},
                                                {"kind": "latest", "library": elokuvat["id"]}, {"kind": "services"}]}, csrf=csrf)
    st, home, _ = a.api("GET", "/api/home")
    hidden = home.get("hidden")
    check("hidden-lista mukana", isinstance(hidden, list), home.keys())
    syyt = {json.dumps(h["row"], sort_keys=True): h["reason"] for h in (hidden or [])}
    check("Oma lista tyhjä → hidden empty", syyt.get(json.dumps({"kind": "favorites"}, sort_keys=True)) == "empty", syyt)
    check("Seuraavaksi tyhjä → hidden empty", syyt.get(json.dumps({"kind": "nextup"}, sort_keys=True)) == "empty", syyt)
    check("olematon lajityyppi → hidden empty", syyt.get(json.dumps({"kind": "genre", "genre": "Olematon", "type": "movie"}, sort_keys=True)) == "empty", syyt)
    check("näkyvät rivit eivät ole hidden-listalla", len(hidden) == 3 and kinds(home) == ["latest", "services"], (len(hidden), kinds(home)))
    st, js, hd = a.api("GET", "/api/me")
    cc = hd.get("cache-control")
    check("beta.43.1: /api/me Cache-Control: no-store", st == 200 and cc == "no-store", cc)
    st, hd, raw = request(CORE, "GET", "/api/config")
    check("/api/config ilman istuntoa 200 ja no-store", st == 200 and {k.lower(): v for k, v in hd}.get("cache-control") == "no-store", (st, hd))

    print()
    if FAILS:
        print(f"EPÄONNISTUI {len(FAILS)}: " + "; ".join(FAILS))
        sys.exit(1)
    print("Kaikki tarkistukset läpi.")


if __name__ == "__main__":
    main()
